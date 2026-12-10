//! Procedural flat textures: the ground, light pools, headlight cones, the
//! vignette and small HUD-in-world markers. Soft gradients are dithered with a
//! Bayer matrix so they stay pixel art.

use std::ops::Range;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::city::island::{IslandPlan, RoadKind, SHORE};
use crate::city::layout::{BLOCK, Dir, QUAY, ROAD_HALF, SIDEWALK, block_of, nearest_line};
use crate::projection::{PPU, SQUASH, from_screen, to_camera, to_screen};
use crate::stacking::raster::StackImage;
use crate::stacking::sheet::{CLEAR, Rgba};

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Rgba>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, px: vec![[0; 4]; w * h] }
    }

    pub fn set(&mut self, x: usize, y: usize, c: Rgba) {
        if x < self.w && y < self.h {
            self.px[y * self.w + x] = c;
        }
    }

    pub fn to_image(&self) -> Image {
        Image::new(
            Extent3d { width: self.w as u32, height: self.h as u32, depth_or_array_layers: 1 },
            TextureDimension::D2,
            self.px.iter().flatten().copied().collect(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
    }
}

const BAYER: [[f32; 4]; 4] = [
    [0.0, 8.0, 2.0, 10.0],
    [12.0, 4.0, 14.0, 6.0],
    [3.0, 11.0, 1.0, 9.0],
    [15.0, 7.0, 13.0, 5.0],
];

/// Quantizes `value` (0..1) to `levels` steps with ordered dithering.
fn dither(value: f32, x: usize, y: usize, levels: f32) -> f32 {
    let threshold = (BAYER[y % 4][x % 4] + 0.5) / 16.0;
    ((value * levels + threshold - 0.5).round() / levels).clamp(0.0, 1.0)
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ seed.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.0
}

/// Smooth value noise in 0..1.
fn noise(x: f32, y: f32, scale: f32, seed: u32) -> f32 {
    let (fx, fy) = (x / scale, y / scale);
    let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(tx), s(ty));
    let a = hash(ix, iy, seed) + (hash(ix + 1, iy, seed) - hash(ix, iy, seed)) * sx;
    let b = hash(ix, iy + 1, seed) + (hash(ix + 1, iy + 1, seed) - hash(ix, iy + 1, seed)) * sx;
    a + (b - a) * sy
}

fn tint(c: [u8; 3], delta: i32) -> Rgba {
    let f = |v: u8| (v as i32 + delta).clamp(0, 255) as u8;
    [f(c[0]), f(c[1]), f(c[2]), 255]
}

/// Margin of ground (open sea) drawn around the island's map, in world units.
pub const GROUND_MARGIN: f32 = 140.0;

/// The world area the ground covers: the island's whole map, open sea and
/// all, with a margin.
pub fn ground_area(plan: &IslandPlan) -> Rect {
    let size = plan.world_size();
    Rect::new(-GROUND_MARGIN, -GROUND_MARGIN, size.x + GROUND_MARGIN, size.y + GROUND_MARGIN)
}

/// The ground's pixel grid on screen: one image would cover the ground area
/// from `min` (its bottom-left corner, whole screen pixels), `w` by `h`
/// pixels. The ground is drawn in tiles that are windows of this grid, so
/// every pixel is the same whichever tile draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundGrid {
    pub min: Vec2,
    pub w: usize,
    pub h: usize,
}

impl GroundGrid {
    /// The grid over the world area `area`.
    pub fn new(area: Rect) -> Self {
        let corners = [area.min, Vec2::new(area.max.x, area.min.y), Vec2::new(area.min.x, area.max.y), area.max].map(to_screen);
        let min = corners.iter().copied().reduce(Vec2::min).unwrap();
        let max = corners.iter().copied().reduce(Vec2::max).unwrap();
        Self { min, w: (max.x - min.x) as usize, h: (max.y - min.y) as usize }
    }

    /// The world point at the middle of a pixel.
    pub fn world(&self, col: usize, row: usize) -> Vec2 {
        from_screen(Vec2::new(self.min.x + col as f32 + 0.5, self.min.y + self.h as f32 - row as f32 - 0.5))
    }
}

