//! Jobs with rules of their own, handed out by the contacts (see `story`):
//! a chase, a timed getaway, holding a corner, a speed bomb, and Vera's
//! finale that strings three of them together as stages.
//!
//! Each kind of stage is a small state machine (pure, tested) plus the
//! systems that spawn its things, feed it what they see and show where to go.
//! `Mission` holds the stage under way; `resolve` pays, fails or moves on.

pub mod bomb;
pub mod chase;
pub mod contacts;
pub mod defend;
pub mod getaway;

use std::ops::Range;

use bevy::prelude::*;

use crate::city::island::IslandPlan;
use crate::city::layout::{BLOCK, Dir, ROAD_HALF, SIDEWALK};
use crate::combat::police::{Officer, Rival};
use crate::combat::{Downed, Knocked};
use crate::crime::Busted;
use crate::game::{GameRng, GameSet};
use crate::hud::minimap::MapMarker;
use crate::hud::{JobHud, Toast};
use crate::jobs::Wallet;
use crate::player::{Fleeing, Player};
use crate::stacking::render::WorldPos;
use crate::story::{Contact, Dialogue, Job, Story};
use crate::util::rng::Rng;
use crate::vehicle::damage::{Burning, Wrecked};
use crate::vehicle::{Car, PlayerDriven};

/// Close enough to the contact to count as back with them.
pub const HOME_REACH: f32 = 36.0;

/// How a stage is going.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Running,
    Done,
    /// Failed, and why (shown to the player).
    Failed(&'static str),
}

/// The kinds of stage a job is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageKind {
    Chase,
    /// A getaway; `hot` ones skip the pickup and start with the alarm.
    Getaway { hot: bool },
    Defend,
    Bomb,
}

impl StageKind {
    pub fn title(self) -> &'static str {
        match self {
            StageKind::Chase => "THE COURIER",
            StageKind::Getaway { .. } => "THE GETAWAY",
            StageKind::Defend => "THE CORNER",
            StageKind::Bomb => "THE BOMB RUN",
        }
    }
}

/// The stages of a job, in order; empty for jobs without their own rules.
pub fn plan(job: Job) -> &'static [StageKind] {
    match job {
        Job::Chase => &[StageKind::Chase],
        Job::Getaway => &[StageKind::Getaway { hot: false }],
        Job::Defend => &[StageKind::Defend],
        Job::SpeedBomb => &[StageKind::Bomb],
        Job::Finale => &[StageKind::Chase, StageKind::Bomb, StageKind::Getaway { hot: true }],
        Job::AnyCar | Job::CleanCar | Job::Torch | Job::CopCar => &[],
    }
}

/// The state machine of the stage under way.
#[derive(Debug)]
pub enum Stage {
    Chase(chase::Chase),
    Getaway(getaway::Getaway),
    Defend(defend::Defend),
    Bomb(bomb::Bomb),
}

/// What happens after a stage ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resolution {
    /// On to the next stage of the same job.
    Next,
    /// The whole job is done: pay.
    Finished,
    Failed(&'static str),
}

/// The job with its own rules under way, if any.
#[derive(Resource, Default, Debug)]
pub struct Mission {
    job: Option<Job>,
    contact: Option<Contact>,
    /// Where the contact stands.
    home: Vec2,
    stage: usize,
    /// The stage's machine, once its systems have set it up.
    pub current: Option<Stage>,
    /// How the stage ended, when it has, until `resolve` takes it.
    ended: Option<Outcome>,
}

impl Mission {
    /// Starts a job for `contact` (standing at `home`); jobs without their
    /// own rules leave the mission empty.
    pub fn begin(&mut self, contact: Contact, job: Job, home: Vec2) {
        *self = if plan(job).is_empty() {
            Self::default()
        } else {
            Self { job: Some(job), contact: Some(contact), home, ..default() }
        };
    }

    pub fn job(&self) -> Option<Job> {
        self.job
    }

    pub fn contact(&self) -> Option<Contact> {
        self.contact
    }

