//! On-foot gunplay, knockdowns, getting run over, and going down.

pub mod explosives;
pub mod police;
pub mod ray;
pub mod weapons;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use self::police::{Officer, Rival};
use self::ray::Target;
use self::explosives::ExplosiveArt;
use self::weapons::{Arsenal, Weapon, pellet_dirs};
use crate::audio::{Sfx, Sound};
use crate::camera::MainCamera;
use crate::city::{City, FootWalls, Walls};
use crate::crime::{Heat, Offense};
use crate::game::{GameRng, GameSet, dt};
use crate::hud::Toast;
use crate::jobs::Wallet;
use crate::player::{Fleeing, ForceExit, Gait, Player};
use crate::projection::{self, PPU, z};
use crate::stacking::render::{DynamicStack, Heading, WorldPos, place_on_screen};
use crate::street::{Panic, Pedestrian};
use crate::util::rng::Rng;
use crate::vehicle::physics::{CIRCLE_RADIUS, circle_vs_rect};
use crate::vehicle::damage::{Explosion, blast_falloff};
use crate::vehicle::{Car, PlayerDriven};

pub const PLAYER_HP: f32 = 100.0;
const PERSON_RADIUS: f32 = 4.0;
/// Frame index of the lying pose in every person stack.
const DOWN_FRAME: usize = 3;
/// Frame index of the airborne, limbs-flung pose (`Pose::Flail`).
const FLY_FRAME: usize = 4;
/// Upward speed of someone knocked down by a bullet: barely a hop.
const SHOT_UP: f32 = 20.0;
/// Screen lift of a gun or a chest above the ground point.
pub const CHEST: f32 = 14.0;
const DOWN_TIME: f32 = 2.5;

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ShootAt>()
            .init_resource::<Downed>()
            .init_resource::<weapons::PickupArt>()
            .init_resource::<ExplosiveArt>()
            .add_systems(PostStartup, (arm_player, weapons::spawn_caches))
            .add_systems(Update, (aim_with_mouse, weapons::switch_weapon).in_set(GameSet::Input))
            .add_systems(
                Update,
                (weapons::drop_gear, weapons::collect_pickups, weapons::collect_caches).in_set(GameSet::Rules).after(recover),
            )
            .add_systems(Update, police::officers_act.in_set(GameSet::Ai))
            .add_systems(Update, (tumble, run_over, explosives::fly_rockets, explosives::fly_grenades).chain().in_set(GameSet::Physics))
            .add_systems(
                Update,
                apply_lift.in_set(GameSet::Present).after(place_on_screen).before(crate::city::sort_around_buildings),
            )
            .add_systems(
                Update,
                (player_fire, police::deploy_officers, police::stand_down, blast_people, go_down, recover)
                    .chain()
                    .in_set(GameSet::Rules),
            )
            .add_systems(Update, fade_tracers.in_set(GameSet::Present));
    }
}

#[derive(Component, Debug)]
pub struct Health {
    pub hp: f32,
    pub max: f32,
    /// Body armour, 0..=MAX_ARMOUR; it takes two thirds of every hit while it lasts.
    pub armour: f32,
    /// Seconds since the last hit, for regeneration.
    pub since_hit: f32,
}

pub const MAX_ARMOUR: f32 = 100.0;

impl Health {
    pub fn new(max: f32) -> Self {
        Self { hp: max, max, armour: 0.0, since_hit: 0.0 }
    }

    pub fn hurt(&mut self, damage: f32) {
        let soaked = (damage * 2.0 / 3.0).min(self.armour);
        self.armour -= soaked;
        self.hp = (self.hp - (damage - soaked)).max(0.0);
        self.since_hit = 0.0;
    }
}

/// The player wants to fire at this world point.
#[derive(Message, Clone, Copy, Debug)]
pub struct ShootAt(pub Vec2);

/// A person knocked off their feet: thrown up by a hard hit, they fly
/// spinning with limbs flung out, land, slide, and lie down.
#[derive(Component, Debug)]
pub struct Knocked {
    vel: Vec2,
    spin: f32,
    ttl: f32,
    /// World units above the ground, and the upward speed.
    height: f32,
    vz: f32,
    /// The shadow under the body while it is in the air.
    shadow: Option<Entity>,
}

impl Knocked {
    fn new(vel: Vec2, up: f32, spin: f32) -> Self {
        Self { vel, spin, ttl: 30.0, height: 0.0, vz: up.max(0.0), shadow: None }
    }

