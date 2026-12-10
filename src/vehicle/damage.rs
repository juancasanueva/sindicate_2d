//! Damage you can see: dents where a car was hit, smoke from a hurt engine,
//! then fire, an explosion, and a burnt-out wreck.

use std::sync::Arc;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::{Car, CarImpact, PlayerDriven, PoliceDriver, TrafficDriver};
use crate::art::textures;
use crate::audio::{Sfx, Sound};
use crate::crime::Offense;
use crate::game::{GameRng, dt};
use crate::hud::Toast;
use crate::player::Player;
use crate::projection::{self, z};
use crate::stacking::render::{DynamicStack, WorldPos};
use crate::stacking::sheet::{CLEAR, SliceSheet};
use crate::util::rng::Rng;

/// Below this health the engine smokes.
pub const SMOKE_BELOW: f32 = 45.0;
/// Seconds a car burns at zero health before it blows up.
pub const BURN_TIME: f32 = 4.0;
pub const BLAST_RADIUS: f32 = 48.0;
/// Impacts slower than this leave no dent.
const DENT_SPEED: f32 = 45.0;
/// Wrecks this far from the player are cleared away.
const WRECK_RANGE: f32 = 900.0;

/// Something blew up here. Cars, people and the player near it get hurt.
#[derive(Message, Clone, Copy, Debug)]
pub struct Explosion {
    pub pos: Vec2,
    pub radius: f32,
    /// The car that blew up, if it was one: it is not hurt again, and a
    /// player still inside it is.
    pub car: Option<Entity>,
}

/// Everything needed to set off an explosion from any system: the flash,
/// smoke and boom, the `Explosion` that hurts cars and people, and heat.
#[derive(SystemParam)]
pub struct Blasts<'w> {
    art: Res<'w, DamageArt>,
    explosions: MessageWriter<'w, Explosion>,
    sfx: MessageWriter<'w, Sfx>,
    offenses: MessageWriter<'w, Offense>,
}

impl Blasts<'_> {
    /// Blows up `blast`; `heat` is the heat it adds (0 when nobody is to blame).
    pub fn set_off(&mut self, commands: &mut Commands, rng: &mut Rng, blast: Explosion, heat: f32) {
        self.explosions.write(blast);
        self.sfx.write(Sfx { sound: Sound::Explosion, pos: blast.pos, loudness: 1.0 });
        if heat > 0.0 {
            self.offenses.write(Offense(heat));
        }
        spawn_blast(commands, &self.art, rng, blast.pos, 0.0);
    }

    /// Only the flash, smoke and boom, `lift` screen pixels above `pos` (a
    /// hit in the air), and `heat`: nothing on the ground is hurt.
    pub fn flash(&mut self, commands: &mut Commands, rng: &mut Rng, pos: Vec2, lift: f32, heat: f32) {
        self.sfx.write(Sfx { sound: Sound::Explosion, pos, loudness: 0.8 });
        if heat > 0.0 {
            self.offenses.write(Offense(heat));
        }
        spawn_blast(commands, &self.art, rng, pos, lift);
    }

    /// A small puff of smoke at a screen point (trails), `gray` 0..1.
    pub fn puff(&self, commands: &mut Commands, at: Vec2, gray: f32, drift: Vec2) {
        commands.spawn((
            Sprite { image: self.art.puff.clone(), color: Color::srgba(gray, gray, gray * 1.08, 1.0), ..default() },
            Transform::from_translation(at.extend(z::RAIN - 2.5)).with_scale(Vec3::splat(0.5)),
            Particle { vel: drift, ttl: 0.9, life: 0.9, grow: 1.2, alpha: 0.7 },
        ));
    }
}

/// Damage and shove for a car at `pos` from `blast`; `None` if it is out of
/// reach or is the car that blew up.
pub fn car_blast(car: Entity, pos: Vec2, blast: &Explosion) -> Option<(f32, Vec2)> {
    if blast.car == Some(car) {
        return None;
    }
    let away = pos - blast.pos;
    let hit = blast_falloff(away.length(), blast.radius * 1.3);
    (hit > 0.0).then(|| (80.0 * hit, away.normalize_or_zero() * 160.0 * hit))
}

