//! Everything placed on the island by rules, on the fixed seed: buildings by
//! quarter, the garage and the landmarks on chosen blocks, cranes on the
//! basin's north quay, lamps, props and signals along the streets that exist,
//! quay lamps and bollards along every quay, parking, weapon caches spread
//! over the island, the contacts at their corners and the bridge railings.

use bevy::math::{IVec2, Rect, Vec2};

use super::{IslandPlan, Quarter, RoadKind, SHORE};
use crate::city::layout::{
    self, BLOCK, CacheSpot, CityLayout, Dir, District, LANE, LampSpot, Landmark, LandmarkKind, PARKED, ParkingSpot, PropKind, PropSpot, ROAD_HALF, SIDEWALK,
    SignalSpot,
};
use crate::util::rng::Rng;

/// Weapon caches on the island: three times today's seven.
pub const CACHES: usize = 21;

/// Where the three contacts stand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactSpots {
    pub vera: Vec2,
    pub marta: Vec2,
    pub teo: Vec2,
}

impl ContactSpots {
    pub fn all(&self) -> [Vec2; 3] {
        [self.vera, self.marta, self.teo]
    }
}

/// The blocks chosen for the garage, the landmarks and the contacts' corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sites {
    /// Vera's garage, in Lantern Mile nearest the island's centre.
    pub garage: IVec2,
    /// The market hall, in the heart of Lantern Mile.
    pub market_hall: IVec2,
    /// Teo's radio station and its mast, in the docks nearest the centre.
    pub radio_mast: IVec2,
    /// Marta's laundromat, in the heart of Kettle Row.
    pub laundromat: IVec2,
    /// The water tower, in Kettle Row near the laundromat.
    pub water_tower: IVec2,
    /// The harbour cranes' centers along the basin's north quay.
    pub cranes: [f32; 3],
}

impl Sites {
    fn choose(plan: &IslandPlan) -> Self {
        let mainland: Vec<IVec2> = plan.land_blocks().filter(|&b| !plan.islet.contains(b)).collect();
        let centroid = |blocks: &[IVec2]| blocks.iter().map(|b| b.as_vec2() + 0.5).sum::<Vec2>() / blocks.len().max(1) as f32;
        let of = |d: District| mainland.iter().copied().filter(|&b| plan.quarter(b) == Some(Quarter::City(d))).collect::<Vec<_>>();
        let centre = centroid(&mainland);
        let inland = |b: IVec2| (-1..=1).all(|dy| (-1..=1).all(|dx| plan.is_land(b + IVec2::new(dx, dy))));
        let pick = |blocks: &[IVec2], near: Vec2, ok: &dyn Fn(IVec2) -> bool| {
            let dist = |b: IVec2| (b.as_vec2() + 0.5).distance(near);
            blocks
                .iter()
                .copied()
                .filter(|&b| inland(b) && ok(b))
                .min_by(|a, b| dist(*a).total_cmp(&dist(*b)).then(a.x.cmp(&b.x)).then(a.y.cmp(&b.y)))
                .expect("a block for every site")
        };
        let apart = |a: IVec2, b: IVec2| (a - b).abs().max_element() >= 2;
        let (lantern, kettle, docks) = (of(District::LanternMile), of(District::KettleRow), of(District::Cutwater));
        let garage = pick(&lantern, centre, &|_| true);
        let market_hall = pick(&lantern, centroid(&lantern), &|b| apart(b, garage));
        let radio_mast = pick(&docks, centre, &|_| true);
        let laundromat = pick(&kettle, centroid(&kettle), &|_| true);
        let water_tower = pick(&kettle, centroid(&kettle), &|b| apart(b, laundromat));
        let x = plan.basin.min.x as f32;
        let cranes = [0.5, 2.5, 4.5].map(|t| (x + t) * BLOCK);
        Self { garage, market_hall, radio_mast, laundromat, water_tower, cranes }
    }

    fn landmark(&self, b: IVec2) -> Option<LandmarkKind> {
        [(self.radio_mast, LandmarkKind::RadioMast), (self.market_hall, LandmarkKind::MarketHall), (self.water_tower, LandmarkKind::WaterTower)]
            .into_iter()
            .find(|(at, _)| *at == b)
            .map(|(_, kind)| kind)
    }

