//! A round minimap turned like the camera, with a GPS route along the roads.

use bevy::asset::RenderAssetUsages;
use bevy::platform::collections::HashMap;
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
/// Side of a base-map tile in pixels (256 world units).
pub const TILE: usize = 128;
/// Tiles the minimap keeps past the ones its view needs; further ones are freed.
const TILE_KEEP: i32 = 2;
/// Display metres per world unit (a car is about 4.5 m long).
pub const METRES_PER_UNIT: f32 = 0.2;

const ROUTE: Rgba = [255, 184, 80, 255];
/// Past the edge of the map.
const OUTSIDE: Rgba = [14, 15, 24, 255];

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
    /// How the island is drawn from above (the full-screen map is made with it too).
    pub fn painter(&self) -> &MapPainter {
        &self.base.painter
    }
}

pub const WATER: Rgba = [22, 44, 78, 255];
const QUAY: Rgba = [50, 52, 62, 255];
pub const LANDMARK: Rgba = [64, 54, 78, 255];
/// A building's footprint.
pub const BUILDING: Rgba = [30, 33, 50, 255];
/// Open ground inside a block (parking, yards).
pub const LOT: Rgba = [24, 26, 38, 255];

/// The island top-down and axis-aligned, with the sea all round, as a
/// picture of `BASE_SCALE` world units a pixel that is never held whole:
/// any pixel or any `TILE`-square tile of it is drawn on demand from the
/// plan and the building and landmark footprints. Pixel (0, 0) is the
/// south-west corner; rows run north.
#[derive(Clone)]
pub struct MapPainter {
    /// World point of pixel (0, 0).
    origin: Vec2,
    w: usize,
    h: usize,
    /// Building, then landmark footprints in pixels (first and last column
    /// and row covered, inclusive) with their colors, in drawing order.
    footprints: Vec<(IVec2, IVec2, Rgba)>,
    /// Tiles across and up.
    tiles: IVec2,
    /// For each tile (row by row from the south), the footprints that touch it, in drawing order.
    by_tile: Vec<Vec<u32>>,
}

impl MapPainter {
    pub fn new(city: &City) -> Self {
        let size = city.plan().world_size();
        let origin = Vec2::splat(-MARGIN);
        let w = ((size.x + 2.0 * MARGIN) / BASE_SCALE) as usize;
        let h = ((size.y + 2.0 * MARGIN) / BASE_SCALE) as usize;
        let tiles = IVec2::new(w.div_ceil(TILE) as i32, h.div_ceil(TILE) as i32);
        let rects = city.0.buildings.iter().map(|b| (b.rect, BUILDING)).chain(city.0.landmarks.iter().map(|l| (l.rect, LANDMARK)));
        let footprints: Vec<(IVec2, IVec2, Rgba)> = rects
            .filter_map(|(r, color)| {
                // The pixels whose corner point lies in the rect.
                let lo = ((r.min - origin) / BASE_SCALE).ceil().max(Vec2::ZERO).as_ivec2();
                let hi = ((r.max - origin) / BASE_SCALE).floor().as_ivec2().min(IVec2::new(w as i32 - 1, h as i32 - 1));
                (lo.cmple(hi).all()).then_some((lo, hi, color))
            })
            .collect();
        let mut by_tile = vec![Vec::new(); (tiles.x * tiles.y) as usize];
        for (i, (lo, hi, _)) in footprints.iter().enumerate() {
            let (t0, t1) = (*lo / TILE as i32, *hi / TILE as i32);
            for ty in t0.y..=t1.y {
                for tx in t0.x..=t1.x {
                    by_tile[(ty * tiles.x + tx) as usize].push(i as u32);
                }
            }
        }
        Self { origin, w, h, footprints, tiles, by_tile }
    }

    /// The world area it covers.
    pub fn bounds(&self) -> Rect {
        Rect::from_corners(self.origin, self.origin + Vec2::new(self.w as f32, self.h as f32) * BASE_SCALE)
    }

    /// Width and height in pixels.
    pub fn size(&self) -> UVec2 {
        UVec2::new(self.w as u32, self.h as u32)
    }

