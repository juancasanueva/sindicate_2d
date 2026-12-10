//! Driving brains: lane-following traffic and road-routing police, on the
//! island's plan (only roads that exist, bridges included; never into the
//! water). Pure functions that turn a car state and a goal into a `CarInput`.

use std::f32::consts::{PI, TAU};

use bevy::math::{IVec2, Vec2};

use super::physics::{CarInput, CarState};
use crate::city::island::IslandPlan;
use crate::city::island::roads::LaneSpot;
use crate::city::layout::{BLOCK, Dir, Light, ROAD_HALF, lane_point};
use crate::util::rng::Rng;

pub fn wrap_angle(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

/// Steers towards `target`, slowing down for sharp turns.
pub fn seek(state: &CarState, target: Vec2, cruise: f32) -> CarInput {
    let to = target - state.pos;
    let desired = to.y.atan2(to.x);
    let diff = wrap_angle(desired - state.heading);
    let sharpness = diff.abs() / PI;
    let target_speed = cruise * (1.0 - sharpness * 1.6).max(0.25);
    let speed = state.forward_speed();
    CarInput {
        throttle: ((target_speed - speed) / 25.0).clamp(-1.0, 1.0),
        steer: (diff * 2.4).clamp(-1.0, 1.0),
        handbrake: false,
    }
}

/// Index of the next road line crossed when travelling `dir` from `along`
/// (a coordinate on the travel axis).
pub fn next_crossing(dir: Dir, along: f32) -> i32 {
    let cell = along / BLOCK;
    match dir {
        Dir::North | Dir::East => cell.floor() as i32 + 1,
        Dir::South | Dir::West => cell.ceil() as i32 - 1,
    }
}

fn axis(dir: Dir, p: Vec2) -> f32 {
    if dir.is_vertical() { p.y } else { p.x }
}

/// A traffic car's route state.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub dir: Dir,
    /// The road line the car travels on.
    pub road: i32,
    /// The road line it will cross next.
    pub crossing: i32,
    /// Set while turning: the point just past the intersection on the new lane.
    pub exit: Option<Vec2>,
}

impl Route {
    pub fn new(dir: Dir, road: i32, pos: Vec2) -> Self {
        Self { dir, road, crossing: next_crossing(dir, axis(dir, pos)), exit: None }
    }

    /// The node of the next crossing.
    pub fn node(&self) -> IVec2 {
        IslandPlan::lane_node(self.dir, self.road, self.crossing)
    }

    /// The point on the lane where it meets the next crossing.
    pub fn crossing_point(&self) -> Vec2 {
        lane_point(self.dir, self.road, self.crossing as f32 * BLOCK)
    }

    pub fn target(&self) -> Vec2 {
        self.exit.unwrap_or_else(|| self.crossing_point())
    }

    /// True if the road it is on now (up to the next crossing) exists.
    pub fn on_plan(&self, plan: &IslandPlan) -> bool {
        plan.road(self.node(), self.dir.left().left()).is_some()
    }

    /// Advances the route as the car moves; picks a turn at each crossing,
    /// onto a road that exists. A dead end (or a lane off the plan) turns it round.
    pub fn update(&mut self, plan: &IslandPlan, pos: Vec2, rng: &mut Rng) {
        if let Some(exit) = self.exit {
            if pos.distance(exit) < 12.0 {
                self.exit = None;
            }
            return;
        }
        if pos.distance(self.crossing_point()) < 18.0 {
            self.choose_turn(plan, rng);
        }
    }

