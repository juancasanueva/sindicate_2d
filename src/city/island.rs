//! The island (planned: the game still runs on today's city, `layout.rs`, until
//! the switch). A fixed, seeded island of about 25×25 blocks with water all
//! around: an organic coastline over the block grid, a shore road along it,
//! a sheltered harbour basin for the docks, and a small islet off the east
//! coast joined by two straight road bridges. Pure data, like `layout.rs`,
//! and built from the same pieces: roads run on the grid lines `k * BLOCK`,
//! blocks lie between them, and every land block is ringed by roads.
//!
//! - [`IslandPlan`]: the land mask, the roads (every grid segment that borders
//!   land, plus the bridges), the water and the quays, and the quarter of
//!   every block (`coast.rs` draws the coastline).
//! - [`IslandLayout`]: the plan with everything placed on it by rules, as a
//!   [`CityLayout`](super::layout::CityLayout) the game already knows how to
//!   draw (`fill.rs`).
//! - `picture.rs`: the plan as a PNG, for looking at (`SINDICATE_DEMO=islandplan`).

use bevy::math::{IVec2, Rect, Vec2};

use super::layout::{BLOCK, Dir, District, DistrictRules, QUAY, ROAD_HALF};

mod coast;
mod fill;
pub mod picture;
#[cfg(test)]
mod tests;

pub use fill::{ContactSpots, IslandLayout};

/// The one tuned island.
pub const ISLAND_SEED: u64 = 7;
/// The main island fits a square of this many blocks a side.
pub const ISLAND_BLOCKS: i32 = 25;
/// Open sea between the land and the map's edge, in blocks.
pub const MARGIN: i32 = 2;
/// Blocks of water between the main island and the islet (the bridges' span).
pub const STRAIT: i32 = 2;
/// The islet's side, in blocks.
pub const ISLET: i32 = 4;
/// Thickness of a bridge railing.
pub const RAIL: f32 = 3.0;
/// From a shore road's center line to the quay edge over the water.
pub const SHORE: f32 = ROAD_HALF + QUAY;
/// From a bridge's center line to the outside of its railing, where the water starts.
pub const BRIDGE_HALF: f32 = ROAD_HALF + RAIL;

/// The parts of the island, each building its own way: the four districts of
/// the city, and Saltgarden on the islet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Quarter {
    City(District),
    /// The islet: the old quarantine station, now walled gardens and quiet
    /// stone villas behind fig trees.
    Saltgarden,
}

/// Saltgarden's rules: low, leafy, dark and quiet.
pub const SALTGARDEN: DistrictRules = DistrictRules {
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

impl Quarter {
    pub const ALL: [Quarter; 5] = [
        Quarter::City(District::Glasshill),
        Quarter::City(District::KettleRow),
        Quarter::City(District::LanternMile),
        Quarter::City(District::Cutwater),
        Quarter::Saltgarden,
    ];

    pub fn rules(self) -> &'static DistrictRules {
        match self {
            Quarter::City(d) => d.rules(),
            Quarter::Saltgarden => &SALTGARDEN,
        }
    }

    pub fn name(self) -> &'static str {
        self.rules().name
    }

    /// The district whose art and street furniture its buildings use. Saltgarden
    /// borrows Kettle Row's low brick until it has art of its own (with the switch).
    pub fn art(self) -> District {
        match self {
            Quarter::City(d) => d,
            Quarter::Saltgarden => District::KettleRow,
        }
    }
}

/// A rectangle of blocks, `min` inclusive, `max` exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blocks {
    pub min: IVec2,
    pub max: IVec2,
}

impl Blocks {
    pub fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Self { min: IVec2::new(x0, y0), max: IVec2::new(x1, y1) }
    }

    pub fn contains(&self, b: IVec2) -> bool {
        b.cmpge(self.min).all() && b.cmplt(self.max).all()
    }

    pub fn size(&self) -> IVec2 {
        self.max - self.min
    }

    pub fn iter(self) -> impl Iterator<Item = IVec2> {
        (self.min.y..self.max.y).flat_map(move |y| (self.min.x..self.max.x).map(move |x| IVec2::new(x, y)))
    }

    /// The world area from the first block's corner to the last's.
    pub fn world(&self) -> Rect {
        Rect::from_corners(self.min.as_vec2() * BLOCK, self.max.as_vec2() * BLOCK)
    }
}

