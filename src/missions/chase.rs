//! Chase and grab: a courier sits in his car until he sees you, then flees
//! through the city faster than traffic. Ram (or shoot) the car until it gives
//! up; he drops a bag. Take the bag, then bring it back.

use bevy::prelude::*;

use super::{HOME_REACH, JobThing, Mission, Outcome, Stage, StageArt, StageKind, lane_spot};
use crate::game::GameRng;
use crate::hud::minimap::MapMarker;
use crate::hud::{JobHud, Objective, Toast};
use crate::jobs::Waypoint;
use crate::city::island::IslandPlan;
use crate::city::{City, FootWalls};
use crate::player::{Player, climb_out_spot};
use crate::stacking::render::{WorldPos, static_sprite};
use crate::vehicle::ai::{Route, seek};
use crate::vehicle::damage::Wrecked;
use crate::vehicle::physics::CarInput;
use crate::vehicle::{BeamImage, Car, CarArt, CarKind, PlayerDriven, spawn_car};

/// Below this health the courier's car gives up.
pub const DISABLED_BELOW: f32 = 45.0;
/// He bolts when the player comes this close.
pub const SPOOK: f32 = 220.0;
/// Once fleeing, this far away he is gone.
pub const ESCAPE: f32 = 700.0;
/// How close the player must get to the bag to take it.
pub const GRAB_REACH: f32 = 14.0;
/// The courier's cruising speed; traffic drives at 85.
pub const COURIER_CRUISE: f32 = 150.0;
pub const ESCAPED: &str = "The courier got away.";
pub const GONE: &str = "The courier is gone.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Find him and run him down; `fleeing` once he has seen you.
    Hunt { fleeing: bool },
    /// His car is dead and the bag is on the street.
    Grab,
    /// Bag in hand, back to the contact.
    Return,
}

/// What the chase sees of the courier's car this frame.
#[derive(Clone, Copy, Debug)]
pub struct CourierView {
    pub pos: Vec2,
    pub health: f32,
    pub wrecked: bool,
}

#[derive(Debug)]
pub struct Chase {
    pub phase: Phase,
    home: Option<Vec2>,
}

impl Chase {
    pub fn new(home: Option<Vec2>) -> Self {
        Self { phase: Phase::Hunt { fleeing: false }, home }
    }

