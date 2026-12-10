//! Procedural voxel art at two voxels per world unit (`projection::PPU`).
//! Every model faces +y (the last row), so the turn math in the rasterizer
//! applies to all of them.

use crate::city::layout::{District, LandmarkKind};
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

    /// Glasshill: dark glass and steel.
    pub const GLASSHILL_WALLS: [Voxel; 4] =
        [Voxel::solid(40, 52, 74), Voxel::solid(34, 58, 72), Voxel::solid(58, 62, 82), Voxel::solid(30, 40, 60)];
    /// Kettle Row: brick.
    pub const KETTLE_WALLS: [Voxel; 4] =
        [Voxel::solid(116, 60, 50), Voxel::solid(98, 54, 46), Voxel::solid(128, 78, 58), Voxel::solid(90, 66, 54)];
    /// Lantern Mile: painted shopfronts.
    pub const LANTERN_WALLS: [Voxel; 4] =
        [Voxel::solid(124, 96, 66), Voxel::solid(72, 100, 108), Voxel::solid(116, 72, 96), Voxel::solid(98, 104, 72)];
    /// Cutwater: corrugated sheet.
    pub const DOCKS_WALLS: [Voxel; 4] =
        [Voxel::solid(80, 86, 92), Voxel::solid(102, 72, 54), Voxel::solid(62, 84, 78), Voxel::solid(72, 76, 100)];
    /// Saltgarden: limestone, lime-wash and faded ochre.
    pub const SALTGARDEN_WALLS: [Voxel; 4] =
        [Voxel::solid(176, 166, 140), Voxel::solid(190, 184, 168), Voxel::solid(168, 138, 96), Voxel::solid(150, 150, 132)];
    /// Saltgarden's garden walls, terracotta roofs, shutters and greenery.
    pub const GARDEN_WALL: Voxel = Voxel::solid(124, 116, 98);
    pub const GARDEN_COPING: Voxel = Voxel::solid(150, 142, 120);
    pub const TERRACOTTA: [Voxel; 2] = [Voxel::solid(150, 70, 46), Voxel::solid(126, 58, 40)];
    pub const SHUTTER: Voxel = Voxel::solid(46, 92, 72);
    pub const LAWN: Voxel = Voxel::solid(34, 58, 38);
    pub const HEDGE: Voxel = Voxel::solid(40, 82, 48);
    pub const HEDGE_DARK: Voxel = Voxel::solid(28, 62, 38);
    pub const CONTAINERS: [Voxel; 7] = [
        Voxel::solid(150, 58, 40),
        Voxel::solid(38, 86, 130),
        Voxel::solid(58, 116, 72),
        Voxel::solid(176, 136, 46),
        Voxel::solid(104, 106, 116),
        Voxel::solid(132, 48, 78),
        Voxel::solid(196, 196, 190),
    ];
    /// Warning lights on landmarks while off (the blinking glow is drawn over them).
    pub const BEACON_OFF: Voxel = Voxel::solid(110, 34, 36);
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
    /// Swimming: only head, shoulders and arms above the water.
    Swim,
}

/// Stack frame of the swimming pose.
pub const SWIM_FRAME: usize = 5;

/// Frame order used by every person stack.
pub const PERSON_POSES: [Pose; 6] = [Pose::Stand, Pose::StepLeft, Pose::StepRight, Pose::Down, Pose::Flail, Pose::Swim];

pub fn person(look: Look, pose: Pose) -> VoxelModel {
    use palette::*;
    let mut m = VoxelModel::new(PERSON_W, PERSON_D, PERSON_H);
    let cy = PERSON_D as i32 / 2;
    if pose == Pose::Swim {
        // Head and shoulders out of the water, one arm reaching ahead, one back.
        m.fill(2, 9, cy - 3, cy, 0, 1, look.shirt);
        m.fill(4, 7, cy + 1, cy + 4, 0, 3, look.skin);
        m.fill(4, 7, cy + 1, cy + 4, 4, 4, look.hair);
        m.fill(4, 7, cy + 1, cy + 1, 1, 4, look.hair);
        m.fill(0, 1, cy - 1, cy + 6, 0, 0, look.shirt);
        m.fill(0, 1, cy + 7, cy + 8, 0, 1, look.skin);
        m.fill(10, 11, cy - 7, cy - 2, 0, 0, look.shirt);
        m.fill(10, 11, cy - 9, cy - 8, 0, 0, look.skin);
        return m;
    }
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

/// A voxel's color scaled by `f` (keeps whether it glows).
fn tone(v: Voxel, f: f32) -> Voxel {
    let c = |i: usize| (v.color[i] as f32 * f).round().clamp(0.0, 255.0) as u8;
    Voxel { color: [c(0), c(1), c(2), 255], emissive: v.emissive }
}

/// The wall colors a district builds with.
pub fn district_walls(district: District) -> &'static [Voxel] {
    use palette::*;
    match district {
        District::Glasshill => &GLASSHILL_WALLS,
        District::KettleRow => &KETTLE_WALLS,
        District::LanternMile => &LANTERN_WALLS,
        District::Cutwater => &DOCKS_WALLS,
        District::Saltgarden => &SALTGARDEN_WALLS,
    }
}

/// How a district's windows look: size, spacing and how many are lit.
struct Windows {
    width: i32,
    step: i32,
    /// First and last layer of a window inside its floor.
    rows: (i32, i32),
    lit: (f32, f32),
    colors: &'static [Voxel],
    dark: Voxel,
}

impl Windows {
    fn of(district: District) -> Self {
        const GLASS_LIT: [Voxel; 3] = [Voxel::glow(200, 225, 255), Voxel::glow(150, 210, 255), Voxel::glow(255, 214, 150)];
        const SASH_LIT: [Voxel; 3] = [Voxel::glow(255, 184, 96), Voxel::glow(255, 160, 80), Voxel::glow(240, 200, 140)];
        const SHOP_LIT: [Voxel; 3] = [Voxel::glow(255, 190, 90), Voxel::glow(255, 150, 190), Voxel::glow(150, 210, 255)];
        const SHED_LIT: [Voxel; 2] = [Voxel::glow(255, 200, 120), Voxel::glow(200, 220, 255)];
        match district {
            // Curtain glass: wide panes, thin mullions, cold light.
            District::Glasshill => Self {
                width: 3,
                step: 4,
                rows: (1, 6),
                lit: (0.3, 0.65),
                colors: &GLASS_LIT,
                dark: Voxel::solid(28, 42, 66),
            },
            // Narrow sash windows, warm lamps behind them.
            District::KettleRow => Self {
                width: 2,
                step: 5,
                rows: (2, 5),
                lit: (0.2, 0.45),
                colors: &SASH_LIT,
                dark: Voxel::solid(34, 28, 36),
            },
            District::LanternMile => Self {
                width: 3,
                step: 5,
                rows: (2, 5),
                lit: (0.35, 0.6),
                colors: &SHOP_LIT,
                dark: palette::WINDOW_DARK,
            },
            // A few small high windows under the eaves.
            District::Cutwater => Self {
                width: 2,
                step: 7,
                rows: (3, 4),
                lit: (0.1, 0.3),
                colors: &SHED_LIT,
                dark: Voxel::solid(26, 30, 40),
            },
            // Tall shuttered windows, dim lamplight behind few of them.
            District::Saltgarden => Self {
                width: 2,
                step: 6,
                rows: (1, 6),
                lit: (0.12, 0.3),
                colors: &SASH_LIT,
                dark: Voxel::solid(40, 36, 40),
            },
        }
    }
}

