//! Getting about the island on the roads that exist: which lane is a road,
//! the next point on the way somewhere (shortest way over the road graph,
//! bridges included, never over a missing segment or the water), a goal
//! moved ashore for drivers, where a swimmer climbs out, and random spots on
//! lanes near a point, always found in a bounded number of tries.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ops::Range;

use bevy::math::{IVec2, Vec2};

use super::{IslandPlan, RoadKind, SHORE};
use crate::city::layout::{BLOCK, Dir, ROAD_HALF, block_of, lane_point, nearest_line};
use crate::util::rng::Rng;

/// How far from a road's center line still counts as being on it, for routing.
pub const ROUTE_SLACK: f32 = ROAD_HALF + 8.0;
/// How far in from the quay edge a swimmer climbs out.
pub const CLIMB_IN: f32 = 12.0;

/// A point on a lane, the way the lane runs and the road line it runs on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneSpot {
    pub pos: Vec2,
    pub dir: Dir,
    pub road: i32,
}

/// Where something stands on the road graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// In the crossing at a node.
    Crossing(IVec2),
    /// On the segment between two nodes (west/south one first).
    Segment(IVec2, IVec2),
    Off,
}

impl Place {
    fn touches(self, node: IVec2) -> bool {
        matches!(self, Place::Segment(a, b) if a == node || b == node)
    }
}

impl IslandPlan {
    /// The world position of a node.
    pub fn node_pos(node: IVec2) -> Vec2 {
        node.as_vec2() * BLOCK
    }

    /// The node where a car travelling `dir` on road line `road` crosses line `crossing`.
    pub fn lane_node(dir: Dir, road: i32, crossing: i32) -> IVec2 {
        if dir.is_vertical() { IVec2::new(road, crossing) } else { IVec2::new(crossing, road) }
    }

    /// The road under a lane travelling `dir` on road line `road`, at `along`
    /// on the travel axis (between two crossings).
    pub fn lane_road(&self, dir: Dir, road: i32, along: f32) -> Option<RoadKind> {
        let block = (along / BLOCK).floor() as i32;
        let (node, axis) = if dir.is_vertical() { (IVec2::new(road, block), Dir::North) } else { (IVec2::new(block, road), Dir::East) };
        self.road(node, axis)
    }

    fn node_index(&self, n: IVec2) -> Option<usize> {
        (n.cmpge(IVec2::ZERO).all() && n.cmple(self.size).all()).then(|| (n.y * (self.size.x + 1) + n.x) as usize)
    }

    fn node_count(&self) -> usize {
        ((self.size.x + 1) * (self.size.y + 1)) as usize
    }

    fn place(&self, p: Vec2) -> Place {
        let node = nearest_node_of(p);
        let off = (p - Self::node_pos(node)).abs();
        match (off.x <= ROUTE_SLACK, off.y <= ROUTE_SLACK) {
            (true, true) if self.degree(node) > 0 => Place::Crossing(node),
            (true, false) => {
                let a = IVec2::new(node.x, (p.y / BLOCK).floor() as i32);
                if self.road(a, Dir::North).is_some() { Place::Segment(a, a + IVec2::Y) } else { Place::Off }
            }
            (false, true) => {
                let a = IVec2::new((p.x / BLOCK).floor() as i32, node.y);
                if self.road(a, Dir::East).is_some() { Place::Segment(a, a + IVec2::X) } else { Place::Off }
            }
            _ => Place::Off,
        }
    }

