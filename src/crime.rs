//! Heat (police attention), police pursuit and getting busted.

use bevy::prelude::*;

use crate::art::textures;
use crate::city::layout::{BLOCK, Dir, GRID, ROAD_HALF, lane_point, nearest_line};
use crate::game::{GameRng, GameSet, dt};
use crate::heli::Searchlight;
use crate::hud::Toast;
use crate::projection::z;
use crate::combat::police::{ARMED_HEAT, Deployed};
use crate::jobs::Wallet;
use crate::player::{ForceExit, Player};
use crate::stacking::render::{DynamicStack, WorldPos};
use crate::vehicle::ai::{ENGAGE, police_goal, police_target, seek};
use crate::vehicle::{BeamImage, Car, CarArt, CarImpact, CarKind, PlayerDriven, PoliceDriver, spawn_car};

pub const MAX_HEAT: f32 = 5.0;
/// Seconds without an offense, out of police sight, before heat cools.
const COOL_DELAY: f32 = 5.0;
const COOL_RATE: f32 = 0.3;
const SIGHT: f32 = 200.0;
const BUST_TIME: f32 = 1.5;
/// Above this heat (four stars) the police block the road ahead.
pub const ROADBLOCK_HEAT: f32 = 3.0;
/// Below this heat roadblocks and the helicopter are called off.
pub const CALL_OFF_HEAT: f32 = 3.0;
/// Seconds between roadblocks.
const ROADBLOCK_EVERY: f32 = 12.0;
/// How far ahead of the player a roadblock goes up.
const ROADBLOCK_AHEAD: std::ops::Range<f32> = 280.0..480.0;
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
        if self.calm > COOL_DELAY {
            self.level = (self.level - COOL_RATE * dt).max(0.0);
        }
    }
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

#[derive(Resource)]
struct SirenGlowImage(Handle<Image>);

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

fn apply_heat(
    time: Res<Time>,
    mut heat: ResMut<Heat>,
    mut offenses: MessageReader<Offense>,
    player: Single<&WorldPos, With<Player>>,
    police: Query<&WorldPos, With<PoliceDriver>>,
    lights: Query<(&WorldPos, &Searchlight)>,
) {
    for offense in offenses.read() {
        heat.level = (heat.level + offense.0).min(MAX_HEAT);
        heat.calm = 0.0;
    }
    let seen = police.iter().any(|p| p.0.distance(player.0) < SIGHT)
        || lights.iter().any(|(spot, light)| light.lights(spot.0, player.0));
    heat.tick(dt(&time), seen);
}

