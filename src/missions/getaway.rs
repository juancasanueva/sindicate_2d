//! Timed getaway: wait at a pickup for a few seconds, then the alarm goes and
//! the heat jumps to four stars and a half (roadblocks, the helicopter). Lose
//! it all before the clock runs out, then go back. A "hot" getaway (the
//! finale's last stage) starts with the alarm.

use bevy::prelude::*;

use super::{HOME_REACH, Mission, Outcome, Stage, StageArt, StageKind, sidewalk_spot, spawn_ground_marker};
use crate::crime::Heat;
use crate::game::{GameRng, dt};
use crate::hud::{JobHud, Meter, Objective, Toast};
use crate::jobs::Waypoint;
use crate::player::Player;
use crate::stacking::render::WorldPos;

/// Seconds to wait at the pickup.
pub const WAIT: f32 = 4.0;
/// How close to the pickup counts as there.
pub const PICKUP_REACH: f32 = 26.0;
/// Seconds to lose the heat once the alarm goes.
pub const LIMIT: f32 = 120.0;
/// The heat the alarm brings: over four stars, so roadblocks and the helicopter come.
pub const ALARM_HEAT: f32 = 4.5;
pub const TOO_SLOW: &str = "Out of time. They've got your face on every screen.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    GoTo,
    /// At the pickup; seconds left.
    Wait(f32),
    /// The alarm went; seconds left to lose the heat.
    Lose(f32),
    Return,
}

#[derive(Debug)]
pub struct Getaway {
    pub phase: Phase,
    pub pickup: Vec2,
    home: Option<Vec2>,
    /// Whether the alarm has raised the heat yet.
    alarmed: bool,
}

impl Getaway {
    pub fn new(pickup: Vec2, home: Option<Vec2>) -> Self {
        Self { phase: Phase::GoTo, pickup, home, alarmed: false }
    }

    /// Starts with the alarm going.
    pub fn hot(home: Option<Vec2>) -> Self {
        Self { phase: Phase::Lose(LIMIT), pickup: Vec2::ZERO, home, alarmed: false }
    }

    /// True once, when the alarm should raise the heat.
    pub fn take_alarm(&mut self) -> bool {
        let due = matches!(self.phase, Phase::Lose(_)) && !self.alarmed;
        self.alarmed |= due;
        due
    }

    pub fn step(&mut self, player: Vec2, heat: f32, dt: f32) -> Outcome {
        let at_pickup = player.distance(self.pickup) < PICKUP_REACH;
        match self.phase {
            Phase::GoTo if at_pickup => self.phase = Phase::Wait(WAIT),
            Phase::GoTo => {}
            Phase::Wait(_) if !at_pickup => self.phase = Phase::GoTo,
            Phase::Wait(left) => self.phase = if left - dt <= 0.0 { Phase::Lose(LIMIT) } else { Phase::Wait(left - dt) },
            Phase::Lose(_) if self.alarmed && heat <= 0.0 => match self.home {
                Some(_) => self.phase = Phase::Return,
                None => return Outcome::Done,
            },
            Phase::Lose(left) => {
                if left - dt <= 0.0 {
                    return Outcome::Failed(TOO_SLOW);
                }
                self.phase = Phase::Lose(left - dt);
            }
            Phase::Return => {
                if self.home.is_some_and(|h| h.distance(player) < HOME_REACH) {
                    return Outcome::Done;
                }
            }
        }
        Outcome::Running
    }

    pub fn objective(&self, who: &str) -> String {
        match self.phase {
            Phase::GoTo => "Get to the pickup and wait there.".into(),
            Phase::Wait(_) => "Wait for it...".into(),
            Phase::Lose(_) => "The alarm's up! Lose the heat before time runs out.".into(),
            Phase::Return => format!("Clean. Back to {who}."),
        }
    }