/// The island's floor at column `col` (from the left) and `row` (from the
/// top) of the ground grid, in screen space (already squashed): streets,
/// sidewalks and lots on the land; the quays, their wall faces and the water
/// round every shore; bridge decks between their railings.
pub fn ground_pixel(grid: &GroundGrid, plan: &IslandPlan, col: usize, row: usize) -> Rgba {
    const SIDEWALK_C: [u8; 3] = [56, 58, 70];
    const LOT: [u8; 3] = [38, 40, 48];
    const RAILING: [u8; 3] = [92, 94, 106];
    const RAIL_POST: [u8; 3] = [60, 62, 72];

    let world = grid.world(col, row);
    let (wx, wy) = (world.x, world.y);
    let grain = ((hash(col as i32, row as i32, 7) - 0.5) * 6.0) as i32;
    if let Some(kind) = plan.road_at(world) {
        return road_pixel(plan, world, kind, grain);
    }
    if plan.shows_water(world) {
        return water_pixel(plan, world, col, row, grain);
    }
    if plan.on_rail(world) {
        let along_x = (wy - nearest_line(wy) as f32 * BLOCK).abs() <= ROAD_HALF + 4.0;
        let post = (if along_x { wx } else { wy }).rem_euclid(8.0) < 1.2;
        return tint(if post { RAIL_POST } else { RAILING }, grain);
    }
    if !plan.is_land(block_of(world)) {
        return quay_pixel(plan, world, grain);
    }
    let lx = wx - nearest_line(wx) as f32 * BLOCK;
    let ly = wy - nearest_line(wy) as f32 * BLOCK;
    if lx.abs() <= ROAD_HALF + SIDEWALK || ly.abs() <= ROAD_HALF + SIDEWALK {
        let curb = lx.abs() <= ROAD_HALF + 1.0 || ly.abs() <= ROAD_HALF + 1.0;
        let seam = (wx.rem_euclid(8.0) < 1.0) || (wy.rem_euclid(8.0) < 1.0);
        if curb {
            tint(SIDEWALK_C, 22)
        } else if seam {
            tint(SIDEWALK_C, grain - 8)
        } else {
            tint(SIDEWALK_C, grain)
        }
    } else {
        tint(LOT, grain)
    }
}

/// Asphalt with puddles, a dashed center line between crossings and zebra
/// stripes before real crossings (where three or four roads meet); a bridge
/// deck is paler concrete with expansion joints.
fn road_pixel(plan: &IslandPlan, world: Vec2, kind: RoadKind, grain: i32) -> Rgba {
    const ASPHALT: [u8; 3] = [33, 36, 50];
    const DECK: [u8; 3] = [44, 46, 58];
    const PUDDLE: [u8; 3] = [20, 24, 40];
    const SHEEN: [u8; 3] = [64, 74, 104];
    const LINE: [u8; 3] = [150, 118, 52];
    const STRIPE: [u8; 3] = [86, 90, 104];
    let (wx, wy) = (world.x, world.y);
    let node = (world / BLOCK).round().as_ivec2();
    let (lx, ly) = (wx - node.x as f32 * BLOCK, wy - node.y as f32 * BLOCK);
    let on_v = lx.abs() <= ROAD_HALF;
    let on_h = ly.abs() <= ROAD_HALF;
    let crossing = plan.degree(node) >= 3;
    if puddle(wx, wy) > PUDDLE_LEVEL {
        if puddle(wx, wy + 1.4) <= PUDDLE_LEVEL { tint(SHEEN, grain) } else { tint(PUDDLE, grain) }
    } else if center_line(on_v, on_h, lx, wy) || center_line(on_h, on_v, ly, wx) {
        tint(LINE, grain)
    } else if crossing && kind != RoadKind::Bridge && (crosswalk(on_v, on_h, lx, ly) || crosswalk(on_h, on_v, ly, lx)) {
        tint(STRIPE, grain)
    } else if kind == RoadKind::Bridge {
        let joint = (if on_v { wy } else { wx }).rem_euclid(24.0) < 0.8;
        tint(DECK, grain + if joint { -10 } else { ((noise(wx, wy, 30.0, 4) - 0.5) * 8.0) as i32 })
    } else {
        tint(ASPHALT, grain + ((noise(wx, wy, 40.0, 3) - 0.5) * 10.0) as i32)
    }
}

const PUDDLE_LEVEL: f32 = 0.7;

/// Height of a quay wall's face as the camera sees it, in world units out from the edge.
const QUAY_FACE: f32 = 4.0;
/// How far out from a quay wall its shadow darkens the water.
const QUAY_SHADOW: f32 = 10.0;

/// How far `p` (in the water) is out from a quay wall the camera sees: one
/// to its north (the wall's south face) or to its west (its east face), up
/// to `reach`; `None` further out. Bridge railings count as walls.
fn out_from_wall(plan: &IslandPlan, p: Vec2, reach: f32) -> Option<f32> {
    if plan.shows_water(p + Vec2::new(0.0, reach)) && plan.shows_water(p - Vec2::new(reach, 0.0)) {
        return None;
    }
    let mut d = 0.5;
    while d <= reach {
        if !plan.shows_water(p + Vec2::new(0.0, d)) || !plan.shows_water(p - Vec2::new(d, 0.0)) {
            return Some(d);
        }
        d += 0.5;
    }
    None
}

