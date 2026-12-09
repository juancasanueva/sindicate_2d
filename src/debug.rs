//! Headless-friendly checks: scripted input and an automatic screenshot.
//!
//! - `SINDICATE_SCREENSHOT=path.png` renders the game into an offscreen image
//!   (so it works even when the window is hidden), saves it after
//!   `SINDICATE_SHOT_AT` seconds (default 4) and quits.
//! - `SINDICATE_DEMO=drive` gets into the nearest car and drives in a circle.
//! - `SINDICATE_DEMO=sort` stands people around one tall building: magenta ones behind it (must be hidden), uniformed ones in front.
//! - `SINDICATE_DEMO=sortall` puts a person every 3 units along every sidewalk (`SINDICATE_SORT_RUN=1` makes them run).
//! - `SINDICATE_ZCHECK=1` logs every sprite drawn over a building that should hide it.
//! - `SINDICATE_DEMO=shoot` fires at the nearest bystander until the police turn up.
//! - `SINDICATE_DEMO=wreck` damages the parked cars nearby: dents, smoke, and one that burns and blows up.
//! - `SINDICATE_DEMO=gear` drops a downed officer's gear by the player, picks it up, switches weapon and fires.
//! - `SINDICATE_DEMO=story` reads through Vera's lines and does her first three jobs (logged).
//! - `SINDICATE_DEMO=boxin` sits in a car with heat up and waits for the police to box it in.
//! - `SINDICATE_DEMO=heli` drives east at five stars until a roadblock goes up ahead, stops short
//!   of it and waits under the helicopter's searchlight (logged).

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use crate::camera::MainCamera;

use crate::game::GameSet;
use crate::player::Player;
use crate::stacking::render::WorldPos;
use crate::vehicle::Car;

pub struct DebugPlugin;