    pub fn meter(&self) -> Option<Meter> {
        match self.phase {
            Phase::Wait(left) => Some(Meter::Countdown { label: "WAIT", secs: left }),
            Phase::Lose(left) => Some(Meter::Countdown { label: "LOSE THE HEAT", secs: left }),
            _ => None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    mut commands: Commands,
    time: Res<Time>,
    (art, city): (Res<StageArt>, Res<crate::city::City>),
    mut rng: ResMut<GameRng>,
    mut mission: ResMut<Mission>,
    mut heat: ResMut<Heat>,
    (mut objective, mut waypoint, mut hud, mut toast): (ResMut<Objective>, ResMut<Waypoint>, ResMut<JobHud>, ResMut<Toast>),
    player: Single<&WorldPos, With<Player>>,
) {
    let Some(StageKind::Getaway { hot }) = mission.kind() else { return };
    if mission.ended() {
        return;
    }
    let home = mission.home();
    let who = mission.contact().map_or("your contact", |c| c.title());
    let Some(Stage::Getaway(getaway)) = &mut mission.current else {
        let stage = if hot {
            Getaway::hot(home)
        } else {
            let pickup = sidewalk_spot(city.plan(), &mut rng.0, player.0, 300.0..600.0);
            spawn_ground_marker(&mut commands, &art.ring, pickup);
            info!("getaway: pickup at {pickup:.0}");
            Getaway::new(pickup, home)
        };
        mission.current = Some(Stage::Getaway(stage));
        return;
    };
    let before = getaway.phase;
    let outcome = getaway.step(player.0, heat.level, dt(&time));
    if getaway.take_alarm() {
        heat.level = heat.level.max(ALARM_HEAT);
        toast.show("ALARM! Lose the heat!");
        info!("getaway: alarm, heat {:.1}", heat.level);
    }
    if matches!(before, Phase::Lose(_)) && getaway.phase == Phase::Return {
        toast.show("You lost them.");
        info!("getaway: heat lost with {:?} left", before);
    }
    objective.0 = getaway.objective(who);
    waypoint.0 = match getaway.phase {
        Phase::GoTo | Phase::Wait(_) => Some(getaway.pickup),
        Phase::Lose(_) => None,
        Phase::Return => home,
    };
    hud.meter = getaway.meter();
    mission.report(outcome);
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.1;

    #[test]
    fn waiting_needs_staying_at_the_pickup_then_the_alarm_goes_once() {
        let pickup = Vec2::new(100.0, 0.0);
        let mut g = Getaway::new(pickup, None);
        g.step(Vec2::ZERO, 0.0, DT);
        assert_eq!(g.phase, Phase::GoTo);
        g.step(pickup, 0.0, DT);
        assert_eq!(g.phase, Phase::Wait(WAIT));
        g.step(pickup, 0.0, 1.0);
        g.step(Vec2::ZERO, 0.0, DT);
        assert_eq!(g.phase, Phase::GoTo, "walking off starts the wait over");
        g.step(pickup, 0.0, DT);
        assert!(!g.take_alarm());
        let mut waited = 0.0;
        while matches!(g.phase, Phase::Wait(_)) {
            g.step(pickup, 0.0, DT);
            waited += DT;
        }
        assert!((waited - WAIT).abs() < DT * 1.5, "waited {waited}");
        assert_eq!(g.phase, Phase::Lose(LIMIT));
        // No heat yet, but the alarm hasn't raised it: that's not losing it.
        g.step(pickup, 0.0, DT);
        assert!(matches!(g.phase, Phase::Lose(_)));
        assert!(g.take_alarm() && !g.take_alarm(), "the alarm goes once");
    }

    #[test]
    fn losing_the_heat_in_time_goes_home_and_the_clock_fails_it() {
        let home = Vec2::new(-200.0, 0.0);
        let mut g = Getaway::hot(Some(home));
        assert!(g.take_alarm());
        assert_eq!(g.step(Vec2::ZERO, ALARM_HEAT, 30.0), Outcome::Running);
        assert_eq!(g.phase, Phase::Lose(LIMIT - 30.0));
        assert_eq!(g.step(Vec2::ZERO, 0.0, DT), Outcome::Running);
        assert_eq!(g.phase, Phase::Return);
        assert_eq!(g.step(home, 0.0, DT), Outcome::Done);

        let mut late = Getaway::hot(None);
        late.take_alarm();
        assert_eq!(late.step(Vec2::ZERO, 2.0, LIMIT - 1.0), Outcome::Running);
        assert_eq!(late.step(Vec2::ZERO, 2.0, 1.0), Outcome::Failed(TOO_SLOW));
        let mut stage = Getaway::hot(None);
        stage.take_alarm();
        assert_eq!(stage.step(Vec2::ZERO, 0.0, DT), Outcome::Done, "a finale stage ends without going home");
    }

    #[test]
    fn the_meter_counts_down_while_waiting_and_losing() {
        let mut g = Getaway::hot(None);
        assert_eq!(g.meter(), Some(Meter::Countdown { label: "LOSE THE HEAT", secs: LIMIT }));
        g.phase = Phase::GoTo;
        assert_eq!(g.meter(), None);
    }
}