    fn blocks(&self) -> [IVec2; 5] {
        [self.garage, self.market_hall, self.radio_mast, self.laundromat, self.water_tower]
    }
}

/// The island with everything on it.
#[derive(Clone, Debug)]
pub struct IslandLayout {
    pub plan: IslandPlan,
    /// What the game draws and collides with, in today's form.
    pub city: CityLayout,
    pub sites: Sites,
    pub contacts: ContactSpots,
}

impl IslandLayout {
    pub fn generate(seed: u64) -> Self {
        let plan = IslandPlan::generate(seed);
        let sites = Sites::choose(&plan);
        let mut rng = Rng::new(seed ^ 0x4953_4C41_4E44);
        let inset = ROAD_HALF + SIDEWALK;
        let (mut buildings, mut parking, mut landmarks) = (Vec::new(), Vec::new(), Vec::new());
        let mut garage_rect = Rect::default();
        for b in plan.land_blocks().collect::<Vec<_>>() {
            let lot = Rect::new(b.x as f32 * BLOCK + inset, b.y as f32 * BLOCK + inset, (b.x + 1) as f32 * BLOCK - inset, (b.y + 1) as f32 * BLOCK - inset);
            let quarter = plan.quarter(b).unwrap();
            let (district, rules) = (quarter.art(), quarter.rules());
            if b == sites.garage {
                garage_rect = layout::garage_lot(lot, district, &mut rng, &mut buildings);
            } else if let Some(kind) = sites.landmark(b) {
                layout::landmark_lot(kind, lot, district, &mut rng, &mut buildings, &mut landmarks);
            } else if rng.chance(rules.parking) {
                parking.extend(layout::parking_lot(lot, &mut rng));
            } else if rng.chance(rules.yards) {
                layout::container_yard(lot, district, &mut rng, &mut buildings);
            } else {
                layout::split_lot_with(lot, district, rules, &mut rng, &mut buildings);
            }
        }
        let quay_edge = plan.basin.max.y as f32 * BLOCK - SHORE;
        let cranes: Vec<Rect> = sites.cranes.iter().map(|&x| layout::crane_rect(x, quay_edge)).collect();
        landmarks.extend(cranes.iter().map(|&rect| Landmark { kind: LandmarkKind::Crane, rect, seed: rng.next_u64() }));

        let mut lamps = street_lamps(&plan);
        lamps.extend(quay_lamps(&plan, &cranes));
        let mut props = street_props(&plan, &mut rng);
        props.extend(bollards(&plan, &cranes, &mut rng));
        let signals = signals(&plan);
        parking.extend(curb_parking(&plan, &mut rng));

        let garage_drop = Vec2::new(garage_rect.center().x, sites.garage.y as f32 * BLOCK + LANE);
        let player_start = garage_drop + Vec2::new(-40.0, -ROAD_HALF - 4.0);
        let basin = plan.basin.min.as_vec2();
        let barges = vec![(basin + Vec2::new(1.4, 1.6)) * BLOCK, (basin + Vec2::new(3.6, 1.3)) * BLOCK];

        let size = plan.world_size();
        let thick = 200.0;
        // Around the map's edge, out in the open sea; the quays have no wall.
        let bounds = [
            Rect::new(-thick, -thick, 0.0, size.y + thick),
            Rect::new(size.x, -thick, size.x + thick, size.y + thick),
            Rect::new(-thick, -thick, size.x + thick, 0.0),
            Rect::new(-thick, size.y, size.x + thick, size.y + thick),
        ];
        let barriers = plan.bridges.iter().flat_map(|b| b.rails()).collect();
        let caches = cache_spots(&plan, &sites);
        let city = CityLayout { buildings, lamps, props, signals, parking, caches, landmarks, barges, garage_drop, garage_rect, player_start, bounds, barriers };
        let contacts = place_contacts(&city, &sites);
        Self { plan, city, sites, contacts }
    }

    /// Everything cars and people bump into: buildings, posts, the map's edge and the bridge railings.
    pub fn walls(&self) -> Vec<Rect> {
        self.city.walls()
    }

    /// What people on foot bump into: every wall, and the open water.
    pub fn foot_walls(&self) -> Vec<Rect> {
        let mut walls = self.walls();
        walls.extend(self.plan.water_rects());
        walls
    }
}

const CURB: f32 = ROAD_HALF + 4.0;