    fn choose_turn(&mut self, plan: &IslandPlan, rng: &mut Rng) {
        let at = self.node();
        let options: Vec<Dir> = [self.dir, self.dir, self.dir.left(), self.dir.right()].into_iter().filter(|&d| plan.road(at, d).is_some()).collect();
        // Dead end (a spur, a corner of the coast with no way on): turn around.
        let dir = if options.is_empty() { self.dir.left().left() } else { *rng.pick(&options) };
        let crossing = self.crossing;
        if dir == self.dir {
            self.crossing = step(dir, crossing);
        } else if options.is_empty() {
            self.dir = dir;
            self.crossing = step(dir, crossing);
            self.exit = Some(lane_point(dir, self.road, crossing as f32 * BLOCK));
        } else {
            let from = self.road;
            self.dir = dir;
            self.road = crossing;
            self.crossing = step(dir, from);
            let past = from as f32 * BLOCK + axis(dir, dir.vec()) * (ROAD_HALF + 6.0);
            self.exit = Some(lane_point(dir, crossing, past));
        }
    }
}

/// Distance from the stop line within which a car reacts to a signal.
const STOP_LOOKAHEAD: f32 = 46.0;
/// Closer than this on yellow, a car goes through rather than slam the brakes.
const YELLOW_COMMIT: f32 = 12.0;

/// How far ahead the stop line of the next crossing is, if it has signals
/// (only real crossings do) and the car must stop there for `light`. A car
/// already turning through one never stops.
pub fn stop_distance(plan: &IslandPlan, route: &Route, pos: Vec2, light: Light) -> Option<f32> {
    if route.exit.is_some() || light == Light::Green || !plan.signalled(route.node()) {
        return None;
    }
    let to_line = (route.crossing_point() - pos).dot(route.dir.vec()) - (ROAD_HALF + 3.0);
    let commit = if light == Light::Yellow { YELLOW_COMMIT } else { 0.0 };
    (to_line > commit && to_line < STOP_LOOKAHEAD).then_some(to_line)
}

/// Throttle that brings the car to rest `distance` ahead.
pub fn brake_for(state: &CarState, distance: f32) -> f32 {
    let wanted = (distance - 2.0).max(0.0) * 1.6;
    ((wanted - state.forward_speed()) / 20.0).clamp(-1.0, 0.0)
}

fn step(dir: Dir, line: i32) -> i32 {
    match dir {
        Dir::North | Dir::East => line + 1,
        Dir::South | Dir::West => line - 1,
    }
}

/// Where a police car should drive to reach `goal` along the roads; never
/// onto a quay or into the water, even for a goal there.
pub fn police_target(plan: &IslandPlan, pos: Vec2, goal: Vec2) -> Vec2 {
    let goal = plan.ashore(goal);
    if pos.distance(goal) < 110.0 && plan.dry_line(pos, goal) {
        return goal;
    }
    plan.route_step(pos, goal)
}

/// How far from the water's edge a goal on foot stays (a person is 3 across).
const FOOT_DRY: f32 = 6.0;

/// Where someone on foot (an officer going round the blocks) heads to reach
/// `goal` along the roads. Unlike a car they may step onto a quay, but never
/// into the water: a goal in the water is the quay where a swimmer there climbs out.
pub fn foot_target(plan: &IslandPlan, pos: Vec2, goal: Vec2) -> Vec2 {
    let goal = if plan.is_water(goal) {
        plan.climb_out(goal, |_| true)
    } else {
        // Right at the edge: a step back from it.
        Dir::ALL.iter().find(|d| plan.is_water(goal + d.vec() * FOOT_DRY)).map_or(goal, |d| goal - d.vec() * FOOT_DRY)
    };
    if pos.distance(goal) < 110.0 && plan.dry_line(pos, goal) {
        return goal;
    }
    plan.route_step(pos, goal)
}

/// A point on the roads near `around` for a cruiser searching there: along
/// one of the roads that leave the road crossing nearest it, up to most of a
/// block out.
pub fn search_spot(plan: &IslandPlan, around: Vec2, rng: &mut Rng) -> Vec2 {
    let node = plan.nearest_node(around);
    let roads: Vec<Dir> = Dir::ALL.into_iter().filter(|&d| plan.road(node, d).is_some()).collect();
    let corner = IslandPlan::node_pos(node);
    let Some(&dir) = (!roads.is_empty()).then(|| rng.pick(&roads)) else { return corner };
    corner + dir.vec() * rng.range_f32(0.0, 0.9) * BLOCK
}