/// Seconds left before a burning car explodes.
#[derive(Component)]
pub struct Burning(pub f32);

/// A burnt-out car: it never drives again.
#[derive(Component)]
pub struct Wrecked;

#[derive(Component)]
pub struct Particle {
    vel: Vec2,
    ttl: f32,
    life: f32,
    grow: f32,
    alpha: f32,
}

#[derive(Resource)]
pub struct DamageArt {
    puff: Handle<Image>,
    glow: Handle<Image>,
}

impl FromWorld for DamageArt {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        Self {
            puff: images.add(textures::smoke_puff(5.0).to_image()),
            glow: images.add(textures::light_pool(46.0, [255, 140, 50], 0.6).to_image()),
        }
    }
}

/// A world direction turned into a model's frame (+y is the front, +x the
/// right side) for a model facing `heading`.
pub fn to_model(heading: f32, world_dir: Vec2) -> Vec2 {
    let forward = Vec2::from_angle(heading);
    let right = Vec2::new(forward.y, -forward.x);
    Vec2::new(world_dir.dot(right), world_dir.dot(forward))
}

/// Crumples the side of a car facing `toward` (model frame) by up to `depth`
/// voxels: the outer band falls away, the rest of the band darkens and its
/// lights go out.
pub fn dent(sheet: &SliceSheet, toward: Vec2, depth: f32, seed: u64) -> SliceSheet {
    let Some(toward) = toward.try_normalize() else { return sheet.clone() };
    let (half_w, half_d) = (sheet.w as f32 / 2.0, sheet.h as f32 / 2.0);
    let reach = half_w * toward.x.abs() + half_d * toward.y.abs();
    let mut rng = Rng::new(seed);
    let mut out = sheet.clone();
    for z in 0..sheet.count {
        for y in 0..sheet.h {
            for x in 0..sheet.w {
                let c = sheet.get(z, x, y);
                if c[3] == 0 {
                    continue;
                }
                let along = Vec2::new(x as f32 + 0.5 - half_w, y as f32 + 0.5 - half_d).dot(toward);
                let into = reach - along;
                if into >= depth {
                    continue;
                }
                let crushed = into < depth * 0.45 && rng.chance(0.6);
                let scraped = !crushed && rng.chance(0.1);
                out.set(z, x, y, if crushed { CLEAR } else if scraped { BARE_METAL } else { darken(c, 0.45) });
            }
        }
    }
    out
}

/// A burnt-out shell: everything charred, lights dead, the roof partly caved.
pub fn burn(sheet: &SliceSheet, seed: u64) -> SliceSheet {
    let mut rng = Rng::new(seed);
    let mut out = sheet.clone();
    let roof = sheet.count * 2 / 3;
    for z in 0..sheet.count {
        for y in 0..sheet.h {
            for x in 0..sheet.w {
                let c = sheet.get(z, x, y);
                if c[3] == 0 {
                    continue;
                }
                if z >= roof && rng.chance(0.35) {
                    out.set(z, x, y, CLEAR);
                    continue;
                }
                // Charcoal with a little rust: the paint is gone.
                let soot = rng.range_f32(18.0, 42.0);
                let rust = if rng.chance(0.15) { 1.6 } else { 1.0 };
                out.set(z, x, y, [(soot * 1.1 * rust) as u8, (soot * rust.sqrt()) as u8, (soot * 1.05) as u8, 255]);
            }
        }
    }
    out
}

/// Paint scraped off down to the steel.
const BARE_METAL: [u8; 4] = [150, 152, 160, 255];

fn darken(c: [u8; 4], f: f32) -> [u8; 4] {
    // Lights (bright pixels) go out completely.
    let bright = c[0].max(c[1]).max(c[2]) > 200;
    let f = if bright { f * 0.35 } else { f };
    [(c[0] as f32 * f) as u8, (c[1] as f32 * f) as u8, (c[2] as f32 * f) as u8, c[3]]
}

