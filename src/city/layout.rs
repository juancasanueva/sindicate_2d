//! The city's building blocks: the road grid's measures, districts and their
//! building rules, landmarks, lamps, props, signals, parking and the pieces
//! that fill a block (shared with the island, `island.rs`, which the game
//! runs on). Also today's 9×9 city (`CityLayout::generate`, the grid `GRID`
//! with the harbour water, the Cut, along its south edge): no longer what the
//! game plays, kept for its tests and as the pinned reference the island's
//! pieces were taken from. The free functions that know only that grid
//! (`on_road`, `is_water`, `on_quay`, `district_at`, ...) are its own; the
//! game asks the island's plan instead. Pure data, generated from a seed.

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
/// Blocks per side of today's 9×9 city; roads run on lines `0..=GRID`.
pub const GRID: i32 = 9;

pub fn city_size() -> f32 {
    GRID as f32 * BLOCK
}

/// The city's west, east and north walls stand this far outside the outer road lines.
pub const EDGE: f32 = ROAD_HALF + 2.0;
/// Width of the quay between the southern road (line 0) and the water.
pub const QUAY: f32 = 48.0;
/// The quay's edge over the water: south of it lies the Cut.
pub const QUAY_EDGE: f32 = -(ROAD_HALF + QUAY);
/// Width of the Cut, the harbour canal along the south of the city.
pub const WATER_WIDTH: f32 = 240.0;
/// The far bank of the Cut, where the city ends to the south.
pub const FAR_BANK: f32 = QUAY_EDGE - WATER_WIDTH;
/// How far a harbour crane's jib reaches out over the water past its footprint.
pub const CRANE_REACH: f32 = 72.0;

/// The water cars can reach: the Cut between the quay and the far bank.
pub fn water() -> Rect {
    Rect::new(-EDGE, FAR_BANK, city_size() + EDGE, QUAY_EDGE)
}

/// What people on foot bump into: every wall, and the water (only a swimmer
/// is ever in the Cut).
pub fn foot_walls(layout: &CityLayout) -> Vec<Rect> {
    let mut walls = layout.walls();
    walls.push(water());
    walls
}

/// True if `p` is in the Cut (strictly past the quay edge).
pub fn is_water(p: Vec2) -> bool {
    let w = water();
    p.y < w.max.y && p.y > w.min.y && p.x >= w.min.x && p.x <= w.max.x
}

/// True if the ground at `p` shows water: the Cut, which also runs on past the
/// quay's ends outside the city walls.
pub fn shows_water(p: Vec2) -> bool {
    let past_quay = p.x < -EDGE || p.x > city_size() + EDGE;
    p.y > FAR_BANK && (p.y < QUAY_EDGE || (past_quay && p.y < -ROAD_HALF))
}

/// True if `p` is on the quay (between road 0 and the water, inside the walls).
pub fn on_quay(p: Vec2) -> bool {
    p.y >= QUAY_EDGE && p.y < -ROAD_HALF && (-EDGE..=city_size() + EDGE).contains(&p.x)
}

/// A goal moved out of the water onto the southern road, for drivers that must
/// never head into the Cut.
pub fn ashore(p: Vec2) -> Vec2 {
    Vec2::new(p.x, p.y.max(-ROAD_HALF / 2.0))
}

/// The city's districts, each with its own buildings, signs and street furniture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum District {
    /// Downtown: glass towers, rooftop masts, plenty of neon.
    Glasshill,
    /// The old quarter: low brick tenements, few signs.
    KettleRow,
    /// The market strip: shopfronts, dense neon and street stalls.
    LanternMile,
    /// The docks on the Cut: warehouses, container yards, cranes on the quay.
    Cutwater,
    /// The islet: the old quarantine station, now walled gardens and quiet
    /// stone villas under palms (only on the island).
    Saltgarden,
}

/// What a district builds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistrictRules {
    pub name: &'static str,
    pub tagline: &'static str,
    /// Floors of an ordinary building and of a tall one (inclusive ranges).
    pub floors: (i32, i32),
    pub tall_floors: (i32, i32),
    pub tall_share: f32,
    /// 0..1: how likely its buildings carry neon signs and strips.
    pub neon: f32,
    /// Share of lots left as parking, and of lots that are container yards.
    pub parking: f32,
    pub yards: f32,
    /// Weights for leaving a lot whole, splitting it in two, or in four.
    pub split: [i32; 3],
}

impl District {
    pub const ALL: [District; 5] = [District::Glasshill, District::KettleRow, District::LanternMile, District::Cutwater, District::Saltgarden];
    /// The four of today's 9×9 city.
    pub const CITY: [District; 4] = [District::Glasshill, District::KettleRow, District::LanternMile, District::Cutwater];

