//! The player on foot: walking, getting in and out of cars, and the people
//! who run when you take theirs.

use std::sync::Arc;

use bevy::prelude::*;

use crate::art::models::{self, palette};
use crate::city::{City, Walls};
use crate::crime::Offense;
use crate::game::{GameRng, GameSet, dt};
use crate::hud::Toast;
use crate::projection;
use crate::stacking::render::{DynamicStack, Heading, WorldPos, dynamic_stack};
use crate::stacking::sheet::SliceSheet;
use crate::vehicle::physics::{CIRCLE_RADIUS, CarInput, circle_vs_rect};
use crate::vehicle::{Car, PlayerDriven, PoliceDriver, TrafficDriver};

const RADIUS: f32 = 3.0;
const WALK: f32 = 42.0;
const JOG: f32 = 80.0;
const REACH: f32 = 24.0;

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PersonArt::build())
            .add_message::<ForceExit>()
            .add_systems(Startup, spawn_player)
            .add_systems(Update, enter_or_exit.in_set(GameSet::Input))
            .add_systems(Update, (walk, ride_along, flee).in_set(GameSet::Physics))
            .add_systems(Update, forced_exit.in_set(GameSet::Rules));
    }
}

#[derive(Component)]
pub struct Player {
    pub driving: Option<Entity>,
}

/// Someone running away from a carjacking.
#[derive(Component)]
struct Fleeing {
    vel: Vec2,
    ttl: f32,
}

/// Throws the player out of their car (busted, delivered, ...).
#[derive(Message)]
pub struct ForceExit;

#[derive(Resource)]
pub struct PersonArt {
    player: Arc<SliceSheet>,
    people: Vec<Arc<SliceSheet>>,
}

impl PersonArt {
    fn build() -> Self {
        let player = Arc::new(models::person(Voxel::solid(140, 40, 48), palette::SKIN[0]).to_slice_sheet());
        let shirts = [Voxel::solid(60, 90, 140), Voxel::solid(160, 150, 120), Voxel::solid(60, 110, 70), Voxel::solid(120, 120, 130)];
        let people = shirts
            .iter()
            .zip(palette::SKIN.iter().cycle())
            .map(|(&shirt, &skin)| Arc::new(models::person(shirt, skin).to_slice_sheet()))
            .collect();
        Self { player, people }
    }
}

use crate::stacking::sheet::Voxel;

fn spawn_player(mut commands: Commands, mut images: ResMut<Assets<Image>>, art: Res<PersonArt>, city: Res<City>) {
    commands.spawn((
        dynamic_stack(&mut images, vec![art.player.clone()], city.0.player_start, std::f32::consts::FRAC_PI_2),
        Player { driving: None },
        Name::new("Player"),
    ));
}

fn axis(keys: &ButtonInput<KeyCode>, pos: KeyCode, neg: KeyCode) -> f32 {
    f32::from(u8::from(keys.pressed(pos))) - f32::from(u8::from(keys.pressed(neg)))
}

fn walk(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    walls: Res<Walls>,
    player: Single<(&Player, &mut WorldPos, &mut Heading)>,
    cars: Query<&Car>,
) {
    let (player, mut pos, mut heading) = player.into_inner();
    if player.driving.is_some() {
        return;
    }
    // WASD is screen-relative: W walks up the screen, whatever way the streets run.
    let wish = Vec2::new(axis(&keys, KeyCode::KeyD, KeyCode::KeyA), axis(&keys, KeyCode::KeyW, KeyCode::KeyS));
    if wish != Vec2::ZERO {
        let speed = if keys.pressed(KeyCode::ShiftLeft) { JOG } else { WALK };
        let world = projection::from_camera(wish).normalize();
        pos.0 += world * speed * dt(&time);
        heading.0 = world.to_angle();
    }
    pos.0 = push_out(pos.0, &walls.0, cars.iter());
}

fn push_out<'a>(mut p: Vec2, walls: &[Rect], cars: impl Iterator<Item = &'a Car>) -> Vec2 {
    for wall in walls {
        if let Some((push, _)) = circle_vs_rect(p, RADIUS, *wall) {
            p += push;
        }
    }
    for car in cars {
        for c in car.state.circles() {
            let d = p - c;
            let min = CIRCLE_RADIUS + RADIUS;
            if d.length_squared() < min * min && d != Vec2::ZERO {
                p = c + d.normalize() * min;
            }
        }
    }
    p
}