    /// `courier` is `None` once his car is gone; `bag` is where the bag lies.
    pub fn step(&mut self, player: Vec2, courier: Option<CourierView>, bag: Option<Vec2>) -> Outcome {
        match self.phase {
            Phase::Hunt { fleeing } => {
                let Some(courier) = courier else { return Outcome::Failed(GONE) };
                if courier.health < DISABLED_BELOW || courier.wrecked {
                    self.phase = Phase::Grab;
                    return Outcome::Running;
                }
                let distance = courier.pos.distance(player);
                if fleeing && distance > ESCAPE {
                    return Outcome::Failed(ESCAPED);
                }
                if distance < SPOOK {
                    self.phase = Phase::Hunt { fleeing: true };
                }
            }
            Phase::Grab => {
                if bag.is_some_and(|b| b.distance(player) < GRAB_REACH) {
                    match self.home {
                        Some(_) => self.phase = Phase::Return,
                        None => return Outcome::Done,
                    }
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

    pub fn objective(&self, who: &str) -> String {
        match self.phase {
            Phase::Hunt { fleeing: false } => "Find the courier's car. He bolts when he sees you.".into(),
            Phase::Hunt { fleeing: true } => "Ram the courier until his car gives up!".into(),
            Phase::Grab => "His car's dead. Grab the bag.".into(),
            Phase::Return => format!("Bring the bag to {who}."),
        }
    }
}

/// The courier's car and how he drives.
#[derive(Component)]
pub struct Courier {
    route: Route,
    fleeing: bool,
}

/// The bag he drops.
#[derive(Component)]
pub struct Bag;

type OnStreet = (With<Bag>, Without<Player>);

/// Where the bag falls next to the courier's car at `car` facing `forward`:
/// on the camera's side if that is open ground (so the car doesn't hide it),
/// else beside or behind the car; never inside a wall or in the water. A car
/// out in the water drops it where a swimmer climbs out onto the quay.
pub fn bag_spot(plan: &IslandPlan, car: Vec2, forward: Vec2, walls: &FootWalls) -> Vec2 {
    let toward_camera = crate::projection::from_camera(Vec2::NEG_Y).normalize();
    let side = forward.perp();
    [toward_camera * 16.0, side * 15.0, -side * 15.0, -forward * 18.0, forward * 18.0, -toward_camera * 16.0]
        .into_iter()
        .map(|offset| car + offset)
        .find(|p| crate::player::clear_of(&walls.0, *p, 5.0))
        .unwrap_or_else(|| if plan.is_water(car) { climb_out_spot(plan, &walls.0, car) } else { car })
}

/// Waits with the engine running; once spooked, races along the road grid.
pub fn drive_courier(city: Res<City>, mut rng: ResMut<GameRng>, mut cars: Query<(&mut Car, &mut Courier), Without<PlayerDriven>>) {
    for (mut car, mut courier) in &mut cars {
        if !courier.fleeing {
            car.input = CarInput { throttle: 0.0, steer: 0.0, handbrake: true };
            continue;
        }
        courier.route.update(city.plan(), car.state.pos, &mut rng.0);
        car.input = seek(&car.state, courier.route.target(), COURIER_CRUISE);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    (art, beam, stage_art): (Res<CarArt>, Res<BeamImage>, Res<StageArt>),
    mut rng: ResMut<GameRng>,
    mut mission: ResMut<Mission>,
    (mut objective, mut waypoint, mut hud, mut toast): (ResMut<Objective>, ResMut<Waypoint>, ResMut<JobHud>, ResMut<Toast>),
    player: Single<&WorldPos, With<Player>>,
    mut couriers: Query<(Entity, &mut Car, &mut Courier, Has<Wrecked>)>,
    bags: Query<(Entity, &WorldPos), OnStreet>,
    (walls, city): (Res<FootWalls>, Res<City>),
) {
    if mission.kind() != Some(StageKind::Chase) || mission.ended() {
        return;
    }
    let home = mission.home();
    let who = mission.contact().map_or("your contact", |c| c.title());
    let Some(Stage::Chase(chase)) = &mut mission.current else {
        // Parked on a lane a few blocks away, engine running.
        let (pos, dir, road) = lane_spot(city.plan(), &mut rng.0, player.0, 260.0..420.0);
        let car = spawn_car(&mut commands, &mut images, &art, &beam.0, CarKind::Civilian, 5, pos, dir.vec().to_angle());
        commands.entity(car).insert((
            Courier { route: Route::new(dir, road, pos), fleeing: false },
            JobThing,
            MapMarker { color: [255, 120, 60, 255], size: 2, rim: true },
            Name::new("courier"),
        ));
        info!("chase: courier parked at {pos:.0}");
        mission.current = Some(Stage::Chase(Chase::new(home)));
        return;
    };
    let mut courier = couriers.iter_mut().next();
    let view = courier.as_ref().map(|(_, car, _, wrecked)| CourierView { pos: car.state.pos, health: car.health, wrecked: *wrecked });
    let bag = bags.iter().next();
    let before = chase.phase;
    let outcome = chase.step(player.0, view, bag.map(|(_, p)| p.0));
    match (before, chase.phase) {
        (Phase::Hunt { fleeing: false }, Phase::Hunt { fleeing: true }) => {
            if let Some((_, _, c, _)) = courier.as_mut() {
                c.fleeing = true;
            }
            toast.show("He's seen you. Don't let him get away!");
            info!("chase: the courier bolts");
        }
        (Phase::Hunt { .. }, Phase::Grab) => {
            if let Some((entity, mut car, ..)) = courier {
                car.input = CarInput { throttle: 0.0, steer: 0.0, handbrake: true };
                commands.entity(entity).remove::<(Courier, MapMarker)>();
                let at = bag_spot(city.plan(), car.state.pos, car.state.forward(), &walls);
                commands
                    .spawn((static_sprite(&stage_art.bag, at), Bag, JobThing, MapMarker { color: [255, 220, 90, 255], size: 2, rim: true }))
                    .with_child((Sprite::from_image(stage_art.glow.clone()), Transform::from_xyz(0.0, 0.0, crate::projection::z::UNDER_OBJECTS)));
                info!("chase: courier disabled at {:.0} (health {:.0}); bag on the street", car.state.pos, car.health);
            }
            toast.show("He's done. Grab the bag!");
        }
        (Phase::Grab, after) if after == Phase::Return || outcome == Outcome::Done => {
            if let Some((entity, _)) = bag {
                commands.entity(entity).despawn();
            }
            toast.show("Got the bag.");
            info!("chase: bag taken");
        }
        _ => {}
    }
    objective.0 = chase.objective(who);
    waypoint.0 = match chase.phase {
        Phase::Hunt { .. } => view.map(|c| c.pos),
        Phase::Grab => bag.map(|(_, p)| p.0),
        Phase::Return => home,
    };
    hud.meter = None;
    mission.report(outcome);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_courier_car_the_player_drives_is_left_alone() {
        use crate::city::layout::Dir;
        use crate::vehicle::physics::{CarSpec, CarState};
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(GameRng(crate::util::rng::Rng::new(1)));
        world.insert_resource(crate::city::test_city());
        let pos = Vec2::new(10.0, 0.0);
        let input = CarInput { throttle: 1.0, steer: -0.3, handbrake: false };
        let car = Car { state: CarState::new(pos, 0.0), spec: CarSpec::CIVILIAN, input, health: 100.0, kind: CarKind::Civilian };
        let courier = Courier { route: Route::new(Dir::East, 0, pos), fleeing: false };
        let taken = world.spawn((car, courier, crate::vehicle::PlayerDriven)).id();
        world.run_system_once(drive_courier).unwrap();
        assert_eq!(world.entity(taken).get::<Car>().unwrap().input, input, "the player's steering wins");
    }

    fn courier(x: f32, health: f32) -> Option<CourierView> {
        Some(CourierView { pos: Vec2::new(x, 0.0), health, wrecked: false })
    }

    #[test]
    fn he_bolts_when_close_and_escapes_only_once_fleeing() {
        let mut chase = Chase::new(None);
        assert_eq!(chase.step(Vec2::ZERO, courier(ESCAPE + 100.0, 100.0), None), Outcome::Running, "parked far off: no escape");
        assert_eq!(chase.phase, Phase::Hunt { fleeing: false });
        chase.step(Vec2::ZERO, courier(SPOOK - 1.0, 100.0), None);
        assert_eq!(chase.phase, Phase::Hunt { fleeing: true });
        assert_eq!(chase.step(Vec2::ZERO, courier(ESCAPE - 1.0, 100.0), None), Outcome::Running);
        assert_eq!(chase.step(Vec2::ZERO, courier(ESCAPE + 1.0, 100.0), None), Outcome::Failed(ESCAPED));
        assert_eq!(Chase::new(None).step(Vec2::ZERO, None, None), Outcome::Failed(GONE));
    }

    #[test]
    fn a_disabled_car_drops_the_bag_and_taking_it_ends_the_stage() {
        let mut chase = Chase::new(None);
        chase.step(Vec2::ZERO, courier(100.0, DISABLED_BELOW), None);
        assert_eq!(chase.phase, Phase::Hunt { fleeing: true }, "at the line it still runs");
        chase.step(Vec2::ZERO, courier(100.0, DISABLED_BELOW - 0.5), None);
        assert_eq!(chase.phase, Phase::Grab);
        let bag = Vec2::new(100.0, 14.0);
        assert_eq!(chase.step(Vec2::ZERO, None, None), Outcome::Running, "no bag yet, and the car may go");
        assert_eq!(chase.step(Vec2::ZERO, None, Some(bag)), Outcome::Running, "too far to take");
        assert_eq!(chase.step(bag + Vec2::X * (GRAB_REACH - 1.0), None, Some(bag)), Outcome::Done, "no return in a finale stage");
        // A wreck counts as disabled whatever its health.
        let mut wreck = Chase::new(None);
        wreck.step(Vec2::ZERO, Some(CourierView { pos: Vec2::ZERO, health: 90.0, wrecked: true }), None);
        assert_eq!(wreck.phase, Phase::Grab);
    }

    #[test]
    fn the_bag_falls_on_open_ground_by_the_car() {
        let plan = &crate::city::test_island().plan;
        let car = crate::city::test_island().city.garage_drop;
        let open = bag_spot(plan, car, Vec2::X, &FootWalls::new(Vec::new()));
        assert!((open.distance(car) - 16.0).abs() < 1e-3);
        assert!(crate::projection::to_screen_exact(open - car).y < 0.0, "below the car on screen");
        // A block right where the camera side would be: it goes elsewhere.
        let wall = Rect::from_center_half_size(open, Vec2::splat(8.0));
        let moved = bag_spot(plan, car, Vec2::X, &FootWalls::new(vec![wall]));
        assert!(crate::vehicle::physics::circle_vs_rect(moved, 4.0, wall).is_none() && moved.distance(car) < 20.0);
    }

    #[test]
    fn the_bag_never_lands_in_the_water() {
        use crate::city::layout::Dir;
        let island = crate::city::test_island();
        let plan = &island.plan;
        let foot = FootWalls::new(island.foot_walls());
        let clear = |p: Vec2| !plan.is_water(p) && crate::player::clear_of(&foot.0, p, 4.0);
        for toward in Dir::ALL {
            let edge = plan.quay_edges(toward)[1];
            let out = toward.vec();
            // Disabled at the quay edge: by the car, on the quay.
            let car = edge + out * 2.0;
            for forward in [out, out.perp(), -out] {
                let bag = bag_spot(plan, car, forward, &foot);
                assert!(clear(bag), "car at {car} facing {forward}: bag at {bag}");
                assert!(bag.distance(car) < 25.0, "by the car: {bag}");
            }
            // Far out in the water: on the quay, where someone on foot can take it.
            for car in [edge + out * 100.0, edge + out * 40.0 + out.perp() * 30.0] {
                let bag = bag_spot(plan, car, out.perp(), &foot);
                assert!(clear(bag) && plan.on_quay(bag), "car at {car}: bag at {bag}");
            }
        }
    }

    #[test]
    fn with_a_home_the_bag_goes_back_to_the_contact() {
        let home = Vec2::new(500.0, 0.0);
        let mut chase = Chase::new(Some(home));
        chase.step(Vec2::ZERO, courier(10.0, 0.0), None);
        assert_eq!(chase.step(Vec2::ZERO, None, Some(Vec2::ZERO)), Outcome::Running);
        assert_eq!(chase.phase, Phase::Return);
        assert_eq!(chase.step(home - Vec2::X * (HOME_REACH + 1.0), None, None), Outcome::Running);
        assert_eq!(chase.step(home - Vec2::X * (HOME_REACH - 1.0), None, None), Outcome::Done);
    }
}
