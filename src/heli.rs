//! The police helicopter at five stars: it flies in, hovers over a searchlight
//! that chases the player, and while the player is in the light the heat
//! can't cool down. A rocket brings it down in flames.

use std::sync::Arc;

use bevy::prelude::*;
use bevy::sprite::Anchor;

use crate::art::{models, textures};
use crate::city::City;
use crate::city::island::IslandPlan;
use crate::city::layout::block_of;
use crate::crime::{CALL_OFF_HEAT, Heat};
use crate::game::{GameRng, GameSet, dt};
use crate::player::Player;
use crate::projection::{self, PPU, z};
use crate::stacking::render::{Depth, DynamicStack, Heading, WorldPos, dynamic_stack};
use crate::stacking::sheet::SliceSheet;
use crate::util::rng::Rng;
use crate::vehicle::damage::{Blasts, Explosion};

/// Above this heat (five stars) the helicopter comes.
pub const HELI_HEAT: f32 = 4.0;
/// World radius of the searchlight spot on the ground.
pub const SPOT_RADIUS: f32 = 40.0;
/// The spot's top speed: faster than running, slower than a fast car.
pub const SPOT_SPEED: f32 = 170.0;
const HELI_SPEED: f32 = 240.0;
/// How far from the player the helicopter appears and leaves.
const ARRIVE_FROM: f32 = 500.0;
const LEAVE_AT: f32 = 750.0;
/// Headings tried for where it comes in from.
const ARRIVE_TRIES: usize = 12;
/// Screen pixels (zoom 1) between the helicopter and its shadow.
pub const ALTITUDE: f32 = 92.0;
/// Seconds from a rocket hit until the wreck hits the ground.
pub const CRASH_TIME: f32 = 1.6;
/// Seconds before another helicopter comes after one is shot down.
pub const REPLACE_AFTER: f32 = 40.0;
const CRASH_BLAST: f32 = 62.0;
/// Screen pixels the helicopter hovers below (south of) its spot, so it hangs
/// over the lit ground rather than on top of it.
const HOVER: f32 = 34.0;
const ROTOR_FPS: f32 = 24.0;
/// Turn rate in radians per second.
const TURN: f32 = 2.5;
/// Over everything on the ground, under the rain.
const HELI_Z: f32 = z::RAIN - 0.5;
/// The beam comes down behind what it lights, so it is drawn under every
/// object (and under the pool it ends in).
const BEAM_Z: f32 = z::LIGHT + 0.3;
const BEAM_LEN: usize = 96;

pub struct HeliPlugin;

impl Plugin for HeliPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HeliArt>()
            .init_resource::<HeliDowned>()
            .add_systems(Update, (call_helicopter, fly_helicopter).chain().in_set(GameSet::Rules));
    }
}

/// The helicopter; its sprite's `WorldPos` is lifted so it draws `ALTITUDE`
/// pixels above `ground`.
#[derive(Component)]
pub struct Helicopter {
    /// The ground point under it, where its shadow falls.
    pub ground: Vec2,
    /// Where its searchlight hits the ground.
    pub spot: Vec2,
    shadow: Entity,
    light: Entity,
    beam: Entity,
    /// Seconds left until it hits the ground, once shot down.
    falling: Option<f32>,
}

impl Helicopter {
    /// Hit by a rocket: it starts coming down.
    pub fn shoot_down(&mut self) {
        self.falling.get_or_insert(CRASH_TIME);
    }

    pub fn falling(&self) -> bool {
        self.falling.is_some()
    }
}

/// Screen height of a falling helicopter with `left` seconds to go: it drops
/// slowly at first, then faster, and is on the ground at 0.
pub fn crash_altitude(left: f32) -> f32 {
    let fallen = 1.0 - (left / CRASH_TIME).clamp(0.0, 1.0);
    ALTITUDE * (1.0 - fallen * fallen)
}