/// How hard a blast hits something `distance` away: 1 at the center, 0 at
/// the radius.
pub fn blast_falloff(distance: f32, radius: f32) -> f32 {
    (1.0 - distance / radius).clamp(0.0, 1.0)
}

fn map_frames(stack: &mut DynamicStack, f: impl Fn(&SliceSheet) -> SliceSheet) {
    let frames = stack.frames().iter().map(|sheet| Arc::new(f(sheet))).collect();
    stack.set_frames(frames);
}

pub fn dent_on_impact(
    mut impacts: MessageReader<CarImpact>,
    mut rng: ResMut<GameRng>,
    mut cars: Query<(&Car, &mut DynamicStack), Without<Wrecked>>,
) {
    for impact in impacts.read() {
        if impact.speed < DENT_SPEED {
            continue;
        }
        let Ok((car, mut stack)) = cars.get_mut(impact.car) else { continue };
        let toward = to_model(car.state.heading, impact.toward);
        let depth = ((impact.speed - DENT_SPEED) / 22.0 + 1.5).min(7.0);
        let seed = rng.0.next_u64();
        map_frames(&mut stack, |sheet| dent(sheet, toward, depth, seed));
    }
}

/// Cars still in one piece.
type Intact = (Without<Burning>, Without<Wrecked>);

/// A car with a dead engine catches fire.
pub fn ignite(
    mut commands: Commands,
    mut toast: ResMut<Toast>,
    cars: Query<(Entity, &Car, Has<PlayerDriven>), Intact>,
) {
    for (entity, car, driven) in &cars {
        if car.health <= 0.0 {
            commands.entity(entity).insert(Burning(BURN_TIME));
            if driven {
                toast.show("It's on fire. Get out!");
            }
        }
    }
}

pub fn burn_down(
    mut commands: Commands,
    time: Res<Time>,
    mut rng: ResMut<GameRng>,
    mut cars: Query<(Entity, &Car, &mut Burning, &mut DynamicStack)>,
    mut blasts: Blasts,
) {
    for (entity, car, mut burning, mut stack) in &mut cars {
        burning.0 -= dt(&time);
        if burning.0 > 0.0 {
            continue;
        }
        blow_up(&mut commands, &mut rng.0, entity, car, &mut stack, &mut blasts);
    }
}

/// The car explodes now: it turns into a charred wreck and its blast goes off
/// (no heat: nobody is to blame).
pub fn blow_up(commands: &mut Commands, rng: &mut Rng, entity: Entity, car: &Car, stack: &mut DynamicStack, blasts: &mut Blasts) {
    let seed = rng.next_u64();
    map_frames(stack, |sheet| burn(sheet, seed));
    commands.entity(entity).remove::<(Burning, TrafficDriver, PoliceDriver)>().insert(Wrecked);
    let blast = Explosion { pos: car.state.pos, radius: BLAST_RADIUS, car: Some(entity) };
    blasts.set_off(commands, rng, blast, 0.0);
}

/// Other cars near a blast take damage and get shoved; the closest may blow too.
pub fn blast_cars(mut blasts: MessageReader<Explosion>, mut cars: Query<(Entity, &mut Car), Without<Wrecked>>) {
    for blast in blasts.read() {
        for (entity, mut car) in &mut cars {
            if let Some((damage, push)) = car_blast(entity, car.state.pos, blast) {
                car.health = (car.health - damage).max(0.0);
                car.state.vel += push;
            }
        }
    }
}

