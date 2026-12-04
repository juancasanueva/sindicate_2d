//! World space -> screen space. The camera looks down at a tilt, so the world's
//! y axis is squashed on screen, and things further north are drawn behind.

use std::f32::consts::FRAC_PI_2;

use bevy::math::Vec2;

/// Vertical squash of the tilted camera. Every stack and the ground use it.
pub const SQUASH: f32 = 0.75;

/// Fixed draw layers. Sorted objects live between `OBJECTS - 1` and `OBJECTS`.
pub mod z {
    pub const GROUND: f32 = 0.0;
    pub const DECAL: f32 = 1.0;
    pub const LIGHT: f32 = 2.0;
    pub const OBJECTS: f32 = 10.0;
    pub const RAIN: f32 = 50.0;
    pub const OVERLAY: f32 = 60.0;
}

/// Whole-pixel screen position of a world point.
pub fn to_screen(world: Vec2) -> Vec2 {
    Vec2::new(world.x.round(), (world.y * SQUASH).round())
}

/// Draw depth for an object touching the ground at `world_y`: further north
/// (larger y) is further back.
pub fn depth(world_y: f32) -> f32 {
    z::OBJECTS - world_y * 0.0004
}

/// Stack turn (screen space, y down, 0 = facing down) for a world heading
/// (y up, 0 = facing +x).
pub fn screen_turn(heading: f32) -> f32 {
    -heading - FRAC_PI_2
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn screen_positions_are_whole_pixels_with_squashed_y() {
        assert_eq!(to_screen(Vec2::new(10.4, 100.0)), Vec2::new(10.0, 75.0));
    }

    #[test]
    fn north_is_drawn_behind_south() {
        assert!(depth(500.0) < depth(100.0));
        assert!(depth(2000.0) > z::OBJECTS - 1.0);
    }

    #[test]
    fn turn_points_the_model_front_along_the_heading() {
        // The model's front is screen-down (0, 1); turning maps it to (-sin t, cos t).
        for heading in [0.0, FRAC_PI_2, PI, -FRAC_PI_2, 0.7] {
            let t = screen_turn(heading);
            let front = Vec2::new(-t.sin(), t.cos());
            let expected = Vec2::new(heading.cos(), -heading.sin()); // world y up -> screen y down
            assert!(front.distance(expected) < 1e-5, "heading {heading}");
        }
    }
}
