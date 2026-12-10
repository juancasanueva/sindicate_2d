//! Cars: components, spawning, physics systems and traffic.

pub mod ai;
pub mod damage;
pub mod physics;
pub mod water;

use std::sync::Arc;

use bevy::prelude::*;
use bevy::sprite::Anchor;

use self::ai::Route;
use self::physics::{CarInput, CarSpec, CarState};
use crate::art::models::{self, palette};
use crate::art::textures;
use crate::audio::{Sfx, Sound};
use crate::city::island::IslandPlan;
use crate::city::layout::{self, BLOCK, Dir, ROAD_HALF, lane_point};
use crate::city::{City, SignalClock, Walls};
use crate::game::{GameRng, GameSet, dt};
use crate::player::Player;
use crate::projection::{self, SQUASH, z};
use crate::stacking::render::{Heading, WorldPos, dynamic_stack};
use crate::stacking::sheet::SliceSheet;

pub struct VehiclePlugin;

impl Plugin for VehiclePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(CarArt::build())
            .init_resource::<BeamImage>()
            .init_resource::<damage::DamageArt>()
            .init_resource::<water::WaterArt>()
            .add_message::<CarImpact>()
            .add_message::<damage::Explosion>()
            .add_systems(Update, (player_drive_input, traffic_ai).in_set(GameSet::Ai))
            .add_systems(Update, (drive_cars, water::enter_water, (damage_cars, damage::dent_on_impact)).chain().in_set(GameSet::Physics))
            .add_systems(Update, (water::sink_cars, water::swimmer_rings).in_set(GameSet::Rules))
            .add_systems(Update, water::animate_water.in_set(GameSet::Present))
            .add_systems(
                Update,
                water::show_sinking
                    .in_set(GameSet::Present)
                    .after(crate::stacking::render::place_on_screen)
                    .before(crate::city::sort_around_buildings),
            )
            .add_systems(Update, (maintain_traffic, update_headlights, crash_sounds).in_set(GameSet::Rules))
            .add_systems(
                Update,
                (damage::ignite, damage::burn_down, damage::blast_cars, damage::clear_far_wrecks).chain().in_set(GameSet::Rules),
            )
            .add_systems(Update, (damage::smoke_and_fire, damage::animate_particles).in_set(GameSet::Present));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarKind {
    Civilian,
    Police,
}

#[derive(Component)]
pub struct Car {
    pub state: CarState,
    pub spec: CarSpec,
    pub input: CarInput,
    /// 0..100; at 0 the engine dies.
    pub health: f32,
    pub kind: CarKind,
}

/// The car the player drives.
#[derive(Component)]
pub struct PlayerDriven;

#[derive(Component)]
pub struct TrafficDriver {
    pub route: Route,
    blocked: f32,
    honk_in: f32,
}

#[derive(Component)]
pub struct PoliceDriver;

/// Headlight beam entities of a car (children of the car): one per lamp.
#[derive(Component)]
pub struct Headlights {
    pivot: Entity,
    beams: [Entity; 2],
}

/// World units from the car's center line to each headlight (the lamps sit
/// 7.5 voxels off center in the car model).
const HEADLIGHT_SIDE: f32 = 3.75;
/// World units from the car's center to its lamps.
const HEADLIGHT_AHEAD: f32 = 10.0;

/// Where the two beams start, in the beam pivot's frame (camera frame in
/// screen pixels, before the squash), for a car pointing along `angle`.
fn beam_offsets(angle: f32) -> [Vec2; 2] {
    let ahead = Vec2::from_angle(angle);
    let side = ahead.perp() * HEADLIGHT_SIDE;
    [(ahead * HEADLIGHT_AHEAD + side) * projection::PPU, (ahead * HEADLIGHT_AHEAD - side) * projection::PPU]
}

#[derive(Message, Clone, Copy, Debug)]
pub struct CarImpact {
    pub car: Entity,
    pub other: Option<Entity>,
    pub speed: f32,
    /// World direction from the car towards what it hit.
    pub toward: Vec2,
}

