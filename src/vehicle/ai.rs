//! Driving brains: lane-following traffic and grid-routing police. Pure
//! functions that turn a car state and a goal into a `CarInput`.

use std::f32::consts::{PI, TAU};

use bevy::math::Vec2;

use super::physics::{CarInput, CarState};
use crate::city::layout::{BLOCK, Dir, GRID, Light, QUAY_EDGE, ROAD_HALF, ashore, lane_point, nearest_line, on_grid};
use crate::util::rng::Rng;

pub fn wrap_angle(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

/// Steers towards `target`, slowing down for sharp turns.
pub fn seek(state: &CarState, target: Vec2, cruise: f32) -> CarInput {
    let to = target - state.pos;
    let desired = to.y.atan2(to.x);
    let diff = wrap_angle(desired - state.heading);
    let sharpness = diff.abs() / PI;
    let target_speed = cruise * (1.0 - sharpness * 1.6).max(0.25);
    let speed = state.forward_speed();
    CarInput {
        throttle: ((target_speed - speed) / 25.0).clamp(-1.0, 1.0),
        steer: (diff * 2.4).clamp(-1.0, 1.0),
        handbrake: false,
    }
}

/// Index of the next road line crossed when travelling `dir` from `along`
/// (a coordinate on the travel axis).
pub fn next_crossing(dir: Dir, along: f32) -> i32 {
    let cell = along / BLOCK;
    match dir {
        Dir::North | Dir::East => cell.floor() as i32 + 1,
        Dir::South | Dir::West => cell.ceil() as i32 - 1,
    }
}

fn axis(dir: Dir, p: Vec2) -> f32 {
    if dir.is_vertical() { p.y } else { p.x }
}

/// A traffic car's route state.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub dir: Dir,
    /// The road line the car travels on.
    pub road: i32,
    /// The road line it will cross next.
    pub crossing: i32,
    /// Set while turning: the point just past the intersection on the new lane.
    pub exit: Option<Vec2>,
}

impl Route {
    pub fn new(dir: Dir, road: i32, pos: Vec2) -> Self {
        Self { dir, road, crossing: next_crossing(dir, axis(dir, pos)), exit: None }
    }

    /// The point on the lane where it meets the next crossing.
    pub fn crossing_point(&self) -> Vec2 {
        lane_point(self.dir, self.road, self.crossing as f32 * BLOCK)
    }

    pub fn target(&self) -> Vec2 {
        self.exit.unwrap_or_else(|| self.crossing_point())
    }

    /// Advances the route as the car moves; picks a turn at each intersection.
    pub fn update(&mut self, pos: Vec2, rng: &mut Rng) {
        if let Some(exit) = self.exit {
            if pos.distance(exit) < 12.0 {
                self.exit = None;
            }
            return;
        }
        if pos.distance(self.crossing_point()) < 18.0 || !on_grid(self.crossing) {
            self.choose_turn(rng);
        }
    }

    fn choose_turn(&mut self, rng: &mut Rng) {
        let at = self.crossing;
        let options: Vec<Dir> = [self.dir, self.dir, self.dir.left(), self.dir.right()]
            .into_iter()
            .filter(|&d| {
                let road = if d == self.dir { self.road } else { at };
                let from = if d == self.dir { at } else { self.road };
                on_grid(road) && on_grid(step(d, from))
            })
            .collect();
        // Dead end at the city edge: turn around.
        let dir = if options.is_empty() { self.dir.left().left() } else { *rng.pick(&options) };

        if dir == self.dir {
            self.crossing = step(dir, at);
        } else if options.is_empty() {
            self.dir = dir;
            self.crossing = step(dir, at);
            self.exit = Some(lane_point(dir, self.road, at as f32 * BLOCK));
        } else {
            let from = self.road;
            self.dir = dir;
            self.road = at;
            self.crossing = step(dir, from);
            let past = from as f32 * BLOCK + axis(dir, dir.vec()) * (ROAD_HALF + 6.0);
            self.exit = Some(lane_point(dir, at, past));
        }
    }
}