/// Open water: the stone face of the quay wall just below an edge the camera
/// sees, then dark rippling water, darker in the wall's shadow.
fn water_pixel(plan: &IslandPlan, world: Vec2, col: usize, row: usize, grain: i32) -> Rgba {
    const FACE: [u8; 3] = [40, 40, 48];
    const DEEP: [u8; 3] = [9, 14, 27];
    const SWELL: [u8; 3] = [18, 28, 48];
    const GLINT: [u8; 3] = [46, 62, 96];
    let (wx, wy) = (world.x, world.y);
    let out = out_from_wall(plan, world, QUAY_FACE + QUAY_SHADOW);
    if let Some(d) = out
        && d <= QUAY_FACE
    {
        // The quay wall's face, wet stone with streaks.
        let streak = (hash(wx as i32, wy as i32 / 16, 13) - 0.5) * 14.0;
        return tint(FACE, grain + streak as i32 - (d * 2.0) as i32);
    }
    // Long ripples, flattened along the screen, darker in the quay's shadow.
    let swell = noise(col as f32 / 7.0, row as f32, 4.0, 21) * 0.65 + noise(wx, wy, 60.0, 22) * 0.35;
    let shadow = out.map_or(0.0, |d| (1.0 - (d - QUAY_FACE) / QUAY_SHADOW).clamp(0.0, 1.0));
    let base = if swell > 0.74 {
        if hash(col as i32, row as i32, 23) > 0.7 { GLINT } else { SWELL }
    } else if swell > 0.6 {
        SWELL
    } else {
        DEEP
    };
    tint(base, grain / 2 - (shadow * 6.0) as i32)
}

/// A quay between a shore road and the water: concrete slabs with a painted
/// edge over the water, and crane rails along the harbour's quays.
fn quay_pixel(plan: &IslandPlan, world: Vec2, grain: i32) -> Rgba {
    const CONCRETE: [u8; 3] = [62, 64, 72];
    const RAIL: [u8; 3] = [34, 36, 44];
    const EDGE_PAINT: [u8; 3] = [168, 138, 56];
    let (wx, wy) = (world.x, world.y);
    if Dir::ALL.iter().any(|d| plan.is_water(world + d.vec() * 1.6)) {
        return tint(EDGE_PAINT, grain);
    }
    // In the harbour, the cranes' rails run the length of the quay, 9 and 33 in from the edge.
    let rail = plan.is_harbour(block_of(world)) && {
        let edge = |c: f32| SHORE - (c - nearest_line(c) as f32 * BLOCK).abs();
        let on = |e: f32| (e - 9.0).abs() < 0.8 || (e - 33.0).abs() < 0.8;
        let (ex, ey) = (edge(wx), edge(wy));
        (ey > 0.0 && ey < QUAY && on(ey)) || (ex > 0.0 && ex < QUAY && on(ex))
    };
    let seam = wx.rem_euclid(14.0) < 0.8 || wy.rem_euclid(12.0) < 0.8;
    if rail {
        tint(RAIL, grain)
    } else if seam {
        tint(CONCRETE, grain - 9)
    } else {
        tint(CONCRETE, grain + ((noise(wx, wy, 30.0, 5) - 0.5) * 12.0) as i32)
    }
}

/// A tile of the ground: columns `cols` and rows `rows` (counted from the
/// top) of the ground grid. Returns the canvas and the screen position of its
/// bottom-left corner.
pub fn ground_tile(grid: &GroundGrid, plan: &IslandPlan, cols: Range<usize>, rows: Range<usize>) -> (Canvas, Vec2) {
    let (w, h) = (cols.len(), rows.len());
    let mut px = Vec::with_capacity(w * h);
    for row in rows.clone() {
        px.extend(cols.clone().map(|col| ground_pixel(grid, plan, col, row)));
    }
    let corner = grid.min + Vec2::new(cols.start as f32, (grid.h - rows.end) as f32);
    (Canvas { w, h, px }, corner)
}

/// Standing water on the roads: puddles are where this passes `PUDDLE_LEVEL`.
fn puddle(wx: f32, wy: f32) -> f32 {
    noise(wx, wy, 26.0, 11) * 0.7 + noise(wx, wy, 9.0, 12) * 0.3
}

/// How well the ground at a world point mirrors things: the water and
/// puddles fully, the wet road partly, sidewalks and quays a little, the
/// ground inside blocks, quay wall faces and railings not at all.
pub fn wetness(plan: &IslandPlan, world: Vec2) -> f32 {
    if plan.road_at(world).is_some() {
        return if puddle(world.x, world.y) > PUDDLE_LEVEL { 1.0 } else { 0.45 };
    }
    if plan.shows_water(world) {
        // A quay wall's face is stone, not water.
        return if out_from_wall(plan, world, QUAY_FACE).is_some() { 0.0 } else { 1.0 };
    }
    if plan.on_rail(world) {
        return 0.0;
    }
    if !plan.is_land(block_of(world)) {
        return 0.25;
    }
    let lx = (world.x - nearest_line(world.x) as f32 * BLOCK).abs();
    let ly = (world.y - nearest_line(world.y) as f32 * BLOCK).abs();
    if lx <= ROAD_HALF + SIDEWALK || ly <= ROAD_HALF + SIDEWALK { 0.25 } else { 0.0 }
}

