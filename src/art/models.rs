//! Procedural voxel art. Every model faces +y (the last row), so the turn math
//! in the rasterizer applies to all of them.

use crate::stacking::sheet::{Voxel, VoxelModel};
use crate::util::rng::Rng;

pub mod palette {
    use crate::stacking::sheet::{Rgba, Voxel};

    pub const OUTLINE: Rgba = [10, 10, 22, 255];

    pub const TIRE: Voxel = Voxel::solid(22, 22, 28);
    pub const GLASS: Voxel = Voxel::solid(40, 62, 92);
    pub const CHROME: Voxel = Voxel::solid(150, 160, 175);
    pub const HEADLIGHT: Voxel = Voxel::glow(255, 244, 200);
    pub const TAILLIGHT: Voxel = Voxel::glow(230, 40, 50);
    pub const SIREN_RED: Voxel = Voxel::glow(255, 40, 60);
    pub const SIREN_BLUE: Voxel = Voxel::glow(50, 120, 255);

    pub const SKIN: [Voxel; 3] = [
        Voxel::solid(224, 172, 130),
        Voxel::solid(160, 110, 75),
        Voxel::solid(100, 66, 46),
    ];
    pub const PANTS: Voxel = Voxel::solid(36, 38, 52);
    pub const HAIR: Voxel = Voxel::solid(28, 22, 20);

    /// Muted night paint jobs for civilian cars.
    pub const CAR_PAINT: [Voxel; 7] = [
        Voxel::solid(120, 36, 44),
        Voxel::solid(40, 104, 110),
        Voxel::solid(96, 100, 60),
        Voxel::solid(112, 116, 128),
        Voxel::solid(36, 48, 96),
        Voxel::solid(196, 180, 140),
        Voxel::solid(200, 150, 40),
    ];

    pub const WALLS: [Voxel; 5] = [
        Voxel::solid(58, 62, 84),
        Voxel::solid(84, 60, 62),
        Voxel::solid(60, 76, 78),
        Voxel::solid(92, 80, 66),
        Voxel::solid(70, 70, 76),
    ];
    pub const ROOF: Voxel = Voxel::solid(44, 48, 62);
    pub const ROOF_DETAIL: Voxel = Voxel::solid(88, 92, 104);
    pub const WINDOW_DARK: Voxel = Voxel::solid(24, 30, 48);
    pub const WINDOW_LIT: [Voxel; 3] = [
        Voxel::glow(255, 190, 90),
        Voxel::glow(255, 214, 150),
        Voxel::glow(150, 210, 255),
    ];
    pub const NEON: [Voxel; 3] = [
        Voxel::glow(255, 60, 170),
        Voxel::glow(60, 230, 255),
        Voxel::glow(255, 120, 40),
    ];

    pub const POLE: Voxel = Voxel::solid(56, 60, 70);
    pub const LAMP: Voxel = Voxel::glow(255, 196, 110);
}

pub const CAR_W: usize = 12;
pub const CAR_D: usize = 22;

/// A small sedan, 12 x 22 px footprint, 9 slices.
pub fn car(paint: Voxel, police: bool) -> VoxelModel {
    use palette::*;
    let mut m = VoxelModel::new(CAR_W, CAR_D, 9);
    let (w, d) = (CAR_W as i32, CAR_D as i32);

    // Wheels poke out of the body at both axles.
    for y0 in [3, d - 7] {
        m.fill(0, 1, y0, y0 + 3, 0, 2, TIRE);
        m.fill(w - 2, w - 1, y0, y0 + 3, 0, 2, TIRE);
    }
    // Lower body.
    m.fill(1, w - 2, 0, d - 1, 1, 4, paint);
    m.fill(1, w - 2, 0, 0, 1, 1, CHROME);
    m.fill(1, w - 2, d - 1, d - 1, 1, 1, CHROME);
    // Lights: front faces +y.
    m.fill(2, 3, d - 1, d - 1, 3, 3, HEADLIGHT);
    m.fill(w - 4, w - 3, d - 1, d - 1, 3, 3, HEADLIGHT);
    m.fill(2, 3, 0, 0, 3, 3, TAILLIGHT);
    m.fill(w - 4, w - 3, 0, 0, 3, 3, TAILLIGHT);
    // Cabin: glass ring with a painted roof.
    m.fill(2, w - 3, 5, d - 6, 5, 6, GLASS);
    m.fill(3, w - 4, 7, d - 8, 5, 6, paint);
    m.fill(2, w - 3, 6, d - 7, 7, 7, paint);

    if police {
        let white = Voxel::solid(220, 222, 228);
        m.fill(2, w - 3, 8, d - 9, 7, 7, white);
        m.fill(1, w - 2, 8, d - 9, 3, 4, white);
        m.fill(3, 5, 10, 11, 8, 8, SIREN_RED);
        m.fill(6, 8, 10, 11, 8, 8, SIREN_BLUE);
    }
    m
}