/// Distance from the stop line within which a car reacts to a signal.
const STOP_LOOKAHEAD: f32 = 46.0;
/// Closer than this on yellow, a car goes through rather than slam the brakes.
const YELLOW_COMMIT: f32 = 12.0;

/// How far ahead the stop line of the next signalled intersection is, if the
/// car must stop there for `light`. Only inner intersections have signals, and
/// a car already turning through one never stops.
pub fn stop_distance(route: &Route, pos: Vec2, light: Light) -> Option<f32> {
    let signalled = |line: i32| (1..GRID).contains(&line);
    if route.exit.is_some() || !signalled(route.crossing) || !signalled(route.road) || light == Light::Green {
        return None;
    }
    let to_line = (route.crossing_point() - pos).dot(route.dir.vec()) - (ROAD_HALF + 3.0);
    let commit = if light == Light::Yellow { YELLOW_COMMIT } else { 0.0 };
    (to_line > commit && to_line < STOP_LOOKAHEAD).then_some(to_line)
}

/// Throttle that brings the car to rest `distance` ahead.
pub fn brake_for(state: &CarState, distance: f32) -> f32 {
    let wanted = (distance - 2.0).max(0.0) * 1.6;
    ((wanted - state.forward_speed()) / 20.0).clamp(-1.0, 0.0)
}

fn step(dir: Dir, line: i32) -> i32 {
    match dir {
        Dir::North | Dir::East => line + 1,
        Dir::South | Dir::West => line - 1,
    }
}

/// Where a police car should drive to reach `goal` along the road grid;
/// never into the Cut, even for a goal in the water.
pub fn police_target(pos: Vec2, goal: Vec2) -> Vec2 {
    let goal = ashore(goal);
    if pos.distance(goal) < 110.0 {
        return goal;
    }
    grid_route(pos, goal).clamp(Vec2::ZERO, Vec2::splat(GRID as f32 * BLOCK))
}

/// How far from the water's edge a goal on foot stays (a person is 3 across).
const FOOT_DRY: f32 = 6.0;

/// Where someone on foot (an officer going round the blocks) heads to reach
/// `goal` along the road grid. Unlike a car they may step onto the quay, but
/// never into the Cut: a goal in the water is the quay above it.
pub fn foot_target(pos: Vec2, goal: Vec2) -> Vec2 {
    let goal = Vec2::new(goal.x, goal.y.max(QUAY_EDGE + FOOT_DRY));
    if pos.distance(goal) < 110.0 {
        return goal;
    }
    let next = grid_route(pos, goal);
    if next == goal { goal } else { next.clamp(Vec2::ZERO, Vec2::splat(GRID as f32 * BLOCK)) }
}

/// The next point on the way from `pos` to `goal` along the road grid: a
/// corner, or `goal` itself once it is along the road ahead.
fn grid_route(pos: Vec2, goal: Vec2) -> Vec2 {
    let near_road = |c: f32| (c - nearest_line(c) as f32 * BLOCK).abs() <= ROAD_HALF + 8.0;
    let (on_v, on_h) = (near_road(pos.x), near_road(pos.y));
    let (pi, pj) = (nearest_line(pos.x), nearest_line(pos.y));
    let (gi, gj) = (nearest_line(goal.x), nearest_line(goal.y));
    let corner = |i: i32, j: i32| Vec2::new(i as f32 * BLOCK, j as f32 * BLOCK);
    let toward = |from: i32, to: i32| from + (to - from).signum();

    match (on_v, on_h) {
        (true, true) => {
            if (pi, pj) == (gi, gj) {
                goal
            } else if pj != gj && ((goal.y - pos.y).abs() >= (goal.x - pos.x).abs() || pi == gi) {
                corner(pi, toward(pj, gj))
            } else {
                corner(toward(pi, gi), pj)
            }
        }
        (true, false) => {
            if pi == gi && near_road(goal.x) { goal } else { corner(pi, nearest_line(pos.y + (goal.y - pos.y).signum() * BLOCK * 0.5)) }
        }
        (false, true) => {
            if pj == gj && near_road(goal.y) { goal } else { corner(nearest_line(pos.x + (goal.x - pos.x).signum() * BLOCK * 0.5), pj) }
        }
        (false, false) => goal,
    }
}