/// A building in its district's style: lit windows on every wall, a roof
/// parapet and rooftop clutter. Glasshill towers get a light crown and roof
/// masts, Kettle Row brick courses and a stone cornice, Lantern Mile glowing
/// shopfronts under striped awnings, Cutwater corrugated sheet and roller
/// doors. Neon signs on the walls the camera sees, as often as the district's
/// neon density says.
pub fn building(w: usize, d: usize, floors: usize, district: District, rng: &mut Rng) -> VoxelModel {
    use palette::*;
    const FLOOR: usize = 8;
    if district == District::Saltgarden {
        return villa(w, d, floors, rng);
    }
    let mast = district == District::Glasshill && floors >= 12;
    let h = floors * FLOOR + 5 + if mast { 22 } else { 0 };
    let mut m = VoxelModel::new(w, d, h);
    let (wi, di) = (w as i32, d as i32);
    let wall = *rng.pick(district_walls(district));
    let style = Windows::of(district);
    let lit_share = rng.range_f32(style.lit.0, style.lit.1);
    let window_color = *rng.pick(style.colors);
    let top = (floors * FLOOR) as i32;
    let neon = district.rules().neon;

    // Solid core: at squash 0.6 a slice shows a band almost two voxels deep,
    // so a thin shell would show holes once turned.
    m.fill(0, wi - 1, 0, di - 1, 0, top - 1, wall);
    // Paint on the outer faces only, so the core keeps the wall color.
    let faces = |m: &mut VoxelModel, z0: i32, z1: i32, v: Voxel| {
        m.fill(0, wi - 1, 0, 0, z0, z1, v);
        m.fill(0, wi - 1, di - 1, di - 1, z0, z1, v);
        m.fill(0, 0, 0, di - 1, z0, z1, v);
        m.fill(wi - 1, wi - 1, 0, di - 1, z0, z1, v);
    };
    match district {
        District::KettleRow => {
            // Brick courses, a stone plinth and a stone cornice under the roof.
            for z in (3..top).step_by(4) {
                faces(&mut m, z, z, tone(wall, 0.82));
            }
            faces(&mut m, 0, 1, Voxel::solid(120, 112, 100));
            faces(&mut m, top - 2, top - 1, Voxel::solid(158, 146, 124));
        }
        District::Cutwater => {
            // Corrugated sheet: a darker ridge every other column.
            let ridge = tone(wall, 0.8);
            for x in (0..wi).step_by(2) {
                m.fill(x, x, 0, 0, 0, top - 1, ridge);
                m.fill(x, x, di - 1, di - 1, 0, top - 1, ridge);
            }
            for y in (0..di).step_by(2) {
                m.fill(0, 0, y, y, 0, top - 1, ridge);
                m.fill(wi - 1, wi - 1, y, y, 0, top - 1, ridge);
            }
        }
        _ => {}
    }

    let first_window_floor = if district == District::Cutwater { floors.saturating_sub(1) } else { 0 };
    for floor in first_window_floor..floors {
        let z0 = (floor * FLOOR) as i32;
        let (z_lo, z_hi) = (z0 + style.rows.0, z0 + style.rows.1);
        let lit = |rng: &mut Rng| if rng.chance(lit_share) { window_color } else { style.dark };
        // Painted 2 deep; one pane decision per window.
        let mut x = 2;
        while x + style.width < wi - 1 {
            let (south, north) = (lit(rng), lit(rng));
            m.fill(x, x + style.width - 1, di - 2, di - 1, z_lo, z_hi, south);
            m.fill(x, x + style.width - 1, 0, 1, z_lo, z_hi, north);
            x += style.step;
        }
        let mut y = 2;
        while y + style.width < di - 1 {
            let (west, east) = (lit(rng), lit(rng));
            m.fill(0, 1, y, y + style.width - 1, z_lo, z_hi, west);
            m.fill(wi - 2, wi - 1, y, y + style.width - 1, z_lo, z_hi, east);
            y += style.step;
        }
    }

    match district {
        District::Glasshill => {
            // A pale crown band round the top floor.
            faces(&mut m, top - 2, top - 1, tone(wall, 1.5));
        }
        District::LanternMile => {
            // Glowing shopfronts on the street walls (south and east), striped awnings over them.
            let shop = [Voxel::glow(255, 196, 120), Voxel::glow(255, 140, 180), Voxel::glow(140, 220, 255), Voxel::glow(255, 220, 160)];
            let awning = [*rng.pick(&[Voxel::solid(190, 56, 60), Voxel::solid(48, 130, 96), Voxel::solid(60, 84, 170)]), Voxel::solid(226, 218, 200)];
            let mut a = 2;
            while a + 6 < wi.max(di) {
                let glow = *rng.pick(&shop);
                if a + 6 < wi {
                    m.fill(a, a + 5, di - 2, di - 1, 1, 5, glow);
                }
                if a + 6 < di {
                    m.fill(wi - 2, wi - 1, a, a + 5, 1, 5, glow);
                }
                a += 8;
            }
            for a in 0..wi.max(di) {
                let stripe = awning[(a / 3) as usize % 2];
                m.fill(a, a, di - 1, di - 1, 6, 7, stripe);
                m.fill(wi - 1, wi - 1, a, a, 6, 7, stripe);
            }
        }
        District::Cutwater => {
            // Roller doors on the street side, a lamp over each.
            let mut x = 6;
            while x + 16 < wi - 2 {
                for z in 0..=13 {
                    let slat = if z % 2 == 0 { Voxel::solid(70, 74, 80) } else { Voxel::solid(96, 100, 108) };
                    m.fill(x, x + 15, di - 1, di - 1, z, z, slat);
                }
                m.fill(x + 7, x + 8, di - 1, di - 1, 15, 15, Voxel::glow(255, 196, 110));
                x += 26;
            }
        }
        District::KettleRow | District::Saltgarden => {}
    }

    // Upright neon signs, only on the walls the camera sees: south (+y) and
    // east (x = w - 1: facing south, the model's +x runs east).
    if floors >= 3 {
        if rng.chance(0.8 * neon) {
            neon_sign(&mut m, rng, Wall::South, top);
        }
        if rng.chance(0.6 * neon) {
            neon_sign(&mut m, rng, Wall::East, top);
        }
        if district == District::LanternMile && rng.chance(0.5) {
            neon_sign(&mut m, rng, Wall::South, top);
        }
    }

    if rng.chance(0.7 * neon) {
        let tube = *rng.pick(&NEON);
        let x0 = rng.range_i32(4, (wi / 3).max(4));
        let x1 = (wi - 1 - rng.range_i32(4, (wi / 3).max(4))).max(x0);
        let z = if district == District::LanternMile { 9 } else { 6 };
        m.fill(x0, x1, di - 2, di - 1, z, z + 1, tube);
    }

    let roof = if district == District::Cutwater { Voxel::solid(70, 74, 82) } else { ROOF };
    m.fill(0, wi - 1, 0, di - 1, top, top, roof);
    for z in top + 1..=top + 2 {
        faces(&mut m, z, z, wall);
    }
    if district == District::Cutwater {
        // Skylight strips down the roof.
        let mut y = 6;
        while y + 3 < di - 4 {
            m.fill(4, wi - 5, y, y + 2, top, top, Voxel::solid(64, 82, 112));
            y += 12;
        }
    }
    for _ in 0..rng.range_i32(1, 4) {
        let bw = rng.range_i32(6, 14);
        let bd = rng.range_i32(6, 14);
        let x = rng.range_i32(4, (wi - bw - 4).max(4));
        let y = rng.range_i32(4, (di - bd - 4).max(4));
        m.fill(x, x + bw - 1, y, y + bd - 1, top + 1, top + 4, ROOF_DETAIL);
    }
    if mast {
        // A roof mast with a red light on top.
        let (cx, cy) = (wi / 2, di / 2);
        m.fill(cx - 2, cx + 1, cy - 2, cy + 1, top + 1, top + 3, ROOF_DETAIL);
        m.fill(cx - 1, cx, cy - 1, cy, top + 4, top + 20, POLE);
        m.fill(cx - 1, cx, cy - 1, cy, top + 21, top + 21, Voxel::glow(255, 50, 60));
    }
    m
}

