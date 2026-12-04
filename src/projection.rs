//! World space -> screen space. The camera is turned 45 degrees (streets run
//! diagonally) and looks down at a tilt, so after the turn the camera's y axis
//! is squashed on screen, and things further up the screen are drawn behind.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use bevy::math::Vec2;

/// Vertical squash of the tilted camera (sine of its elevation). Every stack
/// and the ground use it. Below about 0.6 roofs get too thin.
pub const SQUASH: f32 = 0.6;

/// Screen pixels (at zoom 1) per world unit. Art is drawn at this resolution,
/// so models have twice the voxels of their world footprint.
pub const PPU: f32 = 2.0;

/// Camera yaw: world east runs down-right on screen, north runs up-right.
pub const YAW: f32 = -FRAC_PI_4;

/// Fixed draw layers. Sorted objects live around `OBJECTS`.
pub mod z {
    pub const GROUND: f32 = 0.0;
    /// Objects mirrored in the wet street.
    pub const REFLECTION: f32 = 0.5;
    pub const DECAL: f32 = 1.0;
    pub const LIGHT: f32 = 2.0;
    pub const OBJECTS: f32 = 30.0;
    /// Local z of a child drawn under every sorted object (beams, glows).
    pub const UNDER_OBJECTS: f32 = -20.0;
    pub const RAIN: f32 = 50.0;
    pub const OVERLAY: f32 = 60.0;
}

const DEPTH_PER_PIXEL: f32 = 0.003;

/// World direction/offset turned into the camera's frame (before the squash).
pub fn to_camera(world: Vec2) -> Vec2 {
    Vec2::from_angle(YAW).rotate(world)
}

pub fn from_camera(camera: Vec2) -> Vec2 {
    Vec2::from_angle(-YAW).rotate(camera)
}

/// Screen position of a world point, unrounded.
pub fn to_screen_exact(world: Vec2) -> Vec2 {
    let c = to_camera(world) * PPU;
    Vec2::new(c.x, c.y * SQUASH)
}

/// Whole-pixel screen position of a world point.
pub fn to_screen(world: Vec2) -> Vec2 {
    to_screen_exact(world).round()
}

/// The world point on the ground under a screen position.
pub fn from_screen(screen: Vec2) -> Vec2 {
    from_camera(Vec2::new(screen.x, screen.y / SQUASH) / PPU)
}

/// Draw depth for an object touching the ground at `world`: higher up the
/// screen is further back.
pub fn depth(world: Vec2) -> f32 {
    z::OBJECTS - to_camera(world).y * DEPTH_PER_PIXEL
}

/// Angle on screen (before the squash) of a world heading.
pub fn camera_angle(heading: f32) -> f32 {
    heading + YAW
}

/// Stack turn (screen space, y down, 0 = facing down) for a world heading
/// (y up, 0 = facing +x).
pub fn screen_turn(heading: f32) -> f32 {
    -camera_angle(heading) - FRAC_PI_2
}

/// Inverse of `screen_turn`.
pub fn heading_for_turn(turn: f32) -> f32 {
    -turn - FRAC_PI_2 - YAW
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn streets_run_diagonally() {
        let east = to_screen_exact(Vec2::X);
        let north = to_screen_exact(Vec2::Y);
        assert!(east.x > 0.0 && east.y < 0.0, "east goes down-right, got {east}");
        assert!(north.x > 0.0 && north.y > 0.0, "north goes up-right, got {north}");
        // Both street directions meet the horizon at the same slope.
        assert!((east.y.abs() / east.x - north.y / north.x).abs() < 1e-5);
    }

    #[test]
    fn screen_and_world_round_trip() {
        for p in [Vec2::new(10.0, 20.0), Vec2::new(-300.0, 1200.0)] {
            assert!(from_screen(to_screen_exact(p)).distance(p) < 1e-3);
        }
    }

    #[test]
    fn screen_positions_are_whole_pixels() {
        let s = to_screen(Vec2::new(10.4, 100.3));
        assert_eq!(s, s.round());
    }

    #[test]
    fn up_the_screen_is_drawn_behind() {
        assert!(depth(Vec2::new(0.0, 500.0)) < depth(Vec2::ZERO), "north is further back");
        assert!(depth(Vec2::new(500.0, 0.0)) > depth(Vec2::ZERO), "east comes forward");
        for corner in [Vec2::splat(-200.0), Vec2::splat(1800.0), Vec2::new(-200.0, 1800.0), Vec2::new(1800.0, -200.0)] {
            let d = depth(corner);
            assert!(d > z::LIGHT - z::UNDER_OBJECTS && d < z::RAIN, "depth {d} leaves its band");
        }
    }

    #[test]
    fn turn_points_the_model_front_along_the_heading() {
        // The model's front is screen-down (0, 1); turning maps it to (-sin t, cos t).
        for heading in [0.0, FRAC_PI_2, PI, -FRAC_PI_2, 0.7] {
            let t = screen_turn(heading);
            let front = Vec2::new(-t.sin(), t.cos());
            let on_camera = to_camera(Vec2::from_angle(heading));
            let expected = Vec2::new(on_camera.x, -on_camera.y); // y up -> screen y down
            assert!(front.distance(expected) < 1e-5, "heading {heading}");
            assert!((heading_for_turn(t) - heading).abs() < 1e-5);
        }
    }
}
