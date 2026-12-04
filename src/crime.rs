//! Heat (police attention), police pursuit and getting busted.

use bevy::prelude::*;

use crate::art::textures;
use crate::city::layout::{BLOCK, Dir, GRID, ROAD_HALF, lane_point};
use crate::game::{GameRng, GameSet, dt};
use crate::hud::Toast;
use crate::projection::z;
use crate::combat::police::{ARMED_HEAT, Deployed};
use crate::jobs::Wallet;
use crate::player::{ForceExit, Player};
use crate::stacking::render::{DynamicStack, WorldPos};
use crate::vehicle::ai::{ENGAGE, police_goal, police_target, seek};
use crate::vehicle::{BeamImage, Car, CarArt, CarImpact, CarKind, PlayerDriven, PoliceDriver, spawn_car};

pub const MAX_HEAT: f32 = 5.0;
/// Seconds without an offense, out of police sight, before heat cools.
const COOL_DELAY: f32 = 5.0;
const COOL_RATE: f32 = 0.3;
const SIGHT: f32 = 200.0;
const BUST_TIME: f32 = 1.5;

pub struct CrimePlugin;

impl Plugin for CrimePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Heat>()
            .init_resource::<BustTimer>()
            .init_resource::<SirenGlowImage>()
            .init_resource::<DispatchTimer>()
            .add_message::<Offense>()
            .add_systems(Update, police_drive.in_set(GameSet::Ai))
            .add_systems(
                Update,
                (crash_offenses, apply_heat, dispatch_police, bust, flash_sirens).chain().in_set(GameSet::Rules),
            );
    }
}

#[derive(Resource, Default)]
pub struct Heat {
    pub level: f32,
    calm: f32,
}

impl Heat {
    pub fn stars(&self) -> u32 {
        self.level.ceil() as u32
    }
}

/// Something the police care about; the value is heat added.
#[derive(Message)]
pub struct Offense(pub f32);

#[derive(Resource, Default)]
struct BustTimer(f32);

#[derive(Resource, Default)]
struct DispatchTimer(f32);

#[derive(Resource)]
struct SirenGlowImage(Handle<Image>);

impl FromWorld for SirenGlowImage {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        Self(images.add(textures::light_pool(26.0 * crate::projection::PPU, [255, 255, 255], 0.5).to_image()))
    }
}

#[derive(Component)]
struct SirenGlow;

fn crash_offenses(
    mut impacts: MessageReader<CarImpact>,
    player_car: Query<(), With<PlayerDriven>>,
    police: Query<&Car>,
    mut offenses: MessageWriter<Offense>,
) {
    for impact in impacts.read() {
        if !player_car.contains(impact.car) {
            continue;
        }
        match impact.other.and_then(|other| police.get(other).ok()) {
            Some(car) if car.kind == CarKind::Police => {
                offenses.write(Offense(0.8));
            }
            Some(_) if impact.speed > 60.0 => {
                offenses.write(Offense(0.25));
            }
            _ => {}
        }
    }
}

fn apply_heat(
    time: Res<Time>,
    mut heat: ResMut<Heat>,
    mut offenses: MessageReader<Offense>,
    player: Single<&WorldPos, With<Player>>,
    police: Query<&WorldPos, With<PoliceDriver>>,
) {
    for offense in offenses.read() {
        heat.level = (heat.level + offense.0).min(MAX_HEAT);
        heat.calm = 0.0;
    }
    if heat.level <= 0.0 {
        return;
    }
    if police.iter().any(|p| p.0.distance(player.0) < SIGHT) {
        heat.calm = 0.0;
    }
    heat.calm += dt(&time);
    if heat.calm > COOL_DELAY {
        heat.level = (heat.level - COOL_RATE * dt(&time)).max(0.0);
    }
}