/// A Saltgarden lot: a stone villa of `floors` floors set back in a walled
/// garden, lime-washed or ochre walls with tall green-shuttered windows, a
/// terracotta hip roof, lawn, hedges and shrubs between the villa and the
/// garden wall, and a lit gate in the wall on the street sides (south and east).
fn villa(w: usize, d: usize, floors: usize, rng: &mut Rng) -> VoxelModel {
    use palette::*;
    const FLOOR: i32 = 8;
    const ROOF_LAYERS: i32 = 5;
    let top = floors as i32 * FLOOR;
    let mut m = VoxelModel::new(w, d, (top + ROOF_LAYERS) as usize);
    let (wi, di) = (w as i32, d as i32);
    // The garden: lawn inside a wall two voxels thick and five high, with coping.
    m.fill(0, wi - 1, 0, di - 1, 0, 0, LAWN);
    for (x0, x1, y0, y1) in [(0, wi - 1, 0, 1), (0, wi - 1, di - 2, di - 1), (0, 1, 0, di - 1), (wi - 2, wi - 1, 0, di - 1)] {
        m.fill(x0, x1, y0, y1, 0, 4, GARDEN_WALL);
        m.fill(x0, x1, y0, y1, 5, 5, GARDEN_COPING);
    }
    // A gate in the south and east walls, a lamp over it.
    const GATE: Voxel = Voxel::solid(64, 44, 32);
    const GATE_LAMP: Voxel = Voxel::glow(255, 196, 120);
    let (gx, gy) = (wi / 2, di / 2);
    m.fill(gx - 3, gx + 2, di - 2, di - 1, 1, 5, GATE);
    m.fill(gx - 4, gx - 4, di - 2, di - 1, 6, 6, GATE_LAMP);
    m.fill(wi - 2, wi - 1, gy - 3, gy + 2, 1, 5, GATE);
    m.fill(wi - 2, wi - 1, gy - 4, gy - 4, 6, 6, GATE_LAMP);
    // The villa, set back from the wall on every side.
    let inset = (wi.min(di) / 6).clamp(5, 14);
    let (x0, x1, y0, y1) = (inset, wi - 1 - inset, inset, di - 1 - inset);
    let wall = *rng.pick(district_walls(District::Saltgarden));
    let style = Windows::of(District::Saltgarden);
    let lit_share = rng.range_f32(style.lit.0, style.lit.1);
    let lamp = *rng.pick(style.colors);
    m.fill(x0, x1, y0, y1, 0, top - 1, wall);
    // A stone plinth and a cornice band.
    let band = |m: &mut VoxelModel, z0: i32, z1: i32, v: Voxel| {
        m.fill(x0, x1, y0, y0, z0, z1, v);
        m.fill(x0, x1, y1, y1, z0, z1, v);
        m.fill(x0, x0, y0, y1, z0, z1, v);
        m.fill(x1, x1, y0, y1, z0, z1, v);
    };
    band(&mut m, 0, 1, tone(wall, 0.78));
    band(&mut m, top - 1, top - 1, tone(wall, 1.12));
    for floor in 0..floors as i32 {
        let (z_lo, z_hi) = (floor * FLOOR + style.rows.0, floor * FLOOR + style.rows.1);
        let window = |m: &mut VoxelModel, rng: &mut Rng, a: i32, wall_x: Option<i32>, wall_y: Option<i32>| {
            let pane = if rng.chance(lit_share) { lamp } else { style.dark };
            match (wall_x, wall_y) {
                (None, Some(y)) => {
                    m.fill(a, a + style.width - 1, y, y, z_lo, z_hi, pane);
                    m.fill(a - 1, a - 1, y, y, z_lo, z_hi, SHUTTER);
                    m.fill(a + style.width, a + style.width, y, y, z_lo, z_hi, SHUTTER);
                }
                (Some(x), None) => {
                    m.fill(x, x, a, a + style.width - 1, z_lo, z_hi, pane);
                    m.fill(x, x, a - 1, a - 1, z_lo, z_hi, SHUTTER);
                    m.fill(x, x, a + style.width, a + style.width, z_lo, z_hi, SHUTTER);
                }
                _ => {}
            }
        };
        let mut x = x0 + 3;
        while x + style.width + 1 < x1 {
            window(&mut m, rng, x, None, Some(y1));
            window(&mut m, rng, x, None, Some(y0));
            x += style.step;
        }
        let mut y = y0 + 3;
        while y + style.width + 1 < y1 {
            window(&mut m, rng, y, Some(x1), None);
            window(&mut m, rng, y, Some(x0), None);
            y += style.step;
        }
    }
    // Very little neon: now and then a small lit name over the door.
    if rng.chance(District::Saltgarden.rules().neon * 4.0) {
        let tube = *rng.pick(&NEON);
        let mid = (x0 + x1) / 2;
        m.fill(mid - 3, mid + 3, y1, y1, FLOOR - 2, FLOOR - 1, tube);
    }
    // A terracotta hip roof stepping in, a ridge along the longer side.
    for k in 0..ROOF_LAYERS {
        let (a0, a1, b0, b1) = (x0 - 1 + k, x1 + 1 - k, y0 - 1 + k, y1 + 1 - k);
        if a0 > a1 || b0 > b1 {
            break;
        }
        let tile = TERRACOTTA[(k % 2) as usize];
        m.fill(a0, a1, b0, b1, top + k, top + k, tile);
    }
    // Hedges along the inside of the wall, shrubs and a fig or two in the garden.
    let garden = |x: i32, y: i32| x >= 2 && y >= 2 && x < wi - 2 && y < di - 2 && !(x >= x0 - 1 && x <= x1 + 1 && y >= y0 - 1 && y <= y1 + 1);
    for x in 2..wi - 2 {
        for y in 2..di - 2 {
            if garden(x, y) && (x == 2 || y == 2 || x == wi - 3 || y == di - 3) && rng.chance(0.85) {
                let h = rng.range_i32(2, 4);
                m.fill(x, x, y, y, 1, h, if (x + y) % 3 == 0 { HEDGE_DARK } else { HEDGE });
            }
        }
    }
    for _ in 0..rng.range_i32(2, 5) {
        let (x, y) = (rng.range_i32(3, wi - 4), rng.range_i32(3, di - 4));
        if !garden(x, y) || !garden(x + 1, y + 1) {
            continue;
        }
        let r = rng.range_i32(2, 4);
        let h = rng.range_i32(7, 14);
        m.fill(x, x, y, y, 1, h - r, PALM_TRUNK);
        for z in h - r..=h + r / 2 {
            let rr = r - ((z - h).abs() * 2) / 3;
            for dy in -rr..=rr {
                for dx in -rr..=rr {
                    if dx * dx + dy * dy <= rr * rr && garden(x + dx, y + dy) {
                        m.set(x + dx, y + dy, z, Some(if (dx + dy + z) % 4 == 0 { HEDGE_DARK } else { HEDGE }));
                    }
                }
            }
        }
    }
    m
}