/// A point on the roads near `around` for a cruiser searching there: on one
/// of the two roads through the nearest intersection, up to most of a block
/// either way, inside the city.
pub fn search_spot(around: Vec2, rng: &mut Rng) -> Vec2 {
    let edge = GRID as f32 * BLOCK;
    let corner = Vec2::new(nearest_line(around.x) as f32 * BLOCK, nearest_line(around.y) as f32 * BLOCK);
    let along = rng.range_f32(-0.9, 0.9) * BLOCK;
    let spot = if rng.chance(0.5) { corner + Vec2::new(along, 0.0) } else { corner + Vec2::new(0.0, along) };
    spot.clamp(Vec2::ZERO, Vec2::splat(edge))
}

/// Seconds of pushing without moving before a car backs off.
const STUCK_AFTER: f32 = 1.0;
/// Seconds it reverses for.
const BACK_OFF: f32 = 0.8;

/// Gets a car that drives into a wall or a post and stays there unstuck: after
/// `STUCK_AFTER` seconds of throttle without moving it reverses for
/// `BACK_OFF` seconds, steering the other way, then drives on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Unstick {
    stuck: f32,
    reverse: f32,
}

impl Unstick {
    /// The input to use instead of `input` for a car at `speed`.
    pub fn drive(&mut self, input: CarInput, speed: f32, dt: f32) -> CarInput {
        if self.reverse > 0.0 {
            self.reverse -= dt;
            return CarInput { throttle: -1.0, steer: -input.steer.signum(), handbrake: false };
        }
        if input.throttle > 0.5 && speed < 5.0 {
            self.stuck += dt;
            if self.stuck > STUCK_AFTER {
                self.stuck = 0.0;
                self.reverse = BACK_OFF;
            }
        } else {
            self.stuck = 0.0;
        }
        input
    }
}

/// Police closer than this to the player's car stop routing and close in.
pub const ENGAGE: f32 = 150.0;
/// Slower than this, the player's car gets boxed in instead of rammed.
const BOX_SPEED: f32 = 40.0;
/// Center distance of the front and rear box-in spots (a car is 22 long).
const BOX_GAP: f32 = 25.0;
const BOX_SIDE: f32 = 15.0;