    /// The kind of the stage under way.
    pub fn kind(&self) -> Option<StageKind> {
        plan(self.job?).get(self.stage).copied()
    }

    /// Where to go back to after this stage: the contact, on the last stage only.
    pub fn home(&self) -> Option<Vec2> {
        let stages = plan(self.job?).len();
        (self.stage + 1 == stages).then_some(self.home)
    }

    /// The line over the objective: who it is for, and the stage if there are several.
    pub fn stage_line(&self) -> Option<String> {
        let (job, contact, kind) = (self.job?, self.contact?, self.kind()?);
        let stages = plan(job).len();
        Some(if stages > 1 {
            format!("FOR {}   STAGE {}/{stages}: {}", contact.name(), self.stage + 1, kind.title())
        } else {
            format!("FOR {}", contact.name())
        })
    }

    /// A stage system tells how its stage is going.
    pub fn report(&mut self, outcome: Outcome) {
        if outcome != Outcome::Running && self.ended.is_none() {
            self.ended = Some(outcome);
        }
    }

    /// Whether the stage has ended and waits for `resolve`.
    pub fn ended(&self) -> bool {
        self.ended.is_some()
    }

    /// Takes the stage's ending: moves on to the next stage, or ends the job.
    pub fn resolve(&mut self) -> Option<Resolution> {
        let resolution = match self.ended.take()? {
            Outcome::Running => return None,
            Outcome::Failed(why) => Resolution::Failed(why),
            Outcome::Done if self.home().is_none() => {
                self.stage += 1;
                self.current = None;
                return Some(Resolution::Next);
            }
            Outcome::Done => Resolution::Finished,
        };
        *self = Self::default();
        Some(resolution)
    }
}

/// Everything a job put in the world; cleared when the job or stage ends.
#[derive(Component)]
pub struct JobThing;

pub struct MissionsPlugin;

impl Plugin for MissionsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mission>()
            .init_resource::<contacts::ContactArt>()
            .init_resource::<StageArt>()
            .add_systems(Startup, contacts::spawn_contacts)
            .add_systems(Update, (chase::drive_courier, defend::drive_rivals).in_set(GameSet::Ai))
            .add_systems(
                Update,
                (contacts::talk, chase::run, getaway::run, defend::run, bomb::run, resolve, present).chain().in_set(GameSet::Rules),
            )
            .add_systems(Update, (contacts::idle, bomb::blink).in_set(GameSet::Present));
    }
}

/// Shared pictures: ground markers and the bag.
#[derive(Resource)]
pub struct StageArt {
    pub ring: Handle<Image>,
    pub spot: Handle<Image>,
    pub bag: crate::stacking::render::Baked,
    pub glow: Handle<Image>,
    pub red: Handle<Image>,
}

impl FromWorld for StageArt {
    fn from_world(world: &mut World) -> Self {
        use crate::art::{models, textures};
        let mut images = world.resource_mut::<Assets<Image>>();
        let ring = |r: f32, color: [u8; 4]| {
            textures::ground_decal(r, move |p| {
                let d = p.length();
                (d <= r && d >= r - 1.6 || d <= 2.0).then_some(color)
            })
        };
        Self {
            ring: images.add(textures::drop_marker(20.0).to_image()),
            spot: images.add(ring(defend::ARRIVE, [255, 90, 110, 255]).to_image()),
            bag: crate::stacking::render::bake(&mut images, &models::bag(crate::stacking::sheet::Voxel::glow(255, 220, 90)).to_slice_sheet(), 0.6),
            glow: images.add(textures::light_pool(18.0, [255, 200, 90], 0.85).to_image()),
            red: images.add(textures::light_pool(10.0, [255, 40, 40], 0.9).to_image()),
        }
    }
}