/// A random lane point mid-block on a street or shore road `range` from
/// `from` that `accept` takes, in at most `tries` random draws (each one may
/// land off the roads or out of range and count as a try).
pub fn find_lane_spot(plan: &IslandPlan, rng: &mut Rng, from: Vec2, range: std::ops::Range<f32>, tries: usize, accept: impl Fn(Vec2) -> bool) -> Option<LaneSpot> {
    (0..tries).find_map(|_| plan.try_lane_spot(rng, from, range.clone(), &Dir::ALL, 1, &accept))
}

/// Seconds of pushing without moving before a car backs off.
const STUCK_AFTER: f32 = 1.0;
/// Seconds it reverses for.
const BACK_OFF: f32 = 0.8;

/// Gets a car that drives into a wall or a post and stays there unstuck: after
/// `STUCK_AFTER` seconds of throttle without moving it reverses for
/// `BACK_OFF` seconds, steering the other way, then drives on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Unstick {
    stuck: f32,
    reverse: f32,
}

impl Unstick {
    /// The input to use instead of `input` for a car at `speed`.
    pub fn drive(&mut self, input: CarInput, speed: f32, dt: f32) -> CarInput {
        if self.reverse > 0.0 {
            self.reverse -= dt;
            return CarInput { throttle: -1.0, steer: -input.steer.signum(), handbrake: false };
        }
        if input.throttle > 0.5 && speed < 5.0 {
            self.stuck += dt;
            if self.stuck > STUCK_AFTER {
                self.stuck = 0.0;
                self.reverse = BACK_OFF;
            }
        } else {
            self.stuck = 0.0;
        }
        input
    }
}

/// Police closer than this to the player's car stop routing and close in.
pub const ENGAGE: f32 = 150.0;
/// Slower than this, the player's car gets boxed in instead of rammed.
const BOX_SPEED: f32 = 40.0;
/// Center distance of the front and rear box-in spots (a car is 22 long).
const BOX_GAP: f32 = 25.0;
const BOX_SIDE: f32 = 15.0;

