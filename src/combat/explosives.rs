//! Rockets and grenades: projectiles you can see in flight, explosions that
//! go off anywhere, and a rocket that brings the helicopter down.

use bevy::prelude::*;

use super::ray::{self, Target};
use super::{Lift, PERSON_RADIUS, PersonFilter};
use crate::art::textures;
use crate::city::Walls;
use crate::game::{GameRng, dt};
use crate::heli::{self, Helicopter};
use crate::projection::{self, PPU, z};
use crate::stacking::render::{Depth, WorldPos};
use crate::street::Panic;
use crate::vehicle::damage::{Blasts, Burning, Explosion, Wrecked};
use crate::vehicle::physics::{CIRCLE_RADIUS, circle_vs_rect};
use crate::vehicle::Car;

/// World units per second.
pub const ROCKET_SPEED: f32 = 280.0;
pub const ROCKET_BLAST: f32 = 46.0;
pub const GRENADE_BLAST: f32 = 50.0;
/// Seconds from the throw until a grenade goes off.
pub const FUSE: f32 = 1.6;
/// The furthest a grenade can be thrown.
pub const THROW_RANGE: f32 = 140.0;
/// World units per second squared, for grenades and thrown bodies.
pub const GRAVITY: f32 = 320.0;
/// A rocket passing this close to the helicopter's ground point hits it.
pub const HELI_HIT: f32 = 30.0;
/// Heat for setting off a blast.
const BLAST_HEAT: f32 = 1.5;
/// Rockets fly at chest height (screen pixels).
const ROCKET_LIFT: f32 = super::CHEST;
const SMOKE_EVERY: f32 = 0.018;

/// A rocket in flight along a straight line on the ground plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub pos: Vec2,
    pub dir: Vec2,
    /// World units left before it bursts on its own (at the aim point or at
    /// the end of its range).
    pub left: f32,
}

impl Flight {
    /// A rocket from `from` toward `aim`, bursting at the aim point or after
    /// `range`, whichever comes first.
    pub fn launch(from: Vec2, aim: Vec2, range: f32) -> Option<Self> {
        let dir = (aim - from).try_normalize()?;
        Some(Self { pos: from, dir, left: from.distance(aim).min(range) })
    }

    /// Flies for `dt`. Returns where it bursts and what it hit (`None` for a
    /// wall or the end of its flight), or `None` while it keeps flying.
    pub fn step<T: Copy>(&mut self, dt: f32, walls: &[Rect], targets: &[Target<T>]) -> Option<(Vec2, Option<T>)> {
        // Already inside something (fired from right under the helicopter,
        // or point blank into a car): it bursts there.
        if let Some(inside) = targets.iter().find(|t| t.center.distance(self.pos) <= t.radius) {
            return Some((self.pos, Some(inside.id)));
        }
        let reach = (ROCKET_SPEED * dt).min(self.left);
        let (distance, hit) = ray::cast(self.pos, self.dir, reach, walls, targets);
        if hit.is_some() || distance < reach || self.left <= reach {
            // Burst just short of a wall, not inside it.
            let back = if hit.is_none() && distance < reach { 1.0 } else { 0.0 };
            return Some((self.pos + self.dir * (distance - back).max(0.0), hit));
        }
        self.pos += self.dir * reach;
        self.left -= reach;
        None
    }
}

/// A thrown grenade: it flies in an arc, bounces, rolls, and goes off when
/// its fuse runs out. `height` is in world units above the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lob {
    pub pos: Vec2,
    pub vel: Vec2,
    pub height: f32,
    pub vz: f32,
    pub fuse: f32,
}

/// Seconds in the air for a throw of `distance`: longer throws fly longer.
pub fn flight_time(distance: f32) -> f32 {
    0.4 + distance.min(THROW_RANGE) / 350.0
}

/// The top of the arc for a throw of `distance`.
pub fn arc_peak(distance: f32) -> f32 {
    let t = flight_time(distance);
    GRAVITY * t * t / 8.0
}

impl Lob {
    /// A grenade thrown from `from` to land on `to` (no further than
    /// `THROW_RANGE`).
    pub fn throw(from: Vec2, to: Vec2) -> Self {
        let gap = (to - from).clamp_length_max(THROW_RANGE);
        let t = flight_time(gap.length());
        Self { pos: from, vel: gap / t, height: 0.0, vz: GRAVITY * t / 2.0, fuse: FUSE }
    }

    pub fn airborne(&self) -> bool {
        self.height > 0.0 || self.vz > 0.0
    }