    pub fn airborne(&self) -> bool {
        self.height > 0.0 || self.vz > 0.0
    }

    /// Moves the body from `pos` for `dt`: it flies under gravity, bounces
    /// off walls, and slides to a stop once down. Returns the new position.
    fn step(&mut self, pos: Vec2, dt: f32, walls: &[Rect]) -> Vec2 {
        let mut pos = pos + self.vel * dt;
        for wall in walls {
            if let Some((push, normal)) = circle_vs_rect(pos, 3.0, *wall) {
                pos += push;
                self.vel = self.vel.reflect(normal) * 0.4;
            }
        }
        if self.airborne() {
            let (height, vz, landed) = explosives::fall(self.height, self.vz, dt);
            (self.height, self.vz) = (height, vz);
            if landed {
                self.vel *= 0.7;
            }
            self.vel *= (-0.3 * dt).exp();
        } else {
            self.vel *= (-4.0 * dt).exp();
        }
        pos
    }
}

/// Screen pixels a sprite is drawn above its ground point (something in the air).
#[derive(Component, Debug, Default)]
pub struct Lift(pub f32);

fn apply_lift(mut lifted: Query<(&Lift, &mut Transform)>) {
    for (lift, mut transform) in &mut lifted {
        transform.translation.y += lift.0;
    }
}

/// How a blast throws a person standing at `pos`: velocity along the ground
/// and upward speed, harder near the center; `None` out of reach.
pub fn blast_throw(pos: Vec2, blast: &Explosion) -> Option<(Vec2, f32)> {
    let away = pos - blast.pos;
    let hit = blast_falloff(away.length(), blast.radius * 1.2);
    (hit > 0.0).then(|| (away.normalize_or_zero() * (60.0 + 120.0 * hit), 40.0 + 110.0 * hit))
}

/// How hard a blast hits the player (0..=1) and whether they were inside the
/// car that blew up (thrown out). In any other car they are safe.
pub fn player_blast(driving: Option<Entity>, pos: Vec2, blast: &Explosion) -> (f32, bool) {
    let inside = blast.car.is_some() && driving == blast.car;
    let hit = if inside {
        1.0
    } else if driving.is_none() {
        blast_falloff(pos.distance(blast.pos), blast.radius * 1.2)
    } else {
        0.0
    };
    (hit, inside)
}

/// Seconds left lying on the ground before the player is patched up.
#[derive(Resource, Default)]
pub struct Downed(pub Option<f32>);

/// A short-lived tracer or muzzle flash sprite.
#[derive(Component)]
struct Tracer {
    ttl: f32,
    life: f32,
}

/// A person in the line of fire, and whether they shoot back (officer) and are gang (rival).
type Shootable<'a> = (Entity, &'a WorldPos, Has<Officer>, Has<Rival>);

/// Everyone a bullet or a car can knock down (not the player).
type PersonFilter = (Or<(With<Pedestrian>, With<Fleeing>, With<Officer>)>, Without<Knocked>, Without<Player>);

fn arm_player(mut commands: Commands, player: Single<Entity, With<Player>>) {
    commands.entity(*player).insert((Health::new(PLAYER_HP), Arsenal::starting()));
}

fn aim_with_mouse(
    buttons: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut shots: MessageWriter<ShootAt>,
) {
    if !buttons.pressed(MouseButton::Left) {
        return;
    }
    let (camera, transform) = *camera;
    if let Some(cursor) = window.cursor_position()
        && let Ok(screen) = camera.viewport_to_world_2d(transform, cursor)
    {
        // Aim at chest height: the cursor marks a body, not the ground under it.
        shots.write(ShootAt(projection::from_screen(screen - Vec2::Y * CHEST)));
    }
}

/// Knocks a person over with `vel` along the ground and `up` speed into the
/// air; they stop whatever they were doing.
pub fn knock_down(commands: &mut Commands, entity: Entity, vel: Vec2, up: f32, rng: &mut Rng) {
    commands
        .entity(entity)
        .remove::<(Pedestrian, Fleeing, Officer, Gait)>()
        .insert((Knocked::new(vel, up, rng.range_f32(-9.0, 9.0)), Lift(0.0)));
}

