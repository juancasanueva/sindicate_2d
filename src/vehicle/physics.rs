//! Arcade car physics: weight, grip that breaks under the handbrake, and
//! simple circle collisions. World units are pixels, y points up.

use bevy::math::{Rect, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarState {
    pub pos: Vec2,
    /// Radians, world space; 0 faces +x.
    pub heading: f32,
    pub vel: Vec2,
}

impl CarState {
    pub fn new(pos: Vec2, heading: f32) -> Self {
        Self { pos, heading, vel: Vec2::ZERO }
    }

    pub fn forward(&self) -> Vec2 {
        Vec2::from_angle(self.heading)
    }

    /// Signed speed along the heading.
    pub fn forward_speed(&self) -> f32 {
        self.vel.dot(self.forward())
    }

    /// Centers of the two collision circles (front and rear axle).
    pub fn circles(&self) -> [Vec2; 2] {
        let f = self.forward() * AXLE_OFFSET;
        [self.pos + f, self.pos - f]
    }
}

pub const AXLE_OFFSET: f32 = 5.0;
pub const CIRCLE_RADIUS: f32 = 6.5;
/// How far from a car's center a wall it may touch this frame can be: its
/// circles, and room for the pushes and a frame's travel.
pub const WALL_REACH: f32 = AXLE_OFFSET + CIRCLE_RADIUS + 12.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarInput {
    /// -1 reverse/brake .. 1 full throttle.
    pub throttle: f32,
    /// -1 right .. 1 left (counter-clockwise).
    pub steer: f32,
    pub handbrake: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarSpec {
    pub engine: f32,
    pub brake: f32,
    pub max_speed: f32,
    pub reverse_speed: f32,
    pub steer_rate: f32,
    pub grip: f32,
    pub drift_grip: f32,
    pub drag: f32,
}

impl CarSpec {
    pub const CIVILIAN: Self = Self {
        engine: 230.0,
        brake: 420.0,
        max_speed: 250.0,
        reverse_speed: 70.0,
        steer_rate: 3.2,
        grip: 11.0,
        drift_grip: 1.4,
        drag: 0.35,
    };

    pub const POLICE: Self = Self { engine: 260.0, max_speed: 265.0, ..Self::CIVILIAN };
}

pub fn step(state: CarState, input: CarInput, spec: &CarSpec, dt: f32) -> CarState {
    let throttle = input.throttle.clamp(-1.0, 1.0);
    let steer = input.steer.clamp(-1.0, 1.0);
    let fwd = state.forward();
    let left = fwd.perp();
    let mut v_fwd = state.vel.dot(fwd);
    let mut v_side = state.vel.dot(left);

    if throttle > 0.0 {
        if v_fwd < -1.0 {
            v_fwd = approach(v_fwd, 0.0, spec.brake * throttle * dt);
        } else {
            let headroom = (1.0 - v_fwd / spec.max_speed).max(0.0);
            v_fwd += spec.engine * throttle * headroom * dt;
        }
    } else if throttle < 0.0 {
        if v_fwd > 1.0 {
            v_fwd = approach(v_fwd, 0.0, spec.brake * -throttle * dt);
        } else {
            v_fwd = approach(v_fwd, -spec.reverse_speed, spec.engine * -throttle * 0.6 * dt);
        }
    }

    v_fwd -= v_fwd * spec.drag * dt;
    if input.handbrake {
        v_fwd = approach(v_fwd, 0.0, spec.brake * 0.35 * dt);
    }
    let grip = if input.handbrake { spec.drift_grip } else { spec.grip };
    v_side *= (-grip * dt).exp();

    // Steering needs rolling wheels; reversing flips it like a real car.
    let traction = (v_fwd.abs() / 45.0).min(1.0) * v_fwd.signum();
    let boost = if input.handbrake { 1.35 } else { 1.0 };
    let heading = state.heading + steer * spec.steer_rate * traction * boost * dt;

    let vel = fwd * v_fwd + left * v_side;
    CarState { pos: state.pos + vel * dt, heading, vel }
}

fn approach(value: f32, target: f32, amount: f32) -> f32 {
    if value < target { (value + amount).min(target) } else { (value - amount).max(target) }
}

/// Pushes a circle out of a rectangle. Returns the push and the surface normal.
pub fn circle_vs_rect(center: Vec2, radius: f32, rect: Rect) -> Option<(Vec2, Vec2)> {
    let closest = center.clamp(rect.min, rect.max);
    let delta = center - closest;
    let dist_sq = delta.length_squared();
    if dist_sq >= radius * radius {
        return None;
    }
    if dist_sq > 1e-6 {
        let dist = dist_sq.sqrt();
        let normal = delta / dist;
        return Some((normal * (radius - dist), normal));
    }
    // Center inside the rectangle: leave through the nearest side.
    let exits = [
        (center.x - rect.min.x, Vec2::NEG_X),
        (rect.max.x - center.x, Vec2::X),
        (center.y - rect.min.y, Vec2::NEG_Y),
        (rect.max.y - center.y, Vec2::Y),
    ];
    let (depth, normal) = exits.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    Some((normal * (depth + radius), normal))
}

/// Resolves a car against static walls. Returns the impact speed (0 if none).
pub fn collide_with_walls(state: &mut CarState, walls: &[Rect]) -> f32 {
    let mut impact: f32 = 0.0;
    for _ in 0..2 {
        for center in state.circles() {
            for wall in walls {
                let Some((push, normal)) = circle_vs_rect(center, CIRCLE_RADIUS, *wall) else {
                    continue;
                };
                state.pos += push;
                let into = state.vel.dot(normal);
                if into < 0.0 {
                    impact = impact.max(-into);
                    state.vel -= normal * into * 1.3;
                    state.vel *= 0.8;
                }
            }
        }
    }
    impact
}

/// Separates two cars of equal mass. Returns the impact speed (0 if none).
pub fn collide_cars(a: &mut CarState, b: &mut CarState) -> f32 {
    let mut impact: f32 = 0.0;
    for ca in a.circles() {
        for cb in b.circles() {
            let delta = ca - cb;
            let dist = delta.length();
            let overlap = 2.0 * CIRCLE_RADIUS - dist;
            if overlap <= 0.0 || dist < 1e-4 {
                continue;
            }
            let normal = delta / dist;
            a.pos += normal * overlap * 0.5;
            b.pos -= normal * overlap * 0.5;
            let closing = (a.vel - b.vel).dot(normal);
            if closing < 0.0 {
                impact = impact.max(-closing);
                let exchange = normal * closing * 0.65;
                a.vel -= exchange;
                b.vel += exchange;
            }
        }
    }
    impact
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(input: CarInput, seconds: f32) -> CarState {
        let mut state = CarState::new(Vec2::ZERO, 0.0);
        let dt = 1.0 / 60.0;
        for _ in 0..(seconds / dt) as usize {
            state = step(state, input, &CarSpec::CIVILIAN, dt);
        }
        state
    }

    #[test]
    fn throttle_accelerates_forward_without_passing_top_speed() {
        let state = drive(CarInput { throttle: 1.0, ..default() }, 10.0);
        assert!(state.forward_speed() > 150.0);
        assert!(state.forward_speed() <= CarSpec::CIVILIAN.max_speed);
        assert!(state.pos.x > 0.0);
    }

    #[test]
    fn steering_left_turns_counter_clockwise_when_moving() {
        let state = drive(CarInput { throttle: 1.0, steer: 1.0, ..default() }, 0.5);
        assert!(state.heading > 0.0);
    }

    #[test]
    fn a_parked_car_does_not_turn_on_the_spot() {
        let state = drive(CarInput { steer: 1.0, ..default() }, 1.0);
        assert_eq!(state.heading, 0.0);
    }

    #[test]
    fn handbrake_keeps_more_sideways_slide_than_grip() {
        let sliding = CarState { vel: Vec2::new(100.0, 80.0), ..CarState::new(Vec2::ZERO, 0.0) };
        let dt = 0.1;
        let gripped = step(sliding, CarInput::default(), &CarSpec::CIVILIAN, dt);
        let drifting = step(sliding, CarInput { handbrake: true, ..default() }, &CarSpec::CIVILIAN, dt);
        assert!(drifting.vel.y.abs() > gripped.vel.y.abs() * 2.0);
    }

    #[test]
    fn reverse_is_slower_than_forward() {
        let state = drive(CarInput { throttle: -1.0, ..default() }, 10.0);
        assert!(state.forward_speed() < 0.0);
        assert!(state.forward_speed() >= -CarSpec::CIVILIAN.reverse_speed - 0.01);
    }

    #[test]
    fn circle_is_pushed_out_of_a_wall() {
        let wall = Rect::new(0.0, 0.0, 10.0, 10.0);
        let (push, normal) = circle_vs_rect(Vec2::new(12.0, 5.0), 4.0, wall).unwrap();
        assert_eq!(normal, Vec2::X);
        assert!((push.x - 2.0).abs() < 1e-4);
        assert!(circle_vs_rect(Vec2::new(20.0, 5.0), 4.0, wall).is_none());
    }

    #[test]
    fn crashing_into_a_wall_stops_the_car_and_reports_impact() {
        let wall = Rect::new(10.0, -50.0, 40.0, 50.0);
        let mut state = CarState { vel: Vec2::new(200.0, 0.0), ..CarState::new(Vec2::new(8.0, 0.0), 0.0) };
        let impact = collide_with_walls(&mut state, &[wall]);
        assert!(impact > 150.0);
        assert!(state.vel.x <= 0.0);
        assert!(circle_vs_rect(state.circles()[0], CIRCLE_RADIUS - 0.01, wall).is_none());
    }

    #[test]
    fn cars_bounce_apart_and_share_momentum() {
        let mut a = CarState { vel: Vec2::new(100.0, 0.0), ..CarState::new(Vec2::ZERO, 0.0) };
        let mut b = CarState::new(Vec2::new(20.0, 0.0), 0.0);
        let impact = collide_cars(&mut a, &mut b);
        assert!(impact > 90.0);
        assert!(b.vel.x > 0.0 && a.vel.x < 100.0);
    }

    fn default() -> CarInput {
        CarInput::default()
    }
}
