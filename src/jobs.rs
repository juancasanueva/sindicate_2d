//! Vera's shop: bring her the car the job asks for, get paid (see `story`).
//! Also the job box line and the GPS waypoint for car jobs and for no job.

use bevy::prelude::*;

use crate::art::textures;
use crate::camera::View;
use crate::city::City;
use crate::city::layout::{BLOCK, ROAD_HALF, nearest_line};
use crate::crime::Heat;
use crate::game::{GameRng, GameSet};
use crate::hud::{Objective, Toast};
use crate::player::Player;
use crate::projection::{self, z};
use crate::stacking::render::{Depth, WorldPos};
use crate::story::{Contact, Dialogue, Story};
use crate::vehicle::{Car, CarKind};

const DROP_RADIUS: f32 = 22.0;

pub struct JobsPlugin;

impl Plugin for JobsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wallet>()
            .init_resource::<Waypoint>()
            .add_systems(Startup, spawn_markers)
            .add_systems(Update, (deliver, set_objective).in_set(GameSet::Rules))
            .add_systems(Update, (pulse_marker, point_arrow).in_set(GameSet::Present));
    }
}

#[derive(Resource, Default)]
pub struct Wallet {
    pub cash: i32,
}

#[derive(Component)]
struct DropMarker;

#[derive(Component)]
struct ObjectiveArrow;

fn spawn_markers(mut commands: Commands, mut images: ResMut<Assets<Image>>, city: Res<City>) {
    commands.spawn((
        WorldPos(city.0.garage_drop),
        Depth::Fixed(z::DECAL),
        Sprite::from_image(images.add(textures::drop_marker(18.0).to_image())),
        Transform::default(),
        DropMarker,
    ));
    commands.spawn((
        Sprite::from_image(images.add(textures::arrow().to_image())),
        Transform::from_xyz(0.0, 0.0, z::OVERLAY + 1.0),
        Visibility::Hidden,
        ObjectiveArrow,
    ));
}

#[allow(clippy::too_many_arguments)]
fn deliver(
    mut commands: Commands,
    city: Res<City>,
    heat: Res<Heat>,
    (mut story, mut wallet, mut dialogue): (ResMut<Story>, ResMut<Wallet>, ResMut<Dialogue>),
    mut toast: ResMut<Toast>,
    mut rng: ResMut<GameRng>,
    player: Single<(&mut Player, &mut WorldPos, &mut Visibility)>,
    cars: Query<&Car>,
) {
    let (mut player, mut pos, mut visibility) = player.into_inner();
    let Some(entity) = player.driving else { return };
    let Ok(car) = cars.get(entity) else { return };
    let drop = city.0.garage_drop;
    if car.state.pos.distance(drop) > DROP_RADIUS || car.state.vel.length() > 25.0 {
        return;
    }
    if heat.level > 0.0 {
        toast.show_once("Lose the heat first.");
        return;
    }
    let Some(job) = story.job().filter(|j| j.delivers_car()) else { return };
    if let Err(why) = job.accepts(car.kind, car.health) {
        toast.show_once(why);
        return;
    }
    let payout = job.payout(car.health, &mut rng.0);
    let lines = story.finish(payout, &mut wallet);
    dialogue.open(&lines);
    toast.show(format!("Vera paid ${payout}"));
    commands.entity(entity).despawn();
    player.driving = None;
    *visibility = Visibility::Inherited;
    pos.0 = Vec2::new(drop.x, nearest_line(drop.y) as f32 * BLOCK - ROAD_HALF - 6.0);
}

/// Where the GPS points, if anywhere.
#[derive(Resource, Default)]
pub struct Waypoint(pub Option<Vec2>);

#[allow(clippy::too_many_arguments)]
fn set_objective(
    mut objective: ResMut<Objective>,
    mut waypoint: ResMut<Waypoint>,
    city: Res<City>,
    heat: Res<Heat>,
    story: Res<Story>,
    player: Single<(&Player, &WorldPos)>,
    cars: Query<&Car>,
    contacts: Query<(&Contact, &WorldPos), Without<Player>>,
) {
    let (player, pos) = player.into_inner();
    let Some(job) = story.job() else {
        // No job: point at the nearest contact with work.
        objective.0 = story.objective().into();
        waypoint.0 = contacts
            .iter()
            .filter(|(c, _)| story.has_work(**c))
            .map(|(_, p)| p.0)
            .min_by(|a, b| a.distance(pos.0).total_cmp(&b.distance(pos.0)));
        return;
    };
    if !job.delivers_car() {
        // The torch job and the jobs in `missions` set their own line and GPS.
        return;
    }
    let wanted = if job == crate::story::Job::CopCar { CarKind::Police } else { CarKind::Civilian };
    let nearest_car = || {
        cars.iter()
            .filter(|c| c.kind == wanted && c.health > 0.0)
            .map(|c| c.state.pos)
            .min_by(|a, b| a.distance(pos.0).total_cmp(&b.distance(pos.0)))
    };
    (objective.0, waypoint.0) = if player.driving.is_none() {
        (story.objective().into(), nearest_car())
    } else if heat.level > 0.0 {
        ("Lose the cops. Vera won't take a hot car.".into(), None)
    } else {
        ("Drive to Vera's shop. Dents cost you.".into(), Some(city.0.garage_drop))
    };
}

fn pulse_marker(time: Res<Time>, mut marker: Single<&mut Sprite, With<DropMarker>>) {
    let a = 0.55 + 0.45 * (time.elapsed_secs() * 4.0).sin().abs();
    marker.color = Color::srgba(1.0, 1.0, 1.0, a);
}

/// An arrow on the screen edge towards the GPS target when it is off screen.
fn point_arrow(
    view: Res<View>,
    waypoint: Res<Waypoint>,
    arrow: Single<(&mut Transform, &mut Visibility), With<ObjectiveArrow>>,
) {
    let (mut transform, mut visibility) = arrow.into_inner();
    let Some(target) = waypoint.0 else {
        *visibility = Visibility::Hidden;
        return;
    };
    let target = projection::to_screen(target);
    let half = view.size / 2.0 - Vec2::splat(12.0);
    let rel = target - view.center;
    let off_screen = rel.x.abs() > half.x || rel.y.abs() > half.y;
    if !off_screen {
        *visibility = Visibility::Hidden;
        return;
    }
    let scale = (half.x / rel.x.abs()).min(half.y / rel.y.abs());
    let at = (view.center + rel * scale).round();
    *visibility = Visibility::Inherited;
    transform.translation = at.extend(z::OVERLAY + 1.0);
    transform.rotation = Quat::from_rotation_z(rel.to_angle());
}
