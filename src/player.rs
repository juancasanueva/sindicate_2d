//! The player on foot: walking, getting in and out of cars, swimming back to
//! the nearest quay after a car goes into the water, and the people who run
//! when you take theirs.

use std::sync::Arc;

use bevy::prelude::*;

use crate::art::models::{self, Look, PERSON_POSES, SWIM_FRAME, palette};
use crate::util::rng::Rng;
use crate::city::island::IslandPlan;
use crate::city::walls::WallIndex;
use crate::city::{City, FootWalls};
use crate::crime::{LastSeen, Offense, Theft, theft_heat};
use crate::game::{GameRng, GameSet, dt};
use crate::hud::Toast;
use crate::street::Panic;
use crate::projection;
use crate::stacking::render::{DynamicStack, Heading, WorldPos, dynamic_stack};
use crate::stacking::sheet::{SliceSheet, Voxel};
use crate::vehicle::physics::{CIRCLE_RADIUS, CarInput, circle_vs_rect};
use crate::combat::Downed;
use crate::combat::police::Deployed;
use crate::vehicle::water::Sinking;
use crate::vehicle::{Car, CarKind, PlayerDriven, PoliceDriver, TrafficDriver};

const RADIUS: f32 = 3.0;
const WALK: f32 = 42.0;
const JOG: f32 = 80.0;
const REACH: f32 = 24.0;
/// How close the player must stand to someone to talk to them with E.
pub const TALK_REACH: f32 = 22.0;

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PersonArt::build())
            .add_message::<ForceExit>()
            .add_message::<TalkTo>()
            .add_systems(Startup, spawn_player)
            .add_systems(Update, enter_or_exit.in_set(GameSet::Input))
            .add_systems(Update, (walk, swim, ride_along, flee).in_set(GameSet::Physics))
            .add_systems(Update, forced_exit.in_set(GameSet::Rules));
    }
}

#[derive(Component)]
pub struct Player {
    pub driving: Option<Entity>,
}

/// The player in the water, swimming for the quay.
#[derive(Component, Default)]
pub struct Swimming;

/// Swimming speed, world units per second.
pub const SWIM: f32 = 24.0;

/// True if someone standing at `p` touches none of `walls`.
pub fn clear_of(walls: &WallIndex, p: Vec2, radius: f32) -> bool {
    walls.around(p, radius).iter().all(|w| circle_vs_rect(p, radius, *w).is_none())
}

/// Where a swimmer at `p` climbs out: the nearest point of any quay (the
/// coast all round, the harbour basin, the islet), in from its edge, clear
/// of bollards, lamps and cranes (`walls`, the walls on foot).
pub fn climb_out_spot(plan: &IslandPlan, walls: &WallIndex, p: Vec2) -> Vec2 {
    plan.climb_out(p, |q| clear_of(walls, q, RADIUS + 3.0))
}

/// One stroke of `dt` seconds towards the quay: the new position, and
/// whether the swimmer is out of the water.
pub fn swim_step(plan: &IslandPlan, walls: &WallIndex, p: Vec2, dt: f32) -> (Vec2, bool) {
    let target = climb_out_spot(plan, walls, p);
    let to = target - p;
    if to.length() <= SWIM * dt { (target, true) } else { (p + to.normalize() * SWIM * dt, false) }
}

/// Someone running away from a carjacking.
#[derive(Component)]
pub struct Fleeing {
    pub vel: Vec2,
    pub ttl: f32,
}

/// Throws the player out of their car (busted, delivered, ...).
#[derive(Message)]
pub struct ForceExit;

/// Someone the player can talk to with E (a contact).
#[derive(Component)]
pub struct Talker;

/// The player pressed E next to this `Talker`.
#[derive(Message, Clone, Copy, Debug)]
pub struct TalkTo(pub Entity);

type OtherTalker = (With<Talker>, Without<Player>);
/// The player as walking moves them.
type Walker<'a> = (Entity, &'a Player, &'a mut WorldPos, &'a mut Heading, &'a mut Gait, &'a mut DynamicStack, Has<Swimming>);
/// The player while swimming.
type Swimmer<'a> = (Entity, &'a mut WorldPos, &'a mut Heading, &'a mut DynamicStack);
/// A car the player may get into or out of.
type Seat<'a> = (Entity, &'a mut Car, Has<TrafficDriver>, Has<PoliceDriver>, Has<Sinking>);

