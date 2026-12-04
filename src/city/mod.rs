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
    pub rect: Rect,
    screen_rect: Rect,
    depth: f32,
}

/// Where a ground point lies relative to a building, as the camera sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Past a back wall (north or west): hidden by the building.
    Behind,
    /// Past a front wall (south or east): drawn over it.
    InFront,
}

/// Which side of the footprint `p` is on; `None` inside or at the two side
/// corners, where the single-point depth already agrees with the walls.
pub fn side_of(footprint: Rect, p: Vec2) -> Option<Side> {
    let behind = p.y > footprint.max.y || p.x < footprint.min.x;
    let front = p.y < footprint.min.y || p.x > footprint.max.x;
    match (behind, front) {
        (true, false) => Some(Side::Behind),
        (false, true) => Some(Side::InFront),
        _ => None,
    }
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
        (rect, draw_static(&model.to_slice_sheet(), facing_south))
    });
    for (rect, stack) in drawn {
        let center = rect.center();
        let baked = upload_static(&mut images, &stack);
        let screen_rect = baked.screen_rect(projection::to_screen(center));
        let building = Building { rect, screen_rect, depth: projection::depth(center) };
        commands.spawn((static_sprite(&baked, center), building));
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

/// One depth per sprite can't order things beside a big footprint, so sprites
/// over a building are pushed behind or in front of it by the wall they are past.
pub fn sort_around_buildings(
    buildings: Query<&Building>,
    mut things: Query<(&WorldPos, &Depth, &mut Transform), Without<Building>>,
) {
    for (pos, depth, mut transform) in &mut things {
        if !matches!(depth, Depth::Sorted) {
            continue;
        }
        let screen = projection::to_screen(pos.0);
        for building in &buildings {
            if !building.screen_rect.contains(screen) {
                continue;
            }
            let z = &mut transform.translation.z;
            match side_of(building.rect, pos.0) {
                Some(Side::Behind) => *z = z.min(building.depth - 0.01),
                Some(Side::InFront) => *z = z.max(building.depth + 0.01),
                None => {}
            }
        }
    }
}

fn fade_occluding_buildings(player: Single<&WorldPos, With<Player>>, mut buildings: Query<(&Building, &mut Sprite)>) {
    let screen = projection::to_screen(player.0);
    let behind = projection::depth(player.0);
    for (building, mut sprite) in &mut buildings {
        let drawn_behind = match side_of(building.rect, player.0) {
            Some(Side::Behind) => true,
            Some(Side::InFront) => false,
            None => behind < building.depth,
        };
        let hidden = drawn_behind && building.screen_rect.contains(screen);
        sprite.color = Color::srgba(1.0, 1.0, 1.0, if hidden { 0.35 } else { 1.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_walls_hide_and_front_walls_show() {
        let footprint = Rect::new(0.0, 0.0, 100.0, 80.0);
        assert_eq!(side_of(footprint, Vec2::new(50.0, 90.0)), Some(Side::Behind), "north");
        assert_eq!(side_of(footprint, Vec2::new(-6.0, 10.0)), Some(Side::Behind), "west, near the south-west corner");
        assert_eq!(side_of(footprint, Vec2::new(50.0, -6.0)), Some(Side::InFront), "south");
        assert_eq!(side_of(footprint, Vec2::new(106.0, 70.0)), Some(Side::InFront), "east, near the north-east corner");
        assert_eq!(side_of(footprint, Vec2::new(-6.0, -6.0)), None, "south-west corner is ambiguous");
    }
}
