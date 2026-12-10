//! Pixel-perfect follow camera with integer zoom.

use bevy::input::mouse::MouseWheel;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::prelude::*;
use bevy::render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection};

use crate::art::textures;
use crate::city::City;
use crate::game::{GameSet, dt};
use crate::player::Player;
use crate::projection::{self, z};
use crate::stacking::render::WorldPos;
use crate::vehicle::Car;

/// The widest zoom: one screen pixel per art pixel.
pub const MIN_ZOOM: u32 = 1;
const MAX_ZOOM: u32 = 3;
/// How far ahead of a moving car the camera looks, in world units.
pub const LEAD_MAX: f32 = 80.0;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<View>()
            .init_resource::<WidestView>()
            .add_systems(Startup, spawn_camera)
            .add_systems(Update, zoom.in_set(GameSet::Input))
            .add_systems(Update, (follow, cover_view_with_vignette).chain().in_set(GameSet::Rules));
    }
}

/// The visible area in screen-space world pixels.
#[derive(Resource, Default)]
pub struct View {
    pub center: Vec2,
    pub size: Vec2,
}

/// The size of the visible area at the widest zoom (the window at
/// `MIN_ZOOM`), in screen-space world pixels; it is centered on `View::center`.
/// The most the player can ever see from where the camera is.
#[derive(Resource, Default)]
pub struct WidestView(pub Vec2);

#[derive(Component)]
pub struct MainCamera {
    zoom: u32,
    focus: Vec2,
}

#[derive(Component)]
struct Vignette;

/// Night grade: warm amber lights over cool blue shadows.
fn grade() -> ColorGrading {
    ColorGrading {
        global: ColorGradingGlobal { post_saturation: 1.1, ..default() },
        shadows: ColorGradingSection { saturation: 1.1, ..default() },
        midtones: ColorGradingSection { saturation: 1.05, ..default() },
        highlights: ColorGradingSection { saturation: 1.15, gain: 1.06, ..default() },
    }
}

fn spawn_camera(mut commands: Commands, mut images: ResMut<Assets<Image>>, city: Res<City>) {
    let zoom = 2;
    commands.spawn((
        Camera2d,
        Projection::from(OrthographicProjection { scale: 1.0 / zoom as f32, ..OrthographicProjection::default_2d() }),
        MainCamera { zoom, focus: city.0.player_start },
        IsDefaultUiCamera,
        Tonemapping::TonyMcMapface,
        DebandDither::Enabled,
        // Only lamps, neon, headlights and muzzle flashes cross the threshold.
        Bloom {
            intensity: 0.16,
            prefilter: BloomPrefilter { threshold: 0.62, threshold_softness: 0.25 },
            composite_mode: BloomCompositeMode::Additive,
            ..Bloom::NATURAL
        },
        grade(),
    ));
    commands.spawn((
        Sprite::from_image(images.add(textures::vignette(64, 36))),
        Transform::from_xyz(0.0, 0.0, z::OVERLAY),
        Vignette,
    ));
}

fn zoom(mut wheel: MessageReader<MouseWheel>, camera: Single<(&mut MainCamera, &mut Projection)>) {
    let (mut camera, mut projection) = camera.into_inner();
    for event in wheel.read() {
        if event.y > 0.0 {
            camera.zoom = (camera.zoom + 1).min(MAX_ZOOM);
        } else if event.y < 0.0 {
            camera.zoom = camera.zoom.saturating_sub(1).max(MIN_ZOOM);
        }
    }
    if let Projection::Orthographic(ortho) = &mut *projection {
        ortho.scale = 1.0 / camera.zoom as f32;
    }
}

pub fn follow(
    time: Res<Time>,
    window: Single<&Window>,
    mut view: ResMut<View>,
    mut widest: ResMut<WidestView>,
    player: Single<(&Player, &WorldPos)>,
    cars: Query<&Car>,
    camera: Single<(&mut MainCamera, &mut Transform)>,
) {
    let (player, pos) = player.into_inner();
    let (mut camera, mut transform) = camera.into_inner();
    let velocity = player.driving.and_then(|e| cars.get(e).ok()).map_or(Vec2::ZERO, |c| c.state.vel);
    let target = pos.0 + (velocity * 0.4).clamp_length_max(LEAD_MAX);
    let blend = 1.0 - (-5.0 * dt(&time)).exp();
    camera.focus = camera.focus.lerp(target, blend);
    // Whole pixels keep the pixel grid aligned at any integer zoom.
    let center = projection::to_screen(camera.focus);
    transform.translation = center.extend(transform.translation.z);
    view.center = center;
    view.size = window.resolution.size() / camera.zoom as f32;
    widest.0 = window.resolution.size() / MIN_ZOOM as f32;
}

fn cover_view_with_vignette(view: Res<View>, vignette: Single<(&mut Transform, &mut Sprite), With<Vignette>>) {
    let (mut transform, mut sprite) = vignette.into_inner();
    transform.translation = view.center.extend(z::OVERLAY);
    sprite.custom_size = Some(view.size);
}
