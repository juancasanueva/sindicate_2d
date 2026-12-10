//! The player on foot: walking, getting in and out of cars, and the people
//! who run when you take theirs.

use std::sync::Arc;

use bevy::prelude::*;

use crate::art::models::{self, Look, PERSON_POSES, palette};
use crate::util::rng::Rng;
use crate::city::{City, Walls};
use crate::crime::Offense;
use crate::game::{GameRng, GameSet, dt};
use crate::hud::Toast;
use crate::street::Panic;
use crate::projection;
use crate::stacking::render::{DynamicStack, Heading, WorldPos, dynamic_stack};
use crate::stacking::sheet::{SliceSheet, Voxel};
use crate::vehicle::physics::{CIRCLE_RADIUS, CarInput, circle_vs_rect};
use crate::combat::Downed;
use crate::combat::police::Deployed;
use crate::vehicle::{Car, CarKind, PlayerDriven, PoliceDriver, TrafficDriver};

const RADIUS: f32 = 3.0;
const WALK: f32 = 42.0;
const JOG: f32 = 80.0;
const REACH: f32 = 24.0;
/// How close the player must stand to someone to talk to them with E.
pub const TALK_REACH: f32 = 22.0;

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PersonArt::build())
            .add_message::<ForceExit>()
            .add_message::<TalkTo>()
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
pub struct Fleeing {
    pub vel: Vec2,
    pub ttl: f32,
}

/// Throws the player out of their car (busted, delivered, ...).
#[derive(Message)]
pub struct ForceExit;

/// Someone the player can talk to with E (a contact).
#[derive(Component)]
pub struct Talker;

/// The player pressed E next to this `Talker`.
#[derive(Message, Clone, Copy, Debug)]
pub struct TalkTo(pub Entity);

type OtherTalker = (With<Talker>, Without<Player>);

/// What E does on foot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Talk,
    Enter,
    Nothing,
}

/// E on foot talks to the nearest person in reach unless a car is nearer;
/// `talker` and `car` are the distances to the nearest of each.
pub fn choose_use(talker: Option<f32>, car: Option<f32>) -> Use {
    let talker = talker.filter(|d| *d < TALK_REACH);
    let car = car.filter(|d| *d < REACH);
    match (talker, car) {
        (Some(t), Some(c)) if c < t => Use::Enter,
        (Some(_), _) => Use::Talk,
        (None, Some(_)) => Use::Enter,
        (None, None) => Use::Nothing,
    }
}

#[derive(Resource)]
pub struct PersonArt {
    pub player: Vec<Arc<SliceSheet>>,
    /// A few civilian looks, each with every pose.
    pub people: Vec<Vec<Arc<SliceSheet>>>,
    pub police: Vec<Arc<SliceSheet>>,
    /// Glass Saints gang members: white jackets, black trousers.
    pub rivals: Vec<Arc<SliceSheet>>,
}

/// Every pose of one look, in `PERSON_POSES` order (stack frames).
pub fn person_frames(look: Look) -> Vec<Arc<SliceSheet>> {
    PERSON_POSES.iter().map(|&pose| Arc::new(models::person(look, pose).to_slice_sheet())).collect()
}

impl PersonArt {
    fn build() -> Self {
        let player = Look { shirt: Voxel::solid(140, 40, 48), pants: palette::PANTS[0], skin: palette::SKIN[0], hair: palette::HAIR[0] };
        let mut rng = Rng::new(31);
        Self {
            player: person_frames(player),
            people: (0..8).map(|_| person_frames(Look::random(&mut rng))).collect(),
            police: person_frames(Look::police()),
            rivals: person_frames(Look::rival()),
        }
    }
}

/// Walk animation: alternates the two step poses while moving.
#[derive(Component, Default)]
pub struct Gait {
    phase: f32,
}

impl Gait {
    /// Advances by `distance` walked and returns the frame to show.
    pub fn step(&mut self, distance: f32) -> usize {
        if distance <= 0.01 {
            self.phase = 0.0;
            return 0;
        }
        self.phase += distance / 7.0;
        1 + (self.phase as usize % 2)
    }
}

