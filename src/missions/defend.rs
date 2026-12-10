//! Defend a spot: hold a corner while three waves of Glass Saints arrive by
//! car, get out and shoot (they fight like police officers on foot, but only
//! at the player). Stay until every wave is down; away from the corner too
//! long and the job fails.

use bevy::prelude::*;

use super::{HOME_REACH, JobThing, Mission, Outcome, Stage, StageArt, StageKind, sidewalk_spot, spawn_ground_marker};
use crate::combat::Knocked;
use crate::combat::police::{Officer, Rival};
use crate::game::{GameRng, dt};
use crate::hud::minimap::MapMarker;
use crate::hud::{JobHud, Meter, Objective, Toast};
use crate::jobs::Waypoint;
use crate::player::{Gait, PersonArt, Player, climb_out_spot};
use crate::stacking::render::{WorldPos, dynamic_stack};
use crate::vehicle::ai::seek;
use crate::city::island::IslandPlan;
use crate::city::layout::{Dir, lane_point, nearest_line};
use crate::city::{City, FootWalls};
use crate::vehicle::physics::{CarInput, circle_vs_rect};
use crate::vehicle::{BeamImage, Car, CarArt, CarKind, PlayerDriven, spawn_car};

/// Gang members in each wave (one car each).
pub const WAVES: [usize; 3] = [2, 3, 4];
/// How close to the corner starts the fight.
pub const ARRIVE: f32 = 40.0;
/// How far from the corner still counts as holding it.
pub const AREA: f32 = 130.0;
/// Seconds away from the corner before it is lost.
pub const LEAVE_LIMIT: f32 = 6.0;
pub const FIRST_WAVE: f32 = 3.0;
pub const WAVE_GAP: f32 = 4.0;
/// One pistol shot puts a gang member down.
pub const RIVAL_HP: f32 = 34.0;
pub const LEFT: &str = "You left the corner. The Saints have it now.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wave {
    /// Seconds until it is sent.
    Coming(f32),
    /// Time to send it (`take_wave`).
    Due,
    /// On its way or fighting.
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    GoTo,
    Hold { wave: usize, state: Wave },
    Return,
}

impl Phase {
    /// The phase without its timer, for logs.
    pub fn label(self) -> String {
        match self {
            Phase::Hold { wave, state } => {
                let state = match state {
                    Wave::Coming(_) => "coming",
                    Wave::Due => "due",
                    Wave::Out => "out",
                };
                format!("wave {} {state}", wave + 1)
            }
            p => format!("{p:?}"),
        }
    }
}

/// Where a crew of `crew` gets out of a car at `car` facing `forward`: by the
/// doors first, then around the car; never inside a wall, in the water, or on
/// top of each other. A car out in the water lets the rest of its crew out
/// where a swimmer would climb out, side by side along the quay (whichever
/// way it runs).
pub fn crew_spots(plan: &IslandPlan, car: Vec2, forward: Vec2, crew: usize, walls: &FootWalls) -> Vec<Vec2> {
    let side = forward.perp();
    let doors = [side * 13.0, -side * 13.0, -forward * 17.0, forward * 17.0, side * 13.0 - forward * 12.0, -side * 13.0 - forward * 12.0];
    let around = (0..16).map(|i| car + Vec2::from_angle(i as f32 * std::f32::consts::TAU / 16.0) * 20.0);
    let in_water = plan.is_water(car);
    let ashore = if in_water { climb_out_spot(plan, &walls.0, car) } else { car };
    let along_quay = (0..48).map(|i| {
        let k = 9.0 * ((i / 2 + 1) / 2) as f32 * if (i / 2) % 2 == 0 { 1.0 } else { -1.0 };
        ashore + if i % 2 == 0 { Vec2::X } else { Vec2::Y } * k
    });
    let fallback = in_water.then_some(along_quay).into_iter().flatten();
    let mut spots: Vec<Vec2> = Vec::new();
    for p in doors.into_iter().map(|offset| car + offset).chain(around).chain(fallback) {
        if spots.len() == crew {
            break;
        }
        let clear = !plan.is_water(p) && walls.0.around(p, 4.0).iter().all(|w| circle_vs_rect(p, 4.0, *w).is_none());
        if clear && spots.iter().all(|s| s.distance(p) > 8.0) {
            spots.push(p);
        }
    }
    spots
}

