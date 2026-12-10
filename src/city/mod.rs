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
use crate::stacking::raster::{StackImage, rasterize_reflection};
use crate::stacking::render::{
    Baked, Depth, DynamicStack, WorldPos, bake, draw_static, dynamic_stack, stack_params, static_sprite, static_stack, upload,
    upload_static,
};
use crate::stacking::sheet::SliceSheet;
use crate::util::par::par_map;
use crate::util::rng::Rng;
use crate::vehicle::{BeamImage, CarArt, spawn_civilian};

pub const CITY_SEED: u64 = 1999;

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
    pub screen_rect: Rect,
    pub depth: f32,
}

/// True if `p` is in front of the footprint as the camera sees it: past its
/// south wall or its east wall. Anything else (north, west, inside, and both
/// side corners) is behind. A line of sight from the camera runs south-east
/// from a point, so it can only meet the building if the point is behind.
pub fn in_front_of(footprint: Rect, p: Vec2) -> bool {
    p.y < footprint.min.y || p.x > footprint.max.x
}

/// Screen rectangle of a sprite of `size` whose anchor sits at `screen`.
pub fn sprite_rect(screen: Vec2, size: Vec2, anchor: Vec2) -> Rect {
    let min = screen - (anchor + Vec2::splat(0.5)) * size;
    Rect::from_corners(min, min + size)
}