/// A ground marker (pickup, spot, destination) that belongs to the job.
pub fn spawn_ground_marker(commands: &mut Commands, image: &Handle<Image>, at: Vec2) -> Entity {
    commands
        .spawn((
            WorldPos(at),
            crate::stacking::render::Depth::Fixed(crate::projection::z::DECAL),
            Sprite::from_image(image.clone()),
            Transform::default(),
            JobThing,
            MapMarker { color: [255, 210, 120, 255], size: 2, rim: false },
        ))
        .id()
}

/// How much longer than the far end of its range a leg may be by road: a
/// spot across the harbour basin or the strait is near in a straight line
/// but a long drive round, and no leg should send the player across the island.
pub const LEG_DETOUR: f32 = 1.5;
/// Spots in range whose road distance is worked out, at most, per pick.
const LEG_ROAD_CHECKS: usize = 12;

/// The longest way by road a leg picked `range` away may take.
pub fn leg_road_limit(range: &Range<f32>) -> f32 {
    range.end * LEG_DETOUR
}

/// The length of the drive from `from` to `to` along the roads.
pub fn road_distance(plan: &IslandPlan, from: Vec2, to: Vec2) -> f32 {
    crate::hud::minimap::route_length(&plan.route(from, to))
}

/// A point on the sidewalk in front of a land block (its south side, where
/// the camera sees it), `range` away from `from` and no further than
/// `leg_road_limit` by road. In a bounded number of tries (and road
/// distances); else the one in range nearest that limit by road, else the
/// nearest miss (or the sidewalk of the land block nearest `from`).
pub fn sidewalk_spot(plan: &IslandPlan, rng: &mut Rng, from: Vec2, range: Range<f32>) -> Vec2 {
    let reach = (range.end / BLOCK).ceil() as i32 + 1;
    let limit = leg_road_limit(&range);
    let here = (from / BLOCK).floor().as_ivec2();
    let spot = |b: IVec2, rng: &mut Rng| Vec2::new((b.x as f32 + 0.5) * BLOCK + rng.range_f32(-40.0, 40.0), b.y as f32 * BLOCK + ROAD_HALF + SIDEWALK / 2.0);
    // The in-range spot least over the road limit, and the nearest miss of the range.
    let mut long: Option<(f32, Vec2)> = None;
    let mut best: Option<(f32, Vec2)> = None;
    let mut checks = 0;
    for _ in 0..400 {
        let b = here + IVec2::new(rng.range_i32(-reach, reach), rng.range_i32(-reach, reach));
        if !plan.is_land(b) {
            continue;
        }
        let p = spot(b, rng);
        let d = p.distance(from);
        let miss = (range.start - d).max(d - range.end).max(0.0);
        if miss == 0.0 {
            let over = road_distance(plan, from, p) - limit;
            if over <= 0.0 {
                return p;
            }
            if long.is_none_or(|(o, _)| over < o) {
                long = Some((over, p));
            }
            checks += 1;
            if checks >= LEG_ROAD_CHECKS {
                break;
            }
        } else if best.is_none_or(|(m, _)| miss < m) {
            best = Some((miss, p));
        }
    }
    long.or(best).map_or_else(
        || {
            let nearest = plan.land_blocks().min_by(|a, b| (a.as_vec2() + 0.5).distance(from / BLOCK).total_cmp(&(b.as_vec2() + 0.5).distance(from / BLOCK))).expect("the island has land");
            spot(nearest, rng)
        },
        |(_, p)| p,
    )
}

/// A point mid-block on a lane of a street or shore road, `range` away from
/// `from` and no further than `leg_road_limit` by road; failing that (most
/// of the range across the water), as near as half the range's start; else
/// the nearest miss of the range. Bounded tries and road distances. The
/// point, the way it runs and its road line.
pub fn lane_spot(plan: &IslandPlan, rng: &mut Rng, from: Vec2, range: Range<f32>) -> (Vec2, Dir, i32) {
    let limit = leg_road_limit(&range);
    for range in [range.clone(), range.start * 0.5..range.end] {
        let checks = std::cell::Cell::new(0);
        let near_by_road = |p: Vec2| {
            if checks.get() >= LEG_ROAD_CHECKS {
                return false;
            }
            checks.set(checks.get() + 1);
            road_distance(plan, from, p) <= limit
        };
        if let Some(spot) = crate::vehicle::ai::find_lane_spot(plan, rng, from, range, 400, near_by_road) {
            return (spot.pos, spot.dir, spot.road);
        }
    }
    let spot = plan.lane_spot(rng, from, range, &Dir::ALL);
    (spot.pos, spot.dir, spot.road)
}

