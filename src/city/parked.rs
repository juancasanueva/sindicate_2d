//! Parked cars, kept around the player: a parking spot gets its car when it
//! comes within `PARK_IN` of the player and loses it again past `PARK_OUT`.
//! A car taken or pushed off its spot is a loose car: it is cleared once it is
//! itself past `PARK_OUT`, so cars never pile up as the player goes round the
//! city (the spot gets a fresh car when it comes back into reach). A damaged
//! car still on its spot is remembered when it goes, and comes back as it
//! was. Cars the player drives, job cars, burning or sinking cars, wrecks off
//! their spot and police are never cleared here. Both radii lie beyond what
//! the camera shows, so parked cars never pop in or out on screen.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use bevy::prelude::*;

use super::City;
use super::layout::ParkingSpot;
use super::stream::Streamer;
use crate::game::GAME_SEED;
use crate::missions::JobThing;
use crate::player::Player;
use crate::stacking::render::{DynamicStack, WorldPos};
use crate::stacking::sheet::SliceSheet;
use crate::util::rng::Rng;
use crate::vehicle::damage::{Burning, Wrecked};
use crate::vehicle::water::Sinking;
use crate::vehicle::{BeamImage, Car, CarArt, CarKind, PlayerDriven, PoliceDriver, spawn_car};

/// A spot this close to the player has its car.
pub const PARK_IN: f32 = 700.0;
/// A spot this far from the player loses its car.
pub const PARK_OUT: f32 = 820.0;
/// A parked car moved further than this from its spot is no longer parked.
const MOVED: f32 = 3.0;

/// A car standing on parking spot `.0` of the layout, untouched.
#[derive(Component, Clone, Copy, Debug)]
pub struct ParkedAt(pub usize);

/// A car that was taken or pushed off its parking spot.
#[derive(Component, Clone, Copy, Debug)]
pub struct LeftSpot;

/// Loose cars this module may clear: off their spot, and nobody else's.
type Loose = (
    With<LeftSpot>,
    Without<ParkedAt>,
    Without<PlayerDriven>,
    Without<JobThing>,
    Without<Burning>,
    Without<Wrecked>,
    Without<Sinking>,
    Without<PoliceDriver>,
);