    /// Tiles across and up.
    pub fn tiles(&self) -> IVec2 {
        self.tiles
    }

    /// The pixel a world point falls in (it may be off the map).
    fn pixel_of(&self, world: Vec2) -> IVec2 {
        ((world - self.origin) / BASE_SCALE).floor().as_ivec2()
    }

    fn on_map(&self, p: IVec2) -> bool {
        p.x >= 0 && p.y >= 0 && (p.x as usize) < self.w && (p.y as usize) < self.h
    }

    /// The ground at a world point, before any building: water, road, quay, curb or lot.
    fn ground(plan: &IslandPlan, p: Vec2) -> Rgba {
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
    }

    /// One pixel, worked out alone.
    fn pixel(&self, plan: &IslandPlan, p: IVec2) -> Rgba {
        if !self.on_map(p) {
            return OUTSIDE;
        }
        let tile = p / TILE as i32;
        let covering = self.by_tile[(tile.y * self.tiles.x + tile.x) as usize]
            .iter()
            .rev()
            .map(|&i| self.footprints[i as usize])
            .find(|(lo, hi, _)| p.cmpge(*lo).all() && p.cmple(*hi).all());
        covering.map_or_else(|| Self::ground(plan, self.origin + p.as_vec2() * BASE_SCALE), |(.., color)| color)
    }

    /// The color at a world point.
    pub fn sample(&self, plan: &IslandPlan, world: Vec2) -> Rgba {
        self.pixel(plan, self.pixel_of(world))
    }

    /// The `TILE` x `TILE` pixels of a tile, row by row from the south;
    /// pixels past the map's edge are `OUTSIDE`.
    pub fn tile(&self, plan: &IslandPlan, tile: IVec2) -> Vec<Rgba> {
        let corner = tile * TILE as i32;
        let mut px = vec![OUTSIDE; TILE * TILE];
        if tile.cmplt(IVec2::ZERO).any() || tile.cmpge(self.tiles).any() {
            return px;
        }
        for y in 0..TILE {
            for x in 0..TILE {
                let p = corner + IVec2::new(x as i32, y as i32);
                if self.on_map(p) {
                    px[y * TILE + x] = Self::ground(plan, self.origin + p.as_vec2() * BASE_SCALE);
                }
            }
        }
        // Then the buildings and landmarks over it, rect by rect.
        let last = corner + TILE as i32 - 1;
        for &i in &self.by_tile[(tile.y * self.tiles.x + tile.x) as usize] {
            let (lo, hi, color) = self.footprints[i as usize];
            let (lo, hi) = (lo.max(corner) - corner, hi.min(last) - corner);
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    px[y as usize * TILE + x as usize] = color;
                }
            }
        }
        px
    }

    /// The tiles under the square of `radius` world units round `center`, inside the map.
    pub fn tiles_around(&self, center: Vec2, radius: f32) -> Vec<IVec2> {
        let lo = (self.pixel_of(center - Vec2::splat(radius)) / TILE as i32).max(IVec2::ZERO);
        let hi = (self.pixel_of(center + Vec2::splat(radius)) / TILE as i32).min(self.tiles - 1);
        let mut out = Vec::new();
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                out.push(IVec2::new(x, y));
            }
        }
        out
    }

    /// The whole map shrunk `FULL_SHRINK` times (each pixel the mean of the
    /// square of pixels it stands for), as RGBA bytes north row first (image
    /// order), with its width and height. Every pixel is passed through `paint`
    /// with the world point at its center before shrinking. Drawn tile by tile:
    /// the full-size picture never exists.
    pub fn shrunk_rgba(&self, plan: &IslandPlan, paint: impl Fn(Vec2, Rgba) -> Rgba) -> (UVec2, Vec<u8>) {
        const K: usize = FULL_SHRINK;
        let (sw, sh) = (self.w / K, self.h / K);
        let mut out = vec![0u8; sw * sh * 4];
        let mut sums = vec![[0u32; 4]; (TILE / K) * (TILE / K)];
        for ty in 0..self.tiles.y {
            for tx in 0..self.tiles.x {
                let tile = IVec2::new(tx, ty);
                let px = self.tile(plan, tile);
                sums.fill([0; 4]);
                for y in 0..TILE {
                    for x in 0..TILE {
                        let p = tile * TILE as i32 + IVec2::new(x as i32, y as i32);
                        let world = self.origin + (p.as_vec2() + 0.5) * BASE_SCALE;
                        let color = paint(world, px[y * TILE + x]);
                        let sum = &mut sums[(y / K) * (TILE / K) + x / K];
                        for c in 0..4 {
                            sum[c] += color[c] as u32;
                        }
                    }
                }
                for sy in 0..TILE / K {
                    for sx in 0..TILE / K {
                        let (gx, gy) = (tx as usize * TILE / K + sx, ty as usize * TILE / K + sy);
                        if gx >= sw || gy >= sh {
                            continue;
                        }
                        let sum = sums[sy * (TILE / K) + sx];
                        let at = ((sh - 1 - gy) * sw + gx) * 4;
                        for c in 0..4 {
                            out[at + c] = ((sum[c] + (K * K / 2) as u32) / (K * K) as u32) as u8;
                        }
                    }
                }
            }
        }
        (UVec2::new(sw as u32, sh as u32), out)
    }

    /// The world area the shrunk picture covers.
    pub fn shrunk_bounds(&self) -> Rect {
        let size = Vec2::new((self.w / FULL_SHRINK) as f32, (self.h / FULL_SHRINK) as f32) * (FULL_SHRINK as f32 * BASE_SCALE);
        Rect::from_corners(self.origin, self.origin + size)
    }
}