/// What E does on foot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Talk,
    Enter,
    Nothing,
}

/// E on foot talks to the nearest person in reach unless a car is nearer;
/// `talker` and `car` are the distances to the nearest of each.
pub fn choose_use(talker: Option<f32>, car: Option<f32>) -> Use {
    let talker = talker.filter(|d| *d < TALK_REACH);
    let car = car.filter(|d| *d < REACH);
    match (talker, car) {
        (Some(t), Some(c)) if c < t => Use::Enter,
        (Some(_), _) => Use::Talk,
        (None, Some(_)) => Use::Enter,
        (None, None) => Use::Nothing,
    }
}

#[derive(Resource)]
pub struct PersonArt {
    pub player: Vec<Arc<SliceSheet>>,
    /// A few civilian looks, each with every pose.
    pub people: Vec<Vec<Arc<SliceSheet>>>,
    pub police: Vec<Arc<SliceSheet>>,
    /// Glass Saints gang members: white jackets, black trousers.
    pub rivals: Vec<Arc<SliceSheet>>,
}

/// Every pose of one look, in `PERSON_POSES` order (stack frames).
pub fn person_frames(look: Look) -> Vec<Arc<SliceSheet>> {
    PERSON_POSES.iter().map(|&pose| Arc::new(models::person(look, pose).to_slice_sheet())).collect()
}

impl PersonArt {
    fn build() -> Self {
        let player = Look { shirt: Voxel::solid(140, 40, 48), pants: palette::PANTS[0], skin: palette::SKIN[0], hair: palette::HAIR[0] };
        let mut rng = Rng::new(31);
        Self {
            player: person_frames(player),
            people: (0..8).map(|_| person_frames(Look::random(&mut rng))).collect(),
            police: person_frames(Look::police()),
            rivals: person_frames(Look::rival()),
        }
    }
}

/// Walk animation: alternates the two step poses while moving.
#[derive(Component, Default)]
pub struct Gait {
    phase: f32,
}

impl Gait {
    /// Advances by `distance` walked and returns the frame to show.
    pub fn step(&mut self, distance: f32) -> usize {
        if distance <= 0.01 {
            self.phase = 0.0;
            return 0;
        }
        self.phase += distance / 7.0;
        1 + (self.phase as usize % 2)
    }
}

fn spawn_player(mut commands: Commands, mut images: ResMut<Assets<Image>>, art: Res<PersonArt>, city: Res<City>) {
    commands.spawn((
        dynamic_stack(&mut images, art.player.clone(), city.0.player_start, std::f32::consts::FRAC_PI_2),
        Gait::default(),
        Player { driving: None },
        Name::new("Player"),
    ));
}

fn axis(keys: &ButtonInput<KeyCode>, pos: KeyCode, neg: KeyCode) -> f32 {
    f32::from(u8::from(keys.pressed(pos))) - f32::from(u8::from(keys.pressed(neg)))
}

#[allow(clippy::too_many_arguments)]
fn walk(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    (city, walls): (Res<City>, Res<FootWalls>),
    downed: Res<Downed>,
    player: Single<Walker>,
    cars: Query<&Car>,
) {
    let (entity, player, mut pos, mut heading, mut gait, mut stack, swimming) = player.into_inner();
    if player.driving.is_some() || downed.0.is_some() || swimming {
        return;
    }
    // On foot the water's edge is a wall; anyone who ends up in the water swims.
    if city.plan().is_water(pos.0) {
        commands.entity(entity).insert(Swimming);
        return;
    }
    // WASD is screen-relative: W walks up the screen, whatever way the streets run.
    let wish = Vec2::new(axis(&keys, KeyCode::KeyD, KeyCode::KeyA), axis(&keys, KeyCode::KeyW, KeyCode::KeyS));
    if wish != Vec2::ZERO {
        let speed = if keys.pressed(KeyCode::ShiftLeft) { JOG } else { WALK };
        let world = projection::from_camera(wish).normalize();
        pos.0 += world * speed * dt(&time);
        heading.0 = world.to_angle();
    }
    let before = pos.0;
    pos.0 = push_out(pos.0, &walls.0, cars.iter());
    let moved = if wish == Vec2::ZERO { 0.0 } else { before.distance(pos.0).max(1.0) * dt(&time) * 60.0 };
    stack.frame = gait.step(moved);
}

