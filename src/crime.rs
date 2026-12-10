//! Heat (police attention), police pursuit and getting busted.

use bevy::prelude::*;

use crate::art::textures;
use crate::city::island::IslandPlan;
use crate::city::layout::{BLOCK, Dir, ROAD_HALF, nearest_line};
use crate::game::{GameRng, GameSet, dt};
use crate::heli::Searchlight;
use crate::hud::Toast;
use crate::projection::z;
use crate::city::{City, Walls};
use crate::combat::police::{ARMED_HEAT, Deployed, Officer, Rival};
use crate::combat::ray;
use crate::jobs::Wallet;
use crate::player::{ForceExit, Player};
use crate::stacking::render::{DynamicStack, WorldPos};
use crate::vehicle::ai::{ENGAGE, Unstick, police_goal, police_target, search_spot, seek};
use crate::vehicle::{BeamImage, Car, CarArt, CarImpact, CarKind, PlayerDriven, PoliceDriver, spawn_car};

pub const MAX_HEAT: f32 = 5.0;
/// Seconds without an offense, out of police sight, before heat cools.
const COOL_DELAY: f32 = 5.0;
const COOL_RATE: f32 = 0.3;
/// At this heat (two stars) and under, cooling starts sooner and runs faster.
const LOW_HEAT: f32 = 2.0;
const LOW_COOL_DELAY: f32 = 3.0;
const LOW_COOL_RATE: f32 = 0.5;
/// Walls thinner than this (lamp posts, signals, bins) hide nobody.
const HIDES: f32 = 8.0;
/// A cruiser this close to the spot it drives to has got there.
const ARRIVED: f32 = 40.0;
/// Cruise speed while searching the roads around the last known position.
const SEARCH_CRUISE: f32 = 150.0;
/// How far new cruisers turn up from the last known position, and how close
/// to the player they may.
const DISPATCH_RING: std::ops::Range<f32> = 320.0..480.0;
const DISPATCH_CLEAR: f32 = 250.0;
/// Where they turn up when the ring lands mostly in the water (on a coast,
/// round the islet): a wider ring.
const DISPATCH_WIDE: std::ops::Range<f32> = 200.0..720.0;
/// The longest drive by road from a new cruiser to the last known position:
/// a spot across the water from it is no use.
const DISPATCH_ROAD: f32 = 900.0;
/// Random lane points tried in each ring, and road distances worked out at most.
const DISPATCH_TRIES: usize = 200;
const DISPATCH_ROAD_CHECKS: usize = 8;
/// How far the police see.
pub const SIGHT: f32 = 200.0;
const BUST_TIME: f32 = 1.5;
/// Above this heat (four stars) the police block the road ahead.
pub const ROADBLOCK_HEAT: f32 = 3.0;
/// Below this heat roadblocks and the helicopter are called off.
pub const CALL_OFF_HEAT: f32 = 3.0;
/// Seconds between roadblocks.
const ROADBLOCK_EVERY: f32 = 12.0;
/// How far ahead of the player a roadblock goes up.
const ROADBLOCK_AHEAD: std::ops::Range<f32> = 280.0..480.0;
/// When the road ahead crosses a bridge or ends at the coast: how far away
/// (in a straight line) a roadblock on a nearby road may go up instead, and
/// how much longer than that the drive there by road may be.
const ROADBLOCK_NEAR: std::ops::Range<f32> = 200.0..520.0;
const ROADBLOCK_DETOUR: f32 = 1.6;
/// At most this many nearby roads get their road distance worked out.
const ROADBLOCK_ROAD_CHECKS: usize = 4;
/// Slower than this, the player isn't heading anywhere to block.
const ROADBLOCK_MIN_SPEED: f32 = 40.0;

pub struct CrimePlugin;

impl Plugin for CrimePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Heat>()
            .init_resource::<BustTimer>()
            .init_resource::<SirenGlowImage>()
            .init_resource::<DispatchTimer>()
            .init_resource::<RoadblockTimer>()
            .init_resource::<LastSeen>()
            .add_message::<Offense>()
            .add_message::<Busted>()
            .add_systems(Update, police_drive.in_set(GameSet::Ai))
            .add_systems(
                Update,
                (crash_offenses, apply_heat, dispatch_police, roadblocks, bust, flash_sirens).chain().in_set(GameSet::Rules),
            );
    }
}

#[derive(Resource, Default)]
pub struct Heat {
    pub level: f32,
    calm: f32,
}

impl Heat {
    pub fn stars(&self) -> u32 {
        self.level.ceil() as u32
    }

    /// Advances the cool-down by `dt` seconds. Being `seen` (by the police
    /// or in the helicopter's searchlight) starts it over.
    pub fn tick(&mut self, dt: f32, seen: bool) {
        if self.level <= 0.0 {
            return;
        }
        if seen {
            self.calm = 0.0;
        }
        self.calm += dt;
        let (delay, rate) = if self.level <= LOW_HEAT { (LOW_COOL_DELAY, LOW_COOL_RATE) } else { (COOL_DELAY, COOL_RATE) };
        if self.calm > delay {
            self.level = (self.level - rate * dt).max(0.0);
        }
    }
}

/// Where the police think the player is.
#[derive(Resource, Default, Debug)]
pub struct LastSeen {
    /// Where the police last saw the player, or the latest crime scene;
    /// `None` once the heat is gone.
    pub pos: Option<Vec2>,
    /// The police saw the player on the last update.
    pub now: bool,
}

/// The kind of car the player takes, for the heat it draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theft {
    /// A parked car nobody is in.
    Parked,
    /// A car with a driver, pulled out of it.
    Carjack,
    /// A police cruiser.
    Cruiser,
}

/// Heat for taking a car, `seen` or not by the police. A parked car nobody
/// watched go is reported by no one; a robbed driver or a cruiser always is.
pub fn theft_heat(theft: Theft, seen: bool) -> f32 {
    match theft {
        Theft::Parked if seen => 0.4,
        Theft::Parked => 0.0,
        Theft::Carjack => 1.0,
        Theft::Cruiser => 2.0,
    }
}

