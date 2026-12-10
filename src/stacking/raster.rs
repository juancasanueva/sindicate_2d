//! CPU rasterizer for sprite stacks.
//!
//! Every slice is turned by the same angle around its center, squashed
//! vertically for the camera tilt, then lifted `round(z * spacing)` pixels.
//! The mapping runs backwards (destination pixel -> slice pixel) with nearest
//! sampling, so turned slices never have holes. The outline is drawn once on
//! the finished stack, never per slice.

use super::sheet::{CLEAR, Rgba, SliceSheet};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StackParams {
    /// Turn in radians, screen space (y down). 0 = the object faces down.
    pub turn: f32,
    /// Vertical squash for a tilted camera; 1 = straight down.
    pub squash: f32,
    /// Screen pixels between slices.
    pub spacing: f32,
}

impl StackParams {
    pub fn new(turn: f32, squash: f32, spacing: f32) -> Self {
        Self { turn, squash, spacing }
    }
}

/// A rasterized stack. `origin` is the pixel corner where the object's center
/// touches the ground; it is always a whole pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackImage {
    pub width: usize,
    pub height: usize,
    pub origin: (usize, usize),
    pub pixels: Vec<Rgba>,
}

impl StackImage {
    pub fn get(&self, x: usize, y: usize) -> Rgba {
        self.pixels[y * self.width + x]
    }

    /// Row-major RGBA8 bytes, top row first.
    pub fn to_rgba_bytes(&self) -> Vec<u8> {
        self.pixels.iter().flatten().copied().collect()
    }

    /// Bounding box of opaque pixels as `(min_x, min_y, max_x, max_y)`, inclusive.
    pub fn opaque_bounds(&self) -> Option<(usize, usize, usize, usize)> {
        let mut bounds: Option<(usize, usize, usize, usize)> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.get(x, y)[3] == 0 {
                    continue;
                }
                bounds = Some(match bounds {
                    None => (x, y, x, y),
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                });
            }
        }
        bounds
    }
}

/// How big the output buffer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Just big enough for this turn. For stacks drawn once.
    Tight,
    /// Big enough for every turn, so the size and origin never change while
    /// the object spins. For stacks redrawn at runtime.
    AnyTurn,
}

pub fn rasterize(sheet: &SliceSheet, params: StackParams, outline: Option<Rgba>) -> StackImage {
    rasterize_fit(sheet, params, outline, Fit::Tight)
}

pub fn rasterize_fit(sheet: &SliceSheet, params: StackParams, outline: Option<Rgba>, fit: Fit) -> StackImage {
    rasterize_inner(sheet, params, outline, fit, false)
}

/// The stack mirrored in the ground, as a wet street shows it: slices hang
/// down from the ground point instead of rising, and the ones nearest the
/// ground are drawn last. No outline.
pub fn rasterize_reflection(sheet: &SliceSheet, params: StackParams) -> StackImage {
    rasterize_inner(sheet, params, None, Fit::Tight, true)
}

/// The buffer a stack is drawn into, before anything is drawn.
struct Frame {
    reach_x: usize,
    reach_y: usize,
    width: usize,
    height: usize,
    origin: (usize, usize),
}

fn frame(w: usize, h: usize, count: usize, params: StackParams, outline: bool, fit: Fit, mirror: bool) -> Frame {
    let (sin, cos) = params.turn.sin_cos();
    let half_w = w as f32 / 2.0;
    let half_h = h as f32 / 2.0;
    // Half extents of one turned, squashed slice, plus a pixel of slack.
    let (reach_x, reach_y) = match fit {
        Fit::Tight => (
            cos.abs() * half_w + sin.abs() * half_h,
            params.squash * (sin.abs() * half_w + cos.abs() * half_h),
        ),
        Fit::AnyTurn => {
            let radius = half_w.hypot(half_h);
            (radius, params.squash * radius)
        }
    };
    let reach_x = reach_x.ceil() as usize + 1;
    let reach_y = reach_y.ceil() as usize + 1;
    let max_lift = lift(count.saturating_sub(1), params.spacing);
    let pad = usize::from(outline);
    let width = 2 * (reach_x + pad);
    let height = 2 * (reach_y + pad) + max_lift;
    let origin = (pad + reach_x, pad + reach_y + if mirror { 0 } else { max_lift });
    Frame { reach_x, reach_y, width, height, origin }
}

