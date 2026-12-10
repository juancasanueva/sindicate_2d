//! Street life: pedestrians walking the sidewalks around the player, and the
//! panic that sends them running.

use bevy::prelude::*;

use crate::city::layout::{BLOCK, GRID, ROAD_HALF};
use crate::game::{GameRng, GameSet, dt};
use crate::player::{Fleeing, Gait, Player, PersonArt};
use crate::stacking::render::{DynamicStack, Heading, WorldPos, dynamic_stack};
use crate::util::rng::Rng;
use crate::vehicle::CarImpact;

/// Sidewalk walking line, measured from the road center line.
const RING_INSET: f32 = ROAD_HALF + 6.0;
const POPULATION: usize = 64;
const SPAWN_RADIUS: f32 = 400.0;
const DESPAWN_RADIUS: f32 = 600.0;
/// New walkers appear at least this far from the player, out of view.
const SPAWN_MIN: f32 = 230.0;
/// Blocks this many either side of the player's are tried for new walkers:
/// enough to reach `SPAWN_RADIUS`, however big the city.
const SPAWN_REACH: i32 = 3;

/// A block near `center` whose sidewalk a new walker might start on: one
/// within reach of the center's block, on the grid, every one alike.
pub fn spawn_block(rng: &mut Rng, center: Vec2) -> IVec2 {
    let here = (center / BLOCK).floor().as_ivec2();
    let pick = |rng: &mut Rng, c: i32| rng.range_i32((c - SPAWN_REACH).max(0), (c + SPAWN_REACH).min(GRID - 1));
    let x = pick(rng, here.x.clamp(0, GRID - 1));
    IVec2::new(x, pick(rng, here.y.clamp(0, GRID - 1)))
}

pub struct StreetPlugin;

impl Plugin for StreetPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Panic>()
            .add_systems(Update, walk_sidewalks.in_set(GameSet::Physics))
            .add_systems(Update, (crashes_cause_panic, spread_panic, keep_population).chain().in_set(GameSet::Rules));
    }
}

/// Something scary happened at `pos`; everyone within `radius` runs.
#[derive(Message, Clone, Copy, Debug)]
pub struct Panic {
    pub pos: Vec2,
    pub radius: f32,
}

/// Someone strolling around one block.
#[derive(Component, Debug)]
pub struct Pedestrian {
    block: IVec2,
    /// Distance walked along the ring.
    t: f32,
    speed: f32,
}

/// The sidewalk loop around a block.
pub fn ring(block: IVec2) -> Rect {
    let min = block.as_vec2() * BLOCK + Vec2::splat(RING_INSET);
    let max = (block + IVec2::ONE).as_vec2() * BLOCK - Vec2::splat(RING_INSET);
    Rect::from_corners(min, max)
}

/// Position and walking direction `t` along the loop (counter-clockwise).
pub fn ring_point(rect: Rect, t: f32) -> (Vec2, Vec2) {
    let (w, h) = (rect.width(), rect.height());
    let t = t.rem_euclid(2.0 * (w + h));
    if t < w {
        (rect.min + Vec2::new(t, 0.0), Vec2::X)
    } else if t < w + h {
        (Vec2::new(rect.max.x, rect.min.y + t - w), Vec2::Y)
    } else if t < 2.0 * w + h {
        (rect.max - Vec2::new(t - w - h, 0.0), Vec2::NEG_X)
    } else {
        (Vec2::new(rect.min.x, rect.max.y - (t - 2.0 * w - h)), Vec2::NEG_Y)
    }
}

fn walk_sidewalks(
    time: Res<Time>,
    mut people: Query<(&mut Pedestrian, &mut WorldPos, &mut Heading, &mut Gait, &mut DynamicStack)>,
) {
    let dt = dt(&time);
    for (mut walker, mut pos, mut heading, mut gait, mut stack) in &mut people {
        walker.t += walker.speed * dt;
        let (next, dir) = ring_point(ring(walker.block), walker.t);
        stack.frame = gait.step(next.distance(pos.0));
        pos.0 = next;
        heading.0 = dir.to_angle();
    }
}

fn crashes_cause_panic(mut impacts: MessageReader<CarImpact>, cars: Query<&WorldPos>, mut panic: MessageWriter<Panic>) {
    for impact in impacts.read() {
        if impact.speed > 40.0
            && let Ok(pos) = cars.get(impact.car)
        {
            panic.write(Panic { pos: pos.0, radius: 70.0 });
        }
    }
}