/// Spawns a tracer line between two world points at chest height, and a flash at the muzzle.
pub fn spawn_tracer(commands: &mut Commands, from: Vec2, to: Vec2, color: Color) {
    let a = projection::to_screen(from) + Vec2::Y * CHEST;
    let b = projection::to_screen(to) + Vec2::Y * CHEST;
    let along = b - a;
    commands.spawn((
        Sprite::from_color(color, Vec2::new(along.length().max(1.0), 1.0)),
        Transform::from_translation(((a + b) / 2.0).extend(z::RAIN - 1.0))
            .with_rotation(Quat::from_rotation_z(along.y.atan2(along.x))),
        Tracer { ttl: 0.07, life: 0.07 },
    ));
    commands.spawn((
        Sprite::from_color(Color::srgb(4.0, 3.2, 1.6), Vec2::splat(3.0)),
        Transform::from_translation((a + along.normalize_or_zero() * 3.0).extend(z::RAIN - 0.9)),
        Tracer { ttl: 0.05, life: 0.05 },
    ));
}

#[allow(clippy::too_many_arguments)]
fn player_fire(
    mut commands: Commands,
    time: Res<Time>,
    mut cooldown: Local<f32>,
    mut requests: MessageReader<ShootAt>,
    (downed, mut toast, art): (Res<Downed>, ResMut<Toast>, Res<ExplosiveArt>),
    walls: Res<Walls>,
    mut rng: ResMut<GameRng>,
    player: Single<(&Player, &WorldPos, &mut Heading, &mut Arsenal)>,
    people: Query<Shootable, PersonFilter>,
    mut officers: Query<&mut Officer>,
    mut cars: Query<(Entity, &mut Car), Without<PlayerDriven>>,
    mut writers: (MessageWriter<Offense>, MessageWriter<Panic>, MessageWriter<Sfx>),
) {
    *cooldown -= dt(&time);
    let Some(ShootAt(aim)) = requests.read().last().copied() else { return };
    let (player, pos, mut heading, mut arsenal) = player.into_inner();
    if player.driving.is_some() || downed.0.is_some() || *cooldown > 0.0 {
        return;
    }
    let Some(dir) = (aim - pos.0).try_normalize() else { return };
    let Some(weapon) = arsenal.take_shot() else {
        *cooldown = 0.5;
        toast.show_once("Out of ammo. Q to switch.");
        return;
    };
    let spec = weapon.spec();
    *cooldown = spec.interval;
    heading.0 = dir.to_angle();
    let origin = pos.0 + dir * 4.0;
    let (offenses, panic, sfx) = &mut writers;
    match weapon {
        Weapon::Rocket => {
            explosives::launch_rocket(&mut commands, &art, origin, aim, spec.range);
            sfx.write(Sfx { sound: Sound::Launch, pos: origin, loudness: 1.0 });
            offenses.write(Offense(0.3));
            panic.write(Panic { pos: origin, radius: 150.0 });
            return;
        }
        Weapon::Grenade => {
            explosives::throw_grenade(&mut commands, &art, origin, aim);
            offenses.write(Offense(0.2));
            return;
        }
        _ => {}
    }

    #[derive(Clone, Copy)]
    enum Hit {
        /// A person; whether they shoot back (an officer or a rival).
        Person(Entity, bool),
        Car(Entity),
    }
    let rivals: Vec<Entity> = people.iter().filter(|p| p.3).map(|p| p.0).collect();
    let mut targets: Vec<Target<Hit>> = people
        .iter()
        .map(|(e, p, officer, _)| Target { id: Hit::Person(e, officer), center: p.0, radius: PERSON_RADIUS })
        .collect();
    for (e, car) in &cars {
        targets.extend(car.state.circles().into_iter().map(|c| Target { id: Hit::Car(e), center: c, radius: CIRCLE_RADIUS }));
    }
    let mut knocked = Vec::new();
    let mut hit_rival = false;
    for pellet in pellet_dirs(dir, &spec, &mut rng.0) {
        let (distance, hit) = ray::cast(origin, pellet, spec.range, &walls.0.along(origin, pellet, spec.range), &targets);
        let shove = pellet * (60.0 + spec.damage * 1.5);
        match hit {
            Some(Hit::Person(entity, true)) => {
                if let Ok(mut officer) = officers.get_mut(entity) {
                    officer.hp -= spec.damage;
                    if officer.hp <= 0.0 && !knocked.contains(&entity) {
                        knock_down(&mut commands, entity, shove, SHOT_UP, &mut rng.0);
                        knocked.push(entity);
                    }
                }
                if rivals.contains(&entity) {
                    hit_rival = true;
                } else {
                    offenses.write(Offense(1.5 / spec.pellets as f32));
                }
            }
            Some(Hit::Person(entity, false)) => {
                if !knocked.contains(&entity) {
                    knock_down(&mut commands, entity, shove, SHOT_UP, &mut rng.0);
                    knocked.push(entity);
                    offenses.write(Offense(1.0));
                }
            }
            Some(Hit::Car(entity)) => {
                if let Ok((_, mut car)) = cars.get_mut(entity) {
                    car.health = (car.health - spec.damage * 0.3).max(0.0);
                }
            }
            None => {}
        }
        spawn_tracer(&mut commands, origin, origin + pellet * distance, Color::srgb(3.0, 2.4, 1.2));
    }
    // A gang fight on their own turf: nobody calls it in.
    let gang_fight = hit_rival || people.iter().any(|(_, p, _, rival)| rival && p.0.distance(pos.0) < 200.0);
    if !gang_fight {
        offenses.write(Offense(0.2));
    }
    panic.write(Panic { pos: origin, radius: 150.0 });
    sfx.write(Sfx { sound: Sound::Gunshot, pos: origin, loudness: 1.0 });
}