/// Seconds before a new helicopter can be called after one was shot down.
#[derive(Resource, Default)]
pub struct HeliDowned(pub f32);

/// A searchlight pool on the ground (its `WorldPos` is the center).
#[derive(Component)]
pub struct Searchlight {
    pub radius: f32,
    pub on: bool,
}

impl Searchlight {
    /// True if the light centered at `spot` falls on `pos`.
    pub fn lights(&self, spot: Vec2, pos: Vec2) -> bool {
        self.on && spot.distance(pos) <= self.radius
    }
}

#[derive(Component)]
struct HeliShadow;

#[derive(Component)]
struct SearchBeam;

#[derive(Resource)]
struct HeliArt {
    frames: Vec<Arc<SliceSheet>>,
    shadow: Handle<Image>,
    light: Handle<Image>,
    beam: Handle<Image>,
}

impl FromWorld for HeliArt {
    fn from_world(world: &mut World) -> Self {
        let frames = (0..models::ROTOR_FRAMES).map(|f| Arc::new(models::helicopter(f).to_slice_sheet())).collect();
        let mut images = world.resource_mut::<Assets<Image>>();
        Self {
            frames,
            shadow: images.add(textures::ground_shadow(20.0 * PPU, 0.8).to_image()),
            light: images.add(textures::light_pool(SPOT_RADIUS * 1.3 * PPU, [214, 228, 255], 0.85).to_image()),
            beam: images.add(textures::light_beam(BEAM_LEN, 6.0, SPOT_RADIUS * 1.6 * PPU, [200, 216, 255], 0.3).to_image()),
        }
    }
}

/// Moves `from` toward `to` by at most `max_speed * dt`.
pub fn chase(from: Vec2, to: Vec2, max_speed: f32, dt: f32) -> Vec2 {
    let step = max_speed * dt;
    let gap = to - from;
    if gap.length() <= step { to } else { from + gap.normalize() * step }
}