/// As in today's city: each land block's lamps on its north and west
/// sidewalks, arms reaching over the road.
fn street_lamps(plan: &IslandPlan) -> Vec<LampSpot> {
    let mut lamps = Vec::new();
    for b in plan.land_blocks() {
        let (x, y) = (b.x as f32 * BLOCK, b.y as f32 * BLOCK);
        for t in [0.3, 0.75] {
            lamps.push(LampSpot { pos: Vec2::new(x + t * BLOCK, y + BLOCK - CURB), facing: Dir::North });
            lamps.push(LampSpot { pos: Vec2::new(x + CURB, y + t * BLOCK), facing: Dir::West });
        }
    }
    lamps
}

/// Points along every quay edge, `back` in from it, at the fractions `ts` of
/// each shore road, facing the water; only where the water really lies just
/// past it (not where the quay turns a corner or a bridge crosses it).
fn quay_edge_points(plan: &IslandPlan, ts: &[f32], back: f32) -> Vec<(Vec2, Dir)> {
    let mut out = Vec::new();
    for s in plan.segments().into_iter().filter(|s| s.kind == RoadKind::Shore) {
        let [first, second] = s.sides();
        let out_dir = match (s.horizontal(), plan.is_land(first)) {
            (true, true) => Dir::North,
            (true, false) => Dir::South,
            (false, true) => Dir::East,
            (false, false) => Dir::West,
        };
        debug_assert!(plan.is_land(first) != plan.is_land(second));
        let along = (s.b - s.a).as_vec2();
        for &t in ts {
            let p = (s.a.as_vec2() + along * t) * BLOCK + out_dir.vec() * (SHORE - back);
            if !plan.on_road(p) && !plan.is_water(p) && plan.is_water(p + out_dir.vec() * (back + 2.0)) {
                out.push((p, out_dir));
            }
        }
    }
    out
}

/// Lamps along every quay edge facing the water, clear of the cranes.
fn quay_lamps(plan: &IslandPlan, cranes: &[Rect]) -> Vec<LampSpot> {
    quay_edge_points(plan, &[0.3, 0.75], 6.0)
        .into_iter()
        .filter(|(p, _)| cranes.iter().all(|c| !c.inflate(12.0).contains(*p)))
        .map(|(pos, facing)| LampSpot { pos, facing })
        .collect()
}

/// Mooring bollards along every quay edge; wide gaps so cars can still go over.
fn bollards(plan: &IslandPlan, cranes: &[Rect], rng: &mut Rng) -> Vec<PropSpot> {
    quay_edge_points(plan, &[0.1, 0.55], 3.0)
        .into_iter()
        .filter(|(p, _)| cranes.iter().all(|c| !c.inflate(10.0).contains(*p)))
        .map(|(pos, _)| PropSpot { kind: PropKind::Bollard, pos, seed: rng.next_u64() })
        .collect()
}

/// What stands mid-block on a quarter's sidewalks: Saltgarden is all fig trees (palms for now).
fn street_prop(quarter: Quarter) -> (PropKind, f32) {
    match quarter {
        Quarter::City(d) => layout::street_prop(d),
        Quarter::Saltgarden => (PropKind::Palm, 0.8),
    }
}

/// As in today's city: street props on each land block's south and east
/// sidewalks, a piece of street furniture near a corner of its north one.
fn street_props(plan: &IslandPlan, rng: &mut Rng) -> Vec<PropSpot> {
    let mut props = Vec::new();
    for b in plan.land_blocks() {
        let quarter = plan.quarter(b).unwrap();
        let (x, y) = (b.x as f32 * BLOCK, b.y as f32 * BLOCK);
        let (kind, chance) = street_prop(quarter);
        for t in [0.3, 0.75] {
            for pos in [Vec2::new(x + t * BLOCK, y + CURB), Vec2::new(x + BLOCK - CURB, y + t * BLOCK)] {
                if rng.chance(chance) {
                    props.push(PropSpot { kind, pos, seed: rng.next_u64() });
                }
            }
        }
        let t = if rng.chance(0.5) { 0.2 } else { 0.8 };
        let corner = x + t * BLOCK;
        let kind = *rng.pick(layout::corner_props(quarter.art()));
        if rng.chance(0.7) {
            props.push(PropSpot { kind, pos: Vec2::new(corner, y + BLOCK - CURB), seed: rng.next_u64() });
        }
    }
    props
}