fn police_drive(
    player: Single<(&Player, &WorldPos)>,
    player_cars: Query<&Car, Without<PoliceDriver>>,
    mut police: Query<(Entity, &mut Car), With<PoliceDriver>>,
    heat: Res<Heat>,
) {
    let (driver, player) = player.into_inner();
    let target = driver.driving.and_then(|e| player_cars.get(e).ok()).map(|c| c.state);
    // Rank the cars closing in by distance: the nearest takes the front.
    let mut closing: Vec<(Entity, f32)> =
        police.iter().map(|(e, c)| (e, c.state.pos.distance(player.0))).filter(|(_, d)| *d < ENGAGE).collect();
    closing.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (entity, mut car) in &mut police {
        if heat.level <= 0.0 {
            // Called off: cruise away from the player.
            let away = car.state.pos + (car.state.pos - player.0).normalize_or_zero() * 200.0;
            car.input = seek(&car.state, police_target(car.state.pos, away), 90.0);
            continue;
        }
        if let (Some(target), Some(role)) = (target, closing.iter().position(|(e, _)| *e == entity)) {
            let (goal, cruise) = police_goal(role, &car.state, &target);
            car.input = seek(&car.state, goal, cruise);
            continue;
        }
        let goal = police_target(car.state.pos, player.0);
        car.input = seek(&car.state, goal, 230.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch_police(
    mut commands: Commands,
    time: Res<Time>,
    heat: Res<Heat>,
    mut timer: ResMut<DispatchTimer>,
    mut images: ResMut<Assets<Image>>,
    art: Res<CarArt>,
    beam: Res<BeamImage>,
    glow: Res<SirenGlowImage>,
    mut rng: ResMut<GameRng>,
    player: Single<&WorldPos, With<Player>>,
    police: Query<(Entity, &WorldPos), With<PoliceDriver>>,
    deployed: Query<(), With<Deployed>>,
) {
    let player = player.0;
    // Cruisers whose crews are out on foot still count towards the response.
    let mut count = deployed.iter().count();
    for (entity, pos) in &police {
        let far = pos.0.distance(player);
        if far > 900.0 || (heat.level <= 0.0 && far > 320.0) {
            commands.entity(entity).despawn();
        } else {
            count += 1;
        }
    }

    timer.0 -= dt(&time);
    let wanted = heat.stars().min(4) as usize;
    if count >= wanted || timer.0 > 0.0 {
        return;
    }
    for _ in 0..20 {
        let rng = &mut rng.0;
        let dir = *rng.pick(&Dir::ALL);
        let road = rng.range_i32(0, GRID);
        let along = rng.range_i32(0, GRID - 1) as f32 * BLOCK + rng.range_f32(ROAD_HALF + 20.0, BLOCK - ROAD_HALF - 20.0);
        let pos = lane_point(dir, road, along);
        if !(320.0..480.0).contains(&pos.distance(player)) {
            continue;
        }
        let heading = (player - pos).to_angle();
        let car = spawn_car(&mut commands, &mut images, &art, &beam.0, CarKind::Police, 0, pos, heading);
        commands.entity(car).insert(PoliceDriver).with_child((
            Sprite::from_image(glow.0.clone()),
            Transform::from_xyz(0.0, 0.0, z::UNDER_OBJECTS + 0.1),
            SirenGlow,
        ));
        timer.0 = 1.5;
        break;
    }
}

#[allow(clippy::too_many_arguments)]
fn bust(
    time: Res<Time>,
    mut timer: ResMut<BustTimer>,
    mut heat: ResMut<Heat>,
    mut wallet: ResMut<Wallet>,
    mut toast: ResMut<Toast>,
    mut exits: MessageWriter<ForceExit>,
    player: Single<(&Player, &WorldPos)>,
    cars: Query<&Car>,
    police: Query<&WorldPos, With<PoliceDriver>>,
) {
    let (player, pos) = player.into_inner();
    let speed = player.driving.and_then(|e| cars.get(e).ok()).map_or(0.0, |c| c.state.vel.length());
    let reach = if player.driving.is_some() { 34.0 } else { 26.0 };
    // At armed heat on foot it's a shootout, not an arrest.
    let arrest = player.driving.is_some() || heat.level < ARMED_HEAT;
    let cornered =
        arrest && heat.level > 0.0 && speed < 30.0 && police.iter().any(|p| p.0.distance(pos.0) < reach);
    timer.0 = if cornered { timer.0 + dt(&time) } else { (timer.0 - dt(&time) * 0.5).max(0.0) };
    if timer.0 < BUST_TIME {
        return;
    }
    timer.0 = 0.0;
    heat.level = 0.0;
    let fine = (wallet.cash / 4).max(100).min(wallet.cash);
    wallet.cash -= fine;
    toast.show(format!("BUSTED  -${fine}"));
    exits.write(ForceExit);
}

/// A police car, driving or parked with its crew out.
type Cruiser = Or<(With<PoliceDriver>, With<Deployed>)>;

fn flash_sirens(
    time: Res<Time>,
    mut stacks: Query<(&mut DynamicStack, &Children), Cruiser>,
    mut glows: Query<&mut Sprite, With<SirenGlow>>,
) {
    let frame = (time.elapsed_secs() * 5.0) as usize % 2;
    let color = if frame == 0 { Color::srgba(1.0, 0.2, 0.25, 1.0) } else { Color::srgba(0.25, 0.45, 1.0, 1.0) };
    for (mut stack, children) in &mut stacks {
        stack.frame = frame;
        for child in children {
            if let Ok(mut sprite) = glows.get_mut(*child) {
                sprite.color = color;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_round_heat_up() {
        let heat = |level| Heat { level, calm: 0.0 };
        assert_eq!(heat(0.0).stars(), 0);
        assert_eq!(heat(0.4).stars(), 1);
        assert_eq!(heat(2.0).stars(), 2);
    }
}
