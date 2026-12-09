//! The city plan: a grid of roads with blocks of buildings between them.
//! Pure data, generated from a seed.

use bevy::math::{IVec2, Rect, Vec2};

use crate::util::rng::Rng;

/// Distance between road centers.
pub const BLOCK: f32 = 176.0;
pub const ROAD_HALF: f32 = 28.0;
/// Lane center offset from the road center line (right-hand traffic).
pub const LANE: f32 = 8.0;
pub const SIDEWALK: f32 = 10.0;
/// Curb-side parking offset from the road center line, clear of the lanes.
pub const PARKED: f32 = ROAD_HALF - 7.0;
/// Blocks per side; roads run on lines `0..=GRID`.
pub const GRID: i32 = 9;

pub fn city_size() -> f32 {
    GRID as f32 * BLOCK
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    North,
    East,
    South,
    West,
}

impl Dir {
    pub const ALL: [Dir; 4] = [Dir::North, Dir::East, Dir::South, Dir::West];

    pub fn vec(self) -> Vec2 {
        match self {
            Dir::North => Vec2::Y,
            Dir::East => Vec2::X,
            Dir::South => Vec2::NEG_Y,
            Dir::West => Vec2::NEG_X,
        }
    }

    pub fn left(self) -> Dir {
        match self {
            Dir::North => Dir::West,
            Dir::West => Dir::South,
            Dir::South => Dir::East,
            Dir::East => Dir::North,
        }
    }

    pub fn right(self) -> Dir {
        self.left().left().left()
    }

    pub fn is_vertical(self) -> bool {
        matches!(self, Dir::North | Dir::South)
    }
}

/// A point on the lane that travels `dir` along road line `road`, at
/// coordinate `along` on the travel axis.
pub fn lane_point(dir: Dir, road: i32, along: f32) -> Vec2 {
    let center = road as f32 * BLOCK;
    match dir {
        Dir::North => Vec2::new(center + LANE, along),
        Dir::South => Vec2::new(center - LANE, along),
        Dir::East => Vec2::new(along, center - LANE),
        Dir::West => Vec2::new(along, center + LANE),
    }
}

pub fn on_grid(line: i32) -> bool {
    (0..=GRID).contains(&line)
}

/// Nearest road line to a world coordinate.
pub fn nearest_line(coord: f32) -> i32 {
    (coord / BLOCK).round().clamp(0.0, GRID as f32) as i32
}

/// True if `p` is on a road surface.
pub fn on_road(p: Vec2) -> bool {
    let near = |c: f32| (c - nearest_line(c) as f32 * BLOCK).abs() <= ROAD_HALF;
    near(p.x) || near(p.y)
}

#[derive(Clone, Debug, PartialEq)]
pub struct BuildingSpot {
    pub rect: Rect,
    pub floors: usize,
    pub seed: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LampSpot {
    pub pos: Vec2,
    /// The way the lamp arm reaches (towards the road).
    pub facing: Dir,
}

/// One full signal cycle in seconds: north/south green, yellow, then east/west.
pub const SIGNAL_CYCLE: f32 = 16.0;
const GREEN: f32 = 6.5;
const YELLOW: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    Green = 0,
    Yellow = 1,
    Red = 2,
}