/// How many times smaller than the base map the full-screen map's picture is.
pub const FULL_SHRINK: usize = 2;

/// The base-map tiles around the player, drawn when the minimap first needs
/// them and freed once it is well past them.
pub struct BaseMap {
    painter: MapPainter,
    tiles: HashMap<IVec2, Vec<Rgba>>,
}

impl BaseMap {
    fn new(painter: MapPainter) -> Self {
        Self { painter, tiles: HashMap::new() }
    }

    /// Draws the tiles the minimap shows round `center` (and frees the ones
    /// `TILE_KEEP` tiles past them); returns how many it drew.
    fn update(&mut self, plan: &IslandPlan, center: Vec2) -> usize {
        let reach = SIZE as f32 / 2.0 * SCALE;
        let needed = self.painter.tiles_around(center, reach);
        let keep = self.painter.tiles_around(center, reach + TILE_KEEP as f32 * TILE as f32 * BASE_SCALE);
        self.tiles.retain(|t, _| keep.contains(t));
        let mut drawn = 0;
        for tile in needed {
            if !self.tiles.contains_key(&tile) {
                self.tiles.insert(tile, self.painter.tile(plan, tile));
                drawn += 1;
            }
        }
        drawn
    }

    /// The color at a world point: from its tile when that is drawn, else worked out alone.
    fn sample(&self, plan: &IslandPlan, world: Vec2) -> Rgba {
        let p = self.painter.pixel_of(world);
        if !self.painter.on_map(p) {
            return OUTSIDE;
        }
        let tile = p / TILE as i32;
        match self.tiles.get(&tile) {
            Some(px) => {
                let at = p - tile * TILE as i32;
                px[at.y as usize * TILE + at.x as usize]
            }
            None => self.painter.pixel(plan, p),
        }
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
    // Only the footprints are sorted into tiles here; the tiles themselves
    // are drawn when the minimap first shows them.
    let start = std::time::Instant::now();
    let painter = MapPainter::new(&city);
    let (size, tiles) = (painter.size(), painter.tiles());
    info!("minimap: base map {}x{} in {}x{} tiles of {TILE} px, set up in {:.1} ms", size.x, size.y, tiles.x, tiles.y, start.elapsed().as_secs_f32() * 1000.0);
    commands.insert_resource(Minimap { image: images.add(image), base: BaseMap::new(painter) });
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
    mut minimap: ResMut<Minimap>,
    waypoint: Res<Waypoint>,
    mut images: ResMut<Assets<Image>>,
    player: Single<(&WorldPos, &Heading), With<Player>>,
    police: Query<&WorldPos, With<PoliceDriver>>,
    markers: Query<(&WorldPos, &MapMarker, Option<&Visibility>)>,
) {
    let (pos, heading) = player.into_inner();
    let center = pos.0;
    let plan = city.plan();
    minimap.base.update(plan, center);
    let Some(mut image) = images.get_mut(&minimap.image) else { return };
    let Some(data) = image.data.as_mut() else { return };
    let radius = SIZE as f32 / 2.0 - 1.0;
    let mut px = vec![[0u8; 4]; SIZE * SIZE];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(Vec2::splat(SIZE as f32 / 2.0));
            if d <= radius {
                px[y * SIZE + x] = minimap.base.sample(plan, pixel_to_world(center, x as f32 + 0.5, y as f32 + 0.5));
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
        let route = gps_route(plan, center, target);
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
        let (plan, map) = (city.plan(), MapPainter::new(&city));
        for toward in Dir::ALL {
            let edge = plan.quay_edges(toward)[0];
            assert_eq!(map.sample(plan, edge + toward.vec() * 60.0), WATER, "{toward:?}");
            assert_eq!(map.sample(plan, edge - toward.vec() * 8.0), QUAY, "{toward:?}");
        }
        assert_eq!(map.sample(plan, Vec2::new(-60.0, -60.0)), WATER, "the sea past the map's edge");
        assert_eq!(map.sample(plan, Vec2::new(-500.0, 100.0)), OUTSIDE, "off the map");
        for landmark in &city.0.landmarks {
            assert_eq!(map.sample(plan, landmark.rect.center()), LANDMARK, "{:?}", landmark.kind);
        }
        let building = &city.0.buildings[0];
        assert_eq!(map.sample(plan, building.rect.center()), BUILDING);
        assert_ne!(map.sample(plan, city.0.garage_drop), WATER, "a road");
    }

    /// Every pixel of every tile is the pixel worked out alone: no seams,
    /// nothing lost or doubled where a building or the coast crosses a tile edge.
    #[test]
    fn tiles_join_without_seams() {
        let city = crate::city::test_city();
        let (plan, map) = (city.plan(), MapPainter::new(&city));
        let tiles = map.tiles();
        assert_eq!(tiles, IVec2::new(map.size().x.div_ceil(TILE as u32) as i32, map.size().y.div_ceil(TILE as u32) as i32));
        // Tiles round the middle of the island (buildings cross their edges) and the
        // north-east corner, where the last row and column of tiles hang past the map.
        let middle = map.pixel_of(plan.world_size() / 2.0) / TILE as i32;
        let mut checked = 0;
        let mut crossing = 0;
        for tile in [middle, middle + IVec2::X, middle + IVec2::Y, middle + IVec2::ONE, tiles - 1, tiles - IVec2::new(2, 1)] {
            let px = map.tile(plan, tile);
            assert_eq!(px.len(), TILE * TILE);
            for y in 0..TILE as i32 {
                for x in 0..TILE as i32 {
                    let p = tile * TILE as i32 + IVec2::new(x, y);
                    assert_eq!(px[(y * TILE as i32 + x) as usize], map.pixel(plan, p), "tile {tile} pixel {p}");
                    checked += 1;
                }
            }
            crossing += map.by_tile[(tile.y * tiles.x + tile.x) as usize]
                .iter()
                .filter(|&&i| {
                    let (lo, hi, _) = map.footprints[i as usize];
                    let (a, b) = (tile * TILE as i32, tile * TILE as i32 + TILE as i32 - 1);
                    lo.cmplt(a).any() || hi.cmpgt(b).any()
                })
                .count();
        }
        assert!(checked >= 6 * TILE * TILE && crossing > 0, "some footprint crosses a tile edge: {crossing}");
        // Past the map's edge a tile is all OUTSIDE.
        assert!(map.tile(plan, tiles).iter().all(|&c| c == OUTSIDE));
        assert!(map.tile(plan, IVec2::new(-1, 0)).iter().all(|&c| c == OUTSIDE));
    }

    #[test]
    fn the_minimap_draws_every_tile_its_view_covers_and_frees_far_ones() {
        let city = crate::city::test_city();
        let plan = city.plan();
        let mut base = BaseMap::new(MapPainter::new(&city));
        let reach = SIZE as f32 / 2.0 * SCALE;
        for center in [plan.world_size() / 2.0, Vec2::new(-100.0, -100.0), plan.world_size() + 100.0, Vec2::new(1000.0, 2400.0)] {
            base.update(plan, center);
            // Every pixel of the round minimap (the view turns with the camera) has its tile.
            for y in 0..SIZE {
                for x in 0..SIZE {
                    if Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(Vec2::splat(SIZE as f32 / 2.0)) > SIZE as f32 / 2.0 - 1.0 {
                        continue;
                    }
                    let world = pixel_to_world(center, x as f32 + 0.5, y as f32 + 0.5);
                    assert!(world.distance(center) <= reach);
                    let p = base.painter.pixel_of(world);
                    if base.painter.on_map(p) {
                        assert!(base.tiles.contains_key(&(p / TILE as i32)), "{center}: pixel {x},{y} at {world} has no tile");
                        assert_eq!(base.sample(plan, world), base.painter.pixel(plan, p));
                    } else {
                        assert_eq!(base.sample(plan, world), OUTSIDE);
                    }
                }
            }
            // Only tiles near the view are kept: a handful, never the whole island.
            let near = base.painter.tiles_around(center, reach + TILE_KEEP as f32 * TILE as f32 * BASE_SCALE);
            assert!(base.tiles.keys().all(|t| near.contains(t)), "{center}: a far tile kept");
            assert!(base.tiles.len() <= 16, "{center}: {} tiles", base.tiles.len());
        }
        // Standing still draws nothing new.
        assert_eq!(base.update(plan, Vec2::new(1000.0, 2400.0)), 0);
    }

    #[test]
    fn the_full_map_picture_is_the_base_map_shrunk_north_up() {
        let city = crate::city::test_city();
        let (plan, map) = (city.plan(), MapPainter::new(&city));
        let (size, rgba) = map.shrunk_rgba(plan, |_, c| c);
        assert_eq!(size, map.size() / FULL_SHRINK as u32);
        assert_eq!(rgba.len(), (size.x * size.y * 4) as usize);
        let bounds = map.shrunk_bounds();
        assert!(bounds.size().distance(Vec2::new(size.x as f32, size.y as f32) * FULL_SHRINK as f32 * BASE_SCALE) < 1e-3);
        let pixel = |x: u32, y: u32| -> Rgba { rgba[((y * size.x + x) * 4) as usize..][..4].try_into().unwrap() };
        let at = |world: Vec2| {
            let units = FULL_SHRINK as f32 * BASE_SCALE;
            pixel(((world.x - bounds.min.x) / units) as u32, ((bounds.max.y - world.y) / units) as u32)
        };
        // Open water off a north quay: in the north half, still water.
        let north = plan.quay_edges(crate::city::layout::Dir::North).into_iter().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        let world = north + Vec2::new(0.0, 60.0);
        assert_eq!(at(world), WATER);
        assert!(((bounds.max.y - world.y) / (FULL_SHRINK as f32 * BASE_SCALE)) < size.y as f32 / 2.0, "the north shore is in the north half");
        // Inside a big building and a landmark the mean is the footprint itself.
        let big = city.0.buildings.iter().max_by(|a, b| a.rect.width().min(a.rect.height()).total_cmp(&b.rect.width().min(b.rect.height()))).unwrap();
        assert_eq!(at(big.rect.center()), BUILDING);
        // Painting comes before shrinking.
        let (_, red) = map.shrunk_rgba(plan, |_, c| if c == WATER { [255, 0, 0, 255] } else { c });
        assert_eq!(&red[..4], &[255, 0, 0, 255], "the north-west corner is open sea");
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
