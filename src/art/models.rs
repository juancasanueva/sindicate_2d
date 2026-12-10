//! Procedural voxel art at two voxels per world unit (`projection::PPU`).
//! Every model faces +y (the last row), so the turn math in the rasterizer
//! applies to all of them.

use crate::stacking::sheet::{Voxel, VoxelModel};
use crate::util::rng::Rng;

pub mod palette {
    use crate::stacking::sheet::{Rgba, Voxel};

    pub const OUTLINE: Rgba = [10, 10, 22, 255];

    pub const TIRE: Voxel = Voxel::solid(20, 20, 26);
    pub const HUB: Voxel = Voxel::solid(120, 126, 140);
    pub const GLASS: Voxel = Voxel::solid(38, 58, 88);
    pub const GLASS_SHINE: Voxel = Voxel::solid(90, 120, 160);
    pub const CHROME: Voxel = Voxel::solid(150, 160, 175);
    pub const GRILLE: Voxel = Voxel::solid(30, 32, 40);
    pub const HEADLIGHT: Voxel = Voxel::glow(255, 244, 200);
    pub const TAILLIGHT: Voxel = Voxel::glow(230, 40, 50);
    pub const SIREN_RED: Voxel = Voxel::glow(255, 40, 60);
    pub const SIREN_BLUE: Voxel = Voxel::glow(50, 120, 255);
    pub const TAXI_SIGN: Voxel = Voxel::glow(255, 220, 130);
    pub const POLICE_BLACK: Voxel = Voxel::solid(30, 34, 48);
    pub const POLICE_WHITE: Voxel = Voxel::solid(214, 218, 226);
    pub const TAXI_YELLOW: Voxel = Voxel::solid(222, 170, 40);

    pub const SKIN: [Voxel; 3] = [
        Voxel::solid(224, 172, 130),
        Voxel::solid(160, 110, 75),
        Voxel::solid(100, 66, 46),
    ];
    pub const HAIR: [Voxel; 3] = [Voxel::solid(28, 22, 20), Voxel::solid(90, 60, 30), Voxel::solid(160, 150, 140)];
    pub const PANTS: [Voxel; 3] = [Voxel::solid(36, 38, 52), Voxel::solid(60, 60, 66), Voxel::solid(70, 56, 40)];
    pub const SHOES: Voxel = Voxel::solid(18, 18, 22);
    pub const SHIRTS: [Voxel; 6] = [
        Voxel::solid(60, 90, 140),
        Voxel::solid(160, 150, 120),
        Voxel::solid(60, 110, 70),
        Voxel::solid(120, 120, 130),
        Voxel::solid(150, 70, 60),
        Voxel::solid(200, 190, 170),
    ];
    pub const POLICE_SHIRT: Voxel = Voxel::solid(40, 50, 90);

    /// Muted night paint jobs for civilian cars.
    pub const CAR_PAINT: [Voxel; 7] = [
        Voxel::solid(120, 36, 44),
        Voxel::solid(40, 104, 110),
        Voxel::solid(96, 100, 60),
        Voxel::solid(112, 116, 128),
        Voxel::solid(36, 48, 96),
        Voxel::solid(196, 180, 140),
        Voxel::solid(70, 40, 80),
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
    pub const NEON: [Voxel; 5] = [
        Voxel::glow(255, 60, 170),
        Voxel::glow(60, 230, 255),
        Voxel::glow(255, 120, 40),
        Voxel::glow(110, 255, 140),
        Voxel::glow(180, 100, 255),
    ];
    pub const SIGN_BACK: Voxel = Voxel::solid(22, 18, 32);

    pub const POLE: Voxel = Voxel::solid(56, 60, 70);
    pub const LAMP: Voxel = Voxel::glow(255, 196, 110);
    pub const SIGNAL_OFF: Voxel = Voxel::solid(40, 40, 44);
    pub const SIGNAL: [Voxel; 3] = [Voxel::glow(80, 255, 140), Voxel::glow(255, 200, 40), Voxel::glow(255, 50, 50)];
    pub const PALM_TRUNK: Voxel = Voxel::solid(110, 84, 60);
    pub const PALM_RING: Voxel = Voxel::solid(80, 60, 44);
    pub const PALM_LEAF: Voxel = Voxel::solid(50, 96, 60);
    pub const PALM_LEAF_DARK: Voxel = Voxel::solid(34, 70, 46);
}

/// Car footprint in voxels (12 x 22 world units).
pub const CAR_W: usize = 24;
pub const CAR_D: usize = 44;
const CAR_H: usize = 18;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Sedan,
    Van,
    Taxi,
    Police,
}

