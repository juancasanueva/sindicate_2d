//! The water round the island: a car that goes off any quay (the coast, the
//! harbour basin, the islet) sinks. It slows sharply, bobs, darkens and
//! shrinks under the surface with bubbles, then is gone; whoever drove it is
//! thrown out and swims for the nearest quay. Splashes, bubbles and rings on
//! the water.

use bevy::prelude::*;

use super::damage::Burning;
use super::{Car, PlayerDriven, PoliceDriver, TrafficDriver};
use crate::art::textures;
use crate::audio::{Sfx, Sound};
use crate::city::City;
use crate::game::dt;
use crate::hud::Toast;
use crate::player::{Player, Swimming};
use crate::projection::{self, z};
use crate::stacking::render::WorldPos;
use crate::weather::CosmeticRng;

/// Seconds from hitting the water until the car is gone.
pub const SINK_TIME: f32 = 2.6;
/// Seconds in the water before the driver is out of the car.
pub const EJECT_AT: f32 = 0.6;
/// How fast water stops a car (speed falls by e every 1/drag seconds).
pub const WATER_DRAG: f32 = 3.5;
/// Draw layer of splashes and bubbles: over the water and anything on it.
const SPRAY_Z: f32 = z::OBJECTS + 15.0;

/// A car going down in the water.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Sinking {
    /// Seconds since it hit the water.
    pub t: f32,
    pub ejected: bool,
}

/// What happens to a sinking car this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinkStep {
    Sinking,
    /// The driver gets out now (once).
    EjectDriver,
    /// It is under: remove it.
    Gone,
}

/// How a sinking car is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SinkLook {
    pub scale: f32,
    /// Brightness, 1 = as normal.
    pub shade: f32,
    pub alpha: f32,
    /// Screen pixels: bobbing up and down, and settling lower.
    pub bob: f32,
    pub settle: f32,
}

impl Sinking {
    pub fn tick(&mut self, dt: f32) -> SinkStep {
        self.t += dt;
        if self.t >= SINK_TIME {
            return SinkStep::Gone;
        }
        if !self.ejected && self.t >= EJECT_AT {
            self.ejected = true;
            return SinkStep::EjectDriver;
        }
        SinkStep::Sinking
    }

    pub fn look(&self) -> SinkLook {
        let p = (self.t / SINK_TIME).clamp(0.0, 1.0);
        SinkLook {
            scale: 1.0 - 0.5 * p,
            // Darkest early: the water closes over it fast.
            shade: 1.0 - 0.8 * p.sqrt(),
            alpha: if p < 0.5 { 1.0 } else { 1.0 - (p - 0.5) / 0.5 },
            bob: (self.t * 7.0).sin() * 1.5 * (1.0 - p),
            settle: 6.0 * p,
        }
    }
}

/// A car's velocity after `dt` seconds of being dragged by the water.
pub fn water_drag(vel: Vec2, dt: f32) -> Vec2 {
    vel * (-WATER_DRAG * dt).exp()
}

#[derive(Resource)]
pub struct WaterArt {
    rings: Vec<Handle<Image>>,
}

impl FromWorld for WaterArt {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        Self { rings: [3.0, 5.0, 7.5, 10.0].iter().map(|&r| images.add(textures::ripple(r).to_image())).collect() }
    }
}

/// A ring spreading on the water.
#[derive(Component)]
pub struct Ring {
    age: f32,
    life: f32,
}

/// A droplet or bubble in screen space: flies, falls (or rises), pops.
#[derive(Component)]
pub struct Spray {
    vel: Vec2,
    gravity: f32,
    ttl: f32,
}

/// Cars that reach the water start sinking: nobody drives them any more
/// (traffic and police brains let go), fire goes out, and it splashes.
#[allow(clippy::too_many_arguments)]
pub fn enter_water(
    mut commands: Commands,
    art: Res<WaterArt>,
    city: Res<City>,
    mut rng: ResMut<CosmeticRng>,
    mut toast: ResMut<Toast>,
    mut sfx: MessageWriter<Sfx>,
    cars: Query<(Entity, &Car, Has<PlayerDriven>), Without<Sinking>>,
) {
    for (entity, car, driven) in &cars {
        if !city.plan().is_water(car.state.pos) {
            continue;
        }
        commands.entity(entity).remove::<(TrafficDriver, PoliceDriver, Burning)>().insert(Sinking::default());
        sfx.write(Sfx { sound: Sound::Splash, pos: car.state.pos, loudness: 1.0 });
        info!("water: car went into the water at {:.0}, {:.0} fast{}", car.state.pos, car.state.vel.length(), if driven { ", the player inside" } else { "" });
        if driven {
            toast.show("Into the water!");
        }
        let screen = projection::to_screen(car.state.pos);
        let rng = &mut rng.0;
        for _ in 0..14 {
            let vel = Vec2::new(rng.range_f32(-40.0, 40.0), rng.range_f32(40.0, 110.0));
            commands.spawn((
                Sprite::from_color(Color::srgba(0.75, 0.85, 1.0, 0.85), Vec2::splat(2.0)),
                Transform::from_translation((screen + Vec2::new(rng.range_f32(-10.0, 10.0), 4.0)).extend(SPRAY_Z)),
                Spray { vel, gravity: -260.0, ttl: rng.range_f32(0.35, 0.6) },
            ));
        }
        spawn_ring(&mut commands, &art, car.state.pos, 1.2);
    }
}