/// A stone garden urn on a pedestal, a clipped round shrub in it.
pub fn urn() -> VoxelModel {
    use palette::*;
    let mut m = VoxelModel::new(8, 8, 15);
    m.fill(2, 5, 2, 5, 0, 1, GARDEN_WALL);
    m.fill(3, 4, 3, 4, 2, 3, GARDEN_WALL);
    m.fill(1, 6, 1, 6, 4, 7, GARDEN_COPING);
    m.fill(2, 5, 2, 5, 4, 4, GARDEN_WALL);
    for z in 8..15 {
        let r = if z == 8 || z == 14 { 1 } else { 2 };
        m.fill(3 - r + 1, 4 + r - 1, 3 - r + 1, 4 + r - 1, z, z, if z % 3 == 0 { HEDGE_DARK } else { HEDGE });
    }
    m
}

/// A row of shipping containers along x, stacked up to `stack` high.
pub fn containers(w: usize, d: usize, stack: usize, rng: &mut Rng) -> VoxelModel {
    const LENGTH: i32 = 56;
    const GAP: i32 = 3;
    const TALL: i32 = 24;
    let mut m = VoxelModel::new(w, d, stack * TALL as usize + 1);
    let (wi, di) = (w as i32, d as i32);
    let mut x = 1;
    while x + 20 <= wi {
        let length = LENGTH.min(wi - 1 - x);
        for level in 0..rng.range_i32(1, stack as i32) {
            let paint = *rng.pick(&palette::CONTAINERS);
            let z0 = level * TALL;
            m.fill(x, x + length - 1, 1, di - 2, z0, z0 + TALL - 2, paint);
            for rib in (x + 2..x + length - 1).step_by(3) {
                m.fill(rib, rib, 1, di - 2, z0 + 1, z0 + TALL - 3, tone(paint, 0.78));
            }
            // Door end, and a lighter rim on top.
            m.fill(x, x + 1, 1, di - 2, z0, z0 + TALL - 2, tone(paint, 0.62));
            m.fill(x, x + length - 1, 1, di - 2, z0 + TALL - 2, z0 + TALL - 2, tone(paint, 1.12));
        }
        x += length + GAP;
    }
    m
}

/// Draws a straight member from `a` to `b` (voxel coordinates), `r` voxels thick.
fn beam(m: &mut VoxelModel, a: [f32; 3], b: [f32; 3], r: i32, v: Voxel) {
    let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
    let steps = (len * 2.0).ceil().max(1.0) as i32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let p = |k: usize| (a[k] + (b[k] - a[k]) * t).round() as i32;
        let (x, y, z) = (p(0), p(1), p(2));
        m.fill(x, x + r - 1, y, y + r - 1, z, z + r - 1, v);
    }
}

/// A landmark's model for a footprint of `w` x `d` voxels (its `art_rect`),
/// and the voxels of its warning lights, which blink.
pub fn landmark(kind: LandmarkKind, w: usize, d: usize, seed: u64) -> (VoxelModel, Vec<[i32; 3]>) {
    let mut rng = Rng::new(seed);
    match kind {
        LandmarkKind::Crane => crane(w, d, &mut rng),
        LandmarkKind::RadioMast => radio_mast(w, d),
        LandmarkKind::MarketHall => (market_hall(w, d, &mut rng), Vec::new()),
        LandmarkKind::WaterTower => (water_tower(w, d, &mut rng), Vec::new()),
    }
}

/// Voxel rows of a crane's portal base, at the north end (low y) of its model;
/// the rest is the jib reaching south over the water.
pub const CRANE_BASE: i32 = 60;