fn push_out<'a>(mut p: Vec2, walls: &WallIndex, cars: impl Iterator<Item = &'a Car>) -> Vec2 {
    for wall in &walls.around(p, RADIUS + 2.0) {
        if let Some((push, _)) = circle_vs_rect(p, RADIUS, *wall) {
            p += push;
        }
    }
    for car in cars {
        for c in car.state.circles() {
            let d = p - c;
            let min = CIRCLE_RADIUS + RADIUS;
            if d.length_squared() < min * min && d != Vec2::ZERO {
                p = c + d.normalize() * min;
            }
        }
    }
    p
}

/// The player in the water swims for the nearest point of the quay and
/// climbs out.
fn swim(
    mut commands: Commands,
    time: Res<Time>,
    (city, walls): (Res<City>, Res<FootWalls>),
    downed: Res<Downed>,
    player: Single<Swimmer, (With<Player>, With<Swimming>)>,
) {
    if downed.0.is_some() {
        return;
    }
    let (entity, mut pos, mut heading, mut stack) = player.into_inner();
    let (next, out) = swim_step(city.plan(), &walls.0, pos.0, dt(&time));
    if let Some(dir) = (next - pos.0).try_normalize()
        && crate::vehicle::ai::wrap_angle(dir.to_angle() - heading.0).abs() > 0.3
    {
        heading.0 = dir.to_angle();
    }
    pos.0 = next;
    stack.frame = SWIM_FRAME;
    if out {
        stack.frame = 0;
        commands.entity(entity).remove::<Swimming>();
        info!("water: player climbed out onto the quay at {:.0}", pos.0);
    }
}