fn spawn_ring(commands: &mut Commands, art: &WaterArt, pos: Vec2, life: f32) {
    commands.spawn((
        WorldPos(pos),
        crate::stacking::render::Depth::Fixed(z::DECAL + 0.6),
        Sprite { image: art.rings[0].clone(), color: Color::srgba(1.0, 1.0, 1.0, 0.9), ..default() },
        Transform::default(),
        Ring { age: 0.0, life },
    ));
}

type PlayerSeat<'a> = (Entity, &'a mut Player, &'a mut WorldPos, &'a mut Visibility);

/// Sinking cars go down: bubbles rise, the driver is thrown out to swim,
/// and the car is removed once it is under.
#[allow(clippy::too_many_arguments)]
pub fn sink_cars(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<WaterArt>,
    mut rng: ResMut<CosmeticRng>,
    mut toast: ResMut<Toast>,
    mut cars: Query<(Entity, &Car, &mut Sinking), Without<Player>>,
    player: Single<PlayerSeat, Without<Car>>,
) {
    let dt = dt(&time);
    let (player_entity, mut player, mut pos, mut visibility) = player.into_inner();
    for (entity, car, mut sinking) in &mut cars {
        let before = sinking.t;
        let step = sinking.tick(dt);
        if step != SinkStep::Sinking && player.driving == Some(entity) {
            player.driving = None;
            commands.entity(entity).remove::<PlayerDriven>();
            pos.0 = car.state.pos;
            *visibility = Visibility::Inherited;
            commands.entity(player_entity).insert(Swimming);
            toast.show("Swim for the quay!");
            info!("water: player thrown out of the sinking car at {:.0}", car.state.pos);
        }
        if step == SinkStep::Gone {
            info!("water: car sank after {:.1} s at {:.0}", sinking.t, car.state.pos);
            commands.entity(entity).despawn();
            continue;
        }
        // Bubbles, thicker as it goes under; a ring now and then.
        let rng = &mut rng.0;
        if (sinking.t / 0.09).floor() != (before / 0.09).floor() {
            let screen = projection::to_screen(car.state.pos) + Vec2::new(rng.range_f32(-9.0, 9.0), rng.range_f32(-2.0, 6.0));
            commands.spawn((
                Sprite::from_color(Color::srgba(0.7, 0.82, 1.0, 0.8), Vec2::splat(if rng.chance(0.3) { 2.0 } else { 1.0 })),
                Transform::from_translation(screen.extend(SPRAY_Z)),
                Spray { vel: Vec2::new(rng.range_f32(-4.0, 4.0), rng.range_f32(8.0, 18.0)), gravity: 0.0, ttl: rng.range_f32(0.3, 0.7) },
            ));
        }
        if (sinking.t / 0.7).floor() != (before / 0.7).floor() {
            spawn_ring(&mut commands, &art, car.state.pos, 1.0);
        }
    }
}

/// A swimmer leaves rings behind as they go.
pub fn swimmer_rings(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<WaterArt>,
    mut since: Local<f32>,
    swimmers: Query<&WorldPos, With<Swimming>>,
) {
    *since += time.delta_secs();
    if *since < 0.3 {
        return;
    }
    *since = 0.0;
    for pos in &swimmers {
        spawn_ring(&mut commands, &art, pos.0, 0.9);
    }
}

/// Draws sinking cars smaller, darker and fading, bobbing as they settle.
/// Runs after cars are placed on screen.
pub fn show_sinking(mut cars: Query<(&Sinking, &mut Transform, &mut Sprite)>) {
    for (sinking, mut transform, mut sprite) in &mut cars {
        let look = sinking.look();
        transform.scale = Vec3::new(look.scale, look.scale, 1.0);
        transform.translation.y += (look.bob - look.settle).round();
        let s = look.shade;
        sprite.color = Color::srgba(s * 0.8, s * 0.9, s, look.alpha);
    }
}