/// A parked car and what about it matters here.
type Parked = (Entity, &'static ParkedAt, &'static Car, &'static DynamicStack, Has<PlayerDriven>, Has<JobThing>, Has<Burning>, Has<Wrecked>);

/// The damage a parked car had when its spot went out of reach.
#[derive(Clone, Debug)]
struct Damage {
    health: f32,
    wrecked: bool,
    /// Its art, dents and burns and all.
    frames: Vec<Arc<SliceSheet>>,
}

/// The spots within reach of the player, the paint of each spot's car, and
/// the damage of the cars that went with a spot.
#[derive(Resource, Default)]
pub struct Parking {
    active: HashSet<usize>,
    paints: Vec<usize>,
    damage: HashMap<usize, Damage>,
}

/// Spots coming within reach of `center`, and spots going out of it.
pub fn parking_changes(spots: &[ParkingSpot], active: &HashSet<usize>, center: Vec2) -> (Vec<usize>, Vec<usize>) {
    let (mut arrive, mut leave) = (Vec::new(), Vec::new());
    for (i, spot) in spots.iter().enumerate() {
        let d = spot.pos.distance(center);
        match active.contains(&i) {
            false if d < PARK_IN => arrive.push(i),
            true if d > PARK_OUT => leave.push(i),
            _ => {}
        }
    }
    (arrive, leave)
}

/// The paint of the car on each spot, the same every time it is parked
/// there: the colors the whole city's parked cars were given when they were
/// all spawned at startup, the game's dice drawn once per spot in order.
pub fn spot_paints(spots: usize, paints: usize) -> Vec<usize> {
    let mut rng = Rng::new(GAME_SEED);
    (0..spots).map(|_| rng.range_i32(0, paints as i32 - 1) as usize).collect()
}

#[allow(clippy::too_many_arguments)]
pub fn keep_parked_cars(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    car_art: Res<CarArt>,
    beam: Res<BeamImage>,
    city: Res<City>,
    mut parking: ResMut<Parking>,
    player: Single<&WorldPos, With<Player>>,
    parked: Query<Parked>,
    loose: Query<(Entity, &Car), Loose>,
    cars: Query<&WorldPos, With<Car>>,
    (streamer, mut logged): (Option<Res<Streamer>>, Local<Option<Instant>>),
) {
    let spots = &city.0.parking;
    if parking.paints.len() != spots.len() {
        parking.paints = spot_paints(spots.len(), car_art.civilian.len());
    }
    let untouched = |at: &ParkedAt, car: &Car, driven: bool| !driven && car.state.pos.distance(spots[at.0].pos) <= MOVED;
    for (entity, at, car, _, driven, ..) in &parked {
        if !untouched(at, car, driven) {
            commands.entity(entity).remove::<ParkedAt>().insert(LeftSpot);
        }
    }
    // Loose cars go once they are out of reach, like the spots' own cars.
    for (entity, car) in &loose {
        if car.state.pos.distance(player.0) > PARK_OUT {
            commands.entity(entity).try_despawn();
        }
    }
    let (arrive, leave) = parking_changes(spots, &parking.active, player.0);
    for i in leave {
        parking.active.remove(&i);
        for (entity, at, car, stack, driven, job, burning, wrecked) in &parked {
            if at.0 != i || !untouched(at, car, driven) || job || burning {
                continue;
            }
            if car.health < 100.0 || wrecked {
                parking.damage.insert(i, Damage { health: car.health, wrecked, frames: stack.frames().to_vec() });
            }
            commands.entity(entity).try_despawn();
        }
    }
    for i in arrive {
        parking.active.insert(i);
        let spot = &spots[i];
        // A car left on the spot keeps it.
        if cars.iter().any(|p| p.0.distance(spot.pos) < 10.0) {
            continue;
        }
        let car = spawn_car(&mut commands, &mut images, &car_art, &beam.0, CarKind::Civilian, parking.paints[i], spot.pos, spot.heading);
        let mut car = commands.entity(car);
        car.insert(ParkedAt(i));
        if let Some(Damage { health, wrecked, frames }) = parking.damage.remove(&i) {
            car.entry::<Car>().and_modify(move |mut car| car.health = health);
            car.entry::<DynamicStack>().and_modify(move |mut stack| stack.set_frames(frames));
            if wrecked {
                car.insert(Wrecked);
            }
        }
    }
    if streamer.is_some_and(|s| s.log) && logged.is_none_or(|t| t.elapsed().as_secs_f32() >= 1.0) {
        *logged = Some(Instant::now());
        info!(
            "parked: {} cars in all, {} parked, {} loose off their spots, {} spots remember damage",
            cars.iter().count(),
            parked.iter().count(),
            loose.iter().count(),
            parking.damage.len()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::LEAD_MAX;
    use crate::city::CITY_SEED;
    use crate::city::layout::CityLayout;
    use crate::projection::from_screen;

    #[test]
    fn spots_come_into_reach_and_leave_it_past_a_margin() {
        let spots: Vec<ParkingSpot> = [100.0, 690.0, 750.0, 900.0].iter().map(|&x| ParkingSpot { pos: Vec2::new(x, 0.0), heading: 0.0 }).collect();
        let (arrive, leave) = parking_changes(&spots, &HashSet::new(), Vec2::ZERO);
        assert_eq!((arrive, leave), (vec![0, 1], vec![]));
        // Held spots between the two radii stay; past the outer one they go.
        let active: HashSet<usize> = [0, 1, 2, 3].into();
        let (arrive, leave) = parking_changes(&spots, &active, Vec2::ZERO);
        assert_eq!((arrive, leave), (vec![], vec![3]));
        let (_, leave) = parking_changes(&spots, &active, Vec2::new(-130.0, 0.0));
        assert_eq!(leave, vec![2, 3]);
    }

    #[test]
    fn parked_cars_come_and_go_out_of_sight() {
        // The farthest ground the camera shows at zoom 1 (the default window, and
        // a tall test window), the camera leading a fast car, plus half a car.
        for window in [Vec2::new(1280.0, 720.0), Vec2::new(1280.0, 1010.0)] {
            let corner = from_screen(window / 2.0).length();
            assert!(corner + LEAD_MAX + 12.0 < PARK_IN, "{window}: {corner}");
        }
        const { assert!(PARK_OUT > PARK_IN) };
    }

    use std::sync::Arc;

    use crate::city::City;
    use crate::missions::JobThing;
    use crate::stacking::render::DynamicStack;
    use crate::stacking::sheet::SliceSheet;
    use crate::vehicle::damage::{Burning, Wrecked};

    fn sheet(color: [u8; 4]) -> Arc<SliceSheet> {
        let mut sheet = SliceSheet::empty(4, 8, 3);
        for z in 0..3 {
            for y in 0..8 {
                for x in 0..4 {
                    sheet.set(z, x, y, color);
                }
            }
        }
        Arc::new(sheet)
    }

    /// A city with these parking spots and the player standing at the origin.
    fn lot(spots: &[Vec2]) -> App {
        let mut layout = CityLayout::generate(CITY_SEED);
        layout.parking = spots.iter().map(|&pos| ParkingSpot { pos, heading: 0.0 }).collect();
        let paint = sheet([200, 40, 40, 255]);
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .insert_resource(CarArt { civilian: vec![paint.clone(); 14], police: vec![paint; 2] })
            .insert_resource(BeamImage(Handle::default()))
            .insert_resource(City(layout))
            .init_resource::<Parking>()
            .add_systems(Update, keep_parked_cars);
        app.world_mut().spawn((Player { driving: None }, WorldPos(Vec2::ZERO)));
        app.update();
        app
    }

    fn walk(app: &mut App, to: Vec2) {
        let mut players = app.world_mut().query_filtered::<&mut WorldPos, With<Player>>();
        players.single_mut(app.world_mut()).unwrap().0 = to;
        app.update();
        app.update();
    }

    /// Every car: entity, position, health, wrecked.
    fn cars(app: &mut App) -> Vec<(Entity, Vec2, f32, bool)> {
        let mut cars = app.world_mut().query::<(Entity, &Car, Has<Wrecked>)>();
        cars.iter(app.world()).map(|(e, car, wrecked)| (e, car.state.pos, car.health, wrecked)).collect()
    }

    fn car_at(app: &mut App, at: Vec2) -> Entity {
        cars(app).into_iter().find(|c| c.1.distance(at) < 1.0).unwrap_or_else(|| panic!("no car at {at}")).0
    }

    fn shove(app: &mut App, car: Entity, by: Vec2) {
        let mut entity = app.world_mut().entity_mut(car);
        entity.get_mut::<Car>().unwrap().state.pos += by;
        entity.get_mut::<WorldPos>().unwrap().0 += by;
        app.update();
    }

    #[test]
    fn a_car_pushed_off_its_spot_is_cleared_once_out_of_reach() {
        let spot = Vec2::new(40.0, 0.0);
        let mut app = lot(&[spot]);
        let car = car_at(&mut app, spot);
        shove(&mut app, car, Vec2::new(0.0, 50.0));
        // Still in reach: the loose car stays where it was pushed.
        walk(&mut app, Vec2::new(PARK_OUT - 100.0, 0.0));
        assert_eq!(cars(&mut app).len(), 1, "kept while in reach");
        walk(&mut app, Vec2::new(PARK_OUT + 200.0, 0.0));
        assert!(cars(&mut app).is_empty(), "the pushed car is cleared past PARK_OUT: {:?}", cars(&mut app));
        // Back again: the spot has its car, and only that one.
        walk(&mut app, Vec2::ZERO);
        let now = cars(&mut app);
        assert_eq!(now.len(), 1, "{now:?}");
        assert!(now[0].1.distance(spot) < 1.0);
        // Round and round: the number of cars never grows.
        for _ in 0..5 {
            let car = car_at(&mut app, spot);
            shove(&mut app, car, Vec2::new(0.0, 50.0));
            walk(&mut app, Vec2::new(3000.0, 0.0));
            walk(&mut app, Vec2::ZERO);
        }
        assert_eq!(cars(&mut app).len(), 1);
    }

    #[test]
    fn driven_job_and_burning_cars_are_never_cleared() {
        let spot = Vec2::new(40.0, 0.0);
        let far = Vec2::new(3000.0, 0.0);
        type Mark = fn(&mut EntityWorldMut);
        let marks: [(&str, Mark); 3] = [
            ("driven", |e| {
                e.insert(PlayerDriven);
            }),
            ("job", |e| {
                e.insert(JobThing);
            }),
            ("burning", |e| {
                e.insert(Burning(3.0));
            }),
        ];
        for (what, mark) in marks {
            for moved in [Vec2::ZERO, Vec2::new(0.0, 50.0)] {
                let mut app = lot(&[spot]);
                let car = car_at(&mut app, spot);
                mark(&mut app.world_mut().entity_mut(car));
                shove(&mut app, car, moved);
                walk(&mut app, far);
                assert!(app.world().get_entity(car).is_ok(), "{what} car (moved {moved}) cleared");
            }
        }
        // Police cars are no business of the parking.
        let mut app = lot(&[spot]);
        let cruiser = spawn_police(&mut app, spot + Vec2::new(0.0, 60.0));
        walk(&mut app, far);
        assert!(app.world().get_entity(cruiser).is_ok());
    }

    fn spawn_police(app: &mut App, at: Vec2) -> Entity {
        let world = app.world_mut();
        let car = Car {
            state: crate::vehicle::physics::CarState::new(at, 0.0),
            spec: crate::vehicle::physics::CarSpec::POLICE,
            input: default(),
            health: 100.0,
            kind: CarKind::Police,
        };
        world.spawn((car, WorldPos(at), crate::vehicle::PoliceDriver)).id()
    }

    #[test]
    fn a_damaged_parked_car_keeps_its_damage_when_the_player_comes_back() {
        let (hurt, wreck, clean) = (Vec2::new(40.0, 0.0), Vec2::new(140.0, 0.0), Vec2::new(240.0, 0.0));
        let mut app = lot(&[hurt, wreck, clean]);
        let dented = sheet([60, 20, 20, 255]);
        let car = car_at(&mut app, hurt);
        let mut entity = app.world_mut().entity_mut(car);
        entity.get_mut::<Car>().unwrap().health = 30.0;
        entity.get_mut::<DynamicStack>().unwrap().set_frames(vec![dented.clone()]);
        let car = car_at(&mut app, wreck);
        let mut entity = app.world_mut().entity_mut(car);
        entity.get_mut::<Car>().unwrap().health = 0.0;
        entity.insert(Wrecked);
        app.update();

        walk(&mut app, Vec2::new(3000.0, 0.0));
        assert!(cars(&mut app).is_empty(), "{:?}", cars(&mut app));
        walk(&mut app, Vec2::ZERO);
        let now = cars(&mut app);
        assert_eq!(now.len(), 3, "{now:?}");
        let find = |at: Vec2| *now.iter().find(|c| c.1.distance(at) < 1.0).unwrap();
        let (car, _, health, wrecked) = find(hurt);
        assert_eq!((health, wrecked), (30.0, false), "the hurt car is still hurt");
        let frames = app.world().get::<DynamicStack>(car).unwrap().frames().to_vec();
        assert!(frames.len() == 1 && Arc::ptr_eq(&frames[0], &dented), "and still dented");
        let (_, _, health, wrecked) = find(wreck);
        assert_eq!((health, wrecked), (0.0, true), "the wreck is still a wreck");
        let (_, _, health, wrecked) = find(clean);
        assert_eq!((health, wrecked), (100.0, false));
        // The damage came back with the car; it is not handed out twice.
        let car = car_at(&mut app, hurt);
        app.world_mut().despawn(car);
        walk(&mut app, Vec2::new(3000.0, 0.0));
        walk(&mut app, Vec2::ZERO);
        let car = car_at(&mut app, hurt);
        assert_eq!(app.world().get::<Car>(car).unwrap().health, 100.0);
    }

    #[test]
    fn a_spot_always_gets_the_same_car() {
        let city = CityLayout::generate(CITY_SEED);
        assert!(!city.parking.is_empty());
        let paints = spot_paints(city.parking.len(), 14);
        assert_eq!(paints, spot_paints(city.parking.len(), 14));
        assert!(paints.iter().all(|&p| p < 14));
        assert!(paints.windows(2).any(|w| w[0] != w[1]));
    }
}
