//! Procedural flat textures: the ground, light pools, headlight cones, the
//! vignette and small HUD-in-world markers. Soft gradients are dithered with a
//! Bayer matrix so they stay pixel art.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::city::layout::{BLOCK, CityLayout, ROAD_HALF, SIDEWALK, city_size, nearest_line};
use crate::projection::{PPU, SQUASH, from_screen, to_camera, to_screen};
use crate::util::par::par_map;
use crate::stacking::sheet::Rgba;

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

/// Margin of ground drawn around the city, in world units.
pub const GROUND_MARGIN: f32 = 140.0;

/// The whole city floor, drawn in screen space (already squashed).
/// Returns the canvas and the screen position of its bottom-left corner.
pub fn ground(_layout: &CityLayout) -> (Canvas, Vec2) {
    let size = city_size();
    let (lo, hi) = (-GROUND_MARGIN, size + GROUND_MARGIN);
    let corners = [Vec2::new(lo, lo), Vec2::new(hi, lo), Vec2::new(lo, hi), Vec2::new(hi, hi)].map(to_screen);
    let min = corners.iter().copied().reduce(Vec2::min).unwrap();
    let max = corners.iter().copied().reduce(Vec2::max).unwrap();
    let (width, height) = ((max.x - min.x) as usize, (max.y - min.y) as usize);

    const ASPHALT: [u8; 3] = [33, 36, 50];
    const PUDDLE: [u8; 3] = [20, 24, 40];
    const SHEEN: [u8; 3] = [64, 74, 104];
    const SIDEWALK_C: [u8; 3] = [56, 58, 70];
    const LOT: [u8; 3] = [38, 40, 48];
    const VOID: [u8; 3] = [16, 17, 26];
    const LINE: [u8; 3] = [150, 118, 52];
    const STRIPE: [u8; 3] = [86, 90, 104];

    let rows = par_map((0..height).collect(), |row| {
        let screen_y = max.y - row as f32 - 0.5;
        (0..width).map(|col| {
            let world = from_screen(Vec2::new(min.x + col as f32 + 0.5, screen_y));
            let (wx, wy) = (world.x, world.y);
            let grain = ((hash(col as i32, row as i32, 7) - 0.5) * 6.0) as i32;
            let inside = (-ROAD_HALF..=size + ROAD_HALF).contains(&wx) && (-ROAD_HALF..=size + ROAD_HALF).contains(&wy);
            if !inside {
                return tint(VOID, grain);
            }
            let lx = wx - nearest_line(wx) as f32 * BLOCK;
            let ly = wy - nearest_line(wy) as f32 * BLOCK;
            let on_v = lx.abs() <= ROAD_HALF;
            let on_h = ly.abs() <= ROAD_HALF;

            if on_v || on_h {
                let wet = noise(wx, wy, 26.0, 11) * 0.7 + noise(wx, wy, 9.0, 12) * 0.3;
                let wet_above = noise(wx, wy + 1.4, 26.0, 11) * 0.7 + noise(wx, wy + 1.4, 9.0, 12) * 0.3;
                if wet > 0.7 {
                    if wet_above <= 0.7 { tint(SHEEN, grain) } else { tint(PUDDLE, grain) }
                } else if center_line(on_v, on_h, lx, wy) || center_line(on_h, on_v, ly, wx) {
                    tint(LINE, grain)
                } else if crosswalk(on_v, on_h, lx, ly) || crosswalk(on_h, on_v, ly, lx) {
                    tint(STRIPE, grain)
                } else {
                    tint(ASPHALT, grain + ((noise(wx, wy, 40.0, 3) - 0.5) * 10.0) as i32)
                }
            } else if lx.abs() <= ROAD_HALF + SIDEWALK || ly.abs() <= ROAD_HALF + SIDEWALK {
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
        })
        .collect::<Vec<Rgba>>()
    });
    (Canvas { w: width, h: height, px: rows.concat() }, min)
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
            let a = dither(v, x, y, 4.0) * 0.32;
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
    fn ground_covers_the_city_with_margin() {
        let (canvas, corner) = ground(&CityLayout::generate(1));
        // Each city corner, plus margin, lands inside the canvas.
        let span = city_size() + 2.0 * GROUND_MARGIN;
        assert!((canvas.w as f32 - span * std::f32::consts::SQRT_2 * PPU).abs() <= 2.0);
        for c in [Vec2::ZERO, Vec2::splat(city_size()), Vec2::new(0.0, city_size()), Vec2::new(city_size(), 0.0)] {
            let s = to_screen(c) - corner;
            assert!(s.x >= 0.0 && s.y >= 0.0 && s.x < canvas.w as f32 && s.y < canvas.h as f32, "{c} outside");
        }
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