#[derive(Resource)]
pub struct CarArt {
    pub civilian: Vec<Arc<SliceSheet>>,
    /// Two frames with the siren colors swapped.
    pub police: Vec<Arc<SliceSheet>>,
}

impl CarArt {
    fn build() -> Self {
        use models::Body;
        let sheet = |body, paint| Arc::new(models::car(body, paint).to_slice_sheet());
        let mut civilian: Vec<_> = palette::CAR_PAINT.iter().map(|&paint| sheet(Body::Sedan, paint)).collect();
        civilian.extend(palette::CAR_PAINT[..4].iter().map(|&paint| sheet(Body::Van, paint)));
        civilian.extend([sheet(Body::Taxi, palette::TAXI_YELLOW), sheet(Body::Taxi, palette::TAXI_YELLOW)]);
        let lit = models::car(Body::Police, palette::POLICE_BLACK);
        let mut swapped = lit.clone();
        for z in 0..swapped.h {
            for y in 0..swapped.d {
                for x in 0..swapped.w {
                    let v = lit.get(x, y, z);
                    let flipped = match v {
                        Some(p) if p == palette::SIREN_RED => Some(palette::SIREN_BLUE),
                        Some(p) if p == palette::SIREN_BLUE => Some(palette::SIREN_RED),
                        other => other,
                    };
                    swapped.set(x as i32, y as i32, z as i32, flipped);
                }
            }
        }
        Self {
            civilian,
            police: vec![Arc::new(lit.to_slice_sheet()), Arc::new(swapped.to_slice_sheet())],
        }
    }
}

/// The headlight beam texture shared by every car.
#[derive(Resource)]
pub struct BeamImage(pub Handle<Image>);

impl FromWorld for BeamImage {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        Self(images.add(textures::headlight_cone(92, 0.24).to_image()))
    }
}