/// Turns a stack drawn by `rasterize_reflection` into its image on the wet
/// street around `ground` (the object's ground point, in screen pixels): dim
/// and cold, fading with distance, brightest for lights, wobbling a pixel
/// left and right like disturbed water, and only where `wet` (usually
/// `wetness`) says the ground mirrors.
pub fn wet_reflection(mirror: &StackImage, ground: Vec2, wet: impl Fn(Vec2) -> f32) -> StackImage {
    const MAX_ALPHA: f32 = 0.6;
    const WATER: [f32; 3] = [14.0, 18.0, 34.0];
    /// Lights smear down the wet street: weight of a light seen 0..3 rows up.
    const SMEAR: [f32; 4] = [1.0, 0.7, 0.45, 0.25];
    let (ox, oy) = (mirror.origin.0 as f32, mirror.origin.1 as f32);
    let reach = (mirror.height as f32 - oy) * 0.85 + 1.0;
    let is_light = |c: Rgba| c[3] > 0 && 0.3 * c[0] as f32 + 0.6 * c[1] as f32 + 0.1 * c[2] as f32 > 140.0;
    let mut out = StackImage { pixels: vec![CLEAR; mirror.pixels.len()], ..mirror.clone() };
    for y in 0..mirror.height {
        let wobble = ((y as f32 * 0.35).sin() * 1.1).round() as i32;
        for x in 0..mirror.width {
            let sx = x as i32 + wobble;
            if sx < 0 || sx as usize >= mirror.width {
                continue;
            }
            let sx = sx as usize;
            // This pixel, or a light a few rows nearer the object smeared down.
            let own = mirror.get(sx, y);
            let mut best = (own, if is_light(own) { 1.0 } else if own[3] > 0 { 0.55 } else { 0.0 });
            for (k, weight) in SMEAR.iter().enumerate().skip(1) {
                if y >= k && is_light(mirror.get(sx, y - k)) && *weight > best.1 {
                    best = (mirror.get(sx, y - k), *weight);
                }
            }
            let (c, strength) = best;
            if strength == 0.0 {
                continue;
            }
            let fade = (1.0 - (y as f32 - oy).max(0.0) / reach).max(0.0);
            let world = from_screen(ground + Vec2::new(x as f32 + 0.5 - ox, oy - y as f32 - 0.5));
            let a = dither(fade * strength * wet(world), x, y, 4.0) * MAX_ALPHA;
            if a <= 0.0 {
                continue;
            }
            // Lights keep their color; walls turn into a darker mass of water.
            let (mix, gain) = if is_light(c) { (0.15, 1.0) } else { (0.55, 0.75) };
            let channel = |i: usize| ((c[i] as f32 * (1.0 - mix) + WATER[i] * mix) * gain) as u8;
            out.pixels[y * mirror.width + x] = [channel(0), channel(1), channel(2), (a * 255.0) as u8];
        }
    }
    out
}

/// A soft round puff of smoke, white so a sprite color can tint it.
pub fn smoke_puff(radius: f32) -> Canvas {
    let size = (radius * 2.0).ceil() as usize;
    let mut canvas = Canvas::new(size, size);
    for y in 0..size {
        for x in 0..size {
            let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(Vec2::splat(radius)) / radius;
            let a = dither((1.0 - d).max(0.0).sqrt(), x, y, 3.0);
            if a > 0.0 {
                canvas.set(x, y, [255, 255, 255, (a * 255.0) as u8]);
            }
        }
    }
    canvas
}

/// A rain ripple: a thin squashed ring of `radius` screen pixels.
pub fn ripple(radius: f32) -> Canvas {
    let w = (radius * 2.0).ceil() as usize + 2;
    let h = (radius * 2.0 * SQUASH).ceil() as usize + 2;
    let mut canvas = Canvas::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32 + 0.5 - w as f32 / 2.0) / radius;
            let dy = (y as f32 + 0.5 - h as f32 / 2.0) / (radius * SQUASH);
            let d = (dx * dx + dy * dy).sqrt();
            if (d - 1.0).abs() < 0.5 / radius.min(3.0) + 0.12 {
                canvas.set(x, y, [150, 175, 225, 150]);
            }
        }
    }
    canvas
}

