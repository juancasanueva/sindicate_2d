//! Rain: streaks that fall across the view, splash on the street and ring
//! the puddles and the water round the island; glints of light rippling on the water.

use bevy::prelude::*;

use crate::art::textures;
use crate::camera::View;
use crate::city::City;
use crate::game::{GameSet, dt};
use crate::projection::{from_screen, z};
use crate::util::rng::Rng;

/// Randomness for looks only (rain, glints, splashes, bubbles), kept apart
/// from `GameRng` so what the camera sees never changes how the game plays.
#[derive(Resource)]
pub struct CosmeticRng(pub Rng);

impl Default for CosmeticRng {
    fn default() -> Self {
        Self(Rng::new(0xD12F_7A1E))
    }
}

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
        app.init_resource::<CosmeticRng>().add_systems(Startup, spawn_rain).add_systems(Update, (rain, ripple, glint_water).in_set(GameSet::Present));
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

/// A short streak of light on a ripple of the water, fading in and out.
#[derive(Component)]
struct Glint {
    age: f32,
    life: f32,
    color: [f32; 3],
}

/// Glints kept on the water in view.
const GLINTS: usize = 90;

/// How bright a glint is `age` seconds into its `life`: in, then out.
fn glint_alpha(age: f32, life: f32) -> f32 {
    if age <= 0.0 || age >= life { 0.0 } else { (age / life * std::f32::consts::PI).sin() * 0.55 }
}

/// Keeps the water in view rippling: streaks of reflected light, mostly
/// cold, some warm from the quay lamps, that come and go.
fn glint_water(
    mut commands: Commands,
    time: Res<Time>,
    view: Res<View>,
    city: Res<City>,
    mut rng: ResMut<CosmeticRng>,
    mut glints: Query<(Entity, &mut Glint, &mut Sprite)>,
) {
    let plan = city.plan();
    let dt = dt(&time);
    let mut alive = 0;
    for (entity, mut glint, mut sprite) in &mut glints {
        glint.age += dt;
        if glint.age >= glint.life {
            commands.entity(entity).despawn();
            continue;
        }
        alive += 1;
        let [r, g, b] = glint.color;
        sprite.color = Color::srgba(r, g, b, glint_alpha(glint.age, glint.life));
    }
    let half = view.size / 2.0;
    let rng = &mut rng.0;
    // A few tries a frame: most of the view may be dry.
    for _ in 0..24 {
        if alive >= GLINTS {
            break;
        }
        let at = (view.center + Vec2::new(rng.range_f32(-half.x, half.x), rng.range_f32(-half.y, half.y))).round();
        if textures::wetness(plan, from_screen(at)) < 1.0 || !plan.shows_water(from_screen(at)) {
            continue;
        }
        let color = if rng.chance(0.18) { [1.0, 0.74, 0.42] } else { [0.55, 0.68, 0.95] };
        let length = rng.range_i32(2, 6) as f32;
        commands.spawn((
            Sprite::from_color(Color::NONE, Vec2::new(length, 1.0)),
            Transform::from_xyz(at.x, at.y, z::DECAL + 0.4),
            Glint { age: 0.0, life: rng.range_f32(0.6, 1.6), color },
        ));
        alive += 1;
    }
}

const DROP_COLOR: Color = Color::srgba(0.62, 0.72, 0.95, 0.45);
const SPLASH_COLOR: Color = Color::srgba(0.7, 0.8, 1.0, 0.55);

fn spawn_rain(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut rng: ResMut<CosmeticRng>) {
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
    city: Res<City>,
    frames: Res<RippleFrames>,
    mut rng: ResMut<CosmeticRng>,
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
            let ground = from_screen(at);
            let on_water = city.plan().shows_water(ground);
            // Open water would be one mass of rings: ring a third of it, fainter.
            if textures::wetness(city.plan(), ground) >= 1.0 && (!on_water || rng.0.chance(0.35)) {
                commands.spawn((
                    Sprite { image: frames.0[0].clone(), color: Color::srgba(1.0, 1.0, 1.0, if on_water { 0.55 } else { 1.0 }), ..default() },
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
    use crate::game::GameRng;

    #[test]
    fn glints_fade_in_and_out() {
        assert_eq!(glint_alpha(0.0, 1.0), 0.0);
        assert!(glint_alpha(0.5, 1.0) > glint_alpha(0.1, 1.0));
        assert!(glint_alpha(0.5, 1.0) > glint_alpha(0.9, 1.0));
        assert_eq!(glint_alpha(1.0, 1.0), 0.0);
    }

    #[test]
    fn ripples_grow_then_vanish() {
        assert_eq!(ripple_frame(0.0), Some(0));
        let frames: Vec<_> = (0..9).map(|i| ripple_frame(i as f32 * RIPPLE_TIME / 9.0).unwrap()).collect();
        assert!(frames.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(*frames.last().unwrap(), RIPPLE_RADII.len() - 1);
        assert_eq!(ripple_frame(RIPPLE_TIME), None);
    }

    #[test]
    fn rain_and_glints_never_draw_from_the_game_rng() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(GameRng(Rng::new(5)));
        world.init_resource::<CosmeticRng>();
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_millis(16));
        world.insert_resource(time);
        // Looking out over the water off a north quay: glints and rain on it.
        let city = crate::city::test_city();
        let edge = city.plan().quay_edges(crate::city::layout::Dir::North)[0];
        world.insert_resource(city);
        let over_water = crate::projection::to_screen(edge + Vec2::new(0.0, 100.0));
        world.insert_resource(View { center: over_water, size: Vec2::new(320.0, 200.0) });
        world.insert_resource(RippleFrames(vec![Handle::default(); RIPPLE_RADII.len()]));
        for _ in 0..40 {
            world.spawn((Drop { offset: Vec2::ZERO, ttl: 0.0 }, Transform::default()));
        }
        world.run_system_once(glint_water).unwrap();
        world.run_system_once(rain).unwrap();
        let glints = world.query::<&Glint>().iter(&world).count();
        let rings = world.query::<&Ripple>().iter(&world).count();
        assert!(glints > 0 && rings > 0, "glints {glints}, rings {rings}: the water paths ran");
        assert_eq!(world.resource_mut::<GameRng>().0.next_u64(), Rng::new(5).next_u64(), "looks drew from the game's dice");
    }
}
