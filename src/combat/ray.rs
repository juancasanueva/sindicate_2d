//! Hitscan: the first wall or target a straight shot meets.

use bevy::math::{Rect, Vec2};

#[derive(Clone, Copy, Debug)]
pub struct Target<T> {
    pub id: T,
    pub center: Vec2,
    pub radius: f32,
}

/// Distance along a unit `dir` to the first point of the circle, if ahead.
pub fn ray_circle(origin: Vec2, dir: Vec2, center: Vec2, radius: f32) -> Option<f32> {
    let to = center - origin;
    let along = to.dot(dir);
    let miss2 = to.length_squared() - along * along;
    let r2 = radius * radius;
    if miss2 > r2 {
        return None;
    }
    let half = (r2 - miss2).sqrt();
    let t = if along - half >= 0.0 { along - half } else { along + half };
    (t >= 0.0).then_some(t)
}

/// Distance along `dir` to where the ray enters the rectangle, if ahead.
pub fn ray_rect(origin: Vec2, dir: Vec2, rect: Rect) -> Option<f32> {
    let mut near = f32::NEG_INFINITY;
    let mut far = f32::INFINITY;
    for (o, d, min, max) in [(origin.x, dir.x, rect.min.x, rect.max.x), (origin.y, dir.y, rect.min.y, rect.max.y)] {
        if d.abs() < 1e-8 {
            if o < min || o > max {
                return None;
            }
            continue;
        }
        let (a, b) = ((min - o) / d, (max - o) / d);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far && far >= 0.0).then_some(near.max(0.0))
}

/// Casts a shot of `range` and returns how far it went and what it hit
/// (`None` for a wall or nothing).
pub fn cast<T: Copy>(origin: Vec2, dir: Vec2, range: f32, walls: &[Rect], targets: &[Target<T>]) -> (f32, Option<T>) {
    let wall = walls.iter().filter_map(|w| ray_rect(origin, dir, *w)).fold(range, f32::min);
    targets
        .iter()
        .filter_map(|t| ray_circle(origin, dir, t.center, t.radius).map(|d| (d, t.id)))
        .filter(|(d, _)| *d < wall)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or((wall, None), |(d, id)| (d, Some(id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: u32, x: f32, y: f32) -> Target<u32> {
        Target { id, center: Vec2::new(x, y), radius: 4.0 }
    }

    #[test]
    fn hits_the_nearest_target_in_line() {
        let targets = [target(1, 80.0, 0.0), target(2, 40.0, 1.0), target(3, 20.0, 30.0)];
        let (d, hit) = cast(Vec2::ZERO, Vec2::X, 200.0, &[], &targets);
        assert_eq!(hit, Some(2));
        assert!((d - (40.0 - 15f32.sqrt())).abs() < 1e-3);
    }

    #[test]
    fn walls_stop_bullets() {
        let wall = Rect::new(30.0, -10.0, 34.0, 10.0);
        let (d, hit) = cast(Vec2::ZERO, Vec2::X, 200.0, &[wall], &[target(1, 50.0, 0.0)]);
        assert_eq!(hit, None);
        assert!((d - 30.0).abs() < 1e-4);
    }

    #[test]
    fn targets_behind_or_out_of_range_are_safe() {
        assert_eq!(cast(Vec2::ZERO, Vec2::X, 200.0, &[], &[target(1, -40.0, 0.0)]).1, None);
        let (d, hit) = cast(Vec2::ZERO, Vec2::X, 30.0, &[], &[target(1, 60.0, 0.0)]);
        assert_eq!((d, hit), (30.0, None));
    }

    #[test]
    fn rays_parallel_to_a_wall_miss_it() {
        let wall = Rect::new(-10.0, 5.0, 100.0, 9.0);
        assert_eq!(ray_rect(Vec2::ZERO, Vec2::X, wall), None);
        assert_eq!(ray_rect(Vec2::ZERO, Vec2::Y, wall), Some(5.0));
    }
}