/// Dashed center line on a straight road (not inside an intersection).
/// `offset` is across the road, `along` the coordinate along it.
fn center_line(on_this: bool, on_crossing: bool, offset: f32, along: f32) -> bool {
    on_this && !on_crossing && offset.abs() < 1.0 && (along / 10.0).floor() as i32 % 2 == 0
}

/// Zebra stripes just before an intersection.
fn crosswalk(on_this: bool, on_crossing: bool, offset: f32, to_crossing: f32) -> bool {
    let near = to_crossing.abs() > ROAD_HALF + 2.0 && to_crossing.abs() < ROAD_HALF + 9.0;
    on_this && !on_crossing && near && ((offset + ROAD_HALF) / 3.0) as i32 % 2 == 0
}

/// A soft elliptical pool of light, already squashed for the camera.
pub fn light_pool(radius: f32, color: [u8; 3], max_alpha: f32) -> Canvas {
    let w = (radius * 2.0).ceil() as usize;
    let h = (radius * 2.0 * SQUASH).ceil() as usize;
    let mut canvas = Canvas::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32 + 0.5 - w as f32 / 2.0) / radius;
            let dy = (y as f32 + 0.5 - h as f32 / 2.0) / (radius * SQUASH);
            let falloff = (1.0 - (dx * dx + dy * dy).sqrt()).max(0.0);
            let a = dither(falloff * falloff, x, y, 4.0) * max_alpha;
            if a > 0.0 {
                canvas.set(x, y, [color[0], color[1], color[2], (a * 255.0) as u8]);
            }
        }
    }
    canvas
}

/// A soft-edged dark ellipse cast on the ground, already squashed for the
/// camera: solid in the middle, fading over the outer third.
pub fn ground_shadow(radius: f32, max_alpha: f32) -> Canvas {
    let w = (radius * 2.0).ceil() as usize;
    let h = (radius * 2.0 * SQUASH).ceil() as usize;
    let mut canvas = Canvas::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32 + 0.5 - w as f32 / 2.0) / radius;
            let dy = (y as f32 + 0.5 - h as f32 / 2.0) / (radius * SQUASH);
            let edge = ((1.0 - (dx * dx + dy * dy).sqrt()) * 3.0).clamp(0.0, 1.0);
            let a = dither(edge, x, y, 4.0) * max_alpha;
            if a > 0.0 {
                canvas.set(x, y, [6, 6, 14, (a * 255.0) as u8]);
            }
        }
    }
    canvas
}

/// A searchlight beam hanging down from its lamp (row 0): `near` pixels wide
/// at the lamp, `far` at the ground, soft at the sides and brighter lower down.
pub fn light_beam(length: usize, near: f32, far: f32, color: [u8; 3], max_alpha: f32) -> Canvas {
    let w = far.ceil() as usize + 2;
    let mut canvas = Canvas::new(w, length);
    for y in 0..length {
        let t = (y as f32 + 0.5) / length as f32;
        let half = (near + (far - near) * t) / 2.0;
        for x in 0..w {
            let dx = ((x as f32 + 0.5 - w as f32 / 2.0) / half).abs();
            if dx >= 1.0 {
                continue;
            }
            // Brighter lower down, fading out just above the ground so
            // whatever stands in the light stays clear.
            let a = dither((1.0 - dx * dx) * (0.3 + 0.7 * t) * ((1.0 - t) * 4.0).min(1.0), x, y, 4.0) * max_alpha;
            if a > 0.0 {
                canvas.set(x, y, [color[0], color[1], color[2], (a * 255.0) as u8]);
            }
        }
    }
    canvas
}

/// A headlight beam pointing +x (unsquashed; the pivot squashes it).
pub fn headlight_cone(length: usize, spread: f32) -> Canvas {
    let h = (length as f32 * spread * 2.0).ceil() as usize + 2;
    let mut canvas = Canvas::new(length, h);
    for y in 0..h {
        for x in 0..length {
            let t = x as f32 / length as f32;
            let half = 3.0 + t * length as f32 * spread;
            let off = (y as f32 + 0.5 - h as f32 / 2.0).abs();
            if off > half {
                continue;
            }
            let v = (1.0 - t).powf(1.4) * (1.0 - off / half).powf(0.6);
            let a = dither(v, x, y, 4.0) * 0.24;
            if a > 0.0 {
                canvas.set(x, y, [255, 236, 190, (a * 255.0) as u8]);
            }
        }
    }
    canvas
}

/// A vertical streak of reflected light on the wet street, fading downward.
pub fn reflection_streak(length: usize, color: [u8; 3]) -> Canvas {
    let w = 3;
    let mut canvas = Canvas::new(w, length);
    for y in 0..length {
        for x in 0..w {
            let t = y as f32 / length as f32;
            let core = if x == 1 { 1.0 } else { 0.45 };
            let a = dither((1.0 - t) * core, x, y, 4.0) * 0.5;
            if a > 0.0 {
                canvas.set(x, y, [color[0], color[1], color[2], (a * 255.0) as u8]);
            }
        }
    }
    canvas
}