fn spread_panic(
    mut commands: Commands,
    mut events: MessageReader<Panic>,
    mut rng: ResMut<GameRng>,
    people: Query<(Entity, &WorldPos), With<Pedestrian>>,
) {
    for panic in events.read() {
        for (entity, pos) in &people {
            let away = pos.0 - panic.pos;
            if away.length() > panic.radius {
                continue;
            }
            let dir = away.try_normalize().unwrap_or(Vec2::X).rotate(Vec2::from_angle(rng.0.range_f32(-0.4, 0.4)));
            commands
                .entity(entity)
                .remove::<Pedestrian>()
                .insert(Fleeing { vel: dir * rng.0.range_f32(60.0, 85.0), ttl: rng.0.range_f32(4.0, 7.0) });
        }
    }
}

fn keep_population(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut rng: ResMut<GameRng>,
    art: Res<PersonArt>,
    player: Single<&WorldPos, With<Player>>,
    people: Query<(Entity, &WorldPos), With<Pedestrian>>,
    mut first: Local<bool>,
) {
    let center = player.0;
    let mut alive = 0;
    for (entity, pos) in &people {
        if pos.0.distance(center) > DESPAWN_RADIUS {
            commands.entity(entity).despawn();
        } else {
            alive += 1;
        }
    }
    // The first fill may start next to the player; later ones stay out of view.
    let min = if *first { SPAWN_MIN } else { 40.0 };
    *first = true;
    let rng = &mut rng.0;
    for _ in alive..POPULATION {
        for _attempt in 0..6 {
            let block = spawn_block(rng, center);
            let rect = ring(block);
            let t = rng.range_f32(0.0, 2.0 * (rect.width() + rect.height()));
            let (pos, dir) = ring_point(rect, t);
            let d = pos.distance(center);
            if d < min || d > SPAWN_RADIUS {
                continue;
            }
            let speed = rng.range_f32(14.0, 24.0) * if rng.chance(0.5) { 1.0 } else { -1.0 };
            let facing = if speed > 0.0 { dir } else { -dir };
            commands.spawn((
                dynamic_stack(&mut images, rng.pick(&art.people).clone(), pos, facing.to_angle()),
                Gait::default(),
                Pedestrian { block, t, speed },
            ));
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::layout::{CityLayout, on_road};

    #[test]
    fn the_ring_is_a_closed_loop() {
        let rect = ring(IVec2::new(2, 3));
        let perimeter = 2.0 * (rect.width() + rect.height());
        let (start, _) = ring_point(rect, 0.0);
        let (end, _) = ring_point(rect, perimeter - 0.01);
        assert!(start.distance(end) < 0.05);
        let mut last = start;
        for i in 1..400 {
            let (p, dir) = ring_point(rect, i as f32 * perimeter / 400.0);
            assert!(p.distance(last) < perimeter / 400.0 + 0.01, "jump at step {i}");
            assert!((dir.length() - 1.0).abs() < 1e-5);
            last = p;
        }
    }

    #[test]
    fn new_walkers_are_tried_on_every_sidewalk_near_the_player_and_only_there() {
        let mut rng = Rng::new(9);
        for center in [Vec2::new(800.0, 800.0), Vec2::new(10.0, 10.0), Vec2::new(1580.0, 900.0), Vec2::new(700.0, -60.0)] {
            let mut tried = std::collections::HashSet::new();
            for _ in 0..3000 {
                let block = spawn_block(&mut rng, center);
                assert!(block.cmpge(IVec2::ZERO).all() && block.cmplt(IVec2::splat(GRID)).all(), "{block} off the grid");
                tried.insert(block);
            }
            // Every block with a stretch of sidewalk within the spawn radius is tried.
            for bx in 0..GRID {
                for by in 0..GRID {
                    let rect = ring(IVec2::new(bx, by));
                    let near = (0..200).any(|i| ring_point(rect, i as f32 * 4.0).0.distance(center) <= SPAWN_RADIUS);
                    if near {
                        assert!(tried.contains(&IVec2::new(bx, by)), "{center}: block {bx},{by} never tried");
                    }
                }
            }
            assert!(tried.len() <= ((2 * SPAWN_REACH + 1) * (2 * SPAWN_REACH + 1)) as usize);
        }
    }

    #[test]
    fn walkers_stay_on_sidewalks() {
        let city = CityLayout::generate(42);
        for bx in 0..GRID {
            for by in 0..GRID {
                let rect = ring(IVec2::new(bx, by));
                for i in 0..64 {
                    let (p, _) = ring_point(rect, i as f32 * 20.0);
                    assert!(!on_road(p), "{p} on a road");
                    assert!(city.buildings.iter().all(|b| !b.rect.contains(p)), "{p} inside a building");
                }
            }
        }
    }
}