type Leftover = (Entity, &'static WorldPos, Option<&'static mut Car>, Has<PlayerDriven>, (Has<Wrecked>, Has<Burning>, Has<Knocked>, Has<Officer>));

/// Clears what a job left: the player's car and wrecks stay, other cars stay
/// as parked cars when they are near (despawned when far), bodies stay down,
/// gang members still standing run off, the rest goes.
/// Rival markers go too, so a gang member who survives no longer turns off
/// heat for gunfire near them.
fn clear_job_things(commands: &mut Commands, player: Vec2, things: &mut Query<Leftover, With<JobThing>>) {
    type Parts = (JobThing, MapMarker, chase::Courier, bomb::BombCar, defend::RivalDriver, Rival);
    for (entity, pos, car, driven, (wrecked, burning, knocked, standing)) in things {
        let mut keep = commands.entity(entity);
        let near_car = car.as_ref().is_some_and(|_| pos.0.distance(player) < 300.0);
        if driven || wrecked || burning || knocked || near_car {
            // A car nobody drives any more must not keep its last input.
            if let Some(mut car) = car.filter(|_| !driven) {
                car.input = Default::default();
            }
            keep.remove::<Parts>();
        } else if standing {
            let away = (pos.0 - player).normalize_or_zero();
            keep.remove::<Parts>().remove::<Officer>().insert(Fleeing { vel: away * 60.0, ttl: 6.0 });
        } else {
            keep.despawn();
        }
    }
}

/// Takes the end of a stage: the next stage, payment, or failure (going down
/// or getting busted fails any of these jobs).
#[allow(clippy::too_many_arguments)]
fn resolve(
    mut commands: Commands,
    mut mission: ResMut<Mission>,
    (mut story, mut wallet, mut dialogue): (ResMut<Story>, ResMut<Wallet>, ResMut<Dialogue>),
    mut toast: ResMut<Toast>,
    mut rng: ResMut<GameRng>,
    downed: Res<Downed>,
    mut busted: MessageReader<Busted>,
    player: Single<&WorldPos, With<Player>>,
    mut things: Query<Leftover, With<JobThing>>,
) {
    let busted = busted.read().count() > 0;
    if mission.job().is_some() {
        if downed.0.is_some() {
            mission.report(Outcome::Failed("You went down. The job's off."));
        } else if busted {
            mission.report(Outcome::Failed("Busted. The job's off."));
        }
    }
    let job = mission.job();
    let Some(resolution) = mission.resolve() else { return };
    clear_job_things(&mut commands, player.0, &mut things);
    match resolution {
        Resolution::Next => {
            let line = mission.stage_line().unwrap_or_default();
            info!("mission: {job:?} on to {line}");
            toast.show(line);
        }
        Resolution::Finished => {
            let payout = job.map_or(0, |j| j.payout(0.0, &mut rng.0));
            let lines = story.finish(payout, &mut wallet);
            info!("mission: {job:?} done, paid ${payout}, debt {}", story.debt);
            dialogue.open(&lines);
            toast.show(format!("JOB DONE  +${payout}"));
        }
        Resolution::Failed(why) => {
            let lines = story.fail();
            info!("mission: {job:?} failed: {why}");
            dialogue.open(&lines);
            toast.show(format!("JOB FAILED  {why}"));
        }
    }
}

