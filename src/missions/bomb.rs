//! Speed bomb: a rigged car waits at the curb. Once driven over the arming
//! speed it must stay over a lower line all the way to a drop far across
//! town; under the line for more than a second and it blows. At the drop it
//! is disarmed: get out and the job is done.

use bevy::prelude::*;

use super::{HOME_REACH, JobThing, Mission, Outcome, Stage, StageArt, StageKind, lane_spot, spawn_ground_marker};
use crate::game::{GameRng, dt};
use crate::hud::minimap::MapMarker;
use crate::hud::{JobHud, Meter, Objective, Toast};
use crate::jobs::Waypoint;
use crate::player::Player;
use crate::stacking::render::{DynamicStack, WorldPos};
use crate::vehicle::damage::{Blasts, Wrecked, blow_up};
use crate::vehicle::{BeamImage, Car, CarArt, CarKind, spawn_car};

/// The bomb arms over this speed (90 km/h).
pub const ARM_SPEED: f32 = 125.0;
/// Once armed, the car must stay over this (72 km/h).
pub const MIN_SPEED: f32 = 100.0;
/// Seconds under the line before it goes off.
pub const GRACE: f32 = 1.0;
/// How close to the drop counts as there.
pub const DROP_REACH: f32 = 45.0;
/// The drop is at least this far from where the car waits.
pub const MIN_TRIP: f32 = 900.0;
pub const BLOWN: &str = "Too slow. The bomb went off.";
pub const WRECKED: &str = "The rigged car is wrecked.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Walk up and get in.
    GoTo,
    /// In the car, not yet over the arming speed.
    Arm,
    /// Armed; seconds spent under the line so far.
    Run { under: f32 },
    /// At the drop, disarmed: get out.
    Park,
    Return,
}

/// What the bomb sees of its car this frame.
#[derive(Clone, Copy, Debug)]
pub struct BombView {
    pub pos: Vec2,
    pub speed: f32,
    pub health: f32,
    /// The player is driving it.
    pub driven: bool,
}

#[derive(Debug)]
pub struct Bomb {
    pub phase: Phase,
    pub drop: Vec2,
    home: Option<Vec2>,
}

impl Bomb {
    pub fn new(drop: Vec2, home: Option<Vec2>) -> Self {
        Self { phase: Phase::GoTo, drop, home }
    }

    /// `car` is `None` once the car is gone.
    pub fn step(&mut self, player: Vec2, car: Option<BombView>, dt: f32) -> Outcome {
        if self.phase == Phase::Return {
            return if self.home.is_some_and(|h| h.distance(player) < HOME_REACH) { Outcome::Done } else { Outcome::Running };
        }
        let Some(car) = car.filter(|c| c.health > 0.0) else { return Outcome::Failed(WRECKED) };
        match self.phase {
            Phase::GoTo if car.driven => self.phase = Phase::Arm,
            Phase::Arm if !car.driven => self.phase = Phase::GoTo,
            Phase::Arm if car.speed > ARM_SPEED => self.phase = Phase::Run { under: 0.0 },
            Phase::Run { .. } if car.pos.distance(self.drop) < DROP_REACH => self.phase = Phase::Park,
            Phase::Run { under } if car.speed < MIN_SPEED => {
                if under + dt > GRACE {
                    return Outcome::Failed(BLOWN);
                }
                self.phase = Phase::Run { under: under + dt };
            }
            Phase::Run { .. } => self.phase = Phase::Run { under: 0.0 },
            Phase::Park if !car.driven => match self.home {
                Some(_) => self.phase = Phase::Return,
                None => return Outcome::Done,
            },
            _ => {}
        }
        Outcome::Running
    }

    pub fn objective(&self, who: &str) -> String {
        match self.phase {
            Phase::GoTo => "Get in the rigged car.".into(),
            Phase::Arm => "Floor it: the bomb arms at 90 km/h.".into(),
            Phase::Run { .. } => "Armed! Stay over 72 km/h all the way to the drop.".into(),
            Phase::Park => "Disarmed. Get out and walk away.".into(),
            Phase::Return => format!("Back to {who}."),
        }
    }

    pub fn meter(&self, speed: f32) -> Option<Meter> {
        match self.phase {
            Phase::Arm => Some(Meter::Speed { speed, min: ARM_SPEED, armed: false }),
            Phase::Run { .. } => Some(Meter::Speed { speed, min: MIN_SPEED, armed: true }),
            _ => None,
        }
    }
}

/// The rigged car.
#[derive(Component)]
pub struct BombCar;

type RiggedCar<'a> = (Entity, &'a mut Car, &'a mut DynamicStack);

/// The red light blinking on the rigged car.
#[derive(Component)]
pub struct BombLight;

