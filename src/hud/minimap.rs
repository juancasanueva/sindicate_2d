//! A round minimap turned like the camera, with a GPS route along the roads.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::city::City;
use crate::city::island::IslandPlan;
use crate::city::layout::{BLOCK, ROAD_HALF, SIDEWALK, block_of, nearest_line};
use crate::jobs::Waypoint;
use crate::player::Player;
use crate::projection;
use crate::stacking::render::{Heading, WorldPos};
use crate::stacking::sheet::Rgba;
use crate::vehicle::PoliceDriver;

/// Minimap image side in pixels.
pub const SIZE: usize = 168;
/// World units per minimap pixel.
const SCALE: f32 = 3.4;
/// World units per base-map pixel.
const BASE_SCALE: f32 = 2.0;
const MARGIN: f32 = 120.0;
/// Display metres per world unit (a car is about 4.5 m long).
pub const METRES_PER_UNIT: f32 = 0.2;

const ROUTE: Rgba = [255, 184, 80, 255];

/// Something shown on the minimap as a colored dot: a contact, a job target.
#[derive(Component, Clone, Copy, Debug)]
pub struct MapMarker {
    pub color: Rgba,
    /// Dot radius in minimap pixels.
    pub size: i32,
    /// Kept on the rim when off the map, so it can always be found.
    pub rim: bool,
}

/// The minimap image the HUD shows.
#[derive(Resource)]
pub struct Minimap {
    pub image: Handle<Image>,
    base: BaseMap,
}

impl Minimap {
    /// The whole city drawn once (the full-screen map is made from it too).
    pub fn base(&self) -> &BaseMap {
        &self.base
    }
}

pub const WATER: Rgba = [22, 44, 78, 255];
const QUAY: Rgba = [50, 52, 62, 255];
pub const LANDMARK: Rgba = [64, 54, 78, 255];
/// A building's footprint.
pub const BUILDING: Rgba = [30, 33, 50, 255];
/// Open ground inside a block (parking, yards).
pub const LOT: Rgba = [24, 26, 38, 255];

/// The whole island drawn once, top-down and axis-aligned, with the sea all round.
pub struct BaseMap {
    /// World point of pixel (0, 0).
    origin: Vec2,
    w: usize,
    h: usize,
    px: Vec<Rgba>,
}

impl BaseMap {
    fn draw(city: &City) -> Self {
        let plan = city.plan();
        let size = plan.world_size();
        let origin = Vec2::splat(-MARGIN);
        let w = ((size.x + 2.0 * MARGIN) / BASE_SCALE) as usize;
        let h = ((size.y + 2.0 * MARGIN) / BASE_SCALE) as usize;
        // The ground from the plan, a row per task.
        let rows = crate::util::par::par_map((0..h).collect(), |y| {
            (0..w)
                .map(|x| {
                    let p = origin + Vec2::new(x as f32, y as f32) * BASE_SCALE;
                    let curb = |c: f32| (c - nearest_line(c) as f32 * BLOCK).abs() <= ROAD_HALF + SIDEWALK;
                    if plan.shows_water(p) {
                        WATER
                    } else if plan.on_road(p) {
                        [58, 62, 80, 255]
                    } else if !plan.is_land(block_of(p)) {
                        QUAY
                    } else if curb(p.x) || curb(p.y) {
                        [40, 42, 56, 255]
                    } else {
                        LOT
                    }
                })
                .collect::<Vec<Rgba>>()
        });
        let mut px: Vec<Rgba> = rows.into_iter().flatten().collect();
        // Then the buildings and landmarks over it, rect by rect.
        let mut fill = |r: Rect, color: Rgba| {
            let x0 = ((r.min.x - origin.x) / BASE_SCALE).ceil().max(0.0) as usize;
            let x1 = (((r.max.x - origin.x) / BASE_SCALE).floor() as usize).min(w - 1);
            let y0 = ((r.min.y - origin.y) / BASE_SCALE).ceil().max(0.0) as usize;
            let y1 = (((r.max.y - origin.y) / BASE_SCALE).floor() as usize).min(h - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    px[y * w + x] = color;
                }
            }
        };
        for b in &city.0.buildings {
            fill(b.rect, BUILDING);
        }
        for l in &city.0.landmarks {
            fill(l.rect, LANDMARK);
        }
        Self { origin, w, h, px }
    }

    /// The world area it covers.
    pub fn bounds(&self) -> Rect {
        Rect::from_corners(self.origin, self.origin + Vec2::new(self.w as f32, self.h as f32) * BASE_SCALE)
    }

    /// Width and height in pixels.
    pub fn size(&self) -> UVec2 {
        UVec2::new(self.w as u32, self.h as u32)
    }

    /// The map as RGBA bytes, north row first (image order), every pixel
    /// passed through `paint` with the world point at its center.
    pub fn north_up_rgba(&self, paint: impl Fn(Vec2, Rgba) -> Rgba) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.w * self.h * 4);
        for y in (0..self.h).rev() {
            for x in 0..self.w {
                let world = self.origin + (Vec2::new(x as f32, y as f32) + 0.5) * BASE_SCALE;
                out.extend_from_slice(&paint(world, self.px[y * self.w + x]));
            }
        }
        out
    }

    pub fn sample(&self, world: Vec2) -> Rgba {
        let p = (world - self.origin) / BASE_SCALE;
        let (x, y) = (p.x.floor() as isize, p.y.floor() as isize);
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return [14, 15, 24, 255];
        }
        self.px[y as usize * self.w + x as usize]
    }
}