/// A car facing +y. All bodies share one footprint so collisions agree.
pub fn car(body: Body, paint: Voxel) -> VoxelModel {
    use palette::*;
    let mut m = VoxelModel::new(CAR_W, CAR_D, CAR_H);
    let (w, d) = (CAR_W as i32, CAR_D as i32);
    let (paint, doors) = match body {
        Body::Police => (POLICE_BLACK, POLICE_WHITE),
        Body::Taxi => (TAXI_YELLOW, TAXI_YELLOW),
        _ => (paint, paint),
    };

    // Wheels with hub caps on the outside face.
    for y0 in [6, d - 14] {
        for x0 in [0, w - 4] {
            m.fill(x0, x0 + 3, y0, y0 + 7, 0, 5, TIRE);
            let hub_x = if x0 == 0 { 0 } else { w - 1 };
            m.fill(hub_x, hub_x, y0 + 2, y0 + 5, 2, 3, HUB);
        }
    }
    // Lower body, doors and bumpers.
    m.fill(2, w - 3, 1, d - 2, 2, 8, paint);
    m.fill(2, w - 3, 15, d - 16, 3, 8, doors);
    m.fill(3, w - 4, 0, 0, 2, 4, CHROME);
    m.fill(3, w - 4, d - 1, d - 1, 2, 4, CHROME);
    for x in [2, w - 3] {
        m.fill(x, x, d / 2 - 1, d / 2 - 1, 3, 8, Voxel::solid(20, 20, 26));
    }
    // Front: grille and headlights. Rear: tail lights.
    m.fill(8, w - 9, d - 2, d - 2, 4, 6, GRILLE);
    m.fill(3, 6, d - 2, d - 2, 6, 7, HEADLIGHT);
    m.fill(w - 7, w - 4, d - 2, d - 2, 6, 7, HEADLIGHT);
    m.fill(3, 6, 1, 1, 6, 7, TAILLIGHT);
    m.fill(w - 7, w - 4, 1, 1, 6, 7, TAILLIGHT);
    // Side mirrors.
    m.set(1, d - 15, 9, Some(paint));
    m.set(w - 2, d - 15, 9, Some(paint));

    match body {
        Body::Van => {
            // Tall box with a short nose.
            m.fill(2, w - 3, 1, d - 9, 9, 16, paint);
            m.fill(2, w - 3, d - 12, d - 9, 10, 14, GLASS);
            m.fill(3, w - 4, d - 11, d - 9, 11, 11, GLASS_SHINE);
            m.fill(2, 2, 14, d - 14, 11, 13, GLASS);
            m.fill(w - 3, w - 3, 14, d - 14, 11, 13, GLASS);
            m.fill(3, w - 4, 2, d - 10, 17, 17, paint);
        }
        _ => {
            // Hood and trunk, cabin with glass all round, roof.
            m.fill(2, w - 3, d - 13, d - 2, 9, 9, paint);
            m.fill(2, w - 3, 1, 9, 9, 9, paint);
            m.fill(3, w - 4, 10, d - 14, 9, 13, GLASS);
            m.fill(4, w - 5, 12, d - 16, 9, 13, paint);
            m.fill(4, w - 5, d - 16, d - 14, 12, 13, GLASS_SHINE);
            m.fill(4, w - 5, 12, d - 17, 14, 14, paint);
        }
    }
    match body {
        Body::Taxi => {
            m.fill(9, w - 10, 18, 21, 15, 16, TAXI_SIGN);
        }
        Body::Police => {
            m.fill(4, w - 5, 12, d - 17, 14, 14, POLICE_WHITE);
            m.fill(5, w / 2 - 1, 19, 21, 15, 15, SIREN_RED);
            m.fill(w / 2, w - 6, 19, 21, 15, 15, SIREN_BLUE);
        }
        _ => {}
    }
    m
}

/// Person footprint in voxels. Standing and lying poses share it so they can
/// be frames of one stack.
const PERSON_W: usize = 12;
const PERSON_D: usize = 28;
const PERSON_H: usize = 26;

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub shirt: Voxel,
    pub pants: Voxel,
    pub skin: Voxel,
    pub hair: Voxel,
}

impl Look {
    pub fn random(rng: &mut Rng) -> Self {
        use palette::*;
        Self { shirt: *rng.pick(&SHIRTS), pants: *rng.pick(&PANTS), skin: *rng.pick(&SKIN), hair: *rng.pick(&HAIR) }
    }

    pub fn police() -> Self {
        use palette::*;
        Self { shirt: POLICE_SHIRT, pants: POLICE_SHIRT, skin: SKIN[1], hair: HAIR[0] }
    }