/// True if police at `eye` see the player at `player`: within `SIGHT`, and
/// no building (a wall at least `HIDES` across) on the straight line between.
pub fn sees(eye: Vec2, player: Vec2, walls: &[Rect]) -> bool {
    let to = player - eye;
    let distance = to.length();
    if distance >= SIGHT {
        return false;
    }
    let Some(dir) = to.try_normalize() else { return true };
    walls
        .iter()
        .filter(|w| w.width().min(w.height()) >= HIDES)
        .all(|w| ray::ray_rect(eye, dir, *w).is_none_or(|t| t >= distance))
}

/// Where a cruiser that isn't closing in drives: the player while it `sees`
/// them; otherwise the spot it is `search`ing around the last known position,
/// or that position itself (the player's own, if nothing is known).
pub fn chase_goal(sees: bool, player: Vec2, last: Option<Vec2>, search: Option<Vec2>) -> Vec2 {
    if sees {
        return player;
    }
    search.or(last).unwrap_or(player)
}

/// A lane point for a new cruiser on a street or shore road of the island:
/// `DISPATCH_RING` from `around` (the last known position), no closer than
/// `DISPATCH_CLEAR` to the `player`, and at most `DISPATCH_ROAD` from
/// `around` by road. Where that ring is mostly water (a coast, the islet) a
/// wider ring is tried, then the lane nearest the ring. Bounded: a fixed
/// number of tries and road distances a call. `None` only when even the
/// nearest lane is on top of the player.
pub fn dispatch_spot(plan: &IslandPlan, rng: &mut crate::util::rng::Rng, around: Vec2, player: Vec2) -> Option<Vec2> {
    for ring in [DISPATCH_RING, DISPATCH_WIDE] {
        let checks = std::cell::Cell::new(0);
        let accept = |p: Vec2| {
            if p.distance(player) < DISPATCH_CLEAR || checks.get() >= DISPATCH_ROAD_CHECKS {
                return false;
            }
            checks.set(checks.get() + 1);
            crate::hud::minimap::route_length(&plan.route(p, around)) <= DISPATCH_ROAD
        };
        if let Some(spot) = crate::vehicle::ai::find_lane_spot(plan, rng, around, ring, DISPATCH_TRIES, accept) {
            return Some(spot.pos);
        }
    }
    let spot = plan.lane_spot(rng, around, DISPATCH_RING, &Dir::ALL).pos;
    (spot.distance(player) >= DISPATCH_CLEAR).then_some(spot)
}

/// Backs a cruiser out of a wall or post it drove into.
#[derive(Component, Default)]
struct Wedged(Unstick);

/// A cruiser searching the roads around a last known position.
#[derive(Component)]
struct Searching {
    /// The last known position it searches around.
    around: Vec2,
    /// The road spot it is driving to.
    spot: Vec2,
}

/// Something the police care about; the value is heat added.
#[derive(Message)]
pub struct Offense(pub f32);

/// The police just arrested the player.
#[derive(Message, Clone, Copy, Debug)]
pub struct Busted;

#[derive(Resource, Default)]
struct BustTimer(f32);

#[derive(Resource, Default)]
struct DispatchTimer(f32);

#[derive(Resource, Default)]
struct RoadblockTimer(f32);

/// A cruiser parked across the road at a roadblock. It doesn't drive, chase
/// or arrest; it is just in the way.
#[derive(Component)]
pub struct Roadblock;

/// The flashing pool of light around a police car's siren.
#[derive(Resource)]
pub struct SirenGlowImage(Handle<Image>);

impl FromWorld for SirenGlowImage {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        Self(images.add(textures::light_pool(26.0 * crate::projection::PPU, [255, 255, 255], 0.5).to_image()))
    }
}

#[derive(Component)]
struct SirenGlow;

fn crash_offenses(
    mut impacts: MessageReader<CarImpact>,
    player_car: Query<(), With<PlayerDriven>>,
    police: Query<&Car>,
    mut offenses: MessageWriter<Offense>,
) {
    for impact in impacts.read() {
        if !player_car.contains(impact.car) {
            continue;
        }
        match impact.other.and_then(|other| police.get(other).ok()) {
            Some(car) if car.kind == CarKind::Police => {
                offenses.write(Offense(0.8));
            }
            Some(_) if impact.speed > 60.0 => {
                offenses.write(Offense(0.25));
            }
            _ => {}
        }
    }
}

/// Police officers on foot (not gang members).
type PoliceOnFoot = (With<Officer>, Without<Rival>, Without<Player>);

/// Adds the heat of new offenses, cools it while the player is out of sight,
/// and keeps `LastSeen`: where the police saw the player (cruisers and
/// officers in sight past the buildings, the helicopter's searchlight), or
/// the scene of a new offense.
#[allow(clippy::too_many_arguments)]
fn apply_heat(
    time: Res<Time>,
    mut heat: ResMut<Heat>,
    mut last: ResMut<LastSeen>,
    walls: Res<Walls>,
    mut offenses: MessageReader<Offense>,
    player: Single<&WorldPos, With<Player>>,
    police: Query<&WorldPos, With<PoliceDriver>>,
    officers: Query<&WorldPos, PoliceOnFoot>,
    lights: Query<(&WorldPos, &Searchlight)>,
) {
    let mut crime = false;
    for offense in offenses.read() {
        heat.level = (heat.level + offense.0).min(MAX_HEAT);
        heat.calm = 0.0;
        crime = true;
    }
    let seen = police.iter().chain(&officers).any(|p| sees(p.0, player.0, &walls.0.between(p.0, player.0)))
        || lights.iter().any(|(spot, light)| light.lights(spot.0, player.0));
    heat.tick(dt(&time), seen);
    last.now = seen;
    if heat.level <= 0.0 {
        last.pos = None;
    } else if seen || crime || last.pos.is_none() {
        // Heat set without an offense (a job's alarm) starts from where the player is.
        last.pos = Some(player.0);
    }
}