/// Width, height and ground origin of the image drawn for a sheet `w` x `h`
/// pixels with `count` slices, without drawing it: `rasterize_fit` (with an
/// outline if `outline`), or `rasterize_reflection` if `mirror`.
pub fn stack_frame(w: usize, h: usize, count: usize, params: StackParams, outline: bool, fit: Fit, mirror: bool) -> (usize, usize, (usize, usize)) {
    let f = frame(w, h, count, params, outline, fit, mirror);
    (f.width, f.height, f.origin)
}

fn rasterize_inner(sheet: &SliceSheet, params: StackParams, outline: Option<Rgba>, fit: Fit, mirror: bool) -> StackImage {
    assert!(params.squash > 0.0, "squash must be positive");
    assert!(params.spacing >= 0.0, "spacing must not be negative");

    let (sin, cos) = params.turn.sin_cos();
    let half_w = sheet.w as f32 / 2.0;
    let half_h = sheet.h as f32 / 2.0;
    let Frame { reach_x, reach_y, width, height, origin } = frame(sheet.w, sheet.h, sheet.count, params, outline.is_some(), fit, mirror);
    // Squashing skips source rows. Put the slice's lowest edge on a pixel
    // boundary so the front row (the facade once stacked) is always sampled.
    let front = params.squash * (sin.abs() * half_w + cos.abs() * half_h);
    let bias = front.ceil() - front;
    let mut pixels = vec![CLEAR; width * height];

    let order: Box<dyn Iterator<Item = usize>> = if mirror { Box::new((0..sheet.count).rev()) } else { Box::new(0..sheet.count) };
    for z in order {
        let lifted = lift(z, params.spacing);
        let center_y = if mirror { origin.1 + lifted } else { origin.1 - lifted };
        for dy in center_y - reach_y..center_y + reach_y {
            let qy = (dy as f32 + 0.5 - center_y as f32 - bias) / params.squash;
            for dx in origin.0 - reach_x..origin.0 + reach_x {
                let qx = dx as f32 + 0.5 - origin.0 as f32;
                // Undo the turn: rotate by -turn.
                let px = cos * qx + sin * qy + half_w;
                let py = -sin * qx + cos * qy + half_h;
                if px < 0.0 || py < 0.0 {
                    continue;
                }
                let (sx, sy) = (px as usize, py as usize);
                if sx >= sheet.w || sy >= sheet.h {
                    continue;
                }
                let color = sheet.get(z, sx, sy);
                if color[3] > 0 {
                    pixels[dy * width + dx] = color;
                }
            }
        }
    }

    let mut image = StackImage { width, height, origin, pixels };
    if let Some(color) = outline {
        draw_outline(&mut image, color);
    }
    image
}

fn lift(z: usize, spacing: f32) -> usize {
    (z as f32 * spacing).round() as usize
}