/// Where a police car closing in on the player's car aims, and how fast.
/// `role` is its rank by distance among the cars closing in (0 = nearest).
/// A moving player gets rammed: every car aims where the player is heading.
/// A slow one gets boxed in: cars pull up at the front, the back, then the sides.
/// Goals in the Cut are pulled back onto the road: police never drive into it.
pub fn police_goal(role: usize, me: &CarState, player: &CarState) -> (Vec2, f32) {
    if player.vel.length() > BOX_SPEED {
        let lead = (me.pos.distance(player.pos) / 250.0).clamp(0.0, 1.0);
        return (ashore(player.pos + player.vel * lead), 260.0);
    }
    let forward = player.forward();
    let right = Vec2::new(forward.y, -forward.x);
    let spot = match role {
        0 => player.pos + forward * BOX_GAP,
        1 => player.pos - forward * BOX_GAP,
        n => player.pos + right * BOX_SIDE * if n % 2 == 0 { 1.0 } else { -1.0 },
    };
    // Slow down on the way in and stop on the spot.
    let spot = ashore(spot);
    let cruise = ((me.pos.distance(spot) - 4.0) * 2.0).clamp(0.0, 200.0);
    (spot, cruise)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route_towards(crossing_line: i32, gap: f32) -> (Route, Vec2) {
        // Driving north on road 2, the stop line `gap` ahead.
        let line_y = crossing_line as f32 * BLOCK - ROAD_HALF - 3.0;
        let pos = lane_point(Dir::North, 2, line_y - gap);
        (Route::new(Dir::North, 2, pos), pos)
    }

    #[test]
    fn traffic_stops_on_red_before_the_line() {
        let (route, pos) = route_towards(3, 20.0);
        let d = stop_distance(&route, pos, Light::Red).expect("must stop on red");
        assert!((d - 20.0).abs() < 0.01);
        assert_eq!(stop_distance(&route, pos, Light::Green), None);
    }

    #[test]
    fn yellow_close_to_the_line_goes_through() {
        assert!(stop_distance(&route_towards(3, 30.0).0, route_towards(3, 30.0).1, Light::Yellow).is_some());
        let (route, pos) = route_towards(3, 6.0);
        assert_eq!(stop_distance(&route, pos, Light::Yellow), None);
    }

    #[test]
    fn cars_past_the_line_or_far_away_keep_going() {
        let (route, pos) = route_towards(3, -4.0);
        assert_eq!(stop_distance(&route, pos, Light::Red), None);
        let (route, pos) = route_towards(3, 90.0);
        assert_eq!(stop_distance(&route, pos, Light::Red), None);
    }

    #[test]
    fn edge_roads_have_no_signals() {
        let (route, pos) = route_towards(GRID, 20.0);
        assert_eq!(stop_distance(&route, pos, Light::Red), None);
    }

    #[test]
    fn braking_never_accelerates() {
        let state = CarState { pos: Vec2::ZERO, heading: 0.0, vel: Vec2::new(60.0, 0.0) };
        assert!(brake_for(&state, 5.0) < 0.0);
        assert!(brake_for(&state, 200.0) <= 0.0);
    }
    use crate::city::layout::on_road;
    use crate::vehicle::physics::{CarSpec, step as drive};

    #[test]
    fn wrap_angle_stays_in_range() {
        assert!((wrap_angle(3.0 * PI) - PI).abs() < 1e-4 || (wrap_angle(3.0 * PI) + PI).abs() < 1e-4);
        assert!((wrap_angle(0.5) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn next_crossing_is_ahead() {
        assert_eq!(next_crossing(Dir::North, 1.5 * BLOCK), 2);
        assert_eq!(next_crossing(Dir::South, 1.5 * BLOCK), 1);
        assert_eq!(next_crossing(Dir::East, 0.1), 1);
    }

    #[test]
    fn seek_turns_towards_a_target_on_the_left() {
        let state = CarState::new(Vec2::ZERO, 0.0);
        let input = seek(&state, Vec2::new(10.0, 50.0), 100.0);
        assert!(input.steer > 0.0 && input.throttle > 0.0);
    }

    #[test]
    fn traffic_drives_around_the_grid_on_roads() {
        let mut rng = Rng::new(9);
        let start = lane_point(Dir::North, 3, 2.5 * BLOCK);
        let mut state = CarState::new(start, std::f32::consts::FRAC_PI_2);
        let mut route = Route::new(Dir::North, 3, start);
        let mut intersections = 0;
        let mut last = route.crossing;
        let dt = 1.0 / 60.0;
        for _ in 0..60 * 60 {
            route.update(state.pos, &mut rng);
            if route.crossing != last {
                intersections += 1;
                last = route.crossing;
            }
            state = drive(state, seek(&state, route.target(), 85.0), &CarSpec::CIVILIAN, dt);
            assert!(on_road(state.pos), "left the road at {}", state.pos);
        }
        assert!(intersections >= 5, "only crossed {intersections} intersections");
    }

    #[test]
    fn traffic_never_drives_into_the_water() {
        use crate::city::layout::is_water;
        // Cars on every road, the southern one along the quay most of all.
        for (seed, (dir, road)) in [(Dir::East, 0), (Dir::West, 0), (Dir::South, 2), (Dir::South, 7), (Dir::North, 5), (Dir::West, 4)].into_iter().enumerate() {
            let mut rng = Rng::new(seed as u64 + 11);
            let start = lane_point(dir, road, 1.5 * BLOCK);
            let mut state = CarState::new(start, dir.vec().to_angle());
            let mut route = Route::new(dir, road, start);
            let dt = 1.0 / 60.0;
            for _ in 0..60 * 90 {
                route.update(state.pos, &mut rng);
                assert!(!is_water(route.target()), "route aims into the water at {}", route.target());
                state = drive(state, seek(&state, route.target(), 85.0), &CarSpec::CIVILIAN, dt);
                assert!(!is_water(state.pos), "drove into the water at {}", state.pos);
            }
        }
    }

    #[test]
    fn police_never_aim_into_the_water() {
        use crate::city::layout::{QUAY_EDGE, is_water};
        let swimmer = Vec2::new(600.0, QUAY_EDGE - 40.0);
        for from in [Vec2::new(600.0, 0.0), Vec2::new(620.0, -20.0), Vec2::new(900.0, 3.0 * BLOCK)] {
            assert!(!is_water(police_target(from, swimmer)), "from {from}");
        }
        // Ramming a car heading off the quay, or boxing in one sitting at the edge.
        let me = CarState::new(Vec2::new(600.0, 10.0), 0.0);
        let mut player = CarState::new(Vec2::new(620.0, QUAY_EDGE + 4.0), -std::f32::consts::FRAC_PI_2);
        player.vel = Vec2::new(0.0, -200.0);
        assert!(!is_water(police_goal(0, &me, &player).0));
        player.vel = Vec2::ZERO;
        for role in 0..4 {
            assert!(!is_water(police_goal(role, &me, &player).0), "role {role}");
        }
    }

    #[test]
    fn people_on_foot_walk_onto_the_quay_but_never_into_the_water() {
        use crate::city::layout::{QUAY_EDGE, is_water, on_quay};
        let on_the_quay = Vec2::new(600.0, QUAY_EDGE + 12.0);
        assert!(on_quay(on_the_quay));
        // Close by, the goal is the player where they stand, not the road edge.
        assert_eq!(foot_target(Vec2::new(620.0, -10.0), on_the_quay), on_the_quay);
        // From blocks away, walking the route gets all the way there.
        for from in [Vec2::new(600.0, 0.0), Vec2::new(900.0, 3.0 * BLOCK), Vec2::new(2.0 * BLOCK + 60.0, 2.0 * BLOCK + 60.0)] {
            let mut p = from;
            for _ in 0..4000 {
                let goal = foot_target(p, on_the_quay);
                assert!(!is_water(goal), "from {from}: aims into the water at {goal}");
                p += (goal - p).clamp_length_max(1.0);
            }
            assert!(p.distance(on_the_quay) < 1.0, "from {from}: stopped at {p}");
        }
        // A swimmer: the goal is the dry quay above them.
        let swimmer = Vec2::new(600.0, QUAY_EDGE - 40.0);
        for from in [Vec2::new(600.0, 0.0), Vec2::new(620.0, -20.0), Vec2::new(900.0, 3.0 * BLOCK)] {
            let goal = foot_target(from, swimmer);
            assert!(!is_water(goal) && goal.y >= QUAY_EDGE + 3.0, "from {from}: {goal}");
        }
        assert!(on_quay(foot_target(Vec2::new(620.0, -20.0), swimmer)), "on the quay by the swimmer");
        // Cars still stop at the road.
        assert_eq!(police_target(Vec2::new(620.0, -10.0), on_the_quay), Vec2::new(600.0, -ROAD_HALF / 2.0));
    }

    #[test]
    fn a_car_pushing_against_a_wall_backs_off_then_drives_on() {
        let dt = 1.0 / 30.0;
        let ahead = CarInput { throttle: 1.0, steer: 0.4, handbrake: false };
        let mut unstick = Unstick::default();
        // Moving: left alone.
        for _ in 0..90 {
            assert_eq!(unstick.drive(ahead, 120.0, dt), ahead);
        }
        // Pushing without moving: left alone for a second, then it reverses, steering the other way.
        let inputs: Vec<CarInput> = (0..90).map(|_| unstick.drive(ahead, 1.0, dt)).collect();
        assert!(inputs[..28].iter().all(|i| *i == ahead), "waits a second");
        let back = inputs.iter().position(|i| i.throttle < 0.0).expect("backs off");
        assert!((29..=32).contains(&back), "after {back} frames");
        assert!(inputs[back].steer < 0.0, "other way");
        let reversing = inputs[back..].iter().take_while(|i| i.throttle < 0.0).count();
        assert!((22..=26).contains(&reversing), "for {reversing} frames");
        assert_eq!(inputs[back + reversing], ahead, "then drives on");
        // Braking to a stop on purpose is not being stuck.
        let mut stopping = Unstick::default();
        let brake = CarInput { throttle: 0.0, steer: 0.0, handbrake: false };
        assert!((0..90).all(|_| stopping.drive(brake, 0.0, dt) == brake));
    }

    #[test]
    fn searching_cruisers_wander_the_roads_around_the_spot() {
        let mut rng = Rng::new(3);
        let corner = GRID as f32 * BLOCK;
        for around in [Vec2::new(2.5 * BLOCK, 3.0 * BLOCK + 8.0), Vec2::new(4.0 * BLOCK - 20.0, 5.0 * BLOCK), Vec2::ZERO, Vec2::splat(corner)] {
            let spots: Vec<Vec2> = (0..40).map(|_| search_spot(around, &mut rng)).collect();
            for spot in &spots {
                assert!(on_road(*spot), "{spot} off the road");
                assert!(spot.distance(around) <= 1.75 * BLOCK, "{spot} too far from {around}");
                assert!((0.0..=corner).contains(&spot.x) && (0.0..=corner).contains(&spot.y), "{spot} outside the city");
            }
            let mut apart: Vec<Vec2> = Vec::new();
            for spot in spots {
                if apart.iter().all(|a| a.distance(spot) > 30.0) {
                    apart.push(spot);
                }
            }
            assert!(apart.len() >= 6, "only {} places around {around}", apart.len());
        }
    }

    #[test]
    fn police_route_along_roads_towards_the_goal() {
        let pos = Vec2::new(2.0 * BLOCK, 2.0 * BLOCK);
        let goal = Vec2::new(2.0 * BLOCK, 6.0 * BLOCK + 40.0);
        let target = police_target(pos, goal);
        assert_eq!(target, Vec2::new(2.0 * BLOCK, 3.0 * BLOCK));
        let close = Vec2::new(2.0 * BLOCK, 2.0 * BLOCK + 60.0);
        assert_eq!(police_target(pos, close), close);
    }

    #[test]
    fn a_moving_player_is_rammed_where_they_are_heading() {
        let mut player = CarState::new(Vec2::new(500.0, 500.0), 0.0);
        player.vel = Vec2::new(120.0, 0.0);
        let me = CarState::new(Vec2::new(500.0, 400.0), 0.0);
        let (goal, cruise) = police_goal(0, &me, &player);
        assert!(goal.x > player.pos.x, "leads the target");
        assert_eq!(cruise, 260.0);
        // Right behind, there is nothing to lead.
        let close = CarState::new(player.pos, 0.0);
        assert_eq!(police_goal(1, &close, &player).0, player.pos);
    }

    #[test]
    fn a_stopped_player_is_boxed_in_front_back_and_sides() {
        let player = CarState::new(Vec2::new(500.0, 500.0), 0.0);
        let me = CarState::new(Vec2::new(300.0, 300.0), 0.0);
        let spots: Vec<Vec2> = (0..4).map(|role| police_goal(role, &me, &player).0 - player.pos).collect();
        assert!(spots[0].x > 20.0 && spots[0].y.abs() < 1e-3, "front {:?}", spots[0]);
        assert!(spots[1].x < -20.0 && spots[1].y.abs() < 1e-3, "back {:?}", spots[1]);
        assert!(spots[2].y * spots[3].y < 0.0, "both sides");
        // Fast when far, stopped on the spot.
        assert!(police_goal(0, &me, &player).1 > 100.0);
        let there = CarState::new(player.pos + Vec2::new(BOX_GAP, 0.0), 0.0);
        assert_eq!(police_goal(0, &there, &player).1, 0.0);
    }
}