pub fn animate_water(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<WaterArt>,
    mut rings: Query<(Entity, &mut Ring, &mut Sprite), Without<Spray>>,
    mut spray: Query<(Entity, &mut Spray, &mut Transform)>,
) {
    let dt = dt(&time);
    for (entity, mut ring, mut sprite) in &mut rings {
        ring.age += dt;
        if ring.age >= ring.life {
            commands.entity(entity).despawn();
            continue;
        }
        let k = ring.age / ring.life;
        let frame = ((k * art.rings.len() as f32) as usize).min(art.rings.len() - 1);
        if sprite.image != art.rings[frame] {
            sprite.image = art.rings[frame].clone();
        }
        sprite.color = Color::srgba(1.0, 1.0, 1.0, 0.9 * (1.0 - k));
    }
    for (entity, mut drop, mut transform) in &mut spray {
        drop.ttl -= dt;
        if drop.ttl <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        drop.vel.y += drop.gravity * dt;
        transform.translation += (drop.vel * dt).extend(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::island::SHORE;
    use crate::city::layout::{BLOCK, Dir};
    use crate::game::GameRng;
    use crate::vehicle::physics::{CarInput, CarSpec, CarState, collide_with_walls, step};

    #[test]
    fn a_sinking_car_ejects_its_driver_once_then_is_gone() {
        let mut sinking = Sinking::default();
        let mut steps = Vec::new();
        let dt = 1.0 / 60.0;
        let mut t = 0.0;
        loop {
            let s = sinking.tick(dt);
            t += dt;
            steps.push(s);
            if s == SinkStep::Gone {
                break;
            }
            assert!(t < 10.0, "never sank");
        }
        assert_eq!(steps.iter().filter(|s| **s == SinkStep::EjectDriver).count(), 1);
        let eject = steps.iter().position(|s| *s == SinkStep::EjectDriver).unwrap() as f32 * dt;
        assert!((eject - EJECT_AT).abs() < 2.0 * dt, "out after {eject}");
        assert!((t - SINK_TIME).abs() < 2.0 * dt, "gone after {t}");
        assert!((2.0..=3.0).contains(&SINK_TIME));
    }

    #[test]
    fn it_shrinks_darkens_and_fades_as_it_goes_under() {
        let at = |t: f32| Sinking { t, ejected: false }.look();
        let (start, middle, end) = (at(0.0), at(SINK_TIME / 2.0), at(SINK_TIME));
        assert_eq!((start.scale, start.shade, start.alpha), (1.0, 1.0, 1.0));
        assert!(middle.scale < start.scale && end.scale < middle.scale);
        assert!(middle.shade < start.shade && end.shade < middle.shade);
        assert!(end.alpha <= 0.0 && middle.alpha > 0.5);
        assert!(end.settle > start.settle);
        // It bobs while afloat.
        let bobs: Vec<f32> = (0..20).map(|i| at(i as f32 * 0.05).bob).collect();
        assert!(bobs.iter().any(|b| *b > 0.5) && bobs.iter().any(|b| *b < -0.5));
    }

    #[test]
    fn water_stops_a_car_sharply() {
        let mut vel = Vec2::new(0.0, -240.0);
        let dt = 1.0 / 60.0;
        let mut slid = 0.0;
        for _ in 0..30 {
            vel = water_drag(vel, dt);
            slid += vel.length() * dt;
        }
        assert!(vel.length() < 240.0 * 0.2, "still at {}", vel.length());
        // Even a car at top speed stops well short of the barges.
        let mut v = 250.0;
        let mut total = 0.0;
        for _ in 0..(SINK_TIME / dt) as usize {
            v *= (-WATER_DRAG * dt).exp();
            total += v * dt;
        }
        assert!(total < 90.0, "slides {total}");
        assert!(slid > 0.0);
    }

    #[test]
    fn a_car_driven_off_any_quay_ends_up_in_the_water() {
        let island = crate::city::test_island();
        let plan = &island.plan;
        let walls = crate::city::walls::WallIndex::new(island.walls());
        let on_islet = |p: Vec2| plan.islet.world().inflate(SHORE + 4.0).contains(p);
        let mut tried = 0;
        for toward in Dir::ALL {
            // Not where a crane stands on the quay.
            let edges: Vec<Vec2> = plan.quay_edges(toward).into_iter().filter(|e| island.city.landmarks.iter().all(|l| !l.rect.inflate(SHORE).contains(*e))).collect();
            // Some of every coast, the islet's included.
            let picks = edges.iter().step_by(5).chain(edges.iter().filter(|e| on_islet(**e)).take(1));
            for &edge in picks {
                let out = toward.vec();
                let along = if toward.is_vertical() { Vec2::X } else { Vec2::Y };
                // On the shore road, between the lamps and the bollards, floored at the water.
                let start = edge - out * SHORE - along * 0.08 * BLOCK;
                let mut state = CarState::new(start, out.to_angle());
                let dt = 1.0 / 60.0;
                let mut wet = false;
                for _ in 0..240 {
                    state = step(state, CarInput { throttle: 1.0, ..Default::default() }, &CarSpec::CIVILIAN, dt);
                    let near = walls.around(state.pos, crate::vehicle::physics::WALL_REACH);
                    assert_eq!(collide_with_walls(&mut state, &near), 0.0, "{toward:?} from {start}: hit something at {}", state.pos);
                    if plan.is_water(state.pos) {
                        wet = true;
                        break;
                    }
                }
                assert!(wet, "{toward:?} from {start}: never reached the water, stopped at {}", state.pos);
                assert!((state.pos - edge).dot(out) > 0.0, "past the edge");
                tried += 1;
            }
        }
        assert!(tried >= 12, "{tried} shores");
        assert!(Dir::ALL.iter().any(|&d| plan.quay_edges(d).iter().any(|e| on_islet(*e))), "the islet's quays too");
    }

    #[test]
    fn a_bridge_railing_keeps_cars_out_of_the_water() {
        let island = crate::city::test_island();
        let plan = &island.plan;
        let walls = crate::city::walls::WallIndex::new(island.walls());
        for bridge in &plan.bridges {
            let deck = bridge.deck();
            // Swerving hard at a railing, either side, at top speed.
            for side in [1.0, -1.0] {
                let across = if bridge.horizontal() { Vec2::Y } else { Vec2::X } * side;
                let mut state = CarState::new(deck.center(), (across + across.perp()).to_angle());
                state.vel = Vec2::from_angle(state.heading) * 250.0;
                let dt = 1.0 / 60.0;
                for _ in 0..180 {
                    state = step(state, CarInput { throttle: 1.0, ..Default::default() }, &CarSpec::CIVILIAN, dt);
                    let near = walls.around(state.pos, crate::vehicle::physics::WALL_REACH);
                    collide_with_walls(&mut state, &near);
                    assert!(!plan.is_water(state.pos), "went through the railing at {}", state.pos);
                    if !deck.contains(state.pos) {
                        // Only ever off an end of the bridge, never over a side.
                        let (p, lo, hi) = if bridge.horizontal() { (state.pos.y, deck.min.y, deck.max.y) } else { (state.pos.x, deck.min.x, deck.max.x) };
                        assert!((lo - 0.5..=hi + 0.5).contains(&p), "over the side at {}", state.pos);
                        break;
                    }
                }
            }
        }
    }

    #[test]
    fn splashes_and_bubbles_never_draw_from_the_game_rng() {
        use crate::util::rng::Rng;
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(GameRng(Rng::new(5)));
        world.init_resource::<crate::weather::CosmeticRng>();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<WaterArt>();
        world.init_resource::<Toast>();
        world.init_resource::<Messages<Sfx>>();
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_millis(100));
        world.insert_resource(time);
        world.spawn((Player { driving: None }, WorldPos(Vec2::ZERO), Visibility::Hidden));
        let city = crate::city::test_city();
        let wet = city.plan().quay_edges(Dir::West)[0] + Vec2::new(-30.0, 0.0);
        world.insert_resource(city);
        let car = |pos| Car { state: CarState::new(pos, 0.0), spec: CarSpec::CIVILIAN, input: CarInput::default(), health: 100.0, kind: super::super::CarKind::Civilian };
        world.spawn(car(wet));
        world.spawn((car(wet + Vec2::X * 40.0), Sinking { t: 0.53, ejected: false }));
        world.run_system_once(enter_water).unwrap();
        world.run_system_once(sink_cars).unwrap();
        let spray = world.query::<&Spray>().iter(&world).count();
        assert!(spray > 14, "{spray} drops: splash and bubbles ran");
        assert_eq!(world.resource_mut::<GameRng>().0.next_u64(), Rng::new(5).next_u64(), "looks drew from the game's dice");
    }
}