#[derive(Debug)]
pub struct Defend {
    pub phase: Phase,
    pub spot: Vec2,
    home: Option<Vec2>,
    /// Seconds spent away from the corner.
    pub away: f32,
}

impl Defend {
    pub fn new(spot: Vec2, home: Option<Vec2>) -> Self {
        Self { phase: Phase::GoTo, spot, home, away: 0.0 }
    }

    /// `arriving`: a gang car is still on its way; `standing`: gang members
    /// still on their feet.
    pub fn step(&mut self, player: Vec2, arriving: bool, standing: usize, dt: f32) -> Outcome {
        let distance = player.distance(self.spot);
        match self.phase {
            Phase::GoTo => {
                if distance < ARRIVE {
                    self.phase = Phase::Hold { wave: 0, state: Wave::Coming(FIRST_WAVE) };
                }
            }
            Phase::Hold { wave, state } => {
                if distance > AREA {
                    self.away += dt;
                    if self.away > LEAVE_LIMIT {
                        return Outcome::Failed(LEFT);
                    }
                } else {
                    self.away = 0.0;
                }
                match state {
                    Wave::Coming(left) => {
                        let state = if left - dt <= 0.0 { Wave::Due } else { Wave::Coming(left - dt) };
                        self.phase = Phase::Hold { wave, state };
                    }
                    Wave::Due => {}
                    Wave::Out if arriving || standing > 0 => {}
                    Wave::Out if wave + 1 < WAVES.len() => self.phase = Phase::Hold { wave: wave + 1, state: Wave::Coming(WAVE_GAP) },
                    Wave::Out => match self.home {
                        Some(_) => self.phase = Phase::Return,
                        None => return Outcome::Done,
                    },
                }
            }
            Phase::Return => {
                if self.home.is_some_and(|h| h.distance(player) < HOME_REACH) {
                    return Outcome::Done;
                }
            }
        }
        Outcome::Running
    }

    /// The size of the wave to send now, once.
    pub fn take_wave(&mut self) -> Option<usize> {
        let Phase::Hold { wave, state: Wave::Due } = self.phase else { return None };
        self.phase = Phase::Hold { wave, state: Wave::Out };
        Some(WAVES[wave])
    }

    pub fn objective(&self, who: &str, standing: usize) -> String {
        match self.phase {
            Phase::GoTo => "Get to the corner and hold it.".into(),
            Phase::Hold { wave, state: Wave::Out } if standing > 0 => {
                format!("Hold the corner! Wave {}/{}: {standing} still standing.", wave + 1, WAVES.len())
            }
            Phase::Hold { wave, .. } => format!("Hold the corner. Wave {}/{} is coming.", wave + 1, WAVES.len()),
            Phase::Return => format!("The corner's clear. Back to {who}."),
        }
    }

    pub fn meter(&self) -> Option<Meter> {
        match self.phase {
            Phase::Hold { .. } if self.away > 0.0 => Some(Meter::Countdown { label: "BACK TO THE CORNER", secs: LEAVE_LIMIT - self.away }),
            Phase::Hold { state: Wave::Coming(left), .. } => Some(Meter::Countdown { label: "NEXT WAVE", secs: left }),
            _ => None,
        }
    }
}

/// How far down the road a gang car starts.
const APPROACH: f32 = 280.0;

/// How a gang car comes for a corner on a block's south sidewalk: straight
/// along the road in front of it, from up to `APPROACH` up the road (from
/// the west if the road runs that far unbroken, else from the east, else
/// from as far as it does). Returns the start, its heading, and where it
/// pulls up (the lane right in front of the corner).
pub fn approach(plan: &IslandPlan, spot: Vec2) -> (Vec2, f32, Vec2) {
    let road = nearest_line(spot.y);
    let runs = |dir: Dir, from: f32| {
        let (a, b) = (from.min(spot.x), from.max(spot.x));
        let steps = ((b - a) / 8.0).ceil() as i32;
        (0..=steps).all(|k| plan.lane_road(dir, road, (a + k as f32 * 8.0).min(b)).is_some())
    };
    let mut reach = APPROACH;
    let (dir, from) = loop {
        if runs(Dir::East, spot.x - reach) {
            break (Dir::East, spot.x - reach);
        }
        if runs(Dir::West, spot.x + reach) || reach <= 40.0 {
            break (Dir::West, spot.x + reach);
        }
        reach -= 40.0;
    };
    (lane_point(dir, road, from), dir.vec().to_angle(), lane_point(dir, road, spot.x))
}