fn police_drive(
    player: Single<(&Player, &WorldPos)>,
    player_cars: Query<&Car, Without<PoliceDriver>>,
    mut police: Query<(Entity, &mut Car), With<PoliceDriver>>,
    heat: Res<Heat>,
) {
    let (driver, player) = player.into_inner();
    let target = driver.driving.and_then(|e| player_cars.get(e).ok()).map(|c| c.state);
    // Rank the cars closing in by distance: the nearest takes the front.
    let mut closing: Vec<(Entity, f32)> =
        police.iter().map(|(e, c)| (e, c.state.pos.distance(player.0))).filter(|(_, d)| *d < ENGAGE).collect();
    closing.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (entity, mut car) in &mut police {
        if heat.level <= 0.0 {
            // Called off: cruise away from the player.
            let away = car.state.pos + (car.state.pos - player.0).normalize_or_zero() * 200.0;
            car.input = seek(&car.state, police_target(car.state.pos, away), 90.0);
            continue;
        }
        if let (Some(target), Some(role)) = (target, closing.iter().position(|(e, _)| *e == entity)) {
            let (goal, cruise) = police_goal(role, &car.state, &target);
            car.input = seek(&car.state, goal, cruise);
            continue;
        }
        let goal = police_target(car.state.pos, player.0);
        car.input = seek(&car.state, goal, 230.0);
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
    glow: Res<SirenGlowImage>,
    mut rng: ResMut<GameRng>,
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
    for _ in 0..20 {
        let rng = &mut rng.0;
        let dir = *rng.pick(&Dir::ALL);
        let road = rng.range_i32(0, GRID);
        let along = rng.range_i32(0, GRID - 1) as f32 * BLOCK + rng.range_f32(ROAD_HALF + 20.0, BLOCK - ROAD_HALF - 20.0);
        let pos = lane_point(dir, road, along);
        if !(320.0..480.0).contains(&pos.distance(player)) {
            continue;
        }
        let heading = (player - pos).to_angle();
        let car = spawn_cruiser(&mut commands, &mut images, &art, &beam, &glow, pos, heading);
        commands.entity(car).insert(PoliceDriver);
        timer.0 = 1.5;
        break;
    }
}

/// A police car with its siren glow; the caller says who (if anyone) drives it.
fn spawn_cruiser(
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
/// along, `ROADBLOCK_AHEAD` ahead of it, inside the city. Returns that point on
/// the road's center line and the direction of travel; `None` when the car is
/// slow, off the roads, or about to leave the city.
pub fn roadblock_spot(pos: Vec2, vel: Vec2) -> Option<(Vec2, Dir)> {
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
    let mid = (0..GRID)
        .map(|block| (block as f32 + 0.5) * BLOCK)
        .filter(|&mid| ROADBLOCK_AHEAD.contains(&ahead(mid)))
        .min_by(|a, b| ahead(*a).total_cmp(&ahead(*b)))?;
    let center = road as f32 * BLOCK;
    Some((if dir.is_vertical() { Vec2::new(center, mid) } else { Vec2::new(mid, center) }, dir))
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
    (art, beam, glow): (Res<CarArt>, Res<BeamImage>, Res<SirenGlowImage>),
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
    let Some((center, dir)) = roadblock_spot(car.pos, car.vel) else { return };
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

    fn assert_good_spot(pos: Vec2, vel: Vec2) -> (Vec2, Dir) {
        let (spot, dir) = roadblock_spot(pos, vel).unwrap_or_else(|| panic!("no spot for {pos} {vel}"));
        assert_eq!(dir.vec(), vel.normalize(), "travel direction");
        let (along, across) = if dir.is_vertical() { (spot.y, spot.x) } else { (spot.x, spot.y) };
        let (from, side) = if dir.is_vertical() { (pos.y, pos.x) } else { (pos.x, pos.y) };
        assert_eq!(across, nearest_line(side) as f32 * BLOCK, "on the player's road");
        let ahead = (along - from) * (dir.vec().x + dir.vec().y);
        assert!(ROADBLOCK_AHEAD.contains(&ahead), "{ahead} ahead");
        assert_eq!(along.rem_euclid(BLOCK), BLOCK / 2.0, "mid-block");
        let size = crate::city::layout::city_size();
        assert!((0.0..=size).contains(&spot.x) && (0.0..=size).contains(&spot.y), "{spot} inside the city");
        (spot, dir)
    }

    #[test]
    fn roadblocks_go_up_ahead_on_the_players_road() {
        let road = 3.0 * BLOCK;
        assert_good_spot(Vec2::new(300.0, road + 10.0), Vec2::new(150.0, 0.0));
        assert_good_spot(Vec2::new(1200.0, road - 8.0), Vec2::new(-150.0, 0.0));
        assert_good_spot(Vec2::new(road - 20.0, 200.0), Vec2::new(0.0, 200.0));
        assert_good_spot(Vec2::new(road + 5.0, 1300.0), Vec2::new(0.0, -90.0));
        // Through an intersection it follows the way the car moves.
        let (spot, dir) = assert_good_spot(Vec2::new(road, road), Vec2::new(0.0, 120.0));
        assert_eq!((dir, spot.x), (Dir::North, road));
    }

    #[test]
    fn no_roadblock_off_the_road_when_slow_or_at_the_city_edge() {
        let road = 3.0 * BLOCK;
        assert_eq!(roadblock_spot(Vec2::splat(2.5 * BLOCK), Vec2::new(150.0, 0.0)), None, "inside a block");
        assert_eq!(roadblock_spot(Vec2::new(300.0, road), Vec2::new(10.0, 0.0)), None, "barely moving");
        assert_eq!(roadblock_spot(Vec2::new(300.0, road), Vec2::ZERO), None, "parked");
        let edge = crate::city::layout::city_size() - 150.0;
        assert_eq!(roadblock_spot(Vec2::new(edge, road), Vec2::new(150.0, 0.0)), None, "nothing ahead but the edge");
        assert_eq!(roadblock_spot(Vec2::new(road + 40.0, 500.0), Vec2::new(0.0, 150.0)), None, "on the sidewalk");
    }

    #[test]
    fn roadblock_cruisers_close_both_lanes() {
        use crate::city::layout::on_road;
        for dir in Dir::ALL {
            let center = Vec2::new(4.5 * BLOCK, 2.0 * BLOCK);
            let center = if dir.is_vertical() { Vec2::new(center.y, center.x) } else { center };
            let cars = roadblock_cars(center, dir);
            let across = dir.vec().perp();
            for (pos, heading) in cars {
                assert!(on_road(pos));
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