    pub fn rules(self) -> &'static DistrictRules {
        const GLASSHILL: DistrictRules = DistrictRules {
            name: "GLASSHILL",
            tagline: "towers, money and a lot of glass",
            floors: (8, 11),
            tall_floors: (12, 18),
            tall_share: 0.6,
            neon: 0.75,
            parking: 0.06,
            yards: 0.0,
            split: [2, 2, 0],
        };
        const KETTLE_ROW: DistrictRules = DistrictRules {
            name: "KETTLE ROW",
            tagline: "old brick and older grudges",
            floors: (3, 5),
            tall_floors: (6, 7),
            tall_share: 0.15,
            neon: 0.2,
            parking: 0.1,
            yards: 0.0,
            split: [1, 1, 2],
        };
        const LANTERN_MILE: DistrictRules = DistrictRules {
            name: "LANTERN MILE",
            tagline: "stalls, signs and noodle steam",
            floors: (3, 6),
            tall_floors: (7, 9),
            tall_share: 0.15,
            neon: 1.0,
            parking: 0.1,
            yards: 0.0,
            split: [1, 2, 1],
        };
        const CUTWATER: DistrictRules = DistrictRules {
            name: "CUTWATER DOCKS",
            tagline: "cranes, containers and the harbour",
            floors: (2, 3),
            tall_floors: (4, 4),
            tall_share: 0.15,
            neon: 0.12,
            parking: 0.1,
            yards: 0.4,
            split: [2, 2, 0],
        };
        // Low, leafy, dark and quiet.
        const SALTGARDEN: DistrictRules = DistrictRules {
            name: "SALTGARDEN",
            tagline: "walled gardens on the old quarantine isle",
            floors: (2, 3),
            tall_floors: (3, 4),
            tall_share: 0.1,
            neon: 0.05,
            parking: 0.05,
            yards: 0.0,
            split: [1, 2, 2],
        };
        match self {
            District::Glasshill => &GLASSHILL,
            District::KettleRow => &KETTLE_ROW,
            District::LanternMile => &LANTERN_MILE,
            District::Cutwater => &CUTWATER,
            District::Saltgarden => &SALTGARDEN,
        }
    }

    pub fn name(self) -> &'static str {
        self.rules().name
    }
}

/// The district of every block, north row first: G Glasshill, K Kettle Row,
/// L Lantern Mile, D Cutwater Docks (the two rows along the Cut).
const DISTRICT_MAP: [&str; GRID as usize] = [
    "KKKGGGGLL",
    "KKKGGGGLL",
    "KKKGGGGLL",
    "KKKGGGGLL",
    "KKKGGGGLL",
    "KKKLLLLLL",
    "KKKLLLLLL",
    "KKDDDDDDD",
    "DDDDDDDDD",
];

/// The district a block of today's 9×9 city belongs to; blocks off the grid take the nearest one's.
pub fn district_of_block(block: IVec2) -> District {
    let b = block.clamp(IVec2::ZERO, IVec2::splat(GRID - 1));
    match DISTRICT_MAP[(GRID - 1 - b.y) as usize].as_bytes()[b.x as usize] {
        b'G' => District::Glasshill,
        b'K' => District::KettleRow,
        b'L' => District::LanternMile,
        _ => District::Cutwater,
    }
}

/// The block a point lies in (roads count with the block north/east of their center line).
pub fn block_of(p: Vec2) -> IVec2 {
    (p / BLOCK).floor().as_ivec2()
}

pub fn district_at(p: Vec2) -> District {
    district_of_block(block_of(p))
}

/// The district someone at `p` is in, or `None` on a road: roads are where
/// districts meet, so only stepping onto a sidewalk, a lot or the quay counts.
pub fn district_entered(p: Vec2) -> Option<District> {
    (!on_road(p)).then(|| district_at(p))
}

/// Notices when someone moves into another district.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DistrictWatch {
    pub current: Option<District>,
}