    /// The node with a road nearest `p` in a straight line.
    pub fn nearest_node(&self, p: Vec2) -> IVec2 {
        let center = nearest_node_of(p).clamp(IVec2::ZERO, self.size);
        let mut best: Option<(f32, IVec2)> = None;
        for ring in 0..=self.size.max_element() {
            for y in center.y - ring..=center.y + ring {
                for x in center.x - ring..=center.x + ring {
                    let n = IVec2::new(x, y);
                    if (n - center).abs().max_element() != ring || self.node_index(n).is_none() || self.degree(n) == 0 {
                        continue;
                    }
                    let d = p.distance(Self::node_pos(n));
                    if best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, n));
                    }
                }
            }
            // Anything further out is a ring past the best.
            if let Some((d, n)) = best
                && (ring as f32 - 1.0) * BLOCK > d
            {
                return n;
            }
        }
        best.map_or(center, |(_, n)| n)
    }

    /// The nodes a route may start or end at for a point: the crossing it
    /// stands in, the two ends of the segment it is on, or the corners of its
    /// block that have roads and a dry straight line to it (the nearest road
    /// node if none does).
    fn ends(&self, p: Vec2) -> Vec<IVec2> {
        match self.place(p) {
            Place::Crossing(n) => vec![n],
            Place::Segment(a, b) => vec![a, b],
            Place::Off => {
                let b = block_of(p);
                let corners: Vec<IVec2> = [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE]
                    .map(|o| b + o)
                    .into_iter()
                    .filter(|&n| self.node_index(n).is_some() && self.degree(n) > 0 && self.dry_line(p, Self::node_pos(n)))
                    .collect();
                if corners.is_empty() { vec![self.nearest_node(p)] } else { corners }
            }
        }
    }

    /// Road distance from every node to `goal` (via the nodes `ends(goal)`),
    /// over the segments that exist; unreachable nodes are infinite.
    fn costs_to(&self, goal: Vec2) -> Vec<f32> {
        let mut cost = vec![f32::INFINITY; self.node_count()];
        let mut heap = BinaryHeap::new();
        for n in self.ends(goal) {
            let i = self.node_index(n).unwrap();
            cost[i] = goal.distance(Self::node_pos(n));
            heap.push(Reverse((cost[i].to_bits(), i)));
        }
        let width = self.size.x + 1;
        while let Some(Reverse((bits, i))) = heap.pop() {
            let c = f32::from_bits(bits);
            if c > cost[i] {
                continue;
            }
            let n = IVec2::new(i as i32 % width, i as i32 / width);
            for d in Dir::ALL {
                if self.road(n, d).is_none() {
                    continue;
                }
                let Some(j) = self.node_index(n + d.vec().as_ivec2()) else { continue };
                let next = c + BLOCK;
                if next < cost[j] {
                    cost[j] = next;
                    heap.push(Reverse((next.to_bits(), j)));
                }
            }
        }
        cost
    }

    /// The next point on the shortest way from `pos` to `goal` along the
    /// roads: the next crossing, or `goal` itself once it lies along the road
    /// ahead (on the same segment or at the next crossing). From off the roads
    /// it is the best corner of the block. Never a node without a road, never
    /// over a missing segment: a route that can't reach `goal` heads for it straight.
    pub fn route_step(&self, pos: Vec2, goal: Vec2) -> Vec2 {
        self.step_with(&self.costs_to(goal), pos, goal)
    }

    /// The whole way from `from` to `goal` along the roads, as the points
    /// `route_step` goes through: `from`, the crossings, `goal`.
    pub fn route(&self, from: Vec2, goal: Vec2) -> Vec<Vec2> {
        let cost = self.costs_to(goal);
        let mut out = vec![from];
        let mut p = from;
        for _ in 0..self.node_count() {
            let next = self.step_with(&cost, p, goal);
            out.push(next);
            if next == goal || next == p {
                break;
            }
            p = next;
        }
        if out.last() != Some(&goal) {
            out.push(goal);
        }
        out
    }

    /// True if `goal` can be reached in a straight line from `pos`: the two
    /// stand on the same piece of road, a crossing and a road leaving it, or
    /// the road round the block the off-road one is in (or in that block), and
    /// the line stays out of the water.
    fn reaches_straight(&self, pos: Vec2, goal: Vec2) -> bool {
        let corners = |p: Vec2| {
            let b = block_of(p);
            [b, b + IVec2::X, b + IVec2::Y, b + IVec2::ONE]
        };
        // The nodes a place lies at or between, or the corners of its block.
        let nodes = |place: Place, p: Vec2| match place {
            Place::Crossing(n) => vec![n],
            Place::Segment(a, b) => vec![a, b],
            Place::Off => corners(p).to_vec(),
        };
        let (here, there) = (self.place(pos), self.place(goal));
        let touch = match (here, there) {
            (Place::Off, Place::Off) => block_of(pos) == block_of(goal),
            (Place::Off, t) => nodes(t, goal).iter().all(|n| corners(pos).contains(n)),
            (h, Place::Off) => nodes(h, pos).iter().all(|n| corners(goal).contains(n)),
            (Place::Crossing(n), t) => here == there || t.touches(n),
            (h, Place::Crossing(n)) => h.touches(n),
            _ => here == there,
        };
        touch && self.dry_line(pos, goal)
    }

    /// `route_step` with the road distances to `goal` already worked out.
    ///
    /// Every way on is scored the same way, from `pos`: the straight line to
    /// the node it heads for plus the road distance from there (or the straight
    /// line to `goal` when that is a way on). Heading for the best one makes
    /// that score smaller with every step and the next place keeps that way
    /// on, so the score only ever falls: the route always gets there, it never
    /// flips between two targets at the edge of a crossing.
    fn step_with(&self, cost: &[f32], pos: Vec2, goal: Vec2) -> Vec2 {
        let here = self.place(pos);
        let at = |n: IVec2| self.node_index(n).map_or(f32::INFINITY, |i| cost[i]);
        let via = |n: IVec2| (pos.distance(Self::node_pos(n)) + at(n), Some(n));
        let options: Vec<(f32, Option<IVec2>)> = match here {
            Place::Crossing(n) => Dir::ALL.iter().filter(|&&d| self.road(n, d).is_some()).map(|&d| via(n + d.vec().as_ivec2())).chain([via(n)]).collect(),
            _ => self.ends(pos).into_iter().map(via).collect(),
        };
        // Straight to the goal first, so it wins a tie.
        let straight = self.reaches_straight(pos, goal).then(|| (pos.distance(goal), None));
        let best = straight.into_iter().chain(options).min_by(|a, b| a.0.total_cmp(&b.0));
        match best {
            // Standing on the node the goal is off the roads by, with no
            // straight way there (far out in the water): head for it.
            Some((c, Some(n))) if c.is_finite() && pos != Self::node_pos(n) => Self::node_pos(n),
            _ => goal,
        }
    }

    /// True if the straight line from `a` to `b` stays out of the water.
    pub fn dry_line(&self, a: Vec2, b: Vec2) -> bool {
        let steps = (a.distance(b) / 4.0).ceil().max(1.0) as i32;
        (0..=steps).all(|k| !self.is_water(a.lerp(b, k as f32 / steps as f32)))
    }

    /// The nodes of a shortest way along the roads from node `from` to node `to`.
    pub fn path(&self, from: IVec2, to: IVec2) -> Option<Vec<IVec2>> {
        let cost = self.costs_to(Self::node_pos(to));
        let at = |n: IVec2| self.node_index(n).map_or(f32::INFINITY, |i| cost[i]);
        if !at(from).is_finite() {
            return None;
        }
        let mut path = vec![from];
        let mut n = from;
        while n != to {
            n = Dir::ALL
                .iter()
                .filter(|&&d| self.road(n, d).is_some())
                .map(|&d| n + d.vec().as_ivec2())
                .min_by(|a, b| at(*a).total_cmp(&at(*b)))?;
            path.push(n);
            if path.len() > self.node_count() {
                return None;
            }
        }
        Some(path)
    }

    /// The point of a road center line nearest `p`, among the segments with a
    /// node near it (the nearest road node if none is).
    fn nearest_road_line(&self, p: Vec2) -> Vec2 {
        let center = nearest_node_of(p);
        let mut best: Option<(f32, Vec2)> = None;
        for y in center.y - 2..=center.y + 2 {
            for x in center.x - 2..=center.x + 2 {
                let a = IVec2::new(x, y);
                for d in [Dir::East, Dir::North] {
                    if self.road(a, d).is_none() {
                        continue;
                    }
                    let (from, to) = (Self::node_pos(a), Self::node_pos(a + d.vec().as_ivec2()));
                    let t = ((p - from).dot(to - from) / BLOCK / BLOCK).clamp(0.0, 1.0);
                    let q = from.lerp(to, t);
                    let dist = q.distance(p);
                    if best.is_none_or(|(b, _)| dist < b) {
                        best = Some((dist, q));
                    }
                }
            }
        }
        best.map_or_else(|| Self::node_pos(self.nearest_node(p)), |(_, q)| q)
    }

    /// A goal for a driver who must stay on the roads: a point on a road or in
    /// a land block stays; one on a quay, a railing or in the water moves onto
    /// the nearest road, half a lane in from its center line towards it.
    pub fn ashore(&self, p: Vec2) -> Vec2 {
        if self.on_road(p) || self.is_land(block_of(p)) {
            return p;
        }
        let line = self.nearest_road_line(p);
        line + (p - line).clamp_length_max(ROAD_HALF / 2.0)
    }

    /// Where a swimmer at `p` climbs out: the nearest point `CLIMB_IN` in from
    /// the edge of any quay (round the whole coast, the islet's and the
    /// basin's included, never onto a bridge) that `clear` allows (no lamp,
    /// bollard or crane in the way). A point already out of the water is its
    /// own way out.
    pub fn climb_out(&self, p: Vec2, clear: impl Fn(Vec2) -> bool) -> Vec2 {
        let ok = |q: Vec2| self.on_quay(q) && !self.is_water(q) && Dir::ALL.iter().all(|d| !self.is_water(q + d.vec() * 4.0)) && clear(q);
        // Out of the water already (the quay, or a sidewalk): as good as there.
        let dry = |q: Vec2| !self.is_water(q) && !self.on_rail(q) && Dir::ALL.iter().all(|d| !self.is_water(q + d.vec() * 4.0)) && clear(q);
        if dry(p) {
            return p;
        }
        let near = block_of(p);
        let mut best: Option<(f32, Vec2)> = None;
        for radius in [3, i32::MAX] {
            for s in self.segments().into_iter().filter(|s| s.kind == RoadKind::Shore) {
                if radius != i32::MAX && (s.a - near).abs().max_element() > radius {
                    continue;
                }
                let [first, _] = s.sides();
                let along = (s.b - s.a).as_vec2();
                let out = match (s.horizontal(), self.is_land(first)) {
                    (true, true) => Vec2::Y,
                    (true, false) => Vec2::NEG_Y,
                    (false, true) => Vec2::X,
                    (false, false) => Vec2::NEG_X,
                };
                let start = Self::node_pos(s.a) + out * (SHORE - CLIMB_IN);
                let t = (p - start).dot(along).clamp(-SHORE, BLOCK + SHORE);
                // From the point straight across, outwards along the quay both ways.
                for k in 0..=((BLOCK + 2.0 * SHORE) / 4.0) as i32 {
                    let step = if k % 2 == 0 { k / 2 } else { -(k / 2 + 1) } as f32 * 4.0;
                    let q = start + along * (t + step);
                    if best.is_some_and(|(b, _)| p.distance(q) >= b) {
                        continue;
                    }
                    if ok(q) {
                        best = Some((p.distance(q), q));
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        best.map_or_else(|| Self::node_pos(self.nearest_node(p)), |(_, q)| q)
    }

    /// Points on the quay edges whose water lies `toward`, one mid-way along
    /// each shore road where open water lies straight out past the edge (a
    /// car's width either side, 60 out), in the order of `segments`.
    pub fn quay_edges(&self, toward: Dir) -> Vec<Vec2> {
        self.segments()
            .into_iter()
            .filter(|s| s.kind == RoadKind::Shore && s.horizontal() == toward.is_vertical())
            .filter_map(|s| {
                let out = toward.vec();
                let [first, _] = s.sides();
                let land_first = self.is_land(first);
                let faces = match toward {
                    Dir::North | Dir::East => land_first,
                    Dir::South | Dir::West => !land_first,
                };
                let p = Self::node_pos(s.a).lerp(Self::node_pos(s.b), 0.5) + out * SHORE;
                let open = (1..=30).all(|k| [-20.0, -10.0, 0.0, 10.0, 20.0].iter().all(|&side| self.is_water(p + out * (k as f32 * 2.0) + out.perp() * side)));
                (faces && open && self.on_quay(p - out * 2.0)).then_some(p)
            })
            .collect()
    }

    /// A random lane point mid-block (clear of both crossings) on a street or
    /// shore road travelling one of `dirs`, `range` away from `from`, that
    /// `accept` takes; `tries` attempts at most.
    pub fn try_lane_spot(&self, rng: &mut Rng, from: Vec2, range: Range<f32>, dirs: &[Dir], tries: usize, accept: impl Fn(Vec2) -> bool) -> Option<LaneSpot> {
        let reach = (range.end / BLOCK).ceil() as i32 + 1;
        for _ in 0..tries {
            // A miss uses up one try; it must not end the search.
            let Some(spot) = self.random_lane(rng, from, reach, dirs) else { continue };
            if range.contains(&spot.pos.distance(from)) && accept(spot.pos) {
                return Some(spot);
            }
        }
        None
    }

    /// Like [`try_lane_spot`](Self::try_lane_spot) with no condition, but
    /// always a lane point: the try nearest `range` if none lands in it, or
    /// the middle of the street nearest `from` if no try found a road.
    pub fn lane_spot(&self, rng: &mut Rng, from: Vec2, range: Range<f32>, dirs: &[Dir]) -> LaneSpot {
        const TRIES: usize = 400;
        let reach = (range.end / BLOCK).ceil() as i32 + 1;
        let mut best: Option<(f32, LaneSpot)> = None;
        for _ in 0..TRIES {
            let Some(spot) = self.random_lane(rng, from, reach, dirs) else { continue };
            let d = spot.pos.distance(from);
            let miss = (range.start - d).max(d - range.end).max(0.0);
            if miss == 0.0 {
                return spot;
            }
            if best.is_none_or(|(b, _)| miss < b) {
                best = Some((miss, spot));
            }
        }
        best.map_or_else(|| self.nearest_lane(from, dirs), |(_, s)| s)
    }

    /// One random lane point within `reach` road lines and blocks of `from`,
    /// if the try lands on a street or shore road.
    fn random_lane(&self, rng: &mut Rng, from: Vec2, reach: i32, dirs: &[Dir]) -> Option<LaneSpot> {
        let dir = *rng.pick(dirs);
        let (across, along) = if dir.is_vertical() { (from.x, from.y) } else { (from.y, from.x) };
        let line = nearest_line(across);
        let road = rng.range_i32(line - reach, line + reach);
        let here = (along / BLOCK).floor() as i32;
        let block = rng.range_i32(here - reach, here + reach);
        let at = block as f32 * BLOCK + rng.range_f32(ROAD_HALF + 30.0, BLOCK - ROAD_HALF - 30.0);
        matches!(self.lane_road(dir, road, at), Some(RoadKind::Street | RoadKind::Shore)).then(|| LaneSpot { pos: lane_point(dir, road, at), dir, road })
    }

    /// The middle of the street or shore road nearest `from`, on a lane running one of `dirs`.
    fn nearest_lane(&self, from: Vec2, dirs: &[Dir]) -> LaneSpot {
        let mut best: Option<(f32, LaneSpot)> = None;
        for s in self.segments().into_iter().filter(|s| s.kind != RoadKind::Bridge) {
            for &dir in dirs.iter().filter(|d| d.is_vertical() != s.horizontal()) {
                let (road, along) = if s.horizontal() { (s.a.y, s.a.x) } else { (s.a.x, s.a.y) };
                let pos = lane_point(dir, road, (along as f32 + 0.5) * BLOCK);
                let d = pos.distance(from);
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, LaneSpot { pos, dir, road }));
                }
            }
        }
        best.expect("the island has roads both ways").1
    }
}

