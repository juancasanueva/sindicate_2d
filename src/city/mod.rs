//! The city: ground, buildings, street lamps and parked cars.

pub mod layout;

use bevy::prelude::*;
use bevy::sprite::Anchor;

use self::layout::CityLayout;
use crate::art::models;
use crate::art::textures;
use crate::game::{GameRng, GameSet};
use crate::player::Player;
use crate::projection::{self, z};
use crate::stacking::render::{Depth, WorldPos, bake, static_sprite, static_stack};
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
    for (rect, floors, seed) in spots {
        let model = models::building(rect.width() as usize, rect.height() as usize, floors, &mut Rng::new(seed));
        let center = rect.center();
        let baked = bake(&mut images, &model.to_slice_sheet(), facing_south);
        let screen_rect = baked.screen_rect(projection::to_screen(center));
        commands.spawn((static_sprite(&baked, center), Building { screen_rect, depth: projection::depth(center) }));
    }

    let lamp = models::street_lamp().to_slice_sheet();
    let pool = images.add(textures::light_pool(34.0, [255, 186, 96], 0.42).to_image());
    let streak = images.add(textures::reflection_streak(18, [255, 196, 110]).to_image());
    for spot in &layout.lamps {
        commands.spawn(static_stack(&mut images, &lamp, spot.facing.vec().to_angle(), spot.pos));
        let head = spot.pos + spot.facing.vec() * 5.0;
        commands.spawn((WorldPos(head), Depth::Fixed(z::LIGHT), Sprite::from_image(pool.clone()), Transform::default()));
        commands.spawn((
            WorldPos(head),
            Depth::Fixed(z::LIGHT + 0.1),
            Sprite::from_image(streak.clone()),
            Anchor::TOP_CENTER,
            Transform::default(),
        ));
    }

    for spot in &layout.parking {
        spawn_civilian(&mut commands, &mut images, &car_art, &beam, &mut rng.0, spot.pos, spot.heading);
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
