//! The full-screen city map: M opens and closes it, Esc closes it. North is
//! up (the streets run straight, unlike the turned camera). The game keeps
//! running underneath, so police dots move while you read it.
//!
//! The picture is the minimap's base map (roads, blocks, the quays, the sea,
//! landmarks) with each district tinted, shrunk to half size and drawn tile
//! by tile on a background thread at startup; names, contacts, caches,
//! police, the job target, the GPS route and the player are UI nodes over it.

use std::f32::consts::FRAC_PI_2;

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures::check_ready};

use super::minimap::{BUILDING, LANDMARK, LOT, MapMarker, MapPainter, Minimap, gps_route};
use crate::city::City;
use crate::city::island::IslandPlan;
use crate::city::layout::{BLOCK, District, LandmarkKind};
use crate::combat::weapons::{Cache, Weapon};
use crate::game::GameSet;
use crate::jobs::Waypoint;
use crate::player::Player;
use crate::stacking::render::{Heading, WorldPos};
use crate::stacking::sheet::Rgba;
use crate::story::Contact;
use crate::vehicle::PoliceDriver;

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CityMap>()
            .add_systems(Startup, setup.after(super::minimap::setup))
            .add_systems(Update, toggle.in_set(GameSet::Input))
            .add_systems(Update, (show_picture, redraw).chain().in_set(GameSet::Present));
    }
}

/// Whether the full-screen map is up.
#[derive(Resource, Default, Debug)]
pub struct CityMap {
    pub open: bool,
}

impl CityMap {
    /// M toggles the map; Esc only closes it.
    pub fn press(&mut self, m: bool, escape: bool) {
        if m {
            self.open = !self.open;
        } else if escape {
            self.open = false;
        }
    }
}

#[derive(Component)]
struct MapRoot;

/// Holds the nodes redrawn every frame while the map is open.
#[derive(Component)]
struct MapOverlay;

/// The player's arrow image, and the map picture (being drawn until `pending` is taken).
#[derive(Resource)]
struct MapArt {
    arrow: Handle<Image>,
    picture: Handle<Image>,
    /// The world area the picture covers.
    bounds: Rect,
    pending: Option<Task<Image>>,
}

const ROUTE: Color = Color::srgb(1.0, 0.72, 0.31);
const TARGET: [u8; 3] = [255, 210, 120];
const ROCKETS: [u8; 3] = [255, 140, 50];
const GRENADES: [u8; 3] = [110, 230, 100];
const POLICE_RED: [u8; 3] = [255, 60, 80];
const POLICE_BLUE: [u8; 3] = [80, 140, 255];
/// Landmarks stand out more on the big map than on the minimap.
const LANDMARK_FILL: Rgba = [118, 90, 160, 255];
const LANDMARK_TEXT: Color = Color::srgb(0.78, 0.68, 0.95);
const PANEL: Color = Color::srgba(0.05, 0.06, 0.11, 0.92);
const EDGE: Color = Color::srgba(1.0, 0.72, 0.32, 0.55);
const AMBER: Color = Color::srgb(1.0, 0.72, 0.32);
const DIM: Color = Color::srgba(0.7, 0.75, 0.85, 0.7);
const INK: Color = Color::srgb(0.04, 0.04, 0.09);

fn rgb(c: [u8; 3]) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

/// The tint each district's blocks get on the map.
pub fn district_tint(district: District) -> [u8; 3] {
    match district {
        District::Glasshill => [80, 130, 220],
        District::KettleRow => [190, 100, 64],
        District::LanternMile => [214, 90, 180],
        District::Cutwater => [70, 160, 150],
        District::Saltgarden => [120, 180, 80],
    }
}

fn blend(base: Rgba, tint: [u8; 3], k: f32) -> Rgba {
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8;
    [mix(base[0], tint[0]), mix(base[1], tint[1]), mix(base[2], tint[2]), base[3]]
}