/// A straight road over the water between two shore roads, from node `from`
/// to node `to` along one grid line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bridge {
    pub from: IVec2,
    pub to: IVec2,
}

impl Bridge {
    pub fn horizontal(&self) -> bool {
        self.from.y == self.to.y
    }

    /// True if the grid segment from node `a` one step east (or north) is part of it.
    fn has(&self, a: IVec2, east: bool) -> bool {
        if east != self.horizontal() {
            return false;
        }
        if east { a.y == self.from.y && (self.from.x..self.to.x).contains(&a.x) } else { a.x == self.from.x && (self.from.y..self.to.y).contains(&a.y) }
    }

    /// The railings along both sides, from one shore road's edge to the other's.
    pub fn rails(&self) -> [Rect; 2] {
        let (a, b) = (self.from.as_vec2() * BLOCK, self.to.as_vec2() * BLOCK);
        if self.horizontal() {
            let (x0, x1) = (a.x + ROAD_HALF, b.x - ROAD_HALF);
            [Rect::new(x0, a.y + ROAD_HALF, x1, a.y + BRIDGE_HALF), Rect::new(x0, a.y - BRIDGE_HALF, x1, a.y - ROAD_HALF)]
        } else {
            let (y0, y1) = (a.y + ROAD_HALF, b.y - ROAD_HALF);
            [Rect::new(a.x + ROAD_HALF, y0, a.x + BRIDGE_HALF, y1), Rect::new(a.x - BRIDGE_HALF, y0, a.x - ROAD_HALF, y1)]
        }
    }

    /// The road surface between the railings.
    pub fn deck(&self) -> Rect {
        let [r0, r1] = self.rails();
        if self.horizontal() { Rect::new(r0.min.x, r1.max.y, r0.max.x, r0.min.y) } else { Rect::new(r1.max.x, r0.min.y, r0.min.x, r0.max.y) }
    }
}

/// What a grid segment carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoadKind {
    /// Land on both sides.
    Street,
    /// Land on one side, the quay and the water on the other.
    Shore,
    /// Water on both sides.
    Bridge,
}

impl RoadKind {
    /// How far its dry ground reaches from its center line: a quay along a
    /// street or a shore road, only the railing along a bridge.
    pub fn reach(self) -> f32 {
        match self {
            RoadKind::Bridge => BRIDGE_HALF,
            _ => SHORE,
        }
    }
}

/// A road between two neighbouring grid nodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub a: IVec2,
    pub b: IVec2,
    pub kind: RoadKind,
}

impl Segment {
    pub fn horizontal(&self) -> bool {
        self.a.y == self.b.y
    }

    /// The two blocks either side (south then north, or west then east).
    pub fn sides(&self) -> [IVec2; 2] {
        if self.horizontal() { [self.a - IVec2::Y, self.a] } else { [self.a - IVec2::X, self.a] }
    }

    /// The center line as a (degenerate) rectangle.
    pub fn line(&self) -> Rect {
        Rect::from_corners(self.a.as_vec2() * BLOCK, self.b.as_vec2() * BLOCK)
    }
}

/// The island's map: land and water by block, roads, bridges, quays and quarters.
#[derive(Clone, Debug, PartialEq)]
pub struct IslandPlan {
    /// Blocks per side of the whole map, open sea included; roads run on lines `0..=size`.
    pub size: IVec2,
    land: Vec<bool>,
    /// The harbour basin and the narrower channel joining it to the sea (water blocks).
    pub basin: Blocks,
    pub entrance: Blocks,
    /// The islet's blocks.
    pub islet: Blocks,
    pub bridges: Vec<Bridge>,
    /// Every block's quarter: its own for land, the nearest land block's for water.
    quarters: Vec<Quarter>,
    /// The open water in each block (none in land blocks), quays and bridges cut out.
    water: Vec<Vec<Rect>>,
}

impl IslandPlan {
    pub fn generate(seed: u64) -> Self {
        let coast = coast::Coast::generate(seed);
        let mut plan = Self {
            size: coast.size,
            land: coast.land,
            basin: coast.basin,
            entrance: coast.entrance,
            islet: coast.islet,
            bridges: coast.bridges,
            quarters: Vec::new(),
            water: Vec::new(),
        };
        plan.quarters = coast::quarters(&plan, seed);
        plan.water = plan.cut_water();
        plan
    }