/// A harbour crane: a portal on four legs over the quay, a machinery house
/// with its cab, an A-frame, and a lattice jib rising out south over the water
/// with a hook hanging from its tip. Warning lights on the A-frame and the tip.
fn crane(w: usize, d: usize, rng: &mut Rng) -> (VoxelModel, Vec<[i32; 3]>) {
    let (wi, di, b) = (w as i32, d as i32, CRANE_BASE);
    let paint = *rng.pick(&[Voxel::solid(200, 96, 36), Voxel::solid(56, 118, 150), Voxel::solid(196, 160, 40)]);
    let dark = tone(paint, 0.6);
    let white = Voxel::solid(222, 222, 220);
    let steel = Voxel::solid(58, 62, 72);
    let pivot_z = 70.0;
    let tip = [wi as f32 / 2.0 - 1.0, di as f32 - 3.0, pivot_z + (di - b) as f32 * 0.42];
    let h = tip[2] as usize + 10;
    let mut m = VoxelModel::new(w, d, h);
    let cx = wi as f32 / 2.0 - 1.0;

    // Portal: legs on bogies at the four corners, girders on top, cross braces.
    for (x, y) in [(3, 3), (wi - 9, 3), (3, b - 9), (wi - 9, b - 9)] {
        m.fill(x - 1, x + 6, y - 2, y + 7, 0, 3, steel);
        m.fill(x, x + 5, y, y + 5, 4, 44, paint);
    }
    m.fill(3, wi - 4, 3, 8, 40, 46, paint);
    m.fill(3, wi - 4, b - 9, b - 4, 40, 46, paint);
    m.fill(3, 8, 3, b - 4, 40, 46, paint);
    m.fill(wi - 9, wi - 4, 3, b - 4, 40, 46, paint);
    let (x0, x1, y0, y1) = (8.0, wi as f32 - 10.0, 8.0, b as f32 - 10.0);
    for (a, c) in [([x0, y1 + 4.0, 6.0], [x1, y1 + 4.0, 39.0]), ([x1, y1 + 4.0, 6.0], [x0, y1 + 4.0, 39.0])] {
        beam(&mut m, a, c, 2, dark);
    }
    let east = wi as f32 - 5.0;
    for (a, c) in [([east, y0, 6.0], [east, y1, 39.0]), ([east, y1, 6.0], [east, y0, 39.0])] {
        beam(&mut m, a, c, 2, dark);
    }

    // Machinery house with a white band, lit windows, a counterweight behind.
    m.fill(12, wi - 13, 4, b - 6, 47, 70, paint);
    m.fill(12, wi - 13, 4, b - 6, 60, 61, white);
    m.fill(12, wi - 13, 4, b - 6, 71, 71, tone(paint, 1.2));
    let mut x = 15;
    while x + 3 < wi - 13 {
        m.fill(x, x + 2, b - 6, b - 6, 64, 66, Voxel::glow(255, 210, 140));
        x += 7;
    }
    m.fill(16, wi - 17, 0, 6, 50, 66, Voxel::solid(110, 110, 108));
    // The cab sticks out over the water side, glazed and lit.
    m.fill(cx as i32 - 9, cx as i32 + 9, b - 6, b + 4, 52, 64, paint);
    m.fill(cx as i32 - 7, cx as i32 + 7, b + 4, b + 4, 56, 63, Voxel::glow(255, 214, 150));
    m.fill(cx as i32 - 9, cx as i32 - 9, b - 4, b + 3, 56, 63, palette::GLASS);
    m.fill(cx as i32 + 9, cx as i32 + 9, b - 4, b + 3, 56, 63, Voxel::glow(255, 214, 150));

    // A-frame over the house.
    let apex = [cx, 26.0, 122.0];
    for foot in [[16.0, b as f32 - 12.0, 71.0], [wi as f32 - 18.0, b as f32 - 12.0, 71.0], [16.0, 6.0, 71.0], [wi as f32 - 18.0, 6.0, 71.0]] {
        beam(&mut m, foot, apex, 3, paint);
    }

    // The jib: two bottom chords and a top chord, laced, white bands at the tip.
    let start = b as f32 - 4.0;
    let along = |t: f32, dx: f32, dz: f32| [cx + dx, start + (tip[1] - start) * t, pivot_z + (tip[2] - pivot_z) * t + dz];
    const PIECES: i32 = 24;
    for k in 0..PIECES {
        let (t0, t1) = (k as f32 / PIECES as f32, (k + 1) as f32 / PIECES as f32);
        let color = if k >= PIECES - 6 && k % 2 == 0 { white } else { paint };
        beam(&mut m, along(t0, -4.0, 0.0), along(t1, -4.0, 0.0), 2, color);
        beam(&mut m, along(t0, 3.0, 0.0), along(t1, 3.0, 0.0), 2, color);
        beam(&mut m, along(t0, -0.5, 6.0), along(t1, -0.5, 6.0), 2, color);
        let side = if k % 2 == 0 { -4.0 } else { 3.0 };
        beam(&mut m, along(t0, side, 0.0), along(t1, -0.5, 6.0), 1, dark);
    }
    // Luffing ropes from the apex to the jib, the hoist rope and hook from the tip.
    beam(&mut m, apex, along(0.62, -2.0, 7.0), 1, steel);
    beam(&mut m, [apex[0] + 1.0, apex[1], apex[2]], along(0.62, 1.0, 7.0), 1, steel);
    beam(&mut m, [tip[0], tip[1] - 1.0, tip[2] - 1.0], [tip[0], tip[1] - 1.0, 34.0], 1, steel);
    m.fill(tip[0] as i32 - 2, tip[0] as i32 + 2, di - 6, di - 2, 27, 33, Voxel::solid(226, 182, 40));

    let lights = vec![[apex[0] as i32, apex[1] as i32, apex[2] as i32 + 3], [tip[0] as i32, tip[1] as i32, tip[2] as i32 + 8]];
    for &[x, y, z] in &lights {
        m.fill(x - 1, x, y - 1, y, z - 1, z, palette::BEACON_OFF);
    }
    (m, lights)
}

/// The pirate radio mast: a banded red and white lattice tower held by guy
/// wires, platforms with dishes, a whip antenna, an equipment hut at its foot,
/// and aircraft warning lights up its length.
fn radio_mast(w: usize, d: usize) -> (VoxelModel, Vec<[i32; 3]>) {
    const TALL: i32 = 228;
    let (wi, di) = (w as i32, d as i32);
    let (cx, cy) = (wi / 2, di / 2);
    let red = Voxel::solid(178, 44, 44);
    let white = Voxel::solid(214, 214, 218);
    let steel = Voxel::solid(70, 74, 84);
    let wire = Voxel::solid(96, 100, 112);
    let mut m = VoxelModel::new(w, d, TALL as usize + 18);
    let half = |z: i32| (6.0 - 3.0 * z as f32 / TALL as f32).round() as i32;
    let band = |z: i32| if (z / 24) % 2 == 0 { red } else { white };

    for z in 0..TALL {
        let r = half(z);
        for (sx, sy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
            let (x, y) = (cx + sx * r, cy + sy * r);
            m.fill(x - 1, x, y - 1, y, z, z, band(z));
        }
        // A ring every 12 layers, zigzag lacing between.
        if z % 12 == 0 {
            let r = r as f32;
            let corners = [[-r, -r], [r, -r], [r, r], [-r, r]];
            for i in 0..4 {
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                let at = |c: [f32; 2], dz: f32| [cx as f32 + c[0], cy as f32 + c[1], z as f32 + dz];
                beam(&mut m, at(a, 0.0), at(b, 0.0), 1, band(z));
                if z + 12 < TALL {
                    beam(&mut m, at(a, 0.0), at(b, 12.0), 1, band(z));
                }
            }
        }
    }
    // Platforms with dishes facing south and east.
    for z in [96, 168] {
        let r = half(z) + 4;
        m.fill(cx - r, cx + r, cy - r, cy + r, z, z + 1, steel);
        for (dx, dz) in (-4..=4).flat_map(|dx| (-4..=4).map(move |dz| (dx, dz))).filter(|(dx, dz)| dx * dx + dz * dz <= 16) {
            m.set(cx + dx, cy + r + 1, z + 6 + dz, Some(white));
            m.set(cx + r + 1, cy + dx, z + 6 + dz, Some(white));
        }
    }
    m.fill(cx, cx, cy, cy, TALL, TALL + 14, steel);
    // Guy wires from three heights to concrete anchors near the corners.
    let anchors = [[6, 6], [wi - 7, 6], [6, di - 7], [wi - 7, di - 7]];
    for [ax, ay] in anchors {
        m.fill(ax - 2, ax + 2, ay - 2, ay + 2, 0, 2, Voxel::solid(120, 118, 112));
        for z in [80, 150, 210] {
            let r = half(z) as f32;
            let to = [cx as f32 + r * (ax - cx).signum() as f32, cy as f32 + r * (ay - cy).signum() as f32, z as f32];
            beam(&mut m, [ax as f32, ay as f32, 3.0], to, 1, wire);
        }
    }
    // Equipment hut at the foot, door lamp lit.
    m.fill(cx + 9, cx + 26, cy + 9, cy + 22, 0, 12, Voxel::solid(74, 78, 88));
    m.fill(cx + 9, cx + 26, cy + 9, cy + 22, 13, 13, Voxel::solid(56, 60, 70));
    m.fill(cx + 15, cx + 19, cy + 22, cy + 22, 0, 8, Voxel::solid(40, 42, 50));
    m.fill(cx + 16, cx + 18, cy + 22, cy + 22, 10, 10, Voxel::glow(255, 196, 110));

    let lights = vec![[cx, cy, 99], [cx, cy, 171], [cx, cy, TALL + 15]];
    for &[x, y, z] in &lights {
        m.fill(x - 1, x, y - 1, y, z - 1, z, palette::BEACON_OFF);
    }
    (m, lights)
}