/// Where a district's name goes: the center of its block nearest the middle
/// of all its blocks (so an L-shaped district gets its label on itself).
pub fn district_label_spots(plan: &IslandPlan) -> Vec<(District, Vec2)> {
    District::ALL
        .iter()
        .map(|&district| {
            let centers: Vec<Vec2> = plan
                .land_blocks()
                .filter(|&b| plan.quarter(b) == Some(district))
                .map(|b| (b.as_vec2() + 0.5) * BLOCK)
                .collect();
            let mean = centers.iter().sum::<Vec2>() / centers.len() as f32;
            let spot = centers.iter().copied().min_by(|a, b| a.distance(mean).total_cmp(&b.distance(mean))).unwrap_or(mean);
            (district, spot)
        })
        .collect()
}

/// A world point as (left, top) percentages of the map picture covering `bounds`.
pub fn map_percent(bounds: Rect, world: Vec2) -> Vec2 {
    Vec2::new((world.x - bounds.min.x) / bounds.width() * 100.0, (bounds.max.y - world.y) / bounds.height() * 100.0)
}

/// Clockwise turn of an up-pointing arrow so it points along `heading`
/// (radians from east, counter-clockwise) on a north-up map.
pub fn arrow_turn(heading: f32) -> f32 {
    FRAC_PI_2 - heading
}