/// While driving, the player is wherever the car is.
fn ride_along(player: Single<(&mut Player, &mut WorldPos)>, cars: Query<&Car>) {
    let (mut player, mut pos) = player.into_inner();
    if let Some(car) = player.driving {
        match cars.get(car) {
            Ok(car) => pos.0 = car.state.pos,
            Err(_) => player.driving = None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn enter_or_exit(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    downed: Res<Downed>,
    mut images: ResMut<Assets<Image>>,
    art: Res<PersonArt>,
    walls: Res<FootWalls>,
    mut rng: ResMut<GameRng>,
    mut toast: ResMut<Toast>,
    last: Res<LastSeen>,
    mut offenses: MessageWriter<Offense>,
    mut panic: MessageWriter<Panic>,
    mut talk: MessageWriter<TalkTo>,
    player: Single<(Entity, &mut Player, &mut WorldPos, &mut Visibility, Has<Swimming>)>,
    mut cars: Query<Seat>,
    talkers: Query<(Entity, &WorldPos), OtherTalker>,
) {
    if !keys.just_pressed(KeyCode::KeyE) || downed.0.is_some() {
        return;
    }
    let (player_entity, mut player, mut pos, mut visibility, swimming) = player.into_inner();
    if swimming {
        return;
    }

    if let Some(entity) = player.driving.take() {
        if let Ok((_, mut car, _, _, sinking)) = cars.get_mut(entity) {
            car.input = CarInput::default();
            if sinking {
                // Too late to step onto the quay: out into the water, as if thrown out.
                pos.0 = car.state.pos;
                commands.entity(player_entity).insert(Swimming);
                toast.show("Swim for the quay!");
                info!("water: player got out of the sinking car at {:.0}", car.state.pos);
            } else {
                pos.0 = exit_spot(&car, &walls.0);
            }
        }
        commands.entity(entity).remove::<PlayerDriven>();
        *visibility = Visibility::Inherited;
        return;
    }

    let nearest = cars
        .iter()
        .filter(|(.., sinking)| !sinking)
        .map(|(e, car, traffic, police, _)| {
            (e, car.state.pos.distance(pos.0), car.state, traffic, police || car.kind == CarKind::Police)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let talker = talkers.iter().map(|(e, p)| (e, p.0.distance(pos.0))).min_by(|a, b| a.1.total_cmp(&b.1));
    match choose_use(talker.map(|t| t.1), nearest.map(|c| c.1)) {
        Use::Talk => {
            if let Some((entity, _)) = talker {
                talk.write(TalkTo(entity));
            }
            return;
        }
        Use::Nothing => return,
        Use::Enter => {}
    }
    let Some((entity, _, state, traffic, police)) = nearest else { return };

    let mut car_commands = commands.entity(entity);
    car_commands.insert(PlayerDriven);
    if police {
        car_commands.remove::<(PoliceDriver, Deployed)>();
        offenses.write(Offense(theft_heat(Theft::Cruiser, last.now)));
        toast.show("You stole a police cruiser!");
    } else if traffic {
        car_commands.remove::<TrafficDriver>();
        offenses.write(Offense(theft_heat(Theft::Carjack, last.now)));
        toast.show("Carjacked!");
        panic.write(Panic { pos: state.pos, radius: 90.0 });
        let away = state.forward().perp();
        let frames = rng.0.pick(&art.people).clone();
        commands.spawn((
            dynamic_stack(&mut images, frames, state.pos + away * 12.0, away.to_angle()),
            Gait::default(),
            Fleeing { vel: away * 70.0, ttl: 6.0 },
        ));
    } else {
        // A parked car: only a crime if the police saw it go.
        let heat = theft_heat(Theft::Parked, last.now);
        if heat > 0.0 {
            offenses.write(Offense(heat));
        }
    }
    player.driving = Some(entity);
    *visibility = Visibility::Hidden;
}

/// Left side of the car if it is free, else the right.
fn exit_spot(car: &Car, walls: &WallIndex) -> Vec2 {
    let side = car.state.forward().perp() * 14.0;
    let free = |p: Vec2| clear_of(walls, p, RADIUS);
    [car.state.pos + side, car.state.pos - side, car.state.pos + car.state.forward() * 18.0]
        .into_iter()
        .find(|p| free(*p))
        .unwrap_or(car.state.pos - car.state.forward() * 18.0)
}

fn forced_exit(
    mut commands: Commands,
    mut requests: MessageReader<ForceExit>,
    walls: Res<FootWalls>,
    player: Single<(&mut Player, &mut WorldPos, &mut Visibility)>,
    mut cars: Query<&mut Car>,
) {
    if requests.read().count() == 0 {
        return;
    }
    let (mut player, mut pos, mut visibility) = player.into_inner();
    let Some(entity) = player.driving.take() else { return };
    if let Ok(mut car) = cars.get_mut(entity) {
        car.input = CarInput::default();
        pos.0 = exit_spot(&car, &walls.0);
        commands.entity(entity).remove::<PlayerDriven>();
    }
    *visibility = Visibility::Inherited;
}

type FleeingPerson<'a> =
    (Entity, &'a mut Fleeing, &'a mut WorldPos, &'a mut Heading, &'a mut DynamicStack, &'a mut Gait);

fn flee(
    mut commands: Commands,
    time: Res<Time>,
    walls: Res<FootWalls>,
    mut people: Query<FleeingPerson, Without<Player>>,
) {
    let dt = dt(&time);
    for (entity, mut fleeing, mut pos, mut heading, mut stack, mut gait) in &mut people {
        fleeing.ttl -= dt;
        if fleeing.ttl <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let next = push_out(pos.0 + fleeing.vel * dt, &walls.0, std::iter::empty());
        if next.distance(pos.0 + fleeing.vel * dt) > 0.5 {
            // Bumped into a wall: run along it.
            fleeing.vel = fleeing.vel.perp();
        }
        stack.frame = gait.step(next.distance(pos.0));
        pos.0 = next;
        heading.0 = fleeing.vel.to_angle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::city::layout::Dir;

    fn foot() -> WallIndex {
        WallIndex::new(crate::city::test_island().foot_walls())
    }

    /// A road point by Vera's garage, and a point in the water off a west quay.
    fn road_point() -> Vec2 {
        crate::city::test_island().city.garage_drop
    }

    fn water_point() -> Vec2 {
        crate::city::test_island().plan.quay_edges(Dir::West)[0] + Vec2::new(-6.0, 0.0)
    }

    #[test]
    fn a_swimmer_reaches_the_nearest_quay_anywhere_and_climbs_out_clear_of_walls_and_water() {
        let island = crate::city::test_island();
        let plan = &island.plan;
        let walls = foot();
        let on_islet = |p: Vec2| plan.islet.world().inflate(crate::city::island::SHORE + 4.0).contains(p);
        // Off every coast, off the islet, beside each bridge, out in the harbour basin, under each crane's jib.
        let mut starts: Vec<Vec2> = Vec::new();
        for toward in Dir::ALL {
            let edges = plan.quay_edges(toward);
            starts.extend(edges.iter().step_by(9).map(|e| *e + toward.vec() * 30.0));
            starts.extend(edges.iter().filter(|e| on_islet(**e)).take(1).map(|e| *e + toward.vec() * 50.0));
        }
        for bridge in &plan.bridges {
            let [rail, _] = bridge.rails();
            let out = rail.center() - bridge.deck().center();
            starts.push(rail.center() + out.normalize() * 12.0);
        }
        starts.push(plan.basin.world().center());
        for crane in island.city.landmarks.iter().filter(|l| l.kind == crate::city::layout::LandmarkKind::Crane) {
            starts.push(Vec2::new(crane.rect.center().x, crane.art_rect().min.y + 10.0));
        }
        assert!(starts.len() > 15);
        assert!(starts.iter().any(|s| plan.islet.world().inflate(crate::city::island::SHORE + 60.0).contains(*s)), "off the islet too");
        assert!(Dir::ALL.iter().all(|d| !plan.quay_edges(*d).is_empty()), "every way round");
        for start in starts {
            assert!(plan.is_water(start), "{start}");
            let (mut p, mut t) = (start, 0.0);
            loop {
                let (next, out) = swim_step(plan, &walls, p, 1.0 / 60.0);
                assert!(next.distance(p) <= SWIM / 60.0 + 1e-3, "swims, never jumps");
                p = next;
                t += 1.0 / 60.0;
                if out {
                    break;
                }
                assert!(t < 12.0, "still swimming from {start} at {p}");
            }
            assert!(!plan.is_water(p) && plan.on_quay(p), "climbed out off the quay at {p} (from {start})");
            assert!(walls.all().iter().all(|w| circle_vs_rect(p, RADIUS, *w).is_none()), "climbed out into a wall at {p}");
            assert!(start.distance(p) < 1.6 * crate::city::layout::BLOCK, "{start} -> {p}: not the nearest quay");
        }
    }

    #[test]
    fn the_waters_edge_is_a_wall_on_foot_on_every_shore() {
        let plan = &crate::city::test_island().plan;
        let walls = foot();
        for toward in Dir::ALL {
            let edge = plan.quay_edges(toward)[0];
            // Walking off the quay edge stops at it.
            let mut p = edge - toward.vec() * 8.0;
            for _ in 0..120 {
                p = push_out(p + toward.vec(), &walls, std::iter::empty());
            }
            assert!(!plan.is_water(p) && (p - edge).dot(toward.vec()) <= -RADIUS + 0.01, "{toward:?}: walked into the water at {p}");
        }
    }

    #[test]
    fn e_talks_unless_a_car_is_nearer() {
        assert_eq!(choose_use(Some(10.0), None), Use::Talk);
        assert_eq!(choose_use(Some(10.0), Some(18.0)), Use::Talk, "the contact is nearer");
        assert_eq!(choose_use(Some(18.0), Some(10.0)), Use::Enter, "the car is nearer");
        assert_eq!(choose_use(Some(12.0), Some(12.0)), Use::Talk, "a tie talks");
        assert_eq!(choose_use(Some(TALK_REACH + 1.0), Some(20.0)), Use::Enter, "contact out of reach");
        assert_eq!(choose_use(Some(TALK_REACH + 1.0), None), Use::Nothing);
        assert_eq!(choose_use(None, Some(REACH + 1.0)), Use::Nothing);
        assert_eq!(choose_use(None, Some(REACH - 1.0)), Use::Enter, "no contact: E still enters cars");
    }

    /// A world where the player sits in a car at `at` and presses E.
    fn in_car_pressing_e(at: Vec2, sinking: bool) -> (World, Entity, Entity) {
        use crate::vehicle::physics::{CarSpec, CarState};
        let mut world = World::new();
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyE);
        world.insert_resource(keys);
        world.init_resource::<Downed>();
        world.init_resource::<Assets<Image>>();
        world.insert_resource(PersonArt { player: vec![], people: vec![], police: vec![], rivals: vec![] });
        world.insert_resource(FootWalls(foot()));
        world.insert_resource(GameRng(Rng::new(1)));
        world.init_resource::<Toast>();
        world.init_resource::<LastSeen>();
        world.init_resource::<Messages<Offense>>();
        world.init_resource::<Messages<Panic>>();
        world.init_resource::<Messages<TalkTo>>();
        let car = Car { state: CarState::new(at, -std::f32::consts::FRAC_PI_2), spec: CarSpec::CIVILIAN, input: CarInput::default(), health: 100.0, kind: CarKind::Civilian };
        let car = world.spawn((car, PlayerDriven)).id();
        if sinking {
            world.entity_mut(car).insert(Sinking { t: 0.2, ejected: false });
        }
        let player = world.spawn((Player { driving: Some(car) }, WorldPos(at), Visibility::Hidden)).id();
        (world, player, car)
    }

    /// The heat written when the player, on foot next to a car of `kind`
    /// (driven by the police if `police`), presses E while the police do or
    /// don't see them. Also checks they got in.
    fn heat_for_taking(kind: CarKind, police: bool, seen: bool) -> Vec<f32> {
        use bevy::ecs::system::RunSystemOnce;
        use crate::vehicle::physics::{CarSpec, CarState};
        let at = road_point();
        let (mut world, player, old) = in_car_pressing_e(at, false);
        world.despawn(old);
        world.insert_resource(crate::crime::LastSeen { pos: None, now: seen });
        world.entity_mut(player).insert(Player { driving: None });
        let spec = if police { CarSpec::POLICE } else { CarSpec::CIVILIAN };
        let car = Car { state: CarState::new(at + Vec2::new(0.0, 12.0), 0.0), spec, input: CarInput::default(), health: 100.0, kind };
        let car = world.spawn(car).id();
        if police {
            world.entity_mut(car).insert(PoliceDriver);
        }
        world.run_system_once(enter_or_exit).unwrap();
        assert_eq!(world.entity(player).get::<Player>().unwrap().driving, Some(car), "got in");
        assert!(world.entity(car).contains::<PlayerDriven>());
        world.resource::<Messages<Offense>>().iter_current_update_messages().map(|o| o.0).collect()
    }

    #[test]
    fn a_parked_car_taken_unseen_draws_no_heat() {
        assert_eq!(heat_for_taking(CarKind::Civilian, false, false), Vec::<f32>::new(), "nobody saw it");
        assert_eq!(heat_for_taking(CarKind::Civilian, false, true), vec![0.4], "a cop saw it");
        // Taking a police car is never quiet.
        assert_eq!(heat_for_taking(CarKind::Police, true, false), vec![2.0]);
        assert_eq!(heat_for_taking(CarKind::Police, false, false), vec![2.0], "a parked cruiser too");
    }

    #[test]
    fn getting_out_of_a_sinking_car_means_swimming_from_it() {
        use bevy::ecs::system::RunSystemOnce;
        // Just off the quay: the quay is within a door's reach, but it's too late to step onto it.
        let at = water_point();
        let (mut world, player, car) = in_car_pressing_e(at, true);
        world.run_system_once(enter_or_exit).unwrap();
        let p = world.entity(player);
        assert_eq!(p.get::<Player>().unwrap().driving, None);
        assert!(p.contains::<Swimming>(), "swims");
        assert_eq!(p.get::<WorldPos>().unwrap().0, at, "in the water at the car");
        assert_eq!(*p.get::<Visibility>().unwrap(), Visibility::Inherited);
        assert!(!world.entity(car).contains::<PlayerDriven>());
    }

    #[test]
    fn getting_out_of_a_car_on_the_road_still_steps_out_beside_it() {
        use bevy::ecs::system::RunSystemOnce;
        let at = road_point();
        let (mut world, player, _) = in_car_pressing_e(at, false);
        world.run_system_once(enter_or_exit).unwrap();
        let p = world.entity(player);
        assert!(!p.contains::<Swimming>());
        let pos = p.get::<WorldPos>().unwrap().0;
        assert!((pos.distance(at) - 14.0).abs() < 1e-3, "beside the door at {pos}");
    }
}