/// Dark, cold edges. Smooth on purpose: it is stretched over the whole view,
/// so it is sampled linearly instead of dithered.
pub fn vignette(w: usize, h: usize) -> Image {
    let mut canvas = Canvas::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
            let dy = (y as f32 + 0.5) / h as f32 * 2.0 - 1.0;
            let d = ((dx * dx + dy * dy) / 2.0).sqrt();
            let t = ((d - 0.4) / 0.6).clamp(0.0, 1.0);
            canvas.set(x, y, [6, 8, 20, (t * t * 0.75 * 255.0) as u8]);
        }
    }
    let mut image = canvas.to_image();
    image.sampler = bevy::image::ImageSampler::linear();
    image
}

/// A small arrow pointing +x.
pub fn arrow() -> Canvas {
    const ROWS: [&str; 9] = [
        "...##....",
        "...###...",
        "....###..",
        "#########",
        "##########",
        "#########",
        "....###..",
        "...###...",
        "...##....",
    ];
    let mut canvas = Canvas::new(10, 9);
    for (y, row) in ROWS.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            if ch == '#' {
                canvas.set(x, y, [255, 200, 90, 255]);
            }
        }
    }
    canvas
}

/// A picture lying flat on the ground, `half` world units around its center:
/// every screen pixel is mapped back to the ground and colored by `paint`.
/// Returns the canvas; its center is the decal's ground point.
pub fn ground_decal(half: f32, paint: impl Fn(Vec2) -> Option<Rgba>) -> Canvas {
    let reach = to_camera(Vec2::splat(half)).abs().max(to_camera(Vec2::new(half, -half)).abs());
    let reach = reach * PPU;
    let (w, h) = ((reach.x * 2.0).ceil() as usize + 2, (reach.y * SQUASH * 2.0).ceil() as usize + 2);
    let mut canvas = Canvas::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let screen = Vec2::new(x as f32 + 0.5 - w as f32 / 2.0, h as f32 / 2.0 - y as f32 - 0.5);
            if let Some(color) = paint(from_screen(screen)) {
                canvas.set(x, y, color);
            }
        }
    }
    canvas
}