/// A 15 px arrow pointing up: white with a dark outline.
fn arrow_image() -> Image {
    const N: usize = 15;
    let inside = |x: i32, y: i32| {
        let dx = (x - 7).abs();
        (1..=13).contains(&y) && dx <= (y - 1) / 2 && !(y >= 10 && dx <= y - 10)
    };
    let mut data = vec![0u8; N * N * 4];
    for y in 0..N as i32 {
        for x in 0..N as i32 {
            let near = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| inside(x + dx, y + dy));
            let color = if inside(x, y) { [245, 245, 255, 255] } else if near { [10, 10, 22, 255] } else { [0, 0, 0, 0] };
            data[(y as usize * N + x as usize) * 4..][..4].copy_from_slice(&color);
        }
    }
    Image::new(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

fn at(p: Vec2) -> Node {
    Node { position_type: PositionType::Absolute, left: percent(p.x), top: percent(p.y), ..default() }
}

/// A round dot of `size` px centered on `p` (map percentages).
fn dot(p: Vec2, size: f32, color: Color) -> impl Bundle {
    mark(p, size, color, true)
}

/// A dot or a small square of `size` px centered on `p` (map percentages).
fn mark(p: Vec2, size: f32, color: Color, round: bool) -> impl Bundle {
    (
        Node {
            width: px(size),
            height: px(size),
            margin: UiRect { left: px(-size / 2.0), top: px(-size / 2.0), ..default() },
            border: UiRect::all(px(1)),
            border_radius: if round { BorderRadius::MAX } else { BorderRadius::all(px(1)) },
            ..at(p)
        },
        BackgroundColor(color),
        BorderColor::all(INK),
    )
}

/// Text centered on `p` (map percentages), `dy` px lower.
fn tag(p: Vec2, dy: f32, text: &str, size: f32, color: Color) -> impl Bundle {
    (
        Node {
            width: px(0),
            height: px(0),
            margin: UiRect::top(px(dy)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..at(p)
        },
        children![(
            Text::new(text),
            TextFont { font_size: FontSize::Px(size), ..default() },
            TextColor(color),
            TextLayout::default().with_no_wrap(),
            TextShadow { offset: Vec2::splat(1.5), color: Color::srgba(0.0, 0.0, 0.0, 0.9) },
            Node { flex_shrink: 0.0, ..default() },
        )],
    )
}

fn legend_row(swatch: impl Bundle, text: &str) -> impl Bundle {
    (
        Node { column_gap: px(8), align_items: AlignItems::Center, ..default() },
        children![
            (Node { width: px(14), justify_content: JustifyContent::Center, ..default() }, children![swatch]),
            (Text::new(text), TextFont { font_size: FontSize::Px(13.0), ..default() }, TextColor(Color::srgb(0.8, 0.84, 0.92))),
        ],
    )
}

fn swatch(size: f32, color: Color, round: bool) -> impl Bundle {
    (
        Node {
            width: px(size),
            height: px(size),
            border: UiRect::all(px(1)),
            border_radius: if round { BorderRadius::MAX } else { BorderRadius::all(px(2)) },
            ..default()
        },
        BackgroundColor(color),
        BorderColor::all(INK),
    )
}

/// The map picture: the base map with each district's blocks tinted, shrunk.
fn draw_picture(painter: &MapPainter, plan: &IslandPlan) -> Image {
    let (size, rgba) = painter.shrunk_rgba(plan, |world, color| match color {
        c if c == BUILDING => blend(c, district_tint(plan.quarter_at(world)), 0.35),
        c if c == LOT => blend(c, district_tint(plan.quarter_at(world)), 0.18),
        c if c == LANDMARK => LANDMARK_FILL,
        c => c,
    });
    let mut picture = Image::new(
        Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    // Shown smaller than it is: smooth sampling keeps thin streets from flickering.
    picture.sampler = ImageSampler::linear();
    picture
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, minimap: Res<Minimap>, city: Res<City>) {
    let painter = minimap.painter().clone();
    let bounds = painter.shrunk_bounds();
    let size = painter.size() / super::minimap::FULL_SHRINK as u32;
    // Drawn off the main thread; it is in place long before anyone opens the map
    // (and waited for if not).
    let picture = images.reserve_handle();
    let plan = city.plan().clone();
    let pending = AsyncComputeTaskPool::get().spawn(async move {
        let start = std::time::Instant::now();
        let image = draw_picture(&painter, &plan);
        info!("map: picture {}x{} drawn in {:.0} ms", image.width(), image.height(), start.elapsed().as_secs_f32() * 1000.0);
        image
    });
    let arrow = images.add(arrow_image());
    commands.insert_resource(MapArt { arrow: arrow.clone(), picture: picture.clone(), bounds, pending: Some(pending) });

    let landmarks: Vec<(&str, Vec2)> = [
        (LandmarkKind::Crane, "CRANES"),
        (LandmarkKind::RadioMast, "RADIO MAST"),
        (LandmarkKind::MarketHall, "MARKET HALL"),
        (LandmarkKind::WaterTower, "WATER TOWER"),
    ]
    .iter()
    .filter_map(|&(kind, name)| {
        let spots: Vec<Vec2> = city.0.landmarks.iter().filter(|l| l.kind == kind).map(|l| l.rect.center()).collect();
        (!spots.is_empty()).then(|| (name, spots.iter().sum::<Vec2>() / spots.len() as f32))
    })
    .collect();

    let root = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        column_gap: px(18),
        ..default()
    };
    commands
        .spawn((root, BackgroundColor(Color::srgba(0.015, 0.02, 0.04, 1.0)), GlobalZIndex(20), Visibility::Hidden, MapRoot))
        .with_children(|root| {
            root.spawn((
                ImageNode::new(picture),
                Node { height: vh(94), aspect_ratio: Some(size.x as f32 / size.y as f32), border: UiRect::all(px(2)), ..default() },
                BorderColor::all(EDGE),
            ))
            .with_children(|frame| {
                for (district, spot) in district_label_spots(city.plan()) {
                    let [r, g, b] = district_tint(district);
                    let light = Color::srgb_u8(r.saturating_add(60), g.saturating_add(60), b.saturating_add(60));
                    frame.spawn(tag(map_percent(bounds, spot), 0.0, district.name(), 22.0, light));
                }
                // Just above the landmark, so it stays visible.
                for (name, spot) in landmarks {
                    frame.spawn(tag(map_percent(bounds, spot), -12.0, name, 11.0, LANDMARK_TEXT));
                }
                let harbour = city.plan().basin.world().center();
                frame.spawn(tag(map_percent(bounds, harbour), 0.0, "HARBOUR", 14.0, Color::srgb(0.55, 0.72, 0.95)));
                frame.spawn((Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() }, MapOverlay));
            });

            let legend = Node { flex_direction: FlexDirection::Column, row_gap: px(7), padding: UiRect::all(px(14)), border: UiRect::left(px(3)), border_radius: BorderRadius::all(px(6)), ..default() };
            root.spawn((legend, BackgroundColor(PANEL), BorderColor::all(EDGE))).with_children(|legend| {
                legend.spawn((Text::new("CITY MAP"), TextFont { font_size: FontSize::Px(22.0), ..default() }, TextColor(AMBER)));
                legend.spawn((Text::new("north is up"), TextFont { font_size: FontSize::Px(11.0), ..default() }, TextColor(DIM)));
                legend.spawn(Node { height: px(4), ..default() });
                legend.spawn(legend_row((ImageNode::new(arrow), Node { width: px(13), height: px(13), ..default() }), "You"));
                for contact in Contact::ALL {
                    legend.spawn(legend_row(swatch(10.0, rgb(contact.color()), true), contact.title()));
                }
                legend.spawn(legend_row(swatch(10.0, rgb(TARGET), true), "Job target"));
                legend.spawn(legend_row((Node { width: px(14), height: px(3), ..default() }, BackgroundColor(ROUTE)), "GPS route"));
                legend.spawn(legend_row(swatch(8.0, rgb(ROCKETS), false), "Rocket cache"));
                legend.spawn(legend_row(swatch(8.0, rgb(GRENADES), false), "Grenade cache"));
                legend.spawn(legend_row(swatch(7.0, rgb(POLICE_RED), true), "Police"));
                legend.spawn(legend_row(swatch(12.0, Color::srgb_u8(LANDMARK_FILL[0], LANDMARK_FILL[1], LANDMARK_FILL[2]), false), "Landmark"));
                legend.spawn(legend_row(swatch(12.0, Color::srgb_u8(22, 44, 78), false), "Water"));
                legend.spawn(Node { height: px(4), ..default() });
                for district in District::ALL {
                    legend.spawn(legend_row(swatch(12.0, rgb(district_tint(district)), false), district.name()));
                    legend.spawn((
                        Text::new(district.rules().tagline),
                        TextFont { font_size: FontSize::Px(10.0), ..default() },
                        TextColor(DIM),
                        Node { margin: UiRect { left: px(22), top: px(-6), ..default() }, ..default() },
                    ));
                }
                legend.spawn(Node { height: px(4), ..default() });
                legend.spawn((Text::new("M / Esc  close"), TextFont { font_size: FontSize::Px(12.0), ..default() }, TextColor(DIM)));
            });
        });
}

/// Puts the map picture in place once it is drawn; opening the map before
/// then waits for it.
fn show_picture(map: Res<CityMap>, mut art: ResMut<MapArt>, mut images: ResMut<Assets<Image>>) {
    let Some(task) = art.pending.as_mut() else { return };
    let image = match check_ready(task) {
        Some(image) => image,
        None if map.open => block_on(art.pending.take().expect("pending")),
        None => return,
    };
    art.pending = None;
    let id = art.picture.id();
    if let Err(e) = images.insert(id, image) {
        error!("map: picture not stored: {e}");
    }
}

/// A route leg drawn as a bar over the map picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// Left edge before turning, in percent of the picture's width.
    pub left: f32,
    /// The center line, in percent of the picture's height.
    pub top: f32,
    /// Length in percent of the picture's width.
    pub length: f32,
    /// Clockwise turn (radians) about the bar's middle.
    pub turn: f32,
}