/// Smoke from hurt engines, flames and glow from burning cars, a thin wisp
/// from wrecks.
#[allow(clippy::too_many_arguments)]
pub fn smoke_and_fire(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<DamageArt>,
    mut rng: ResMut<GameRng>,
    cars: Query<(&Car, Has<Burning>, Has<Wrecked>)>,
) {
    let dt = dt(&time);
    let rng = &mut rng.0;
    for (car, burning, wrecked) in &cars {
        let hood = car.state.pos + car.state.forward() * 8.0;
        let at = projection::to_screen(hood) + Vec2::Y * 9.0;
        let (rate, dark) = if burning {
            (26.0, 0.25)
        } else if wrecked {
            (3.0, 0.3)
        } else if car.health < SMOKE_BELOW {
            (2.0 + (SMOKE_BELOW - car.health) * 0.35, 0.75 - (SMOKE_BELOW - car.health) / SMOKE_BELOW * 0.4)
        } else {
            continue;
        };
        if rng.chance(rate * dt) {
            let gray = Color::srgba(dark, dark, dark * 1.1, 1.0);
            let jitter = Vec2::new(rng.range_f32(-3.0, 3.0), 0.0);
            commands.spawn((
                Sprite { image: art.puff.clone(), color: gray, ..default() },
                Transform::from_translation((at + jitter).extend(z::RAIN - 2.0)).with_scale(Vec3::splat(0.5)),
                Particle { vel: Vec2::new(rng.range_f32(-6.0, 4.0), rng.range_f32(14.0, 24.0)), ttl: 1.6, life: 1.6, grow: 1.1, alpha: 0.7 },
            ));
        }
        if burning {
            if rng.chance(30.0 * dt) {
                let spot = projection::to_screen(car.state.pos + Vec2::new(rng.range_f32(-5.0, 5.0), rng.range_f32(-5.0, 5.0)));
                let hot = Color::srgb(rng.range_f32(1.8, 2.6), rng.range_f32(0.6, 1.1), 0.15);
                commands.spawn((
                    Sprite::from_color(hot, Vec2::new(2.0, 2.0)),
                    Transform::from_translation((spot + Vec2::Y * rng.range_f32(8.0, 12.0)).extend(z::RAIN - 1.5)),
                    Particle { vel: Vec2::new(0.0, rng.range_f32(12.0, 24.0)), ttl: 0.4, life: 0.4, grow: 0.0, alpha: 1.0 },
                ));
            }
            if rng.chance(8.0 * dt) {
                let flicker = rng.range_f32(0.5, 0.9);
                commands.spawn((
                    Sprite { image: art.glow.clone(), color: Color::srgba(1.0, 1.0, 1.0, flicker), ..default() },
                    Transform::from_translation(projection::to_screen(car.state.pos).extend(z::LIGHT + 0.2)),
                    Particle { vel: Vec2::ZERO, ttl: 0.3, life: 0.3, grow: 0.0, alpha: flicker },
                ));
            }
        }
    }
}

fn spawn_blast(commands: &mut Commands, art: &DamageArt, rng: &mut Rng, pos: Vec2, lift: f32) {
    let at = projection::to_screen(pos) + Vec2::Y * lift;
    commands.spawn((
        Sprite { image: art.glow.clone(), ..default() },
        Transform::from_translation(at.extend(z::LIGHT + 0.3)).with_scale(Vec3::splat(2.0)),
        Particle { vel: Vec2::ZERO, ttl: 0.9, life: 0.9, grow: 0.0, alpha: 1.0 },
    ));
    commands.spawn((
        Sprite { image: art.puff.clone(), color: Color::srgb(4.0, 2.4, 0.8), ..default() },
        Transform::from_translation((at + Vec2::Y * 10.0).extend(z::RAIN - 1.0)),
        Particle { vel: Vec2::ZERO, ttl: 0.3, life: 0.3, grow: 10.0, alpha: 1.0 },
    ));
    for _ in 0..14 {
        let dir = Vec2::from_angle(rng.range_f32(0.0, std::f32::consts::TAU));
        let dark = rng.range_f32(0.12, 0.3);
        commands.spawn((
            Sprite { image: art.puff.clone(), color: Color::srgba(dark, dark, dark, 1.0), ..default() },
            Transform::from_translation((at + Vec2::Y * 8.0).extend(z::RAIN - 2.0)),
            Particle { vel: dir * rng.range_f32(20.0, 60.0) + Vec2::Y * 25.0, ttl: 2.0, life: 2.0, grow: 1.4, alpha: 0.85 },
        ));
    }
}

