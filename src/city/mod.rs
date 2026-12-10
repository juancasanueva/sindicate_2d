//! The city: ground, buildings and landmarks, street lamps, the harbour,
//! parked cars, and the district banner shown on entering a district.

pub mod layout;

use bevy::prelude::*;
use bevy::sprite::Anchor;

use std::sync::Arc;

use self::layout::{BuildingKind, BuildingSpot, CityLayout, District, DistrictWatch, Landmark, PropKind};
use crate::art::models;
use crate::art::textures;
use crate::game::{GameRng, GameSet};
use crate::player::Player;
use crate::projection::{self, PPU, z};
use crate::stacking::raster::{StackImage, rasterize_reflection};
use crate::stacking::render::{
    Baked, Depth, DynamicStack, SPACING, WorldPos, bake, draw_static, dynamic_stack, stack_params, static_sprite, static_stack,
    upload, upload_static,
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

/// What people on foot bump into: the walls, and the water's edge (only a
/// swimmer is ever in the Cut).
#[derive(Resource)]
pub struct FootWalls(pub Vec<Rect>);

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
        let mut foot = layout.walls();
        foot.push(layout::water());
        app.insert_resource(Walls(layout.walls()))
            .insert_resource(FootWalls(foot))
            .insert_resource(City(layout))
            .init_resource::<DistrictBanner>()
            .add_systems(Startup, (spawn_city, spawn_district_banner))
            .init_resource::<SignalClock>()
            .add_systems(Update, run_signals.in_set(GameSet::Rules))
            .add_systems(Update, (fade_occluding_buildings, blink_beacons, announce_district).in_set(GameSet::Present));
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
    let mut pieces: Vec<Piece> = layout.buildings.iter().cloned().map(Piece::Building).collect();
    // Vera's shop.
    pieces.push(Piece::Building(BuildingSpot {
        rect: layout.garage_rect,
        floors: 4,
        seed: 7,
        district: District::LanternMile,
        kind: BuildingKind::Block,
    }));
    // Landmarks are the heaviest to draw: spread them over the workers' chunks.
    let stride = pieces.len() / layout.landmarks.len().max(1);
    for (i, landmark) in layout.landmarks.iter().enumerate() {
        pieces.insert((i * (stride + 1)).min(pieces.len()), Piece::Landmark(landmark.clone()));
    }
    // Buildings are the bulk of startup work: draw them on every core, upload here.
    let drawn = par_map(pieces, |piece| {
        let (art, footprint, model, lights) = piece.model();
        let sheet = model.to_slice_sheet();
        let center = art.center();
        let lights: Vec<Vec2> = lights.into_iter().map(|v| voxel_screen(center, (model.w, model.d), v)).collect();
        (art, footprint, draw_static(&sheet, facing_south), mirrored(&sheet, facing_south, center), lights)
    });
    let halo = images.add(textures::light_pool(8.0, [255, 60, 60], 0.5).to_image());
    for (art, footprint, stack, mirror, lights) in drawn {
        let center = art.center();
        commands.spawn(reflection(&mut images, &mirror, center));
        let baked = upload_static(&mut images, &stack);
        let screen_rect = baked.screen_rect(projection::to_screen(center));
        let depth = projection::depth(center);
        let building = Building { rect: footprint, screen_rect, depth };
        commands.spawn((static_sprite(&baked, center), building));
        for (i, at) in lights.into_iter().enumerate() {
            // Just over the landmark, under anything drawn in front of it.
            commands
                .spawn((
                    Sprite::from_color(Color::srgb(3.2, 0.35, 0.3), Vec2::splat(2.0)),
                    Transform::from_translation(at.round().extend(depth + 0.0005)),
                    Visibility::Hidden,
                    Beacon { phase: i as f32 * 0.37 + center.x * 0.01 },
                ))
                .with_child((Sprite { image: halo.clone(), color: Color::srgba(1.0, 1.0, 1.0, 0.8), ..default() }, Transform::from_xyz(0.0, 0.0, -0.0001)));
        }
    }

    // Barges moored out in the Cut, mirrored in the water.
    let mut barge_rng = Rng::new(5);
    for &pos in &layout.barges {
        let sheet = models::barge(&mut barge_rng).to_slice_sheet();
        commands.spawn(reflection(&mut images, &mirrored(&sheet, 0.0, pos), pos));
        commands.spawn(static_stack(&mut images, &sheet, 0.0, pos));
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
    for variant in 0..3 {
        add(PropKind::Stall, models::stall(variant).to_slice_sheet(), facing_south, &mut images);
    }
    add(PropKind::Bollard, models::bollard().to_slice_sheet(), facing_south, &mut images);
    add(PropKind::Crates, models::crates().to_slice_sheet(), facing_south, &mut images);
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

/// Something the city bakes into one static stack.
enum Piece {
    Building(BuildingSpot),
    Landmark(Landmark),
}

impl Piece {
    /// The area its model covers, its solid footprint, the model, and the
    /// voxels of its blinking warning lights.
    fn model(self) -> (Rect, Rect, crate::stacking::sheet::VoxelModel, Vec<[i32; 3]>) {
        match self {
            Piece::Building(b) => {
                let size = b.rect.size() * PPU;
                let mut rng = Rng::new(b.seed);
                let model = match b.kind {
                    BuildingKind::Block => models::building(size.x as usize, size.y as usize, b.floors, b.district, &mut rng),
                    BuildingKind::Containers => models::containers(size.x as usize, size.y as usize, b.floors, &mut rng),
                };
                (b.rect, b.rect, model, Vec::new())
            }
            Piece::Landmark(l) => {
                let art = l.art_rect();
                let size = art.size() * PPU;
                let (model, lights) = models::landmark(l.kind, size.x as usize, size.y as usize, l.seed);
                (art, l.rect, model, lights)
            }
        }
    }
}

/// Screen position of voxel `v` of a model `size` voxels across whose stack
/// stands at `center` facing south, the way buildings and landmarks are drawn:
/// the model's x runs east and its y south.
pub fn voxel_screen(center: Vec2, size: (usize, usize), v: [i32; 3]) -> Vec2 {
    let offset = Vec2::new(v[0] as f32 + 0.5 - size.0 as f32 / 2.0, -(v[1] as f32 + 0.5 - size.1 as f32 / 2.0)) / PPU;
    projection::to_screen_exact(center + offset) + Vec2::Y * (v[2] as f32 + 0.5) * SPACING
}

/// A warning light on a landmark, blinking.
#[derive(Component)]
pub struct Beacon {
    phase: f32,
}

/// Aircraft lights blink: on for half a second in every 1.6.
pub fn beacon_on(t: f32, phase: f32) -> bool {
    (t + phase).rem_euclid(1.6) < 0.5
}

fn blink_beacons(time: Res<Time>, mut beacons: Query<(&Beacon, &mut Visibility)>) {
    let t = time.elapsed_secs();
    for (beacon, mut visibility) in &mut beacons {
        let want = if beacon_on(t, beacon.phase) { Visibility::Inherited } else { Visibility::Hidden };
        if *visibility != want {
            *visibility = want;
        }
    }
}

/// The district the player is in, and how long its banner has been up.
#[derive(Resource, Default)]
pub struct DistrictBanner {
    pub watch: DistrictWatch,
    pub shown: f32,
}

/// Seconds the banner stays up, the last of them fading.
const BANNER_TIME: f32 = 3.5;
const BANNER_FADE: f32 = 1.0;

/// How opaque the banner is `shown` seconds after entering a district.
pub fn banner_alpha(shown: f32) -> f32 {
    ((BANNER_TIME - shown) / BANNER_FADE).clamp(0.0, 1.0)
}

#[derive(Component)]
struct BannerPanel;

#[derive(Component)]
enum BannerText {
    Name,
    Tagline,
}

fn spawn_district_banner(mut commands: Commands) {
    let text = |size: f32| (Text::new(""), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(Color::NONE));
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: px(16),
                top: px(14),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexEnd,
                padding: UiRect::axes(px(12), px(8)),
                border: UiRect::right(px(3)),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(Color::NONE),
            BorderColor::all(Color::NONE),
            Visibility::Hidden,
            BannerPanel,
        ))
        .with_children(|panel| {
            panel.spawn((text(22.0), BannerText::Name));
            panel.spawn((text(12.0), BannerText::Tagline));
        });
}