    fn index(&self, b: IVec2) -> Option<usize> {
        (b.cmpge(IVec2::ZERO).all() && b.cmplt(self.size).all()).then(|| (b.y * self.size.x + b.x) as usize)
    }

    /// Every block of the map, row by row from the south-west.
    pub fn blocks(&self) -> Blocks {
        Blocks { min: IVec2::ZERO, max: self.size }
    }

    pub fn world_size(&self) -> Vec2 {
        self.size.as_vec2() * BLOCK
    }

    /// True for a land block (never off the map).
    pub fn is_land(&self, b: IVec2) -> bool {
        self.index(b).is_some_and(|i| self.land[i])
    }

    pub fn land_blocks(&self) -> impl Iterator<Item = IVec2> + '_ {
        self.blocks().iter().filter(|&b| self.is_land(b))
    }

    /// The basin or its entrance channel.
    pub fn is_harbour(&self, b: IVec2) -> bool {
        self.basin.contains(b) || self.entrance.contains(b)
    }

    /// A land block's quarter.
    pub fn quarter(&self, b: IVec2) -> Option<Quarter> {
        self.is_land(b).then(|| self.quarters[self.index(b).unwrap()])
    }

    /// The quarter of the block `p` lies in, or of the nearest land block (on
    /// the quays and the water); off the map, the nearest block's.
    pub fn quarter_at(&self, p: Vec2) -> Quarter {
        let b = super::layout::block_of(p).clamp(IVec2::ZERO, self.size - 1);
        self.quarters[self.index(b).unwrap()]
    }

    /// The road on the grid segment leaving node `node` towards `dir`.
    pub fn road(&self, node: IVec2, dir: Dir) -> Option<RoadKind> {
        match dir {
            Dir::East => self.road_east(node),
            Dir::West => self.road_east(node - IVec2::X),
            Dir::North => self.road_north(node),
            Dir::South => self.road_north(node - IVec2::Y),
        }
    }

    /// The segment from `node` to the node east of it: between blocks
    /// `(x, y - 1)` and `(x, y)`.
    fn road_east(&self, node: IVec2) -> Option<RoadKind> {
        self.kind(self.is_land(node - IVec2::Y), self.is_land(node), self.bridges.iter().any(|b| b.has(node, true)))
    }

    /// The segment from `node` to the node north of it: between blocks
    /// `(x - 1, y)` and `(x, y)`.
    fn road_north(&self, node: IVec2) -> Option<RoadKind> {
        self.kind(self.is_land(node - IVec2::X), self.is_land(node), self.bridges.iter().any(|b| b.has(node, false)))
    }

    fn kind(&self, a: bool, b: bool, bridge: bool) -> Option<RoadKind> {
        match (a, b) {
            (true, true) => Some(RoadKind::Street),
            (true, false) | (false, true) => Some(RoadKind::Shore),
            _ => bridge.then_some(RoadKind::Bridge),
        }
    }

    /// How many roads meet at a node.
    pub fn degree(&self, node: IVec2) -> usize {
        Dir::ALL.iter().filter(|&&d| self.road(node, d).is_some()).count()
    }

    /// Every road segment, each once.
    pub fn segments(&self) -> Vec<Segment> {
        let mut out = Vec::new();
        for y in 0..=self.size.y {
            for x in 0..=self.size.x {
                let a = IVec2::new(x, y);
                if let Some(kind) = self.road_east(a) {
                    out.push(Segment { a, b: a + IVec2::X, kind });
                }
                if let Some(kind) = self.road_north(a) {
                    out.push(Segment { a, b: a + IVec2::Y, kind });
                }
            }
        }
        out
    }

    /// A real crossing with signals: four streets meeting between four land blocks.
    pub fn signalled(&self, node: IVec2) -> bool {
        [IVec2::ZERO, IVec2::NEG_X, IVec2::NEG_Y, IVec2::NEG_ONE].iter().all(|&o| self.is_land(node + o))
    }

    /// True on a road surface (bridge decks included).
    pub fn on_road(&self, p: Vec2) -> bool {
        let node = (p / BLOCK).round().as_ivec2();
        let off = (p - node.as_vec2() * BLOCK).abs();
        match (off.x <= ROAD_HALF, off.y <= ROAD_HALF) {
            (true, true) => self.degree(node) > 0,
            (true, false) => self.road_north(IVec2::new(node.x, (p.y / BLOCK).floor() as i32)).is_some(),
            (false, true) => self.road_east(IVec2::new((p.x / BLOCK).floor() as i32, node.y)).is_some(),
            _ => false,
        }
    }

    /// True in open water: a water block, past the quays and bridge railings.
    pub fn is_water(&self, p: Vec2) -> bool {
        let b = super::layout::block_of(p);
        let half_open = |r: &Rect| p.x >= r.min.x && p.x < r.max.x && p.y >= r.min.y && p.y < r.max.y;
        self.index(b).is_some_and(|i| self.water[i].iter().any(half_open))
    }

    /// True on a quay: the dry strip between a shore road and the water.
    pub fn on_quay(&self, p: Vec2) -> bool {
        let b = super::layout::block_of(p);
        self.index(b).is_some() && !self.is_land(b) && !self.is_water(p) && !self.on_road(p) && !self.on_rail(p)
    }

    fn on_rail(&self, p: Vec2) -> bool {
        self.bridges.iter().flat_map(|b| b.rails()).any(|r| r.contains(p))
    }

    /// The open water as rectangles: whole runs of open sea merged, the
    /// water along the coast in pieces.
    pub fn water_rects(&self) -> Vec<Rect> {
        let mut out = Vec::new();
        let full = |b: IVec2| self.index(b).is_some_and(|i| self.water[i].len() == 1 && self.water[i][0] == Blocks { min: b, max: b + 1 }.world());
        // Runs of whole water blocks per row, stacked where the next row repeats them.
        let mut open: Vec<(i32, i32, i32)> = Vec::new(); // (x0, x1, y0) still growing
        for y in 0..=self.size.y {
            let mut runs = Vec::new();
            let mut x = 0;
            while y < self.size.y && x < self.size.x {
                if full(IVec2::new(x, y)) {
                    let x0 = x;
                    while x < self.size.x && full(IVec2::new(x, y)) {
                        x += 1;
                    }
                    runs.push((x0, x));
                } else {
                    x += 1;
                }
            }
            let mut next = Vec::new();
            for &(x0, x1, y0) in &open {
                if runs.contains(&(x0, x1)) {
                    next.push((x0, x1, y0));
                } else {
                    out.push(Blocks::new(x0, y0, x1, y).world());
                }
            }
            for &(x0, x1) in &runs {
                if !open.iter().any(|&(a, b, _)| (a, b) == (x0, x1)) {
                    next.push((x0, x1, y));
                }
            }
            open = next;
        }
        for b in self.blocks().iter() {
            if !full(b) {
                out.extend(self.water[self.index(b).unwrap()].iter().copied());
            }
        }
        out
    }

    /// Each water block minus the dry ground of every road near it.
    fn cut_water(&self) -> Vec<Vec<Rect>> {
        let segments = self.segments();
        self.blocks()
            .iter()
            .map(|b| {
                if self.is_land(b) {
                    return Vec::new();
                }
                let mut pieces = vec![Blocks { min: b, max: b + 1 }.world()];
                let near = |n: IVec2| n.x >= b.x - 1 && n.x <= b.x + 2 && n.y >= b.y - 1 && n.y <= b.y + 2;
                for s in segments.iter().filter(|s| near(s.a)) {
                    let dry = s.line().inflate(s.kind.reach());
                    pieces = pieces.into_iter().flat_map(|r| subtract(r, dry)).collect();
                }
                pieces
            })
            .collect()
    }
}

/// `a` minus `b`, as up to four rectangles.
fn subtract(a: Rect, b: Rect) -> Vec<Rect> {
    let cut = a.intersect(b);
    if cut.width() <= 0.0 || cut.height() <= 0.0 {
        return vec![a];
    }
    [
        Rect::new(a.min.x, a.min.y, cut.min.x, a.max.y),
        Rect::new(cut.max.x, a.min.y, a.max.x, a.max.y),
        Rect::new(cut.min.x, a.min.y, cut.max.x, cut.min.y),
        Rect::new(cut.min.x, cut.max.y, cut.max.x, a.max.y),
    ]
    .into_iter()
    .filter(|r| r.width() > 0.0 && r.height() > 0.0)
    .collect()
}
