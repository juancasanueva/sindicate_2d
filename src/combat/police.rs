//! Officers who get out of their cruisers at high heat and shoot back.

use bevy::prelude::*;

use super::{Downed, Health, Knocked, ray, spawn_tracer};
use crate::audio::{Sfx, Sound};
use crate::city::{City, FootWalls, Walls};
use crate::crime::Heat;
use crate::game::{GameRng, dt};
use crate::player::{Fleeing, Gait, PersonArt, Player};
use crate::stacking::render::{DynamicStack, Heading, WorldPos, dynamic_stack};
use crate::street::Panic;
use crate::vehicle::physics::{CarInput, circle_vs_rect};
use crate::vehicle::{Car, PlayerDriven, PoliceDriver};

/// Heat at which police leave their cars.
pub const ARMED_HEAT: f32 = 2.0;
const DEPLOY_RANGE: f32 = 110.0;
const STAND_OFF: f32 = 70.0;
const WALK: f32 = 38.0;

/// Someone on foot who walks up to the player and shoots: a police officer,
/// or (with `Rival`) a gang member.
#[derive(Component, Debug)]
pub struct Officer {
    pub hp: f32,
    cooldown: f32,
}

impl Officer {
    /// `cooldown` is the wait before the first shot.
    pub fn new(hp: f32, cooldown: f32) -> Self {
        Self { hp, cooldown }
    }
}

/// A gang member who shoots like an officer but isn't police: shooting them
/// draws no extra heat, and they don't stand down when the heat is gone.
#[derive(Component, Debug)]
pub struct Rival;

/// A cruiser whose crew is out on foot.
#[derive(Component)]
pub struct Deployed;

/// Chance an officer's shot lands from `distance` away.
pub fn hit_chance(distance: f32) -> f32 {
    (0.75 - distance / 250.0).clamp(0.15, 0.7)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn deploy_officers(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    art: Res<PersonArt>,
    heat: Res<Heat>,
    mut rng: ResMut<GameRng>,
    player: Single<(&Player, &WorldPos)>,
    mut cruisers: Query<(Entity, &mut Car), With<PoliceDriver>>,
    player_cars: Query<&Car, (With<PlayerDriven>, Without<PoliceDriver>)>,
) {
    if heat.level < ARMED_HEAT {
        return;
    }
    let (player, target) = player.into_inner();
    let player_speed = player.driving.and_then(|e| player_cars.get(e).ok()).map_or(0.0, |c| c.state.vel.length());
    if player_speed > 60.0 {
        return;
    }
    for (entity, mut car) in &mut cruisers {
        if car.state.pos.distance(target.0) > DEPLOY_RANGE || car.state.vel.length() > 45.0 {
            continue;
        }
        car.input = CarInput { throttle: 0.0, steer: 0.0, handbrake: true };
        commands.entity(entity).remove::<PoliceDriver>().insert(Deployed);
        let side = car.state.forward().perp() * 12.0;
        for door in [side, -side] {
            let pos = car.state.pos + door;
            commands.spawn((
                dynamic_stack(&mut images, art.police.clone(), pos, (target.0 - pos).to_angle()),
                Gait::default(),
                Officer::new(60.0, rng.0.range_f32(0.6, 1.4)),
                super::weapons::Cop,
            ));
        }
    }
}

type ParkedCruiser = (With<Deployed>, Without<PlayerDriven>);
type PoliceOnFoot = (With<Officer>, Without<Rival>);

/// With the heat gone, officers walk off and their cruisers leave the scene.
pub(super) fn stand_down(
    mut commands: Commands,
    heat: Res<Heat>,
    player: Single<&WorldPos, With<Player>>,
    officers: Query<(Entity, &WorldPos), PoliceOnFoot>,
    cruisers: Query<(Entity, &WorldPos), ParkedCruiser>,
) {
    if heat.level > 0.0 {
        return;
    }
    for (entity, pos) in &officers {
        let away = (pos.0 - player.0).normalize_or_zero();
        commands.entity(entity).remove::<Officer>().insert(Fleeing { vel: away * 35.0, ttl: 6.0 });
    }
    for (entity, pos) in &cruisers {
        if pos.0.distance(player.0) > 320.0 {
            commands.entity(entity).despawn();
        }
    }
}

type OfficerParts<'a> = (&'a mut Officer, &'a mut WorldPos, &'a mut Heading, &'a mut Gait, &'a mut DynamicStack, Has<Rival>);