/// A gang car driving to the corner with its crew inside.
#[derive(Component)]
pub struct RivalDriver {
    goal: Vec2,
    crew: usize,
    /// Seconds left to get there before they get out wherever they are.
    ttl: f32,
    /// Seconds spent barely moving (blocked): they get out after a while.
    stuck: f32,
    stopping: bool,
}

/// Gang members still on their feet.
type Standing = (With<Rival>, With<Officer>, Without<Knocked>);

/// Drives straight down the road to the corner and pulls up by it.
pub fn drive_rivals(time: Res<Time>, mut cars: Query<(&mut Car, &mut RivalDriver), Without<PlayerDriven>>) {
    for (mut car, mut driver) in &mut cars {
        driver.ttl -= dt(&time);
        // Blocked (by traffic, or the player's car): they get out where they are.
        driver.stuck = if car.state.vel.length() < 8.0 { driver.stuck + dt(&time) } else { 0.0 };
        if car.state.pos.distance(driver.goal) < 40.0 || driver.ttl <= 0.0 || driver.stuck > 2.5 {
            driver.stopping = true;
        }
        car.input = if driver.stopping {
            CarInput { throttle: if car.state.forward_speed() > 2.0 { -1.0 } else { 0.0 }, steer: 0.0, handbrake: true }
        } else {
            seek(&car.state, driver.goal, 140.0)
        };
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    mut commands: Commands,
    time: Res<Time>,
    mut images: ResMut<Assets<Image>>,
    (car_art, beam, people, art): (Res<CarArt>, Res<BeamImage>, Res<PersonArt>, Res<StageArt>),
    (walls, city): (Res<FootWalls>, Res<City>),
    mut rng: ResMut<GameRng>,
    mut mission: ResMut<Mission>,
    (mut objective, mut waypoint, mut hud, mut toast): (ResMut<Objective>, ResMut<Waypoint>, ResMut<JobHud>, ResMut<Toast>),
    player: Single<&WorldPos, With<Player>>,
    cars: Query<(Entity, &Car, &RivalDriver)>,
    rivals: Query<(), Standing>,
) {
    if mission.kind() != Some(StageKind::Defend) || mission.ended() {
        return;
    }
    let home = mission.home();
    let who = mission.contact().map_or("your contact", |c| c.title());
    let Some(Stage::Defend(defend)) = &mut mission.current else {
        let spot = sidewalk_spot(city.plan(), &mut rng.0, player.0, 280.0..520.0);
        spawn_ground_marker(&mut commands, &art.spot, spot);
        info!("defend: the corner is at {spot:.0}");
        mission.current = Some(Stage::Defend(Defend::new(spot, home)));
        return;
    };

    // Cars that have pulled up let their crew out.
    for (entity, car, driver) in &cars {
        if !driver.stopping || car.state.vel.length() > 8.0 {
            continue;
        }
        commands.entity(entity).remove::<RivalDriver>();
        for pos in crew_spots(city.plan(), car.state.pos, car.state.forward(), driver.crew, &walls) {
            commands.spawn((
                dynamic_stack(&mut images, people.rivals.clone(), pos, (player.0 - pos).to_angle()),
                Gait::default(),
                Officer::new(RIVAL_HP, rng.0.range_f32(0.8, 1.8)),
                Rival,
                JobThing,
                MapMarker { color: [255, 70, 90, 255], size: 1, rim: false },
                Name::new("glass saint"),
            ));
        }
        info!("defend: {} Glass Saints out of their car at {:.0}", driver.crew, car.state.pos);
    }

    let standing = rivals.iter().count();
    let before = defend.phase;
    let outcome = defend.step(player.0, !cars.is_empty(), standing, dt(&time));
    if let Some(crew) = defend.take_wave() {
        let (pos, heading, goal) = approach(city.plan(), defend.spot);
        let car = spawn_car(&mut commands, &mut images, &car_art, &beam.0, CarKind::Civilian, 6, pos, heading);
        commands.entity(car).insert((
            RivalDriver { goal, crew, ttl: 12.0, stuck: 0.0, stopping: false },
            JobThing,
            MapMarker { color: [255, 70, 90, 255], size: 2, rim: true },
        ));
        if let Phase::Hold { wave, .. } = defend.phase {
            toast.show(format!("WAVE {}/{}", wave + 1, WAVES.len()));
            info!("defend: wave {} ({crew}) coming from {pos:.0}", wave + 1);
        }
    }
    if before.label() != defend.phase.label() {
        info!("defend: {}", defend.phase.label());
    }
    objective.0 = defend.objective(who, standing);
    waypoint.0 = match defend.phase {
        Phase::Return => home,
        _ => Some(defend.spot),
    };
    hud.meter = defend.meter();
    mission.report(outcome);
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.1;

    /// Ticks until the wave is due and sends it; returns its size.
    fn send(d: &mut Defend, at: Vec2) -> usize {
        for _ in 0..200 {
            d.step(at, false, 0, DT);
            if let Some(n) = d.take_wave() {
                return n;
            }
        }
        panic!("no wave came");
    }

    #[test]
    fn three_waves_then_back_home() {
        let spot = Vec2::new(100.0, 100.0);
        let home = Vec2::ZERO;
        let mut d = Defend::new(spot, Some(home));
        assert_eq!(d.step(Vec2::ZERO, false, 0, DT), Outcome::Running);
        assert_eq!(d.phase, Phase::GoTo, "nothing comes until you are there");
        let mut sizes = Vec::new();
        for wave in 0..WAVES.len() {
            sizes.push(send(&mut d, spot));
            assert_eq!(d.take_wave(), None, "sent once");
            // Arriving, then fighting: the wave isn't over.
            d.step(spot, true, 0, DT);
            d.step(spot, false, 2, DT);
            assert_eq!(d.phase, Phase::Hold { wave, state: Wave::Out });
            d.step(spot, false, 0, DT);
        }
        assert_eq!(sizes, WAVES);
        assert_eq!(d.phase, Phase::Return);
        assert_eq!(d.step(home, false, 0, DT), Outcome::Done);
    }

    #[test]
    fn leaving_the_corner_too_long_fails_and_coming_back_resets() {
        let spot = Vec2::ZERO;
        let mut d = Defend::new(spot, None);
        d.step(spot, false, 0, DT);
        let away = Vec2::new(AREA + 10.0, 0.0);
        d.step(away, false, 0, LEAVE_LIMIT - 1.0);
        assert!(matches!(d.meter(), Some(Meter::Countdown { label: "BACK TO THE CORNER", .. })));
        d.step(spot, false, 0, DT);
        assert_eq!(d.away, 0.0, "back in time");
        assert_eq!(d.step(away, false, 0, LEAVE_LIMIT - 1.0), Outcome::Running);
        assert_eq!(d.step(away, false, 0, 1.5), Outcome::Failed(LEFT));
    }

    #[test]
    fn gang_cars_come_straight_down_the_road_in_front_of_the_corner() {
        let island = crate::city::test_island();
        let plan = &island.plan;
        let mut rng = crate::util::rng::Rng::new(3);
        let mut full = 0;
        for from in [island.city.garage_drop, island.contacts.teo, island.contacts.marta, plan.islet.world().center()] {
            for _ in 0..40 {
                let spot = super::super::sidewalk_spot(plan, &mut rng, from, 100.0..900.0);
                let (start, heading, stop) = approach(plan, spot);
                assert!(plan.on_road(start) && plan.on_road(stop), "{spot}: {start} -> {stop}");
                assert!(stop.distance(spot) < 45.0, "pulls up by the corner");
                assert!(start.distance(stop) <= APPROACH + 1e-3 && (start.y - stop.y).abs() < 1e-3, "one straight road");
                // The whole way on the road, never over the water.
                for k in 0..=20 {
                    let p = start.lerp(stop, k as f32 / 20.0);
                    assert!(plan.on_road(p) && !plan.is_water(p), "{start} -> {stop} leaves the road at {p}");
                }
                assert!(Vec2::from_angle(heading).dot(stop - start) > 0.0, "heading for it");
                full += usize::from((start.distance(stop) - APPROACH).abs() < 1e-3);
            }
        }
        assert!(full > 100, "most come the whole way: {full}");
    }

    #[test]
    fn crews_get_out_clear_of_walls_and_each_other() {
        let car = crate::city::test_island().city.garage_drop;
        // A wall right along the car's left side.
        let walls = [Rect::new(car.x - 100.0, car.y + 8.0, car.x + 100.0, car.y + 200.0)];
        for crew in 1..=4 {
            let spots = crew_spots(&crate::city::test_island().plan, car, Vec2::X, crew, &FootWalls::new(walls.to_vec()));
            assert_eq!(spots.len(), crew);
            for (i, p) in spots.iter().enumerate() {
                assert!(circle_vs_rect(*p, 3.0, walls[0]).is_none(), "{p} in the wall");
                assert!(p.distance(car) < 25.0);
                assert!(spots[i + 1..].iter().all(|q| q.distance(*p) > 8.0));
            }
        }
    }

    #[test]
    fn no_crew_gets_out_into_the_water() {
        use crate::city::layout::Dir;
        let island = crate::city::test_island();
        let plan = &island.plan;
        let foot = FootWalls::new(island.foot_walls());
        for toward in Dir::ALL {
            let edge = plan.quay_edges(toward)[2];
            let out = toward.vec();
            let car = edge + out * 2.0;
            for forward in [out.perp(), -out.perp(), out] {
                let spots = crew_spots(plan, car, forward, 4, &foot);
                // Facing the water there is room for fewer than a full crew.
                assert!((1..=4).contains(&spots.len()), "car at {car} facing {forward}: {} out", spots.len());
                for p in spots {
                    assert!(!plan.is_water(p), "car at {car} facing {forward}: crew in the water at {p}");
                    assert!(foot.0.all().iter().all(|w| circle_vs_rect(p, 3.0, *w).is_none()), "{p} in a wall");
                }
            }
        }
    }

    #[test]
    fn a_crew_from_a_car_far_out_in_the_water_climbs_out_onto_the_quay() {
        use crate::city::layout::{Dir, LandmarkKind};
        let island = crate::city::test_island();
        let plan = &island.plan;
        let foot = FootWalls::new(island.foot_walls());
        let cranes = island.city.landmarks.iter().filter(|l| l.kind == LandmarkKind::Crane).map(|c| Vec2::new(c.rect.center().x, c.art_rect().min.y + 6.0));
        let shores = Dir::ALL.map(|d| plan.quay_edges(d)[3] + d.vec() * 70.0);
        for car in cranes.chain(shores) {
            assert!(plan.is_water(car), "{car}");
            for crew in 1..=4 {
                let spots = crew_spots(plan, car, Vec2::NEG_Y, crew, &foot);
                assert_eq!(spots.len(), crew, "car at {car}: {} of {crew} out", spots.len());
                for (i, p) in spots.iter().enumerate() {
                    assert!(!plan.is_water(*p), "car at {car}: crew in the water at {p}");
                    assert!(foot.0.all().iter().all(|w| circle_vs_rect(*p, 3.0, *w).is_none()), "car at {car}: {p} in a wall");
                    assert!(spots[i + 1..].iter().all(|q| q.distance(*p) > 8.0), "car at {car}: on top of each other");
                }
            }
        }
    }

    #[test]
    fn the_last_wave_down_ends_a_stage_without_a_home() {
        let mut d = Defend::new(Vec2::ZERO, None);
        d.phase = Phase::Hold { wave: WAVES.len() - 1, state: Wave::Out };
        assert_eq!(d.step(Vec2::ZERO, false, 1, DT), Outcome::Running);
        assert_eq!(d.step(Vec2::ZERO, false, 0, DT), Outcome::Done);
    }
}