/// The light shown to traffic on one axis at `t` seconds into the cycle.
pub fn signal_light(vertical: bool, t: f32) -> Light {
    let half = SIGNAL_CYCLE / 2.0;
    let local = if vertical { t } else { (t + half) % SIGNAL_CYCLE };
    if local < GREEN {
        Light::Green
    } else if local < GREEN + YELLOW {
        Light::Yellow
    } else {
        Light::Red
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    Palm,
    Bin,
    Hydrant,
    NewsBox,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PropSpot {
    pub kind: PropKind,
    pub pos: Vec2,
    pub seed: u64,
}

/// A traffic signal on an intersection corner.
#[derive(Clone, Debug, PartialEq)]
pub struct SignalSpot {
    pub pos: Vec2,
    /// Heading of the model; its arm reaches to the model's right, over the road.
    pub heading: f32,
    /// Controls north/south traffic (else east/west).
    pub vertical: bool,
}

/// A weapon cache on a sidewalk: a crate of rockets or of grenades.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CacheSpot {
    pub pos: Vec2,
    pub rockets: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParkingSpot {
    pub pos: Vec2,
    pub heading: f32,
}

#[derive(Clone, Debug)]
pub struct CityLayout {
    pub buildings: Vec<BuildingSpot>,
    pub lamps: Vec<LampSpot>,
    pub props: Vec<PropSpot>,
    pub signals: Vec<SignalSpot>,
    pub parking: Vec<ParkingSpot>,
    pub caches: Vec<CacheSpot>,
    /// Where stolen cars are dropped off (on the road, in front of the garage).
    pub garage_drop: Vec2,
    pub garage_rect: Rect,
    pub player_start: Vec2,
    /// City edge walls, outside the outermost roads.
    pub bounds: [Rect; 4],
}

impl CityLayout {
    /// Every rectangle cars and people collide with.
    pub fn walls(&self) -> Vec<Rect> {
        // One solid wall per block around all of its buildings: the alleys
        // between them are too narrow for cars and nobody should walk them.
        let mut blocks: Vec<(IVec2, Rect)> = Vec::new();
        for rect in self.buildings.iter().map(|b| b.rect).chain([self.garage_rect]) {
            let block = (rect.center() / BLOCK).floor().as_ivec2();
            match blocks.iter_mut().find(|(b, _)| *b == block) {
                Some((_, wall)) => *wall = wall.union(rect),
                None => blocks.push((block, rect)),
            }
        }
        let mut walls: Vec<Rect> = blocks.into_iter().map(|(_, wall)| wall).collect();
        let post = |p: Vec2, half: f32| Rect::from_center_half_size(p, Vec2::splat(half));
        walls.extend(self.lamps.iter().map(|l| post(l.pos, 1.5)));
        walls.extend(self.signals.iter().map(|s| post(s.pos, 1.5)));
        walls.extend(self.props.iter().map(|p| post(p.pos, if p.kind == PropKind::Palm { 2.0 } else { 1.5 })));
        walls.extend(self.bounds);
        walls
    }

    pub fn generate(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let inset = ROAD_HALF + SIDEWALK;
        let garage_block = (GRID / 2, GRID / 2 - 1);
        let mut buildings = Vec::new();
        let mut parking = Vec::new();
        let mut garage_rect = Rect::default();

        for bx in 0..GRID {
            for by in 0..GRID {
                let lot = Rect::new(
                    bx as f32 * BLOCK + inset,
                    by as f32 * BLOCK + inset,
                    (bx + 1) as f32 * BLOCK - inset,
                    (by + 1) as f32 * BLOCK - inset,
                );
                if (bx, by) == garage_block {
                    // The garage: a low wide building with its door on the south road.
                    garage_rect = Rect::new(lot.min.x + 16.0, lot.min.y, lot.max.x - 16.0, lot.min.y + 70.0);
                    buildings.push(BuildingSpot {
                        rect: Rect::new(lot.min.x, lot.min.y + 78.0, lot.max.x, lot.max.y),
                        floors: 8,
                        seed: rng.next_u64(),
                    });
                    continue;
                }
                if rng.chance(0.12) {
                    parking.extend(parking_lot(lot, &mut rng));
                    continue;
                }
                split_lot(lot, &mut rng, &mut buildings);
            }
        }

        let lamps = lamps_along_roads();
        let props = props_along_roads(&mut rng);
        let signals = signals_at_intersections();
        parking.extend(curb_parking(&mut rng));

        let garage_center_x = garage_rect.center().x;
        let garage_drop = Vec2::new(garage_center_x, garage_block.1 as f32 * BLOCK + LANE);
        let player_start = garage_drop + Vec2::new(-40.0, -ROAD_HALF - 4.0);

        let size = city_size();
        let edge = ROAD_HALF + 2.0;
        let thick = 200.0;
        let bounds = [
            Rect::new(-edge - thick, -thick, -edge, size + thick),
            Rect::new(size + edge, -thick, size + edge + thick, size + thick),
            Rect::new(-thick, -edge - thick, size + thick, -edge),
            Rect::new(-thick, size + edge, size + thick, size + edge + thick),
        ];

        let caches = cache_spots();
        Self { buildings, lamps, props, signals, parking, caches, garage_drop, garage_rect, player_start, bounds }
    }
}

/// Weapon caches spread over the city, mid-block on the sidewalk along a
/// block's south side (in front of its buildings, so the camera sees them)
/// where no lamp, palm or corner prop stands: one near the start, the rest
/// far apart. Rockets and grenades alternate.
pub fn cache_spots() -> Vec<CacheSpot> {
    const BLOCKS: [(i32, i32); 7] = [(3, 3), (5, 5), (1, 1), (7, 7), (1, 6), (7, 1), (4, 6)];
    let curb = ROAD_HALF + SIDEWALK / 2.0;
    BLOCKS
        .iter()
        .enumerate()
        .map(|(i, &(bx, by))| CacheSpot { pos: Vec2::new((bx as f32 + 0.5) * BLOCK, by as f32 * BLOCK + curb), rockets: i % 2 == 0 })
        .collect()
}

/// Splits a lot into one, two or four buildings with alleys between them.
fn split_lot(lot: Rect, rng: &mut Rng, out: &mut Vec<BuildingSpot>) {
    const ALLEY: f32 = 6.0;
    let mut push = |rect: Rect, rng: &mut Rng| {
        let tall = rng.chance(0.2);
        let floors = if tall { rng.range_i32(11, 16) } else { rng.range_i32(4, 8) } as usize;
        out.push(BuildingSpot { rect, floors, seed: rng.next_u64() });
    };
    let mid = lot.center();
    match rng.range_i32(0, 3) {
        0 => push(lot, rng),
        1 => {
            push(Rect::new(lot.min.x, lot.min.y, mid.x - ALLEY / 2.0, lot.max.y), rng);
            push(Rect::new(mid.x + ALLEY / 2.0, lot.min.y, lot.max.x, lot.max.y), rng);
        }
        2 => {
            push(Rect::new(lot.min.x, lot.min.y, lot.max.x, mid.y - ALLEY / 2.0), rng);
            push(Rect::new(lot.min.x, mid.y + ALLEY / 2.0, lot.max.x, lot.max.y), rng);
        }
        _ => {
            let half = ALLEY / 2.0;
            push(Rect::new(lot.min.x, lot.min.y, mid.x - half, mid.y - half), rng);
            push(Rect::new(mid.x + half, lot.min.y, lot.max.x, mid.y - half), rng);
            push(Rect::new(lot.min.x, mid.y + half, mid.x - half, lot.max.y), rng);
            push(Rect::new(mid.x + half, mid.y + half, lot.max.x, lot.max.y), rng);
        }
    }
}

fn parking_lot(lot: Rect, rng: &mut Rng) -> Vec<ParkingSpot> {
    let mut spots = Vec::new();
    let mut x = lot.min.x + 14.0;
    while x < lot.max.x - 10.0 {
        for y in [lot.min.y + 20.0, lot.max.y - 20.0] {
            if rng.chance(0.55) {
                let heading = if y < lot.center().y { std::f32::consts::FRAC_PI_2 } else { -std::f32::consts::FRAC_PI_2 };
                spots.push(ParkingSpot { pos: Vec2::new(x, y), heading });
            }
        }
        x += 18.0;
    }
    spots
}

/// Cars parked along the curb of horizontal roads, mid-block, facing traffic direction.
fn curb_parking(rng: &mut Rng) -> Vec<ParkingSpot> {
    let mut spots = Vec::new();
    for road in 1..GRID {
        for block in 0..GRID {
            if !rng.chance(0.3) {
                continue;
            }
            let x = block as f32 * BLOCK + BLOCK / 2.0 + rng.range_f32(-30.0, 30.0);
            let (y, heading) = if rng.chance(0.5) {
                (road as f32 * BLOCK - PARKED, 0.0)
            } else {
                (road as f32 * BLOCK + PARKED, std::f32::consts::PI)
            };
            spots.push(ParkingSpot { pos: Vec2::new(x, y), heading });
        }
    }
    spots
}

/// Palms on the sidewalks opposite the lamps, street furniture near corners.
fn props_along_roads(rng: &mut Rng) -> Vec<PropSpot> {
    let mut props = Vec::new();
    let curb = ROAD_HALF + 4.0;
    let mut push = |kind, pos, rng: &mut Rng| props.push(PropSpot { kind, pos, seed: rng.next_u64() });
    for line in 0..=GRID {
        let c = line as f32 * BLOCK;
        for block in 0..GRID {
            for t in [0.3, 0.75] {
                let along = (block as f32 + t) * BLOCK;
                if line < GRID && rng.chance(0.6) {
                    push(PropKind::Palm, Vec2::new(along, c + curb), rng);
                }
                if line > 0 && rng.chance(0.6) {
                    push(PropKind::Palm, Vec2::new(c - curb, along), rng);
                }
            }
            let corner = (block as f32 + if rng.chance(0.5) { 0.2 } else { 0.8 }) * BLOCK;
            let kind = *rng.pick(&[PropKind::Bin, PropKind::Hydrant, PropKind::NewsBox]);
            if line > 0 && rng.chance(0.7) {
                push(kind, Vec2::new(corner, c - curb), rng);
            }
        }
    }
    props
}

/// Four signals per inner intersection, one on each corner, arms over the road.
fn signals_at_intersections() -> Vec<SignalSpot> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let curb = ROAD_HALF + 4.0;
    let mut signals = Vec::new();
    for i in 1..GRID {
        for j in 1..GRID {
            let c = Vec2::new(i as f32, j as f32) * BLOCK;
            signals.push(SignalSpot { pos: c + Vec2::new(-curb, -curb), heading: FRAC_PI_2, vertical: true });
            signals.push(SignalSpot { pos: c + Vec2::new(curb, curb), heading: -FRAC_PI_2, vertical: true });
            signals.push(SignalSpot { pos: c + Vec2::new(-curb, curb), heading: PI, vertical: false });
            signals.push(SignalSpot { pos: c + Vec2::new(curb, -curb), heading: 0.0, vertical: false });
        }
    }
    signals
}

/// Lamps on the sidewalks, two per block side, arms reaching over the road.
fn lamps_along_roads() -> Vec<LampSpot> {
    let mut lamps = Vec::new();
    let curb = ROAD_HALF + 4.0;
    for line in 0..=GRID {
        let c = line as f32 * BLOCK;
        for block in 0..GRID {
            for t in [0.3, 0.75] {
                let along = (block as f32 + t) * BLOCK;
                // Horizontal road: lamp south of it facing north.
                if line > 0 {
                    lamps.push(LampSpot { pos: Vec2::new(along, c - curb), facing: Dir::North });
                }
                // Vertical road: lamp east of it facing west.
                if line < GRID {
                    lamps.push(LampSpot { pos: Vec2::new(c + curb, along), facing: Dir::West });
                }
            }
        }
    }
    lamps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_deterministic_for_a_seed() {
        let (a, b) = (CityLayout::generate(42), CityLayout::generate(42));
        assert_eq!(a.buildings, b.buildings);
        assert_eq!(a.parking, b.parking);
    }

    #[test]
    fn no_building_blocks_a_road() {
        let city = CityLayout::generate(42);
        for building in &city.buildings {
            for corner in [building.rect.min, building.rect.max] {
                assert!(!on_road(corner), "building corner {corner} lies on a road");
            }
        }
    }

    #[test]
    fn lanes_are_on_the_road_and_right_hand() {
        let north = lane_point(Dir::North, 2, 100.0);
        let south = lane_point(Dir::South, 2, 100.0);
        assert!(on_road(north) && on_road(south));
        assert!(north.x > south.x, "northbound traffic keeps right (east)");
        let east = lane_point(Dir::East, 2, 100.0);
        assert!(east.y < 2.0 * BLOCK, "eastbound traffic keeps right (south)");
    }

    #[test]
    fn the_drop_off_and_player_start_are_reachable() {
        let city = CityLayout::generate(42);
        let walls = city.walls();
        for p in [city.garage_drop, city.player_start] {
            assert!(walls.iter().all(|w| !w.contains(p)), "{p} is inside a wall");
        }
        assert!(on_road(city.garage_drop));
    }

    #[test]
    fn lamps_stand_on_sidewalks() {
        for lamp in CityLayout::generate(42).lamps {
            assert!(!on_road(lamp.pos), "lamp at {} is on a road", lamp.pos);
        }
    }

    #[test]
    fn alleys_between_buildings_are_walled_off() {
        let city = CityLayout::generate(42);
        let walls = city.walls();
        let inside = |p: Vec2| walls.iter().any(|w| w.contains(p));
        let mut alleys = 0;
        for a in &city.buildings {
            for b in &city.buildings {
                // Two buildings of one block side by side: the strip between them.
                let same_block = (a.rect.center() / BLOCK).floor() == (b.rect.center() / BLOCK).floor();
                if same_block && a != b && a.rect.max.x <= b.rect.min.x && a.rect.min.y == b.rect.min.y {
                    let mid = Vec2::new((a.rect.max.x + b.rect.min.x) / 2.0, a.rect.center().y);
                    assert!(inside(mid), "alley at {mid} is open");
                    alleys += 1;
                }
            }
        }
        assert!(alleys > 0, "the city should have alleys to check");
        for p in city.parking.iter().map(|p| p.pos).chain([city.player_start, city.garage_drop]) {
            assert!(!inside(p), "{p} is walled in");
        }
    }

    #[test]
    fn props_and_signals_stand_on_sidewalks() {
        let city = CityLayout::generate(42);
        assert!(!city.props.is_empty() && !city.signals.is_empty());
        for p in city.props.iter().map(|p| p.pos).chain(city.signals.iter().map(|s| s.pos)) {
            assert!(!on_road(p), "{p} is on a road");
            assert!(city.buildings.iter().all(|b| !b.rect.contains(p)), "{p} is inside a building");
        }
    }

    #[test]
    fn weapon_caches_sit_on_clear_sidewalks() {
        let city = CityLayout::generate(42);
        assert!(city.caches.len() >= 4);
        assert!(city.caches.iter().any(|c| c.rockets) && city.caches.iter().any(|c| !c.rockets));
        let walls = city.walls();
        let near_props = city.props.iter().map(|p| p.pos).chain(city.lamps.iter().map(|l| l.pos)).chain(city.signals.iter().map(|s| s.pos));
        let near_props: Vec<Vec2> = near_props.collect();
        for cache in &city.caches {
            let p = cache.pos;
            assert!(!on_road(p), "{p} is on a road");
            // The crate (about 8 x 6) and the reach around it stay out of every wall.
            let footprint = Rect::from_center_half_size(p, Vec2::new(5.0, 4.0));
            assert!(walls.iter().all(|w| w.intersect(footprint).is_empty()), "{p} touches a wall");
            assert!(near_props.iter().all(|q| q.distance(p) > 8.0), "{p} is on top of street furniture");
            assert!(city.parking.iter().all(|s| s.pos.distance(p) > 10.0), "{p} is under a parked car");
            // In front of the buildings of its block: none stands south of it.
            let block = (p / BLOCK).floor();
            let own = city.buildings.iter().map(|b| b.rect).chain([city.garage_rect]).filter(|r| (r.center() / BLOCK).floor() == block);
            assert!(own.into_iter().all(|r| p.y < r.min.y), "{p} is behind a building of its block");
        }
        for (i, a) in city.caches.iter().enumerate() {
            assert!(city.caches[i + 1..].iter().all(|b| b.pos.distance(a.pos) > BLOCK), "caches are spread out");
        }
    }

    #[test]
    fn parked_cars_stay_clear_of_the_lanes() {
        let clearance = PARKED - LANE;
        assert!(clearance >= 2.0 * crate::vehicle::physics::CIRCLE_RADIUS);
    }

    #[test]
    fn crossing_traffic_never_both_has_green() {
        let mut t = 0.0;
        while t < SIGNAL_CYCLE {
            let (v, h) = (signal_light(true, t), signal_light(false, t));
            assert!(v == Light::Red || h == Light::Red, "both axes moving at t={t}");
            t += 0.05;
        }
        assert_eq!(signal_light(true, 0.0), Light::Green);
        assert_eq!(signal_light(false, 0.0), Light::Red);
    }

    #[test]
    fn turning_left_four_times_comes_back() {
        for dir in Dir::ALL {
            assert_eq!(dir.left().left().left().left(), dir);
            assert_eq!(dir.left().right(), dir);
        }
    }
}
