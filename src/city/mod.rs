//! The city: ground, buildings, street lamps and parked cars.

pub mod layout;

use bevy::prelude::*;
use bevy::sprite::Anchor;

use std::sync::Arc;

use self::layout::{CityLayout, PropKind};
use crate::art::models;
use crate::art::textures;
use crate::game::{GameRng, GameSet};
use crate::player::Player;
use crate::projection::{self, PPU, z};
use crate::stacking::render::{
    Baked, Depth, DynamicStack, WorldPos, bake, draw_static, dynamic_stack, static_sprite, static_stack, upload_static,
};
use crate::stacking::sheet::SliceSheet;
use crate::util::par::par_map;
use crate::util::rng::Rng;
use crate::vehicle::{BeamImage, CarArt, spawn_civilian};

const CITY_SEED: u64 = 1999;

#[derive(Resource)]
pub struct City(pub CityLayout);

/// Everything cars and people bump into.
#[derive(Resource)]
pub struct Walls(pub Vec<Rect>);

/// A building sprite and the screen area it covers, used to fade it when it
/// hides the player.
#[derive(Component)]
pub struct Building {
    screen_rect: Rect,
    depth: f32,
}

pub struct CityPlugin;

impl Plugin for CityPlugin {
    fn build(&self, app: &mut App) {
        let layout = CityLayout::generate(CITY_SEED);
        app.insert_resource(Walls(layout.walls()))
            .insert_resource(City(layout))
            .add_systems(Startup, spawn_city)
            .init_resource::<SignalClock>()
            .add_systems(Update, run_signals.in_set(GameSet::Rules))
            .add_systems(Update, fade_occluding_buildings.in_set(GameSet::Present));
    }
}

fn spawn_city(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    city: Res<City>,
    car_art: Res<CarArt>,
    beam: Res<BeamImage>,
    mut rng: ResMut<GameRng>,
) {
    let layout = &city.0;

    let (ground, corner) = textures::ground(layout);
    commands.spawn((
        Sprite::from_image(images.add(ground.to_image())),
        Anchor::BOTTOM_LEFT,
        Transform::from_xyz(corner.x, corner.y, z::GROUND),
    ));

    // Models face +y in their sheets; facing south keeps them aligned with the street grid.
    let facing_south = -std::f32::consts::FRAC_PI_2;
    let mut spots: Vec<(Rect, usize, u64)> = layout.buildings.iter().map(|b| (b.rect, b.floors, b.seed)).collect();
    spots.push((layout.garage_rect, 2, 7));
    // Buildings are the bulk of startup work: draw them on every core, upload here.
    let drawn = par_map(spots, |(rect, floors, seed)| {
        let size = rect.size() * PPU;
        let model = models::building(size.x as usize, size.y as usize, floors, &mut Rng::new(seed));
        (rect.center(), draw_static(&model.to_slice_sheet(), facing_south))
    });
    for (center, stack) in drawn {
        let baked = upload_static(&mut images, &stack);
        let screen_rect = baked.screen_rect(projection::to_screen(center));
        commands.spawn((static_sprite(&baked, center), Building { screen_rect, depth: projection::depth(center) }));
    }

    let lamp = models::street_lamp().to_slice_sheet();
    let pool = images.add(textures::light_pool(34.0 * PPU, [255, 186, 96], 0.42).to_image());
    let streak = images.add(textures::reflection_streak(36, [255, 196, 110]).to_image());
    for spot in &layout.lamps {
        commands.spawn(static_stack(&mut images, &lamp, spot.facing.vec().to_angle(), spot.pos));
        let head = spot.pos + spot.facing.vec() * 5.5;
        commands.spawn((WorldPos(head), Depth::Fixed(z::LIGHT), Sprite::from_image(pool.clone()), Transform::default()));
        commands.spawn((
            WorldPos(head),
            Depth::Fixed(z::LIGHT + 0.1),
            Sprite::from_image(streak.clone()),
            Anchor::TOP_CENTER,
            Transform::default(),
        ));
    }

    // Small props: one baked image per kind (palms get a few variants).
    let mut variants: Vec<(PropKind, Baked)> = Vec::new();
    let mut prop_rng = Rng::new(77);
    for _ in 0..4 {
        variants.push((PropKind::Palm, bake(&mut images, &models::palm(&mut prop_rng).to_slice_sheet(), 0.0)));
    }
    variants.push((PropKind::Bin, bake(&mut images, &models::trash_bin().to_slice_sheet(), facing_south)));
    variants.push((PropKind::Hydrant, bake(&mut images, &models::hydrant().to_slice_sheet(), facing_south)));
    variants.push((PropKind::NewsBox, bake(&mut images, &models::news_box().to_slice_sheet(), facing_south)));
    for prop in &layout.props {
        let options: Vec<&Baked> = variants.iter().filter(|(k, _)| *k == prop.kind).map(|(_, b)| b).collect();
        let baked = options[(prop.seed % options.len() as u64) as usize];
        commands.spawn(static_sprite(baked, prop.pos));
    }

    let signal_frames: Vec<Arc<SliceSheet>> = (0..3).map(|lit| Arc::new(models::traffic_signal(lit).to_slice_sheet())).collect();
    for spot in &layout.signals {
        commands.spawn((
            dynamic_stack(&mut images, signal_frames.clone(), spot.pos, spot.heading),
            Signal { vertical: spot.vertical },
        ));
    }

    for spot in &layout.parking {
        spawn_civilian(&mut commands, &mut images, &car_art, &beam, &mut rng.0, spot.pos, spot.heading);
    }
}

/// A traffic signal stack; its frame shows the light for its axis.
#[derive(Component)]
pub struct Signal {
    pub vertical: bool,
}

/// Seconds into the shared signal cycle.
#[derive(Resource, Default)]
pub struct SignalClock(pub f32);

fn run_signals(time: Res<Time>, mut clock: ResMut<SignalClock>, mut signals: Query<(&Signal, &mut DynamicStack)>) {
    clock.0 = (clock.0 + time.delta_secs()) % layout::SIGNAL_CYCLE;
    for (signal, mut stack) in &mut signals {
        stack.frame = layout::signal_light(signal.vertical, clock.0) as usize;
    }
}

fn fade_occluding_buildings(player: Single<&WorldPos, With<Player>>, mut buildings: Query<(&Building, &mut Sprite)>) {
    let screen = projection::to_screen(player.0);
    let behind = projection::depth(player.0);
    for (building, mut sprite) in &mut buildings {
        let hidden = behind < building.depth && building.screen_rect.contains(screen);
        sprite.color = Color::srgba(1.0, 1.0, 1.0, if hidden { 0.35 } else { 1.0 });
    }
}