    /// Advances by `dt`; true once the fuse has run out.
    pub fn step(&mut self, dt: f32, walls: &[Rect]) -> bool {
        self.fuse -= dt;
        self.pos += self.vel * dt;
        for wall in walls {
            if let Some((push, normal)) = circle_vs_rect(self.pos, 1.5, *wall) {
                self.pos += push;
                self.vel = self.vel.reflect(normal) * 0.5;
            }
        }
        if self.airborne() {
            let (height, vz, landed) = fall(self.height, self.vz, dt);
            (self.height, self.vz) = (height, vz);
            if landed {
                // Each bounce loses most of the throw: it stops near where it lands.
                self.vel *= 0.3;
            }
        } else {
            self.vel *= (-8.0 * dt).exp();
        }
        self.fuse <= 0.0
    }
}

/// One step of a fall under gravity from `height` with upward speed `vz`.
/// Hitting the ground bounces a fast fall back up a little and stops a slow
/// one. Returns the new height and speed and whether it hit the ground.
pub fn fall(height: f32, vz: f32, dt: f32) -> (f32, f32, bool) {
    let next = height + vz * dt - 0.5 * GRAVITY * dt * dt;
    let vz = vz - GRAVITY * dt;
    if next > 0.0 {
        return (next, vz, false);
    }
    let bounce = if vz < -70.0 { -vz * 0.3 } else { 0.0 };
    (0.0, bounce, true)
}

#[derive(Resource)]
pub struct ExplosiveArt {
    shadow: Handle<Image>,
    glow: Handle<Image>,
}

impl FromWorld for ExplosiveArt {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        Self {
            shadow: images.add(textures::ground_shadow(3.0 * PPU, 0.7).to_image()),
            glow: images.add(textures::light_pool(14.0 * PPU, [255, 150, 60], 0.55).to_image()),
        }
    }
}

impl ExplosiveArt {
    /// A small shadow on the ground under something in the air.
    pub fn shadow_at(&self, pos: Vec2) -> impl Bundle + use<> {
        (Marker, WorldPos(pos), Depth::Fixed(z::LIGHT + 0.6), Sprite::from_image(self.shadow.clone()), Transform::default())
    }
}

/// A shadow (and glow) on the ground under something in the air.
#[derive(Component)]
pub struct Marker;

#[derive(Component)]
pub struct Rocket {
    flight: Flight,
    smoke_in: f32,
    /// Its shadow and glow on the ground.
    marker: Entity,
}

#[derive(Component)]
pub struct Grenade {
    lob: Lob,
    marker: Entity,
}

/// The blinking light on a grenade.
#[derive(Component)]
pub struct Blink;

/// The bright streak of a rocket, `dir` (world) turned to screen.
fn rocket_turn(dir: Vec2) -> Quat {
    let screen = projection::to_screen_exact(dir);
    Quat::from_rotation_z(screen.y.atan2(screen.x))
}

pub fn launch_rocket(commands: &mut Commands, art: &ExplosiveArt, from: Vec2, aim: Vec2, range: f32) {
    let Some(flight) = Flight::launch(from, aim, range) else { return };
    let marker = commands.spawn(art.shadow_at(from)).with_child((
        Sprite { image: art.glow.clone(), color: Color::srgba(1.0, 1.0, 1.0, 0.8), ..default() },
        Transform::from_xyz(0.0, 0.0, 0.05),
    )).id();
    commands
        .spawn((
            Rocket { flight, smoke_in: 0.0, marker },
            WorldPos(from),
            Depth::Sorted,
            Lift(ROCKET_LIFT),
            Sprite::from_color(Color::srgb(6.0, 3.6, 1.4), Vec2::new(6.0, 3.0)),
            Transform::from_rotation(rocket_turn(flight.dir)),
            Name::new("rocket"),
        ))
        // A dark body behind the glowing tip.
        .with_child((Sprite::from_color(Color::srgb(0.3, 0.34, 0.26), Vec2::new(7.0, 3.0)), Transform::from_xyz(-6.0, 0.0, -0.01)));
    info!("rocket: launched from {from:.0} toward {aim:.0}");
}