/// Corner brackets on the ground marking the drop-off spot.
pub fn drop_marker(half: f32) -> Canvas {
    let arm = half * 0.4;
    ground_decal(half, |p| {
        let (ax, ay) = (p.x.abs(), p.y.abs());
        let on_edge = |a: f32| a <= half && a >= half - 1.6;
        let near_corner = ax >= half - arm && ay >= half - arm;
        ((on_edge(ax) && ay <= half || on_edge(ay) && ax <= half) && near_corner).then_some([255, 190, 80, 255])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> &'static IslandPlan {
        &crate::city::test_island().plan
    }

    /// A land block in the middle of the island (all eight around it land too).
    fn inland_block() -> bevy::math::IVec2 {
        let plan = plan();
        plan.land_blocks().find(|&b| (-1..=1).all(|y| (-1..=1).all(|x| plan.is_land(b + bevy::math::IVec2::new(x, y))))).unwrap()
    }

    fn road_point(puddled: bool) -> Vec2 {
        let corner = inland_block().as_vec2() * BLOCK;
        (0..2000)
            .map(|k| corner + Vec2::new(0.0, BLOCK * 0.4 + k as f32 * 0.37))
            .find(|p| (puddle(p.x, p.y) > PUDDLE_LEVEL) == puddled)
            .unwrap()
    }

    #[test]
    fn puddles_mirror_best_and_blocks_not_at_all() {
        let plan = plan();
        let (puddle_at, road_at) = (road_point(true), road_point(false));
        let corner = inland_block().as_vec2() * BLOCK;
        let sidewalk = corner + Vec2::new(ROAD_HALF + SIDEWALK * 0.5, BLOCK * 0.5);
        let block = corner + Vec2::splat(BLOCK * 0.5);
        assert!(plan.on_road(puddle_at) && plan.on_road(road_at));
        assert!(wetness(plan, puddle_at) > wetness(plan, road_at));
        assert!(wetness(plan, road_at) > wetness(plan, sidewalk));
        assert!(wetness(plan, sidewalk) > 0.0);
        assert_eq!(wetness(plan, block), 0.0);
        assert_eq!(wetness(plan, Vec2::splat(-500.0)), 1.0, "the open sea off the map");
    }

    #[test]
    fn reflections_fade_with_distance_and_keep_lights_brightest() {
        // A tall column: dull, with a light from row 20 down.
        let (w, h) = (6, 80);
        let mut pixels = vec![[80, 80, 90, 255]; w * h];
        for p in pixels.iter_mut().skip(w * 20) {
            *p = [255, 220, 120, 255];
        }
        let mirror = StackImage { width: w, height: h, origin: (3, 0), pixels };
        // Evenly wet ground, so only distance and brightness change the alpha.
        let out = wet_reflection(&mirror, Vec2::ZERO, |_| 1.0);
        assert!(wet_reflection(&mirror, Vec2::ZERO, |_| 0.0).pixels.iter().all(|p| p[3] == 0), "dry ground shows nothing");
        let row_alpha = |y: usize| (0..w).map(|x| out.get(x, y)[3] as u32).sum::<u32>();
        let near: u32 = (20..28).map(row_alpha).sum();
        let far: u32 = (50..58).map(row_alpha).sum();
        assert!(near > far, "{near} {far}");
        let light: u32 = (20..26).map(row_alpha).sum();
        let dull: u32 = (12..18).map(row_alpha).sum();
        assert!(light > dull, "{light} {dull}");
        assert!(out.pixels.iter().all(|p| p[3] <= 160), "never opaque");
    }

    #[test]
    fn ripples_are_hollow_squashed_rings() {
        let ring = ripple(4.0);
        assert!(ring.w > ring.h);
        assert_eq!(ring.px[(ring.h / 2) * ring.w + ring.w / 2][3], 0);
        assert!(ring.px.iter().any(|p| p[3] > 0));
    }

    #[test]
    fn dither_spans_the_full_range() {
        assert_eq!(dither(0.0, 0, 0, 4.0), 0.0);
        assert_eq!(dither(1.0, 3, 3, 4.0), 1.0);
    }

    #[test]
    fn light_pool_is_brightest_in_the_middle_and_clear_at_the_edge() {
        let pool = light_pool(20.0, [255, 200, 100], 0.5);
        let center = pool.px[(pool.h / 2) * pool.w + pool.w / 2][3];
        assert!(center > 0);
        assert_eq!(pool.px[0][3], 0);
        assert_eq!(pool.h, (40.0 * SQUASH).ceil() as usize);
    }

    #[test]
    fn light_beam_widens_towards_the_ground() {
        let beam = light_beam(60, 4.0, 40.0, [220, 230, 255], 0.3);
        let lit = |y: usize| (0..beam.w).filter(|&x| beam.px[y * beam.w + x][3] > 0).count();
        assert!(lit(2) < lit(20) && lit(20) < lit(40), "{} {} {}", lit(2), lit(20), lit(40));
        let glow = |y: usize| (0..beam.w).map(|x| beam.px[y * beam.w + x][3] as u32).sum::<u32>();
        assert!(glow(59) * 4 < glow(40), "fades out at the ground: {} vs {}", glow(59), glow(40));
        assert!(beam.px.iter().all(|p| p[3] <= (0.3 * 255.0) as u8 + 1));
    }

    #[test]
    fn ground_shadow_is_solid_in_the_middle_and_clear_outside() {
        let shadow = ground_shadow(20.0, 0.6);
        assert_eq!(shadow.px[(shadow.h / 2) * shadow.w + shadow.w / 2][3], (0.6 * 255.0) as u8);
        assert_eq!(shadow.px[0][3], 0);
        assert!(shadow.w > shadow.h);
    }

    fn pixel(grid: &GroundGrid, world: Vec2) -> Rgba {
        let s = to_screen(world) - grid.min;
        ground_pixel(grid, plan(), s.x as usize, grid.h - 1 - s.y as usize)
    }

    fn light(p: Rgba) -> u32 {
        p[0] as u32 + p[1] as u32 + p[2] as u32
    }

    #[test]
    fn ground_covers_the_island_with_margin() {
        let plan = plan();
        let grid = GroundGrid::new(ground_area(plan));
        // Each corner of the map, plus margin, lands inside the grid.
        let area = ground_area(plan);
        let span = area.width() + area.height();
        assert!((grid.w as f32 - span * std::f32::consts::FRAC_1_SQRT_2 * PPU).abs() <= 2.0);
        let size = plan.world_size();
        for c in [Vec2::ZERO, size, Vec2::new(0.0, size.y), Vec2::new(size.x, 0.0)] {
            let s = to_screen(c) - grid.min;
            assert!(s.x >= 0.0 && s.y >= 0.0 && s.x < grid.w as f32 && s.y < grid.h as f32, "{c} outside");
        }
        // The pixel's world point round-trips.
        let p = Vec2::new(1234.5, 2345.5);
        let s = to_screen(p) - grid.min;
        assert!(grid.world(s.x as usize, grid.h - 1 - s.y as usize).distance(p) < 1.5);
    }

    #[test]
    fn every_shore_shows_quay_then_water_and_the_faces_the_camera_sees() {
        let plan = plan();
        let grid = GroundGrid::new(ground_area(plan));
        for toward in Dir::ALL {
            let edges = plan.quay_edges(toward);
            assert!(!edges.is_empty(), "no quay facing {toward:?}");
            for &edge in edges.iter().take(6) {
                let out = toward.vec();
                // The water is darker and bluer than the quay next to it (glints aside).
                let quay = pixel(&grid, edge - out * 20.0);
                let water = (0..5).map(|k| pixel(&grid, edge + out * 30.0 + out.perp() * (k as f32 * 3.0))).min_by_key(|p| light(*p)).unwrap();
                assert!(light(water) < light(quay), "{toward:?} at {edge}: {water:?} vs {quay:?}");
                assert!(water[2] > water[0], "water is blue: {water:?}");
                assert_eq!(wetness(plan, edge + out * 30.0), 1.0, "rain rings the water and lights mirror in it");
                assert_eq!(wetness(plan, edge - out * 20.0), 0.25, "the quay");
                // Just past the edge: the wall's face where the camera sees it (water south or east), else water.
                let seen = matches!(toward, Dir::South | Dir::East);
                assert_eq!(wetness(plan, edge + out * 1.5), if seen { 0.0 } else { 1.0 }, "{toward:?} face at {edge}");
            }
        }
    }

    #[test]
    fn bridges_show_a_deck_between_railings_over_the_water() {
        let plan = plan();
        let grid = GroundGrid::new(ground_area(plan));
        for bridge in &plan.bridges {
            let deck = bridge.deck();
            let mid = deck.center();
            assert_eq!(plan.road_at(mid), Some(RoadKind::Bridge));
            let [rail, _] = bridge.rails();
            assert!(plan.on_rail(rail.center()));
            let (deck_px, rail_px) = (pixel(&grid, mid + Vec2::splat(9.0)), pixel(&grid, rail.center()));
            assert!(light(rail_px) > light(deck_px), "railings are pale: {rail_px:?} vs {deck_px:?}");
            assert_eq!(wetness(plan, rail.center()), 0.0);
            assert!(wetness(plan, mid) >= 0.45);
            let outside = rail.center() + (rail.center() - mid).normalize() * 30.0;
            assert!(plan.is_water(outside) && wetness(plan, outside) == 1.0, "water beside the bridge at {outside}");
        }
    }

    #[test]
    fn ground_tiles_meet_without_seams() {
        let plan = plan();
        let grid = GroundGrid::new(ground_area(plan));
        // A 3 x 2 window over roads, sidewalks, a quay and the water, drawn as one
        // tile and as six: every pixel and every corner agrees.
        let edge = plan.quay_edges(Dir::South)[0];
        let s = to_screen(edge) - grid.min;
        let (c0, r0) = (s.x as usize - 150, grid.h - s.y as usize - 100);
        let (tw, th) = (100, 90);
        let (whole, whole_corner) = ground_tile(&grid, plan, c0..c0 + 3 * tw, r0..r0 + 2 * th);
        let mut kinds = std::collections::HashSet::new();
        for i in 0..3 {
            for j in 0..2 {
                let (tile, corner) = ground_tile(&grid, plan, c0 + i * tw..c0 + (i + 1) * tw, r0 + j * th..r0 + (j + 1) * th);
                assert_eq!((tile.w, tile.h), (tw, th));
                // Rows count from the top, corners from the bottom.
                assert_eq!(corner, whole_corner + Vec2::new((i * tw) as f32, ((1 - j) * th) as f32), "tile {i},{j}");
                for y in 0..th {
                    for x in 0..tw {
                        let p = tile.px[y * tw + x];
                        assert_eq!(p, whole.px[(j * th + y) * whole.w + i * tw + x], "tile {i},{j} pixel {x},{y}");
                        kinds.insert(p);
                    }
                }
            }
        }
        assert!(kinds.len() > 20, "the window should cross several kinds of ground");
        // A one-pixel tile is that pixel, one row below the window's top.
        let (one, corner) = ground_tile(&grid, plan, c0..c0 + 1, r0..r0 + 1);
        assert_eq!(one.px[0], whole.px[0]);
        assert_eq!(corner, whole_corner + Vec2::new(0.0, (2 * th - 1) as f32));
    }

    #[test]
    fn drop_marker_lies_flat_as_a_diamond() {
        let marker = drop_marker(18.0);
        let opaque = |x: usize, y: usize| marker.px[y * marker.w + x][3] > 0;
        // A world-aligned square turns into a diamond: its corners sit at the
        // canvas edge midpoints, and the canvas corners stay clear.
        assert!(!opaque(0, 0) && !opaque(marker.w - 1, marker.h - 1));
        assert!((0..marker.h).any(|y| (0..4).any(|x| opaque(x, y))), "left corner bracket missing");
        assert!(marker.w > marker.h, "flattened by the camera tilt");
    }
}