fn spawn_player(mut commands: Commands, mut images: ResMut<Assets<Image>>, art: Res<PersonArt>, city: Res<City>) {
    commands.spawn((
        dynamic_stack(&mut images, art.player.clone(), city.0.player_start, std::f32::consts::FRAC_PI_2),
        Gait::default(),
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
    downed: Res<Downed>,
    player: Single<(&Player, &mut WorldPos, &mut Heading, &mut Gait, &mut DynamicStack)>,
    cars: Query<&Car>,
) {
    let (player, mut pos, mut heading, mut gait, mut stack) = player.into_inner();
    if player.driving.is_some() || downed.0.is_some() {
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
    let before = pos.0;
    pos.0 = push_out(pos.0, &walls.0, cars.iter());
    let moved = if wish == Vec2::ZERO { 0.0 } else { before.distance(pos.0).max(1.0) * dt(&time) * 60.0 };
    stack.frame = gait.step(moved);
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
    downed: Res<Downed>,
    mut images: ResMut<Assets<Image>>,
    art: Res<PersonArt>,
    walls: Res<Walls>,
    mut rng: ResMut<GameRng>,
    mut toast: ResMut<Toast>,
    mut offenses: MessageWriter<Offense>,
    mut panic: MessageWriter<Panic>,
    mut talk: MessageWriter<TalkTo>,
    player: Single<(&mut Player, &mut WorldPos, &mut Visibility)>,
    mut cars: Query<(Entity, &mut Car, Has<TrafficDriver>, Has<PoliceDriver>)>,
    talkers: Query<(Entity, &WorldPos), OtherTalker>,
) {
    if !keys.just_pressed(KeyCode::KeyE) || downed.0.is_some() {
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
        .map(|(e, car, traffic, police)| {
            (e, car.state.pos.distance(pos.0), car.state, traffic, police || car.kind == CarKind::Police)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let talker = talkers.iter().map(|(e, p)| (e, p.0.distance(pos.0))).min_by(|a, b| a.1.total_cmp(&b.1));
    match choose_use(talker.map(|t| t.1), nearest.map(|c| c.1)) {
        Use::Talk => {
            if let Some((entity, _)) = talker {
                talk.write(TalkTo(entity));
            }
            return;
        }
        Use::Nothing => return,
        Use::Enter => {}
    }
    let Some((entity, _, state, traffic, police)) = nearest else { return };

    let mut car_commands = commands.entity(entity);
    car_commands.insert(PlayerDriven);
    if police {
        car_commands.remove::<(PoliceDriver, Deployed)>();
        offenses.write(Offense(2.0));
        toast.show("You stole a police cruiser!");
    } else if traffic {
        car_commands.remove::<TrafficDriver>();
        offenses.write(Offense(1.0));
        toast.show("Carjacked!");
        panic.write(Panic { pos: state.pos, radius: 90.0 });
        let away = state.forward().perp();
        let frames = rng.0.pick(&art.people).clone();
        commands.spawn((
            dynamic_stack(&mut images, frames, state.pos + away * 12.0, away.to_angle()),
            Gait::default(),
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

type FleeingPerson<'a> =
    (Entity, &'a mut Fleeing, &'a mut WorldPos, &'a mut Heading, &'a mut DynamicStack, &'a mut Gait);

fn flee(
    mut commands: Commands,
    time: Res<Time>,
    walls: Res<Walls>,
    mut people: Query<FleeingPerson, Without<Player>>,
) {
    let dt = dt(&time);
    for (entity, mut fleeing, mut pos, mut heading, mut stack, mut gait) in &mut people {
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
        stack.frame = gait.step(next.distance(pos.0));
        pos.0 = next;
        heading.0 = fleeing.vel.to_angle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e_talks_unless_a_car_is_nearer() {
        assert_eq!(choose_use(Some(10.0), None), Use::Talk);
        assert_eq!(choose_use(Some(10.0), Some(18.0)), Use::Talk, "the contact is nearer");
        assert_eq!(choose_use(Some(18.0), Some(10.0)), Use::Enter, "the car is nearer");
        assert_eq!(choose_use(Some(12.0), Some(12.0)), Use::Talk, "a tie talks");
        assert_eq!(choose_use(Some(TALK_REACH + 1.0), Some(20.0)), Use::Enter, "contact out of reach");
        assert_eq!(choose_use(Some(TALK_REACH + 1.0), None), Use::Nothing);
        assert_eq!(choose_use(None, Some(REACH + 1.0)), Use::Nothing);
        assert_eq!(choose_use(None, Some(REACH - 1.0)), Use::Enter, "no contact: E still enters cars");
    }
}
