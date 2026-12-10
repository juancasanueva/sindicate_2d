//! A spatial index over the city's walls: a uniform grid of cells over the
//! world, each listing the walls that overlap it. Collision and line-of-sight
//! queries ask only the cells around them, so their cost depends on what is
//! nearby, not on the size of the island (about 5.5k walls and 0.3k water
//! rects).

use bevy::math::{IVec2, Rect, Vec2};

/// Side of a cell in world units: half a block, so a car or a person
/// overlaps one to four cells.
pub const CELL: f32 = 88.0;

#[derive(Clone, Debug, Default)]
pub struct WallIndex {
    rects: Vec<Rect>,
    /// World point of cell (0, 0)'s lower corner.
    origin: Vec2,
    /// Cells across and up.
    dims: IVec2,
    /// The walls overlapping each cell, row by row.
    cells: Vec<Vec<u32>>,
}

impl WallIndex {
    pub fn new(rects: Vec<Rect>) -> Self {
        if rects.is_empty() {
            return Self::default();
        }
        let bounds = rects.iter().copied().reduce(|a, b| a.union(b)).unwrap();
        let origin = bounds.min;
        let dims = ((bounds.max - origin) / CELL).floor().as_ivec2() + 1;
        let mut index = Self { rects, origin, dims, cells: vec![Vec::new(); (dims.x * dims.y) as usize] };
        for (i, r) in index.rects.iter().enumerate() {
            let (lo, hi) = index.span(*r);
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    index.cells[(y * dims.x + x) as usize].push(i as u32);
                }
            }
        }
        index
    }

    /// Every wall, in the order given.
    pub fn all(&self) -> &[Rect] {
        &self.rects
    }

    pub fn len(&self) -> usize {
        self.rects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// The first and last cell an area touches, clamped to the grid.
    fn span(&self, area: Rect) -> (IVec2, IVec2) {
        let cell = |p: Vec2| ((p - self.origin) / CELL).floor().as_ivec2().clamp(IVec2::ZERO, self.dims - 1);
        (cell(area.min), cell(area.max))
    }

    /// Every wall that may touch `area` (closed: touching counts), each once,
    /// in the order given. Walls off in other cells are left out; a wall that
    /// shares a cell with the area but doesn't reach it may be in.
    pub fn near(&self, area: Rect) -> Vec<Rect> {
        if self.rects.is_empty() {
            return Vec::new();
        }
        let (lo, hi) = self.span(area);
        let mut found: Vec<u32> = Vec::new();
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                found.extend(&self.cells[(y * self.dims.x + x) as usize]);
            }
        }
        found.sort_unstable();
        found.dedup();
        found.into_iter().map(|i| self.rects[i as usize]).collect()
    }

    /// Every wall that may touch a circle.
    pub fn around(&self, center: Vec2, radius: f32) -> Vec<Rect> {
        self.near(Rect::from_center_half_size(center, Vec2::splat(radius)))
    }

    /// Every wall that may cross the straight line from `a` to `b`.
    pub fn between(&self, a: Vec2, b: Vec2) -> Vec<Rect> {
        self.near(Rect::from_corners(a, b))
    }

    /// Every wall that may stop a ray from `origin` along unit `dir` within `range`.
    pub fn along(&self, origin: Vec2, dir: Vec2, range: f32) -> Vec<Rect> {
        self.between(origin, origin + dir * range)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::ray;
    use crate::util::rng::Rng;
    use crate::vehicle::physics::circle_vs_rect;

    fn island_walls() -> Vec<Rect> {
        crate::city::test_island().foot_walls()
    }

    #[test]
    fn indexed_queries_find_what_brute_force_finds() {
        let walls = island_walls();
        assert!(walls.len() > 5000, "{} walls", walls.len());
        let index = WallIndex::new(walls.clone());
        assert_eq!(index.all(), &walls[..]);
        let size = crate::city::test_island().plan.world_size();
        let mut rng = Rng::new(17);
        for _ in 0..3000 {
            let p = Vec2::new(rng.range_f32(-300.0, size.x + 300.0), rng.range_f32(-300.0, size.y + 300.0));
            // Circles: the same pushes, in the same order.
            let r = rng.range_f32(1.0, 20.0);
            let brute: Vec<Rect> = walls.iter().copied().filter(|w| circle_vs_rect(p, r, *w).is_some()).collect();
            let indexed: Vec<Rect> = index.around(p, r).into_iter().filter(|w| circle_vs_rect(p, r, *w).is_some()).collect();
            assert_eq!(indexed, brute, "circle at {p} r {r}");
            // Areas: every wall that intersects.
            let area = Rect::from_center_half_size(p, Vec2::new(rng.range_f32(0.0, 200.0), rng.range_f32(0.0, 200.0)));
            let hit = |w: &Rect| w.min.x <= area.max.x && w.max.x >= area.min.x && w.min.y <= area.max.y && w.max.y >= area.min.y;
            let brute: Vec<Rect> = walls.iter().copied().filter(hit).collect();
            let indexed: Vec<Rect> = index.near(area).into_iter().filter(hit).collect();
            assert_eq!(indexed, brute, "area {area:?}");
            // Rays: the same first wall.
            let dir = Vec2::from_angle(rng.range_f32(0.0, std::f32::consts::TAU));
            let range = rng.range_f32(1.0, 600.0);
            let brute = ray::cast::<()>(p, dir, range, &walls, &[]).0;
            let indexed = ray::cast::<()>(p, dir, range, &index.along(p, dir, range), &[]).0;
            assert_eq!(indexed, brute, "ray from {p} along {dir}");
        }
    }

    #[test]
    fn a_query_looks_at_a_few_walls_not_all() {
        let index = WallIndex::new(island_walls());
        let size = crate::city::test_island().plan.world_size();
        let mut rng = Rng::new(3);
        let mut most = 0;
        for _ in 0..500 {
            let p = Vec2::new(rng.range_f32(0.0, size.x), rng.range_f32(0.0, size.y));
            most = most.max(index.around(p, 12.0).len());
        }
        assert!(most < 60, "a car-sized query saw {most} of {} walls", index.len());
    }

    #[test]
    fn walls_outside_the_grid_and_an_empty_index() {
        let index = WallIndex::new(vec![Rect::new(0.0, 0.0, 10.0, 10.0), Rect::new(500.0, 500.0, 520.0, 510.0)]);
        // Queries past the grid clamp to its edge cells and stay correct.
        assert_eq!(index.around(Vec2::new(-5.0, 5.0), 6.0), vec![Rect::new(0.0, 0.0, 10.0, 10.0)]);
        assert!(index.around(Vec2::new(5000.0, 5000.0), 6.0).iter().all(|w| circle_vs_rect(Vec2::splat(5000.0), 6.0, *w).is_none()));
        assert!(index.near(Rect::new(200.0, 200.0, 210.0, 210.0)).is_empty());
        assert!(WallIndex::new(Vec::new()).around(Vec2::ZERO, 10.0).is_empty());
    }
}