/// The stage line over the objective; no meter without a job.
fn present(mission: Res<Mission>, mut hud: ResMut<JobHud>) {
    let stage = mission.stage_line();
    if hud.stage != stage {
        hud.stage = stage;
    }
    if mission.job().is_none() && hud.meter.is_some() {
        hud.meter = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::combat::police::Rival;

    fn moving_car(pos: Vec2) -> Car {
        use crate::vehicle::physics::{CarInput, CarSpec, CarState};
        let input = CarInput { throttle: 1.0, steer: 0.5, handbrake: false };
        Car { state: CarState::new(pos, 0.0), spec: CarSpec::CIVILIAN, input, health: 100.0, kind: crate::vehicle::CarKind::Civilian }
    }

    #[test]
    fn cleanup_strips_rival_and_parks_kept_cars() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let gang = world.spawn((JobThing, WorldPos(Vec2::new(50.0, 0.0)), Officer::new(50.0, 1.0), Rival)).id();
        let car = world.spawn((JobThing, WorldPos(Vec2::new(80.0, 0.0)), moving_car(Vec2::new(80.0, 0.0)))).id();
        world
            .run_system_once(|mut commands: Commands, mut things: Query<Leftover, With<JobThing>>| {
                clear_job_things(&mut commands, Vec2::ZERO, &mut things);
            })
            .unwrap();
        assert!(!world.entity(gang).contains::<Rival>(), "a surviving gang member must stop muting heat");
        assert!(!world.entity(gang).contains::<Officer>());
        let kept = world.entity(car).get::<Car>().expect("a near job car stays parked");
        assert_eq!(kept.input, Default::default(), "a parked car must not keep driving");
        assert!(!world.entity(car).contains::<JobThing>());
    }

    #[test]
    fn only_the_new_jobs_have_stages_and_the_finale_has_three() {
        for job in [Job::AnyCar, Job::CleanCar, Job::Torch, Job::CopCar] {
            assert!(plan(job).is_empty());
        }
        assert_eq!(plan(Job::Finale), [StageKind::Chase, StageKind::Bomb, StageKind::Getaway { hot: true }]);
        let mut mission = Mission::default();
        mission.begin(Contact::Vera, Job::AnyCar, Vec2::ZERO);
        assert_eq!((mission.job(), mission.kind()), (None, None));
    }

    #[test]
    fn the_finale_runs_its_stages_in_order_and_only_the_last_goes_home() {
        let home = Vec2::new(10.0, 20.0);
        let mut mission = Mission::default();
        mission.begin(Contact::Vera, Job::Finale, home);
        let mut seen = Vec::new();
        for _ in 0..3 {
            seen.push((mission.kind().unwrap(), mission.home()));
            assert_eq!(mission.resolve(), None, "nothing reported yet");
            mission.report(Outcome::Running);
            assert_eq!(mission.resolve(), None);
            mission.report(Outcome::Done);
            let last = mission.home().is_some();
            assert_eq!(mission.resolve(), Some(if last { Resolution::Finished } else { Resolution::Next }));
        }
        assert_eq!(
            seen,
            [(StageKind::Chase, None), (StageKind::Bomb, None), (StageKind::Getaway { hot: true }, Some(home))]
        );
        assert_eq!(mission.job(), None, "cleared when finished");
    }

    #[test]
    fn a_failed_stage_ends_the_whole_job() {
        let mut mission = Mission::default();
        mission.begin(Contact::Vera, Job::Finale, Vec2::ZERO);
        mission.report(Outcome::Done);
        mission.resolve();
        assert_eq!(mission.kind(), Some(StageKind::Bomb));
        mission.report(Outcome::Failed("boom"));
        mission.report(Outcome::Done);
        assert_eq!(mission.resolve(), Some(Resolution::Failed("boom")), "the first ending counts");
        assert_eq!((mission.job(), mission.kind()), (None, None));
    }

    #[test]
    fn single_stage_jobs_say_who_they_are_for() {
        let mut mission = Mission::default();
        mission.begin(Contact::Teo, Job::SpeedBomb, Vec2::ZERO);
        assert_eq!(mission.stage_line().as_deref(), Some("FOR TEO"));
        assert!(mission.home().is_some());
        mission.begin(Contact::Vera, Job::Finale, Vec2::ZERO);
        assert_eq!(mission.stage_line().as_deref(), Some("FOR VERA   STAGE 1/3: THE COURIER"));
    }

    #[test]
    fn spots_are_in_range_on_island_sidewalks_and_lanes() {
        let island = crate::city::test_island();
        let plan = &island.plan;
        let mut rng = Rng::new(4);
        let shore = plan.quay_edges(Dir::West)[0];
        for from in [island.city.garage_drop, island.contacts.teo, shore, plan.islet.world().center()] {
            for _ in 0..50 {
                let p = sidewalk_spot(plan, &mut rng, from, 300.0..600.0);
                assert!((300.0..600.0).contains(&p.distance(from)), "{from}: {p}");
                assert!(!plan.on_road(p) && plan.is_land(crate::city::layout::block_of(p)), "{p} is not on a sidewalk");
                // In range, or nearer (to half its start) where the range is mostly across the water.
                let (lane, dir, road) = lane_spot(plan, &mut rng, from, 250.0..400.0);
                assert!((125.0..400.0).contains(&lane.distance(from)) && plan.on_road(lane) && !plan.is_water(lane), "{from}: {lane}");
                assert!(road_distance(plan, from, lane) <= leg_road_limit(&(250.0..400.0)), "{from}: {lane} a long drive");
                assert!(crate::vehicle::ai::Route::new(dir, road, lane).on_plan(plan));
            }
        }
    }

    /// Places a job may start from: the contacts, every coast, the islet.
    fn starts() -> Vec<Vec2> {
        let island = crate::city::test_island();
        let plan = &island.plan;
        let mut out = vec![island.city.garage_drop, island.contacts.teo, island.contacts.marta, plan.islet.world().center()];
        for d in Dir::ALL {
            out.extend(plan.quay_edges(d).into_iter().step_by(4).map(|e| e - d.vec() * 60.0));
        }
        out
    }

    #[test]
    fn job_legs_stay_a_sensible_drive_across_water_and_bridges() {
        let plan = &crate::city::test_island().plan;
        let mut rng = Rng::new(8);
        // The ranges the jobs use: chase, getaway, defend, the bomb's car and its drop.
        let legs = [(260.0..420.0, false), (300.0..600.0, true), (280.0..520.0, true), (160.0..300.0, false), (bomb::MIN_TRIP..bomb::MIN_TRIP + 600.0, false)];
        let (mut picks, mut within) = (0, 0);
        for from in starts() {
            for (range, sidewalk) in legs.iter().cloned() {
                for _ in 0..4 {
                    let p = if sidewalk { sidewalk_spot(plan, &mut rng, from, range.clone()) } else { lane_spot(plan, &mut rng, from, range.clone()).0 };
                    let road = road_distance(plan, from, p);
                    picks += 1;
                    within += usize::from(road <= leg_road_limit(&range));
                    // Never across the whole island, whatever the water in between.
                    assert!(road <= leg_road_limit(&range) * 1.5, "{from} -> {p}: {road:.0} by road for {range:?}");
                }
            }
        }
        assert!(within * 100 >= picks * 97, "{within} of {picks} legs within their road limit");
    }

    #[test]
    fn spots_out_of_reach_still_come_back_after_bounded_tries() {
        // Nothing lies 5000..5001 away in reach of a corner of the sea: the nearest miss, at once.
        let plan = &crate::city::test_island().plan;
        let mut rng = Rng::new(1);
        let p = sidewalk_spot(plan, &mut rng, Vec2::ZERO, 50_000.0..50_001.0);
        assert!(plan.is_land(crate::city::layout::block_of(p)) && !plan.on_road(p));
        let (lane, ..) = lane_spot(plan, &mut rng, Vec2::ZERO, 50_000.0..50_001.0);
        assert!(plan.on_road(lane));
    }
}
