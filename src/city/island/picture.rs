//! The island plan as a picture, north up: open water, quays, roads and
//! bridges, land tinted by quarter, buildings, landmarks, the contacts, the
//! weapon caches and the player's start. For looking at the generator's
//! output (`SINDICATE_DEMO=islandplan` writes it to `/tmp/island_plan.png`).

use bevy::math::{Rect, Vec2};

use super::{IslandLayout, Quarter};
use crate::city::layout::{BuildingKind, District, LandmarkKind};

type Rgb = [u8; 3];

fn tint(q: Quarter) -> Rgb {
    match q {
        Quarter::City(District::Glasshill) => [80, 130, 220],
        Quarter::City(District::KettleRow) => [190, 100, 64],
        Quarter::City(District::LanternMile) => [214, 90, 180],
        Quarter::City(District::Cutwater) => [70, 160, 150],
        Quarter::Saltgarden => [120, 180, 80],
    }
}

fn scale(c: Rgb, k: f32) -> Rgb {
    c.map(|v| (v as f32 * k).min(255.0) as u8)
}

/// An RGB picture of the plan at `units` world units per pixel.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    units: f32,
}

impl Picture {
    fn put(&mut self, x: i64, y: i64, c: Rgb) {
        if x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height {
            let i = (y as usize * self.width as usize + x as usize) * 3;
            self.rgb[i..i + 3].copy_from_slice(&c);
        }
    }

    /// Pixel of a world point (north up).
    fn pixel(&self, p: Vec2) -> (i64, i64) {
        ((p.x / self.units).floor() as i64, self.height as i64 - 1 - (p.y / self.units).floor() as i64)
    }

    fn fill(&mut self, r: Rect, c: Rgb) {
        let (x0, y1) = self.pixel(r.min);
        let (x1, y0) = self.pixel(r.max);
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.put(x, y, c);
            }
        }
    }

    fn dot(&mut self, p: Vec2, radius: i64, c: Rgb, rim: Option<Rgb>) {
        let (cx, cy) = self.pixel(p);
        let outer = radius + rim.map_or(0, |_| 1);
        for dy in -outer..=outer {
            for dx in -outer..=outer {
                let d = dx * dx + dy * dy;
                if d <= radius * radius {
                    self.put(cx + dx, cy + dy, c);
                } else if let Some(rim) = rim
                    && d <= outer * outer
                {
                    self.put(cx + dx, cy + dy, rim);
                }
            }
        }
    }
}

pub fn render(island: &IslandLayout, units: f32) -> Picture {
    let plan = &island.plan;
    let size = plan.world_size();
    let (width, height) = ((size.x / units).ceil() as u32, (size.y / units).ceil() as u32);
    let mut pic = Picture { width, height, rgb: vec![0; (width * height * 3) as usize], units };
    for py in 0..height {
        for px in 0..width {
            let p = Vec2::new((px as f32 + 0.5) * units, (height - 1 - py) as f32 * units + units * 0.5);
            let block = crate::city::layout::block_of(p);
            let c = if plan.is_water(p) {
                let depth = if plan.is_harbour(block) { 0.8 } else { 1.0 };
                scale([22, 44, 78], depth)
            } else if plan.on_road(p) {
                if plan.bridges.iter().any(|b| b.deck().contains(p)) { [150, 120, 84] } else { [58, 58, 64] }
            } else if plan.is_land(block) {
                scale(tint(plan.quarter(block).unwrap()), 0.55)
            } else {
                [140, 140, 132]
            };
            pic.put(px as i64, py as i64, c);
        }
    }
    let city = &island.city;
    for b in &city.buildings {
        let q = plan.quarter_at(b.rect.center());
        let c = if b.kind == BuildingKind::Containers { [200, 110, 50] } else { scale(tint(q), 0.95) };
        pic.fill(b.rect, c);
    }
    pic.fill(city.garage_rect, [255, 150, 40]);
    for rail in &city.barriers {
        pic.fill(*rail, [235, 235, 235]);
    }
    for l in &city.landmarks {
        let c = match l.kind {
            LandmarkKind::Crane => [250, 210, 40],
            LandmarkKind::RadioMast => [230, 40, 40],
            LandmarkKind::MarketHall => [255, 120, 230],
            LandmarkKind::WaterTower => [130, 80, 40],
        };
        if l.kind == LandmarkKind::Crane {
            pic.fill(l.art_rect(), scale(c, 0.6));
        }
        pic.fill(l.rect, c);
    }
    for s in &city.signals {
        pic.put(pic.pixel(s.pos).0, pic.pixel(s.pos).1, [255, 60, 60]);
    }
    for &b in &city.barges {
        pic.fill(Rect::from_center_half_size(b, Vec2::new(40.0, 12.0)), [110, 80, 60]);
    }
    for c in &city.caches {
        pic.dot(c.pos, 3, if c.rockets { [255, 140, 0] } else { [60, 230, 60] }, Some([0, 0, 0]));
    }
    for (p, c) in island.contacts.all().into_iter().zip([[214, 118, 40], [34, 150, 140], [160, 64, 190]]) {
        pic.dot(p, 6, c, Some([255, 255, 255]));
    }
    pic.dot(city.player_start, 3, [255, 255, 255], Some([0, 0, 0]));
    pic
}

/// A PNG file of an RGB picture (stored, uncompressed deflate blocks).
pub fn png(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in bytes {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(data);
        let crc = crc32(&out[start..]);
        out.extend(crc.to_be_bytes());
    }
    let mut raw = Vec::with_capacity((width as usize * 3 + 1) * height as usize);
    for row in rgb.chunks(width as usize * 3) {
        raw.push(0);
        raw.extend(row);
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        zlib.push((i + 1 == blocks.len()) as u8);
        let len = block.len() as u16;
        zlib.extend(len.to_le_bytes());
        zlib.extend((!len).to_le_bytes());
        zlib.extend(*block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend(((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut header = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Generates the island, writes its plan to `path` and returns a summary:
/// generation time, land, quarters, roads and what is placed.
pub fn save_plan(path: &str, units: f32) -> std::io::Result<String> {
    let start = std::time::Instant::now();
    let island = IslandLayout::generate(super::ISLAND_SEED);
    let generated = start.elapsed();
    let pic = render(&island, units);
    std::fs::write(path, png(pic.width, pic.height, &pic.rgb))?;
    let plan = &island.plan;
    let land = plan.land_blocks().count();
    let quarters: Vec<String> = Quarter::ALL.iter().map(|&q| format!("{} {}", q.name(), plan.land_blocks().filter(|&b| plan.quarter(b) == Some(q)).count())).collect();
    let city = &island.city;
    Ok(format!(
        "island plan {}x{} px at {units} units/px -> {path}\n generated in {:.1} ms (seed {})\n map {}x{} blocks, land {land} (islet {}), {} road segments, {} bridges, {} water rects\n quarters: {}\n buildings {}, landmarks {}, lamps {}, props {}, signals {}, parking {}, caches {}, walls {}",
        pic.width,
        pic.height,
        generated.as_secs_f64() * 1000.0,
        super::ISLAND_SEED,
        plan.size.x,
        plan.size.y,
        plan.land_blocks().filter(|&b| plan.islet.contains(b)).count(),
        plan.segments().len(),
        plan.bridges.len(),
        plan.water_rects().len(),
        quarters.join(", "),
        city.buildings.len(),
        city.landmarks.len(),
        city.lamps.len(),
        city.props.len(),
        city.signals.len(),
        city.parking.len(),
        city.caches.len(),
        island.walls().len(),
    ))
}