    /// A Glass Saints gang member: white jacket, black trousers.
    pub fn rival() -> Self {
        use palette::*;
        Self { shirt: Voxel::solid(226, 230, 238), pants: Voxel::solid(22, 22, 28), skin: SKIN[2], hair: HAIR[0] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    Stand,
    /// Walk cycle frames, left leg forward / right leg forward.
    StepLeft,
    StepRight,
    /// Knocked down, lying on the ground.
    Down,
    /// Thrown through the air: on the back, arms flung up and legs kicked out.
    Flail,
}

/// Frame order used by every person stack.
pub const PERSON_POSES: [Pose; 5] = [Pose::Stand, Pose::StepLeft, Pose::StepRight, Pose::Down, Pose::Flail];

pub fn person(look: Look, pose: Pose) -> VoxelModel {
    use palette::*;
    let mut m = VoxelModel::new(PERSON_W, PERSON_D, PERSON_H);
    let cy = PERSON_D as i32 / 2;
    if pose == Pose::Down {
        // Lying on the back along y, head at the front.
        m.fill(3, 8, cy - 12, cy - 3, 0, 2, look.pants);
        m.fill(3, 4, cy - 13, cy - 12, 0, 2, SHOES);
        m.fill(7, 8, cy - 13, cy - 12, 0, 2, SHOES);
        m.fill(2, 9, cy - 2, cy + 6, 0, 3, look.shirt);
        m.fill(0, 1, cy - 1, cy + 5, 0, 1, look.shirt);
        m.fill(10, 11, cy - 1, cy + 5, 0, 1, look.shirt);
        m.fill(4, 7, cy + 7, cy + 11, 0, 3, look.skin);
        m.fill(4, 7, cy + 11, cy + 11, 0, 3, look.hair);
        return m;
    }
    if pose == Pose::Flail {
        // Torso and head flat, limbs flung up and out: arms reach past the
        // head, legs kick up and apart behind.
        m.fill(2, 9, cy - 2, cy + 5, 2, 5, look.shirt);
        m.fill(4, 7, cy + 6, cy + 9, 2, 6, look.skin);
        m.fill(4, 7, cy + 10, cy + 10, 2, 6, look.hair);
        for (x0, x1) in [(0, 1), (10, 11)] {
            m.fill(x0, x1, cy + 3, cy + 5, 4, 9, look.shirt);
            m.fill(x0, x1, cy + 6, cy + 9, 9, 11, look.shirt);
            m.fill(x0, x1, cy + 10, cy + 11, 10, 12, look.skin);
        }
        for (x0, x1, shoe) in [(1, 3, 1), (8, 10, 9)] {
            m.fill(x0, x1, cy - 7, cy - 3, 3, 7, look.pants);
            m.fill(x0, x1, cy - 11, cy - 8, 7, 10, look.pants);
            m.fill(shoe, shoe + 1, cy - 13, cy - 12, 9, 11, SHOES);
        }
        return m;
    }
    let (left, right) = match pose {
        Pose::StepLeft => (2, -2),
        Pose::StepRight => (-2, 2),
        _ => (0, 0),
    };
    // Legs and shoes (stride along y), body, swinging arms, head.
    for (x0, stride) in [(3, left), (7, right)] {
        m.fill(x0, x0 + 1, cy - 1 + stride, cy + stride, 2, 10, look.pants);
        m.fill(x0, x0 + 1, cy - 1 + stride, cy + 1 + stride, 0, 1, SHOES);
    }
    m.fill(2, 9, cy - 2, cy + 1, 11, 19, look.shirt);
    for (x0, swing) in [(0, right), (10, left)] {
        m.fill(x0, x0 + 1, cy - 1 + swing / 2, cy + swing / 2, 12, 18, look.shirt);
        m.fill(x0, x0 + 1, cy - 1 + swing / 2, cy + swing / 2, 11, 11, look.skin);
    }
    m.fill(5, 6, cy - 1, cy, 20, 20, look.skin);
    m.fill(4, 7, cy - 2, cy + 1, 21, 24, look.skin);
    m.fill(4, 7, cy - 2, cy - 2, 21, 25, look.hair);
    m.fill(4, 7, cy - 2, cy + 1, 25, 25, look.hair);
    m
}

/// A street lamp whose arm reaches towards +y.
pub fn street_lamp() -> VoxelModel {
    use palette::*;
    let mut m = VoxelModel::new(6, 16, 48);
    m.fill(2, 3, 2, 3, 0, 43, POLE);
    m.fill(1, 4, 1, 4, 0, 3, POLE);
    m.fill(2, 3, 2, 12, 44, 45, POLE);
    m.fill(1, 4, 9, 14, 43, 43, LAMP);
    m.fill(1, 4, 9, 14, 44, 46, POLE);
    m
}

/// A traffic signal on a pole; the arm reaches +x over the road and the lamp
/// box faces both ways along y. `lit` picks green, yellow or red.
pub fn traffic_signal(lit: usize) -> VoxelModel {
    use palette::*;
    let mut m = VoxelModel::new(28, 6, 40);
    m.fill(1, 2, 2, 3, 0, 36, POLE);
    m.fill(1, 26, 2, 3, 35, 36, POLE);
    m.fill(21, 24, 1, 4, 26, 37, SIGNAL_OFF);
    for (i, z) in [(0, 27), (1, 30), (2, 33)] {
        let lamp = if i == lit { SIGNAL[i] } else { SIGNAL_OFF };
        m.fill(22, 23, 0, 0, z, z + 1, lamp);
        m.fill(22, 23, 5, 5, z, z + 1, lamp);
    }
    m
}

/// A leaning palm tree.
pub fn palm(rng: &mut Rng) -> VoxelModel {
    use palette::*;
    let height = rng.range_i32(50, 62);
    let lean = rng.range_f32(-0.12, 0.12);
    let mut m = VoxelModel::new(40, 40, height as usize + 6);
    let c = 20.0;
    let mut top = (c, c);
    for z in 0..height {
        let x = c + lean * z as f32;
        let ring = if z % 5 == 0 { PALM_RING } else { PALM_TRUNK };
        m.fill(x as i32 - 1, x as i32 + 1, c as i32 - 1, c as i32 + 1, z, z, ring);
        top = (x, c);
    }
    let spin = rng.range_f32(0.0, 1.0);
    for k in 0..9 {
        let angle = (k as f32 + spin) * std::f32::consts::TAU / 9.0;
        let dir = (angle.cos(), angle.sin());
        let leaf = if k % 2 == 0 { PALM_LEAF } else { PALM_LEAF_DARK };
        for r in 0..17 {
            let r = r as f32;
            let x = top.0 + dir.0 * r;
            let y = top.1 + dir.1 * r;
            let z = height as f32 + 3.0 - r * r / 40.0;
            m.fill(x as i32, x as i32 + 1, y as i32, y as i32 + 1, z as i32, z as i32, leaf);
        }
    }
    m.fill(top.0 as i32 - 1, top.0 as i32 + 1, 19, 21, height, height + 2, PALM_LEAF_DARK);
    m
}

pub fn trash_bin() -> VoxelModel {
    let mut m = VoxelModel::new(6, 6, 11);
    m.fill(0, 5, 0, 5, 0, 9, Voxel::solid(40, 70, 56));
    m.fill(0, 5, 0, 5, 10, 10, Voxel::solid(30, 52, 42));
    m
}

pub fn hydrant() -> VoxelModel {
    let mut m = VoxelModel::new(4, 4, 9);
    m.fill(0, 3, 0, 3, 0, 6, Voxel::solid(170, 40, 40));
    m.fill(1, 2, 1, 2, 7, 8, Voxel::solid(190, 60, 50));
    m
}

pub fn news_box() -> VoxelModel {
    let mut m = VoxelModel::new(6, 5, 11);
    m.fill(0, 5, 0, 4, 0, 10, Voxel::solid(40, 70, 140));
    m.fill(1, 4, 4, 4, 6, 8, Voxel::solid(200, 200, 190));
    m
}

/// A gun lying on the street, `length` voxels long, with a glowing `accent`
/// stripe so it can be spotted at night.
pub fn gun(length: usize, accent: Voxel) -> VoxelModel {
    const STEEL: Voxel = Voxel::solid(46, 48, 58);
    const GRIP: Voxel = Voxel::solid(70, 52, 40);
    let l = length as i32;
    let mut m = VoxelModel::new(5, length, 3);
    m.fill(1, 3, 0, l - 1, 0, 1, STEEL);
    m.fill(0, 4, 0, 3, 0, 1, GRIP);
    m.fill(2, 2, 4, l - 2, 2, 2, accent);
    m
}

/// A body-armour vest lying flat, with light straps and a reflective strip.
pub fn vest() -> VoxelModel {
    const CLOTH: Voxel = Voxel::solid(36, 44, 74);
    const STRAP: Voxel = Voxel::solid(150, 152, 164);
    let mut m = VoxelModel::new(12, 12, 4);
    m.fill(0, 11, 0, 11, 0, 2, CLOTH);
    m.fill(4, 7, 9, 11, 0, 2, CLOTH);
    m.fill(0, 11, 3, 3, 3, 3, STRAP);
    m.fill(0, 11, 8, 8, 3, 3, STRAP);
    m.fill(2, 9, 5, 6, 3, 3, Voxel::glow(255, 200, 90));
    m
}

/// A weapon cache: a wooden crate with steel bands and a glowing `accent`
/// stripe round the lid, so it can be spotted down the street.
pub fn cache_crate(accent: Voxel) -> VoxelModel {
    const WOOD: Voxel = Voxel::solid(104, 84, 52);
    const WOOD_DARK: Voxel = Voxel::solid(70, 54, 34);
    const BAND: Voxel = Voxel::solid(60, 64, 76);
    let mut m = VoxelModel::new(16, 12, 10);
    m.fill(0, 15, 0, 11, 0, 7, WOOD);
    for x in [3, 7, 11] {
        m.fill(x, x, 0, 11, 0, 7, WOOD_DARK);
    }
    m.fill(0, 15, 0, 11, 1, 1, BAND);
    m.fill(0, 15, 0, 11, 6, 6, BAND);
    m.fill(0, 15, 0, 11, 8, 8, WOOD_DARK);
    m.fill(0, 15, 0, 0, 7, 8, accent);
    m.fill(0, 15, 11, 11, 7, 8, accent);
    m.fill(0, 0, 0, 11, 7, 8, accent);
    m.fill(15, 15, 0, 11, 7, 8, accent);
    m.fill(5, 10, 4, 7, 9, 9, accent);
    m
}

/// A duffel bag lying on the street: dark canvas, a strap, and a glowing
/// `accent` tag so it can be spotted.
pub fn bag(accent: Voxel) -> VoxelModel {
    const CANVAS: Voxel = Voxel::solid(78, 66, 58);
    const STRAP: Voxel = Voxel::solid(150, 128, 96);
    let mut m = VoxelModel::new(20, 12, 10);
    m.fill(2, 17, 1, 10, 0, 6, CANVAS);
    m.fill(0, 19, 3, 8, 1, 5, CANVAS);
    m.fill(4, 15, 5, 6, 7, 8, STRAP);
    m.fill(6, 6, 0, 11, 0, 7, STRAP);
    m.fill(13, 13, 0, 11, 0, 7, STRAP);
    m.fill(8, 11, 0, 0, 2, 5, accent);
    m.fill(8, 11, 11, 11, 2, 5, accent);
    m
}

/// Helicopter footprint in voxels, rotor disc included (39 x 56 world units).
/// The body is drawn in design units 1.4 times smaller, then scaled up.
pub const HELI_W: usize = 78;
pub const HELI_D: usize = 112;
pub const HELI_H: usize = 34;
const HELI_SCALE: f32 = 1.4;
/// Layer of the main rotor blades, just over the hub.
pub const ROTOR_Z: usize = 32;
/// Frames of the turning rotor; a four-blade rotor looks the same after a
/// quarter turn, so the frames step it by 22.5 degrees.
pub const ROTOR_FRAMES: usize = 4;

/// A copy of `m` resized to `w` x `d` x `h` voxels, nearest sampling.
fn resized(m: &VoxelModel, w: usize, d: usize, h: usize) -> VoxelModel {
    let mut out = VoxelModel::new(w, d, h);
    let src = |t: usize, from: usize, to: usize| (((t as f32 + 0.5) * from as f32 / to as f32) as usize).min(from - 1);
    for z in 0..h {
        for y in 0..d {
            for x in 0..w {
                out.set(x as i32, y as i32, z as i32, m.get(src(x, m.w, w), src(y, m.d, d), src(z, m.h, h)));
            }
        }
    }
    out
}

/// A police helicopter facing +y: cabin with a glass nose, tail boom and fin,
/// skids, a searchlight under the nose. `frame` turns the main and tail rotors.
pub fn helicopter(frame: usize) -> VoxelModel {
    let body = helicopter_body(frame);
    let mut m = resized(&body, HELI_W, HELI_D, HELI_H);
    // Main rotor: four blades through the hub, turned by the frame, drawn at
    // full resolution so they stay thin.
    const BLADE: Voxel = Voxel::solid(132, 138, 156);
    const TIP: Voxel = Voxel::solid(200, 70, 60);
    let angle = (frame % ROTOR_FRAMES) as f32 * std::f32::consts::FRAC_PI_2 / ROTOR_FRAMES as f32;
    let hub = bevy::math::Vec2::new(28.0, 51.0) * HELI_SCALE - 0.5;
    let reach = 27.0 * HELI_SCALE;
    for blade in 0..4 {
        let along = bevy::math::Vec2::from_angle(angle + blade as f32 * std::f32::consts::FRAC_PI_2);
        let mut t = 0.0;
        while t <= reach {
            for s in [-0.7, 0.0, 0.7] {
                let p = hub + along * t + along.perp() * s;
                let color = if t > reach - 3.0 { TIP } else { BLADE };
                m.set(p.x.round() as i32, p.y.round() as i32, ROTOR_Z as i32, Some(color));
            }
            t += 0.5;
        }
    }
    m
}

/// The helicopter without its main rotor, in design units.
fn helicopter_body(frame: usize) -> VoxelModel {
    use palette::*;
    const BODY: Voxel = Voxel::solid(34, 40, 60);
    const BELLY: Voxel = Voxel::solid(24, 28, 40);
    const SKID: Voxel = Voxel::solid(70, 74, 86);
    const BLADE: Voxel = Voxel::solid(120, 126, 142);
    const STRIPE: Voxel = Voxel::glow(60, 110, 255);
    const NAV_RED: Voxel = Voxel::glow(255, 50, 60);
    const NAV_GREEN: Voxel = Voxel::glow(70, 255, 120);
    const STROBE: Voxel = Voxel::glow(255, 255, 255);
    const LAMP: Voxel = Voxel::glow(225, 236, 255);
    let mut m = VoxelModel::new(56, 80, 24);

    // Skids on struts.
    for (x, strut) in [(18, (18, 21)), (36, (34, 37))] {
        m.fill(x, x + 1, 40, 70, 0, 0, SKID);
        m.fill(x, x + 1, 71, 71, 1, 1, SKID);
        for y in [46, 63] {
            m.fill(strut.0, strut.1, y, y + 1, 1, 4, SKID);
        }
    }
    // Cabin: belly, body, a white stripe, the rounded glass nose.
    m.fill(22, 33, 42, 66, 4, 5, BELLY);
    m.fill(21, 34, 42, 64, 6, 14, BODY);
    m.fill(21, 34, 42, 58, 8, 8, POLICE_WHITE);
    m.fill(21, 34, 42, 58, 7, 7, STRIPE);
    m.fill(22, 33, 65, 68, 5, 13, BODY);
    m.fill(24, 31, 69, 71, 6, 11, BODY);
    m.fill(22, 33, 59, 68, 10, 14, GLASS);
    m.fill(24, 31, 69, 71, 9, 11, GLASS);
    m.fill(24, 31, 63, 67, 14, 14, GLASS_SHINE);
    m.fill(21, 21, 48, 56, 10, 13, GLASS);
    m.fill(34, 34, 48, 56, 10, 13, GLASS);
    m.fill(22, 33, 42, 58, 15, 15, POLICE_WHITE);
    // Engine housing, mast and hub.
    m.fill(24, 31, 42, 56, 16, 18, BODY);
    m.fill(25, 30, 40, 44, 15, 17, BELLY);
    m.fill(27, 28, 49, 52, 19, 21, SKID);
    m.fill(26, 29, 49, 52, 22, 22, BELLY);
    // Searchlight under the nose, navigation lights on the sides.
    m.fill(26, 29, 66, 68, 3, 4, LAMP);
    m.fill(20, 20, 52, 53, 12, 13, NAV_RED);
    m.fill(35, 35, 52, 53, 12, 13, NAV_GREEN);
    // Tail boom, stabilizer, fin with a strobe.
    m.fill(26, 29, 20, 41, 10, 13, BODY);
    m.fill(27, 28, 4, 19, 11, 12, BODY);
    m.fill(21, 34, 14, 16, 11, 11, BODY);
    m.fill(27, 28, 3, 9, 13, 21, BODY);
    m.fill(27, 28, 8, 9, 13, 21, POLICE_WHITE);
    m.set(27, 4, 22, Some(STROBE));
    m.set(28, 4, 22, Some(STROBE));
    // Tail rotor on the right of the fin, upright or level by turns.
    if frame.is_multiple_of(2) {
        m.fill(29, 29, 5, 6, 12, 22, BLADE);
    } else {
        m.fill(29, 29, 1, 10, 16, 17, BLADE);
    }
    m
}

/// A box building with lit windows on every wall, a roof parapet, rooftop
/// clutter, and on the street side (+y) sometimes a neon strip.
pub fn building(w: usize, d: usize, floors: usize, rng: &mut Rng) -> VoxelModel {
    use palette::*;
    const FLOOR: usize = 8;
    let h = floors * FLOOR + 5;
    let mut m = VoxelModel::new(w, d, h);
    let (wi, di) = (w as i32, d as i32);
    let wall = *rng.pick(&WALLS);
    let lit_share = rng.range_f32(0.15, 0.5);
    let window_color = *rng.pick(&WINDOW_LIT);
    let top = (floors * FLOOR) as i32;

    // Solid core: at squash 0.6 a slice shows a band almost two voxels deep,
    // so a thin shell would show holes once turned.
    m.fill(0, wi - 1, 0, di - 1, 0, top - 1, wall);
    for floor in 0..floors {
        let z0 = (floor * FLOOR) as i32;
        let lit = |rng: &mut Rng| if rng.chance(lit_share) { window_color } else { WINDOW_DARK };
        // Windows 3 wide, 4 tall, 2 px piers, painted 2 deep; one pane decision per window.
        let mut x = 2;
        while x + 3 < wi - 1 {
            let (south, north) = (lit(rng), lit(rng));
            m.fill(x, x + 2, di - 2, di - 1, z0 + 2, z0 + 5, south);
            m.fill(x, x + 2, 0, 1, z0 + 2, z0 + 5, north);
            x += 5;
        }
        let mut y = 2;
        while y + 3 < di - 1 {
            let (west, east) = (lit(rng), lit(rng));
            m.fill(0, 1, y, y + 2, z0 + 2, z0 + 5, west);
            m.fill(wi - 2, wi - 1, y, y + 2, z0 + 2, z0 + 5, east);
            y += 5;
        }
    }

    // Upright neon signs, only on the walls the camera sees: south (+y) and
    // east (x = 0, since the model is turned half a circle to face south).
    if floors >= 3 {
        if rng.chance(0.6) {
            neon_sign(&mut m, rng, Wall::South, top);
        }
        if rng.chance(0.45) {
            neon_sign(&mut m, rng, Wall::East, top);
        }
    }

    if rng.chance(0.55) {
        let neon = *rng.pick(&NEON);
        let x0 = rng.range_i32(4, (wi / 3).max(4));
        let x1 = (wi - 1 - rng.range_i32(4, (wi / 3).max(4))).max(x0);
        m.fill(x0, x1, di - 2, di - 1, 6, 7, neon);
    }

    m.fill(0, wi - 1, 0, di - 1, top, top, ROOF);
    for z in top + 1..=top + 2 {
        m.fill(0, wi - 1, 0, 0, z, z, wall);
        m.fill(0, wi - 1, di - 1, di - 1, z, z, wall);
        m.fill(0, 0, 0, di - 1, z, z, wall);
        m.fill(wi - 1, wi - 1, 0, di - 1, z, z, wall);
    }
    for _ in 0..rng.range_i32(1, 4) {
        let bw = rng.range_i32(6, 14);
        let bd = rng.range_i32(6, 14);
        let x = rng.range_i32(4, (wi - bw - 4).max(4));
        let y = rng.range_i32(4, (di - bd - 4).max(4));
        m.fill(x, x + bw - 1, y, y + bd - 1, top + 1, top + 4, ROOF_DETAIL);
    }
    m
}

#[derive(Clone, Copy)]
enum Wall {
    South,
    East,
}

/// A tall sign flat on a wall: a neon tube frame around a dark panel with
/// rows of lit glyph strokes.
fn neon_sign(m: &mut VoxelModel, rng: &mut Rng, wall: Wall, top: i32) {
    use palette::*;
    const WIDTH: i32 = 12;
    let length = match wall {
        Wall::South => m.w,
        Wall::East => m.d,
    } as i32;
    if length < WIDTH + 8 || top < 24 {
        return;
    }
    let (tube, glyph) = (*rng.pick(&NEON), *rng.pick(&NEON));
    let a0 = rng.range_i32(3, length - WIDTH - 3);
    let z0 = rng.range_i32(9, 13);
    let z1 = (z0 + rng.range_i32(12, 28)).min(top - 3);
    let mut put = |along: i32, z: i32, voxel: Voxel| match wall {
        Wall::South => m.set(along, m.d as i32 - 1, z, Some(voxel)),
        Wall::East => m.set(0, along, z, Some(voxel)),
    };
    for z in z0..=z1 {
        // One glyph per three rows, a random stroke pattern across.
        let strokes = rng.next_u64();
        for i in 0..WIDTH {
            let edge = i == 0 || i == WIDTH - 1 || z == z0 || z == z1;
            let lit = (z - z0) % 3 != 0 && (strokes >> i) & 1 == 1;
            put(a0 + i, z, if edge { tube } else if lit { glyph } else { SIGN_BACK });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cars_share_one_footprint() {
        for body in [Body::Sedan, Body::Van, Body::Taxi, Body::Police] {
            let car = car(body, palette::CAR_PAINT[0]);
            assert_eq!((car.w, car.d, car.h), (CAR_W, CAR_D, CAR_H), "{body:?}");
        }
    }

    #[test]
    fn car_headlights_are_at_the_front() {
        let car = car(Body::Sedan, palette::CAR_PAINT[0]);
        assert_eq!(car.get(3, CAR_D - 2, 6), Some(palette::HEADLIGHT));
        assert_eq!(car.get(3, 1, 6), Some(palette::TAILLIGHT));
    }

    #[test]
    fn person_poses_share_one_size_and_differ() {
        let look = Look::random(&mut Rng::new(1));
        let poses: Vec<_> = PERSON_POSES.iter().map(|&p| person(look, p).to_slice_sheet()).collect();
        assert!(poses.iter().all(|s| (s.w, s.h, s.count) == (poses[0].w, poses[0].h, poses[0].count)));
        assert_ne!(poses[0], poses[1]);
        assert_ne!(poses[1], poses[2]);
        assert_ne!(poses[0], poses[3]);
        // The airborne pose is its own frame, unlike lying down or standing.
        assert_eq!(PERSON_POSES[4], Pose::Flail);
        assert_ne!(poses[4], poses[3]);
        assert_ne!(poses[4], poses[0]);
    }

    #[test]
    fn signal_frames_light_one_lamp_each() {
        for lit in 0..3 {
            let lamps = palette::SIGNAL.iter().filter(|&&s| traffic_signal(lit).get(22, 0, [27, 30, 33][lit]) == Some(s)).count();
            assert_eq!(lamps, 1);
        }
    }

    #[test]
    fn neon_signs_hang_only_on_walls_the_camera_sees() {
        let mut signs = 0;
        for seed in 0..30 {
            let b = building(60, 50, 6, &mut Rng::new(seed));
            for z in 9..b.h {
                for y in 0..b.d {
                    for x in 0..b.w {
                        if b.get(x, y, z) == Some(palette::SIGN_BACK) {
                            assert!(y == b.d - 1 || x == 0, "sign at {x},{y},{z}");
                            signs += 1;
                        }
                    }
                }
            }
        }
        assert!(signs > 0);
    }

    #[test]
    fn helicopter_rotor_frames_share_one_size_and_turn() {
        let frames: Vec<_> = (0..ROTOR_FRAMES).map(|f| helicopter(f).to_slice_sheet()).collect();
        assert!(frames.iter().all(|s| (s.w, s.h, s.count) == (HELI_W, HELI_D, HELI_H)));
        for pair in frames.windows(2) {
            assert_ne!(pair[0], pair[1]);
        }
        let cells = |m: &VoxelModel, z: usize| -> Vec<(usize, usize)> {
            (0..m.d).flat_map(|y| (0..m.w).map(move |x| (x, y))).filter(|&(x, y)| m.get(x, y, z).is_some()).collect()
        };
        // The blades reach well past the cabin (about 20 voxels wide) and stay inside the model.
        for f in 0..ROTOR_FRAMES {
            let blade = cells(&helicopter(f), ROTOR_Z);
            let span = |pick: fn(&(usize, usize)) -> usize| blade.iter().map(pick).max().unwrap() - blade.iter().map(pick).min().unwrap();
            assert!(span(|p| p.0).max(span(|p| p.1)) >= 60, "frame {f}");
            assert!(blade.iter().all(|&(x, y)| x > 0 && y > 0 && x < HELI_W - 1 && y < HELI_D - 1), "frame {f} clipped");
        }
        // The searchlight is under the nose, at the front (+y); the tail fin at the back.
        let heli = helicopter(0);
        let lamp = (0..8).flat_map(|z| cells(&heli, z).into_iter().map(move |c| (c, z))).filter(|((x, y), z)| heli.get(*x, *y, *z).is_some_and(|v| v.emissive)).map(|((_, y), _)| y);
        assert!(lamp.min().unwrap() > HELI_D * 3 / 4);
        assert!(cells(&heli, 26).iter().any(|&(_, y)| y < HELI_D / 5), "the tail fin stands at the back");
    }

    #[test]
    fn building_height_follows_floors() {
        let building = building(80, 72, 5, &mut Rng::new(3));
        assert_eq!((building.w, building.d, building.h), (80, 72, 45));
    }
}