impl DistrictWatch {
    /// The district just entered, once per change, given the district entered
    /// where someone stands now (`None` on a road).
    pub fn update(&mut self, here: Option<District>) -> Option<District> {
        let here = here?;
        (self.current != Some(here)).then(|| {
            self.current = Some(here);
            here
        })
    }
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

/// True for a road line of today's 9×9 city.
pub fn on_grid(line: i32) -> bool {
    (0..=GRID).contains(&line)
}

/// Nearest grid line to a world coordinate (whether a road runs on it is the
/// plan's to say).
pub fn nearest_line(coord: f32) -> i32 {
    (coord / BLOCK).round() as i32
}

/// Nearest road line of today's 9×9 city.
fn grid_line(coord: f32) -> i32 {
    nearest_line(coord).clamp(0, GRID)
}

/// True if `p` is on a road surface of today's 9×9 city. Roads end at the
/// city's edge: the quay and the water past the southern road are not road.
pub fn on_road(p: Vec2) -> bool {
    let near = |c: f32| (c - grid_line(c) as f32 * BLOCK).abs() <= ROAD_HALF;
    let span = -ROAD_HALF..=city_size() + ROAD_HALF;
    (near(p.x) && span.contains(&p.y)) || (near(p.y) && span.contains(&p.x))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildingKind {
    /// An ordinary building in its district's style.
    Block,
    /// A row of shipping containers stacked `floors` high at most.
    Containers,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BuildingSpot {
    pub rect: Rect,
    pub floors: usize,
    pub seed: u64,
    pub district: District,
    pub kind: BuildingKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandmarkKind {
    /// A harbour crane on the quay, its jib out over the Cut.
    Crane,
    /// The pirate radio mast behind Teo's station, with blinking aircraft lights.
    RadioMast,
    /// The covered market hall on Lantern Mile.
    MarketHall,
    /// A Kettle Row tenement with a wooden water tower on its roof.
    WaterTower,
}

/// A one-off structure with its own model, solid like a building.
#[derive(Clone, Debug, PartialEq)]
pub struct Landmark {
    pub kind: LandmarkKind,
    /// The solid footprint (a wall).
    pub rect: Rect,
    pub seed: u64,
}

impl Landmark {
    /// The space its model fills: the footprint, plus a crane's jib reaching
    /// south over the water.
    pub fn art_rect(&self) -> Rect {
        match self.kind {
            LandmarkKind::Crane => Rect::new(self.rect.min.x, self.rect.min.y - CRANE_REACH, self.rect.max.x, self.rect.max.y),
            _ => self.rect,
        }
    }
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
    /// A Lantern Mile street stall with a striped awning and a lamp.
    Stall,
    /// An iron mooring bollard on the quay edge.
    Bollard,
    /// Stacked wooden crates on a docks sidewalk.
    Crates,
    /// A stone garden urn with a clipped shrub, on a Saltgarden corner.
    Urn,
}

impl PropKind {
    /// Half the side of the post it collides as.
    pub fn half_size(self) -> f32 {
        match self {
            PropKind::Palm => 2.0,
            PropKind::Stall | PropKind::Crates | PropKind::Urn => 2.5,
            _ => 1.5,
        }
    }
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
    pub landmarks: Vec<Landmark>,
    /// Barges moored out in the Cut (scenery, out of a car's reach).
    pub barges: Vec<Vec2>,
    /// Where stolen cars are dropped off (on the road, in front of the garage).
    pub garage_drop: Vec2,
    pub garage_rect: Rect,
    pub player_start: Vec2,
    /// City edge walls: west, east and north outside the outermost roads, and
    /// the far bank of the Cut to the south.
    pub bounds: [Rect; 4],
    /// Other fixed walls, such as bridge railings (none in today's city).
    pub barriers: Vec<Rect>,
}

/// Landmarks standing in a block lot: the radio mast behind Teo's station in
/// the docks, the market hall on Lantern Mile, the water tower in Kettle Row.
const LOT_LANDMARKS: [(i32, i32, LandmarkKind); 3] =
    [(6, 1, LandmarkKind::RadioMast), (5, 2, LandmarkKind::MarketHall), (1, 3, LandmarkKind::WaterTower)];
/// The blocks the harbour cranes stand in front of, on the quay.
const CRANE_BLOCKS: [i32; 3] = [1, 4, 7];

/// Footprints of the harbour cranes: mid-block on the quay, clear of the road
/// and the quay edge.
pub fn crane_rects() -> Vec<Rect> {
    CRANE_BLOCKS
        .iter()
        .map(|&b| crane_rect((b as f32 + 0.5) * BLOCK, QUAY_EDGE))
        .collect()
}

/// A harbour crane's footprint centred at `x` on a quay whose edge over the
/// water (to the south) is at `quay_edge`, clear of the road and the edge.
pub fn crane_rect(x: f32, quay_edge: f32) -> Rect {
    Rect::new(x - 20.0, quay_edge + 6.0, x + 20.0, quay_edge + 36.0)
}

impl CityLayout {
    /// Every rectangle cars and people collide with.
    pub fn walls(&self) -> Vec<Rect> {
        // One solid wall per block around all of its buildings: the alleys
        // between them are too narrow for cars and nobody should walk them.
        let mut blocks: Vec<(IVec2, Rect)> = Vec::new();
        let landmarks = self.landmarks.iter().map(|l| l.rect);
        for rect in self.buildings.iter().map(|b| b.rect).chain(landmarks).chain([self.garage_rect]) {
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
        walls.extend(self.props.iter().map(|p| post(p.pos, p.kind.half_size())));
        walls.extend(self.bounds);
        walls.extend(self.barriers.iter().copied());
        walls
    }

    pub fn generate(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let inset = ROAD_HALF + SIDEWALK;
        let garage_block = (GRID / 2, GRID / 2 - 1);
        let mut buildings = Vec::new();
        let mut parking = Vec::new();
        let mut landmarks = Vec::new();
        let mut garage_rect = Rect::default();

        for bx in 0..GRID {
            for by in 0..GRID {
                let lot = Rect::new(
                    bx as f32 * BLOCK + inset,
                    by as f32 * BLOCK + inset,
                    (bx + 1) as f32 * BLOCK - inset,
                    (by + 1) as f32 * BLOCK - inset,
                );
                let district = district_of_block(IVec2::new(bx, by));
                let rules = district.rules();
                if (bx, by) == garage_block {
                    garage_rect = garage_lot(lot, district, &mut rng, &mut buildings);
                    continue;
                }
                if let Some(&(.., kind)) = LOT_LANDMARKS.iter().find(|(x, y, _)| (*x, *y) == (bx, by)) {
                    landmark_lot(kind, lot, district, &mut rng, &mut buildings, &mut landmarks);
                    continue;
                }
                if rng.chance(rules.parking) {
                    parking.extend(parking_lot(lot, &mut rng));
                    continue;
                }
                if rng.chance(rules.yards) {
                    container_yard(lot, district, &mut rng, &mut buildings);
                    continue;
                }
                split_lot(lot, district, &mut rng, &mut buildings);
            }
        }
        let cranes = crane_rects();
        landmarks.extend(cranes.iter().map(|&rect| Landmark { kind: LandmarkKind::Crane, rect, seed: rng.next_u64() }));

        let mut lamps = lamps_along_roads();
        lamps.extend(quay_lamps(&cranes));
        let mut props = props_along_roads(&mut rng);
        props.extend(quay_bollards(&cranes, &mut rng));
        let barges = vec![Vec2::new(2.9 * BLOCK, QUAY_EDGE - 104.0), Vec2::new(6.3 * BLOCK, QUAY_EDGE - 118.0)];
        let signals = signals_at_intersections();
        parking.extend(curb_parking(&mut rng));

        let garage_center_x = garage_rect.center().x;
        let garage_drop = Vec2::new(garage_center_x, garage_block.1 as f32 * BLOCK + LANE);
        let player_start = garage_drop + Vec2::new(-40.0, -ROAD_HALF - 4.0);

        let size = city_size();
        let thick = 200.0;
        // No wall along the quay: cars can drive off it into the Cut.
        let bounds = [
            Rect::new(-EDGE - thick, FAR_BANK - thick, -EDGE, size + thick),
            Rect::new(size + EDGE, FAR_BANK - thick, size + EDGE + thick, size + thick),
            Rect::new(-thick, FAR_BANK - thick, size + thick, FAR_BANK),
            Rect::new(-thick, size + EDGE, size + thick, size + EDGE + thick),
        ];

        let caches = cache_spots();
        Self {
            buildings,
            lamps,
            props,
            signals,
            parking,
            caches,
            landmarks,
            barges,
            garage_drop,
            garage_rect,
            player_start,
            bounds,
            barriers: Vec::new(),
        }
    }
}

/// Vera's garage: a low wide building with its door on the south road, and an
/// ordinary one behind it. Returns the garage's footprint.
pub(crate) fn garage_lot(lot: Rect, district: District, rng: &mut Rng, out: &mut Vec<BuildingSpot>) -> Rect {
    out.push(BuildingSpot {
        rect: Rect::new(lot.min.x, lot.min.y + 78.0, lot.max.x, lot.max.y),
        floors: 8,
        seed: rng.next_u64(),
        district,
        kind: BuildingKind::Block,
    });
    Rect::new(lot.min.x + 16.0, lot.min.y, lot.max.x - 16.0, lot.min.y + 70.0)
}

/// Fills a lot that holds a landmark, with ordinary buildings around it.
pub(crate) fn landmark_lot(kind: LandmarkKind, lot: Rect, district: District, rng: &mut Rng, out: &mut Vec<BuildingSpot>, landmarks: &mut Vec<Landmark>) {
    let rules = district.rules();
    let mut building = |rect: Rect, floors: Option<i32>, rng: &mut Rng| {
        let floors = floors.unwrap_or_else(|| rng.range_i32(rules.floors.0, rules.floors.1)) as usize;
        out.push(BuildingSpot { rect, floors, seed: rng.next_u64(), district, kind: BuildingKind::Block });
    };
    let rect = match kind {
        LandmarkKind::RadioMast => {
            // The station on the street, the mast in the yard behind it.
            building(Rect::new(lot.min.x, lot.min.y, lot.max.x, lot.min.y + 38.0), Some(3), rng);
            building(Rect::new(lot.min.x + 58.0, lot.min.y + 44.0, lot.max.x, lot.max.y), None, rng);
            Rect::new(lot.min.x, lot.min.y + 44.0, lot.min.x + 52.0, lot.max.y)
        }
        LandmarkKind::WaterTower => {
            // On the corner building the camera sees best (south-east).
            building(Rect::new(lot.min.x, lot.min.y, lot.max.x - 62.0, lot.max.y), None, rng);
            building(Rect::new(lot.max.x - 56.0, lot.min.y + 62.0, lot.max.x, lot.max.y), None, rng);
            Rect::new(lot.max.x - 56.0, lot.min.y, lot.max.x, lot.min.y + 56.0)
        }
        LandmarkKind::MarketHall | LandmarkKind::Crane => lot,
    };
    landmarks.push(Landmark { kind, rect, seed: rng.next_u64() });
}

/// Rows of stacked containers filling a docks lot, with alleys between them.
pub(crate) fn container_yard(lot: Rect, district: District, rng: &mut Rng, out: &mut Vec<BuildingSpot>) {
    const ROW: f32 = 12.0;
    const GAP: f32 = 4.0;
    let mut y = lot.min.y;
    while y + ROW <= lot.max.y {
        let rect = Rect::new(lot.min.x, y, lot.max.x, y + ROW);
        out.push(BuildingSpot { rect, floors: rng.range_i32(1, 3) as usize, seed: rng.next_u64(), district, kind: BuildingKind::Containers });
        y += ROW + GAP;
    }
}

/// Lamps along the quay edge, facing the water, clear of the cranes.
fn quay_lamps(cranes: &[Rect]) -> Vec<LampSpot> {
    let mut lamps = Vec::new();
    for block in 0..GRID {
        for t in [0.3, 0.75] {
            let x = (block as f32 + t) * BLOCK;
            if cranes.iter().all(|c| (c.center().x - x).abs() > 32.0) {
                lamps.push(LampSpot { pos: Vec2::new(x, QUAY_EDGE + 6.0), facing: Dir::South });
            }
        }
    }
    lamps
}

/// Mooring bollards along the quay edge; wide gaps so cars can still go over.
fn quay_bollards(cranes: &[Rect], rng: &mut Rng) -> Vec<PropSpot> {
    let mut props = Vec::new();
    for block in 0..GRID {
        for t in [0.1, 0.55] {
            let x = (block as f32 + t) * BLOCK;
            if cranes.iter().all(|c| (c.center().x - x).abs() > 30.0) {
                props.push(PropSpot { kind: PropKind::Bollard, pos: Vec2::new(x, QUAY_EDGE + 3.0), seed: rng.next_u64() });
            }
        }
    }
    props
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

/// Splits a lot into one, two or four buildings with alleys between them,
/// as tall and as split up as its district builds.
fn split_lot(lot: Rect, district: District, rng: &mut Rng, out: &mut Vec<BuildingSpot>) {
    split_lot_with(lot, district, district.rules(), rng, out);
}

/// [`split_lot`] by the given rules, for buildings drawn in `district`'s style.
pub(crate) fn split_lot_with(lot: Rect, district: District, rules: &DistrictRules, rng: &mut Rng, out: &mut Vec<BuildingSpot>) {
    const ALLEY: f32 = 6.0;
    let mut push = |rect: Rect, rng: &mut Rng| {
        let tall = rng.chance(rules.tall_share);
        let (low, high) = if tall { rules.tall_floors } else { rules.floors };
        let floors = rng.range_i32(low, high) as usize;
        out.push(BuildingSpot { rect, floors, seed: rng.next_u64(), district, kind: BuildingKind::Block });
    };
    let mid = lot.center();
    let [whole, halves, quarters] = rules.split;
    let roll = rng.range_i32(0, whole + halves + quarters - 1);
    let split = if roll < whole { 0 } else if roll < whole + halves { 1 + rng.range_i32(0, 1) } else { 3 };
    match split {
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

pub(crate) fn parking_lot(lot: Rect, rng: &mut Rng) -> Vec<ParkingSpot> {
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

/// What stands mid-block on a district's sidewalks, and how often.
pub fn street_prop(district: District) -> (PropKind, f32) {
    match district {
        District::Glasshill => (PropKind::Palm, 0.6),
        District::KettleRow => (PropKind::Palm, 0.25),
        District::LanternMile => (PropKind::Stall, 0.7),
        District::Cutwater => (PropKind::Crates, 0.35),
        District::Saltgarden => (PropKind::Palm, 0.8),
    }
}

/// The street furniture a district puts near its corners.
pub fn corner_props(district: District) -> &'static [PropKind] {
    match district {
        District::Glasshill => &[PropKind::NewsBox, PropKind::Hydrant, PropKind::Bin],
        District::KettleRow => &[PropKind::Bin, PropKind::Hydrant, PropKind::Bin],
        District::LanternMile => &[PropKind::Bin, PropKind::NewsBox, PropKind::Hydrant],
        District::Cutwater => &[PropKind::Crates, PropKind::Bin, PropKind::Hydrant],
        District::Saltgarden => &[PropKind::Urn, PropKind::Urn, PropKind::Bin],
    }
}

/// Each district's street props on the sidewalks opposite the lamps (palms,
/// stalls, crates), its street furniture near corners.
fn props_along_roads(rng: &mut Rng) -> Vec<PropSpot> {
    let mut props = Vec::new();
    let curb = ROAD_HALF + 4.0;
    let mut push = |kind, pos, rng: &mut Rng| props.push(PropSpot { kind, pos, seed: rng.next_u64() });
    for line in 0..=GRID {
        let c = line as f32 * BLOCK;
        for block in 0..GRID {
            for t in [0.3, 0.75] {
                let along = (block as f32 + t) * BLOCK;
                // North of a horizontal road: the sidewalk of block (block, line).
                let (kind, chance) = street_prop(district_of_block(IVec2::new(block, line)));
                if line < GRID && rng.chance(chance) {
                    push(kind, Vec2::new(along, c + curb), rng);
                }
                // West of a vertical road: the sidewalk of block (line - 1, block).
                let (kind, chance) = street_prop(district_of_block(IVec2::new(line - 1, block)));
                if line > 0 && rng.chance(chance) {
                    push(kind, Vec2::new(c - curb, along), rng);
                }
            }
            let corner = (block as f32 + if rng.chance(0.5) { 0.2 } else { 0.8 }) * BLOCK;
            // South of a horizontal road: the sidewalk of block (block, line - 1).
            let kind = *rng.pick(corner_props(district_of_block(IVec2::new(block, line - 1))));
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
            let landmarks = city.landmarks.iter().map(|l| l.rect);
            let own = city.buildings.iter().map(|b| b.rect).chain(landmarks).chain([city.garage_rect]).filter(|r| (r.center() / BLOCK).floor() == block);
            assert!(own.into_iter().all(|r| p.y < r.min.y), "{p} is behind a building of its block");
        }
        for (i, a) in city.caches.iter().enumerate() {
            assert!(city.caches[i + 1..].iter().all(|b| b.pos.distance(a.pos) > BLOCK), "caches are spread out");
        }
    }

    fn seeds() -> [u64; 3] {
        [42, 7, crate::city::CITY_SEED]
    }

    #[test]
    fn every_block_has_a_district_and_each_district_its_share() {
        let mut count = [0; 4];
        for bx in 0..GRID {
            for by in 0..GRID {
                let d = district_of_block(IVec2::new(bx, by));
                count[District::CITY.iter().position(|x| *x == d).unwrap()] += 1;
            }
        }
        assert_eq!(count.iter().sum::<i32>(), GRID * GRID);
        assert!(count.iter().all(|&c| c >= 12), "{count:?}");
        // The docks run along the whole Cut; the contacts' corners fit their districts.
        assert!((0..GRID).all(|bx| district_of_block(IVec2::new(bx, 0)) == District::Cutwater));
        assert_eq!(district_of_block(IVec2::new(1, 5)), District::KettleRow, "Marta's laundromat");
        assert_eq!(district_of_block(IVec2::new(6, 1)), District::Cutwater, "Teo's radio station");
        assert_eq!(district_of_block(IVec2::new(4, 3)), District::LanternMile, "Vera's shop");
        let names: Vec<&str> = District::ALL.iter().map(|d| d.name()).collect();
        assert!(District::ALL.starts_with(&District::CITY), "the island's own district comes last");
        assert!(names.iter().enumerate().all(|(i, n)| !names[i + 1..].contains(n)));
        // Off the grid (the quay, the water) counts as the nearest block.
        assert_eq!(district_at(Vec2::new(500.0, QUAY_EDGE - 30.0)), District::Cutwater);
    }

    #[test]
    fn buildings_follow_their_districts_rules() {
        for seed in seeds() {
            let city = CityLayout::generate(seed);
            for b in &city.buildings {
                let block = block_of(b.rect.center());
                assert_eq!(b.district, district_of_block(block), "{:?} at {block}", b.rect);
                let rules = b.district.rules();
                let floors = b.floors as i32;
                match b.kind {
                    BuildingKind::Block => assert!(floors >= rules.floors.0 && floors <= rules.tall_floors.1, "{floors} floors in {}", rules.name),
                    BuildingKind::Containers => {
                        assert_eq!(b.district, District::Cutwater, "containers outside the docks");
                        assert!((1..=3).contains(&floors));
                    }
                }
            }
            // Downtown towers over the old quarter: its lowest is taller than Kettle Row's highest.
            let floors = |d: District| city.buildings.iter().filter(move |b| b.district == d).map(|b| b.floors);
            assert!(floors(District::Glasshill).min().unwrap() > floors(District::KettleRow).max().unwrap());
            assert!(floors(District::Cutwater).max().unwrap() <= 4, "docks stay low");
            assert!(city.buildings.iter().any(|b| b.kind == BuildingKind::Containers), "seed {seed}: no container yard");
        }
    }

    #[test]
    fn street_props_follow_their_districts() {
        for seed in seeds() {
            let city = CityLayout::generate(seed);
            for prop in &city.props {
                let district = district_at(prop.pos);
                match prop.kind {
                    PropKind::Stall => assert_eq!(district, District::LanternMile, "stall at {}", prop.pos),
                    PropKind::Crates => assert_eq!(district, District::Cutwater, "crates at {}", prop.pos),
                    PropKind::Bollard => assert!(on_quay(prop.pos), "bollard off the quay at {}", prop.pos),
                    PropKind::Palm => assert!(matches!(district, District::Glasshill | District::KettleRow), "palm at {}", prop.pos),
                    _ => {}
                }
            }
            assert!(city.props.iter().any(|p| p.kind == PropKind::Stall) && city.props.iter().any(|p| p.kind == PropKind::Bollard));
        }
    }

    /// True on a road or a sidewalk.
    fn on_street(p: Vec2) -> bool {
        let near = |c: f32| (c - nearest_line(c) as f32 * BLOCK).abs() < ROAD_HALF + SIDEWALK;
        near(p.x) || near(p.y)
    }

    fn samples(rect: Rect) -> impl Iterator<Item = Vec2> {
        (0..=8).flat_map(move |i| (0..=8).map(move |j| rect.min + rect.size() * Vec2::new(i as f32, j as f32) / 8.0))
    }

    #[test]
    fn landmarks_stand_in_lots_or_on_the_quay_clear_of_everything() {
        for seed in seeds() {
            let city = CityLayout::generate(seed);
            for kind in [LandmarkKind::Crane, LandmarkKind::RadioMast, LandmarkKind::MarketHall, LandmarkKind::WaterTower] {
                assert!(city.landmarks.iter().any(|l| l.kind == kind), "no {kind:?}");
            }
            assert!(city.landmarks.iter().filter(|l| l.kind == LandmarkKind::Crane).count() >= 3);
            let walls = city.walls();
            for (i, l) in city.landmarks.iter().enumerate() {
                for p in samples(l.rect) {
                    assert!(!is_water(p), "{:?} in the water at {p}", l.kind);
                    if l.kind == LandmarkKind::Crane {
                        assert!(on_quay(p) && !on_street(p), "crane off the quay at {p}");
                    } else {
                        assert!(!on_street(p), "{:?} on a road or sidewalk at {p}", l.kind);
                        assert!(p.y >= 0.0, "{:?} south of the city", l.kind);
                    }
                    // Solid: inside a wall, like a building.
                    assert!(walls.iter().any(|w| w.contains(p)), "{:?} not solid at {p}", l.kind);
                }
                // A crane's jib reaches over the water, never back over the road.
                assert!(l.art_rect().contains(l.rect.center()));
                assert!(l.art_rect().max.y < -ROAD_HALF || l.kind != LandmarkKind::Crane);
                let others = city.buildings.iter().map(|b| b.rect).chain([city.garage_rect]).chain(city.landmarks.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, o)| o.rect));
                for other in others {
                    assert!(other.intersect(l.rect).is_empty(), "{:?} overlaps {other:?}", l.kind);
                }
                for cache in &city.caches {
                    let footprint = Rect::from_center_half_size(cache.pos, Vec2::new(5.0, 4.0));
                    assert!(footprint.intersect(l.rect).is_empty() && cache.pos.distance(l.rect.center()) > 30.0, "{:?} on a cache", l.kind);
                }
                for p in city.parking.iter().map(|p| p.pos).chain(city.lamps.iter().map(|l| l.pos)).chain(city.props.iter().map(|p| p.pos)) {
                    assert!(!l.rect.inflate(2.0).contains(p), "{:?} on top of {p}", l.kind);
                }
            }
        }
    }

    #[test]
    fn is_water_means_past_the_quay_inside_the_walls() {
        assert!(is_water(Vec2::new(500.0, QUAY_EDGE - 1.0)));
        assert!(is_water(Vec2::new(10.0, FAR_BANK + 1.0)));
        assert!(!is_water(Vec2::new(500.0, QUAY_EDGE + 1.0)), "the quay");
        assert!(!is_water(Vec2::new(500.0, 0.0)), "road 0");
        assert!(!is_water(Vec2::new(500.0, FAR_BANK - 1.0)), "the far bank");
        assert!(!is_water(Vec2::new(-EDGE - 5.0, QUAY_EDGE - 20.0)), "outside the city walls");
        assert!(shows_water(Vec2::new(-EDGE - 5.0, QUAY_EDGE + 20.0)), "the Cut runs on past the quay's end");
        assert!(!shows_water(Vec2::splat(800.0)));
        assert_eq!(ashore(Vec2::new(300.0, QUAY_EDGE - 50.0)).x, 300.0);
        assert!(on_road(ashore(Vec2::new(300.0, QUAY_EDGE - 50.0))));
        assert_eq!(ashore(Vec2::splat(400.0)), Vec2::splat(400.0));
    }

    #[test]
    fn the_water_is_off_the_roads_and_under_nothing() {
        for seed in seeds() {
            let city = CityLayout::generate(seed);
            for p in samples(water()) {
                assert!(!on_road(p), "water on a road at {p}");
            }
            let solid = city.buildings.iter().map(|b| b.rect).chain([city.garage_rect]).chain(city.landmarks.iter().map(|l| l.rect));
            for rect in solid {
                assert!(rect.intersect(water()).is_empty(), "{rect:?} stands in the water");
            }
            let things = city.parking.iter().map(|p| p.pos)
                .chain(city.lamps.iter().map(|l| l.pos))
                .chain(city.props.iter().map(|p| p.pos))
                .chain(city.signals.iter().map(|s| s.pos))
                .chain(city.caches.iter().map(|c| c.pos))
                .chain([city.player_start, city.garage_drop]);
            for p in things {
                assert!(!is_water(p), "{p} is in the water");
            }
            // The barges float out in the Cut, beyond where a sinking car slides.
            for b in &city.barges {
                assert!(is_water(*b) && b.y < QUAY_EDGE - 90.0);
            }
            // Lamps light the quay edge and the water; gaps between bollards fit a car.
            assert!(city.lamps.iter().filter(|l| on_quay(l.pos) && l.facing == Dir::South).count() >= 8);
            let mut xs: Vec<f32> = city.props.iter().filter(|p| p.kind == PropKind::Bollard).map(|p| p.pos.x).collect();
            xs.sort_by(f32::total_cmp);
            assert!(xs.windows(2).all(|w| w[1] - w[0] > 4.0 * crate::vehicle::physics::CIRCLE_RADIUS));
        }
    }

    #[test]
    fn nothing_walls_the_quay_off_from_the_water_but_the_far_bank_is_closed() {
        let city = CityLayout::generate(crate::city::CITY_SEED);
        let walls = city.walls();
        // Between the bollards, from the road over the quay edge into the water, nothing solid.
        let x = 3.0 * BLOCK - 10.0;
        let mut y = 0.0;
        while y > QUAY_EDGE - 60.0 {
            assert!(walls.iter().all(|w| crate::vehicle::physics::circle_vs_rect(Vec2::new(x, y), 7.0, *w).is_none()), "wall at {x},{y}");
            y -= 2.0;
        }
        assert!(walls.iter().any(|w| w.contains(Vec2::new(x, FAR_BANK - 1.0))), "the far bank must be a wall");
        assert!(walls.iter().any(|w| w.contains(Vec2::new(-EDGE - 1.0, QUAY_EDGE - 100.0))), "the west wall runs down to the far bank");
    }

    #[test]
    fn entering_a_district_is_noticed_once_and_never_on_a_road() {
        let mut watch = DistrictWatch::default();
        let mut at = |p: Vec2| watch.update(district_entered(p));
        let kettle = Vec2::new(0.5 * BLOCK, 4.5 * BLOCK);
        assert_eq!(at(kettle), Some(District::KettleRow));
        assert_eq!(at(kettle + Vec2::X * 10.0), None, "still there");
        // On the road between Kettle Row and Glasshill nothing changes.
        assert_eq!(at(Vec2::new(3.0 * BLOCK + 8.0, 4.5 * BLOCK)), None);
        assert_eq!(at(Vec2::new(3.5 * BLOCK, 4.5 * BLOCK)), Some(District::Glasshill));
        assert_eq!(at(Vec2::new(3.0 * BLOCK - 8.0, 4.5 * BLOCK)), None, "back on the road");
        assert_eq!(at(Vec2::new(450.0, QUAY_EDGE + 10.0)), Some(District::Cutwater), "the quay is the docks");
    }

    #[test]
    fn foot_walls_contain_every_wall() {
        for seed in seeds() {
            let city = CityLayout::generate(seed);
            let foot = foot_walls(&city);
            for wall in city.walls() {
                assert!(foot.contains(&wall), "seed {seed}: {wall:?} missing from the foot walls");
            }
            assert!(foot.contains(&water()), "seed {seed}: the water is not a foot wall");
            assert_eq!(foot.len(), city.walls().len() + 1, "seed {seed}: nothing else");
        }
    }

    #[test]
    fn on_road_unchanged_inside_the_city() {
        let old = |p: Vec2| {
            let n = |c: f32| (c - nearest_line(c) as f32 * BLOCK).abs() <= ROAD_HALF;
            n(p.x) || n(p.y)
        };
        let s = city_size() + ROAD_HALF;
        let mut x = -ROAD_HALF;
        while x <= s {
            let mut y = -ROAD_HALF;
            while y <= s {
                assert_eq!(on_road(Vec2::new(x, y)), old(Vec2::new(x, y)), "{x},{y}");
                y += 3.7;
            }
            x += 3.7;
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

    /// FNV-1a over every placed thing and every wall of a layout.
    fn fingerprint(city: &CityLayout) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |bits: u64| {
            for byte in bits.to_le_bytes() {
                h ^= byte as u64;
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        };
        let rect = |r: Rect, eat: &mut dyn FnMut(u64)| [r.min.x, r.min.y, r.max.x, r.max.y].iter().for_each(|f| eat(f.to_bits() as u64));
        for b in &city.buildings {
            rect(b.rect, &mut eat);
            eat(b.floors as u64);
            eat(b.seed);
            eat(b.district as u64);
            eat(b.kind as u64);
        }
        for l in &city.landmarks {
            rect(l.rect, &mut eat);
            eat(l.kind as u64);
            eat(l.seed);
        }
        let point = |p: Vec2, eat: &mut dyn FnMut(u64)| [p.x, p.y].iter().for_each(|f| eat(f.to_bits() as u64));
        for l in &city.lamps {
            point(l.pos, &mut eat);
            eat(l.facing as u64);
        }
        for p in &city.props {
            point(p.pos, &mut eat);
            eat(p.kind as u64);
            eat(p.seed);
        }
        for s in &city.signals {
            point(s.pos, &mut eat);
            eat(s.heading.to_bits() as u64);
            eat(s.vertical as u64);
        }
        for p in &city.parking {
            point(p.pos, &mut eat);
            eat(p.heading.to_bits() as u64);
        }
        for c in &city.caches {
            point(c.pos, &mut eat);
            eat(c.rockets as u64);
        }
        for &b in &city.barges {
            point(b, &mut eat);
        }
        for p in [city.garage_drop, city.player_start] {
            point(p, &mut eat);
        }
        for w in city.walls().into_iter().chain(foot_walls(city)).chain([city.garage_rect]) {
            rect(w, &mut eat);
        }
        h
    }

    #[test]
    fn todays_city_is_unchanged() {
        // Pinned before the island generator reused this module's helpers.
        let city = CityLayout::generate(crate::city::CITY_SEED);
        assert_eq!(fingerprint(&city), 16447236353260834764, "generate(CITY_SEED) changed");
        assert_eq!(fingerprint(&CityLayout::generate(42)), 4527808947377229432, "generate(42) changed");
    }

    #[test]
    fn turning_left_four_times_comes_back() {
        for dir in Dir::ALL {
            assert_eq!(dir.left().left().left().left(), dir);
            assert_eq!(dir.left().right(), dir);
        }
    }
}