/// The covered market hall: brick walls with tall arched windows, a big lit
/// entrance on the street, three glazed gable roofs glowing from inside, a
/// neon rose window and string lights along the eaves.
fn market_hall(w: usize, d: usize, rng: &mut Rng) -> VoxelModel {
    const WALL: i32 = 30;
    let (wi, di) = (w as i32, d as i32);
    let span = wi / 3;
    let rise = |x: i32| {
        let k = (x / span).min(2);
        let mid = k * span + span / 2;
        ((span / 2 - (x - mid).abs()) as f32 * 0.45) as i32
    };
    let h = WALL as usize + (span as f32 * 0.25) as usize + 4;
    let mut m = VoxelModel::new(w, d, h);
    let brick = Voxel::solid(150, 104, 68);
    let stone = Voxel::solid(176, 160, 132);
    let lamp = Voxel::glow(255, 198, 116);
    m.fill(0, wi - 1, 0, di - 1, 0, WALL - 1, brick);
    for (z0, z1) in [(0, 2), (WALL - 2, WALL - 1)] {
        m.fill(0, wi - 1, 0, 0, z0, z1, stone);
        m.fill(0, wi - 1, di - 1, di - 1, z0, z1, stone);
        m.fill(0, 0, 0, di - 1, z0, z1, stone);
        m.fill(wi - 1, wi - 1, 0, di - 1, z0, z1, stone);
    }
    // Arched windows round all four walls (the entrance bay left clear).
    let window = |m: &mut VoxelModel, rng: &mut Rng, along: i32, on_x: bool, face: i32| {
        let color = if rng.chance(0.75) { lamp } else { Voxel::solid(40, 34, 40) };
        for z in 6..=25 {
            let inset = match z {
                24 => 1,
                25 => 2,
                _ => 0,
            };
            for a in along + inset..=along + 7 - inset {
                if on_x {
                    m.fill(a, a, face - 1, face, z, z, color);
                } else {
                    m.fill(face, face + 1, a, a, z, z, color);
                }
            }
        }
    };
    let mut a = 8;
    while a + 8 < wi - 4 {
        let entrance = (a + 8 > wi / 2 - 20) && (a < wi / 2 + 20);
        if !entrance {
            window(&mut m, rng, a, true, di - 1);
        }
        window(&mut m, rng, a, true, 1);
        a += 16;
    }
    let mut a = 8;
    while a + 8 < di - 4 {
        window(&mut m, rng, a, false, 0);
        window(&mut m, rng, a, false, wi - 2);
        a += 16;
    }
    // The entrance: a wide lit doorway with dark door frames, a neon tube over it.
    m.fill(wi / 2 - 16, wi / 2 + 15, di - 2, di - 1, 0, 24, Voxel::glow(255, 214, 150));
    for x in [wi / 2 - 16, wi / 2 - 6, wi / 2 + 5, wi / 2 + 15] {
        m.fill(x, x, di - 1, di - 1, 0, 24, Voxel::solid(50, 40, 36));
    }
    m.fill(wi / 2 - 22, wi / 2 + 21, di - 1, di - 1, 26, 27, Voxel::glow(255, 80, 170));

    // Three gable roofs running north-south; the east-facing slopes glazed and glowing.
    let roof = Voxel::solid(62, 76, 84);
    for x in 0..wi {
        let top = WALL + rise(x);
        m.fill(x, x, 0, di - 1, WALL, top, roof);
        let k = (x / span).min(2);
        let east_slope = x > k * span + span / 2 + 3 && x < k * span + span - 4;
        if east_slope {
            for y in 2..di - 2 {
                if y % 12 != 0 {
                    m.set(x, y, top, Some(Voxel::glow(255, 206, 130)));
                }
            }
        }
        // Gable ends in brick on the street side, string lights along the eaves.
        m.fill(x, x, di - 1, di - 1, WALL, top, brick);
        if x % 3 == 0 {
            let bulb = [Voxel::glow(255, 90, 90), Voxel::glow(255, 220, 120), Voxel::glow(110, 220, 255)][(x / 3) as usize % 3];
            m.set(x, di - 1, WALL, Some(bulb));
        }
    }
    for y in (0..di).step_by(3) {
        let bulb = [Voxel::glow(255, 90, 90), Voxel::glow(255, 220, 120), Voxel::glow(110, 220, 255)][(y / 3) as usize % 3];
        m.set(wi - 1, y, WALL, Some(bulb));
    }
    // A neon rose window in the middle gable.
    let (rx, rz) = (wi / 2, WALL + 7);
    for x in rx - 6..=rx + 6 {
        for z in rz - 6..=rz + 6 {
            let r = (((x - rx).pow(2) + (z - rz).pow(2)) as f32).sqrt();
            if (4.5..=6.0).contains(&r) {
                m.set(x, di - 1, z, Some(Voxel::glow(255, 120, 200)));
            } else if r < 4.5 {
                m.set(x, di - 1, z, Some(Voxel::glow(255, 210, 130)));
            }
        }
    }
    m
}