/// Moves, grows and fades smoke, flames and flashes; removes them when spent.
pub fn animate_particles(mut commands: Commands, time: Res<Time>, mut particles: Query<(Entity, &mut Particle, &mut Transform, &mut Sprite)>) {
    let dt = dt(&time);
    for (entity, mut p, mut transform, mut sprite) in &mut particles {
        p.ttl -= dt;
        if p.ttl <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let t = p.ttl / p.life;
        transform.translation += (p.vel * dt).extend(0.0);
        transform.scale += Vec3::splat(p.grow * dt);
        sprite.color.set_alpha(p.alpha * t);
    }
}

pub fn clear_far_wrecks(mut commands: Commands, player: Single<&WorldPos, With<Player>>, wrecks: Query<(Entity, &WorldPos), With<Wrecked>>) {
    for (entity, pos) in &wrecks {
        if pos.0.distance(player.0) > WRECK_RANGE {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(w: usize, d: usize, h: usize) -> SliceSheet {
        let mut sheet = SliceSheet::empty(w, d, h);
        for z in 0..h {
            for y in 0..d {
                for x in 0..w {
                    sheet.set(z, x, y, [120, 60, 60, 255]);
                }
            }
        }
        sheet
    }

    #[test]
    fn the_model_frame_puts_the_front_on_y_and_the_right_on_x() {
        let heading = 0.7;
        let forward = Vec2::from_angle(heading);
        assert!(to_model(heading, forward).distance(Vec2::Y) < 1e-5);
        assert!(to_model(heading, Vec2::new(forward.y, -forward.x)).distance(Vec2::X) < 1e-5);
    }

    #[test]
    fn a_dent_crumples_only_the_side_that_was_hit() {
        let sheet = block(10, 20, 4);
        let front = dent(&sheet, Vec2::Y, 4.0, 1);
        assert_eq!((front.w, front.h, front.count), (sheet.w, sheet.h, sheet.count));
        let changed = |y: usize| (0..10).any(|x| front.get(1, x, y) != sheet.get(1, x, y));
        assert!(changed(19), "front row");
        assert!(!changed(0) && !changed(10), "rear and middle untouched");
        // Deeper hits reach further in.
        let deep = dent(&sheet, Vec2::Y, 9.0, 1);
        assert!((0..10).any(|x| deep.get(1, x, 13) != sheet.get(1, x, 13)));
        assert!((0..10).all(|x| front.get(1, x, 13) == sheet.get(1, x, 13)));
    }

    #[test]
    fn a_wreck_is_dark_with_dead_lights() {
        let mut sheet = block(6, 6, 6);
        sheet.set(1, 2, 5, [255, 244, 200, 255]);
        let wreck = burn(&sheet, 3);
        for z in 0..6 {
            for y in 0..6 {
                for x in 0..6 {
                    let c = wreck.get(z, x, y);
                    assert!(c[3] == 0 || c[0].max(c[1]).max(c[2]) < 110, "{c:?}");
                }
            }
        }
    }

    #[test]
    fn a_blast_without_a_car_still_hurts_every_car_in_reach() {
        let blast = Explosion { pos: Vec2::ZERO, radius: BLAST_RADIUS, car: None };
        let near = Entity::from_raw_u32(7).unwrap();
        let (damage, push) = car_blast(near, Vec2::new(10.0, 0.0), &blast).expect("in reach");
        assert!(damage > 0.0 && push.x > 0.0 && push.y.abs() < 1e-4, "hurt and pushed away");
        assert_eq!(car_blast(near, Vec2::new(200.0, 0.0), &blast), None, "out of reach");
        // The car that blew up is not hurt by its own blast; others still are.
        let own = Explosion { car: Some(near), ..blast };
        assert_eq!(car_blast(near, Vec2::new(1.0, 0.0), &own), None);
        assert!(car_blast(Entity::from_raw_u32(8).unwrap(), Vec2::new(10.0, 0.0), &own).is_some());
    }

    #[test]
    fn blasts_fall_off_to_nothing_at_the_radius() {
        assert_eq!(blast_falloff(0.0, 48.0), 1.0);
        assert!(blast_falloff(24.0, 48.0) > 0.0 && blast_falloff(24.0, 48.0) < 1.0);
        assert_eq!(blast_falloff(48.0, 48.0), 0.0);
        assert_eq!(blast_falloff(90.0, 48.0), 0.0);
    }
}