/// The grid node nearest a point (whether a road meets there or not).
fn nearest_node_of(p: Vec2) -> IVec2 {
    (p / BLOCK).round().as_ivec2()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::island::RoadKind;

    fn plan() -> &'static IslandPlan {
        &crate::city::test_island().plan
    }

    #[test]
    fn paths_follow_roads_that_exist_and_cross_the_bridges() {
        let plan = plan();
        let main = plan.nearest_node(crate::city::test_island().city.garage_drop);
        let islet = plan.nearest_node(plan.islet.world().center());
        let path = plan.path(main, islet).expect("the islet is reachable");
        assert_eq!((path[0], *path.last().unwrap()), (main, islet));
        let mut bridge = false;
        for w in path.windows(2) {
            let dir = Dir::ALL.into_iter().find(|d| d.vec().as_ivec2() == w[1] - w[0]).expect("one step at a time");
            let kind = plan.road(w[0], dir).expect("over a road that exists");
            bridge |= kind == RoadKind::Bridge;
        }
        assert!(bridge, "over a bridge");
        // The whole route, point by point, never in the water.
        let route = plan.route(IslandPlan::node_pos(main), IslandPlan::node_pos(islet));
        for leg in route.windows(2) {
            assert!(plan.dry_line(leg[0], leg[1]), "{leg:?} crosses the water");
        }
    }

    #[test]
    fn a_goal_in_the_water_or_on_a_quay_comes_ashore_onto_a_road() {
        let plan = plan();
        for toward in Dir::ALL {
            let edge = plan.quay_edges(toward)[0];
            for p in [edge + toward.vec() * 50.0, edge - toward.vec() * 10.0] {
                let a = plan.ashore(p);
                assert!(plan.on_road(a) && a.distance(p) < SHORE + 50.0, "{p} -> {a}");
            }
        }
        let lot = (plan.land_blocks().next().unwrap().as_vec2() + 0.5) * BLOCK;
        assert_eq!(plan.ashore(lot), lot, "a point on land stays");
    }

    #[test]
    fn the_lane_spot_helper_terminates_with_a_road_point_from_anywhere() {
        let plan = plan();
        let mut rng = Rng::new(11);
        let size = plan.world_size();
        let froms = [Vec2::ZERO, size, size / 2.0, Vec2::new(-5000.0, 9000.0), plan.islet.world().center(), crate::city::test_island().contacts.vera];
        for from in froms {
            for range in [450.0..900.0, 0.0..10.0, 20_000.0..20_001.0] {
                // The Torch job's marked car: east or north lanes, 450..900 away.
                let spot = plan.lane_spot(&mut rng, from, range.clone(), &[Dir::East, Dir::North]);
                assert!(plan.on_road(spot.pos) && !plan.is_water(spot.pos), "{from} {range:?}: {spot:?}");
                assert!(matches!(spot.dir, Dir::East | Dir::North));
                assert!(matches!(plan.lane_road(spot.dir, spot.road, if spot.dir.is_vertical() { spot.pos.y } else { spot.pos.x }), Some(RoadKind::Street | RoadKind::Shore)));
                assert_eq!(spot.pos, lane_point(spot.dir, spot.road, if spot.dir.is_vertical() { spot.pos.y } else { spot.pos.x }));
            }
        }
        // From the middle of the island, it lands in range.
        let vera = crate::city::test_island().contacts.vera;
        for _ in 0..50 {
            let spot = plan.lane_spot(&mut rng, vera, 450.0..900.0, &[Dir::East, Dir::North]);
            assert!((450.0..900.0).contains(&spot.pos.distance(vera)));
        }
    }

    #[test]
    fn a_swimmer_far_out_still_has_a_quay_to_climb_out_on() {
        let plan = plan();
        for p in [Vec2::new(60.0, 60.0), plan.world_size() - 60.0, plan.basin.world().center()] {
            let q = plan.climb_out(p, |_| true);
            assert!(plan.on_quay(q) && !plan.is_water(q), "{p} -> {q}");
        }
    }
}