/// While driving, the player is wherever the car is.
fn ride_along(player: Single<(&mut Player, &mut WorldPos)>, cars: Query<&Car>) {
    let (mut player, mut pos) = player.into_inner();
    if let Some(car) = player.driving {
        match cars.get(car) {
            Ok(car) => pos.0 = car.state.pos,
            Err(_) => player.driving = None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn enter_or_exit(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut images: ResMut<Assets<Image>>,
    art: Res<PersonArt>,
    walls: Res<Walls>,
    mut rng: ResMut<GameRng>,
    mut toast: ResMut<Toast>,
    mut offenses: MessageWriter<Offense>,
    player: Single<(&mut Player, &mut WorldPos, &mut Visibility)>,
    mut cars: Query<(Entity, &mut Car, Has<TrafficDriver>, Has<PoliceDriver>)>,
) {
    if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let (mut player, mut pos, mut visibility) = player.into_inner();

    if let Some(entity) = player.driving.take() {
        if let Ok((_, mut car, _, _)) = cars.get_mut(entity) {
            car.input = CarInput::default();
            pos.0 = exit_spot(&car, &walls.0);
        }
        commands.entity(entity).remove::<PlayerDriven>();
        *visibility = Visibility::Inherited;
        return;
    }

    let nearest = cars
        .iter()
        .map(|(e, car, traffic, police)| (e, car.state.pos.distance(pos.0), car.state, traffic, police))
        .filter(|c| c.1 < REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let Some((entity, _, state, traffic, police)) = nearest else { return };

    let mut car_commands = commands.entity(entity);
    car_commands.insert(PlayerDriven);
    if police {
        car_commands.remove::<PoliceDriver>();
        offenses.write(Offense(2.0));
        toast.show("You stole a police cruiser!");
    } else if traffic {
        car_commands.remove::<TrafficDriver>();
        offenses.write(Offense(1.0));
        toast.show("Carjacked!");
        let away = state.forward().perp();
        let sheet = rng.0.pick(&art.people).clone();
        commands.spawn((
            dynamic_stack(&mut images, vec![sheet], state.pos + away * 12.0, away.to_angle()),
            Fleeing { vel: away * 70.0, ttl: 6.0 },
        ));
    } else {
        offenses.write(Offense(0.4));
    }
    player.driving = Some(entity);
    *visibility = Visibility::Hidden;
}

/// Left side of the car if it is free, else the right.
fn exit_spot(car: &Car, walls: &[Rect]) -> Vec2 {
    let side = car.state.forward().perp() * 14.0;
    let free = |p: Vec2| walls.iter().all(|w| circle_vs_rect(p, RADIUS, *w).is_none());
    [car.state.pos + side, car.state.pos - side, car.state.pos + car.state.forward() * 18.0]
        .into_iter()
        .find(|p| free(*p))
        .unwrap_or(car.state.pos - car.state.forward() * 18.0)
}

fn forced_exit(
    mut commands: Commands,
    mut requests: MessageReader<ForceExit>,
    walls: Res<Walls>,
    player: Single<(&mut Player, &mut WorldPos, &mut Visibility)>,
    mut cars: Query<&mut Car>,
) {
    if requests.read().count() == 0 {
        return;
    }
    let (mut player, mut pos, mut visibility) = player.into_inner();
    let Some(entity) = player.driving.take() else { return };
    if let Ok(mut car) = cars.get_mut(entity) {
        car.input = CarInput::default();
        pos.0 = exit_spot(&car, &walls.0);
        commands.entity(entity).remove::<PlayerDriven>();
    }
    *visibility = Visibility::Inherited;
}

fn flee(
    mut commands: Commands,
    time: Res<Time>,
    walls: Res<Walls>,
    mut people: Query<(Entity, &mut Fleeing, &mut WorldPos, &mut Heading, &mut DynamicStack), Without<Player>>,
) {
    let dt = dt(&time);
    for (entity, mut fleeing, mut pos, mut heading, _) in &mut people {
        fleeing.ttl -= dt;
        if fleeing.ttl <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let next = push_out(pos.0 + fleeing.vel * dt, &walls.0, std::iter::empty());
        if next.distance(pos.0 + fleeing.vel * dt) > 0.5 {
            // Bumped into a wall: run along it.
            fleeing.vel = fleeing.vel.perp();
        }
        pos.0 = next;
        heading.0 = fleeing.vel.to_angle();
    }
}