/// Turns `heading` toward `target` by at most `max_turn` radians.
fn turn_toward(heading: f32, target: f32, max_turn: f32) -> f32 {
    let diff = (target - heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    heading + diff.clamp(-max_turn, max_turn)
}

/// Where the helicopter comes in from: `ARRIVE_FROM` from the player, over
/// the island's land (it flies out from the city, not in off the open sea),
/// inside the map. A few random headings, then every 10 degrees round from
/// the way to the middle of the island; with no land that far round, from the middle's way.
pub fn arrival_point(plan: &IslandPlan, rng: &mut Rng, player: Vec2) -> Vec2 {
    let map = Rect::from_corners(Vec2::ZERO, plan.world_size());
    let over_land = |at: Vec2| map.contains(at) && plan.is_land(block_of(at));
    let inward = (map.center() - player).normalize_or(Vec2::X);
    let random = (0..ARRIVE_TRIES).map(|_| Vec2::from_angle(rng.range_f32(0.0, std::f32::consts::TAU)));
    let round = (0..36).map(|k| Vec2::from_angle(if k % 2 == 0 { 1.0 } else { -1.0 } * ((k + 1) / 2) as f32 * 10f32.to_radians()).rotate(inward));
    random.chain(round).map(|way| player + way * ARRIVE_FROM).find(|&at| over_land(at)).unwrap_or(player + inward * ARRIVE_FROM)
}

/// World offset that draws a ground point `pixels` higher on screen.
fn screen_up(pixels: f32) -> Vec2 {
    projection::from_screen(Vec2::new(0.0, pixels))
}

#[allow(clippy::too_many_arguments)]
fn call_helicopter(
    mut commands: Commands,
    time: Res<Time>,
    mut downed: ResMut<HeliDowned>,
    heat: Res<Heat>,
    art: Res<HeliArt>,
    mut images: ResMut<Assets<Image>>,
    mut rng: ResMut<GameRng>,
    city: Res<City>,
    player: Single<&WorldPos, With<Player>>,
    helis: Query<(), With<Helicopter>>,
) {
    downed.0 = (downed.0 - dt(&time)).max(0.0);
    if heat.level <= HELI_HEAT || !helis.is_empty() || downed.0 > 0.0 {
        return;
    }
    let ground = arrival_point(city.plan(), &mut rng.0, player.0);
    let shadow = commands
        // Over the searchlight pool, under everything standing on the ground.
        .spawn((HeliShadow, WorldPos(ground), Depth::Fixed(z::LIGHT + 0.6), Sprite::from_image(art.shadow.clone()), Transform::default()))
        .id();
    let light = commands
        .spawn((
            Searchlight { radius: SPOT_RADIUS, on: true },
            WorldPos(ground),
            Depth::Fixed(z::LIGHT + 0.4),
            Sprite { image: art.light.clone(), color: Color::srgb(1.5, 1.5, 1.6), ..default() },
            Transform::default(),
        ))
        .id();
    let beam = commands
        .spawn((
            SearchBeam,
            Sprite { image: art.beam.clone(), color: Color::srgb(1.3, 1.3, 1.4), ..default() },
            Anchor::TOP_CENTER,
            Transform::default(),
        ))
        .id();
    let heading = (player.0 - ground).to_angle();
    let heli = commands
        .spawn((
            dynamic_stack(&mut images, art.frames.clone(), ground + screen_up(ALTITUDE), heading),
            Helicopter { ground, spot: ground, shadow, light, beam, falling: None },
            Name::new("helicopter"),
        ))
        .id();
    commands.entity(heli).insert(Depth::Fixed(HELI_Z));
    info!("helicopter: called in at {ground}, {} from the player", ground.distance(player.0));
}

type HeliParts = (&'static mut WorldPos, Option<&'static mut Searchlight>, &'static mut Visibility);

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn fly_helicopter(
    mut commands: Commands,
    time: Res<Time>,
    heat: Res<Heat>,
    mut rng: ResMut<GameRng>,
    mut downed: ResMut<HeliDowned>,
    mut blasts: Blasts,
    player: Single<&WorldPos, With<Player>>,
    mut helis: Query<(Entity, &mut Helicopter, &mut WorldPos, &mut Heading, &mut DynamicStack), Without<Player>>,
    mut parts: Query<HeliParts, (Without<Helicopter>, Without<Player>, Without<SearchBeam>)>,
    mut beams: Query<(&mut Transform, &mut Visibility), With<SearchBeam>>,
) {
    let dt = dt(&time);
    let player = player.0;
    for (entity, mut heli, mut pos, mut heading, mut stack) in &mut helis {
        if let Some(left) = heli.falling.as_mut() {
            *left -= dt;
            let left = *left;
            // Spinning down, drifting the way it faces, light out, trailing smoke.
            heading.0 += 6.0 * dt;
            heli.ground += Vec2::from_angle(heading.0) * 30.0 * dt;
            let ground = heli.ground;
            heli.spot = ground;
            pos.0 = ground + screen_up(crash_altitude(left));
            stack.frame = (time.elapsed_secs() * ROTOR_FPS * 0.5) as usize % models::ROTOR_FRAMES;
            if let Ok((mut shadow, _, _)) = parts.get_mut(heli.shadow) {
                shadow.0 = ground;
            }
            if let Ok((_, Some(mut light), mut visibility)) = parts.get_mut(heli.light) {
                light.on = false;
                *visibility = Visibility::Hidden;
            }
            if let Ok((_, mut visibility)) = beams.get_mut(heli.beam) {
                *visibility = Visibility::Hidden;
            }
            if rng.0.chance(40.0 * dt) {
                let at = projection::to_screen(pos.0) + Vec2::new(rng.0.range_f32(-8.0, 8.0), rng.0.range_f32(4.0, 14.0));
                blasts.puff(&mut commands, at, rng.0.range_f32(0.12, 0.3), Vec2::new(rng.0.range_f32(-6.0, 6.0), 18.0));
            }
            if left <= 0.0 {
                for part in [entity, heli.shadow, heli.light, heli.beam] {
                    commands.entity(part).despawn();
                }
                blasts.set_off(&mut commands, &mut rng.0, Explosion { pos: ground, radius: CRASH_BLAST, car: None }, 1.0);
                downed.0 = REPLACE_AFTER;
                info!("helicopter: shot down, crashed at {ground:.0}");
            }
            continue;
        }
        let leaving = heat.level < CALL_OFF_HEAT;
        if leaving && heli.ground.distance(player) > LEAVE_AT {
            for part in [entity, heli.shadow, heli.light, heli.beam] {
                commands.entity(part).despawn();
            }
            info!("helicopter: called off, gone");
            continue;
        }
        let ground = heli.ground;
        let (spot_goal, hover_goal) = if leaving {
            // Light pulled back under it; flying straight away from the player.
            (ground, ground + (ground - player).normalize_or(Vec2::X) * 400.0)
        } else {
            (player, heli.spot + screen_up(-HOVER))
        };
        heli.spot = chase(heli.spot, spot_goal, SPOT_SPEED, dt);
        heli.ground = chase(ground, hover_goal, HELI_SPEED, dt);
        // Nose into the flight; hovering, it keeps its heading.
        let moved = heli.ground - ground;
        if moved.length() > 40.0 * dt {
            heading.0 = turn_toward(heading.0, moved.to_angle(), TURN * dt);
        }
        pos.0 = heli.ground + screen_up(ALTITUDE);
        stack.frame = (time.elapsed_secs() * ROTOR_FPS) as usize % models::ROTOR_FRAMES;

        if let Ok((mut shadow, _, _)) = parts.get_mut(heli.shadow) {
            shadow.0 = heli.ground;
        }
        if let Ok((mut spot, Some(mut light), mut visibility)) = parts.get_mut(heli.light) {
            spot.0 = heli.spot;
            light.on = !leaving;
            *visibility = if leaving { Visibility::Hidden } else { Visibility::Inherited };
        }
        if let Ok((mut transform, mut visibility)) = beams.get_mut(heli.beam) {
            // From the lamp under the nose down to the spot.
            let lamp = projection::to_screen(pos.0) + Vec2::new(0.0, 4.0);
            let reach = projection::to_screen(heli.spot) - lamp;
            transform.translation = lamp.extend(BEAM_Z);
            transform.rotation = Quat::from_rotation_z(reach.y.atan2(reach.x) + std::f32::consts::FRAC_PI_2);
            transform.scale = Vec3::new(1.0, reach.length() / BEAM_LEN as f32, 1.0);
            *visibility = if leaving { Visibility::Hidden } else { Visibility::Inherited };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spot_closes_in_no_faster_than_its_top_speed() {
        let (from, to) = (Vec2::ZERO, Vec2::new(300.0, 400.0));
        let next = chase(from, to, SPOT_SPEED, 0.1);
        assert!((next.length() - SPOT_SPEED * 0.1).abs() < 1e-3, "full speed when far");
        assert!(next.distance(to) < from.distance(to), "toward the target");
        assert!(next.normalize().distance(to.normalize()) < 1e-5, "straight at it");
        // Close enough: lands on it instead of overshooting.
        assert_eq!(chase(Vec2::new(299.0, 400.0), to, SPOT_SPEED, 0.1), to);
        assert_eq!(chase(to, to, SPOT_SPEED, 0.1), to);
    }

    #[test]
    fn a_fast_car_outruns_the_spot_and_a_runner_does_not() {
        let dt = 1.0 / 30.0;
        let (mut car, mut runner, mut on_car, mut on_runner) = (Vec2::ZERO, Vec2::ZERO, Vec2::ZERO, Vec2::ZERO);
        for _ in 0..90 {
            car.x += 240.0 * dt;
            runner.x += 90.0 * dt;
            on_car = chase(on_car, car, SPOT_SPEED, dt);
            on_runner = chase(on_runner, runner, SPOT_SPEED, dt);
        }
        let light = Searchlight { radius: SPOT_RADIUS, on: true };
        assert!(!light.lights(on_car, car));
        assert!(light.lights(on_runner, runner));
    }

    #[test]
    fn only_a_lit_searchlight_catches_whoever_stands_in_it() {
        let light = Searchlight { radius: SPOT_RADIUS, on: true };
        assert!(light.lights(Vec2::ZERO, Vec2::new(SPOT_RADIUS - 1.0, 0.0)));
        assert!(!light.lights(Vec2::ZERO, Vec2::new(SPOT_RADIUS + 1.0, 0.0)));
        assert!(!Searchlight { on: false, ..light }.lights(Vec2::ZERO, Vec2::ZERO));
    }

    #[test]
    fn turning_takes_the_short_way_round() {
        assert!((turn_toward(3.0, -3.0, 1.0) - (3.0 + (std::f32::consts::TAU - 6.0))).abs() < 1e-5);
        assert!((turn_toward(0.0, 2.0, 0.5) - 0.5).abs() < 1e-5);
        assert!((turn_toward(0.0, 0.2, 0.5) - 0.2).abs() < 1e-5);
    }

    #[test]
    fn a_shot_down_helicopter_falls_faster_and_faster_to_the_ground() {
        assert_eq!(crash_altitude(CRASH_TIME), ALTITUDE);
        assert_eq!(crash_altitude(0.0), 0.0);
        assert_eq!(crash_altitude(-1.0), 0.0);
        let steps: Vec<f32> = (0..=8).map(|i| crash_altitude(CRASH_TIME * (1.0 - i as f32 / 8.0))).collect();
        let drops: Vec<f32> = steps.windows(2).map(|w| w[0] - w[1]).collect();
        assert!(drops.windows(2).all(|d| d[1] > d[0]), "{drops:?}");
    }

    #[test]
    fn the_helicopter_comes_in_over_the_island_even_on_its_coasts() {
        use crate::city::layout::Dir;
        let island = crate::city::test_island();
        let plan = &island.plan;
        let map = Rect::from_corners(Vec2::ZERO, plan.world_size());
        let mut rng = Rng::new(3);
        let mut places = vec![plan.islet.world().center(), island.contacts.teo, island.city.garage_drop];
        for d in Dir::ALL {
            places.extend(plan.quay_edges(d).into_iter().step_by(4));
        }
        let over_land = |at: Vec2| map.contains(at) && plan.is_land(block_of(at));
        let mut ringed = 0;
        for player in places {
            // Is there land that far away at all, any way round?
            let any = (0..360).any(|d| over_land(player + Vec2::from_angle((d as f32).to_radians()) * ARRIVE_FROM));
            ringed += usize::from(any);
            for _ in 0..20 {
                let at = arrival_point(plan, &mut rng, player);
                assert!((at.distance(player) - ARRIVE_FROM).abs() < 1e-2, "{at} from {player}");
                assert!(!any || over_land(at), "{at} from {player}: over the water with land round");
            }
        }
        assert!(ringed > 20, "{ringed}");
        // Far out at sea past the map: from the island's middle.
        let off = Vec2::new(-900.0, plan.world_size().y / 2.0);
        let at = arrival_point(plan, &mut rng, off);
        assert!(at.x > off.x + ARRIVE_FROM * 0.9, "{at}");
    }

    #[test]
    fn the_helicopter_draws_above_its_shadow() {
        let ground = Vec2::new(400.0, 300.0);
        let up = projection::to_screen_exact(ground + screen_up(ALTITUDE)) - projection::to_screen_exact(ground);
        assert!(up.distance(Vec2::new(0.0, ALTITUDE)) < 1e-3, "{up}");
    }
}