/// A Kettle Row corner tenement with a wooden water tower on its roof: a tank
/// on braced legs with iron hoops, a cone roof, a catwalk and a lit band.
fn water_tower(w: usize, d: usize, rng: &mut Rng) -> VoxelModel {
    const FLOORS: usize = 4;
    let base = building(w, d, FLOORS, District::KettleRow, rng);
    let roof = (FLOORS * 8) as i32;
    let mut m = VoxelModel::new(w, d, base.h + 82);
    for z in 0..base.h {
        for y in 0..d {
            for x in 0..w {
                if let Some(v) = base.get(x, y, z) {
                    m.set(x as i32, y as i32, z as i32, Some(v));
                }
            }
        }
    }
    let (cx, cy) = (w as i32 / 2, d as i32 / 2 - 4);
    let iron = Voxel::solid(52, 50, 56);
    let wood = Voxel::solid(120, 84, 54);
    let (legs_top, tank0, tank1) = (roof + 36, roof + 38, roof + 64);
    for (sx, sy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        let (x, y) = (cx + sx * 13, cy + sy * 13);
        m.fill(x - 1, x + 1, y - 1, y + 1, roof + 1, legs_top, iron);
    }
    for (a, b) in [((-13, 13), (13, 13)), ((13, -13), (13, 13))] {
        let p = |c: (i32, i32), z: i32| [(cx + c.0) as f32, (cy + c.1) as f32, z as f32];
        beam(&mut m, p(a, roof + 3), p(b, legs_top - 2), 1, iron);
        beam(&mut m, p(b, roof + 3), p(a, legs_top - 2), 1, iron);
    }
    let disc = |m: &mut VoxelModel, r: f32, z: i32, v: Voxel| {
        let ri = r.ceil() as i32;
        for y in cy - ri..=cy + ri {
            for x in cx - ri..=cx + ri {
                if (((x - cx).pow(2) + (y - cy).pow(2)) as f32).sqrt() <= r {
                    m.set(x, y, z, Some(v));
                }
            }
        }
    };
    disc(&mut m, 20.0, legs_top + 1, iron);
    for z in tank0..=tank1 {
        let v = if (z - tank0) % 7 == 0 {
            iron
        } else if z == tank0 + 17 {
            Voxel::glow(255, 176, 80)
        } else {
            wood
        };
        disc(&mut m, 17.0, z, v);
    }
    for z in tank1 + 1..tank1 + 14 {
        disc(&mut m, 18.0 - (z - tank1) as f32 * 1.4, z, Voxel::solid(70, 58, 52));
    }
    m.fill(cx, cx, cy, cy, tank1 + 14, tank1 + 16, iron);
    m
}

/// A barge moored in the harbour, bow at +y: a dark hull with a red waterline,
/// containers on deck, a lit wheelhouse at the stern and a mast light.
pub fn barge(rng: &mut Rng) -> VoxelModel {
    const W: i32 = 40;
    const D: i32 = 150;
    let mut m = VoxelModel::new(W as usize, D as usize, 38);
    for y in 0..D {
        let bow = (y - (D - 22)).max(0);
        let (x0, x1) = (bow / 2, W - 1 - bow / 2);
        m.fill(x0, x1, y, y, 0, 8, Voxel::solid(36, 40, 50));
        m.fill(x0, x1, y, y, 1, 2, Voxel::solid(140, 40, 40));
        m.fill(x0, x1, y, y, 9, 9, Voxel::solid(64, 60, 58));
    }
    let mut y = 20;
    while y + 26 < D - 24 {
        for (x0, x1) in [(3, 18), (21, 36)] {
            for level in 0..rng.range_i32(1, 2) {
                let paint = *rng.pick(&palette::CONTAINERS);
                let z0 = 10 + level * 12;
                m.fill(x0, x1, y, y + 25, z0, z0 + 10, paint);
                m.fill(x0, x1, y, y, z0, z0 + 10, tone(paint, 0.6));
            }
        }
        y += 28;
    }
    m.fill(8, 31, 2, 15, 10, 26, Voxel::solid(186, 186, 182));
    m.fill(10, 29, 15, 15, 20, 23, Voxel::glow(255, 210, 140));
    m.fill(8, 8, 4, 13, 20, 23, Voxel::glow(255, 210, 140));
    m.fill(9, 30, 2, 15, 27, 27, Voxel::solid(60, 62, 70));
    m.fill(19, 20, 6, 7, 28, 35, palette::POLE);
    m.fill(19, 20, 6, 7, 36, 36, Voxel::glow(255, 250, 230));
    m.fill(31, 31, 8, 9, 22, 23, Voxel::glow(70, 255, 120));
    m
}

/// A street stall: a cart of goods under a striped awning with a lamp.
pub fn stall(variant: usize) -> VoxelModel {
    const AWNINGS: [(Voxel, Voxel); 3] = [
        (Voxel::solid(196, 58, 60), Voxel::solid(230, 222, 204)),
        (Voxel::solid(52, 140, 96), Voxel::solid(230, 222, 204)),
        (Voxel::solid(58, 88, 170), Voxel::solid(236, 196, 70)),
    ];
    const GOODS: [Voxel; 4] = [Voxel::solid(220, 120, 40), Voxel::solid(200, 60, 60), Voxel::solid(120, 180, 70), Voxel::solid(230, 200, 90)];
    let (a, b) = AWNINGS[variant % AWNINGS.len()];
    let mut m = VoxelModel::new(14, 12, 18);
    m.fill(1, 12, 2, 9, 0, 6, Voxel::solid(110, 80, 52));
    m.fill(1, 12, 2, 9, 2, 2, Voxel::solid(80, 58, 40));
    for x in (2..12).step_by(2) {
        for y in (3..9).step_by(2) {
            m.set(x, y, 7, Some(GOODS[((x + y) as usize + variant) % GOODS.len()]));
        }
    }
    for (x, y) in [(1, 2), (12, 2), (1, 9), (12, 9)] {
        m.fill(x, x, y, y, 7, 14, palette::POLE);
    }
    for x in 0..14 {
        m.fill(x, x, 0, 11, 15, 16, if (x / 2) % 2 == 0 { a } else { b });
    }
    m.fill(6, 7, 5, 6, 13, 14, Voxel::glow(255, 204, 120));
    m
}

/// An iron mooring bollard with a painted cap.
pub fn bollard() -> VoxelModel {
    let mut m = VoxelModel::new(6, 6, 8);
    m.fill(1, 4, 1, 4, 0, 5, Voxel::solid(44, 46, 54));
    m.fill(0, 5, 0, 5, 5, 6, Voxel::solid(52, 54, 62));
    m.fill(1, 4, 1, 4, 7, 7, Voxel::solid(206, 172, 44));
    m
}