#[allow(clippy::too_many_arguments)]
pub fn run(
    mut commands: Commands,
    time: Res<Time>,
    mut images: ResMut<Assets<Image>>,
    (car_art, beam, art): (Res<CarArt>, Res<BeamImage>, Res<StageArt>),
    mut rng: ResMut<GameRng>,
    mut mission: ResMut<Mission>,
    (mut objective, mut waypoint, mut hud, mut toast): (ResMut<Objective>, ResMut<Waypoint>, ResMut<JobHud>, ResMut<Toast>),
    player: Single<(&Player, &WorldPos)>,
    mut cars: Query<RiggedCar, (With<BombCar>, Without<Wrecked>)>,
    mut blasts: Blasts,
) {
    if mission.kind() != Some(StageKind::Bomb) || mission.ended() {
        return;
    }
    let (driver, at) = player.into_inner();
    let home = mission.home();
    let who = mission.contact().map_or("your contact", |c| c.title());
    let Some(Stage::Bomb(bomb)) = &mut mission.current else {
        let (pos, dir, _) = lane_spot(&mut rng.0, at.0, 160.0..300.0);
        let car = spawn_car(&mut commands, &mut images, &car_art, &beam.0, CarKind::Civilian, 0, pos, dir.vec().to_angle());
        commands
            .entity(car)
            .insert((BombCar, JobThing, MapMarker { color: [255, 60, 60, 255], size: 2, rim: true }, Name::new("rigged car")))
            .with_child((Sprite::from_image(art.red.clone()), Transform::from_xyz(0.0, 10.0, 0.2), BombLight));
        let drop = (0..40)
            .map(|_| lane_spot(&mut rng.0, pos, MIN_TRIP..MIN_TRIP + 600.0).0)
            .find(|d| d.distance(pos) >= MIN_TRIP)
            .unwrap_or(Vec2::splat(crate::city::layout::city_size()) - pos);
        spawn_ground_marker(&mut commands, &art.ring, drop);
        info!("bomb: rigged car at {pos:.0}, drop at {drop:.0} ({:.0} away)", drop.distance(pos));
        mission.current = Some(Stage::Bomb(Bomb::new(drop, home)));
        return;
    };
    let mut car = cars.iter_mut().next();
    let view = car.as_ref().map(|(entity, car, _)| BombView {
        pos: car.state.pos,
        speed: car.state.vel.length(),
        health: car.health,
        driven: driver.driving == Some(*entity),
    });
    let before = bomb.phase;
    let outcome = bomb.step(at.0, view, dt(&time));
    if outcome == Outcome::Failed(BLOWN)
        && let Some((entity, car, stack)) = car.as_mut()
    {
        car.health = 0.0;
        blow_up(&mut commands, &mut rng.0, *entity, car, stack, &mut blasts);
        info!("bomb: blew up at {:.0}, {:.0} from the drop", car.state.pos, car.state.pos.distance(bomb.drop));
    }
    match (before, bomb.phase) {
        (Phase::Arm, Phase::Run { .. }) => {
            toast.show("ARMED. Don't slow down!");
            info!("bomb: armed at {:.0} km/h", crate::hud::kmh(view.map_or(0.0, |v| v.speed)));
        }
        (Phase::Run { .. }, Phase::Park) => {
            toast.show("Disarmed. Get out.");
            info!("bomb: at the drop, disarmed");
        }
        (Phase::Park, Phase::Return) => info!("bomb: parked and left"),
        _ => {}
    }
    objective.0 = bomb.objective(who);
    waypoint.0 = match bomb.phase {
        Phase::GoTo => view.map(|v| v.pos),
        Phase::Arm | Phase::Run { .. } | Phase::Park => Some(bomb.drop),
        Phase::Return => home,
    };
    hud.meter = bomb.meter(view.map_or(0.0, |v| v.speed));
    mission.report(outcome);
}

