//! The coastline: value noise with a falloff from the island's centre over the
//! block grid, smoothed, then shaped by rules: the harbour basin cut into the
//! south coast, a headland facing the islet, the islet and its bridges, and
//! no lakes, one-block spurs or inlets, or land touching only at a corner.
//! Then the quarters, by geography.

use bevy::math::{IVec2, Vec2};

use super::{Blocks, Bridge, ISLAND_BLOCKS, ISLET, IslandPlan, MARGIN, Quarter, STRAIT};
use crate::city::layout::District;

/// The coast of the island: land and water by block, the harbour, the islet and its bridges.
pub struct Coast {
    pub size: IVec2,
    pub land: Vec<bool>,
    pub basin: Blocks,
    pub entrance: Blocks,
    pub islet: Blocks,
    pub bridges: Vec<Bridge>,
}

/// Harbour basin size in blocks, and its entrance channel's width.
const BASIN: IVec2 = IVec2::new(5, 3);
const ENTRANCE: i32 = 2;

/// The coastline's tuning (for [`ISLAND_SEED`](super::ISLAND_SEED)): the falloff
/// reaches the coast at this share of the half box, a squarish curve
/// (power 3); noise this strong, over features this many blocks across;
/// land where the score passes the sea level; fading out near the box's sides.
const SHRINK: f32 = 0.92;
const NOISE: f32 = 2.0;
const NOISE_SCALE: f32 = 4.5;
const SEA_LEVEL: f32 = -0.1;
const EDGE_FADE: f32 = 0.15;