type Body<'a> = (Entity, &'a mut Knocked, &'a mut WorldPos, &'a mut Heading, &'a mut DynamicStack, &'a mut Lift);

fn tumble(
    mut commands: Commands,
    time: Res<Time>,
    walls: Res<FootWalls>,
    art: Res<ExplosiveArt>,
    mut bodies: Query<Body>,
    mut shadows: Query<&mut WorldPos, (With<explosives::Marker>, Without<Knocked>)>,
) {
    let dt = dt(&time);
    for (entity, mut body, mut pos, mut heading, mut stack, mut lift) in &mut bodies {
        body.ttl -= dt;
        if body.ttl <= 0.0 {
            if let Some(shadow) = body.shadow.take() {
                commands.entity(shadow).despawn();
            }
            commands.entity(entity).despawn();
            continue;
        }
        let speed = body.vel.length();
        let flying = body.airborne();
        let near = walls.0.around(pos.0, speed * dt + 8.0);
        pos.0 = body.step(pos.0, dt, &near);
        // Spinning freely in the air, dragged round by the slide on the ground.
        heading.0 += body.spin * if flying { 0.8 } else { (speed / 90.0).min(1.0) } * dt;
        stack.frame = if body.airborne() { FLY_FRAME } else { DOWN_FRAME };
        lift.0 = (body.height * PPU).round();
        match (body.airborne() && body.height > 1.0, body.shadow) {
            (true, None) => body.shadow = Some(commands.spawn(art.shadow_at(pos.0)).id()),
            (true, Some(shadow)) => {
                if let Ok(mut at) = shadows.get_mut(shadow) {
                    at.0 = pos.0;
                }
            }
            (false, Some(shadow)) => {
                commands.entity(shadow).despawn();
                body.shadow = None;
            }
            (false, None) => {}
        }
    }
}

/// Fast cars knock people over; the player on foot gets hurt.
#[allow(clippy::too_many_arguments)]
fn run_over(
    mut commands: Commands,
    mut rng: ResMut<GameRng>,
    cars: Query<(&Car, Has<PlayerDriven>)>,
    people: Query<(Entity, &WorldPos), PersonFilter>,
    player: Single<(&Player, &mut WorldPos, &mut Health), Without<Knocked>>,
    mut offenses: MessageWriter<Offense>,
    mut panic: MessageWriter<Panic>,
    mut sfx: MessageWriter<Sfx>,
) {
    let (player, mut player_pos, mut health) = player.into_inner();
    let reach = CIRCLE_RADIUS + 3.0;
    for (car, by_player) in &cars {
        let speed = car.state.vel.length();
        if speed < 25.0 {
            continue;
        }
        let touches = |p: Vec2| car.state.circles().into_iter().any(|c| c.distance(p) < reach);
        for (entity, pos) in &people {
            if touches(pos.0) {
                let side = (pos.0 - car.state.pos).normalize_or_zero() * 40.0;
                // Faster cars throw people higher.
                knock_down(&mut commands, entity, car.state.vel * 0.8 + side, (speed * 0.45).min(140.0), &mut rng.0);
                sfx.write(Sfx { sound: Sound::Crash, pos: pos.0, loudness: 0.35 });
                panic.write(Panic { pos: pos.0, radius: 90.0 });
                if by_player {
                    offenses.write(Offense(0.8));
                }
            }
        }
        if player.driving.is_none() && !by_player && touches(player_pos.0) && health.since_hit > 0.6 {
            health.hurt(speed * 0.3);
            let shove = (player_pos.0 - car.state.pos).normalize_or_zero() * 10.0;
            player_pos.0 += shove;
        }
    }
}