#[allow(clippy::too_many_arguments)]
pub(super) fn officers_act(
    mut commands: Commands,
    time: Res<Time>,
    (walls, foot, city): (Res<Walls>, Res<FootWalls>, Res<City>),
    downed: Res<Downed>,
    mut rng: ResMut<GameRng>,
    mut officers: Query<OfficerParts, (Without<Knocked>, Without<Player>)>,
    player: Single<(&Player, &WorldPos, &mut Health)>,
    mut cars: Query<&mut Car>,
    mut writers: (MessageWriter<Sfx>, MessageWriter<Panic>),
) {
    let dt = dt(&time);
    let (player, target, mut health) = player.into_inner();
    let (sfx, panic) = &mut writers;
    for (mut officer, mut pos, mut heading, mut gait, mut stack, rival) in &mut officers {
        let to = target.0 - pos.0;
        let distance = to.length();
        heading.0 = to.to_angle();
        // Gang members keep coming until they can see who they are shooting at.
        let blind = rival && {
            let dir = to / distance.max(0.01);
            ray::cast::<()>(pos.0 + dir * 4.0, dir, distance, &walls.0.along(pos.0 + dir * 4.0, dir, distance), &[]).0 < distance - 4.0
        };
        if distance > STAND_OFF || (blind && distance > 12.0) {
            // Out of sight, they go round the blocks along the roads.
            let goal = if blind { crate::vehicle::ai::foot_target(city.plan(), pos.0, target.0) } else { target.0 };
            let way = (goal - pos.0).normalize_or_zero();
            let mut next = pos.0 + way * WALK * dt;
            // On foot, the water's edge stops them too.
            for wall in &foot.0.around(next, 6.0) {
                if let Some((push, _)) = circle_vs_rect(next, 3.0, *wall) {
                    next += push;
                }
            }
            stack.frame = gait.step(next.distance(pos.0));
            pos.0 = next;
        } else {
            stack.frame = gait.step(0.0);
        }

        officer.cooldown -= dt;
        if officer.cooldown > 0.0 || distance > 180.0 || downed.0.is_some() {
            continue;
        }
        officer.cooldown = rng.0.range_f32(1.2, 1.9);
        let dir = to / distance;
        let origin = pos.0 + dir * 4.0;
        let (clear, _) = ray::cast::<()>(origin, dir, distance, &walls.0.along(origin, dir, distance), &[]);
        if clear < distance - 4.0 {
            continue; // No line of sight.
        }
        let hit = rng.0.chance(hit_chance(distance));
        let end = if hit { target.0 } else { target.0 + dir.perp() * rng.0.range_f32(-14.0, 14.0) + dir * 20.0 };
        match (hit, player.driving) {
            (true, Some(car)) => {
                if let Ok(mut car) = cars.get_mut(car) {
                    car.health = (car.health - 6.0).max(0.0);
                }
                health.hurt(3.0);
            }
            (true, None) => health.hurt(9.0),
            _ => {}
        }
        sfx.write(Sfx { sound: Sound::Gunshot, pos: origin, loudness: 0.8 });
        panic.write(Panic { pos: origin, radius: 120.0 });
        spawn_tracer(&mut commands, origin, end, Color::srgb(1.4, 1.8, 3.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn officers_aim_worse_from_afar() {
        assert!(hit_chance(20.0) > hit_chance(120.0));
        assert!(hit_chance(0.0) <= 0.7 && hit_chance(1000.0) >= 0.15);
    }
}
