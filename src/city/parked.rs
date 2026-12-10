//! Parked cars, kept around the camera: a parking spot gets its car when it
//! comes within `PARK_IN` screen pixels of the widest view (what the window
//! shows at the widest zoom, around the camera, sized from the real window)
//! and loses it again past `PARK_OUT`. A car taken or pushed off its spot is a
//! loose car: it is cleared once it is itself past `PARK_OUT`, so cars never
//! pile up as the player goes round the city (the spot gets a fresh car when
//! it comes back into reach). A spot that comes into reach with a car on it
//! (passing traffic, police) waits, and gets its car once that car has gone
//! and the spot is out of sight. A damaged car still on its spot is
//! remembered when it goes, and comes back as it was. Cars the player drives,
//! job cars, burning or sinking cars, wrecks off their spot and police are
//! never cleared here. Both margins lie beyond what the camera can show at
//! any zoom, so parked cars never pop in or out on screen.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use bevy::prelude::*;

use super::City;
use super::layout::ParkingSpot;
use super::stream::{Streamer, grown};
use crate::camera::{View, WidestView};
use crate::game::GAME_SEED;
use crate::missions::JobThing;
use crate::projection::to_screen;
use crate::stacking::render::{DynamicStack, WorldPos};
use crate::stacking::sheet::SliceSheet;
use crate::util::rng::Rng;
use crate::vehicle::damage::{Burning, Wrecked};
use crate::vehicle::water::Sinking;
use crate::vehicle::{BeamImage, Car, CarArt, CarKind, PlayerDriven, PoliceDriver, spawn_car};

/// How far a car's sprite reaches on screen from its ground point, in pixels
/// at zoom 1 (half its length turned diagonal, and its roof).
pub const CAR_REACH: f32 = 32.0;
/// A spot this close to the widest view, in screen pixels, has its car. Past
/// the car's reach by more than the camera moves in a frame (a car at top
/// speed, about 500 pixels a second), so a car never appears in sight.
pub const PARK_IN: f32 = 96.0;
/// A spot this far from the widest view, in screen pixels, loses its car.
pub const PARK_OUT: f32 = 224.0;
/// A parked car moved further than this from its spot is no longer parked.
const MOVED: f32 = 3.0;
/// A car this close to a spot keeps it: no car is parked there meanwhile.
const KEEPS_SPOT: f32 = 10.0;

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

/// The spots within reach of the camera, the ones of them still waiting for
/// a car to clear off them, the paint of each spot's car, and the damage of
/// the cars that went with a spot.
#[derive(Resource, Default)]
pub struct Parking {
    active: HashSet<usize>,
    waiting: HashSet<usize>,
    paints: Vec<usize>,
    damage: HashMap<usize, Damage>,
}

/// True if something standing at `world` is within `margin` screen pixels of
/// the screen area `area`.
pub fn within(area: Rect, margin: f32, world: Vec2) -> bool {
    grown(area, Vec2::splat(margin)).contains(to_screen(world))
}