pub fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, city: Res<City>) {
    let image = Image::new(
        Extent3d { width: SIZE as u32, height: SIZE as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        vec![0; SIZE * SIZE * 4],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    // Drawn from the layout alone (no baked sprites). It grows with the city's
    // area times its building count: fine here, to be tiled for a bigger map.
    let start = std::time::Instant::now();
    let base = BaseMap::draw(&city);
    info!("minimap: base map {}x{} drawn in {:.0} ms", base.w, base.h, start.elapsed().as_secs_f32() * 1000.0);
    commands.insert_resource(Minimap { image: images.add(image), base });
}

/// A drive along the island's roads from `from` to `to`: onto the road, the
/// shortest way over the crossings (bridges included, never over the water),
/// then off the road to the target.
pub fn gps_route(plan: &IslandPlan, from: Vec2, to: Vec2) -> Vec<Vec2> {
    let mut route = plan.route(from, to);
    route.dedup_by(|a, b| a.distance(*b) < 0.5);
    route
}

pub fn route_length(route: &[Vec2]) -> f32 {
    route.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// World point under a minimap pixel (the map turns with the camera).
fn pixel_to_world(center: Vec2, x: f32, y: f32) -> Vec2 {
    let c = SIZE as f32 / 2.0;
    center + projection::from_camera(Vec2::new(x - c, c - y) * SCALE)
}

/// Minimap pixel of a world point, as floats.
fn world_to_pixel(center: Vec2, world: Vec2) -> Vec2 {
    let c = SIZE as f32 / 2.0;
    let cam = projection::to_camera(world - center) / SCALE;
    Vec2::new(c + cam.x, c - cam.y)
}

#[allow(clippy::too_many_arguments)]
pub fn redraw(
    time: Res<Time>,
    city: Res<City>,
    minimap: Res<Minimap>,
    waypoint: Res<Waypoint>,
    mut images: ResMut<Assets<Image>>,
    player: Single<(&WorldPos, &Heading), With<Player>>,
    police: Query<&WorldPos, With<PoliceDriver>>,
    markers: Query<(&WorldPos, &MapMarker, Option<&Visibility>)>,
) {
    let (pos, heading) = player.into_inner();
    let Some(mut image) = images.get_mut(&minimap.image) else { return };
    let Some(data) = image.data.as_mut() else { return };
    let center = pos.0;
    let radius = SIZE as f32 / 2.0 - 1.0;
    let mut px = vec![[0u8; 4]; SIZE * SIZE];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(Vec2::splat(SIZE as f32 / 2.0));
            if d <= radius {
                px[y * SIZE + x] = minimap.base.sample(pixel_to_world(center, x as f32 + 0.5, y as f32 + 0.5));
            }
        }
    }
    let mut dot = |p: Vec2, half: i32, color: Rgba| {
        for dy in -half..=half {
            for dx in -half..=half {
                let (x, y) = (p.x as i32 + dx, p.y as i32 + dy);
                let inside = Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(Vec2::splat(SIZE as f32 / 2.0)) <= radius;
                if inside && (0..SIZE as i32).contains(&x) && (0..SIZE as i32).contains(&y) {
                    px[y as usize * SIZE + x as usize] = color;
                }
            }
        }
    };

    if let Some(target) = waypoint.0 {
        let route = gps_route(city.plan(), center, target);
        for leg in route.windows(2) {
            let (a, b) = (world_to_pixel(center, leg[0]), world_to_pixel(center, leg[1]));
            let steps = a.distance(b).ceil().max(1.0) as usize;
            for i in 0..=steps {
                dot(a.lerp(b, i as f32 / steps as f32), 0, ROUTE);
            }
        }
        // The target sits on the rim when it is off the map.
        let mut t = world_to_pixel(center, target) - Vec2::splat(SIZE as f32 / 2.0);
        t = t.clamp_length_max(radius - 5.0);
        dot(t + Vec2::splat(SIZE as f32 / 2.0), 2, [255, 210, 120, 255]);
    }
    for (at, marker, visibility) in &markers {
        if visibility == Some(&Visibility::Hidden) {
            continue;
        }
        let mut p = world_to_pixel(center, at.0) - Vec2::splat(SIZE as f32 / 2.0);
        if p.length() > radius - 3.0 {
            if !marker.rim {
                continue;
            }
            p = p.clamp_length_max(radius - 4.0);
        }
        let p = p + Vec2::splat(SIZE as f32 / 2.0);
        dot(p, marker.size + 1, [10, 10, 22, 255]);
        dot(p, marker.size, marker.color);
    }
    let blink = ((time.elapsed_secs() * 4.0) as u32).is_multiple_of(2);
    for cop in &police {
        dot(world_to_pixel(center, cop.0), 1, if blink { [255, 60, 80, 255] } else { [80, 140, 255, 255] });
    }
    // The player: a small arrow pointing along their heading.
    let facing = projection::to_camera(Vec2::from_angle(heading.0));
    let facing = Vec2::new(facing.x, -facing.y);
    let c = Vec2::splat(SIZE as f32 / 2.0);
    for i in 0..6 {
        let along = c + facing * (3.0 - i as f32);
        let half = (i as f32 * 0.5) as i32;
        for k in -half..=half {
            dot(along + facing.perp() * k as f32, 0, [240, 240, 255, 255]);
        }
    }
    for (chunk, color) in data.as_chunks_mut::<4>().0.iter_mut().zip(px) {
        chunk.copy_from_slice(&color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_runs_along_roads_from_start_to_target() {
        let city = crate::city::test_city();
        let plan = city.plan();
        let (from, to) = (city.0.garage_drop, city.contacts().teo);
        let route = gps_route(plan, from, to);
        assert_eq!(route.first(), Some(&from));
        assert_eq!(route.last(), Some(&to));
        // Between the first and last leg: crossing to crossing, each leg a road that exists.
        let middle = &route[1..route.len() - 1];
        assert!(middle.len() >= 2, "{route:?}");
        for leg in middle.windows(2) {
            let (a, b) = ((leg[0] / BLOCK).round().as_ivec2(), (leg[1] / BLOCK).round().as_ivec2());
            let dir = crate::city::layout::Dir::ALL.into_iter().find(|d| d.vec().as_ivec2() == b - a).expect("a step to the next crossing");
            assert!(plan.road(a, dir).is_some(), "no road {a} -> {b}");
        }
        assert!(route_length(&route) >= from.distance(to));
    }

    #[test]
    fn a_target_on_the_same_road_is_a_short_route() {
        let city = crate::city::test_city();
        let from = city.0.garage_drop;
        let to = from + Vec2::new(40.0, 0.0);
        assert!((route_length(&gps_route(city.plan(), from, to)) - 40.0).abs() < 1e-3);
    }

    #[test]
    fn the_base_map_shows_the_island_its_water_quays_and_landmarks() {
        use crate::city::layout::Dir;
        let city = crate::city::test_city();
        let map = BaseMap::draw(&city);
        for toward in Dir::ALL {
            let edge = city.plan().quay_edges(toward)[0];
            assert_eq!(map.sample(edge + toward.vec() * 60.0), WATER, "{toward:?}");
            assert_eq!(map.sample(edge - toward.vec() * 8.0), QUAY, "{toward:?}");
        }
        assert_eq!(map.sample(Vec2::new(-60.0, -60.0)), WATER, "the sea past the map's edge");
        for landmark in &city.0.landmarks {
            assert_eq!(map.sample(landmark.rect.center()), LANDMARK, "{:?}", landmark.kind);
        }
        let building = &city.0.buildings[0];
        assert_eq!(map.sample(building.rect.center()), BUILDING);
        assert_ne!(map.sample(city.0.garage_drop), WATER, "a road");
    }

    #[test]
    fn the_north_up_copy_puts_the_north_shore_at_the_top() {
        let city = crate::city::test_city();
        let map = BaseMap::draw(&city);
        let size = map.size();
        let rgba = map.north_up_rgba(|_, c| c);
        assert_eq!(rgba.len(), (size.x * size.y * 4) as usize);
        let pixel = |x: u32, y: u32| -> Rgba { rgba[((y * size.x + x) * 4) as usize..][..4].try_into().unwrap() };
        // A point in the water off a north quay: its row counted from the north edge.
        let north = city.plan().quay_edges(crate::city::layout::Dir::North).into_iter().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        let world = north + Vec2::new(0.0, 60.0);
        let bounds = map.bounds();
        let (x, y) = (((world.x - bounds.min.x) / BASE_SCALE) as u32, ((bounds.max.y - world.y) / BASE_SCALE) as u32);
        assert_eq!(pixel(x, y), WATER);
        assert!(y < size.y / 2, "the north shore is in the north half");
        assert_eq!(map.sample(world), WATER);
    }

    #[test]
    fn pixels_and_world_round_trip() {
        let center = Vec2::new(400.0, 500.0);
        for (x, y) in [(0.0, 0.0), (40.0, 120.0), (167.0, 3.0)] {
            let p = world_to_pixel(center, pixel_to_world(center, x, y));
            assert!(p.distance(Vec2::new(x, y)) < 1e-3);
        }
        // Up on the map is up on the screen.
        let up = pixel_to_world(center, SIZE as f32 / 2.0, 0.0) - center;
        assert!(projection::to_screen_exact(up).y > 0.0 && projection::to_screen_exact(up).x.abs() < 1e-2);
    }
}