/// Where a police car closing in on the player's car aims, and how fast.
/// `role` is its rank by distance among the cars closing in (0 = nearest).
/// A moving player gets rammed: every car aims where the player is heading.
/// A slow one gets boxed in: cars pull up at the front, the back, then the sides.
/// Goals on a quay or in the water are pulled back onto the road: police never drive into it.
pub fn police_goal(plan: &IslandPlan, role: usize, me: &CarState, player: &CarState) -> (Vec2, f32) {
    if player.vel.length() > BOX_SPEED {
        let lead = (me.pos.distance(player.pos) / 250.0).clamp(0.0, 1.0);
        return (plan.ashore(player.pos + player.vel * lead), 260.0);
    }
    let forward = player.forward();
    let right = Vec2::new(forward.y, -forward.x);
    let spot = match role {
        0 => player.pos + forward * BOX_GAP,
        1 => player.pos - forward * BOX_GAP,
        n => player.pos + right * BOX_SIDE * if n % 2 == 0 { 1.0 } else { -1.0 },
    };
    // Slow down on the way in and stop on the spot.
    let spot = plan.ashore(spot);
    let cruise = ((me.pos.distance(spot) - 4.0) * 2.0).clamp(0.0, 200.0);
    (spot, cruise)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::layout::LANE;
    use crate::vehicle::physics::{CarSpec, step as drive};

    fn plan() -> &'static IslandPlan {
        &crate::city::test_island().plan
    }

    /// A signalled crossing with signalled crossings all round it, deep in the island.
    fn inland_node() -> IVec2 {
        let plan = plan();
        let middle = plan.world_size() / 2.0;
        let inland = |n: IVec2| Dir::ALL.iter().all(|d| plan.signalled(n + d.vec().as_ivec2())) && plan.signalled(n);
        plan.nodes().iter().filter(|&n| inland(n)).min_by(|a, b| IslandPlan::node_pos(*a).distance(middle).total_cmp(&IslandPlan::node_pos(*b).distance(middle))).unwrap()
    }

    /// Driving north towards crossing `node`, the stop line `gap` ahead.
    fn route_towards(node: IVec2, gap: f32) -> (Route, Vec2) {
        let line_y = node.y as f32 * BLOCK - ROAD_HALF - 3.0;
        let pos = lane_point(Dir::North, node.x, line_y - gap);
        let route = Route::new(Dir::North, node.x, pos);
        assert_eq!(route.node(), node);
        (route, pos)
    }

    #[test]
    fn traffic_stops_on_red_before_the_line() {
        let (route, pos) = route_towards(inland_node(), 20.0);
        let d = stop_distance(plan(), &route, pos, Light::Red).expect("must stop on red");
        assert!((d - 20.0).abs() < 0.01);
        assert_eq!(stop_distance(plan(), &route, pos, Light::Green), None);
    }

    #[test]
    fn yellow_close_to_the_line_goes_through() {
        let n = inland_node();
        let (route, pos) = route_towards(n, 30.0);
        assert!(stop_distance(plan(), &route, pos, Light::Yellow).is_some());
        let (route, pos) = route_towards(n, 6.0);
        assert_eq!(stop_distance(plan(), &route, pos, Light::Yellow), None);
    }

    #[test]
    fn cars_past_the_line_or_far_away_keep_going() {
        let n = inland_node();
        let (route, pos) = route_towards(n, -4.0);
        assert_eq!(stop_distance(plan(), &route, pos, Light::Red), None);
        let (route, pos) = route_towards(n, 90.0);
        assert_eq!(stop_distance(plan(), &route, pos, Light::Red), None);
    }

    #[test]
    fn only_signalled_crossings_stop_traffic() {
        let plan = plan();
        let mut unsignalled = 0;
        for node in plan.nodes().iter() {
            // Every crossing a northbound lane reaches.
            if plan.road(node, Dir::South).is_none() {
                continue;
            }
            let (route, pos) = route_towards(node, 20.0);
            let stops = stop_distance(plan, &route, pos, Light::Red).is_some();
            assert_eq!(stops, plan.signalled(node), "{node}: degree {}", plan.degree(node));
            unsignalled += usize::from(!stops);
        }
        assert!(unsignalled > 20, "shore roads, corners and bridge ends have no signals: {unsignalled}");
    }

    #[test]
    fn braking_never_accelerates() {
        let state = CarState { pos: Vec2::ZERO, heading: 0.0, vel: Vec2::new(60.0, 0.0) };
        assert!(brake_for(&state, 5.0) < 0.0);
        assert!(brake_for(&state, 200.0) <= 0.0);
    }

    #[test]
    fn wrap_angle_stays_in_range() {
        assert!((wrap_angle(3.0 * PI) - PI).abs() < 1e-4 || (wrap_angle(3.0 * PI) + PI).abs() < 1e-4);
        assert!((wrap_angle(0.5) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn next_crossing_is_ahead() {
        assert_eq!(next_crossing(Dir::North, 1.5 * BLOCK), 2);
        assert_eq!(next_crossing(Dir::South, 1.5 * BLOCK), 1);
        assert_eq!(next_crossing(Dir::East, 0.1), 1);
    }

    #[test]
    fn seek_turns_towards_a_target_on_the_left() {
        let state = CarState::new(Vec2::ZERO, 0.0);
        let input = seek(&state, Vec2::new(10.0, 50.0), 100.0);
        assert!(input.steer > 0.0 && input.throttle > 0.0);
    }

    /// A lane start on every road of the island, every way it runs, a few of them.
    fn lane_starts(every: usize) -> Vec<(Dir, i32, Vec2)> {
        let plan = plan();
        let mut out = Vec::new();
        for (i, s) in plan.segments().into_iter().enumerate().filter(|(i, _)| i % every == 0) {
            let dir = match (s.horizontal(), i % 2 == 0) {
                (true, true) => Dir::East,
                (true, false) => Dir::West,
                (false, true) => Dir::North,
                (false, false) => Dir::South,
            };
            let (road, along) = if s.horizontal() { (s.a.y, s.a.x) } else { (s.a.x, s.a.y) };
            out.push((dir, road, lane_point(dir, road, (along as f32 + 0.5) * BLOCK)));
        }
        out
    }

    #[test]
    fn traffic_routes_never_use_a_missing_segment_or_the_water() {
        // Random walks over the whole island: crossing to crossing, thousands of turns.
        let plan = plan();
        let mut turns = 0;
        let mut bridges = 0;
        for (seed, (dir, road, start)) in lane_starts(7).into_iter().enumerate() {
            let mut rng = Rng::new(seed as u64);
            let mut route = Route::new(dir, road, start);
            assert!(route.on_plan(plan), "starts off the plan: {route:?}");
            for _ in 0..200 {
                let before = (route.dir, route.road, route.crossing);
                let pos = route.exit.unwrap_or_else(|| route.crossing_point());
                route.update(plan, pos, &mut rng);
                turns += usize::from(before != (route.dir, route.road, route.crossing));
                assert!(route.on_plan(plan), "drove onto a missing segment: {route:?}");
                let target = route.target();
                assert!(plan.on_road(target) && !plan.is_water(target), "aims off the road at {target}");
                bridges += usize::from(plan.road_at(target) == Some(crate::city::island::RoadKind::Bridge));
            }
        }
        assert!(turns > 5000, "{turns} crossings");
        assert!(bridges > 0, "traffic crosses the bridges like any road");
    }

    #[test]
    fn traffic_drives_round_the_island_on_its_roads() {
        let plan = plan();
        let dt = 1.0 / 60.0;
        let mut crossings = 0;
        for (seed, (dir, road, start)) in lane_starts(53).into_iter().enumerate() {
            let mut rng = Rng::new(seed as u64 + 9);
            let mut state = CarState::new(start, dir.vec().to_angle());
            let mut route = Route::new(dir, road, start);
            let mut last = route.crossing;
            for _ in 0..60 * 40 {
                route.update(plan, state.pos, &mut rng);
                if route.crossing != last {
                    crossings += 1;
                    last = route.crossing;
                }
                state = drive(state, seek(&state, route.target(), 85.0), &CarSpec::CIVILIAN, dt);
                assert!(plan.on_road(state.pos), "left the road at {} ({route:?})", state.pos);
                assert!(!plan.is_water(state.pos), "drove into the water at {}", state.pos);
            }
        }
        assert!(crossings >= 5 * lane_starts(53).len(), "only crossed {crossings} crossings");
    }

    /// Follows `target` from `from` in steps of 4 like a car would, for at most
    /// `steps`; returns where it got to. Every point is checked by `check`.
    fn follow(from: Vec2, steps: usize, target: impl Fn(Vec2) -> Vec2, check: impl Fn(Vec2)) -> Vec2 {
        let mut p = from;
        for _ in 0..steps {
            let goal = target(p);
            check(goal);
            p += (goal - p).clamp_length_max(4.0);
            check(p);
        }
        p
    }

    #[test]
    fn police_route_over_the_roads_to_any_goal_bridges_included() {
        let plan = plan();
        let island = crate::city::test_island();
        let islet = IslandPlan::node_pos(plan.nearest_node(plan.islet.world().center())) + Vec2::new(LANE, 0.0);
        let goals = [island.city.garage_drop, island.contacts.teo, island.contacts.marta, islet];
        for (i, &from) in goals.iter().enumerate() {
            for &goal in &goals[i + 1..] {
                let end = follow(from, 6000, |p| police_target(plan, p, goal), |p| {
                    assert!(!plan.is_water(p), "{from} -> {goal}: in the water at {p}");
                });
                assert!(end.distance(goal) < 1.0, "{from} -> {goal}: stopped at {end}");
            }
        }
    }

    #[test]
    fn police_route_along_roads_towards_the_goal() {
        let plan = plan();
        let n = inland_node();
        let pos = IslandPlan::node_pos(n);
        // A goal four crossings up the road: the next crossing towards it.
        let path = plan.path(n, n + IVec2::new(0, 4)).unwrap();
        let goal = IslandPlan::node_pos(n + IVec2::new(0, 4)) + Vec2::new(LANE, 40.0);
        assert_eq!(police_target(plan, pos, goal), IslandPlan::node_pos(path[1]));
        // Close by, the goal itself.
        let close = pos + Vec2::new(LANE, 60.0);
        assert_eq!(police_target(plan, pos, close), close);
    }

    #[test]
    fn police_never_aim_into_the_water() {
        let plan = plan();
        for toward in Dir::ALL {
            let edge = plan.quay_edges(toward)[1];
            let out = toward.vec();
            let swimmer = edge + out * 40.0;
            assert!(plan.is_water(swimmer));
            let road = edge - out * crate::city::island::SHORE;
            for from in [road, road - out * 20.0, road - out * BLOCK, road + out.perp() * 300.0] {
                let target = police_target(plan, from, swimmer);
                assert!(!plan.is_water(target) && plan.on_road(target), "{toward:?} from {from}: {target}");
            }
            // Ramming a car heading off the quay, or boxing in one sitting at the edge.
            let me = CarState::new(road, 0.0);
            let mut player = CarState::new(edge - out * 4.0, out.to_angle());
            player.vel = out * 200.0;
            assert!(!plan.is_water(police_goal(plan, 0, &me, &player).0));
            player.vel = Vec2::ZERO;
            for role in 0..4 {
                assert!(!plan.is_water(police_goal(plan, role, &me, &player).0), "{toward:?} role {role}");
            }
        }
    }

    #[test]
    fn people_on_foot_walk_onto_any_quay_but_never_into_the_water() {
        let plan = plan();
        for toward in Dir::ALL {
            let edge = plan.quay_edges(toward)[2];
            let out = toward.vec();
            let on_the_quay = edge - out * 12.0;
            assert!(plan.on_quay(on_the_quay));
            let road = edge - out * crate::city::island::SHORE;
            // Close by, the goal is the player where they stand, not the road edge.
            assert_eq!(foot_target(plan, road + out * 10.0, on_the_quay), on_the_quay);
            // From blocks away, walking the route gets all the way there.
            let island = crate::city::test_island();
            for from in [island.city.garage_drop, island.contacts.teo, island.contacts.marta] {
                let end = follow(from, 4000, |p| foot_target(plan, p, on_the_quay), |p| assert!(!plan.is_water(p), "{toward:?} from {from}: in the water at {p}"));
                assert!(end.distance(on_the_quay) < 1.0, "{toward:?} from {from}: stopped at {end}");
            }
            // A swimmer: the goal is the dry quay by them.
            let swimmer = edge + out * 40.0;
            let goal = foot_target(plan, road, swimmer);
            assert!(plan.on_quay(goal) && !plan.is_water(goal) && goal.distance(swimmer) < 80.0, "{toward:?}: {goal}");
            // Cars still stop at the road.
            assert!(plan.on_road(police_target(plan, road + out * 10.0, on_the_quay)));
        }
    }

    #[test]
    fn a_car_pushing_against_a_wall_backs_off_then_drives_on() {
        let dt = 1.0 / 30.0;
        let ahead = CarInput { throttle: 1.0, steer: 0.4, handbrake: false };
        let mut unstick = Unstick::default();
        // Moving: left alone.
        for _ in 0..90 {
            assert_eq!(unstick.drive(ahead, 120.0, dt), ahead);
        }
        // Pushing without moving: left alone for a second, then it reverses, steering the other way.
        let inputs: Vec<CarInput> = (0..90).map(|_| unstick.drive(ahead, 1.0, dt)).collect();
        assert!(inputs[..28].iter().all(|i| *i == ahead), "waits a second");
        let back = inputs.iter().position(|i| i.throttle < 0.0).expect("backs off");
        assert!((29..=32).contains(&back), "after {back} frames");
        assert!(inputs[back].steer < 0.0, "other way");
        let reversing = inputs[back..].iter().take_while(|i| i.throttle < 0.0).count();
        assert!((22..=26).contains(&reversing), "for {reversing} frames");
        assert_eq!(inputs[back + reversing], ahead, "then drives on");
        // Braking to a stop on purpose is not being stuck.
        let mut stopping = Unstick::default();
        let brake = CarInput { throttle: 0.0, steer: 0.0, handbrake: false };
        assert!((0..90).all(|_| stopping.drive(brake, 0.0, dt) == brake));
    }

    #[test]
    fn searching_cruisers_wander_the_roads_around_the_spot() {
        let plan = plan();
        let mut rng = Rng::new(3);
        let island = crate::city::test_island();
        let shore = plan.quay_edges(Dir::West)[0];
        for around in [island.city.garage_drop, island.contacts.teo, shore + Vec2::new(30.0, 0.0), plan.islet.world().center()] {
            let spots: Vec<Vec2> = (0..40).map(|_| search_spot(plan, around, &mut rng)).collect();
            for spot in &spots {
                assert!(plan.on_road(*spot) && !plan.is_water(*spot), "{spot} off the road");
                assert!(spot.distance(around) <= 1.75 * BLOCK, "{spot} too far from {around}");
            }
            let mut apart: Vec<Vec2> = Vec::new();
            for spot in spots {
                if apart.iter().all(|a| a.distance(spot) > 30.0) {
                    apart.push(spot);
                }
            }
            assert!(apart.len() >= 6, "only {} places around {around}", apart.len());
        }
    }

    #[test]
    fn a_moving_player_is_rammed_where_they_are_heading() {
        // In the middle of a land block, where nothing is pulled ashore.
        let middle = (inland_node().as_vec2() + 0.5) * BLOCK;
        let mut player = CarState::new(middle, 0.0);
        player.vel = Vec2::new(120.0, 0.0);
        let me = CarState::new(middle - Vec2::new(0.0, 100.0), 0.0);
        let (goal, cruise) = police_goal(plan(), 0, &me, &player);
        assert!(goal.x > player.pos.x, "leads the target");
        assert_eq!(cruise, 260.0);
        // Right behind, there is nothing to lead.
        let close = CarState::new(player.pos, 0.0);
        assert_eq!(police_goal(plan(), 1, &close, &player).0, player.pos);
    }

    #[test]
    fn a_stopped_player_is_boxed_in_front_back_and_sides() {
        let middle = (inland_node().as_vec2() + 0.5) * BLOCK;
        let player = CarState::new(middle, 0.0);
        let me = CarState::new(middle - Vec2::splat(200.0), 0.0);
        let spots: Vec<Vec2> = (0..4).map(|role| police_goal(plan(), role, &me, &player).0 - player.pos).collect();
        assert!(spots[0].x > 20.0 && spots[0].y.abs() < 1e-3, "front {:?}", spots[0]);
        assert!(spots[1].x < -20.0 && spots[1].y.abs() < 1e-3, "back {:?}", spots[1]);
        assert!(spots[2].y * spots[3].y < 0.0, "both sides");
        // Fast when far, stopped on the spot.
        assert!(police_goal(plan(), 0, &me, &player).1 > 100.0);
        let there = CarState::new(player.pos + Vec2::new(BOX_GAP, 0.0), 0.0);
        assert_eq!(police_goal(plan(), 0, &there, &player).1, 0.0);
    }
}