/// A hash of a lattice point to `[0, 1)`.
fn lattice(seed: u64, x: i32, y: i32) -> f32 {
    let mut z = seed ^ (x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

/// Smooth value noise in `[0, 1)`.
fn value_noise(seed: u64, p: Vec2) -> f32 {
    let (x0, y0) = (p.x.floor() as i32, p.y.floor() as i32);
    let f = p - Vec2::new(x0 as f32, y0 as f32);
    let s = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let bottom = lerp(lattice(seed, x0, y0), lattice(seed, x0 + 1, y0), s.x);
    let top = lerp(lattice(seed, x0, y0 + 1), lattice(seed, x0 + 1, y0 + 1), s.x);
    lerp(bottom, top, s.y)
}

/// Three octaves of value noise, in `[0, 1)`.
pub fn fbm(seed: u64, p: Vec2) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut total = 0.0;
    for octave in 0..3u64 {
        sum += amp * value_noise(seed.wrapping_add(octave.wrapping_mul(0x51_7CC1_B727_220A)), p * freq);
        total += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / total
}

const N4: [IVec2; 4] = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];

struct Mask {
    size: IVec2,
    land: Vec<bool>,
    /// Cells the rules shaped on purpose; the clean-up leaves them alone.
    fixed: Vec<bool>,
}

impl Mask {
    fn at(&self, b: IVec2) -> bool {
        b.cmpge(IVec2::ZERO).all() && b.cmplt(self.size).all() && self.land[(b.y * self.size.x + b.x) as usize]
    }

    fn set(&mut self, b: IVec2, land: bool, fixed: bool) {
        let i = (b.y * self.size.x + b.x) as usize;
        self.land[i] = land;
        self.fixed[i] |= fixed;
    }

    fn is_fixed(&self, b: IVec2) -> bool {
        self.fixed[(b.y * self.size.x + b.x) as usize]
    }

    fn cells(&self) -> impl Iterator<Item = IVec2> {
        Blocks { min: IVec2::ZERO, max: self.size }.iter()
    }

    /// The cells 4-connected to `start` with the same land/water as it.
    fn component(&self, start: IVec2) -> Vec<bool> {
        let want = self.at(start);
        let mut seen = vec![false; self.land.len()];
        let mut stack = vec![start];
        seen[(start.y * self.size.x + start.x) as usize] = true;
        while let Some(b) = stack.pop() {
            for n in N4.map(|d| b + d) {
                if n.cmpge(IVec2::ZERO).all() && n.cmplt(self.size).all() {
                    let i = (n.y * self.size.x + n.x) as usize;
                    if !seen[i] && self.land[i] == want {
                        seen[i] = true;
                        stack.push(n);
                    }
                }
            }
        }
        seen
    }

    /// One clean-up pass; true if anything changed.
    fn tidy(&mut self, keep: &[IVec2]) -> bool {
        let before = self.land.clone();
        // Only the island and the islet stay; lakes are filled in.
        let mut kept = vec![false; self.land.len()];
        for &k in keep {
            for (i, c) in self.component(k).into_iter().enumerate() {
                kept[i] |= c;
            }
        }
        let sea = self.component(IVec2::ZERO);
        for i in 0..self.land.len() {
            if !self.fixed[i] {
                self.land[i] = if self.land[i] { kept[i] } else { !sea[i] };
            }
        }
        // Spurs, inlets, strips and channels one block wide: a quay on both
        // sides would leave next to no land, or no water, between them.
        for b in self.cells().collect::<Vec<_>>() {
            if self.is_fixed(b) {
                continue;
            }
            let land_around = N4.iter().filter(|&&d| self.at(b + d)).count();
            let across = |d: IVec2| self.at(b + d) == self.at(b - d) && self.at(b + d) != self.at(b);
            let narrow = across(IVec2::X) || across(IVec2::Y);
            if self.at(b) && (land_around <= 1 || narrow) {
                self.set(b, false, false);
            } else if !self.at(b) && (land_around >= 3 || narrow) {
                self.set(b, true, false);
            }
        }
        // Land meeting land (or water meeting water) only at a corner: join them.
        for b in self.cells().collect::<Vec<_>>() {
            let quad = [b, b + IVec2::X, b + IVec2::Y, b + IVec2::ONE];
            let [sw, se, nw, ne] = quad.map(|c| self.at(c));
            if sw == ne && se == nw && sw != se {
                for c in quad {
                    if !self.at(c) && c.cmplt(self.size).all() && !self.is_fixed(c) {
                        self.set(c, true, false);
                    }
                }
            }
        }
        self.land != before
    }
}

impl Coast {
    pub fn generate(seed: u64) -> Self {
        let size = IVec2::new(MARGIN + ISLAND_BLOCKS + STRAIT + ISLET + MARGIN, MARGIN + ISLAND_BLOCKS + MARGIN);
        let n = (size.x * size.y) as usize;
        let mut mask = Mask { size, land: vec![false; n], fixed: vec![false; n] };
        let main = Blocks::new(MARGIN, MARGIN, MARGIN + ISLAND_BLOCKS, MARGIN + ISLAND_BLOCKS);
        let centre = (main.min + main.max).as_vec2() / 2.0;
        let half = ISLAND_BLOCKS as f32 / 2.0;

        // Noise over a squarish falloff: land near the centre, sea at the box's edge.
        for b in main.iter() {
            let c = b.as_vec2() + 0.5;
            let u = ((c - centre) / (half * SHRINK)).abs();
            let r = (u.x.powi(3) + u.y.powi(3)).cbrt();
            let noise = fbm(seed, b.as_vec2() / NOISE_SCALE);
            // Fading out near the box's sides, so the coast never runs along them.
            let edge = (c - main.min.as_vec2()).min(main.max.as_vec2() - c).min_element();
            let score = 1.0 - r + (noise - 0.5) * NOISE - (2.5 - edge).max(0.0) * EDGE_FADE;
            mask.set(b, score > SEA_LEVEL, false);
        }
        // Majority smoothing.
        for _ in 0..2 {
            let land: Vec<bool> = mask
                .cells()
                .map(|b| {
                    let around = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| IVec2::new(dx, dy))).filter(|&d| mask.at(b + d)).count();
                    main.contains(b) && around >= 5
                })
                .collect();
            mask.land = land;
        }

        // The harbour: a basin cut into the south coast west of the middle,
        // two blocks in from where the coast lies there, reached through a
        // narrower channel, inside a block of docks land.
        let x0 = centre.x as i32 - 4;
        let south = (x0 - 2..x0 + BASIN.x + 2)
            .map(|x| (0..size.y).find(|&y| mask.at(IVec2::new(x, y))).unwrap_or(centre.y as i32))
            .max()
            .unwrap()
            .min(centre.y as i32 - BASIN.y - 4);
        let basin = Blocks::new(x0, south + 2, x0 + BASIN.x, south + 2 + BASIN.y);
        let entrance = Blocks::new(x0 + 1, south, x0 + 1 + ENTRANCE, basin.min.y);
        for b in Blocks::new(x0, 0, x0 + BASIN.x, south).iter() {
            mask.set(b, false, true);
        }
        for b in Blocks::new(x0 - 2, south, basin.max.x + 2, basin.max.y + 2).iter() {
            mask.set(b, true, true);
        }
        for b in basin.iter().chain(entrance.iter()) {
            mask.set(b, false, true);
        }

        // The islet off the east coast, facing a headland of the main island.
        let east = main.max.x;
        let islet = Blocks::new(east + STRAIT, centre.y as i32 + 1, east + STRAIT + ISLET, centre.y as i32 + 1 + ISLET);
        for y in islet.min.y..islet.max.y {
            let coast = (main.min.x..east).rev().find(|&x| mask.at(IVec2::new(x, y))).unwrap_or(centre.x as i32);
            for x in coast..east {
                mask.set(IVec2::new(x, y), true, true);
            }
        }
        for b in Blocks::new(east, islet.min.y - 1, size.x, islet.max.y + 1).iter() {
            mask.set(b, islet.contains(b), true);
        }

        // Each pass only fills or clears cells the rules flag; cap it in case two rules keep trading one.
        for _ in 0..64 {
            if !mask.tidy(&[centre.as_ivec2(), islet.min]) {
                break;
            }
        }

        // Two bridges along the islet's inner east-west streets.
        let bridges = [islet.min.y + 1, islet.max.y - 1].map(|y| Bridge { from: IVec2::new(east, y), to: IVec2::new(islet.min.x, y) }).to_vec();
        Self { size, land: mask.land, basin, entrance, islet, bridges }
    }
}