/// A driving cruiser and its search and unstick state.
type Patrol<'a> = (Entity, &'a mut Car, Option<&'a Searching>, Option<&'a mut Wedged>);

/// Cruisers that see the player chase them (closing in to ram or box in);
/// the rest drive to where the player was last seen and search the roads
/// around it.
#[allow(clippy::too_many_arguments)]
fn police_drive(
    mut commands: Commands,
    time: Res<Time>,
    player: Single<(&Player, &WorldPos)>,
    player_cars: Query<&Car, Without<PoliceDriver>>,
    mut police: Query<Patrol, With<PoliceDriver>>,
    heat: Res<Heat>,
    last: Res<LastSeen>,
    (city, walls): (Res<City>, Res<Walls>),
    mut rng: ResMut<GameRng>,
) {
    let (driver, player) = player.into_inner();
    let plan = city.plan();
    let target = driver.driving.and_then(|e| player_cars.get(e).ok()).map(|c| c.state);
    let sight = |p: Vec2| sees(p, player.0, &walls.0.between(p, player.0));
    // Rank the cars closing in by distance: the nearest takes the front.
    let mut closing: Vec<(Entity, f32)> = police
        .iter()
        .filter(|(_, c, ..)| sight(c.state.pos))
        .map(|(e, c, ..)| (e, c.state.pos.distance(player.0)))
        .filter(|(_, d)| *d < ENGAGE)
        .collect();
    closing.sort_by(|a, b| a.1.total_cmp(&b.1));
    let known = last.pos.unwrap_or(player.0);
    for (entity, mut car, search, wedged) in &mut police {
        if heat.level <= 0.0 {
            // Called off: cruise away from the player.
            let away = car.state.pos + (car.state.pos - player.0).normalize_or_zero() * 200.0;
            car.input = seek(&car.state, police_target(plan, car.state.pos, away), 90.0);
            continue;
        }
        if let (Some(target), Some(role)) = (target, closing.iter().position(|(e, _)| *e == entity)) {
            let (goal, cruise) = police_goal(plan, role, &car.state, &target);
            car.input = seek(&car.state, goal, cruise);
            continue;
        }
        let spotted = sight(car.state.pos);
        // A search around an older position is over.
        let spot = search.filter(|s| !spotted && s.around == known).map(|s| s.spot);
        let goal = chase_goal(spotted, player.0, Some(known), spot);
        if !spotted && car.state.pos.distance(goal) < ARRIVED {
            // Got there and nobody in sight: try the roads around it.
            commands.entity(entity).insert(Searching { around: known, spot: search_spot(plan, known, &mut rng.0) });
        } else if search.is_some() && spot.is_none() {
            commands.entity(entity).remove::<Searching>();
        }
        let cruise = if spot.is_some() { SEARCH_CRUISE } else { 230.0 };
        let input = seek(&car.state, police_target(plan, car.state.pos, goal), cruise);
        car.input = match wedged {
            Some(mut wedged) => wedged.0.drive(input, car.state.vel.length(), dt(&time)),
            None => {
                commands.entity(entity).insert(Wedged::default());
                input
            }
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch_police(
    mut commands: Commands,
    time: Res<Time>,
    heat: Res<Heat>,
    mut timer: ResMut<DispatchTimer>,
    mut images: ResMut<Assets<Image>>,
    art: Res<CarArt>,
    beam: Res<BeamImage>,
    (glow, city): (Res<SirenGlowImage>, Res<City>),
    mut rng: ResMut<GameRng>,
    last: Res<LastSeen>,
    player: Single<&WorldPos, With<Player>>,
    police: Query<(Entity, &WorldPos), With<PoliceDriver>>,
    deployed: Query<(), With<Deployed>>,
) {
    let player = player.0;
    // Cruisers whose crews are out on foot still count towards the response.
    let mut count = deployed.iter().count();
    for (entity, pos) in &police {
        let far = pos.0.distance(player);
        if far > 900.0 || (heat.level <= 0.0 && far > 320.0) {
            commands.entity(entity).despawn();
        } else {
            count += 1;
        }
    }

    timer.0 -= dt(&time);
    let wanted = heat.stars().min(4) as usize;
    if count >= wanted || timer.0 > 0.0 {
        return;
    }
    // From around where the player was last seen, heading there.
    let around = last.pos.unwrap_or(player);
    if let Some(pos) = dispatch_spot(city.plan(), &mut rng.0, around, player) {
        let heading = (around - pos).to_angle();
        let car = spawn_cruiser(&mut commands, &mut images, &art, &beam, &glow, pos, heading);
        commands.entity(car).insert(PoliceDriver);
        timer.0 = 1.5;
    }
}

/// A police car with its siren glow; the caller says who (if anyone) drives it.
pub fn spawn_cruiser(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    art: &CarArt,
    beam: &BeamImage,
    glow: &SirenGlowImage,
    pos: Vec2,
    heading: f32,
) -> Entity {
    let car = spawn_car(commands, images, art, &beam.0, CarKind::Police, 0, pos, heading);
    commands.entity(car).with_child((
        Sprite::from_image(glow.0.clone()),
        Transform::from_xyz(0.0, 0.0, z::UNDER_OBJECTS + 0.1),
        SirenGlow,
    ));
    car
}

/// Where the police block the road ahead of a car at `pos` moving at `vel`:
/// the middle of a block (clear of both intersections) on the road it drives
/// along, `ROADBLOCK_AHEAD` ahead of it, with that road running unbroken
/// from the car to it (no bridge, no gap). Returns that point on the road's
/// center line and the direction of travel; `None` when the car is slow, off
/// the roads, or its road ends before then.
pub fn roadblock_spot(plan: &IslandPlan, pos: Vec2, vel: Vec2) -> Option<(Vec2, Dir)> {
    if vel.length() < ROADBLOCK_MIN_SPEED {
        return None;
    }
    let dir = match (vel.x.abs() >= vel.y.abs(), vel.x > 0.0, vel.y > 0.0) {
        (true, true, _) => Dir::East,
        (true, false, _) => Dir::West,
        (false, _, true) => Dir::North,
        (false, _, false) => Dir::South,
    };
    let (along, across) = if dir.is_vertical() { (pos.y, pos.x) } else { (pos.x, pos.y) };
    let road = nearest_line(across);
    if (across - road as f32 * BLOCK).abs() > ROAD_HALF {
        return None;
    }
    let sign = dir.vec().x + dir.vec().y;
    let ahead = |mid: f32| (mid - along) * sign;
    let here = (along / BLOCK).floor() as i32;
    let reach = (ROADBLOCK_AHEAD.end / BLOCK).ceil() as i32 + 1;
    let mid = (here - reach..=here + reach)
        .map(|block| (block as f32 + 0.5) * BLOCK)
        .filter(|&mid| ROADBLOCK_AHEAD.contains(&ahead(mid)))
        .min_by(|a, b| ahead(*a).total_cmp(&ahead(*b)))?;
    // Every block of road from the car's to the roadblock's is there, and none is a bridge.
    let (from, to) = (here.min((mid / BLOCK).floor() as i32), here.max((mid / BLOCK).floor() as i32));
    let unbroken = (from..=to).all(|block| {
        let at = (block as f32 + 0.5) * BLOCK;
        matches!(plan.lane_road(dir, road, at), Some(crate::city::island::RoadKind::Street | crate::city::island::RoadKind::Shore))
    });
    if !unbroken {
        return None;
    }
    let center = road as f32 * BLOCK;
    Some((if dir.is_vertical() { Vec2::new(center, mid) } else { Vec2::new(mid, center) }, dir))
}

/// Where the police block the road for a car at `pos` moving at `vel`: on
/// its own road ahead ([`roadblock_spot`]) or, where that road crosses a
/// bridge or ends at the coast, on a nearby road ahead ([`roadblock_nearby`]).
/// `None` when the car is slow or there is no road ahead at all.
pub fn roadblock_site(plan: &IslandPlan, pos: Vec2, vel: Vec2) -> Option<(Vec2, Dir)> {
    roadblock_spot(plan, pos, vel).or_else(|| roadblock_nearby(plan, pos, vel))
}

/// The middle of a street or shore road segment (never a bridge) ahead of a
/// car at `pos` moving at `vel`: `ROADBLOCK_NEAR` away in a straight line,
/// within about 70 degrees of the way it moves, and no more than
/// `ROADBLOCK_DETOUR` times that by road. The one nearest straight ahead
/// wins. Its center point and the way along it closest to the car's.
pub fn roadblock_nearby(plan: &IslandPlan, pos: Vec2, vel: Vec2) -> Option<(Vec2, Dir)> {
    use crate::city::island::RoadKind;
    if vel.length() < ROADBLOCK_MIN_SPEED {
        return None;
    }
    let forward = vel.normalize();
    let here = (pos / BLOCK).round().as_ivec2();
    let reach = (ROADBLOCK_NEAR.end / BLOCK).ceil() as i32 + 1;
    let mut candidates: Vec<(f32, Vec2, Dir)> = Vec::new();
    for y in here.y - reach..=here.y + reach {
        for x in here.x - reach..=here.x + reach {
            let node = IVec2::new(x, y);
            for axis in [Dir::East, Dir::North] {
                if !matches!(plan.road(node, axis), Some(RoadKind::Street | RoadKind::Shore)) {
                    continue;
                }
                let mid = IslandPlan::node_pos(node) + axis.vec() * BLOCK / 2.0;
                let to = mid - pos;
                let (far, ahead) = (to.length(), to.dot(forward));
                if !ROADBLOCK_NEAR.contains(&far) || ahead < far * 0.35 {
                    continue;
                }
                let dir = if axis.vec().dot(forward) >= 0.0 { axis } else { axis.left().left() };
                // How far off straight ahead it lies.
                candidates.push((far - ahead, mid, dir));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    candidates
        .into_iter()
        .take(ROADBLOCK_ROAD_CHECKS)
        .find(|(_, mid, _)| crate::hud::minimap::route_length(&plan.route(pos, *mid)) <= mid.distance(pos) * ROADBLOCK_DETOUR)
        .map(|(_, mid, dir)| (mid, dir))
}

/// The two cruisers of a roadblock at `center` across a road travelled along
/// `dir`: side by side across both lanes, noses out to the curbs, slightly
/// staggered. Positions and headings.
pub fn roadblock_cars(center: Vec2, dir: Dir) -> [(Vec2, f32); 2] {
    let (along, across) = (dir.vec(), dir.vec().perp());
    // Half a car length (22 units) either side of the center line.
    let side = 11.0;
    [
        (center + across * side + along * 3.0, (across + along * 0.15).to_angle()),
        (center - across * side - along * 3.0, (-across - along * 0.15).to_angle()),
    ]
}

/// At four stars the police block the road ahead of the player's car with two
/// parked cruisers; one roadblock at a time, cleared once left behind.
#[allow(clippy::too_many_arguments)]
fn roadblocks(
    mut commands: Commands,
    time: Res<Time>,
    heat: Res<Heat>,
    mut timer: ResMut<RoadblockTimer>,
    mut images: ResMut<Assets<Image>>,
    (art, beam, glow, city): (Res<CarArt>, Res<BeamImage>, Res<SirenGlowImage>, Res<City>),
    player: Single<(&Player, &WorldPos)>,
    cars: Query<(&Car, &WorldPos)>,
    blocks: Query<(Entity, &WorldPos, Has<PlayerDriven>), With<Roadblock>>,
) {
    let (driver, at) = player.into_inner();
    let mut active = 0;
    for (entity, pos, stolen) in &blocks {
        let far = pos.0.distance(at.0);
        if stolen {
            commands.entity(entity).remove::<Roadblock>();
        } else if far > 600.0 || (heat.level < CALL_OFF_HEAT && far > 350.0) {
            commands.entity(entity).despawn();
        } else {
            active += 1;
        }
    }
    timer.0 -= dt(&time);
    if active > 0 || timer.0 > 0.0 || heat.level <= ROADBLOCK_HEAT {
        return;
    }
    let Some(car) = driver.driving.and_then(|e| cars.get(e).ok()).map(|(c, _)| c.state) else { return };
    let Some((center, dir)) = roadblock_site(city.plan(), car.pos, car.vel) else { return };
    let clear = |p: Vec2| cars.iter().all(|(_, other)| other.0.distance(p) > 26.0);
    // Mid-block, or a little either way if a parked car is in the way.
    for shift in [0.0, 36.0, -36.0] {
        let spots = roadblock_cars(center + dir.vec() * shift, dir);
        if !spots.iter().all(|(p, _)| clear(*p)) {
            continue;
        }
        for (pos, heading) in spots {
            let car = spawn_cruiser(&mut commands, &mut images, &art, &beam, &glow, pos, heading);
            commands.entity(car).insert(Roadblock);
        }
        info!("roadblock: two cruisers across the {dir:?}bound road at {}", center + dir.vec() * shift);
        timer.0 = ROADBLOCK_EVERY;
        return;
    }
}

#[allow(clippy::too_many_arguments)]
fn bust(
    time: Res<Time>,
    mut timer: ResMut<BustTimer>,
    mut heat: ResMut<Heat>,
    mut wallet: ResMut<Wallet>,
    mut toast: ResMut<Toast>,
    mut exits: MessageWriter<ForceExit>,
    mut busted: MessageWriter<Busted>,
    player: Single<(&Player, &WorldPos)>,
    cars: Query<&Car>,
    police: Query<&WorldPos, With<PoliceDriver>>,
) {
    let (player, pos) = player.into_inner();
    let speed = player.driving.and_then(|e| cars.get(e).ok()).map_or(0.0, |c| c.state.vel.length());
    let reach = if player.driving.is_some() { 34.0 } else { 26.0 };
    // At armed heat on foot it's a shootout, not an arrest.
    let arrest = player.driving.is_some() || heat.level < ARMED_HEAT;
    let cornered =
        arrest && heat.level > 0.0 && speed < 30.0 && police.iter().any(|p| p.0.distance(pos.0) < reach);
    timer.0 = if cornered { timer.0 + dt(&time) } else { (timer.0 - dt(&time) * 0.5).max(0.0) };
    if timer.0 < BUST_TIME {
        return;
    }
    timer.0 = 0.0;
    heat.level = 0.0;
    let fine = (wallet.cash / 4).max(100).min(wallet.cash);
    wallet.cash -= fine;
    toast.show(format!("BUSTED  -${fine}"));
    exits.write(ForceExit);
    busted.write(Busted);
}

/// A police car, driving, parked with its crew out, or blocking the road.
type Cruiser = Or<(With<PoliceDriver>, With<Deployed>, With<Roadblock>)>;

fn flash_sirens(
    time: Res<Time>,
    mut stacks: Query<(&mut DynamicStack, &Children), Cruiser>,
    mut glows: Query<&mut Sprite, With<SirenGlow>>,
) {
    let frame = (time.elapsed_secs() * 5.0) as usize % 2;
    let color = if frame == 0 { Color::srgba(1.0, 0.2, 0.25, 1.0) } else { Color::srgba(0.25, 0.45, 1.0, 1.0) };
    for (mut stack, children) in &mut stacks {
        stack.frame = frame;
        for child in children {
            if let Ok(mut sprite) = glows.get_mut(*child) {
                sprite.color = color;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_round_heat_up() {
        let heat = |level| Heat { level, calm: 0.0 };
        assert_eq!(heat(0.0).stars(), 0);
        assert_eq!(heat(0.4).stars(), 1);
        assert_eq!(heat(2.0).stars(), 2);
    }

    #[test]
    fn being_seen_keeps_the_heat_from_cooling() {
        let mut lit = Heat { level: 4.5, calm: 0.0 };
        let mut hidden = Heat { level: 4.5, calm: 0.0 };
        for _ in 0..600 {
            lit.tick(1.0 / 30.0, true);
            hidden.tick(1.0 / 30.0, false);
        }
        assert_eq!(lit.level, 4.5, "seen the whole time");
        assert!(hidden.level < 4.5, "out of sight it cools after the delay");
    }

    /// Ticks `heat` out of sight for `secs` seconds at 30 fps.
    fn hide(heat: &mut Heat, secs: f32) {
        for _ in 0..(secs * 30.0).round() as usize {
            heat.tick(1.0 / 30.0, false);
        }
    }

    #[test]
    fn low_heat_cools_sooner_and_faster() {
        // Two stars and under: cooling starts after 3 s out of sight, 0.5 a second.
        let mut low = Heat { level: 2.0, calm: 0.0 };
        hide(&mut low, 2.8);
        assert_eq!(low.level, 2.0, "still waiting");
        hide(&mut low, 1.2);
        assert!((low.level - 1.5).abs() < 0.05, "0.5 a second after 3 s: {}", low.level);
        // One star from a seen theft is gone in under 4 s out of sight.
        let mut theft = Heat { level: 0.4, calm: 0.0 };
        hide(&mut theft, 4.0);
        assert_eq!(theft.level, 0.0);
        // Three stars and up stay as before: 5 s, then 0.3 a second.
        let mut high = Heat { level: 3.5, calm: 0.0 };
        hide(&mut high, 4.8);
        assert_eq!(high.level, 3.5, "still waiting");
        hide(&mut high, 1.2);
        assert!((high.level - 3.5 + 0.3).abs() < 0.03, "0.3 a second after 5 s: {}", high.level);
        // Being seen starts the wait over at any heat.
        let mut seen = Heat { level: 1.0, calm: 0.0 };
        hide(&mut seen, 2.8);
        seen.tick(1.0 / 30.0, true);
        hide(&mut seen, 2.8);
        assert_eq!(seen.level, 1.0);
    }

    #[test]
    fn police_see_only_what_is_in_sight() {
        let building = Rect::new(90.0, -50.0, 110.0, 50.0);
        assert!(!sees(Vec2::ZERO, Vec2::new(150.0, 0.0), &[building]), "a building in the way");
        assert!(sees(Vec2::ZERO, Vec2::new(150.0, 120.0), &[building]), "past its corner");
        assert!(sees(Vec2::ZERO, Vec2::new(0.0, SIGHT - 1.0), &[]));
        assert!(!sees(Vec2::ZERO, Vec2::new(0.0, SIGHT + 1.0), &[]), "too far");
        // Lamp posts, signals and bins hide nobody.
        let post = Rect::from_center_half_size(Vec2::new(50.0, 0.0), Vec2::splat(2.5));
        assert!(sees(Vec2::ZERO, Vec2::new(150.0, 0.0), &[post]));
    }

    #[test]
    fn only_a_seen_parked_car_theft_draws_heat() {
        assert_eq!(theft_heat(Theft::Parked, false), 0.0, "nobody saw it");
        assert_eq!(theft_heat(Theft::Parked, true), 0.4);
        assert_eq!(theft_heat(Theft::Carjack, false), 1.0, "the driver calls it in");
        assert_eq!(theft_heat(Theft::Carjack, true), 1.0);
        assert_eq!(theft_heat(Theft::Cruiser, false), 2.0);
        assert_eq!(theft_heat(Theft::Cruiser, true), 2.0);
    }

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

    #[test]
    fn new_cruisers_come_from_around_the_last_known_position() {
        let plan = plan();
        let mut rng = crate::util::rng::Rng::new(5);
        let at = IslandPlan::node_pos(inland_node());
        // Far from where the player is now.
        let last = at;
        let player = at + Vec2::new(4.0 * BLOCK, 4.0 * BLOCK);
        // Seen right beside where the player stands now; and by the harbour.
        let near = (at, at + Vec2::new(90.0, 0.0));
        let docks = crate::city::test_island().contacts.teo;
        // Inland the ring itself nearly always has a road; by the harbour basin
        // its spots across the water are too far by road and the wider ring helps.
        for (last, player, most) in [(last, player, 55), (near.0, near.1, 55), (docks, docks, 30)] {
            let spots: Vec<Vec2> = (0..60).filter_map(|_| dispatch_spot(plan, &mut rng, last, player)).collect();
            assert_eq!(spots.len(), 60, "a cruiser every time around {last}");
            let in_ring = spots.iter().filter(|s| DISPATCH_RING.contains(&s.distance(last))).count();
            assert!(in_ring >= most, "only {in_ring} in the ring around {last}");
            for spot in spots {
                assert!(DISPATCH_WIDE.contains(&spot.distance(last)), "{spot} is {} from the last known spot", spot.distance(last));
                assert!(spot.distance(player) >= 250.0, "{spot} on top of the player");
                assert!(plan.on_road(spot) && !plan.is_water(spot), "{spot} off the roads");
            }
        }
    }

    /// Spots on every coast (a quay edge every few blocks round the island)
    /// and in the middle of the islet.
    fn coast_spots() -> Vec<Vec2> {
        let plan = plan();
        let mut out = vec![plan.islet.world().center()];
        for d in Dir::ALL {
            out.extend(plan.quay_edges(d).into_iter().step_by(3));
        }
        out
    }

    #[test]
    fn cruisers_still_come_on_the_coast_and_to_the_islet_and_drive_in_from_near() {
        use crate::hud::minimap::route_length;
        let plan = plan();
        let mut rng = crate::util::rng::Rng::new(9);
        let places = coast_spots();
        assert!(places.len() > 20, "{}", places.len());
        let (mut calls, mut near_by_road) = (0, 0);
        for at in places {
            for _ in 0..20 {
                // Seen just now, where the player still is.
                let spot = dispatch_spot(plan, &mut rng, at, at).unwrap_or_else(|| panic!("no cruiser for {at}"));
                assert!(plan.on_road(spot) && !plan.is_water(spot) && plan.road_at(spot) != Some(crate::city::island::RoadKind::Bridge), "{spot} off the roads");
                assert!(spot.distance(at) >= DISPATCH_CLEAR, "{spot} on top of the player at {at}");
                calls += 1;
                near_by_road += usize::from(route_length(&plan.route(spot, at)) <= DISPATCH_ROAD);
            }
        }
        // All but the rare last-resort lane drive in from close by, not round the harbour or over a far bridge.
        assert!(near_by_road * 100 >= calls * 95, "{near_by_road} of {calls} within {DISPATCH_ROAD} by road");
    }

    /// A world with the player at `player`, a cruiser at `cruiser` heading
    /// east, `walls`, `heat` and what the police last knew.
    fn chase_world(player: Vec2, cruiser: Vec2, walls: Vec<Rect>, heat: f32, last: LastSeen) -> (World, Entity, Entity) {
        use crate::vehicle::physics::{CarInput, CarSpec, CarState};
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<Messages<Offense>>();
        world.insert_resource(Heat { level: heat, calm: 0.0 });
        world.insert_resource(last);
        world.insert_resource(crate::city::Walls::new(walls));
        world.insert_resource(crate::city::test_city());
        world.insert_resource(GameRng(crate::util::rng::Rng::new(1)));
        let player = world.spawn((Player { driving: None }, WorldPos(player))).id();
        let car = Car { state: CarState::new(cruiser, 0.0), spec: CarSpec::POLICE, input: CarInput::default(), health: 100.0, kind: CarKind::Police };
        let cruiser = world.spawn((car, WorldPos(cruiser), PoliceDriver)).id();
        (world, player, cruiser)
    }

    #[test]
    fn unseen_cruisers_head_for_the_last_known_position() {
        use bevy::ecs::system::RunSystemOnce;
        let at = IslandPlan::node_pos(inland_node());
        // The player is down the road ahead, behind a building; last seen up the cross road.
        let player = at + Vec2::new(150.0, 0.0);
        let last = at + Vec2::new(0.0, 150.0);
        let building = Rect::new(at.x + 60.0, at.y - 40.0, at.x + 90.0, at.y + 40.0);
        let input = |walls: Vec<Rect>| {
            let (mut world, ..) = chase_world(player, at, walls, 1.0, LastSeen { pos: Some(last), now: false });
            world.run_system_once(police_drive).unwrap();
            let mut cars = world.query::<&Car>();
            cars.single(&world).unwrap().input
        };
        let state = crate::vehicle::physics::CarState::new(at, 0.0);
        let to = |goal: Vec2| seek(&state, police_target(plan(), at, goal), 230.0);
        assert_ne!(to(last), to(player), "the two goals steer apart");
        assert_eq!(input(vec![building]), to(last), "out of sight: where they were last seen");
        assert_eq!(input(vec![]), to(player), "in sight: the player");
    }

    #[test]
    fn seeing_the_player_or_a_crime_updates_the_last_known_position() {
        use bevy::ecs::system::RunSystemOnce;
        let at = IslandPlan::node_pos(inland_node());
        let player = at + Vec2::new(150.0, 0.0);
        let old = at - Vec2::new(300.0, 0.0);
        let building = Rect::new(at.x + 60.0, at.y - 40.0, at.x + 90.0, at.y + 40.0);
        let known = |world: &World| (world.resource::<LastSeen>().pos, world.resource::<LastSeen>().now);

        // Behind a building: the police keep what they knew.
        let (mut world, player_entity, _) = chase_world(player, at, vec![building], 1.0, LastSeen { pos: Some(old), now: false });
        world.run_system_once(apply_heat).unwrap();
        assert_eq!(known(&world), (Some(old), false), "hidden");

        // In plain sight: they know where the player is.
        *world.resource_mut::<crate::city::Walls>() = crate::city::Walls::new(Vec::new());
        world.run_system_once(apply_heat).unwrap();
        assert_eq!(known(&world), (Some(player), true), "seen");

        // Out of sight, a new crime gives the police the scene.
        let scene = at + Vec2::new(600.0, 600.0);
        world.get_mut::<WorldPos>(player_entity).unwrap().0 = scene;
        world.run_system_once(apply_heat).unwrap();
        assert_eq!(known(&world), (Some(player), false), "gone: still the old spot");
        world.write_message(Offense(0.25));
        world.run_system_once(apply_heat).unwrap();
        assert_eq!(known(&world), (Some(scene), false), "the crime scene");

        // With the heat gone the police forget.
        world.resource_mut::<Messages<Offense>>().clear();
        world.resource_mut::<Heat>().level = 0.0;
        world.run_system_once(apply_heat).unwrap();
        assert_eq!(known(&world).0, None);
    }

    fn assert_good_spot(pos: Vec2, vel: Vec2) -> (Vec2, Dir) {
        let plan = plan();
        let (spot, dir) = roadblock_spot(plan, pos, vel).unwrap_or_else(|| panic!("no spot for {pos} {vel}"));
        assert_eq!(dir.vec(), vel.normalize(), "travel direction");
        let (along, across) = if dir.is_vertical() { (spot.y, spot.x) } else { (spot.x, spot.y) };
        let (from, side) = if dir.is_vertical() { (pos.y, pos.x) } else { (pos.x, pos.y) };
        assert_eq!(across, nearest_line(side) as f32 * BLOCK, "on the player's road");
        let ahead = (along - from) * (dir.vec().x + dir.vec().y);
        assert!(ROADBLOCK_AHEAD.contains(&ahead), "{ahead} ahead");
        assert_eq!(along.rem_euclid(BLOCK), BLOCK / 2.0, "mid-block");
        assert!(plan.on_road(spot) && plan.road_at(spot) != Some(crate::city::island::RoadKind::Bridge), "{spot} on a road, not a bridge");
        (spot, dir)
    }

    /// The longest straight run of streets east-west: its row and first and last block.
    fn long_street() -> (i32, i32, i32) {
        let plan = plan();
        let mut best = (0, 0, 0);
        for y in 0..=plan.size.y {
            let mut run = 0;
            for x in 0..=plan.size.x {
                if plan.road(IVec2::new(x, y), Dir::East) == Some(crate::city::island::RoadKind::Street) {
                    run += 1;
                    if run > best.2 - best.1 {
                        best = (y, x + 1 - run, x + 1);
                    }
                } else {
                    run = 0;
                }
            }
        }
        best
    }

    #[test]
    fn roadblocks_go_up_ahead_on_the_players_road() {
        let (y, x0, x1) = long_street();
        assert!(x1 - x0 >= 6, "a long street: {x0}..{x1}");
        let road = y as f32 * BLOCK;
        assert_good_spot(Vec2::new((x0 as f32 + 0.3) * BLOCK, road + 10.0), Vec2::new(150.0, 0.0));
        assert_good_spot(Vec2::new((x1 as f32 - 0.3) * BLOCK, road - 8.0), Vec2::new(-150.0, 0.0));
        let n = inland_node();
        let x = n.x as f32 * BLOCK;
        assert_good_spot(Vec2::new(x - 20.0, n.y as f32 * BLOCK - 100.0), Vec2::new(0.0, 200.0));
        assert_good_spot(Vec2::new(x + 5.0, n.y as f32 * BLOCK + 100.0), Vec2::new(0.0, -90.0));
        // Through an intersection it follows the way the car moves.
        let (spot, dir) = assert_good_spot(IslandPlan::node_pos(n), Vec2::new(0.0, 120.0));
        assert_eq!((dir, spot.x), (Dir::North, x));
    }

    #[test]
    fn no_roadblock_off_the_road_when_slow_or_where_the_road_ends() {
        let plan = plan();
        let n = inland_node();
        let road = n.y as f32 * BLOCK;
        let at = IslandPlan::node_pos(n);
        assert_eq!(roadblock_spot(plan, at + Vec2::splat(BLOCK / 2.0), Vec2::new(150.0, 0.0)), None, "inside a block");
        assert_eq!(roadblock_spot(plan, Vec2::new(at.x + 30.0, road), Vec2::new(10.0, 0.0)), None, "barely moving");
        assert_eq!(roadblock_spot(plan, Vec2::new(at.x + 30.0, road), Vec2::ZERO), None, "parked");
        assert_eq!(roadblock_spot(plan, Vec2::new(at.x + 40.0, at.y + 100.0), Vec2::new(0.0, 150.0)), None, "on the sidewalk");
        // Heading out over a quay at the coast: the road ends there.
        let corner = plan
            .nodes()
            .iter()
            .find(|&n| plan.road(n, Dir::North).is_none() && plan.road(n, Dir::South).is_some() && plan.road(n - IVec2::Y, Dir::South).is_some())
            .unwrap();
        let coming = IslandPlan::node_pos(corner) - Vec2::Y * 100.0;
        assert_eq!(roadblock_spot(plan, coming, Vec2::new(0.0, 150.0)), None, "nothing ahead but the water");
        // Heading onto a bridge: no roadblock on it.
        let bridge = plan.bridges[0];
        let dir = (bridge.to - bridge.from).as_vec2().normalize();
        let before = IslandPlan::node_pos(bridge.from) - dir * 60.0;
        assert_eq!(roadblock_spot(plan, before, dir * 150.0), None, "a bridge ahead");
    }

    /// A roadblock from `roadblock_site` for a car at `pos` moving at `vel`:
    /// mid-block on a street or shore road ahead of it, in reach by road.
    fn assert_site(pos: Vec2, vel: Vec2) -> (Vec2, Dir) {
        use crate::city::island::RoadKind;
        let plan = plan();
        let (center, dir) = roadblock_site(plan, pos, vel).unwrap_or_else(|| panic!("no roadblock for {pos} {vel}"));
        assert!(matches!(plan.road_at(center), Some(RoadKind::Street | RoadKind::Shore)), "{center} on {:?}", plan.road_at(center));
        assert!(!plan.is_water(center));
        let to = center - pos;
        assert!(to.dot(vel) > 0.0, "{center} is behind the car at {pos}");
        assert!(to.length() >= ROADBLOCK_NEAR.start && to.length() < ROADBLOCK_NEAR.end, "{} away", to.length());
        let road = crate::hud::minimap::route_length(&plan.route(pos, center));
        assert!(road <= to.length() * ROADBLOCK_DETOUR + 1e-3, "{road} by road for {} straight", to.length());
        // Mid-block, across the road it stands on, so both cruisers fit.
        let along = if dir.is_vertical() { center.y } else { center.x };
        assert!((along.rem_euclid(BLOCK) - BLOCK / 2.0).abs() < 1e-3, "{center} not mid-block");
        for (car, _) in roadblock_cars(center, dir) {
            assert!(plan.on_road(car), "{car}");
        }
        (center, dir)
    }

    #[test]
    fn where_the_road_ahead_ends_or_crosses_a_bridge_a_nearby_road_is_blocked() {
        let plan = plan();
        // Its own road ahead still comes first.
        let n = inland_node();
        let on_road = Vec2::new(n.x as f32 * BLOCK - 20.0, n.y as f32 * BLOCK - 100.0);
        assert_eq!(roadblock_site(plan, on_road, Vec2::new(0.0, 200.0)), roadblock_spot(plan, on_road, Vec2::new(0.0, 200.0)));
        // Heading for the coast: every road that ends at a north shore road.
        let ends: Vec<IVec2> = plan
            .nodes()
            .iter()
            .filter(|&n| plan.road(n, Dir::North).is_none() && plan.road(n, Dir::South).is_some() && plan.road(n - IVec2::Y, Dir::South).is_some())
            .collect();
        assert!(ends.len() >= 3);
        let mut found = 0;
        for end in &ends {
            let coming = IslandPlan::node_pos(*end) - Vec2::new(8.0, 100.0);
            assert_eq!(roadblock_spot(plan, coming, Vec2::new(0.0, 150.0)), None, "the road ends at {end}");
            if roadblock_site(plan, coming, Vec2::new(0.0, 150.0)).is_some() {
                assert_site(coming, Vec2::new(0.0, 150.0));
                found += 1;
            }
        }
        assert!(found * 4 >= ends.len() * 3, "a nearby road for only {found} of {} coast ends", ends.len());
        // Heading onto a bridge: blocked on a road past it or beside it, never on it.
        for bridge in &plan.bridges {
            let dir = (bridge.to - bridge.from).as_vec2().normalize();
            let before = IslandPlan::node_pos(bridge.from) - dir * 60.0;
            assert_eq!(roadblock_spot(plan, before, dir * 150.0), None);
            assert_site(before, dir * 150.0);
        }
        // Still nothing for a car barely moving.
        assert_eq!(roadblock_site(plan, IslandPlan::node_pos(ends[0]) - Vec2::Y * 100.0, Vec2::new(0.0, 20.0)), None);
    }

    #[test]
    fn roadblock_cruisers_close_both_lanes() {
        for dir in Dir::ALL {
            let n = inland_node().as_vec2();
            let center = if dir.is_vertical() { Vec2::new(n.x, n.y + 0.5) * BLOCK } else { Vec2::new(n.x + 0.5, n.y) * BLOCK };
            let cars = roadblock_cars(center, dir);
            let across = dir.vec().perp();
            for (pos, heading) in cars {
                assert!(plan().on_road(pos));
                // Parked across the road, not along it.
                assert!(Vec2::from_angle(heading).dot(dir.vec()).abs() < 0.3, "{dir:?}");
            }
            // Side by side: 22 units long each, they leave the curbs less than a car width.
            let offsets: Vec<f32> = cars.iter().map(|(p, _)| (*p - center).dot(across)).collect();
            assert!(offsets[0] * offsets[1] < 0.0, "one each side of the center line");
            for offset in offsets {
                let gap = ROAD_HALF - (offset.abs() + 11.0);
                assert!((0.0..12.0).contains(&gap), "gap {gap}");
            }
        }
    }
}