/// A pedestrian, 5 x 4 px footprint, 12 slices.
pub fn person(shirt: Voxel, skin: Voxel) -> VoxelModel {
    use palette::*;
    let mut m = VoxelModel::new(5, 4, 12);
    m.fill(1, 1, 1, 2, 0, 4, PANTS);
    m.fill(3, 3, 1, 2, 0, 4, PANTS);
    m.fill(1, 3, 1, 2, 5, 8, shirt);
    m.fill(0, 0, 1, 2, 5, 7, shirt);
    m.fill(4, 4, 1, 2, 5, 7, shirt);
    m.fill(0, 0, 1, 2, 4, 4, skin);
    m.fill(4, 4, 1, 2, 4, 4, skin);
    m.fill(2, 2, 1, 2, 9, 9, skin);
    m.fill(1, 3, 1, 3, 10, 10, skin);
    m.fill(1, 3, 0, 2, 11, 11, HAIR);
    m.fill(1, 3, 0, 0, 10, 10, HAIR);
    m
}

/// A street lamp whose arm reaches towards +y.
pub fn street_lamp() -> VoxelModel {
    use palette::*;
    let mut m = VoxelModel::new(3, 7, 24);
    m.fill(1, 1, 1, 1, 0, 21, POLE);
    m.fill(0, 2, 0, 2, 0, 1, POLE);
    m.fill(1, 1, 1, 5, 22, 22, POLE);
    m.fill(0, 2, 4, 6, 21, 21, LAMP);
    m.fill(0, 2, 4, 6, 22, 22, POLE);
    m
}

/// A box building with lit windows on every wall, a roof parapet, rooftop
/// clutter and sometimes a neon strip on the street side (+y).
pub fn building(w: usize, d: usize, floors: usize, rng: &mut Rng) -> VoxelModel {
    use palette::*;
    const FLOOR: usize = 4;
    let h = floors * FLOOR + 3;
    let mut m = VoxelModel::new(w, d, h);
    let (wi, di) = (w as i32, d as i32);
    let wall = *rng.pick(&WALLS);
    let lit_share = rng.range_f32(0.15, 0.5);
    let window_color = *rng.pick(&WINDOW_LIT);
    let top = (floors * FLOOR) as i32;

    // Solid core keeps the roof opaque; the facade gets painted over it.
    m.fill(0, wi - 1, 0, di - 1, 0, top - 1, wall);

    for floor in 0..floors {
        let z0 = (floor * FLOOR) as i32;
        for z in z0 + 1..=z0 + 2 {
            paint_windows(&mut m, wi, di, z, |rng_lit| {
                if rng_lit { window_color } else { WINDOW_DARK }
            }, rng, lit_share);
        }
    }

    if rng.chance(0.55) {
        let neon = *rng.pick(&NEON);
        let x0 = rng.range_i32(2, (wi / 3).max(2));
        let x1 = (wi - 1 - rng.range_i32(2, (wi / 3).max(2))).max(x0);
        m.fill(x0, x1, di - 1, di - 1, 2, 3, neon);
    }

    // Roof slab, parapet ring, clutter.
    m.fill(0, wi - 1, 0, di - 1, top, top, ROOF);
    for x in 0..wi {
        m.set(x, 0, top + 1, Some(wall));
        m.set(x, di - 1, top + 1, Some(wall));
    }
    for y in 0..di {
        m.set(0, y, top + 1, Some(wall));
        m.set(wi - 1, y, top + 1, Some(wall));
    }
    for _ in 0..rng.range_i32(1, 4) {
        let bw = rng.range_i32(3, 7);
        let bd = rng.range_i32(3, 7);
        let x = rng.range_i32(2, (wi - bw - 2).max(2));
        let y = rng.range_i32(2, (di - bd - 2).max(2));
        m.fill(x, x + bw - 1, y, y + bd - 1, top + 1, top + 2, ROOF_DETAIL);
    }
    m
}

/// Windows two pixels wide with a one pixel pier, on all four walls of layer `z`.
fn paint_windows(
    m: &mut VoxelModel,
    w: i32,
    d: i32,
    z: i32,
    window: impl Fn(bool) -> Voxel,
    rng: &mut Rng,
    lit_share: f32,
) {
    let mut column = |x: i32, y: i32, slot: i32, rng: &mut Rng| {
        if slot % 3 != 0 {
            m.set(x, y, z, Some(window(rng.chance(lit_share))));
        }
    };
    for x in 1..w - 1 {
        column(x, 0, x, rng);
        column(x, d - 1, x, rng);
    }
    for y in 1..d - 1 {
        column(0, y, y, rng);
        column(w - 1, y, y, rng);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_have_the_documented_sizes() {
        let car = car(palette::CAR_PAINT[0], false);
        assert_eq!((car.w, car.d, car.h), (CAR_W, CAR_D, 9));
        let building = building(40, 36, 5, &mut Rng::new(3));
        assert_eq!((building.w, building.d, building.h), (40, 36, 23));
    }

    #[test]
    fn car_headlights_are_at_the_front() {
        let car = car(palette::CAR_PAINT[0], false);
        assert_eq!(car.get(2, CAR_D - 1, 3), Some(palette::HEADLIGHT));
        assert_eq!(car.get(2, 0, 3), Some(palette::TAILLIGHT));
    }
}