/// Four signals on the corners of every real crossing, arms over the road.
fn signals(plan: &IslandPlan) -> Vec<SignalSpot> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let mut signals = Vec::new();
    let nodes = super::Blocks { min: IVec2::ZERO, max: plan.size + 1 };
    for node in nodes.iter().filter(|&n| plan.signalled(n)) {
        let c = node.as_vec2() * BLOCK;
        signals.push(SignalSpot { pos: c + Vec2::new(-CURB, -CURB), heading: FRAC_PI_2, vertical: true });
        signals.push(SignalSpot { pos: c + Vec2::new(CURB, CURB), heading: -FRAC_PI_2, vertical: true });
        signals.push(SignalSpot { pos: c + Vec2::new(-CURB, CURB), heading: PI, vertical: false });
        signals.push(SignalSpot { pos: c + Vec2::new(CURB, -CURB), heading: 0.0, vertical: false });
    }
    signals
}

/// Cars parked along the curb of east-west streets, mid-block, facing their traffic.
fn curb_parking(plan: &IslandPlan, rng: &mut Rng) -> Vec<ParkingSpot> {
    let mut spots = Vec::new();
    for s in plan.segments().into_iter().filter(|s| s.kind == RoadKind::Street && s.horizontal()) {
        if !rng.chance(0.3) {
            continue;
        }
        let x = (s.a.x as f32 + 0.5) * BLOCK + rng.range_f32(-30.0, 30.0);
        let road = s.a.y as f32 * BLOCK;
        let (y, heading) = if rng.chance(0.5) { (road - PARKED, 0.0) } else { (road + PARKED, std::f32::consts::PI) };
        spots.push(ParkingSpot { pos: Vec2::new(x, y), heading });
    }
    spots
}

/// The weapon caches: mid-block on a block's south sidewalk (in front of its
/// buildings, so the camera sees them), the first on the block nearest the
/// garage, each next one on the block farthest from all chosen so far.
/// Rockets and grenades alternate. The garage, landmark and contact blocks are left out.
fn cache_spots(plan: &IslandPlan, sites: &Sites) -> Vec<CacheSpot> {
    let eligible: Vec<IVec2> = plan.land_blocks().filter(|b| !sites.blocks().contains(b)).collect();
    let first = *eligible.iter().min_by_key(|b| ((**b - sites.garage).length_squared(), b.x, b.y)).unwrap();
    let mut chosen = vec![first];
    while chosen.len() < CACHES.min(eligible.len()) {
        let spread = |b: IVec2| chosen.iter().map(|c| (*c - b).length_squared()).min().unwrap();
        let next = *eligible.iter().max_by_key(|b| (spread(**b), -b.x, -b.y)).unwrap();
        chosen.push(next);
    }
    let curb = ROAD_HALF + SIDEWALK / 2.0;
    chosen
        .iter()
        .enumerate()
        .map(|(i, b)| CacheSpot { pos: Vec2::new((b.x as f32 + 0.5) * BLOCK, b.y as f32 * BLOCK + curb), rockets: i % 2 == 0 })
        .collect()
}

/// As in today's city: Vera on the sidewalk by her garage door, Marta and Teo
/// by the south-east corner of their blocks; each stepped west along the
/// sidewalk until clear of posts and walls.
fn place_contacts(city: &CityLayout, sites: &Sites) -> ContactSpots {
    let inset = ROAD_HALF + SIDEWALK / 2.0;
    let corner = |b: IVec2| Vec2::new((b.x + 1) as f32 * BLOCK - inset, b.y as f32 * BLOCK + inset);
    let walls = city.walls();
    let clear = |start: Vec2| {
        (0..12)
            .map(|k| start - Vec2::X * (k as f32 * 4.0))
            .find(|p| walls.iter().all(|w| crate::vehicle::physics::circle_vs_rect(*p, 4.0, *w).is_none()))
            .unwrap_or(start)
    };
    ContactSpots {
        vera: clear(Vec2::new(city.garage_drop.x + 34.0, sites.garage.y as f32 * BLOCK + inset)),
        marta: clear(corner(sites.laundromat)),
        teo: clear(corner(sites.radio_mast)),
    }
}