impl Plugin for DebugPlugin {
    fn build(&self, app: &mut App) {
        if let Ok(path) = std::env::var("SINDICATE_SCREENSHOT") {
            let at = std::env::var("SINDICATE_SHOT_AT").ok().and_then(|s| s.parse().ok()).unwrap_or(4.0);
            app.insert_resource(Capture { path, at, taken: None, target: Handle::default() })
                .add_systems(PostStartup, render_offscreen)
                .add_systems(Update, capture);
        }
        if std::env::var("SINDICATE_ZCHECK").is_ok() {
            app.add_systems(Update, zcheck.after(GameSet::Present));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("sortall") {
            app.add_systems(PostStartup, demo_sort_all);
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("sort") {
            app.add_systems(PostStartup, demo_sort);
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("shoot") {
            app.add_systems(Update, demo_shoot.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("wreck") {
            app.add_systems(Update, demo_wreck.before(GameSet::Physics));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("gear") {
            app.add_systems(Update, demo_gear.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("story") {
            app.add_systems(Update, demo_story.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("boxin") {
            app.add_systems(Update, demo_box_in.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("heli") {
            app.add_systems(Update, demo_heli.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("drive") {
            app.add_systems(Update, demo_drive.before(GameSet::Input));
        }
    }
}

#[derive(Resource)]
struct Capture {
    path: String,
    at: f32,
    taken: Option<f32>,
    target: Handle<Image>,
}

fn render_offscreen(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut capture: ResMut<Capture>,
    window: Single<&Window>,
    camera: Single<Entity, With<MainCamera>>,
) {
    let size = window.resolution.physical_size();
    let target = Image::new_target_texture(size.x, size.y, TextureFormat::Bgra8UnormSrgb, None);
    capture.target = images.add(target);
    commands.entity(*camera).insert(RenderTarget::Image(capture.target.clone().into()));
}

fn capture(mut commands: Commands, time: Res<Time>, mut capture: ResMut<Capture>, mut exit: MessageWriter<AppExit>) {
    let now = time.elapsed_secs();
    match capture.taken {
        None if now >= capture.at => {
            commands.spawn(Screenshot::image(capture.target.clone())).observe(save_to_disk(capture.path.clone()));
            capture.taken = Some(now);
        }
        Some(taken) if now > taken + 1.0 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

fn demo_drive(
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut entered: Local<bool>,
    player: Single<&mut WorldPos, With<Player>>,
    cars: Query<&WorldPos, (With<Car>, Without<Player>)>,
) {
    let now = time.elapsed_secs();
    if !*entered && now > 0.5 {
        // Walk up to the nearest car first.
        let mut pos = player.into_inner();
        if let Some(car) = cars.iter().min_by(|a, b| a.0.distance(pos.0).total_cmp(&b.0.distance(pos.0))) {
            pos.0 = car.0 + Vec2::new(0.0, -12.0);
        }
        keys.press(KeyCode::KeyE);
        *entered = true;
        return;
    }
    keys.release(KeyCode::KeyE);
    if *entered {
        keys.press(KeyCode::KeyW);
        if now > 1.5 {
            keys.press(KeyCode::KeyA);
        }
    }
}

fn demo_wreck(
    time: Res<Time>,
    mut done: Local<bool>,
    player: Single<&WorldPos, With<Player>>,
    mut cars: Query<(Entity, &mut Car)>,
    mut impacts: MessageWriter<crate::vehicle::CarImpact>,
) {
    if *done || time.elapsed_secs() < 0.5 {
        return;
    }
    *done = true;
    let mut near: Vec<_> = cars.iter_mut().collect();
    near.sort_by(|a, b| a.1.state.pos.distance(player.0).total_cmp(&b.1.state.pos.distance(player.0)));
    let mut near = near.into_iter();
    if let Some((_, mut car)) = near.next() {
        car.health = 25.0;
    }
    if let Some((_, mut car)) = near.next() {
        car.health = 0.0;
    }
    for (entity, car) in near.take(3) {
        let forward = car.state.forward();
        for toward in [forward, Vec2::new(forward.y, -forward.x)] {
            impacts.write(crate::vehicle::CarImpact { car: entity, other: None, speed: 140.0, toward });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn demo_gear(
    mut commands: Commands,
    time: Res<Time>,
    art: Res<crate::combat::weapons::PickupArt>,
    mut step: Local<u32>,
    mut rng: ResMut<crate::game::GameRng>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut shots: MessageWriter<crate::combat::ShootAt>,
    player: Single<&mut WorldPos, With<Player>>,
    pickups: Query<&WorldPos, (With<crate::combat::weapons::Pickup>, Without<Player>)>,
) {
    let now = time.elapsed_secs();
    let mut pos = player.into_inner();
    keys.release(KeyCode::KeyQ);
    match *step {
        0 if now > 0.5 => {
            let cop = commands.spawn((WorldPos(pos.0 + Vec2::new(18.0, 0.0)), crate::combat::weapons::Cop)).id();
            crate::combat::knock_down(&mut commands, cop, Vec2::ZERO, &mut rng.0);
            // Drops are random: always leave a vest too, so armour shows.
            crate::combat::weapons::spawn_pickup(&mut commands, &art, crate::combat::weapons::Pickup::Vest(50.0), pos.0 + Vec2::new(10.0, 8.0));
            *step = 1;
        }
        1 if now > 2.5 => match pickups.iter().next() {
            Some(pickup) => pos.0 = pickup.0,
            None => *step = 2,
        },
        2 if now > 3.0 => {
            keys.press(KeyCode::KeyQ);
            *step = 3;
        }
        3 if now > 3.4 => {
            shots.write(crate::combat::ShootAt(pos.0 + Vec2::new(-60.0, -20.0)));
        }
        _ => {}
    }
}

/// Skips each line after a beat, takes a fresh car to the shop for the
/// delivery jobs, and sets the torch target alight.
#[allow(clippy::too_many_arguments)]
fn demo_story(
    time: Res<Time>,
    mut last: Local<f32>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    city: Res<crate::city::City>,
    (dialogue, story): (Res<crate::story::Dialogue>, Res<crate::story::Story>),
    mut heat: ResMut<crate::crime::Heat>,
    player: Single<(&Player, &mut WorldPos)>,
    mut cars: Query<(&mut Car, Has<crate::story::TorchTarget>), Without<Player>>,
) {
    let now = time.elapsed_secs();
    keys.release(KeyCode::Space);
    keys.release(KeyCode::KeyE);
    if now - *last < 0.6 || now < 0.5 {
        return;
    }
    *last = now;
    if let Some(line) = dialogue.line() {
        info!("story: debt {} job {:?}: {line}", story.debt, story.job());
        keys.press(KeyCode::Space);
        return;
    }
    let (player, mut pos) = player.into_inner();
    match (story.job(), player.driving) {
        (crate::story::Job::Torch, _) => {
            if let Some((mut car, _)) = cars.iter_mut().find(|(_, target)| *target) {
                car.health = 0.0;
            }
        }
        (_, None) => {
            // Walk up to a clean civilian car and get in.
            let car = cars.iter().filter(|(c, _)| c.kind == crate::vehicle::CarKind::Civilian && c.health >= 90.0).map(|(c, _)| c.state.pos).min_by(|a, b| a.distance(pos.0).total_cmp(&b.distance(pos.0)));
            if let Some(at) = car {
                pos.0 = at + Vec2::new(0.0, -12.0);
                keys.press(KeyCode::KeyE);
            }
        }
        (_, Some(entity)) => {
            if let Ok((mut car, _)) = cars.get_mut(entity) {
                car.state.pos = city.0.garage_drop;
                car.state.vel = Vec2::ZERO;
                // Stealing it raised the heat; pretend it was lost on the way.
                heat.level = 0.0;
            }
        }
    }
}

fn demo_box_in(
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut entered: Local<bool>,
    mut heat: ResMut<crate::crime::Heat>,
    player: Single<&mut WorldPos, With<Player>>,
    cars: Query<&WorldPos, (With<Car>, Without<Player>)>,
) {
    if !*entered && time.elapsed_secs() > 0.5 {
        let mut pos = player.into_inner();
        if let Some(car) = cars.iter().min_by(|a, b| a.0.distance(pos.0).total_cmp(&b.0.distance(pos.0))) {
            pos.0 = car.0 + Vec2::new(0.0, -12.0);
        }
        keys.press(KeyCode::KeyE);
        *entered = true;
        return;
    }
    keys.release(KeyCode::KeyE);
    // Wanted, but too few stars for the officers to get out and shoot.
    heat.level = heat.level.max(1.5);
}

/// Gets in a car, sets five stars, drives east along a road until a
/// roadblock is up ahead, stops short of it and sits under the searchlight.
#[allow(clippy::too_many_arguments)]
fn demo_heli(
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut step: Local<u32>,
    mut logged: Local<f32>,
    mut heat: ResMut<crate::crime::Heat>,
    mut dialogue: ResMut<crate::story::Dialogue>,
    player: Single<(&Player, &mut WorldPos)>,
    mut cars: Query<&mut Car, Without<Player>>,
    blocks: Query<&WorldPos, (With<crate::crime::Roadblock>, Without<Player>)>,
    helis: Query<&crate::heli::Helicopter>,
) {
    use crate::city::layout::{BLOCK, Dir, lane_point};
    let now = time.elapsed_secs();
    let (player, mut pos) = player.into_inner();
    keys.release(KeyCode::KeyE);
    heat.level = crate::crime::MAX_HEAT;
    // Vera's opening lines would cover the view.
    while dialogue.line().is_some() {
        dialogue.advance();
    }
    match (*step, player.driving) {
        (0, None) if now > 0.5 => {
            let nearest = cars.iter().map(|c| c.state.pos).min_by(|a, b| a.distance(pos.0).total_cmp(&b.distance(pos.0)));
            if let Some(at) = nearest {
                pos.0 = at + Vec2::new(0.0, -12.0);
                keys.press(KeyCode::KeyE);
                *step = 1;
            }
        }
        (1, Some(entity)) => {
            // A long straight run east along road 3.
            if let Ok(mut car) = cars.get_mut(entity) {
                car.state = crate::vehicle::physics::CarState::new(lane_point(Dir::East, 3, 1.6 * BLOCK), 0.0);
            }
            info!("heli demo: driving east from {}", lane_point(Dir::East, 3, 1.6 * BLOCK));
            *step = 2;
        }
        (2, Some(entity)) => {
            let Ok(car) = cars.get(entity) else { return };
            let ahead = blocks.iter().map(|b| b.0.x - car.state.pos.x).filter(|d| *d > 0.0).fold(f32::INFINITY, f32::min);
            if ahead < 110.0 {
                keys.release(KeyCode::KeyW);
                keys.press(KeyCode::KeyS);
                info!("heli demo: braking {ahead:.0} short of the roadblock");
                *step = 3;
            } else {
                keys.press(KeyCode::KeyW);
            }
        }
        (3, Some(entity)) if cars.get(entity).is_ok_and(|c| c.state.forward_speed() < 5.0) => {
            keys.release(KeyCode::KeyS);
            info!("heli demo: stopped at {}", pos.0);
            *step = 4;
        }
        _ => {}
    }
    if now - *logged >= 1.0 {
        *logged = now;
        let blocks: Vec<String> = blocks.iter().map(|b| format!("{:.0}", b.0)).collect();
        for heli in &helis {
            info!(
                "heli demo t={now:.0}: player {:.0}, roadblock {blocks:?}, helicopter over {:.0}, spot {:.0} away from the player",
                pos.0,
                heli.ground,
                heli.spot.distance(pos.0)
            );
        }
    }
}

fn demo_shoot(
    time: Res<Time>,
    mut shots: MessageWriter<crate::combat::ShootAt>,
    player: Single<&WorldPos, With<Player>>,
    people: Query<&WorldPos, (With<crate::street::Pedestrian>, Without<Player>)>,
    officers: Query<&WorldPos, (With<crate::combat::police::Officer>, Without<Player>)>,
) {
    if time.elapsed_secs() < 1.0 {
        return;
    }
    let nearest = |q: &mut dyn Iterator<Item = &WorldPos>| {
        q.map(|p| p.0).min_by(|a, b| a.distance(player.0).total_cmp(&b.distance(player.0)))
    };
    let target = nearest(&mut officers.iter()).or_else(|| nearest(&mut people.iter()));
    if let Some(target) = target {
        shots.write(crate::combat::ShootAt(target));
    }
}

fn demo_sort(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    art: Res<crate::player::PersonArt>,
    buildings: Query<&crate::city::Building>,
    player: Single<&mut WorldPos, With<Player>>,
) {
    // The tallest building near the middle of the city.
    let middle = Vec2::splat(800.0);
    let Some(building) = buildings
        .iter()
        .filter(|b| b.rect.center().distance(middle) < 450.0)
        .max_by(|a, b| a.screen_rect.height().total_cmp(&b.screen_rect.height()))
    else {
        return;
    };
    let (rect, c) = (building.rect, building.rect.center());
    // Magenta people stand where the building must hide them, uniformed ones
    // where they must be drawn over it.
    let behind = [
        Vec2::new(c.x, rect.max.y + 4.0),
        Vec2::new(rect.max.x - 2.0, rect.max.y + 4.0),
        Vec2::new(rect.min.x - 4.0, c.y),
        Vec2::new(rect.min.x - 4.0, rect.min.y + 2.0),
        Vec2::new(rect.min.x - 4.0, rect.max.y + 4.0),
    ];
    let in_front = [
        Vec2::new(c.x, rect.min.y - 4.0),
        Vec2::new(rect.max.x + 4.0, c.y),
        Vec2::new(rect.max.x + 4.0, rect.max.y + 4.0),
        Vec2::new(rect.min.x - 4.0, rect.min.y - 4.0),
        Vec2::new(rect.max.x + 4.0, rect.min.y - 4.0),
    ];
    let magenta = crate::art::models::Look {
        shirt: crate::stacking::sheet::Voxel::glow(255, 0, 255),
        ..crate::art::models::Look::police()
    };
    let hidden = crate::player::person_frames(magenta);
    for pos in behind {
        commands.spawn(crate::stacking::render::dynamic_stack(&mut images, hidden.clone(), pos, 0.0));
    }
    for pos in in_front {
        commands.spawn(crate::stacking::render::dynamic_stack(&mut images, art.police.clone(), pos, 0.0));
    }
    // The camera follows the player: park them well south of the building.
    player.into_inner().0 = Vec2::new(c.x - 60.0, rect.min.y - 60.0);
}


type Checked<'a> = (Entity, &'a WorldPos, &'a crate::stacking::render::Depth, &'a Transform, Option<&'a Name>);

/// Logs every sprite drawn over a building that should hide it.
fn zcheck(
    mut reported: Local<usize>,
    images: Res<Assets<Image>>,
    buildings: Query<(&crate::city::Building, &Sprite)>,
    things: Query<Checked, Without<crate::city::Building>>,
) {
    if *reported > 40 {
        return;
    }
    let opaque = |b: &crate::city::Building, sprite: &Sprite, p: Vec2| -> bool {
        let Some(image) = images.get(&sprite.image) else { return false };
        let (x, y) = ((p.x - b.screen_rect.min.x) as i64, (b.screen_rect.max.y - p.y) as i64);
        let w = image.width() as i64;
        if x < 0 || y < 0 || x >= w || y >= image.height() as i64 {
            return false;
        }
        image.data.as_ref().is_some_and(|d| d[((y * w + x) * 4 + 3) as usize] > 0)
    };
    for (entity, pos, depth, transform, name) in &things {
        if !matches!(depth, crate::stacking::render::Depth::Sorted) {
            continue;
        }
        let body = transform.translation.truncate() + Vec2::Y * 12.0;
        for (b, sprite) in &buildings {
            if crate::city::in_front_of(b.rect, pos.0) || transform.translation.z < b.depth || !opaque(b, sprite, body) {
                continue;
            }
            *reported += 1;
            let overlaps: Vec<_> = buildings
                .iter()
                .filter(|(o, _)| o.screen_rect.contains(body))
                .map(|(o, _)| (o.rect, o.depth, crate::city::in_front_of(o.rect, pos.0)))
                .collect();
            warn!(
                "zcheck {entity:?} {:?} at {} screen {} z {} over building {:?} depth {}; overlaps {:?}",
                name.map(|n| n.as_str()),
                pos.0,
                transform.translation.truncate(),
                transform.translation.z,
                b.rect,
                b.depth,
                overlaps
            );
        }
    }
}

/// A person every 3 units along every sidewalk, for `zcheck`; with
/// `SINDICATE_SORT_RUN` they all run off in different directions.
fn demo_sort_all(mut commands: Commands, mut images: ResMut<Assets<Image>>, art: Res<crate::player::PersonArt>) {
    use crate::city::layout::GRID;
    for bx in 0..GRID {
        for by in 0..GRID {
            let rect = crate::street::ring(IVec2::new(bx, by));
            let steps = (2.0 * (rect.width() + rect.height()) / 3.0) as usize;
            for i in 0..steps {
                let (pos, _) = crate::street::ring_point(rect, i as f32 * 3.0);
                let person = commands.spawn(crate::stacking::render::dynamic_stack(&mut images, art.people[0].clone(), pos, 0.0)).id();
                if std::env::var("SINDICATE_SORT_RUN").is_ok() {
                    let vel = Vec2::from_angle(i as f32 * 2.399) * 60.0;
                    commands.entity(person).insert((crate::player::Gait::default(), crate::player::Fleeing { vel, ttl: 60.0 }));
                }
            }
        }
    }
}