/// On stepping into another district, its name and tagline show top right
/// for a few seconds.
fn announce_district(
    time: Res<Time>,
    mut banner: ResMut<DistrictBanner>,
    player: Single<&WorldPos, With<Player>>,
    panel: Single<(&mut Visibility, &mut BackgroundColor, &mut BorderColor), With<BannerPanel>>,
    mut texts: Query<(&BannerText, &mut Text, &mut TextColor)>,
) {
    if let Some(district) = banner.watch.update(player.0) {
        banner.shown = 0.0;
        let rules = district.rules();
        info!("district: entered {} at {:.0}", rules.name, player.0);
        for (which, mut text, _) in &mut texts {
            text.0 = match which {
                BannerText::Name => rules.name.to_string(),
                BannerText::Tagline => rules.tagline.to_string(),
            };
        }
    } else {
        banner.shown += time.delta_secs();
    }
    let alpha = if banner.watch.current.is_some() { banner_alpha(banner.shown) } else { 0.0 };
    let (mut visibility, mut background, mut border) = panel.into_inner();
    let want = if alpha > 0.0 { Visibility::Inherited } else { Visibility::Hidden };
    if *visibility != want {
        *visibility = want;
    }
    if alpha <= 0.0 {
        return;
    }
    background.0 = Color::srgba(0.05, 0.06, 0.11, 0.78 * alpha);
    *border = BorderColor::all(Color::srgba(1.0, 0.72, 0.32, 0.55 * alpha));
    for (which, _, mut color) in &mut texts {
        color.0 = match which {
            BannerText::Name => Color::srgba(1.0, 0.72, 0.32, alpha),
            BannerText::Tagline => Color::srgba(0.72, 0.8, 0.95, 0.8 * alpha),
        };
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
    fn beacon_spots_land_on_the_light_voxel_as_drawn() {
        use crate::stacking::sheet::{Voxel, VoxelModel};
        let facing_south = -std::f32::consts::FRAC_PI_2;
        for v in [[5, 25, 12], [30, 4, 18], [20, 15, 0]] {
            let mut m = VoxelModel::new(40, 30, 20);
            m.fill(0, 39, 0, 29, 0, 0, Voxel::solid(40, 40, 40));
            // Lights are 2 x 2 voxels: squashing can skip a single row.
            m.fill(v[0], v[0] + 1, v[1], v[1] + 1, v[2], v[2], Voxel::glow(255, 0, 255));
            let image = draw_static(&m.to_slice_sheet(), facing_south);
            let found = (0..image.height)
                .flat_map(|y| (0..image.width).map(move |x| (x, y)))
                .filter(|&(x, y)| image.get(x, y) == [255, 0, 255, 255])
                .map(|(x, y)| Vec2::new(x as f32 + 0.5 - image.origin.0 as f32, image.origin.1 as f32 - y as f32 - 0.5))
                .collect::<Vec<_>>();
            assert!(!found.is_empty(), "{v:?} not drawn");
            let mean = found.iter().copied().sum::<Vec2>() / found.len() as f32;
            let corners = [[0, 0], [1, 0], [0, 1], [1, 1]].map(|[dx, dy]| voxel_screen(Vec2::ZERO, (40, 30), [v[0] + dx, v[1] + dy, v[2]]));
            let expected = corners.iter().copied().sum::<Vec2>() / 4.0 - projection::to_screen(Vec2::ZERO);
            assert!(mean.distance(expected) <= 1.5, "{v:?}: drawn at {mean}, expected {expected}");
        }
    }

    #[test]
    fn beacons_blink_and_the_district_banner_fades() {
        let on = (0..160).filter(|i| beacon_on(*i as f32 * 0.01, 0.0)).count();
        assert!((40..60).contains(&on), "on {on} of 160 steps");
        assert!(beacon_on(0.1, 0.0) && !beacon_on(0.9, 0.0));
        assert_eq!(banner_alpha(0.0), 1.0);
        assert_eq!(banner_alpha(BANNER_TIME - BANNER_FADE), 1.0);
        assert!(banner_alpha(BANNER_TIME - BANNER_FADE / 2.0) < 1.0);
        assert_eq!(banner_alpha(BANNER_TIME + 1.0), 0.0);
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