/// Something blew up: people nearby are thrown through the air; the player
/// on foot nearby, or still inside the car that blew up, gets hurt (and thrown out).
#[allow(clippy::too_many_arguments)]
fn blast_people(
    mut commands: Commands,
    mut rng: ResMut<GameRng>,
    mut blasts: MessageReader<Explosion>,
    people: Query<(Entity, &WorldPos), PersonFilter>,
    player: Single<(&Player, &WorldPos, &mut Health)>,
    mut exits: MessageWriter<ForceExit>,
    mut panic: MessageWriter<Panic>,
) {
    let (player, player_pos, mut health) = player.into_inner();
    for blast in blasts.read() {
        panic.write(Panic { pos: blast.pos, radius: 220.0 });
        for (entity, pos) in &people {
            if let Some((vel, up)) = blast_throw(pos.0, blast) {
                knock_down(&mut commands, entity, vel, up, &mut rng.0);
            }
        }
        let (hit, inside) = player_blast(player.driving, player_pos.0, blast);
        if hit > 0.0 {
            health.hurt(75.0 * hit);
        }
        if inside {
            exits.write(ForceExit);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn go_down(
    time: Res<Time>,
    heat: Res<Heat>,
    mut downed: ResMut<Downed>,
    mut toast: ResMut<Toast>,
    mut exits: MessageWriter<ForceExit>,
    player: Single<&mut Health, With<Player>>,
) {
    let mut health = player.into_inner();
    health.since_hit += dt(&time);
    if downed.0.is_some() {
        return;
    }
    if health.hp <= 0.0 {
        downed.0 = Some(DOWN_TIME);
        exits.write(ForceExit);
        toast.show("You're down...");
        info!("player went down");
    } else if heat.level <= 0.0 && health.since_hit > 6.0 {
        health.hp = (health.hp + 4.0 * dt(&time)).min(health.max);
    }
}

/// Cash kept after being patched up.
pub fn after_clinic(cash: i32) -> (i32, i32) {
    let bill = (cash * 3 / 10).max(200).min(cash);
    (cash - bill, bill)
}

#[allow(clippy::too_many_arguments)]
fn recover(
    mut commands: Commands,
    time: Res<Time>,
    city: Res<City>,
    mut downed: ResMut<Downed>,
    mut heat: ResMut<Heat>,
    mut wallet: ResMut<Wallet>,
    mut toast: ResMut<Toast>,
    player: Single<(Entity, &mut Health, &mut WorldPos, &mut DynamicStack), With<Player>>,
    officers: Query<Entity, With<Officer>>,
) {
    let Some(left) = downed.0.as_mut() else { return };
    let (entity, mut health, mut pos, mut stack) = player.into_inner();
    stack.frame = DOWN_FRAME;
    *left -= dt(&time);
    if *left > 0.0 {
        return;
    }
    downed.0 = None;
    health.hp = health.max;
    heat.level = 0.0;
    pos.0 = city.0.player_start;
    stack.frame = 0;
    // Gone down in the water: they wake up dry.
    commands.entity(entity).remove::<crate::player::Swimming>();
    let (cash, bill) = after_clinic(wallet.cash);
    wallet.cash = cash;
    toast.show(format!("Patched up at the clinic  -${bill}"));
    info!("player patched up, paid ${bill}");
    for officer in &officers {
        commands.entity(officer).despawn();
    }
}

fn fade_tracers(mut commands: Commands, time: Res<Time>, mut tracers: Query<(Entity, &mut Tracer, &mut Sprite)>) {
    for (entity, mut tracer, mut sprite) in &mut tracers {
        tracer.ttl -= time.delta_secs();
        if tracer.ttl <= 0.0 {
            commands.entity(entity).despawn();
        } else {
            sprite.color.set_alpha(tracer.ttl / tracer.life);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_never_goes_negative_and_resets_regen() {
        let mut health = Health::new(100.0);
        health.since_hit = 9.0;
        health.hurt(130.0);
        assert_eq!((health.hp, health.since_hit), (0.0, 0.0));
    }

    #[test]
    fn armour_soaks_two_thirds_of_a_hit_until_it_runs_out() {
        let mut health = Health::new(100.0);
        health.armour = 20.0;
        health.hurt(15.0);
        assert_eq!((health.hp, health.armour), (95.0, 10.0));
        health.hurt(30.0);
        assert_eq!((health.hp, health.armour), (75.0, 0.0), "armour gives what it has left");
        health.hurt(10.0);
        assert_eq!(health.hp, 65.0);
    }

    /// Flies a body until it has landed for good; returns the highest point.
    fn flight(mut body: Knocked) -> f32 {
        let mut top: f32 = 0.0;
        let mut pos = Vec2::ZERO;
        for _ in 0..300 {
            pos = body.step(pos, 1.0 / 60.0, &[]);
            top = top.max(body.height);
        }
        assert!(!body.airborne(), "still in the air");
        top
    }

    #[test]
    fn a_thrown_body_rises_then_lands_and_stays_down() {
        let mut body = Knocked::new(Vec2::new(80.0, 0.0), 120.0, 3.0);
        let dt = 1.0 / 60.0;
        let mut pos = body.step(Vec2::ZERO, dt, &[]);
        assert!(body.height > 0.0 && body.airborne(), "off the ground");
        let mut rising = true;
        let mut frames = 1;
        while body.airborne() {
            let before = body.height;
            pos = body.step(pos, dt, &[]);
            if body.height < before {
                rising = false;
            }
            assert!(rising || body.height <= before || body.height < 5.0, "only a small bounce after the fall");
            frames += 1;
            assert!(frames < 200, "never landed");
        }
        assert!(!rising, "it came down");
        let landed = pos;
        for _ in 0..120 {
            pos = body.step(pos, dt, &[]);
            assert_eq!((body.height, body.vz), (0.0, 0.0), "stays on the ground");
        }
        assert!(pos.x > landed.x, "slides on after landing");
        assert!(body.vel.length() < 1.0, "and stops");
    }

    #[test]
    fn harder_hits_throw_higher_and_a_gunshot_keeps_them_low() {
        let blast = Explosion { pos: Vec2::ZERO, radius: 48.0, car: None };
        let (near_vel, near_up) = blast_throw(Vec2::new(6.0, 0.0), &blast).unwrap();
        let (far_vel, far_up) = blast_throw(Vec2::new(40.0, 0.0), &blast).unwrap();
        assert!(near_vel.length() > far_vel.length() && near_vel.x > 0.0);
        let (near, far) = (flight(Knocked::new(near_vel, near_up, 0.0)), flight(Knocked::new(far_vel, far_up, 0.0)));
        assert!(near > far && far > 0.0, "{near} vs {far}");
        assert!(near < 45.0, "not over the rooftops: {near}");
        let shot = flight(Knocked::new(Vec2::new(110.0, 0.0), SHOT_UP, 0.0));
        assert!(shot < 1.0, "a gunshot barely lifts them: {shot}");
    }

    #[test]
    fn bodies_bounce_off_walls_and_never_end_up_inside() {
        let wall = Rect::new(30.0, -100.0, 200.0, 100.0);
        for dt in [1.0 / 60.0, 1.0 / 30.0] {
            let mut body = Knocked::new(Vec2::new(450.0, 60.0), 150.0, 5.0);
            let mut pos = Vec2::ZERO;
            for _ in 0..120 {
                pos = body.step(pos, dt, &[wall]);
                assert!(circle_vs_rect(pos, 2.9, wall).is_none(), "inside the wall at {pos}");
            }
            assert!(pos.x < 30.0, "came back off the wall: {pos}");
        }
    }

    #[test]
    fn an_explosion_without_a_car_still_hurts_people_and_the_player() {
        let blast = Explosion { pos: Vec2::new(100.0, 100.0), radius: 48.0, car: None };
        assert!(blast_throw(Vec2::new(110.0, 100.0), &blast).is_some());
        assert!(blast_throw(Vec2::new(300.0, 100.0), &blast).is_none());
        let (hit, inside) = player_blast(None, Vec2::new(110.0, 100.0), &blast);
        assert!(hit > 0.5 && !inside, "on foot nearby: hurt, nothing to be thrown out of");
        let car = Entity::from_raw_u32(5).unwrap();
        assert_eq!(player_blast(Some(car), Vec2::new(100.0, 100.0), &blast), (0.0, false), "safe in another car");
        // A car blowing up still throws its driver out.
        let wreck = Explosion { car: Some(car), ..blast };
        assert_eq!(player_blast(Some(car), Vec2::new(100.0, 100.0), &wreck), (1.0, true));
    }

    #[test]
    fn the_clinic_bill_never_exceeds_the_wallet() {
        assert_eq!(after_clinic(1000), (700, 300));
        assert_eq!(after_clinic(150), (0, 150));
        assert_eq!(after_clinic(0), (0, 0));
    }
}
