//! The city: the island it stands on (pure data, global: `island.rs` and the
//! pieces in `layout.rs`), its walls with a spatial index (`walls.rs`), and
//! what is drawn of it: buildings and landmarks, street lamps, the harbours
//! and the ground, streamed in chunks around the camera (`stream.rs`); parked
//! cars kept around the player (`parked.rs`); the district banner shown on
//! entering a district.

pub mod island;
pub mod layout;
pub mod parked;
pub mod stream;
pub mod walls;

use bevy::prelude::*;
use bevy::sprite::Anchor;

use self::island::{ContactSpots, ISLAND_SEED, IslandLayout, IslandPlan};
use self::layout::{BuildingKind, BuildingSpot, CityLayout, District, DistrictWatch, Landmark};
use self::walls::WallIndex;
use crate::art::models;
use crate::art::textures;
use crate::game::GameSet;
use crate::player::Player;
use crate::projection::{self, PPU, z};
use crate::stacking::raster::{StackImage, rasterize_reflection};
use crate::stacking::render::{Depth, DynamicStack, SPACING, WorldPos, place_on_screen, stack_params, upload};
use crate::stacking::sheet::SliceSheet;
use crate::util::rng::Rng;

/// The seed of today's 9×9 city (`CityLayout::generate`), kept for its tests.
pub const CITY_SEED: u64 = 1999;

/// The island the game runs on: what is placed on it (`.0`, drawn and
/// collided with), its plan (`.1`: land, roads, water, quays, districts) and
/// where the contacts stand (`.2`).
#[derive(Resource, Clone)]
pub struct City(pub CityLayout, pub IslandPlan, pub ContactSpots);

impl City {
    pub fn new(island: IslandLayout) -> Self {
        Self(island.city, island.plan, island.contacts)
    }

    /// The island's plan.
    pub fn plan(&self) -> &IslandPlan {
        &self.1
    }

    pub fn contacts(&self) -> &ContactSpots {
        &self.2
    }
}

/// The one island, generated once, for tests.
#[cfg(test)]
pub fn test_island() -> &'static IslandLayout {
    static ISLAND: std::sync::OnceLock<IslandLayout> = std::sync::OnceLock::new();
    ISLAND.get_or_init(|| IslandLayout::generate(ISLAND_SEED))
}

/// The game's city, for tests.
#[cfg(test)]
pub fn test_city() -> City {
    City::new(test_island().clone())
}

/// Everything cars and people bump into, indexed by place.
#[derive(Resource)]
pub struct Walls(pub WallIndex);

impl Walls {
    pub fn new(rects: Vec<Rect>) -> Self {
        Self(WallIndex::new(rects))
    }
}

/// What people on foot bump into: the walls, and the water's edge (only a
/// swimmer is ever in the water), indexed by place.
#[derive(Resource)]
pub struct FootWalls(pub WallIndex);

impl FootWalls {
    pub fn new(rects: Vec<Rect>) -> Self {
        Self(WallIndex::new(rects))
    }
}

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
        let start = std::time::Instant::now();
        let island = IslandLayout::generate(ISLAND_SEED);
        let (walls, foot) = (Walls::new(island.walls()), FootWalls::new(island.foot_walls()));
        info!(
            "city: island {}x{} blocks, {} walls ({} for people on foot), ready in {:.0} ms",
            island.plan.size.x,
            island.plan.size.y,
            walls.0.len(),
            foot.0.len(),
            start.elapsed().as_secs_f32() * 1000.0
        );
        app.insert_resource(walls)
            .insert_resource(foot)
            .insert_resource(City::new(island))
            .init_resource::<DistrictBanner>()
            .init_resource::<parked::Parking>()
            .add_systems(Startup, (stream::setup_streaming, spawn_district_banner))
            .init_resource::<SignalClock>()
            // Parked cars go by what the camera shows, once it has moved this frame.
            .add_systems(Update, (run_signals, parked::keep_parked_cars.after(crate::camera::follow)).in_set(GameSet::Rules))
            // After the camera has moved, before sprites are placed and sorted.
            .add_systems(Update, stream::stream_chunks.in_set(GameSet::Present).after(crate::camera::follow).before(place_on_screen))
            .add_systems(Update, (fade_occluding_buildings, blink_beacons, announce_district).in_set(GameSet::Present));
    }
}

/// Models face +y in their sheets; facing south keeps them aligned with the street grid.
pub const FACING_SOUTH: f32 = -std::f32::consts::FRAC_PI_2;

/// Something the city bakes into one static stack.
#[derive(Clone, Debug)]
pub enum Piece {
    Building(BuildingSpot),
    Landmark(Landmark),
}

impl Piece {
    /// Every building and landmark of the city, Vera's shop included.
    pub fn all(layout: &CityLayout) -> Vec<Piece> {
        let mut pieces: Vec<Piece> = layout.buildings.iter().cloned().map(Piece::Building).collect();
        // Vera's shop.
        pieces.push(Piece::Building(BuildingSpot {
            rect: layout.garage_rect,
            floors: 4,
            seed: 7,
            district: District::LanternMile,
            kind: BuildingKind::Block,
        }));
        pieces.extend(layout.landmarks.iter().cloned().map(Piece::Landmark));
        pieces
    }

    /// The area its model covers; its middle is the stack's ground point.
    pub fn art_rect(&self) -> Rect {
        match self {
            Piece::Building(b) => b.rect,
            Piece::Landmark(l) => l.art_rect(),
        }
    }

    /// Its solid footprint.
    pub fn footprint(&self) -> Rect {
        match self {
            Piece::Building(b) => b.rect,
            Piece::Landmark(l) => l.rect,
        }
    }

    /// The model and the voxels of its blinking warning lights.
    pub fn model(&self) -> (crate::stacking::sheet::VoxelModel, Vec<[i32; 3]>) {
        let size = self.art_rect().size() * PPU;
        match self {
            Piece::Building(b) => {
                let mut rng = Rng::new(b.seed);
                let model = match b.kind {
                    BuildingKind::Block => models::building(size.x as usize, size.y as usize, b.floors, b.district, &mut rng),
                    BuildingKind::Containers => models::containers(size.x as usize, size.y as usize, b.floors, &mut rng),
                };
                (model, Vec::new())
            }
            Piece::Landmark(l) => models::landmark(l.kind, size.x as usize, size.y as usize, l.seed),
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
    city: Res<City>,
    mut banner: ResMut<DistrictBanner>,
    player: Single<&WorldPos, With<Player>>,
    panel: Single<(&mut Visibility, &mut BackgroundColor, &mut BorderColor), With<BannerPanel>>,
    mut texts: Query<(&BannerText, &mut Text, &mut TextColor)>,
) {
    if let Some(district) = banner.watch.update(city.plan().district_entered(player.0)) {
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

/// A stack standing at `pos`, mirrored in the wet street (or the water) around it.
pub fn mirrored(plan: &IslandPlan, sheet: &SliceSheet, heading: f32, pos: Vec2) -> StackImage {
    textures::wet_reflection(&rasterize_reflection(sheet, stack_params(heading)), projection::to_screen(pos), |p| textures::wetness(plan, p))
}

pub fn reflection(images: &mut Assets<Image>, mirror: &StackImage, pos: Vec2) -> impl Bundle + use<> {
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
        use crate::stacking::render::draw_static;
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