/// Paints every clear pixel that touches an opaque one (4-neighbourhood).
fn draw_outline(image: &mut StackImage, color: Rgba) {
    let (w, h) = (image.width, image.height);
    let solid = |x: usize, y: usize, px: &[Rgba]| px[y * w + x][3] > 0;
    let source = image.pixels.clone();
    for y in 0..h {
        for x in 0..w {
            if solid(x, y, &source) {
                continue;
            }
            let touches = (x > 0 && solid(x - 1, y, &source))
                || (x + 1 < w && solid(x + 1, y, &source))
                || (y > 0 && solid(x, y - 1, &source))
                || (y + 1 < h && solid(x, y + 1, &source));
            if touches {
                image.pixels[y * w + x] = color;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stacking::sheet::{Voxel, VoxelModel};
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn reflections_hang_below_the_ground_point_top_slice_lowest() {
        let mut model = VoxelModel::new(4, 4, 6);
        for z in 0..6 {
            model.fill(0, 3, 0, 3, z, z, Voxel::glow(40 * z as u8, 10, 200));
        }
        let sheet = model.to_slice_sheet();
        let params = StackParams::new(0.0, 0.6, 1.0);
        let up = rasterize(&sheet, params, None);
        let down = rasterize_reflection(&sheet, params);
        assert_eq!((up.width, up.height), (down.width, down.height));
        let (_, top, _, bottom) = down.opaque_bounds().unwrap();
        // Same footprint at the ground point, then hanging down by the stack height.
        assert!(top <= down.origin.1 && bottom >= down.origin.1 + 5);
        let x = down.origin.0;
        assert_eq!(down.get(x, bottom), [200, 10, 200, 255], "the top slice ends lowest");
        let (_, up_top, _, _) = up.opaque_bounds().unwrap();
        assert_eq!(up.get(x, up_top), [200, 10, 200, 255]);
        // The slice at the ground covers the rest where they overlap.
        assert_eq!(down.get(x, down.origin.1), [0, 10, 200, 255]);
    }

    /// A solid box with a distinct color per slice and per corner row, so any
    /// misplaced pixel changes the picture.
    fn test_sheet(w: usize, h: usize, count: usize) -> SliceSheet {
        let mut sheet = SliceSheet::empty(w, h, count);
        for z in 0..count {
            for y in 0..h {
                for x in 0..w {
                    sheet.set(z, x, y, [z as u8 * 10 + 5, x as u8 * 7, y as u8 * 5, 255]);
                }
            }
        }
        sheet
    }

    fn size(image: &StackImage) -> (usize, usize) {
        let (x0, y0, x1, y1) = image.opaque_bounds().expect("stack drew nothing");
        (x1 - x0 + 1, y1 - y0 + 1)
    }

    #[test]
    fn straight_down_is_one_slice_wide_and_slices_plus_height_tall() {
        let image = rasterize(&test_sheet(12, 22, 9), StackParams::new(0.0, 1.0, 1.0), None);
        assert_eq!(size(&image), (12, 22 + 8));
    }

    #[test]
    fn straight_down_matches_pasting_slices_by_hand() {
        let sheet = test_sheet(12, 22, 9);
        let image = rasterize(&sheet, StackParams::new(0.0, 1.0, 1.0), None);

        let mut expected = vec![CLEAR; image.width * image.height];
        let left = image.origin.0 - sheet.w / 2;
        for z in 0..sheet.count {
            let top = image.origin.1 - sheet.h / 2 - z;
            for y in 0..sheet.h {
                for x in 0..sheet.w {
                    expected[(top + y) * image.width + left + x] = sheet.get(z, x, y);
                }
            }
        }
        assert_eq!(image.pixels, expected);
    }

    #[test]
    fn squash_makes_the_stack_shorter() {
        let sheet = test_sheet(12, 22, 9);
        let flat = rasterize(&sheet, StackParams::new(0.0, 1.0, 1.0), None);
        let tilted = rasterize(&sheet, StackParams::new(0.0, 0.75, 1.0), None);
        assert!(size(&tilted).1 < size(&flat).1);
        assert_eq!(size(&tilted).0, 12);
    }

    #[test]
    fn quarter_turn_is_as_wide_as_the_slice_height() {
        let image = rasterize(&test_sheet(12, 22, 9), StackParams::new(FRAC_PI_2, 1.0, 1.0), None);
        assert_eq!(size(&image).0, 22);
    }

    #[test]
    fn wider_spacing_makes_the_stack_taller() {
        let sheet = test_sheet(12, 22, 9);
        let one = rasterize(&sheet, StackParams::new(0.0, 1.0, 1.0), None);
        let two = rasterize(&sheet, StackParams::new(0.0, 1.0, 2.0), None);
        assert_eq!(size(&two).1, size(&one).1 + 8);
    }

    #[test]
    fn zero_spacing_draws_flat_with_the_top_slice_on_top() {
        let sheet = test_sheet(6, 4, 3);
        let image = rasterize(&sheet, StackParams::new(0.0, 1.0, 0.0), None);
        assert_eq!(size(&image), (6, 4));
        let (x0, y0, _, _) = image.opaque_bounds().unwrap();
        assert_eq!(image.get(x0, y0), sheet.get(2, 0, 0));
    }

    #[test]
    fn outline_rings_the_finished_stack_once() {
        let mut model = VoxelModel::new(4, 4, 3);
        model.fill(0, 3, 0, 3, 0, 2, Voxel::solid(200, 200, 200));
        let sheet = model.to_slice_sheet();
        let outline = [1, 2, 3, 255];
        let plain = rasterize(&sheet, StackParams::new(0.0, 1.0, 1.0), None);
        let lined = rasterize(&sheet, StackParams::new(0.0, 1.0, 1.0), Some(outline));

        assert_eq!(size(&lined), (size(&plain).0 + 2, size(&plain).1 + 2));
        let inside = lined.pixels.iter().filter(|p| **p == outline).count();
        let ring = 2 * (size(&plain).0 + size(&plain).1);
        assert_eq!(inside, ring, "outline must not cut through the body");
    }

    #[test]
    fn any_turn_buffers_keep_size_and_origin_while_turning() {
        let sheet = test_sheet(12, 22, 9);
        let at = |turn: f32| rasterize_fit(&sheet, StackParams::new(turn, 0.75, 1.0), None, Fit::AnyTurn);
        let base = at(0.0);
        for step in 1..24 {
            let turned = at(step as f32 * 0.27);
            assert_eq!((turned.width, turned.height, turned.origin), (base.width, base.height, base.origin));
            let (x0, y0, x1, y1) = turned.opaque_bounds().unwrap();
            assert!(x0 > 0 && y0 > 0 && x1 + 1 < turned.width && y1 + 1 < turned.height, "clipped at step {step}");
        }
    }

    #[test]
    fn squash_never_drops_the_front_wall() {
        // With squash 0.75 one source row in four is skipped; the front row
        // (the facade once stacked) must never be the one skipped.
        let red = [255, 0, 0, 255];
        for depth in 16..32 {
            let mut sheet = SliceSheet::empty(6, depth, 5);
            for z in 0..5 {
                for y in 0..depth {
                    for x in 0..6 {
                        sheet.set(z, x, y, if y == depth - 1 { red } else { [90, 90, 90, 255] });
                    }
                }
            }
            let image = rasterize(&sheet, StackParams::new(0.0, 0.75, 1.0), None);
            let facade = image.pixels.iter().filter(|p| **p == red).count();
            assert!(facade >= 5 * 6, "depth {depth}: only {facade} facade pixels");
        }
    }

    #[test]
    fn the_frame_matches_what_is_drawn() {
        let sheet = test_sheet(12, 22, 9);
        for turn in [0.0, 0.4, 1.9] {
            let params = StackParams::new(turn, 0.6, 1.0);
            let drawn = rasterize(&sheet, params, Some([1, 2, 3, 255]));
            assert_eq!(stack_frame(12, 22, 9, params, true, Fit::Tight, false), (drawn.width, drawn.height, drawn.origin));
            let mirror = rasterize_reflection(&sheet, params);
            assert_eq!(stack_frame(12, 22, 9, params, false, Fit::Tight, true), (mirror.width, mirror.height, mirror.origin));
        }
    }

    #[test]
    fn ground_origin_sits_under_the_slice_center() {
        let sheet = test_sheet(12, 22, 9);
        let image = rasterize(&sheet, StackParams::new(0.0, 1.0, 1.0), None);
        let (x0, _, x1, y1) = image.opaque_bounds().unwrap();
        assert_eq!(image.origin.0, (x0 + x1).div_ceil(2));
        assert_eq!(image.origin.1, y1 + 1 - sheet.h / 2);
    }
}
