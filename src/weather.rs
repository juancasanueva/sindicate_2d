//! Rain: streaks that fall across the view and splash on the street.

use bevy::prelude::*;

use crate::camera::View;
use crate::game::{GameRng, GameSet, dt};
use crate::projection::z;

const DROPS: usize = 320;
/// Screen pixels per second; slanted by the wind.
const FALL: Vec2 = Vec2::new(-40.0, -320.0);
const SPLASH_TIME: f32 = 0.12;

pub struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_rain).add_systems(Update, rain.in_set(GameSet::Present));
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

const DROP_COLOR: Color = Color::srgba(0.62, 0.72, 0.95, 0.45);
const SPLASH_COLOR: Color = Color::srgba(0.7, 0.8, 1.0, 0.55);

fn spawn_rain(mut commands: Commands, mut rng: ResMut<GameRng>) {
    for _ in 0..DROPS {
        commands.spawn((
            Sprite::from_color(DROP_COLOR, Vec2::new(1.0, 5.0)),
            Transform::from_xyz(0.0, 0.0, z::RAIN),
            Drop {
                offset: Vec2::new(rng.0.range_f32(-300.0, 300.0), rng.0.range_f32(-200.0, 200.0)),
                ttl: rng.0.range_f32(0.0, 1.0),
            },
        ));
    }
}

fn rain(
    mut commands: Commands,
    time: Res<Time>,
    view: Res<View>,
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
            commands.spawn((
                Sprite::from_color(SPLASH_COLOR, Vec2::new(3.0, 1.0)),
                Transform::from_xyz(at.x, at.y, z::DECAL + 0.5),
                Splash { ttl: SPLASH_TIME },
            ));
            let rng = &mut rng.0;
            drop.offset = Vec2::new(rng.range_f32(-half.x - 20.0, half.x + 40.0), rng.range_f32(-half.y, half.y + 60.0));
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