/// Two wooden crates, one on top of the other, offset.
pub fn crates() -> VoxelModel {
    let wood = Voxel::solid(124, 96, 60);
    let edge = Voxel::solid(84, 62, 40);
    let mut m = VoxelModel::new(12, 12, 14);
    m.fill(0, 7, 0, 7, 0, 6, wood);
    m.fill(0, 7, 0, 7, 0, 0, edge);
    m.fill(0, 7, 0, 7, 6, 6, edge);
    m.fill(3, 11, 4, 11, 0, 5, wood);
    m.fill(3, 11, 4, 11, 5, 5, edge);
    m.fill(3, 9, 3, 9, 7, 13, wood);
    m.fill(3, 9, 3, 9, 13, 13, edge);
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
        Wall::East => m.set(m.w as i32 - 1, along, z, Some(voxel)),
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
        // Swimming shows only what is above the water: nothing higher than a head.
        assert_eq!(PERSON_POSES[SWIM_FRAME], Pose::Swim);
        let swim = person(look, Pose::Swim);
        let highest = (0..swim.h).filter(|&z| (0..swim.d).any(|y| (0..swim.w).any(|x| swim.get(x, y, z).is_some()))).max().unwrap();
        assert!(highest <= 4, "swimmer stands {highest} voxels out of the water");
        assert!(PERSON_POSES[..SWIM_FRAME].iter().all(|&p| person(look, p).to_slice_sheet() != poses[SWIM_FRAME]));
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
            let b = building(60, 50, 6, District::ALL[seed as usize % 4], &mut Rng::new(seed));
            for z in 9..b.h {
                for y in 0..b.d {
                    for x in 0..b.w {
                        if b.get(x, y, z) == Some(palette::SIGN_BACK) {
                            assert!(y == b.d - 1 || x == b.w - 1, "sign at {x},{y},{z}");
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
        let building = building(80, 72, 5, District::KettleRow, &mut Rng::new(3));
        assert_eq!((building.w, building.d, building.h), (80, 72, 45));
        // Tall Glasshill towers carry a roof mast above that.
        let tower = building_fn(40, 40, 14, District::Glasshill, 1);
        assert!(tower.h > 14 * 8 + 5);
    }

    fn building_fn(w: usize, d: usize, floors: usize, district: District, seed: u64) -> VoxelModel {
        building(w, d, floors, district, &mut Rng::new(seed))
    }

    #[test]
    fn each_district_builds_with_its_own_wall_colors() {
        for (i, a) in District::ALL.iter().enumerate() {
            for b in &District::ALL[i + 1..] {
                assert!(district_walls(*a).iter().all(|c| !district_walls(*b).contains(c)), "{a:?} and {b:?} share a color");
            }
        }
        for district in District::ALL {
            for seed in 0..12 {
                let m = building_fn(60, 50, 4, district, seed);
                // The core (never painted over) is the wall color.
                let core = m.get(m.w / 2, m.d / 2, 2).unwrap();
                assert!(district_walls(district).contains(&core), "{district:?} seed {seed}: {core:?}");
            }
        }
    }

    #[test]
    fn saltgarden_builds_villas_in_walled_gardens_not_kettle_row_brick() {
        for seed in 0..10 {
            let (w, d) = (64, 56);
            let villa = building_fn(w, d, 3, District::Saltgarden, seed);
            let brick = building_fn(w, d, 3, District::KettleRow, seed);
            assert_ne!(villa.to_slice_sheet(), brick.to_slice_sheet(), "seed {seed}: the same as Kettle Row");
            let count = |m: &VoxelModel, want: &dyn Fn(Voxel) -> bool| {
                (0..m.h).flat_map(|z| (0..m.d).flat_map(move |y| (0..m.w).map(move |x| (x, y, z)))).filter(|&(x, y, z)| m.get(x, y, z).is_some_and(want)).count()
            };
            // A garden wall round the lot, low; lawn and hedges inside; a terracotta roof over the villa.
            assert!([(0, 0), (w - 1, d - 1), (w / 4, 0), (0, d / 3)].iter().all(|&(x, y)| villa.get(x, y, 2) == Some(palette::GARDEN_WALL)));
            assert!(villa.get(0, 0, 7).is_none(), "the garden wall is low");
            assert!(count(&villa, &|v| palette::TERRACOTTA.contains(&v)) > 100);
            assert!(count(&villa, &|v| v == palette::HEDGE || v == palette::HEDGE_DARK) > 20);
            assert!(count(&villa, &|v| v == palette::SHUTTER) > 10, "shuttered windows");
            assert_eq!(count(&brick, &|v| palette::TERRACOTTA.contains(&v)), 0);
            // Two to four floors under the roof, and next to no neon.
            assert_eq!(villa.h, 3 * 8 + 5);
            assert_eq!(count(&villa, &|v| v == palette::SIGN_BACK), 0);
        }
        assert_eq!(District::Saltgarden.rules().floors.0, 2);
        assert_eq!(District::Saltgarden.rules().tall_floors.1, 4);
        let urn = urn();
        assert!(urn.w <= 12 && urn.h <= 20 && urn.get(3, 3, 0).is_some());
    }

    #[test]
    fn neon_follows_each_districts_density() {
        let glow = |district: District| -> usize {
            (0..20)
                .map(|seed| {
                    let m = building_fn(60, 50, 6, district, seed);
                    (0..m.h).flat_map(|z| (0..m.w).map(move |x| (x, z))).filter(|&(x, z)| m.get(x, m.d - 1, z) == Some(palette::SIGN_BACK)).count()
                })
                .sum()
        };
        let (market, docks) = (glow(District::LanternMile), glow(District::Cutwater));
        assert!(market > 3 * docks.max(1), "Lantern Mile {market} vs Cutwater {docks}");
        assert!(glow(District::Glasshill) > glow(District::KettleRow));
    }

    #[test]
    fn containers_stack_in_rows_up_to_their_height() {
        let m = containers(200, 24, 3, &mut Rng::new(5));
        assert_eq!(m.h, 3 * 24 + 1);
        let filled = |z: usize| (0..m.w).any(|x| m.get(x, m.d / 2, z).is_some());
        assert!(filled(0));
        assert!((0..30).any(|seed| {
            let tall = containers(200, 24, 3, &mut Rng::new(seed));
            (0..tall.w).any(|x| tall.get(x, 12, 2 * 24 + 4).is_some())
        }));
    }

    #[test]
    fn landmarks_light_their_beacons_and_cranes_touch_ground_only_on_the_quay() {
        use crate::city::layout::{CRANE_REACH, LandmarkKind};
        let size = |world: f32| (world * crate::projection::PPU) as usize;
        for (kind, w, d) in [
            (LandmarkKind::Crane, size(40.0), size(30.0 + CRANE_REACH)),
            (LandmarkKind::RadioMast, size(52.0), size(56.0)),
            (LandmarkKind::MarketHall, size(100.0), size(100.0)),
            (LandmarkKind::WaterTower, size(56.0), size(56.0)),
        ] {
            let (m, lights) = landmark(kind, w, d, 3);
            assert_eq!((m.w, m.d), (w, d), "{kind:?}");
            for [x, y, z] in &lights {
                assert_eq!(m.get(*x as usize, *y as usize, *z as usize), Some(palette::BEACON_OFF), "{kind:?} light at {x},{y},{z}");
            }
            let ground: Vec<usize> = (0..m.d).filter(|&y| (0..m.w).any(|x| m.get(x, y, 0).is_some())).collect();
            assert!(!ground.is_empty(), "{kind:?} floats");
            if kind == LandmarkKind::Crane {
                assert_eq!(lights.len(), 2);
                // Its feet stay on the quay footprint (the north rows); its jib reaches the far end, high up.
                assert!(ground.iter().all(|&y| (y as i32) < CRANE_BASE), "crane foot over the water");
                assert!((100..m.h).any(|z| (0..m.w).any(|x| m.get(x, m.d - 3, z).is_some())), "jib does not reach out");
            }
        }
        assert!(landmark(LandmarkKind::RadioMast, 104, 112, 1).0.h > 200, "the mast stands over the city");
    }

    #[test]
    fn street_props_are_small_and_stand_on_the_ground() {
        for m in [stall(0), stall(1), bollard(), crates(), barge(&mut Rng::new(2))] {
            assert!((0..m.d).any(|y| (0..m.w).any(|x| m.get(x, y, 0).is_some())));
            assert!(m.w <= 40 && m.h <= 40);
        }
        assert_ne!(stall(0).to_slice_sheet(), stall(1).to_slice_sheet(), "stalls vary");
    }
}
