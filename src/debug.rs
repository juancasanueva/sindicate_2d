//! Headless-friendly checks: scripted input and an automatic screenshot.
//!
//! - `SINDICATE_SCREENSHOT=path.png` renders the game into an offscreen image
//!   (so it works even when the window is hidden), saves it after
//!   `SINDICATE_SHOT_AT` seconds (default 4) and quits.
//! - `SINDICATE_DEMO=drive` gets into the nearest car and drives in a circle.
//! - `SINDICATE_DEMO=sort` stands people around one tall building: magenta ones behind it (must be hidden), uniformed ones in front.
//! - `SINDICATE_DEMO=shoot` fires at the nearest bystander until the police turn up.

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use crate::camera::MainCamera;

use crate::game::GameSet;
use crate::player::Player;
use crate::stacking::render::WorldPos;
use crate::vehicle::Car;

pub struct DebugPlugin;

impl Plugin for DebugPlugin {
    fn build(&self, app: &mut App) {
        if let Ok(path) = std::env::var("SINDICATE_SCREENSHOT") {
            let at = std::env::var("SINDICATE_SHOT_AT").ok().and_then(|s| s.parse().ok()).unwrap_or(4.0);
            app.insert_resource(Capture { path, at, taken: None, target: Handle::default() })
                .add_systems(PostStartup, render_offscreen)
                .add_systems(Update, capture);
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("sort") {
            app.add_systems(PostStartup, demo_sort);
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("shoot") {
            app.add_systems(Update, demo_shoot.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("drive") {
            app.add_systems(Update, demo_drive.before(GameSet::Input));
        }
    }
}

#[derive(Resource)]
struct Capture {
    path: String,
    at: f32,
    taken: Option<f32>,
    target: Handle<Image>,
}

fn render_offscreen(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut capture: ResMut<Capture>,
    window: Single<&Window>,
    camera: Single<Entity, With<MainCamera>>,
) {
    let size = window.resolution.physical_size();
    let target = Image::new_target_texture(size.x, size.y, TextureFormat::Bgra8UnormSrgb, None);
    capture.target = images.add(target);
    commands.entity(*camera).insert(RenderTarget::Image(capture.target.clone().into()));
}

fn capture(mut commands: Commands, time: Res<Time>, mut capture: ResMut<Capture>, mut exit: MessageWriter<AppExit>) {
    let now = time.elapsed_secs();
    match capture.taken {
        None if now >= capture.at => {
            commands.spawn(Screenshot::image(capture.target.clone())).observe(save_to_disk(capture.path.clone()));
            capture.taken = Some(now);
        }
        Some(taken) if now > taken + 1.0 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

fn demo_drive(
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut entered: Local<bool>,
    player: Single<&mut WorldPos, With<Player>>,
    cars: Query<&WorldPos, (With<Car>, Without<Player>)>,
) {
    let now = time.elapsed_secs();
    if !*entered && now > 0.5 {
        // Walk up to the nearest car first.
        let mut pos = player.into_inner();
        if let Some(car) = cars.iter().min_by(|a, b| a.0.distance(pos.0).total_cmp(&b.0.distance(pos.0))) {
            pos.0 = car.0 + Vec2::new(0.0, -12.0);
        }
        keys.press(KeyCode::KeyE);
        *entered = true;
        return;
    }
    keys.release(KeyCode::KeyE);
    if *entered {
        keys.press(KeyCode::KeyW);
        if now > 1.5 {
            keys.press(KeyCode::KeyA);
        }
    }
}

fn demo_shoot(
    time: Res<Time>,
    mut shots: MessageWriter<crate::combat::ShootAt>,
    player: Single<&WorldPos, With<Player>>,
    people: Query<&WorldPos, (With<crate::street::Pedestrian>, Without<Player>)>,
    officers: Query<&WorldPos, (With<crate::combat::police::Officer>, Without<Player>)>,
) {
    if time.elapsed_secs() < 1.0 {
        return;
    }
    let nearest = |q: &mut dyn Iterator<Item = &WorldPos>| {
        q.map(|p| p.0).min_by(|a, b| a.distance(player.0).total_cmp(&b.distance(player.0)))
    };
    let target = nearest(&mut officers.iter()).or_else(|| nearest(&mut people.iter()));
    if let Some(target) = target {
        shots.write(crate::combat::ShootAt(target));
    }
}

fn demo_sort(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    art: Res<crate::player::PersonArt>,
    buildings: Query<&crate::city::Building>,
    player: Single<&mut WorldPos, With<Player>>,
) {
    // The tallest building near the middle of the city.
    let middle = Vec2::splat(800.0);
    let Some(building) = buildings
        .iter()
        .filter(|b| b.rect.center().distance(middle) < 450.0)
        .max_by(|a, b| a.screen_rect.height().total_cmp(&b.screen_rect.height()))
    else {
        return;
    };
    let (rect, c) = (building.rect, building.rect.center());
    // Magenta people stand where the building must hide them, uniformed ones
    // where they must be drawn over it.
    let behind = [
        Vec2::new(c.x, rect.max.y + 4.0),
        Vec2::new(rect.max.x - 2.0, rect.max.y + 4.0),
        Vec2::new(rect.min.x - 4.0, c.y),
        Vec2::new(rect.min.x - 4.0, rect.min.y + 2.0),
        Vec2::new(rect.min.x - 4.0, rect.max.y + 4.0),
    ];
    let in_front = [
        Vec2::new(c.x, rect.min.y - 4.0),
        Vec2::new(rect.max.x + 4.0, c.y),
        Vec2::new(rect.max.x + 4.0, rect.max.y + 4.0),
        Vec2::new(rect.min.x - 4.0, rect.min.y - 4.0),
        Vec2::new(rect.max.x + 4.0, rect.min.y - 4.0),
    ];
    let magenta = crate::art::models::Look {
        shirt: crate::stacking::sheet::Voxel::glow(255, 0, 255),
        ..crate::art::models::Look::police()
    };
    let hidden = crate::player::person_frames(magenta);
    for pos in behind {
        commands.spawn(crate::stacking::render::dynamic_stack(&mut images, hidden.clone(), pos, 0.0));
    }
    for pos in in_front {
        commands.spawn(crate::stacking::render::dynamic_stack(&mut images, art.police.clone(), pos, 0.0));
    }
    // The camera follows the player: park them well south of the building.
    player.into_inner().0 = Vec2::new(c.x - 60.0, rect.min.y - 60.0);
}