pub fn throw_grenade(commands: &mut Commands, art: &ExplosiveArt, from: Vec2, to: Vec2) {
    let lob = Lob::throw(from, to);
    let marker = commands.spawn(art.shadow_at(from)).id();
    commands
        .spawn((
            Grenade { lob, marker },
            WorldPos(from),
            Depth::Sorted,
            Lift(0.0),
            Sprite::from_color(models_outline(), Vec2::new(6.0, 7.0)),
            Transform::default(),
            Name::new("grenade"),
        ))
        .with_children(|g| {
            // Olive body with a lit edge, a steel cap, and the fuse light on top.
            g.spawn((Sprite::from_color(Color::srgb(0.46, 0.56, 0.3), Vec2::new(4.0, 4.0)), Transform::from_xyz(0.0, -0.5, 0.01)));
            g.spawn((Sprite::from_color(Color::srgb(0.7, 0.8, 0.48), Vec2::new(1.0, 2.0)), Transform::from_xyz(-1.5, 0.0, 0.02)));
            g.spawn((Sprite::from_color(Color::srgb(0.62, 0.64, 0.7), Vec2::new(2.0, 1.0)), Transform::from_xyz(0.0, 2.0, 0.02)));
            g.spawn((Sprite::from_color(Color::srgb(6.0, 0.6, 0.3), Vec2::new(2.0, 2.0)), Transform::from_xyz(1.0, 3.0, 0.03), Blink));
        });
    info!("grenade: thrown from {from:.0} toward {to:.0}, lands {:.0} away", from.distance(to).min(THROW_RANGE));
}

fn models_outline() -> Color {
    let [r, g, b, _] = crate::art::models::palette::OUTLINE;
    Color::srgb_u8(r, g, b)
}