/// The red light on the rigged car blinks faster once armed; gone with the job.
pub fn blink(
    time: Res<Time>,
    mission: Res<Mission>,
    mut lights: Query<(&ChildOf, &mut Visibility), With<BombLight>>,
    bombs: Query<(), With<BombCar>>,
) {
    let armed = matches!(&mission.current, Some(Stage::Bomb(b)) if matches!(b.phase, Phase::Run { .. }));
    let rate = if armed { 8.0 } else { 2.0 };
    let on = ((time.elapsed_secs() * rate) as u32).is_multiple_of(2);
    for (parent, mut visibility) in &mut lights {
        let lit = on && bombs.contains(parent.parent());
        *visibility = if lit { Visibility::Inherited } else { Visibility::Hidden };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.1;

    fn car(speed: f32, driven: bool) -> Option<BombView> {
        Some(BombView { pos: Vec2::ZERO, speed, health: 100.0, driven })
    }

    fn armed() -> Bomb {
        let mut bomb = Bomb::new(Vec2::new(1000.0, 0.0), None);
        bomb.step(Vec2::ZERO, car(0.0, true), DT);
        bomb.step(Vec2::ZERO, car(ARM_SPEED + 1.0, true), DT);
        assert_eq!(bomb.phase, Phase::Run { under: 0.0 });
        bomb
    }

    #[test]
    fn it_arms_only_over_the_arming_speed_with_you_in_it() {
        let mut bomb = Bomb::new(Vec2::new(1000.0, 0.0), None);
        bomb.step(Vec2::ZERO, car(200.0, false), DT);
        assert_eq!(bomb.phase, Phase::GoTo);
        bomb.step(Vec2::ZERO, car(0.0, true), DT);
        assert_eq!(bomb.phase, Phase::Arm);
        // Slow before arming is fine.
        for _ in 0..50 {
            assert_eq!(bomb.step(Vec2::ZERO, car(MIN_SPEED - 30.0, true), DT), Outcome::Running);
        }
        bomb.step(Vec2::ZERO, car(ARM_SPEED, true), DT);
        assert_eq!(bomb.phase, Phase::Arm, "at the line, not over it");
        bomb.step(Vec2::ZERO, car(ARM_SPEED + 1.0, true), DT);
        assert!(matches!(bomb.phase, Phase::Run { .. }));
    }

    #[test]
    fn under_the_line_for_more_than_the_grace_blows_it() {
        let mut bomb = armed();
        for _ in 0..9 {
            assert_eq!(bomb.step(Vec2::ZERO, car(MIN_SPEED - 1.0, true), DT), Outcome::Running);
        }
        // Back over the line: the grace starts over.
        bomb.step(Vec2::ZERO, car(MIN_SPEED + 1.0, true), DT);
        assert_eq!(bomb.phase, Phase::Run { under: 0.0 });
        let mut outcome = Outcome::Running;
        let mut ticks = 0;
        while outcome == Outcome::Running {
            outcome = bomb.step(Vec2::ZERO, car(MIN_SPEED - 1.0, false), DT);
            ticks += 1;
            assert!(ticks < 20);
        }
        assert_eq!(outcome, Outcome::Failed(BLOWN));
        assert!((ticks as f32 * DT - GRACE).abs() <= DT + 1e-4, "{ticks} ticks");
    }

    #[test]
    fn at_the_drop_it_is_disarmed_and_getting_out_ends_it() {
        let mut bomb = armed();
        let at_drop = Some(BombView { pos: bomb.drop + Vec2::Y * (DROP_REACH - 1.0), speed: MIN_SPEED + 5.0, health: 100.0, driven: true });
        bomb.step(Vec2::ZERO, at_drop, DT);
        assert_eq!(bomb.phase, Phase::Park);
        let stopped = at_drop.map(|v| BombView { speed: 0.0, ..v });
        for _ in 0..30 {
            assert_eq!(bomb.step(Vec2::ZERO, stopped, DT), Outcome::Running, "slow is fine once disarmed");
        }
        assert_eq!(bomb.step(Vec2::ZERO, stopped.map(|v| BombView { driven: false, ..v }), DT), Outcome::Done);
    }

    #[test]
    fn a_wrecked_or_missing_car_fails_and_a_home_means_going_back() {
        let mut bomb = armed();
        let dead = Some(BombView { pos: Vec2::ZERO, speed: 150.0, health: 0.0, driven: true });
        assert_eq!(bomb.step(Vec2::ZERO, dead, DT), Outcome::Failed(WRECKED));
        assert_eq!(Bomb::new(Vec2::ZERO, None).step(Vec2::ZERO, None, DT), Outcome::Failed(WRECKED));
        let home = Vec2::new(0.0, -500.0);
        let mut bomb = Bomb::new(Vec2::ZERO, Some(home));
        bomb.phase = Phase::Park;
        bomb.step(Vec2::ZERO, car(0.0, false), DT);
        assert_eq!(bomb.phase, Phase::Return);
        assert_eq!(bomb.step(home, None, DT), Outcome::Done, "the car doesn't matter any more");
    }

    #[test]
    fn the_meter_shows_the_arming_speed_then_the_line() {
        let mut bomb = Bomb::new(Vec2::ZERO, None);
        assert_eq!(bomb.meter(50.0), None);
        bomb.phase = Phase::Arm;
        assert_eq!(bomb.meter(50.0), Some(Meter::Speed { speed: 50.0, min: ARM_SPEED, armed: false }));
        bomb.phase = Phase::Run { under: 0.0 };
        assert_eq!(bomb.meter(50.0), Some(Meter::Speed { speed: 50.0, min: MIN_SPEED, armed: true }));
    }
}