/// Draw depth for a sprite that must be over the buildings in `over` and
/// under the ones in `under`: its own depth, moved into that window. If the
/// window is empty (buildings drawn in a conflicting order), staying hidden wins.
pub fn depth_between(natural: f32, over: impl Iterator<Item = f32>, under: impl Iterator<Item = f32>) -> f32 {
    const GAP: f32 = 0.001;
    let low = over.map(|d| d + GAP).fold(f32::NEG_INFINITY, f32::max);
    let high = under.map(|d| d - GAP).fold(f32::INFINITY, f32::min);
    natural.max(low).min(high)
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
    spots.push((layout.garage_rect, 4, 7));
    // Buildings are the bulk of startup work: draw them on every core, upload here.
    let drawn = par_map(spots, |(rect, floors, seed)| {
        let size = rect.size() * PPU;
        let sheet = models::building(size.x as usize, size.y as usize, floors, &mut Rng::new(seed)).to_slice_sheet();
        (rect, draw_static(&sheet, facing_south), mirrored(&sheet, facing_south, rect.center()))
    });
    for (rect, stack, mirror) in drawn {
        let center = rect.center();
        commands.spawn(reflection(&mut images, &mirror, center));
        let baked = upload_static(&mut images, &stack);
        let screen_rect = baked.screen_rect(projection::to_screen(center));
        let building = Building { rect, screen_rect, depth: projection::depth(center) };
        commands.spawn((static_sprite(&baked, center), building));
    }

    let lamp = models::street_lamp().to_slice_sheet();
    let pool = images.add(textures::light_pool(34.0 * PPU, [255, 186, 96], 0.42).to_image());
    let streak = images.add(textures::reflection_streak(36, [255, 196, 110]).to_image());
    for spot in &layout.lamps {
        let heading = spot.facing.vec().to_angle();
        commands.spawn(reflection(&mut images, &mirrored(&lamp, heading, spot.pos), spot.pos));
        commands.spawn(static_stack(&mut images, &lamp, heading, spot.pos));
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
    let mut variants: Vec<(PropKind, SliceSheet, f32, Baked)> = Vec::new();
    let mut prop_rng = Rng::new(77);
    let mut add = |kind, sheet: SliceSheet, heading, images: &mut Assets<Image>| {
        let baked = bake(images, &sheet, heading);
        variants.push((kind, sheet, heading, baked));
    };
    for _ in 0..4 {
        add(PropKind::Palm, models::palm(&mut prop_rng).to_slice_sheet(), 0.0, &mut images);
    }
    add(PropKind::Bin, models::trash_bin().to_slice_sheet(), facing_south, &mut images);
    add(PropKind::Hydrant, models::hydrant().to_slice_sheet(), facing_south, &mut images);
    add(PropKind::NewsBox, models::news_box().to_slice_sheet(), facing_south, &mut images);
    for prop in &layout.props {
        let options: Vec<_> = variants.iter().filter(|(k, ..)| *k == prop.kind).collect();
        let (_, sheet, heading, baked) = options[(prop.seed % options.len() as u64) as usize];
        commands.spawn(reflection(&mut images, &mirrored(sheet, *heading, prop.pos), prop.pos));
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

/// A stack standing at `pos`, mirrored in the wet street around it.
fn mirrored(sheet: &SliceSheet, heading: f32, pos: Vec2) -> StackImage {
    textures::wet_reflection(&rasterize_reflection(sheet, stack_params(heading)), projection::to_screen(pos), textures::wetness)
}

fn reflection(images: &mut Assets<Image>, mirror: &StackImage, pos: Vec2) -> impl Bundle + use<> {
    let (image, anchor) = upload(images, mirror);
    (WorldPos(pos), Depth::Fixed(z::REFLECTION), Sprite::from_image(image), anchor, Transform::default())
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

type SortedSprite<'a> = (&'a WorldPos, &'a Depth, &'a Sprite, Option<&'a Anchor>, &'a mut Transform);

/// One depth per sprite can't order things beside a big footprint: every
/// sprite overlapping a building on screen is drawn over it if it stands past
/// a front wall, and under it otherwise.
pub fn sort_around_buildings(
    images: Res<Assets<Image>>,
    buildings: Query<&Building>,
    mut things: Query<SortedSprite, Without<Building>>,
) {
    for (pos, depth, sprite, anchor, mut transform) in &mut things {
        if !matches!(depth, Depth::Sorted) {
            continue;
        }
        let Some(size) = images.get(&sprite.image).map(|image| image.size_f32()) else { continue };
        let rect = sprite_rect(transform.translation.truncate(), size, anchor.map_or(Vec2::ZERO, |a| a.0));
        let overlapping = || buildings.iter().filter(|b| !b.screen_rect.intersect(rect).is_empty());
        let over = overlapping().filter(|b| in_front_of(b.rect, pos.0)).map(|b| b.depth);
        let under = overlapping().filter(|b| !in_front_of(b.rect, pos.0)).map(|b| b.depth);
        transform.translation.z = depth_between(transform.translation.z, over, under);
    }
}

fn fade_occluding_buildings(player: Single<&WorldPos, With<Player>>, mut buildings: Query<(&Building, &mut Sprite)>) {
    // The middle of the player's body, a little above their feet.
    let body = projection::to_screen(player.0) + Vec2::Y * 13.0;
    for (building, mut sprite) in &mut buildings {
        let hidden = !in_front_of(building.rect, player.0) && building.screen_rect.contains(body);
        sprite.color = Color::srgba(1.0, 1.0, 1.0, if hidden { 0.35 } else { 1.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_points_past_a_front_wall_are_in_front() {
        let footprint = Rect::new(0.0, 0.0, 100.0, 80.0);
        let front = |x, y| in_front_of(footprint, Vec2::new(x, y));
        assert!(front(50.0, -4.0), "south");
        assert!(front(104.0, 40.0), "east");
        assert!(front(-4.0, -4.0), "south-west corner");
        assert!(front(104.0, 84.0), "north-east corner");
        assert!(front(104.0, -4.0), "south-east corner");
        assert!(!front(50.0, 84.0), "north");
        assert!(!front(-4.0, 40.0), "west");
        assert!(!front(-4.0, 2.0), "west, next to the south-west corner");
        assert!(!front(98.0, 84.0), "north, next to the north-east corner");
        assert!(!front(-4.0, 84.0), "north-west corner");
        assert!(!front(50.0, 40.0), "inside");
    }

    #[test]
    fn sprite_rect_follows_the_anchor() {
        let rect = sprite_rect(Vec2::new(100.0, 50.0), Vec2::new(20.0, 40.0), Vec2::new(0.0, -0.5));
        assert_eq!((rect.min, rect.max), (Vec2::new(90.0, 50.0), Vec2::new(110.0, 90.0)));
    }

    #[test]
    fn depth_lands_between_the_buildings_it_must_sit_between() {
        let z = depth_between(31.5, [30.0].into_iter(), [31.0].into_iter());
        assert!(z > 30.0 && z < 31.0);
        assert_eq!(depth_between(30.5, std::iter::empty(), std::iter::empty()), 30.5);
        // Conflicting order: stay hidden.
        assert!(depth_between(31.5, [31.2].into_iter(), [31.0].into_iter()) < 31.0);
    }
}