#[derive(Clone, Copy, Debug)]
enum Hit {
    Person,
    Car(Entity),
    Heli(Entity),
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn fly_rockets(
    mut commands: Commands,
    time: Res<Time>,
    walls: Res<Walls>,
    mut rng: ResMut<GameRng>,
    mut blasts: Blasts,
    mut rockets: Query<(Entity, &mut Rocket, &mut WorldPos)>,
    mut markers: Query<&mut WorldPos, (With<Marker>, Without<Rocket>, Without<Grenade>)>,
    people: Query<&WorldPos, (PersonFilter, Without<Marker>, Without<Rocket>)>,
    mut cars: Query<(Entity, &mut Car, Has<Burning>, Has<Wrecked>)>,
    mut helis: Query<(Entity, &mut Helicopter)>,
) {
    if rockets.is_empty() {
        return;
    }
    let dt = dt(&time);
    let mut targets: Vec<Target<Hit>> = people.iter().map(|p| Target { id: Hit::Person, center: p.0, radius: PERSON_RADIUS }).collect();
    for (e, car, _, _) in &cars {
        targets.extend(car.state.circles().into_iter().map(|c| Target { id: Hit::Car(e), center: c, radius: CIRCLE_RADIUS }));
    }
    targets.extend(helis.iter().filter(|(_, h)| !h.falling()).map(|(e, h)| Target { id: Hit::Heli(e), center: h.ground, radius: HELI_HIT }));
    for (entity, mut rocket, mut pos) in &mut rockets {
        rocket.smoke_in -= dt;
        while rocket.smoke_in <= 0.0 {
            rocket.smoke_in += SMOKE_EVERY;
            let at = projection::to_screen(pos.0) + Vec2::new(rng.0.range_f32(-1.0, 1.0), ROCKET_LIFT + rng.0.range_f32(-1.0, 1.0));
            blasts.puff(&mut commands, at, rng.0.range_f32(0.55, 0.8), Vec2::new(rng.0.range_f32(-4.0, 4.0), 6.0));
        }
        let near = walls.0.along(rocket.flight.pos, rocket.flight.dir, ROCKET_SPEED * dt + 2.0);
        let Some((at, hit)) = rocket.flight.step(dt, &near, &targets) else {
            pos.0 = rocket.flight.pos;
            if let Ok(mut marker) = markers.get_mut(rocket.marker) {
                marker.0 = pos.0;
            }
            continue;
        };
        commands.entity(entity).despawn();
        commands.entity(rocket.marker).despawn();
        match hit {
            Some(Hit::Heli(e)) => {
                if let Ok((_, mut heli)) = helis.get_mut(e) {
                    heli.shoot_down();
                    blasts.flash(&mut commands, &mut rng.0, heli.ground, heli::ALTITUDE, 3.0);
                    info!("rocket: hit the helicopter over {:.0}", heli.ground);
                }
                continue;
            }
            Some(Hit::Car(e)) => {
                // A direct hit sets the car off right away.
                if let Ok((_, mut car, burning, wrecked)) = cars.get_mut(e)
                    && !burning
                    && !wrecked
                {
                    car.health = 0.0;
                    commands.entity(e).insert(Burning(0.25));
                }
                info!("rocket: hit a car at {at:.0}");
            }
            Some(Hit::Person) => info!("rocket: hit a person at {at:.0}"),
            None => info!("rocket: burst at {at:.0}"),
        }
        blasts.set_off(&mut commands, &mut rng.0, Explosion { pos: at, radius: ROCKET_BLAST, car: None }, BLAST_HEAT);
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn fly_grenades(
    mut commands: Commands,
    time: Res<Time>,
    walls: Res<Walls>,
    mut rng: ResMut<GameRng>,
    mut blasts: Blasts,
    mut grenades: Query<(Entity, &mut Grenade, &mut WorldPos, &mut Lift, &Children)>,
    mut markers: Query<&mut WorldPos, (With<Marker>, Without<Grenade>)>,
    mut blinks: Query<&mut Visibility, With<Blink>>,
    mut panic: MessageWriter<Panic>,
) {
    let dt = dt(&time);
    for (entity, mut grenade, mut pos, mut lift, children) in &mut grenades {
        let was_airborne = grenade.lob.airborne();
        let near = walls.0.around(grenade.lob.pos, grenade.lob.vel.length() * dt + 6.0);
        let gone_off = grenade.lob.step(dt, &near);
        pos.0 = grenade.lob.pos;
        lift.0 = (grenade.lob.height * PPU).round();
        if let Ok(mut marker) = markers.get_mut(grenade.marker) {
            marker.0 = pos.0;
        }
        if was_airborne && !grenade.lob.airborne() {
            info!("grenade: landed at {:.0}", pos.0);
            panic.write(Panic { pos: pos.0, radius: 60.0 });
        }
        // Blinks faster as the fuse runs down.
        let rate = 4.0 + (FUSE - grenade.lob.fuse) * 10.0;
        let on = ((grenade.lob.fuse * rate) as i32) % 2 == 0;
        for child in children.iter() {
            if let Ok(mut visibility) = blinks.get_mut(child) {
                *visibility = if on { Visibility::Inherited } else { Visibility::Hidden };
            }
        }
        if gone_off {
            commands.entity(entity).despawn();
            commands.entity(grenade.marker).despawn();
            info!("grenade: went off at {:.0}", pos.0);
            blasts.set_off(&mut commands, &mut rng.0, Explosion { pos: pos.0, radius: GRENADE_BLAST, car: None }, BLAST_HEAT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fly<T: Copy>(mut rocket: Flight, walls: &[Rect], targets: &[Target<T>]) -> (Vec2, Option<T>, usize) {
        for frame in 0..1000 {
            if let Some((at, hit)) = rocket.step(1.0 / 60.0, walls, targets) {
                return (at, hit, frame);
            }
        }
        panic!("the rocket never burst");
    }

    #[test]
    fn a_rocket_flies_at_its_speed_until_something_stops_it() {
        let mut rocket = Flight::launch(Vec2::ZERO, Vec2::new(200.0, 0.0), 300.0).unwrap();
        assert_eq!(rocket.step::<u8>(0.1, &[], &[]), None);
        assert!(rocket.pos.distance(Vec2::new(ROCKET_SPEED * 0.1, 0.0)) < 1e-3);
        assert!((rocket.left - (200.0 - ROCKET_SPEED * 0.1)).abs() < 1e-3);
        assert!(Flight::launch(Vec2::ONE, Vec2::ONE, 100.0).is_none(), "no aim, no rocket");
    }

    #[test]
    fn a_rocket_bursts_at_the_aim_point_or_the_end_of_its_range() {
        let (at, hit, frames) = fly::<u8>(Flight::launch(Vec2::ZERO, Vec2::new(120.0, 0.0), 300.0).unwrap(), &[], &[]);
        assert!(at.distance(Vec2::new(120.0, 0.0)) < 1e-3 && hit.is_none());
        assert!(frames as f32 / 60.0 <= 120.0 / ROCKET_SPEED + 0.02, "not before it gets there");
        let (at, _, _) = fly::<u8>(Flight::launch(Vec2::ZERO, Vec2::new(0.0, 900.0), 300.0).unwrap(), &[], &[]);
        assert!(at.distance(Vec2::new(0.0, 300.0)) < 1e-3, "max range: {at}");
    }

    #[test]
    fn a_rocket_bursts_on_the_first_wall_or_target_in_its_way() {
        let rocket = Flight::launch(Vec2::ZERO, Vec2::new(250.0, 0.0), 300.0).unwrap();
        let wall = Rect::new(100.0, -20.0, 140.0, 20.0);
        let (at, hit, _) = fly::<u8>(rocket, &[wall], &[]);
        assert!(hit.is_none() && at.x < 100.0 && at.x > 97.0, "short of the wall: {at}");
        let person = Target { id: 1u8, center: Vec2::new(60.0, 2.0), radius: 4.0 };
        let car = Target { id: 2u8, center: Vec2::new(80.0, 0.0), radius: 6.5 };
        let (at, hit, _) = fly(rocket, &[wall], &[car, person]);
        assert_eq!(hit, Some(1), "the nearest one");
        assert!(at.x < 60.0 && at.x > 55.0);
        let behind = Target { id: 3u8, center: Vec2::new(-40.0, 0.0), radius: 4.0 };
        assert_eq!(fly(rocket, &[], &[behind]).1, None, "nothing behind the launcher is hit");
    }

    #[test]
    fn a_rocket_hits_the_helicopter_only_near_its_ground_point() {
        let rocket = Flight::launch(Vec2::ZERO, Vec2::new(250.0, 0.0), 300.0).unwrap();
        let heli = |off: f32| Target { id: 9u8, center: Vec2::new(150.0, off), radius: HELI_HIT };
        assert_eq!(fly(rocket, &[], &[heli(25.0)]).1, Some(9));
        assert_eq!(fly(rocket, &[], &[heli(40.0)]).1, None);
        // Fired from right under it, at a point under it.
        let under = Flight::launch(Vec2::new(140.0, 0.0), Vec2::new(150.0, 5.0), 300.0).unwrap();
        assert_eq!(fly(under, &[], &[heli(0.0)]).1, Some(9));
    }

    /// Throws and flies until the first landing; returns (landing point, highest point).
    fn first_landing(from: Vec2, to: Vec2) -> (Vec2, f32) {
        let mut lob = Lob::throw(from, to);
        assert_eq!(lob.height, 0.0, "thrown from the ground");
        let mut top: f32 = 0.0;
        for _ in 0..600 {
            lob.step(1.0 / 60.0, &[]);
            top = top.max(lob.height);
            if lob.height == 0.0 {
                return (lob.pos, top);
            }
        }
        panic!("never landed");
    }

    #[test]
    fn a_grenade_arcs_up_and_lands_near_the_target() {
        let target = Vec2::new(90.0, -40.0);
        let (landed, top) = first_landing(Vec2::ZERO, target);
        assert!(landed.distance(target) < 4.0, "landed at {landed}");
        assert!(top > 5.0, "it arcs ({top})");
        assert!(top <= arc_peak(target.length()) + 1e-3, "never above its peak");
    }

    #[test]
    fn a_grenade_comes_to_rest_close_to_where_it_landed() {
        let target = Vec2::new(0.0, 100.0);
        let mut lob = Lob::throw(Vec2::ZERO, target);
        while !lob.step(1.0 / 60.0, &[]) {}
        assert!(lob.pos.distance(target) < 15.0, "rolled on to {}", lob.pos);
    }

    #[test]
    fn a_grenade_never_flies_further_or_higher_than_a_full_throw() {
        let (landed, top) = first_landing(Vec2::ZERO, Vec2::new(0.0, 500.0));
        assert!((landed.length() - THROW_RANGE).abs() < 4.0, "{landed}");
        assert!(top <= arc_peak(THROW_RANGE) + 1e-3);
        assert!(arc_peak(THROW_RANGE) < 30.0, "a full throw stays below a short building");
    }

    #[test]
    fn a_grenade_goes_off_when_the_fuse_runs_out_and_not_before() {
        let mut lob = Lob::throw(Vec2::ZERO, Vec2::new(40.0, 0.0));
        let dt = 1.0 / 60.0;
        let mut t = 0.0;
        while !lob.step(dt, &[]) {
            t += dt;
            assert!(t < FUSE + 0.1, "the fuse never ran out");
        }
        assert!((t + dt - FUSE).abs() < 0.02, "went off after {t}");
        assert!(!lob.airborne() && lob.vel.length() < 20.0, "it has come to rest by then");
    }

    #[test]
    fn a_grenade_bounces_off_walls() {
        let wall = Rect::new(50.0, -50.0, 80.0, 50.0);
        let mut lob = Lob::throw(Vec2::ZERO, Vec2::new(120.0, 0.0));
        for _ in 0..90 {
            lob.step(1.0 / 60.0, &[wall]);
            assert!(!wall.contains(lob.pos), "inside the wall at {}", lob.pos);
        }
        assert!(lob.pos.x < 50.0, "it came back off the wall: {}", lob.pos);
    }
}