/// Spawns a car with its headlights. `paint` picks the civilian color.
#[allow(clippy::too_many_arguments)]
pub fn spawn_car(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    art: &CarArt,
    beam: &Handle<Image>,
    kind: CarKind,
    paint: usize,
    pos: Vec2,
    heading: f32,
) -> Entity {
    let (frames, spec) = match kind {
        CarKind::Civilian => (vec![art.civilian[paint % art.civilian.len()].clone()], CarSpec::CIVILIAN),
        CarKind::Police => (art.police.clone(), CarSpec::POLICE),
    };
    let car = commands
        .spawn((
            dynamic_stack(images, frames, pos, heading),
            Car { state: CarState::new(pos, heading), spec, input: CarInput::default(), health: 100.0, kind },
        ))
        .id();
    let beams = [0, 1].map(|_| commands.spawn((Sprite::from_image(beam.clone()), Anchor(Vec2::new(-0.5, 0.0)), Transform::default())).id());
    // The pivot squashes the turned beam, like the stacks; children inherit the car's place.
    let pivot = commands
        .spawn((
            Transform { translation: Vec3::new(0.0, 0.0, z::UNDER_OBJECTS), scale: Vec3::new(1.0, SQUASH, 1.0), ..default() },
            Visibility::Hidden,
            ChildOf(car),
        ))
        .add_children(&beams)
        .id();
    commands.entity(car).insert(Headlights { pivot, beams });
    car
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_civilian(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    art: &CarArt,
    beam: &BeamImage,
    rng: &mut crate::util::rng::Rng,
    pos: Vec2,
    heading: f32,
) -> Entity {
    let paint = rng.range_i32(0, art.civilian.len() as i32 - 1) as usize;
    spawn_car(commands, images, art, &beam.0, CarKind::Civilian, paint, pos, heading)
}

fn player_drive_input(keys: Res<ButtonInput<KeyCode>>, mut cars: Query<&mut Car, (With<PlayerDriven>, Without<water::Sinking>)>) {
    for mut car in &mut cars {
        let axis = |pos: KeyCode, neg: KeyCode| f32::from(keys.pressed(pos) as u8) - f32::from(keys.pressed(neg) as u8);
        car.input = CarInput {
            throttle: axis(KeyCode::KeyW, KeyCode::KeyS),
            steer: axis(KeyCode::KeyA, KeyCode::KeyD),
            handbrake: keys.pressed(KeyCode::Space),
        };
    }
}

/// Things traffic stops for.
type Obstacle = Or<(With<Car>, With<Player>)>;
/// An obstacle and who it is: traffic, the player's car, the player on foot.
type Blocker = (Entity, &'static WorldPos, Has<TrafficDriver>, Has<PlayerDriven>, Has<Player>);
/// Who, if anyone, is driving a car.
type Driven = (Has<PlayerDriven>, Has<TrafficDriver>, Has<PoliceDriver>);

#[allow(clippy::too_many_arguments)]
fn traffic_ai(
    time: Res<Time>,
    city: Res<City>,
    clock: Res<SignalClock>,
    mut rng: ResMut<GameRng>,
    mut drivers: Query<(Entity, &mut Car, &mut TrafficDriver)>,
    others: Query<Blocker, Obstacle>,
    mut sfx: MessageWriter<Sfx>,
) {
    let dt = dt(&time);
    for (entity, mut car, mut driver) in &mut drivers {
        driver.route.update(city.plan(), car.state.pos, &mut rng.0);
        let mut input = ai::seek(&car.state, driver.route.target(), 85.0);

        let light = layout::signal_light(driver.route.dir.is_vertical(), clock.0);
        if let Some(distance) = ai::stop_distance(city.plan(), &driver.route, car.state.pos, light) {
            input.throttle = input.throttle.min(ai::brake_for(&car.state, distance));
        }

        let fwd = car.state.forward();
        let blocker = others.iter().find(|(other, pos, ..)| {
            let rel = pos.0 - car.state.pos;
            let ahead = rel.dot(fwd);
            *other != entity && ahead > 0.0 && ahead < 32.0 && rel.dot(fwd.perp()).abs() < 9.0
        });
        driver.blocked = if blocker.is_some() { driver.blocked + dt } else { 0.0 };
        driver.honk_in -= dt;
        if let Some((_, _, in_traffic, by_player_car, by_player)) = blocker {
            // Queue patiently behind traffic; lean on the horn for anyone else.
            let rude = by_player_car || by_player || !in_traffic;
            let patience = if in_traffic { 12.0 } else { 3.0 };
            if driver.blocked < patience {
                input.throttle = if car.state.forward_speed() > 2.0 { -1.0 } else { 0.0 };
            }
            if driver.honk_in <= 0.0 && driver.blocked > if rude { 1.0 } else { 6.0 } {
                sfx.write(Sfx { sound: Sound::Horn, pos: car.state.pos, loudness: 0.6 });
                driver.honk_in = rng.0.range_f32(2.5, 5.0);
            }
        }
        car.input = input;
    }
}

fn crash_sounds(mut impacts: MessageReader<CarImpact>, cars: Query<&Car>, mut sfx: MessageWriter<Sfx>) {
    for impact in impacts.read() {
        if let Ok(car) = cars.get(impact.car) {
            let loudness = (impact.speed / 120.0).clamp(0.2, 1.0);
            sfx.write(Sfx { sound: Sound::Crash, pos: car.state.pos, loudness });
        }
    }
}

fn drive_cars(
    time: Res<Time>,
    walls: Res<Walls>,
    mut cars: Query<(Entity, &mut Car, &mut WorldPos, &mut Heading, Has<water::Sinking>)>,
    mut impacts: MessageWriter<CarImpact>,
) {
    let dt = dt(&time);
    for (entity, mut car, _, _, sinking) in &mut cars {
        // A sinking car has no engine or steering left, and the water holds it back.
        let input = if sinking {
            CarInput::default()
        } else if car.health > 0.0 {
            car.input
        } else {
            CarInput { throttle: 0.0, ..car.input }
        };
        let mut state = physics::step(car.state, input, &car.spec, dt);
        if sinking {
            state.vel = water::water_drag(state.vel, dt);
        }
        let toward = state.vel.try_normalize().unwrap_or(state.forward());
        let near = walls.0.around(state.pos, physics::WALL_REACH);
        let impact = physics::collide_with_walls(&mut state, &near);
        car.state = state;
        if impact > 30.0 {
            impacts.write(CarImpact { car: entity, other: None, speed: impact, toward });
        }
    }

    let mut pairs = cars.iter_combinations_mut();
    while let Some([(ea, mut a, ..), (eb, mut b, ..)]) = pairs.fetch_next() {
        if a.state.pos.distance_squared(b.state.pos) > 40.0 * 40.0 {
            continue;
        }
        let (mut sa, mut sb) = (a.state, b.state);
        let impact = physics::collide_cars(&mut sa, &mut sb);
        a.state = sa;
        b.state = sb;
        if impact > 30.0 {
            let toward = (b.state.pos - a.state.pos).normalize_or_zero();
            impacts.write(CarImpact { car: ea, other: Some(eb), speed: impact, toward });
            impacts.write(CarImpact { car: eb, other: Some(ea), speed: impact, toward: -toward });
        }
    }

    for (_, car, mut pos, mut heading, _) in &mut cars {
        pos.0 = car.state.pos;
        heading.0 = car.state.heading;
    }
}

fn damage_cars(mut impacts: MessageReader<CarImpact>, mut cars: Query<&mut Car>) {
    for impact in impacts.read() {
        if let Ok(mut car) = cars.get_mut(impact.car) {
            car.health = (car.health - (impact.speed - 40.0).max(0.0) * 0.15).max(0.0);
        }
    }
}

const TRAFFIC_TARGET: usize = 18;
/// New traffic appears this far from the player: off screen, yet close.
const TRAFFIC_SPAWN: std::ops::Range<f32> = 300.0..600.0;
/// Road lines and blocks this many either side of the player's are tried for
/// new traffic: enough to reach the whole spawn ring, however big the city.
const TRAFFIC_REACH: i32 = 4;

/// A lane point mid-block where new traffic might start, near `center`: a
/// road line and a block within reach of the center's, every one alike, if
/// a road runs there (bridges included). Returns the direction, the road
/// line and the point.
pub fn traffic_candidate(plan: &IslandPlan, rng: &mut crate::util::rng::Rng, center: Vec2) -> Option<(Dir, i32, Vec2)> {
    let dir = *rng.pick(&Dir::ALL);
    // A north/south road runs on an x line; an east/west one on a y line.
    let (across, along) = if dir.is_vertical() { (center.x, center.y) } else { (center.y, center.x) };
    let near = layout::nearest_line(across);
    let road = rng.range_i32(near - TRAFFIC_REACH, near + TRAFFIC_REACH);
    let here = (along / BLOCK).floor() as i32;
    let block = rng.range_i32(here - TRAFFIC_REACH, here + TRAFFIC_REACH) as f32;
    let along = block * BLOCK + rng.range_f32(ROAD_HALF + 20.0, BLOCK - ROAD_HALF - 20.0);
    plan.lane_road(dir, road, along).is_some().then(|| (dir, road, lane_point(dir, road, along)))
}

#[allow(clippy::too_many_arguments)]
fn maintain_traffic(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    art: Res<CarArt>,
    beam: Res<BeamImage>,
    city: Res<City>,
    mut rng: ResMut<GameRng>,
    player: Single<&WorldPos, With<Player>>,
    traffic: Query<(Entity, &WorldPos), With<TrafficDriver>>,
    all_cars: Query<&WorldPos, With<Car>>,
) {
    let player = player.0;
    let mut count = 0;
    for (entity, pos) in &traffic {
        if pos.0.distance(player) > 700.0 {
            commands.entity(entity).despawn();
        } else {
            count += 1;
        }
    }
    // A few per frame at most, placed off-screen on a lane mid-block.
    for _ in 0..TRAFFIC_TARGET.saturating_sub(count).min(2) {
        let rng = &mut rng.0;
        let Some((dir, road, pos)) = traffic_candidate(city.plan(), rng, player) else { continue };
        let dist = pos.distance(player);
        if !TRAFFIC_SPAWN.contains(&dist) || all_cars.iter().any(|p| p.0.distance(pos) < 50.0) {
            continue;
        }
        let route = Route::new(dir, road, pos);
        let heading = dir.vec().to_angle();
        let car = spawn_civilian(&mut commands, &mut images, &art, &beam, rng, pos, heading);
        commands.entity(car).insert(TrafficDriver { route, blocked: 0.0, honk_in: 0.0 });
    }
}

fn update_headlights(
    cars: Query<(&Car, &Headlights, Driven)>,
    mut pivots: Query<&mut Visibility>,
    mut beams: Query<&mut Transform>,
) {
    for (car, lights, (player, traffic, police)) in &cars {
        let on = (player || traffic || police) && car.health > 0.0;
        if let Ok(mut visibility) = pivots.get_mut(lights.pivot) {
            *visibility = if on { Visibility::Inherited } else { Visibility::Hidden };
        }
        // The pivot squashes; the beams turn in the camera's frame before that.
        let angle = projection::camera_angle(car.state.heading);
        for (beam, offset) in lights.beams.iter().zip(beam_offsets(angle)) {
            if let Ok(mut transform) = beams.get_mut(*beam) {
                transform.rotation = Quat::from_rotation_z(angle);
                transform.translation = offset.extend(0.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::rng::Rng;

    #[test]
    fn new_traffic_is_tried_all_around_the_player_on_island_roads_only() {
        let plan = &crate::city::test_island().plan;
        let mut rng = Rng::new(3);
        let island = crate::city::test_island();
        let shore = plan.quay_edges(Dir::North)[0];
        for center in [island.city.garage_drop, island.contacts.teo, shore, plan.bridges[0].deck().center()] {
            let mut hits = 0;
            let mut tries = 0;
            let mut seen = std::collections::HashSet::new();
            for _ in 0..4000 {
                let Some((dir, road, pos)) = traffic_candidate(plan, &mut rng, center) else { continue };
                tries += 1;
                assert!(plan.on_road(pos) && !plan.is_water(pos), "{pos} off the roads");
                assert!(plan.lane_road(dir, road, if dir.is_vertical() { pos.y } else { pos.x }).is_some());
                assert_eq!(pos, lane_point(dir, road, if dir.is_vertical() { pos.y } else { pos.x }));
                assert!(Route::new(dir, road, pos).on_plan(plan));
                if TRAFFIC_SPAWN.contains(&pos.distance(center)) {
                    hits += 1;
                    seen.insert((dir.is_vertical(), road, (if dir.is_vertical() { pos.y } else { pos.x } / BLOCK).floor() as i32));
                }
            }
            // Most tries that land on a road land in the ring.
            assert!(hits > tries / 5, "{center}: {hits} of {tries} in the ring");
            // Every road segment through the ring is tried.
            for s in plan.segments() {
                let (vertical, road, block) = if s.horizontal() { (false, s.a.y, s.a.x) } else { (true, s.a.x, s.a.y) };
                let mid = (s.a.as_vec2() + s.b.as_vec2()) / 2.0 * BLOCK;
                if TRAFFIC_SPAWN.contains(&mid.distance(center)) && mid.distance(center) < TRAFFIC_SPAWN.end - 60.0 {
                    assert!(seen.contains(&(vertical, road, block)), "{center}: segment {s:?} never tried");
                }
            }
        }
        // The reach spans the ring across and along the roads.
        assert!(TRAFFIC_REACH as f32 * BLOCK - BLOCK / 2.0 >= TRAFFIC_SPAWN.end);
        assert!(TRAFFIC_REACH as f32 * BLOCK >= TRAFFIC_SPAWN.end);
    }

    #[test]
    fn two_beams_start_at_the_two_headlights() {
        let angle = 0.9;
        let [left, right] = beam_offsets(angle);
        let ahead = Vec2::from_angle(angle);
        // Both the same way ahead of the car, one each side of its center line.
        assert!((left.dot(ahead) - right.dot(ahead)).abs() < 1e-4);
        assert!(left.dot(ahead) > 0.0);
        let apart = left - right;
        assert!(apart.dot(ahead).abs() < 1e-4, "side by side");
        assert!((apart.length() - 2.0 * HEADLIGHT_SIDE * projection::PPU).abs() < 1e-4);
    }
}