/// Spots coming within reach of the screen area `widest` (the widest view),
/// and spots going out of it.
pub fn parking_changes(spots: &[ParkingSpot], active: &HashSet<usize>, widest: Rect) -> (Vec<usize>, Vec<usize>) {
    let (mut arrive, mut leave) = (Vec::new(), Vec::new());
    for (i, spot) in spots.iter().enumerate() {
        match active.contains(&i) {
            false if within(widest, PARK_IN, spot.pos) => arrive.push(i),
            true if !within(widest, PARK_OUT, spot.pos) => leave.push(i),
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
    (view, widest): (Res<View>, Res<WidestView>),
    parked: Query<Parked>,
    loose: Query<(Entity, &Car), Loose>,
    cars: Query<&WorldPos, With<Car>>,
    (streamer, mut logged): (Option<Res<Streamer>>, Local<Option<Instant>>),
) {
    let spots = &city.0.parking;
    // The most the camera can show from where it is, and what it shows now.
    let reach = Rect::from_center_size(view.center, widest.0);
    let sight = Rect::from_center_size(view.center, view.size);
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
        if !within(reach, PARK_OUT, car.state.pos) {
            commands.entity(entity).try_despawn();
        }
    }
    let (arrive, leave) = parking_changes(spots, &parking.active, reach);
    for i in leave {
        parking.active.remove(&i);
        parking.waiting.remove(&i);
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
    // Spots still waiting for a car to clear off them try again once out of
    // sight, so their car never appears on screen.
    let retry: Vec<usize> = parking.waiting.iter().copied().filter(|&i| !within(sight, CAR_REACH, spots[i].pos)).collect();
    parking.active.extend(arrive.iter().copied());
    for i in arrive.into_iter().chain(retry) {
        let spot = &spots[i];
        // A car on the spot (left there, or passing) keeps it for now.
        if cars.iter().any(|p| p.0.distance(spot.pos) < KEEPS_SPOT) {
            parking.waiting.insert(i);
            continue;
        }
        parking.waiting.remove(&i);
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
    use crate::city::CITY_SEED;
    use crate::city::layout::CityLayout;
    use crate::player::Player;
    use crate::projection::from_screen;

    /// A spot drawn at screen point `screen`.
    fn spot_on_screen(screen: Vec2) -> ParkingSpot {
        ParkingSpot { pos: from_screen(screen), heading: 0.0 }
    }

    #[test]
    fn spots_come_into_reach_and_leave_it_past_a_margin() {
        let widest = Rect::from_center_size(Vec2::ZERO, Vec2::new(1280.0, 720.0));
        let xs = [0.0, 640.0 + PARK_IN - 10.0, 640.0 + PARK_IN + 10.0, 640.0 + PARK_OUT + 10.0];
        let spots: Vec<ParkingSpot> = xs.iter().map(|&x| spot_on_screen(Vec2::new(x, 0.0))).collect();
        let (arrive, leave) = parking_changes(&spots, &HashSet::new(), widest);
        assert_eq!((arrive, leave), (vec![0, 1], vec![]));
        // Held spots between the two margins stay; past the outer one they go.
        let active: HashSet<usize> = [0, 1, 2, 3].into();
        let (arrive, leave) = parking_changes(&spots, &active, widest);
        assert_eq!((arrive, leave), (vec![], vec![3]));
        let moved = Rect::from_center_size(Vec2::new(-130.0, 0.0), widest.size());
        let (_, leave) = parking_changes(&spots, &active, moved);
        assert_eq!(leave, vec![2, 3]);
    }

    #[test]
    fn every_spot_the_camera_can_show_has_its_car() {
        // The default window, a tall test window, and big screens, all at the
        // widest zoom: every spot whose car could show anywhere in the window
        // is in reach, and stays so.
        for window in [Vec2::new(1280.0, 720.0), Vec2::new(1280.0, 1010.0), Vec2::new(1920.0, 1080.0), Vec2::new(2560.0, 1440.0)] {
            let widest = Rect::from_center_size(Vec2::new(1234.0, -567.0), window);
            let shown = grown(widest, Vec2::splat(CAR_REACH));
            let steps = 40;
            let spots: Vec<ParkingSpot> = (0..=steps)
                .flat_map(|x| (0..=steps).map(move |y| Vec2::new(x as f32, y as f32) / steps as f32))
                .map(|t| spot_on_screen(shown.min + shown.size() * t))
                .collect();
            let (arrive, _) = parking_changes(&spots, &HashSet::new(), widest);
            assert_eq!(arrive.len(), spots.len(), "{window}: every spot that can show arrives");
            let active: HashSet<usize> = (0..spots.len()).collect();
            let (_, leave) = parking_changes(&spots, &active, widest);
            assert!(leave.is_empty(), "{window}: none that can show leaves");
            // Just past the window and a car's reach: not yet in reach.
            let far = spot_on_screen(Vec2::new(widest.max.x + PARK_IN + 2.0, widest.center().y));
            assert!(parking_changes(&[far], &HashSet::new(), widest).0.is_empty());
        }
        // Cars arrive past their own reach by more than a frame's camera move
        // (a car at top speed, 250 units a second, is 500 pixels a second).
        const { assert!(PARK_IN > CAR_REACH + 500.0 / 30.0 && PARK_OUT > PARK_IN) };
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

    /// The view at zoom 2, and at the widest zoom, of the default window.
    const VIEW: Vec2 = Vec2::new(640.0, 360.0);
    const WIDEST: Vec2 = Vec2::new(1280.0, 720.0);

    /// A city with these parking spots and the player standing at the origin,
    /// the camera on them.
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
            .insert_resource(View { center: to_screen(Vec2::ZERO), size: VIEW })
            .insert_resource(WidestView(WIDEST))
            .add_systems(Update, keep_parked_cars);
        app.world_mut().spawn((Player { driving: None }, WorldPos(Vec2::ZERO)));
        app.update();
        app
    }

    /// The player walks to `to`, the camera with them.
    fn walk(app: &mut App, to: Vec2) {
        let mut players = app.world_mut().query_filtered::<&mut WorldPos, With<Player>>();
        players.single_mut(app.world_mut()).unwrap().0 = to;
        app.world_mut().resource_mut::<View>().center = to_screen(to);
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
        walk(&mut app, Vec2::new(300.0, 0.0));
        assert_eq!(cars(&mut app).len(), 1, "kept while in reach");
        walk(&mut app, Vec2::new(1500.0, 0.0));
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

    /// Where the player stands for `spot` to show `offset` screen pixels from
    /// the middle of the screen.
    fn seeing(spot: Vec2, offset: Vec2) -> Vec2 {
        from_screen(to_screen(spot) - offset)
    }

    fn parked_on(app: &mut App, spot: Vec2) -> usize {
        cars(app).into_iter().filter(|c| c.1.distance(spot) < 1.0).count()
    }

    #[test]
    fn a_spot_blocked_as_it_arrives_gets_its_car_once_clear() {
        // Past the edge of the view, in reach of the widest one.
        let unseen = Vec2::new(WIDEST.x / 2.0 + PARK_IN / 2.0, 0.0);
        const { assert!(WIDEST.x / 2.0 + PARK_IN / 2.0 > VIEW.x / 2.0 + CAR_REACH) };
        let spot = Vec2::new(2000.0, 0.0);
        let mut app = lot(&[spot]);
        assert!(cars(&mut app).is_empty());
        // A police car passing over the spot as it comes into reach.
        let cruiser = spawn_police(&mut app, spot + Vec2::new(4.0, 0.0));
        walk(&mut app, seeing(spot, unseen));
        assert_eq!(cars(&mut app).len(), 1, "only the cruiser: the spot is taken");
        // It drives on: the spot gets its car, out of sight.
        shove(&mut app, cruiser, Vec2::new(0.0, 400.0));
        app.update();
        assert_eq!(parked_on(&mut app, spot), 1, "the spot got its car: {:?}", cars(&mut app));

        // Blocked as it arrives, then in plain sight when the blocker leaves:
        // no car appears on screen; it comes once the spot is out of sight.
        let mut app = lot(&[spot]);
        let cruiser = spawn_police(&mut app, spot + Vec2::new(4.0, 0.0));
        walk(&mut app, seeing(spot, unseen));
        walk(&mut app, seeing(spot, Vec2::ZERO));
        shove(&mut app, cruiser, Vec2::new(0.0, 400.0));
        app.update();
        assert_eq!(parked_on(&mut app, spot), 0, "no car pops in on screen");
        walk(&mut app, seeing(spot, unseen));
        assert_eq!(parked_on(&mut app, spot), 1, "the car came out of sight: {:?}", cars(&mut app));
        // And only one: it does not keep coming.
        walk(&mut app, seeing(spot, Vec2::ZERO));
        assert_eq!(parked_on(&mut app, spot), 1);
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
