//! Rain: streaks that fall across the view, splash on the street and ring
//! the puddles.

use bevy::prelude::*;

use crate::art::textures;
use crate::camera::View;
use crate::game::{GameRng, GameSet, dt};
use crate::projection::{from_screen, z};

const DROPS: usize = 520;
/// Screen pixels per second; slanted by the wind.
const FALL: Vec2 = Vec2::new(-60.0, -480.0);
const SPLASH_TIME: f32 = 0.12;
const RIPPLE_TIME: f32 = 0.45;
/// Ring radii in screen pixels, one image per step of a ripple's life.
const RIPPLE_RADII: [f32; 4] = [1.5, 2.5, 3.5, 4.5];

pub struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_rain).add_systems(Update, (rain, ripple).in_set(GameSet::Present));
    }
}

#[derive(Component)]
struct Drop {
    /// Position relative to the view center.
    offset: Vec2,
    ttl: f32,
}

#[derive(Component)]
struct Splash {
    ttl: f32,
}

#[derive(Component)]
struct Ripple {
    age: f32,
}

#[derive(Resource)]
struct RippleFrames(Vec<Handle<Image>>);

const DROP_COLOR: Color = Color::srgba(0.62, 0.72, 0.95, 0.45);
const SPLASH_COLOR: Color = Color::srgba(0.7, 0.8, 1.0, 0.55);

fn spawn_rain(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut rng: ResMut<GameRng>) {
    let frames = RIPPLE_RADII.iter().map(|&r| images.add(textures::ripple(r).to_image())).collect();
    commands.insert_resource(RippleFrames(frames));
    for _ in 0..DROPS {
        commands.spawn((
            Sprite::from_color(DROP_COLOR, Vec2::new(1.0, 7.0)),
            Transform::from_xyz(0.0, 0.0, z::RAIN),
            Drop {
                offset: Vec2::new(rng.0.range_f32(-500.0, 500.0), rng.0.range_f32(-300.0, 300.0)),
                ttl: rng.0.range_f32(0.0, 1.0),
            },
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn rain(
    mut commands: Commands,
    time: Res<Time>,
    view: Res<View>,
    frames: Res<RippleFrames>,
    mut rng: ResMut<GameRng>,
    mut drops: Query<(&mut Drop, &mut Transform), Without<Splash>>,
    mut splashes: Query<(Entity, &mut Splash)>,
) {
    let dt = dt(&time);
    let half = view.size / 2.0;
    for (mut drop, mut transform) in &mut drops {
        drop.offset += FALL * dt;
        drop.ttl -= dt;
        if drop.ttl <= 0.0 {
            // The drop hit the street here.
            let at = (view.center + drop.offset).round();
            if textures::wetness(from_screen(at)) >= 1.0 {
                commands.spawn((
                    Sprite::from_image(frames.0[0].clone()),
                    Transform::from_xyz(at.x, at.y, z::DECAL + 0.5),
                    Ripple { age: 0.0 },
                ));
            } else {
                commands.spawn((
                    Sprite::from_color(SPLASH_COLOR, Vec2::new(3.0, 1.0)),
                    Transform::from_xyz(at.x, at.y, z::DECAL + 0.5),
                    Splash { ttl: SPLASH_TIME },
                ));
            }
            let rng = &mut rng.0;
            drop.offset = Vec2::new(rng.range_f32(-half.x - 30.0, half.x + 60.0), rng.range_f32(-half.y, half.y + 90.0));
            drop.ttl = rng.range_f32(0.15, 0.8);
        }
        transform.translation = (view.center + drop.offset).round().extend(z::RAIN);
    }
    for (entity, mut splash) in &mut splashes {
        splash.ttl -= dt;
        if splash.ttl <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

/// Grows each ripple through its ring images, then removes it.
fn ripple(mut commands: Commands, time: Res<Time>, frames: Res<RippleFrames>, mut ripples: Query<(Entity, &mut Ripple, &mut Sprite)>) {
    for (entity, mut ripple, mut sprite) in &mut ripples {
        ripple.age += dt(&time);
        match ripple_frame(ripple.age) {
            Some(frame) => {
                if sprite.image != frames.0[frame] {
                    sprite.image = frames.0[frame].clone();
                }
            }
            None => commands.entity(entity).despawn(),
        }
    }
}

/// Which ring image a ripple of `age` seconds shows, or `None` once it is gone.
fn ripple_frame(age: f32) -> Option<usize> {
    (age < RIPPLE_TIME).then(|| ((age / RIPPLE_TIME * RIPPLE_RADII.len() as f32) as usize).min(RIPPLE_RADII.len() - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ripples_grow_then_vanish() {
        assert_eq!(ripple_frame(0.0), Some(0));
        let frames: Vec<_> = (0..9).map(|i| ripple_frame(i as f32 * RIPPLE_TIME / 9.0).unwrap()).collect();
        assert!(frames.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(*frames.last().unwrap(), RIPPLE_RADII.len() - 1);
        assert_eq!(ripple_frame(RIPPLE_TIME), None);
    }
}