/// The bar for a leg from `a` to `b` (map percentages) on a picture `aspect`
/// (width over height) wide: laid level through the leg's middle, as long
/// as the leg, then turned onto it, so legs at any slant run as they are.
pub fn leg_bar(a: Vec2, b: Vec2, aspect: f32) -> Bar {
    let mid = (a + b) / 2.0;
    // In units of the picture's width, on both axes.
    let run = Vec2::new(b.x - a.x, (b.y - a.y) / aspect);
    let length = run.length();
    Bar { left: mid.x - length / 2.0, top: mid.y, length, turn: run.y.atan2(run.x) }
}

/// M toggles the map, Esc closes it.
fn toggle(keys: Res<ButtonInput<KeyCode>>, mut map: ResMut<CityMap>, mut root: Single<&mut Visibility, With<MapRoot>>) {
    map.press(keys.just_pressed(KeyCode::KeyM), keys.just_pressed(KeyCode::Escape));
    let shown = if map.open { Visibility::Inherited } else { Visibility::Hidden };
    if **root != shown {
        **root = shown;
    }
}

#[allow(clippy::too_many_arguments)]
fn redraw(
    mut commands: Commands,
    time: Res<Time>,
    (map, city): (Res<CityMap>, Res<City>),
    art: Res<MapArt>,
    waypoint: Res<Waypoint>,
    overlay: Single<Entity, With<MapOverlay>>,
    player: Single<(&WorldPos, &Heading), With<Player>>,
    police: Query<&WorldPos, With<PoliceDriver>>,
    markers: Query<(&WorldPos, &MapMarker, Option<&Visibility>), Without<Contact>>,
    contacts: Query<(&WorldPos, &Contact)>,
    caches: Query<(&WorldPos, &Cache)>,
) {
    if !map.open {
        return;
    }
    let bounds = art.bounds;
    let aspect = bounds.width() / bounds.height();
    let p = |world: Vec2| map_percent(bounds, world);
    let (pos, heading) = player.into_inner();
    let blink = ((time.elapsed_secs() * 4.0) as u32).is_multiple_of(2);
    let mut overlay = commands.entity(*overlay);
    overlay.despawn_related::<Children>();
    overlay.with_children(|o| {
        if let Some(target) = waypoint.0 {
            let route = gps_route(city.plan(), pos.0, target);
            // Each leg as it runs: along a street, or slanted off the road to a target.
            for leg in route.windows(2) {
                let bar = leg_bar(p(leg[0]), p(leg[1]), aspect);
                o.spawn((
                    Node { width: percent(bar.length), height: px(3), margin: UiRect::top(px(-1.5)), ..at(Vec2::new(bar.left, bar.top)) },
                    UiTransform { rotation: Rot2::radians(bar.turn), ..default() },
                    BackgroundColor(ROUTE),
                ));
            }
            for &corner in &route[1..route.len().saturating_sub(1)] {
                o.spawn((Node { width: px(3), height: px(3), margin: UiRect { left: px(-1.5), top: px(-1.5), ..default() }, ..at(p(corner)) }, BackgroundColor(ROUTE)));
            }
            o.spawn(dot(p(target), 12.0, rgb(TARGET)));
        }
        for (at, cache) in &caches {
            let color = rgb(if cache.weapon == Weapon::Rocket { ROCKETS } else { GRENADES });
            o.spawn(mark(p(at.0), 8.0, if cache.stocked() { color } else { color.with_alpha(0.3) }, false));
        }
        for (at, marker, visibility) in &markers {
            if visibility != Some(&Visibility::Hidden) {
                let [r, g, b, _] = marker.color;
                o.spawn(dot(p(at.0), 6.0 + 2.0 * marker.size as f32, rgb([r, g, b])));
            }
        }
        for (at, contact) in &contacts {
            o.spawn(dot(p(at.0), 11.0, rgb(contact.color())));
            o.spawn(tag(p(at.0), 14.0, contact.title(), 13.0, rgb(contact.color())));
        }
        for cop in &police {
            o.spawn(dot(p(cop.0), 7.0, rgb(if blink { POLICE_RED } else { POLICE_BLUE })));
        }
        o.spawn((
            ImageNode::new(art.arrow.clone()),
            Node { width: px(17), height: px(17), margin: UiRect { left: px(-8.5), top: px(-8.5), ..default() }, ..at(p(pos.0)) },
            UiTransform { rotation: Rot2::radians(arrow_turn(heading.0)), ..default() },
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::layout::block_of;

    #[test]
    fn m_toggles_and_escape_only_closes() {
        let mut map = CityMap::default();
        map.press(true, false);
        assert!(map.open);
        map.press(false, false);
        assert!(map.open, "nothing pressed: stays open");
        map.press(true, false);
        assert!(!map.open);
        map.press(false, true);
        assert!(!map.open, "Esc never opens it");
        map.press(true, false);
        map.press(false, true);
        assert!(!map.open);
    }

    #[test]
    fn every_district_label_sits_on_its_own_district() {
        let plan = &crate::city::test_island().plan;
        let spots = district_label_spots(plan);
        assert_eq!(spots.len(), District::ALL.len());
        for (district, spot) in spots {
            assert_eq!(plan.quarter(block_of(spot)), Some(district), "{district:?} label at {spot}");
        }
    }

    #[test]
    fn map_percentages_put_north_at_the_top() {
        let bounds = Rect::new(-100.0, -300.0, 1700.0, 1700.0);
        assert_eq!(map_percent(bounds, Vec2::new(-100.0, 1700.0)), Vec2::ZERO);
        assert_eq!(map_percent(bounds, Vec2::new(1700.0, -300.0)), Vec2::splat(100.0));
        let south = map_percent(bounds, Vec2::new(800.0, -50.0));
        let north = map_percent(bounds, Vec2::new(800.0, 1600.0));
        assert!(south.y > north.y, "the south is below the north");
    }

    #[test]
    fn the_arrow_turns_clockwise_from_north() {
        assert!(arrow_turn(FRAC_PI_2).abs() < 1e-6, "facing north: no turn");
        assert!((arrow_turn(0.0) - FRAC_PI_2).abs() < 1e-6, "east: a quarter turn clockwise");
        assert!((arrow_turn(std::f32::consts::PI) + FRAC_PI_2).abs() < 1e-6, "west: a quarter turn back");
    }

    /// The two ends of a bar, back in map percentages, on a picture `aspect` wide.
    fn bar_ends(bar: Bar, aspect: f32) -> [Vec2; 2] {
        // In pixels of a picture 100 high.
        let (w, h) = (100.0 * aspect, 100.0);
        let center = Vec2::new((bar.left + bar.length / 2.0) / 100.0 * w, bar.top / 100.0 * h);
        let half = Vec2::from_angle(bar.turn) * bar.length / 100.0 * w / 2.0;
        [center - half, center + half].map(|e| Vec2::new(e.x / w * 100.0, e.y / h * 100.0))
    }

    #[test]
    fn gps_legs_run_from_end_to_end_at_any_slant() {
        let aspect = 3200.0 / 2672.0;
        let legs = [
            (Vec2::new(10.0, 20.0), Vec2::new(60.0, 20.0)),
            (Vec2::new(60.0, 20.0), Vec2::new(10.0, 20.0)),
            (Vec2::new(30.0, 70.0), Vec2::new(30.0, 15.0)),
            (Vec2::new(30.0, 40.0), Vec2::new(36.0, 45.0)),
            (Vec2::new(80.0, 10.0), Vec2::new(71.0, 13.0)),
        ];
        for (a, b) in legs {
            let bar = leg_bar(a, b, aspect);
            let [s, e] = bar_ends(bar, aspect);
            assert!(s.distance(a) < 1e-3 && e.distance(b) < 1e-3, "{a} -> {b}: drawn {s} -> {e}");
        }
        // A street east-west lies level; north-south stands upright; neither is stretched.
        let level = leg_bar(Vec2::new(10.0, 20.0), Vec2::new(60.0, 20.0), aspect);
        assert!(level.turn.abs() < 1e-6 && (level.length - 50.0).abs() < 1e-4 && (level.left - 10.0).abs() < 1e-4);
        let up = leg_bar(Vec2::new(30.0, 70.0), Vec2::new(30.0, 15.0), aspect);
        assert!((up.turn + FRAC_PI_2).abs() < 1e-5 && (up.length - 55.0 / aspect).abs() < 1e-4);
        // A diagonal leg in the world stays diagonal on the map (not forced level or upright).
        let bounds = Rect::new(-120.0, -120.0, 6280.0, 5224.0);
        let slant = leg_bar(map_percent(bounds, Vec2::new(1000.0, 1000.0)), map_percent(bounds, Vec2::new(1060.0, 1080.0)), bounds.width() / bounds.height());
        let world_turn = -(80.0f32).atan2(60.0);
        assert!((slant.turn - world_turn).abs() < 1e-4, "{} vs {world_turn}", slant.turn);
    }

    #[test]
    fn district_tints_differ_and_keep_alpha() {
        let tints: Vec<_> = District::ALL.iter().map(|&d| district_tint(d)).collect();
        for (i, a) in tints.iter().enumerate() {
            assert!(tints[i + 1..].iter().all(|b| b != a));
        }
        assert_eq!(blend(BUILDING, [255, 0, 0], 0.5)[3], 255);
        assert_eq!(blend(BUILDING, [255, 0, 0], 0.0), BUILDING);
    }
}
