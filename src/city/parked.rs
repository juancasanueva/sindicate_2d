//! Parked cars, kept around the player: a parking spot gets its car when it
//! comes within `PARK_IN` of the player and loses it again past `PARK_OUT`,
//! unless the car has been taken or pushed off its spot (then it is just a car
//! in the street, like any other). Both radii lie beyond what the camera
//! shows, so parked cars never pop in or out on screen.

use std::collections::HashSet;

use bevy::prelude::*;

use super::City;
use super::layout::ParkingSpot;
use crate::game::GAME_SEED;
use crate::player::Player;
use crate::stacking::render::WorldPos;
use crate::util::rng::Rng;
use crate::vehicle::{BeamImage, Car, CarArt, CarKind, PlayerDriven, spawn_car};

/// A spot this close to the player has its car.
pub const PARK_IN: f32 = 700.0;
/// A spot this far from the player loses its car.
pub const PARK_OUT: f32 = 820.0;
/// A parked car moved further than this from its spot is no longer parked.
const MOVED: f32 = 3.0;

/// A car standing on parking spot `.0` of the layout, untouched.
#[derive(Component, Clone, Copy, Debug)]
pub struct ParkedAt(pub usize);

/// The spots within reach of the player, and the paint of each spot's car.
#[derive(Resource, Default)]
pub struct Parking {
    active: HashSet<usize>,
    paints: Vec<usize>,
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
    parked: Query<(Entity, &ParkedAt, &Car, Has<PlayerDriven>)>,
    cars: Query<&WorldPos, With<Car>>,
) {
    let spots = &city.0.parking;
    if parking.paints.len() != spots.len() {
        parking.paints = spot_paints(spots.len(), car_art.civilian.len());
    }
    let untouched = |at: &ParkedAt, car: &Car, driven: bool| !driven && car.state.pos.distance(spots[at.0].pos) <= MOVED;
    for (entity, at, car, driven) in &parked {
        if !untouched(at, car, driven) {
            commands.entity(entity).remove::<ParkedAt>();
        }
    }
    let (arrive, leave) = parking_changes(spots, &parking.active, player.0);
    for i in leave {
        parking.active.remove(&i);
        for (entity, at, car, driven) in &parked {
            if at.0 == i && untouched(at, car, driven) {
                commands.entity(entity).despawn();
            }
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
        commands.entity(car).insert(ParkedAt(i));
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