/// The quarter of every block, by geography: Saltgarden on the islet, the
/// docks around the harbour, Glasshill's towers at the island's heart, Kettle
/// Row to the west and Lantern Mile to the east of it. Water blocks take the
/// quarter of the nearest land block.
pub fn quarters(plan: &IslandPlan, seed: u64) -> Vec<Quarter> {
    let land: Vec<IVec2> = plan.land_blocks().collect();
    let mainland: Vec<IVec2> = land.iter().copied().filter(|&b| !plan.islet.contains(b)).collect();
    let centre = mainland.iter().map(|b| b.as_vec2() + 0.5).sum::<Vec2>() / mainland.len() as f32;
    let harbour: Vec<IVec2> = plan.basin.iter().chain(plan.entrance.iter()).collect();
    let near_harbour = |b: IVec2| harbour.iter().any(|&h| (h - b).abs().max_element() <= 2);
    let inland = |b: IVec2| (-1..=1).all(|dy| (-1..=1).all(|dx| plan.is_land(b + IVec2::new(dx, dy))));

    // Glasshill: the fifth of the mainland nearest the centre, inland and off the docks.
    let mut core: Vec<IVec2> = mainland.iter().copied().filter(|&b| inland(b) && !near_harbour(b)).collect();
    let dist = |b: IVec2| (b.as_vec2() + 0.5).distance(centre);
    core.sort_by(|a, b| dist(*a).total_cmp(&dist(*b)).then(a.x.cmp(&b.x)).then(a.y.cmp(&b.y)));
    core.truncate(mainland.len() / 5);

    let of_land = |b: IVec2| {
        if plan.islet.contains(b) {
            Quarter::Saltgarden
        } else if near_harbour(b) {
            Quarter::City(District::Cutwater)
        } else if core.contains(&b) {
            Quarter::City(District::Glasshill)
        } else {
            // West of a wavering north-south line through the centre: Kettle Row.
            let wobble = (fbm(seed ^ 0x6B65_7474_6C65, Vec2::new(0.0, b.y as f32 / 5.0)) - 0.5) * 6.0;
            if (b.x as f32 + 0.5) < centre.x + wobble { Quarter::City(District::KettleRow) } else { Quarter::City(District::LanternMile) }
        }
    };
    let mut own: Vec<(IVec2, Quarter)> = land.iter().map(|&b| (b, of_land(b))).collect();
    // A Kettle Row or Lantern Mile block cut off from the rest of its district
    // joins the quarter it touches most.
    let (kettle, lantern) = (Quarter::City(District::KettleRow), Quarter::City(District::LanternMile));
    for _ in 0..8 {
        let mut changed = false;
        for q in [kettle, lantern] {
            let blocks: Vec<IVec2> = own.iter().filter(|(_, o)| *o == q).map(|(b, _)| *b).collect();
            let main = largest_piece(&blocks);
            let current = own.clone();
            let at = |b: IVec2| current.iter().find(|(c, _)| *c == b).map(|(_, o)| *o);
            for (b, o) in own.iter_mut() {
                if *o != q || main.contains(b) {
                    continue;
                }
                let around: Vec<Quarter> = N4.iter().filter_map(|&d| at(*b + d)).filter(|&n| n != q && n != Quarter::Saltgarden).collect();
                if let Some(&most) = around.iter().max_by_key(|&&n| (around.iter().filter(|&&m| m == n).count(), Quarter::ALL.iter().position(|&a| a == n)))
                {
                    *o = most;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    plan.blocks()
        .iter()
        .map(|b| {
            let nearest = own.iter().min_by_key(|(l, _)| ((*l - b).length_squared(), l.x, l.y)).unwrap();
            nearest.1
        })
        .collect()
}

/// The biggest 4-connected piece of a set of blocks.
fn largest_piece(blocks: &[IVec2]) -> Vec<IVec2> {
    let mut best: Vec<IVec2> = Vec::new();
    let mut seen: Vec<IVec2> = Vec::new();
    for &start in blocks {
        if seen.contains(&start) {
            continue;
        }
        let mut piece = vec![start];
        let mut i = 0;
        while i < piece.len() {
            for n in N4.map(|d| piece[i] + d) {
                if blocks.contains(&n) && !piece.contains(&n) {
                    piece.push(n);
                }
            }
            i += 1;
        }
        seen.extend(&piece);
        if piece.len() > best.len() {
            best = piece;
        }
    }
    best
}
