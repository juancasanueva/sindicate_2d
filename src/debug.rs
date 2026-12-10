//! Headless-friendly checks: scripted input and an automatic screenshot.
//!
//! - `SINDICATE_SCREENSHOT=path.png` renders the game into an offscreen image
//!   (so it works even when the window is hidden), saves it after
//!   `SINDICATE_SHOT_AT` seconds (default 4) and quits.
//! - `SINDICATE_DEMO=drive` gets into the nearest car and drives in a circle.
//! - `SINDICATE_DEMO=sort` stands people around one tall building: magenta ones behind it (must be hidden), uniformed ones in front.
//! - `SINDICATE_DEMO=sortall` puts a person every 3 units along every sidewalk (`SINDICATE_SORT_RUN=1` makes them run),
//!   then walks the player across the whole island, row by row, so every chunk is streamed in and checked on the way;
//!   logs the totals (with the `zcheck` count) and quits once across.
//! - `SINDICATE_ZCHECK=1` logs every sprite drawn over a building that should hide it.
//! - `SINDICATE_DEMO=shoot` fires at the nearest bystander until the police turn up.
//! - `SINDICATE_DEMO=wreck` damages the parked cars nearby: dents, smoke, and one that burns and blows up.
//! - `SINDICATE_DEMO=gear` drops a downed officer's gear by the player, picks it up, switches weapon and fires.
//! - `SINDICATE_DEMO=story` reads through Vera's lines and does her first three jobs (logged).
//! - `SINDICATE_DEMO=boxin` sits in a car with heat up and waits for the police to box it in.
//! - `SINDICATE_DEMO=boom` fires a rocket at a parked car, throws a grenade into a group of
//!   people, goes to five stars and shoots the helicopter down, then takes the nearest weapon
//!   cache (logged: launches, hits, explosions, how high the bodies fly, the cache).
//! - `SINDICATE_DEMO=heli` drives east at five stars until a roadblock goes up ahead, stops short
//!   of it and holds that spot under the helicopter's searchlight; patrols that come near are
//!   sent off so it is never boxed in or busted (logged).
//! - `SINDICATE_DEMO=missions` walks up to the contacts and plays their jobs on autopilot (logged):
//!   Marta's chase and defend, Teo's getaway, Teo's speed bomb (blown on purpose, then retried),
//!   and Vera's finale. `SINDICATE_MISSION=chase|defend|getaway|bomb|finale` plays only that one;
//!   `SINDICATE_LINE_SECS` holds each dialogue line longer (default 0.35) for captures.
//! - `SINDICATE_DEMO=harbour` gets into a car on a shore road and drives it off the quay into the
//!   water (`SINDICATE_SHORE=north|east|south|west|islet`, default north; logged: the splash, the
//!   player thrown out, the swim to the nearest quay, the car going under).
//! - `SINDICATE_DEMO=tour` stands the player at each district and landmark in turn (logged);
//!   `SINDICATE_SPOT=start|glasshill|kettle|lantern|docks|cranes|mast|hall|tower|harbour|bridge|saltgarden|north|west`
//!   stays at one, for captures.
//! - `SINDICATE_DEMO=map` raises the heat (so police are out), then presses M to open the full-screen map (logged).
//! - `SINDICATE_DEMO=cheats` types each cheat code in turn and logs what it did.
//! - `SINDICATE_DEMO=stream` gets into a car and drives it at top speed round the whole city and
//!   back, logging chunk loads and unloads, streaming totals and frame times, then quits.
//!   `SINDICATE_ZOOM_OUT=1` zooms all the way out first (the widest view streaming must cover).
//! - `SINDICATE_DEMO=escape` takes Vera's first job, steals a parked car in sight of a patrol
//!   cruiser (one star), drives round corners out of its sight (backing off any wall it pushes
//!   on), waits for the heat to cool (moving off if a cruiser drives at it, losing the heat again
//!   if it comes back) and delivers the car to Vera (logged: heat, the cruiser heading for the
//!   last known spot, paid).
//!   No heat is set by hand; the car is driven, not moved.
//! - `SINDICATE_DEMO=islandplan` generates the planned island, writes its plan to
//!   `/tmp/island_plan.png` (`SINDICATE_PLAN_UNITS` world units per pixel, default 6),
//!   prints the generation time and what is on it, and quits before the game starts.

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
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("islandplan") {
            let units = std::env::var("SINDICATE_PLAN_UNITS").ok().and_then(|s| s.parse().ok()).unwrap_or(6.0);
            match crate::city::island::picture::save_plan("/tmp/island_plan.png", units) {
                Ok(summary) => println!("{summary}"),
                Err(e) => eprintln!("islandplan: {e}"),
            }
            std::process::exit(0);
        }
        if let Ok(path) = std::env::var("SINDICATE_SCREENSHOT") {
            let at = std::env::var("SINDICATE_SHOT_AT").ok().and_then(|s| s.parse().ok()).unwrap_or(4.0);
            app.insert_resource(Capture { path, at, taken: None, target: Handle::default() })
                .add_systems(PostStartup, render_offscreen)
                .add_systems(Update, capture);
        }
        if std::env::var("SINDICATE_ZCHECK").is_ok() {
            app.init_resource::<ZReports>().add_systems(Update, zcheck.after(GameSet::Present));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("sortall") {
            app.add_systems(Update, (sweep_city.before(GameSet::Input), demo_sort_all.after(GameSet::Physics)));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("stream") {
            app.add_systems(Update, demo_stream.before(GameSet::Input));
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
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("boom") {
            app.add_systems(Update, demo_boom.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("heli") {
            app.add_systems(Update, demo_heli.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("missions") {
            app.add_systems(Update, demo_missions.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("harbour") {
            app.add_systems(Update, demo_harbour.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("tour") {
            app.add_systems(Update, demo_tour.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("drive") {
            app.add_systems(Update, demo_drive.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("map") {
            app.add_systems(Update, demo_map.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("cheats") {
            app.add_systems(Update, demo_cheats.before(GameSet::Input));
        }
        if std::env::var("SINDICATE_DEMO").as_deref() == Ok("escape") {
            app.init_resource::<EscapeDrive>()
                .add_systems(Update, demo_escape.before(GameSet::Input))
                // After the player's keys set the car's input, before it moves.
                .add_systems(Update, escape_autopilot.after(GameSet::Ai).before(GameSet::Physics));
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

/// Raises the heat so cruisers come out, then presses M once to open the map.
#[allow(clippy::too_many_arguments)]
fn demo_map(
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut step: Local<u32>,
    mut dialogue: ResMut<crate::story::Dialogue>,
    mut heat: ResMut<crate::crime::Heat>,
    map: Res<crate::hud::map::CityMap>,
    waypoint: Res<crate::jobs::Waypoint>,
    player: Single<(&WorldPos, &mut crate::stacking::render::Heading), With<Player>>,
    police: Query<(), With<crate::vehicle::PoliceDriver>>,
) {
    let (pos, mut heading) = player.into_inner();
    let now = time.elapsed_secs();
    keys.release(KeyCode::KeyM);
    while dialogue.line().is_some() {
        dialogue.advance();
    }
    match *step {
        0 if now > 0.3 => {
            heat.level = 2.5;
            *step = 1;
        }
        1 if now > 2.5 => {
            // Facing east: the map arrow must point right.
            heading.0 = 0.0;
            keys.press(KeyCode::KeyM);
            *step = 2;
        }
        2 => {
            info!("map demo t={now:.1}: map open {}, player at {:.0} facing east, police {}, GPS target {:?}", map.open, pos.0, police.iter().count(), waypoint.0);
            *step = 3;
        }
        _ => {}
    }
}

/// Types every cheat code in turn (as keyboard text, the way a player would),
/// logging the state before and after each.
#[allow(clippy::too_many_arguments)]
fn demo_cheats(
    time: Res<Time>,
    mut step: Local<usize>,
    mut typing: MessageWriter<bevy::input::keyboard::KeyboardInput>,
    window: Single<Entity, With<Window>>,
    mut dialogue: ResMut<crate::story::Dialogue>,
    mut heat: ResMut<crate::crime::Heat>,
    wallet: Res<crate::jobs::Wallet>,
    player: Single<(&WorldPos, &mut crate::combat::Health, &crate::combat::weapons::Arsenal), With<Player>>,
    cars: Query<(&Car, Has<crate::vehicle::damage::Burning>)>,
) {
    use bevy::input::ButtonState;
    use bevy::input::keyboard::{Key, KeyboardInput, NativeKeyCode};
    use crate::cheats::{Cheat, TORCH_RADIUS};
    use crate::combat::weapons::Weapon;

    let now = time.elapsed_secs();
    while dialogue.line().is_some() {
        dialogue.advance();
    }
    let (pos, mut health, arsenal) = player.into_inner();
    let state = |health: &crate::combat::Health, heat: &crate::crime::Heat| {
        let ammo: Vec<String> = Weapon::ALL.iter().map(|w| format!("{} {:?}", w.spec().name, arsenal.ammo(*w))).collect();
        let near = cars.iter().filter(|(c, _)| c.state.pos.distance(pos.0) <= TORCH_RADIUS);
        let (count, burning) = near.fold((0, 0), |(n, b), (c, burn)| (n + 1, b + usize::from(burn || c.health <= 0.0)));
        format!("hp {:.0} armour {:.0}, heat {:.1}, cash ${}, cars near {count} (on fire {burning}), ammo [{}]", health.hp, health.armour, heat.level, wallet.cash, ammo.join(", "))
    };
    if *step == 0 {
        if now < 0.5 {
            return;
        }
        health.hurt(70.0);
        heat.level = 3.0;
        info!("cheats demo t={now:.1}: before: {}", state(&health, &heat));
        *step = 1;
        return;
    }
    // One code a second, typed at k/2 + 1 s; its effect logged half a second later.
    let k = *step - 1;
    if k >= 2 * Cheat::ALL.len() || now < 1.0 + k as f32 * 0.5 {
        return;
    }
    let cheat = Cheat::ALL[k / 2];
    if k.is_multiple_of(2) {
        for c in cheat.code().chars() {
            for state in [ButtonState::Pressed, ButtonState::Released] {
                typing.write(KeyboardInput {
                    key_code: KeyCode::Unidentified(NativeKeyCode::Unidentified),
                    logical_key: Key::Character(c.to_string().into()),
                    state,
                    text: (state == ButtonState::Pressed).then(|| c.to_string().into()),
                    repeat: false,
                    window: *window,
                });
            }
        }
        info!("cheats demo t={now:.1}: typed {}", cheat.code());
    } else {
        info!("cheats demo t={now:.1}: after {}: {}", cheat.code(), state(&health, &heat));
    }
    *step += 1;
}

/// Where the harbour demo drives off a quay, and the way out over it: on the
/// shore road of `SINDICATE_SHORE` (`north`, the default, `east`, `south`,
/// `west`, or `islet` for the islet's east coast), between its lamps and
/// bollards, facing the water.
fn harbour_start(city: &crate::city::City) -> (Vec2, Vec2) {
    use crate::city::island::SHORE;
    use crate::city::layout::{BLOCK, Dir};
    let plan = city.plan();
    let shore = std::env::var("SINDICATE_SHORE").unwrap_or_else(|_| "north".into());
    let (toward, islet) = match shore.as_str() {
        "east" => (Dir::East, false),
        "south" => (Dir::South, false),
        "west" => (Dir::West, false),
        "islet" => (Dir::East, true),
        _ => (Dir::North, false),
    };
    let on_islet = |p: Vec2| plan.islet.world().inflate(SHORE + 4.0).contains(p);
    let clear = |e: Vec2| city.0.landmarks.iter().all(|l| !l.rect.inflate(SHORE).contains(e));
    let edges: Vec<Vec2> = plan.quay_edges(toward).into_iter().filter(|&e| on_islet(e) == islet && clear(e)).collect();
    // The middle one of that coast.
    let edge = edges[edges.len() / 2];
    let out = toward.vec();
    let along = if toward.is_vertical() { Vec2::X } else { Vec2::Y };
    // At 0.42 of the shore road: clear of the lamps (0.3, 0.75) and bollards (0.1, 0.55).
    let start = edge - out * SHORE - along * 0.08 * BLOCK;
    debug_assert!(plan.on_road(start), "{start}");
    (start, out)
}

/// Gets in a car, puts it on a shore road facing the water and floors it
/// off the quay; the water systems log the splash, the player being thrown
/// out and the car going under, the player systems the swim to the nearest
/// quay and the climb out.
#[allow(clippy::too_many_arguments)]
fn demo_harbour(
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut step: Local<u32>,
    mut logged: Local<f32>,
    (mut heat, city): (ResMut<crate::crime::Heat>, Res<crate::city::City>),
    mut dialogue: ResMut<crate::story::Dialogue>,
    player: Single<(&Player, &mut WorldPos, Has<crate::player::Swimming>)>,
    mut cars: Query<(&mut Car, Has<crate::vehicle::water::Sinking>), Without<Player>>,
) {
    let now = time.elapsed_secs();
    let (player, mut pos, swimming) = player.into_inner();
    keys.release(KeyCode::KeyE);
    // Nobody calls the police on this one, and Vera's lines would cover the view.
    heat.level = 0.0;
    while dialogue.line().is_some() {
        dialogue.advance();
    }
    match (*step, player.driving) {
        (0, None) if now > 0.5 => {
            let nearest = cars.iter().map(|(c, _)| c.state.pos).min_by(|a, b| a.distance(pos.0).total_cmp(&b.distance(pos.0)));
            if let Some(at) = nearest {
                pos.0 = at + Vec2::new(0.0, -12.0);
                keys.press(KeyCode::KeyE);
                *step = 1;
            }
        }
        (1, Some(entity)) => {
            if let Ok((mut car, _)) = cars.get_mut(entity) {
                let (start, out) = harbour_start(&city);
                car.state = crate::vehicle::physics::CarState::new(start, out.to_angle());
                info!("harbour demo: on the shore road at {}, floored towards the water ({out})", car.state.pos);
            }
            keys.press(KeyCode::KeyW);
            *step = 2;
        }
        (2, None) => {
            keys.release(KeyCode::KeyW);
            info!("harbour demo t={now:.2}: out of the car at {:.0}, swimming {swimming}", pos.0);
            *step = 3;
        }
        (3, None) if !swimming => {
            let plan = city.plan();
            info!("harbour demo t={now:.2}: standing on the quay at {:.0}, in the water: {}, on a quay: {}", pos.0, plan.is_water(pos.0), plan.on_quay(pos.0));
            *step = 4;
        }
        _ => {}
    }
    if (2..4).contains(&*step) && now - *logged >= 0.25 {
        *logged = now;
        let sinking: Vec<String> = cars.iter().filter(|(_, s)| *s).map(|(c, _)| format!("{:.0} speed {:.0}", c.state.pos, c.state.vel.length())).collect();
        info!("harbour demo t={now:.2}: player {:.0} swimming {swimming}, sinking cars {sinking:?}", pos.0);
    }
}

/// Places to stand for a look at the island: the start, each district, the
/// landmarks, the harbour, a bridge, Saltgarden and the shores.
fn tour_spots(city: &crate::city::City) -> Vec<(&'static str, Vec2)> {
    use crate::city::island::SHORE;
    use crate::city::layout::{BLOCK, District, Dir, LandmarkKind};
    let plan = city.plan();
    let middle = |d: District| {
        let blocks: Vec<Vec2> = plan.land_blocks().filter(|&b| plan.quarter(b) == Some(d)).map(|b| b.as_vec2()).collect();
        let mean = blocks.iter().sum::<Vec2>() / blocks.len() as f32;
        // A road corner of the block nearest the district's middle.
        blocks.iter().copied().min_by(|a, b| a.distance(mean).total_cmp(&b.distance(mean))).unwrap() * BLOCK
    };
    let landmark = |kind: LandmarkKind| {
        let rects: Vec<Vec2> = city.0.landmarks.iter().filter(|l| l.kind == kind).map(|l| l.rect.center()).collect();
        rects.iter().sum::<Vec2>() / rects.len() as f32
    };
    let edge = |toward: Dir, pick: fn(Vec2) -> f32| {
        plan.quay_edges(toward).into_iter().filter(|e| !plan.islet.world().inflate(SHORE + 4.0).contains(*e)).max_by(|a, b| pick(*a).total_cmp(&pick(*b))).unwrap()
    };
    let bridge = plan.bridges[0].deck().center();
    vec![
        ("start", city.0.player_start),
        ("glasshill", middle(District::Glasshill)),
        ("kettle", middle(District::KettleRow)),
        ("lantern", middle(District::LanternMile)),
        ("docks", middle(District::Cutwater)),
        ("cranes", landmark(LandmarkKind::Crane) + Vec2::new(0.0, -60.0)),
        ("mast", landmark(LandmarkKind::RadioMast) - Vec2::new(0.0, 60.0)),
        ("hall", landmark(LandmarkKind::MarketHall) - Vec2::new(0.0, 60.0)),
        ("tower", landmark(LandmarkKind::WaterTower) - Vec2::new(0.0, 40.0)),
        ("harbour", plan.basin.world().center()),
        ("bridge", bridge),
        ("saltgarden", plan.islet.world().center()),
        ("north", edge(Dir::North, |p| p.y) - Vec2::new(0.0, 20.0)),
        ("west", edge(Dir::West, |p| -p.x) + Vec2::new(20.0, 0.0)),
    ]
}

/// Stands the player at each tour spot in turn, or at `SINDICATE_SPOT` only.
fn demo_tour(
    time: Res<Time>,
    city: Res<crate::city::City>,
    mut at: Local<Option<usize>>,
    mut dialogue: ResMut<crate::story::Dialogue>,
    mut heat: ResMut<crate::crime::Heat>,
    player: Single<&mut WorldPos, With<Player>>,
) {
    let now = time.elapsed_secs();
    heat.level = 0.0;
    while dialogue.line().is_some() {
        dialogue.advance();
    }
    if now < 0.3 {
        return;
    }
    let spots = tour_spots(&city);
    let only = std::env::var("SINDICATE_SPOT").ok();
    let index = match &only {
        Some(name) => spots.iter().position(|(n, _)| n == name).unwrap_or(0),
        None => (((now - 0.3) / 2.5) as usize).min(spots.len() - 1),
    };
    if *at == Some(index) {
        return;
    }
    *at = Some(index);
    let (name, spot) = spots[index];
    player.into_inner().0 = spot;
    info!("tour t={now:.1}: {name} at {spot:.0}, district {}", city.plan().quarter_at(spot).name());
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
            crate::combat::knock_down(&mut commands, cop, Vec2::ZERO, 0.0, &mut rng.0);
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

/// Skips each line after a beat, walks up to Vera and presses E for each
/// job, takes a fresh car to the shop for the delivery jobs, and sets the
/// torch target alight. Stops after her first three jobs.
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
    contacts: Query<(&crate::story::Contact, &WorldPos), Without<Player>>,
) {
    use crate::story::{Contact, Job};
    let now = time.elapsed_secs();
    keys.release(KeyCode::Space);
    keys.release(KeyCode::KeyE);
    if now - *last < 0.6 || now < 0.5 {
        return;
    }
    *last = now;
    if let Some(line) = dialogue.line() {
        info!("story: debt {} job {:?} {}: {line}", story.debt, story.job(), dialogue.speaker().map_or("", |c| c.name()));
        keys.press(KeyCode::Space);
        return;
    }
    let (player, mut pos) = player.into_inner();
    match (story.job(), player.driving) {
        (None, Some(_)) => keys.press(KeyCode::KeyE),
        (None, None) if story.done[Contact::Vera.index()] >= 3 => {}
        (None, None) => {
            // Walk up to Vera (from the sidewalk side, away from the cars) and ask.
            if let Some((_, vera)) = contacts.iter().find(|(c, _)| **c == Contact::Vera) {
                pos.0 = vera.0 + Vec2::new(-6.0, 4.0);
                keys.press(KeyCode::KeyE);
                info!("story: E next to Vera, debt {}", story.debt);
            }
        }
        (Some(Job::Torch), _) => {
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

/// The missions demo's plan and what it has seen.
#[derive(Default)]
struct MissionDemo {
    started: bool,
    /// Contacts still to talk to, in order.
    queue: Vec<crate::story::Contact>,
    /// Last logged state, and when it began.
    state: String,
    since: f32,
    /// Last throttled action and status log.
    acted: f32,
    logged: f32,
    /// The speed bomb is blown once on purpose before it is done right.
    blow_bomb: bool,
    braked: bool,
    /// The bomb car's planned route, waypoint by waypoint.
    route: Vec<Vec2>,
    /// Seconds each dialogue line stays up (`SINDICATE_LINE_SECS`, for captures).
    line_secs: f32,
    /// Last time the defend autopilot had a clear shot.
    blocked: f32,
    finished: bool,
}

/// A stage's phase without its timers, for the log.
fn phase_name(stage: &crate::missions::Stage) -> String {
    use crate::missions::{Stage, bomb, getaway};
    match stage {
        Stage::Chase(c) => format!("chase {:?}", c.phase),
        Stage::Getaway(g) => match g.phase {
            getaway::Phase::Wait(_) => "getaway wait".into(),
            getaway::Phase::Lose(_) => "getaway lose the heat".into(),
            p => format!("getaway {p:?}"),
        },
        Stage::Defend(d) => format!("defend {}", d.phase.label()),
        Stage::Bomb(b) => match b.phase {
            bomb::Phase::Run { .. } => "bomb run".into(),
            p => format!("bomb {p:?}"),
        },
    }
}

/// Plays the contacts' jobs on autopilot: talks to each contact, then does
/// what each stage asks by teleporting, ramming, shooting and driving.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn demo_missions(
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut demo: Local<MissionDemo>,
    (mut story, dialogue, mission, hud, objective): (
        ResMut<crate::story::Story>,
        Res<crate::story::Dialogue>,
        Res<crate::missions::Mission>,
        Res<crate::hud::JobHud>,
        Res<crate::hud::Objective>,
    ),
    (mut heat, wallet): (ResMut<crate::crime::Heat>, Res<crate::jobs::Wallet>),
    player: Single<(&Player, &mut WorldPos, &mut crate::combat::Health, &mut crate::combat::weapons::Arsenal)>,
    mut cars: Query<(Entity, &mut Car, Has<crate::missions::chase::Courier>, Has<crate::missions::bomb::BombCar>), Without<Player>>,
    contacts: Query<(&crate::story::Contact, &WorldPos), Without<Player>>,
    bags: Query<&WorldPos, (With<crate::missions::chase::Bag>, Without<Player>)>,
    rivals: Query<(Entity, &WorldPos), (With<crate::combat::police::Rival>, With<crate::combat::police::Officer>, Without<Player>)>,
    (mut shots, mut impacts): (MessageWriter<crate::combat::ShootAt>, MessageWriter<crate::vehicle::CarImpact>),
    (walls, city): (Res<crate::city::Walls>, Res<crate::city::City>),
    (mut commands, mut rng): (Commands, ResMut<crate::game::GameRng>),
) {
    use crate::missions::{Stage, bomb, chase, defend, getaway};
    use crate::story::Contact;
    let now = time.elapsed_secs();
    keys.release(KeyCode::Space);
    keys.release(KeyCode::KeyE);
    let (player, mut pos, mut health, mut arsenal) = player.into_inner();
    if !demo.started {
        if now < 0.5 {
            return;
        }
        demo.started = true;
        let only = std::env::var("SINDICATE_MISSION").unwrap_or_default();
        // Vera's first car job is set aside; her car jobs are the story demo's.
        story.active = None;
        demo.queue = match only.as_str() {
            "chase" => vec![Contact::Marta],
            "defend" => {
                story.done[Contact::Marta.index()] = 1;
                vec![Contact::Marta]
            }
            "getaway" => vec![Contact::Teo],
            "bomb" => {
                story.done[Contact::Teo.index()] = 1;
                vec![Contact::Teo, Contact::Teo]
            }
            "finale" => {
                story.done = [4, 2, 2];
                vec![Contact::Vera]
            }
            _ => vec![Contact::Marta, Contact::Marta, Contact::Teo, Contact::Teo, Contact::Teo, Contact::Vera],
        };
        demo.blow_bomb = demo.queue.iter().filter(|c| **c == Contact::Teo).count() >= 2;
        demo.line_secs = std::env::var("SINDICATE_LINE_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(0.35);
        info!("missions demo: plan {:?} (only {only:?})", demo.queue);
    }
    // Patched up and stocked the whole time: the demo is about the jobs.
    health.hp = health.max;
    if arsenal.current().1 < 10 {
        arsenal.add(crate::combat::weapons::Weapon::Pistol, 30);
    }

    let state = format!("{:?} / {}", story.job(), mission.current.as_ref().map_or("-".into(), phase_name));
    if state != demo.state {
        info!("missions demo t={now:.1}: {state}");
        demo.state = state;
        demo.since = now;
    }
    if now - demo.logged >= 1.0 && mission.job().is_some() {
        demo.logged = now;
        let meter = hud.meter.map(|m| m.text().0).unwrap_or_default();
        info!("missions demo t={now:.0}: '{}' {meter} heat {:.1}", objective.0, heat.level);
        let standing: Vec<String> = rivals.iter().map(|r| format!("{:.0}", r.1.0)).collect();
        if !standing.is_empty() {
            info!("missions demo: player at {:.0}, gang standing at {standing:?}", pos.0);
        }
    }
    if let Some(line) = dialogue.line() {
        if now - demo.acted > demo.line_secs {
            info!("missions demo: {}: {line}", dialogue.speaker().map_or("", |c| c.name()));
            keys.press(KeyCode::Space);
            demo.acted = now;
        }
        return;
    }
    let in_phase = now - demo.since;
    let throttle = |demo: &mut MissionDemo, every: f32| {
        let due = now - demo.acted >= every;
        if due {
            demo.acted = now;
        }
        due
    };

    // No job: on to the next contact.
    if story.job().is_none() {
        // The bomb is blown on purpose only once.
        if demo.braked {
            demo.braked = false;
            demo.blow_bomb = false;
        }
        if player.driving.is_some() {
            keys.press(KeyCode::KeyE);
            return;
        }
        let Some(&next) = demo.queue.first() else {
            if !demo.finished {
                demo.finished = true;
                info!("missions demo: all done; debt {}, cash {}, chains {:?}", story.debt, wallet.cash, story.done);
            }
            return;
        };
        if in_phase < 1.0 || !throttle(&mut demo, 1.0) {
            return;
        }
        if next == Contact::Vera && story.done[0] < 4 {
            story.done[0] = 4;
            info!("missions demo: Vera's car jobs counted as done (see the story demo)");
        }
        if let Some((_, at)) = contacts.iter().find(|(c, _)| **c == next) {
            pos.0 = at.0 + Vec2::new(-5.0, 3.0);
            keys.press(KeyCode::KeyE);
            demo.queue.remove(0);
            // Each job starts cold, so its own heat shows.
            heat.level = 0.0;
            info!("missions demo: E next to {}", next.name());
        }
        return;
    }
    let Some(stage) = mission.current.as_ref() else { return };
    let home = mission.home();
    let go_home = |keys: &mut ButtonInput<KeyCode>, pos: &mut WorldPos| {
        if player.driving.is_some() {
            keys.press(KeyCode::KeyE);
        } else if let Some(home) = home {
            pos.0 = home + Vec2::new(-5.0, 3.0);
        }
    };
    // The nearest ordinary car, to get into.
    let free_car = cars
        .iter()
        .filter(|(_, c, courier, bomb)| !courier && !bomb && c.health > 50.0)
        .map(|(_, c, ..)| c.state.pos)
        .min_by(|a, b| a.distance(pos.0).total_cmp(&b.distance(pos.0)));
    match stage {
        Stage::Chase(c) => match c.phase {
            chase::Phase::Hunt { fleeing } => {
                let Some(courier) = cars.iter().find(|c| c.2).map(|(e, c, ..)| (e, c.state)) else { return };
                let Some(mine) = player.driving else {
                    if let Some(car) = free_car
                        && throttle(&mut demo, 0.5)
                    {
                        pos.0 = car + Vec2::new(0.0, -12.0);
                        keys.press(KeyCode::KeyE);
                    }
                    return;
                };
                let Ok((_, mut car, ..)) = cars.get_mut(mine) else { return };
                let behind = courier.1.pos - courier.1.forward() * if fleeing { 36.0 } else { 120.0 };
                car.state = crate::vehicle::physics::CarState { pos: behind, heading: courier.1.heading, vel: courier.1.vel };
                if fleeing && in_phase > 1.5 && throttle(&mut demo, 0.7) {
                    impacts.write(crate::vehicle::CarImpact { car: courier.0, other: Some(mine), speed: 130.0, toward: -courier.1.forward() });
                    info!("missions demo: rammed the courier");
                }
            }
            chase::Phase::Grab => {
                // Pull up short, get out, walk over to the bag.
                if let Some(mine) = player.driving {
                    if let Ok((_, mut car, ..)) = cars.get_mut(mine) {
                        car.state.vel = Vec2::ZERO;
                    }
                    if in_phase > 2.0 {
                        keys.press(KeyCode::KeyE);
                    }
                } else if let Some(bag) = bags.iter().next()
                    && in_phase > 3.5
                {
                    pos.0 = bag.0;
                }
            }
            chase::Phase::Return if in_phase > 1.0 => go_home(&mut keys, &mut pos),
            _ => {}
        },
        Stage::Defend(d) => match d.phase {
            defend::Phase::GoTo if in_phase > 1.0 => {
                if player.driving.is_some() {
                    keys.press(KeyCode::KeyE);
                } else {
                    pos.0 = d.spot;
                }
            }
            defend::Phase::Hold { .. } => {
                // Stray shots at bystanders would bring the police; this demo is about the gang.
                heat.level = 0.0;
                // The nearest one in the open: no wall or car in the way.
                let circles: Vec<crate::combat::ray::Target<()>> = cars
                    .iter()
                    .flat_map(|(_, c, ..)| c.state.circles())
                    .map(|center| crate::combat::ray::Target { id: (), center, radius: crate::vehicle::physics::CIRCLE_RADIUS })
                    .collect();
                let seen = |from: Vec2, r: Vec2| {
                    let to = r - from;
                    let (clear, car) = crate::combat::ray::cast(from, to.normalize_or_zero(), to.length(), &walls.0.between(from, r), &circles);
                    clear >= to.length() - 2.0 && car.is_none()
                };
                let nearest = |from: Vec2, open: bool| {
                    rivals
                        .iter()
                        .map(|r| r.1.0)
                        .filter(|r| r.distance(from) < 170.0 && (!open || seen(from, *r)))
                        .min_by(|a, b| a.distance(from).total_cmp(&b.distance(from)))
                };
                if let Some(target) = nearest(pos.0, true) {
                    demo.blocked = now;
                    if throttle(&mut demo, 0.8) {
                        shots.write(crate::combat::ShootAt(target));
                    }
                } else if rivals.is_empty() {
                    demo.blocked = now;
                } else if now - demo.blocked > 4.0 {
                    // Still no clear shot (one tucked behind a post): put them down directly.
                    if let Some((entity, at)) = rivals.iter().min_by(|a, b| a.1.0.distance(pos.0).total_cmp(&b.1.0.distance(pos.0))) {
                        crate::combat::knock_down(&mut commands, entity, (at.0 - pos.0).normalize_or_zero() * 80.0, 20.0, &mut rng.0);
                        info!("missions demo: no clear shot for 4 s, knocking down the one at {:.0}", at.0);
                    }
                    demo.blocked = now;
                } else if let Some(hidden) = nearest(pos.0, false)
                    && throttle(&mut demo, 1.5)
                {
                    // Behind a post or a car: step round for a clear shot, staying on the corner.
                    let free = |p: Vec2| crate::player::clear_of(&walls.0, p, 4.0);
                    let step = (0..12)
                        .map(|i| hidden + Vec2::from_angle(i as f32 * 0.52) * 35.0)
                        .find(|p| free(*p) && p.distance(d.spot) < defend::AREA - 20.0 && seen(*p, hidden));
                    if let Some(step) = step {
                        pos.0 = step;
                        info!("missions demo: stepping round to {step:.0} for a clear shot");
                    }
                }
            }
            defend::Phase::Return if in_phase > 1.0 => go_home(&mut keys, &mut pos),
            _ => {}
        },
        Stage::Getaway(g) => match g.phase {
            getaway::Phase::GoTo if in_phase > 1.0 => {
                if player.driving.is_some() {
                    keys.press(KeyCode::KeyE);
                } else {
                    pos.0 = g.pickup;
                }
            }
            getaway::Phase::Lose(_) if in_phase > 6.0 && heat.level > 0.0 => {
                heat.level = 0.0;
                info!("missions demo: pretending the heat was lost");
            }
            getaway::Phase::Return if in_phase > 1.0 => go_home(&mut keys, &mut pos),
            _ => {}
        },
        Stage::Bomb(b) => match b.phase {
            bomb::Phase::GoTo => {
                let Some(car) = cars.iter().find(|c| c.3).map(|(_, c, ..)| c.state) else { return };
                if player.driving.is_some() {
                    keys.press(KeyCode::KeyE);
                } else if in_phase > 1.0 && throttle(&mut demo, 0.5) {
                    pos.0 = car.pos + car.forward().perp() * 11.0;
                    keys.press(KeyCode::KeyE);
                }
            }
            bomb::Phase::Arm | bomb::Phase::Run { .. } => {
                let Some(mine) = player.driving else { return };
                let Ok((_, mut car, ..)) = cars.get_mut(mine) else { return };
                let braking = demo.blow_bomb && matches!(b.phase, bomb::Phase::Run { .. }) && in_phase > 3.0;
                if braking {
                    demo.braked = true;
                    if car.state.vel.length() > 1.0 {
                        info!("missions demo: braking on purpose at {:.0}", car.state.pos);
                    }
                    car.state.vel = Vec2::ZERO;
                    return;
                }
                // Driven blind through traffic: keep the car whole and the police
                // away, so the run is about the speed line.
                car.health = 100.0;
                heat.level = 0.0;
                // Down the GPS route (planned once) at 150 (108 km/h), corner to corner.
                if demo.route.last() != Some(&b.drop) {
                    demo.route = crate::hud::minimap::gps_route(city.plan(), car.state.pos, b.drop);
                    info!("missions demo: driving the bomb along {:.0?}", demo.route);
                }
                while demo.route.len() > 1 && demo.route[0].distance(car.state.pos) < 6.0 {
                    demo.route.remove(0);
                }
                if let Some(dir) = demo.route.first().and_then(|next| (*next - car.state.pos).try_normalize()) {
                    car.state.heading = dir.to_angle();
                    car.state.vel = dir * 150.0;
                }
            }
            bomb::Phase::Park => {
                if player.driving.is_some() && throttle(&mut demo, 0.5) {
                    keys.press(KeyCode::KeyE);
                }
            }
            bomb::Phase::Return if in_phase > 1.0 => go_home(&mut keys, &mut pos),
            _ => {}
        },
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

/// Where the escape demo's autopilot drives the player's car, and how fast.
#[derive(Resource, Default)]
struct EscapeDrive {
    goal: Option<Vec2>,
    cruise: f32,
    /// Backs the car off a wall or post it ends up pushing on.
    unstick: crate::vehicle::ai::Unstick,
}

/// The escape demo's plan and what it has seen.
#[derive(Default)]
struct EscapePlan {
    step: u32,
    since: f32,
    logged: f32,
    patrol: Option<Entity>,
    /// The corner the car is driving to, the way it drives there, and the two directions it zig-zags in.
    corner: Vec2,
    way: Vec2,
    zig: [Vec2; 2],
    turns: usize,
    seen: bool,
    debt: i32,
    /// The parking spot of the car to steal, the patrol's spot and the way it faces.
    target: Option<(Vec2, Vec2, crate::city::layout::Dir)>,
}

/// The parked car the escape demo steals and where the patrol stands: a
/// spot 140 down the nearest road, in sight of the player beside the car
/// (12 south of it), facing away. `parked` are the candidates (a key, where
/// the car stands and its heading): the layout's parking spots, wherever
/// their cars are streamed in or not.
fn escape_setup<K>(
    plan: &crate::city::island::IslandPlan,
    walls: &crate::city::walls::WallIndex,
    drop: Vec2,
    parked: impl Iterator<Item = (K, Vec2, f32)>,
    taken: impl Fn(Vec2) -> bool,
) -> Option<(K, Vec2, Vec2, crate::city::layout::Dir)> {
    use crate::city::island::RoadKind;
    use crate::city::layout::{Dir, lane_point, nearest_line};
    let mut cars: Vec<(K, Vec2, f32)> = parked.filter(|(_, p, _)| (450.0..1100.0).contains(&p.distance(drop))).collect();
    cars.sort_by(|a, b| a.1.distance(drop).total_cmp(&b.1.distance(drop)));
    // On a street, with streets all round (no shore road, no water near).
    let inside = |p: Vec2| plan.road_at(p) == Some(RoadKind::Street) && plan.signalled(plan.nearest_node(p));
    let on_road = |p: Vec2| plan.on_road(p);
    for (entity, pos, heading) in cars {
        let along_x = Vec2::from_angle(heading).x.abs() > 0.7;
        let dirs = if along_x { [Dir::East, Dir::West] } else { [Dir::North, Dir::South] };
        for dir in dirs {
            let road = if along_x { nearest_line(pos.y) } else { nearest_line(pos.x) };
            let along = if along_x { pos.x } else { pos.y } + 140.0 * (dir.vec().x + dir.vec().y);
            let spot = lane_point(dir, road, along);
            let beside = pos + Vec2::new(0.0, -12.0);
            if on_road(spot) && inside(spot) && plan.is_land(crate::city::layout::block_of(pos)) && !taken(spot) && crate::crime::sees(spot, beside, &walls.between(spot, beside)) {
                return Some((entity, pos, spot, dir));
            }
        }
    }
    None
}

/// The first corner and the zig-zag of an escape from `threat` for a car at
/// `pos`: straight away from it along the road to the next crossing, then
/// alternately across (away from the island's middle line) and away.
fn escape_start(plan: &crate::city::island::IslandPlan, pos: Vec2, threat: Vec2) -> (Vec2, Vec2, [Vec2; 2]) {
    use crate::city::layout::{BLOCK, Dir, nearest_line};
    use crate::vehicle::ai::next_crossing;
    let middle = plan.world_size() / 2.0;
    let to = pos - threat;
    let away = if to.x.abs() > to.y.abs() { Vec2::new(to.x.signum(), 0.0) } else { Vec2::new(0.0, to.y.signum()) };
    let across = away.perp() * if pos.dot(away.perp()) > middle.dot(away.perp().abs()) { -1.0 } else { 1.0 };
    let dir = Dir::ALL.into_iter().find(|d| d.vec() == away).unwrap_or(Dir::East);
    let road = Vec2::new(nearest_line(pos.x) as f32, nearest_line(pos.y) as f32) * BLOCK;
    let corner = if dir.is_vertical() { Vec2::new(road.x, next_crossing(dir, pos.y) as f32 * BLOCK) } else { Vec2::new(next_crossing(dir, pos.x) as f32 * BLOCK, road.y) };
    (corner, away, [across, away])
}

/// The way on from the crossing at `node` for an escape: onto a street or
/// shore road (not back the way it came, `came`), the one leading furthest
/// from the nearest cruiser `threat` if there is one about, else the next of
/// the zig-zag `zig` (turn `turn`), flipped where that road doesn't go on.
fn escape_turn(plan: &crate::city::island::IslandPlan, node: IVec2, came: Vec2, threat: Option<Vec2>, zig: &mut [Vec2; 2], turn: usize) -> Vec2 {
    use crate::city::island::{IslandPlan, RoadKind};
    use crate::city::layout::{BLOCK, Dir};
    let goes = |d: Vec2| Dir::ALL.iter().any(|&r| r.vec() == d && matches!(plan.road(node, r), Some(RoadKind::Street | RoadKind::Shore)));
    if let Some(threat) = threat {
        let at = IslandPlan::node_pos(node);
        let best = Dir::ALL.iter().map(|d| d.vec()).filter(|&d| d != -came && goes(d)).max_by(|a, b| (at + *a * BLOCK).distance(threat).total_cmp(&(at + *b * BLOCK).distance(threat)));
        if let Some(best) = best {
            return best;
        }
    }
    let i = turn % 2;
    let mut dir = zig[i];
    if !goes(dir) {
        dir = -dir;
        zig[i] = dir;
    }
    if !goes(dir) {
        dir = zig[1 - i];
    }
    if !goes(dir) {
        // A dead end of the zig-zag: any way on but back.
        dir = Dir::ALL.iter().map(|d| d.vec()).find(|&d| d != -came && goes(d)).unwrap_or(-came);
    }
    dir
}

/// Takes Vera's first job, steals a parked car while a patrol cruiser down
/// the road sees it (one star), then drives away round corners, out of its
/// sight, until the heat is gone, and delivers the car to Vera. Nothing sets
/// the heat or moves the car by hand: the autopilot drives it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn demo_escape(
    mut commands: Commands,
    time: Res<Time>,
    mut plan: Local<EscapePlan>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut drive: ResMut<EscapeDrive>,
    mut images: ResMut<Assets<Image>>,
    (art, beam, glow): (Res<crate::vehicle::CarArt>, Res<crate::vehicle::BeamImage>, Res<crate::crime::SirenGlowImage>),
    (city, walls): (Res<crate::city::City>, Res<crate::city::Walls>),
    (heat, last): (Res<crate::crime::Heat>, Res<crate::crime::LastSeen>),
    (mut dialogue, story): (ResMut<crate::story::Dialogue>, Res<crate::story::Story>),
    (capture, mut offenses): (Option<Res<Capture>>, MessageReader<crate::crime::Offense>),
    mut exit: MessageWriter<AppExit>,
    player: Single<(&Player, &mut WorldPos)>,
    cars: Query<(Entity, &Car, Has<crate::vehicle::TrafficDriver>, Has<crate::vehicle::PoliceDriver>), Without<Player>>,
    contacts: Query<(&crate::story::Contact, &WorldPos), Without<Player>>,
) {
    use crate::city::layout::BLOCK;
    use crate::story::{Contact, Job};
    let now = time.elapsed_secs();
    let (player, mut pos) = player.into_inner();
    keys.release(KeyCode::KeyE);
    while dialogue.line().is_some() {
        dialogue.advance();
    }
    let in_step = now - plan.since;
    for offense in offenses.read() {
        info!("escape demo t={now:.1}: offense +{:.2} at {:.0} (heat {:.2})", offense.0, pos.0, heat.level);
    }
    let patrol = plan.patrol.and_then(|e| cars.get(e).ok()).map(|(_, c, ..)| c.state.pos);
    let car = player.driving.and_then(|e| cars.get(e).ok()).map(|(_, c, ..)| c.state);
    let next = |plan: &mut EscapePlan, step: u32| {
        plan.step = step;
        plan.since = now;
    };
    match plan.step {
        0 if now > 0.5 => {
            if let Some((_, vera)) = contacts.iter().find(|(c, _)| **c == Contact::Vera) {
                pos.0 = vera.0 + Vec2::new(-6.0, 4.0);
                keys.press(KeyCode::KeyE);
                plan.debt = story.debt;
                info!("escape demo: E next to Vera, debt {}", story.debt);
                next(&mut plan, 1);
            }
        }
        1 if story.job() == Some(Job::AnyCar) => {
            // Parked cars are only kept around the camera: pick the spot from
            // the layout, then go and stand by it until its car is there.
            let parked = city.0.parking.iter().map(|s| ((), s.pos, s.heading));
            let taken = |p: Vec2| cars.iter().any(|(_, c, ..)| c.state.pos.distance(p) < 24.0);
            let Some(((), at, spot, dir)) = escape_setup(city.plan(), &walls.0, city.0.garage_drop, parked, taken) else {
                error!("escape demo: no parking spot with a patrol spot in sight on the island");
                next(&mut plan, 99);
                return;
            };
            plan.target = Some((at, spot, dir));
            pos.0 = at + Vec2::new(0.0, -12.0);
            next(&mut plan, 10);
        }
        10 => {
            let Some((at, spot, dir)) = plan.target else { return };
            let parked = cars.iter().any(|(_, c, traffic, police)| {
                !traffic && !police && c.kind == crate::vehicle::CarKind::Civilian && c.health >= 90.0 && c.state.pos.distance(at) < 3.0
            });
            let taken = cars.iter().any(|(_, c, ..)| c.state.pos.distance(spot) < 24.0);
            if !parked || taken || in_step < 0.5 {
                if in_step > 6.0 {
                    error!("escape demo: the parked car at {at:.0} never turned up (or its patrol spot {spot:.0} stayed taken)");
                    next(&mut plan, 99);
                }
                return;
            }
            let cruiser = crate::crime::spawn_cruiser(&mut commands, &mut images, &art, &beam, &glow, spot, dir.vec().to_angle());
            commands.entity(cruiser).insert(crate::vehicle::PoliceDriver);
            plan.patrol = Some(cruiser);
            pos.0 = at + Vec2::new(0.0, -12.0);
            info!(
                "escape demo: job {:?}; parked car at {at:.0}, {:.0} from Vera's drop; patrol cruiser at {spot:.0}, {:.0} away down the road",
                story.job(),
                at.distance(city.0.garage_drop),
                spot.distance(at)
            );
            next(&mut plan, 2);
        }
        2 if last.now => {
            info!("escape demo: the patrol sees the player (heat {:.2}); E", heat.level);
            keys.press(KeyCode::KeyE);
            next(&mut plan, 3);
        }
        2 if in_step > 2.0 => {
            info!("escape demo: the patrol never saw the player");
            next(&mut plan, 99);
        }
        3 => {
            let (Some(car), Some(patrol)) = (car, patrol) else { return };
            info!("escape demo: stole the car in sight of the patrol: heat {:.2} ({} star)", heat.level, heat.stars());
            // Away from the patrol along the road, then turn off it at each corner.
            let (corner, way, zig) = escape_start(city.plan(), car.pos, patrol);
            (plan.corner, plan.way, plan.zig) = (corner, way, zig);
            drive.goal = Some(corner);
            drive.cruise = 250.0;
            info!("escape demo: driving off, first corner {corner:.0}");
            next(&mut plan, 4);
        }
        4 => {
            let Some(car) = car else { return };
            if heat.level <= 0.0 {
                info!("escape demo t={now:.1}: heat gone after {in_step:.1} s of driving; to Vera's drop {:.0}", city.0.garage_drop);
                next(&mut plan, 5);
                return;
            }
            if car.pos.distance(plan.corner) < 30.0 {
                // Round the corner: zig-zag (out of sight after every turn), on roads that exist.
                let node = (plan.corner / BLOCK).round().as_ivec2();
                let turns = plan.turns;
                let way = escape_turn(city.plan(), node, plan.way, None, &mut plan.zig, turns);
                plan.way = way;
                plan.corner += way * BLOCK;
                plan.turns += 1;
                drive.goal = Some(plan.corner);
                info!("escape demo t={now:.1}: turned at {:.0}, next corner {:.0}", car.pos, plan.corner);
            }
        }
        5 => {
            let Some(car) = car else {
                if story.debt < plan.debt {
                    info!("escape demo t={now:.1}: Vera paid ${}; debt {} -> {}, heat {:.2}", plan.debt - story.debt, plan.debt, story.debt, heat.level);
                    drive.goal = None;
                    next(&mut plan, 6);
                }
                return;
            };
            let drop = city.0.garage_drop;
            let far = car.pos.distance(drop);
            // Called-off cruisers drive away and are gone past 320: touching one brings the heat back.
            let nearest = cars
                .iter()
                .filter(|(.., police)| *police)
                .map(|(_, c, ..)| c.state.pos)
                .min_by(|a, b| a.distance(car.pos).total_cmp(&b.distance(car.pos)))
                .filter(|p| p.distance(car.pos) < 360.0);
            if heat.level > 0.0 {
                // Something brought the heat back on the way: lose it again round corners.
                let threat = nearest.or(last.pos).unwrap_or(car.pos - Vec2::from_angle(car.heading) * 50.0);
                let (corner, way, zig) = escape_start(city.plan(), car.pos, threat);
                (plan.corner, plan.way, plan.zig) = (corner, way, zig);
                drive.goal = Some(corner);
                drive.cruise = 250.0;
                info!("escape demo t={now:.1}: heat back ({:.2}); driving off again, first corner {corner:.0}", heat.level);
                next(&mut plan, 4);
            } else if let Some(threat) = nearest {
                // The police are still about: wait it out, but don't sit where one drives into the car.
                if threat.distance(car.pos) < 160.0 {
                    let node = city.plan().nearest_node(car.pos);
                    let turns = plan.turns;
                    let way = escape_turn(city.plan(), node, Vec2::ZERO, Some(threat), &mut plan.zig, turns);
                    drive.goal = Some(crate::city::island::IslandPlan::node_pos(node) + way * BLOCK);
                    drive.cruise = 140.0;
                } else {
                    drive.goal = Some(car.pos);
                    drive.cruise = 0.0;
                }
            } else {
                drive.goal = Some(drop);
                drive.cruise = if far < 110.0 { ((far - 6.0) * 1.2).clamp(0.0, 200.0) } else { 200.0 };
            }
        }
        6 if in_step > 1.5 && capture.is_none() => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
    if plan.step >= 3 && plan.step <= 5 && plan.seen != last.now {
        plan.seen = last.now;
        match (last.now, last.pos, patrol) {
            (false, Some(spot), Some(cruiser)) => info!(
                "escape demo t={now:.1}: out of the patrol's sight at {:.0}; it heads for the last known spot {spot:.0} ({:.0} from it)",
                pos.0,
                cruiser.distance(spot)
            ),
            (true, ..) => info!("escape demo t={now:.1}: seen again at {:.0}", pos.0),
            _ => {}
        }
    }
    if plan.step >= 3 && plan.step <= 5 && now - plan.logged >= 1.0 {
        plan.logged = now;
        let cruisers: Vec<String> = cars
            .iter()
            .filter(|(.., police)| *police)
            .map(|(_, c, ..)| {
                let to_spot = last.pos.map_or(-1.0, |s| c.state.pos.distance(s));
                format!("{:.0} at {:.0}/s ({:.0} from player, {to_spot:.0} from last known) {:?}", c.state.pos, c.state.vel.length(), c.state.pos.distance(pos.0), c.input)
            })
            .collect();
        info!(
            "escape demo t={now:.0}: heat {:.2} ({} star), player {:.0}, seen {}, last known {:?}, cruisers {cruisers:?}, car {:?}",
            heat.level,
            heat.stars(),
            pos.0,
            last.now,
            last.pos.map(|p| p.round()),
            player.driving.and_then(|e| cars.get(e).ok()).map(|(_, c, ..)| (c.state.vel.length().round(), c.state.heading, c.input))
        );
    }
}

/// Drives the player's car to the escape demo's goal along the roads, in the
/// right-hand lane, slowing for cars ahead like traffic does: a crash would
/// add heat the demo never asked for.
fn escape_autopilot(
    time: Res<Time>,
    mut drive: ResMut<EscapeDrive>,
    (city, clock): (Res<crate::city::City>, Res<crate::city::SignalClock>),
    player: Single<&Player>,
    mut cars: Query<(Entity, &mut Car)>,
) {
    use crate::city::layout::{BLOCK, LANE, Light, ROAD_HALF, signal_light};
    let (Some(goal), Some(entity)) = (drive.goal, player.driving) else { return };
    let others: Vec<(Vec2, Vec2, bool)> = cars.iter().filter(|(e, _)| *e != entity).map(|(_, c)| (c.state.pos, c.state.vel, c.kind == crate::vehicle::CarKind::Police)).collect();
    let Ok((_, mut car)) = cars.get_mut(entity) else { return };
    let pos = car.state.pos;
    let mut target = crate::vehicle::ai::police_target(city.plan(), pos, goal);
    let way = (target - pos).normalize_or_zero();
    if target != goal {
        // Keep right, off the oncoming lane.
        target -= way.perp() * LANE;
    }
    let fwd = car.state.forward();
    let mut cruise = drive.cruise;
    let mut dodge = 0.0;
    // Further ahead the faster it goes.
    let look = 60.0 + car.state.forward_speed().max(0.0) * 0.5;
    let chased = others.iter().any(|(at, _, police)| *police && at.distance(pos) < 250.0);
    for &(at, vel, _) in &others {
        let rel = at - pos;
        let (ahead, side) = (rel.dot(fwd), rel.dot(fwd.perp()));
        if ahead <= 0.0 || ahead >= look || side.abs() >= 12.0 {
            continue;
        }
        if vel.length() < 5.0 {
            // Standing (parked, waiting at a light): round it on the far side,
            // slower than a crash that draws heat.
            cruise = cruise.min(50.0);
            dodge = -side.signum() * 14.0;
        } else {
            // Moving: follow it.
            cruise = cruise.min(((ahead - 30.0) * 2.0).max(0.0) + vel.dot(fwd).max(0.0));
        }
    }
    let mut input = crate::vehicle::ai::seek(&car.state, target + fwd.perp() * dodge, cruise);
    // Stops at a red light ahead, like traffic, so nothing crosses its way at
    // speed; with a cruiser close behind it runs the light.
    let node = (target / BLOCK).round().as_ivec2();
    let to_node = crate::city::island::IslandPlan::node_pos(node) - pos;
    let vertical = to_node.y.abs() > to_node.x.abs();
    let to_line = to_node.abs().max_element() - (ROAD_HALF + 3.0);
    let light = signal_light(vertical, clock.0);
    let commit = if light == Light::Yellow { 30.0 } else { 0.0 };
    if !chased && city.plan().signalled(node) && light != Light::Green && to_line > commit && to_line < 160.0 {
        input.throttle = input.throttle.min(crate::vehicle::ai::brake_for(&car.state, to_line));
    }
    // Gives way to a car driving into the crossing across its path about
    // when it would get there itself.
    let crossing = crate::city::island::IslandPlan::node_pos(node);
    let mine = to_node.length() / car.state.forward_speed().max(20.0);
    let across = others.iter().any(|&(at, vel, _)| {
        let speed = vel.length();
        let theirs = at.distance(crossing) / speed.max(1.0);
        speed > 20.0 && at.distance(crossing) < 100.0 && vel.dot(crossing - at) > 0.0 && (vel / speed).dot(fwd).abs() < 0.5 && (theirs - mine).abs() < 0.7
    });
    if across && to_line > 0.0 && to_line < 140.0 {
        input.throttle = input.throttle.min(crate::vehicle::ai::brake_for(&car.state, to_line));
    }
    // Pushing on a wall or a post (or pinned by a cruiser): back off and go round.
    let speed = car.state.vel.length();
    car.input = drive.unstick.drive(input, speed, crate::game::dt(&time));
}

/// Police cars driving about (not parked at a roadblock).
type Patrols = (With<crate::vehicle::PoliceDriver>, Without<crate::crime::Roadblock>, Without<Player>);

/// Gets in a car, sets five stars once it is on a long street (so the
/// helicopter is called there), drives east until a roadblock is up ahead,
/// stops short of it and holds that spot under the searchlight. Patrol
/// cruisers that come within 250 are sent off (despawned, logged): the demo
/// shows the roadblock and the helicopter, not a box-in and a bust.
#[allow(clippy::too_many_arguments)]
fn demo_heli(
    mut commands: Commands,
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    (mut step, mut logged, mut hold, mut sent_off): (Local<u32>, Local<f32>, Local<Option<Vec2>>, Local<usize>),
    (mut heat, city): (ResMut<crate::crime::Heat>, Res<crate::city::City>),
    mut dialogue: ResMut<crate::story::Dialogue>,
    player: Single<(&Player, &mut WorldPos)>,
    mut cars: Query<&mut Car, Without<Player>>,
    patrols: Query<(Entity, &WorldPos), Patrols>,
    blocks: Query<&WorldPos, (With<crate::crime::Roadblock>, Without<Player>)>,
    helis: Query<&crate::heli::Helicopter>,
) {
    use crate::city::layout::{BLOCK, Dir, lane_point};
    // The start of the longest unbroken run of streets east across the island.
    let long_run = || {
        let plan = city.plan();
        let mut best = (0, 0, 0);
        for y in 0..=plan.size.y {
            let mut run = 0;
            for x in 0..=plan.size.x {
                if plan.road(bevy::math::IVec2::new(x, y), Dir::East) == Some(crate::city::island::RoadKind::Street) {
                    run += 1;
                    if run > best.0 {
                        best = (run, x + 1 - run, y);
                    }
                } else {
                    run = 0;
                }
            }
        }
        lane_point(Dir::East, best.2, (best.1 as f32 + 0.6) * BLOCK)
    };
    let now = time.elapsed_secs();
    let (player, mut pos) = player.into_inner();
    keys.release(KeyCode::KeyE);
    if *step >= 2 {
        heat.level = crate::crime::MAX_HEAT;
        for (patrol, at) in &patrols {
            if at.0.distance(pos.0) < 250.0 {
                commands.entity(patrol).despawn();
                *sent_off += 1;
            }
        }
    }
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
            // A long straight run east along a street.
            let start = long_run();
            if let Ok(mut car) = cars.get_mut(entity) {
                car.state = crate::vehicle::physics::CarState::new(start, 0.0);
            }
            info!("heli demo: driving east from {start}");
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
            *hold = Some(pos.0);
            info!("heli demo: stopped at {}, holding there", pos.0);
            *step = 4;
        }
        (4, Some(entity)) => {
            // Hold the spot: nothing (a cruiser's nudge, the slope of a brake) moves it on.
            if let (Some(spot), Ok(mut car)) = (*hold, cars.get_mut(entity)) {
                car.state = crate::vehicle::physics::CarState::new(spot, 0.0);
                car.input = Default::default();
            }
        }
        _ => {}
    }
    if now - *logged >= 1.0 {
        *logged = now;
        let blocks: Vec<String> = blocks.iter().map(|b| format!("{:.0}", b.0)).collect();
        for heli in &helis {
            info!(
                "heli demo t={now:.0}: player {:.0}, roadblock {blocks:?}, helicopter over {:.0}, spot {:.0} away from the player; patrols sent off {}",
                pos.0,
                heli.ground,
                heli.spot.distance(pos.0),
                *sent_off
            );
        }
    }
}

/// Where the boom demo aims: the parked car, then the middle of the crowd.
#[derive(Default)]
struct BoomPlan {
    step: u32,
    car: Vec2,
    crowd: Vec2,
    logged: f32,
    highest: f32,
    fired: f32,
    /// When the current step began.
    since: f32,
    /// Parking spots with open ground west of them and a spot for the crowd,
    /// nearest first, and how many of them were tried.
    candidates: Vec<(Vec2, Vec2)>,
    tried: usize,
}

/// Arms the player with rockets and grenades, fires a rocket at a parked
/// car down the road, then throws a grenade into a group of bystanders.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn demo_boom(
    mut commands: Commands,
    time: Res<Time>,
    mut plan: Local<BoomPlan>,
    mut images: ResMut<Assets<Image>>,
    (art, walls, city): (Res<crate::player::PersonArt>, Res<crate::city::Walls>, Res<crate::city::City>),
    buildings: Query<&crate::city::Building>,
    mut dialogue: ResMut<crate::story::Dialogue>,
    mut shots: MessageWriter<crate::combat::ShootAt>,
    mut blasts: MessageReader<crate::vehicle::damage::Explosion>,
    player: Single<(&mut WorldPos, &mut crate::combat::weapons::Arsenal), With<Player>>,
    cars: Query<&Car, (Without<crate::vehicle::TrafficDriver>, Without<crate::vehicle::PoliceDriver>, Without<Player>)>,
    bodies: Query<&crate::combat::Lift, With<crate::combat::Knocked>>,
    (helis, mut heat): (Query<&crate::heli::Helicopter>, ResMut<crate::crime::Heat>),
    caches: Query<&WorldPos, (With<crate::combat::weapons::Cache>, Without<Player>)>,
) {
    use crate::combat::weapons::Weapon;
    let now = time.elapsed_secs();
    let (mut pos, mut arsenal) = player.into_inner();
    while dialogue.line().is_some() {
        dialogue.advance();
    }
    for blast in blasts.read() {
        info!("boom demo t={now:.2}: explosion at {:.0} radius {} from a car: {}", blast.pos, blast.radius, blast.car.is_some());
    }
    let select = |arsenal: &mut crate::combat::weapons::Arsenal, weapon: Weapon| {
        for _ in 0..8 {
            if arsenal.current().0 == weapon {
                break;
            }
            arsenal.cycle();
        }
    };
    let in_step = now - plan.since;
    // No building may hide a point from the camera (only the streamed-in ones can).
    let seen = |p: Vec2| {
        let body = crate::projection::to_screen(p) + Vec2::Y * 14.0;
        buildings.iter().all(|b| crate::city::in_front_of(b.rect, p) || !b.screen_rect.contains(body))
    };
    let dry_and_clear = |p: Vec2| !city.plan().is_water(p) && crate::player::clear_of(&walls.0, p, 12.0);
    match plan.step {
        0 if now > 0.5 => {
            arsenal.add(Weapon::Rocket, 4);
            arsenal.add(Weapon::Grenade, 6);
            // A parking spot with open ground 90 west of it for the player,
            // and an open spot 70 from the player, clear of the other
            // spots, for the crowd: from the layout, as parked cars are only
            // kept around the camera.
            let spots = &city.0.parking;
            let mut candidates: Vec<(Vec2, Vec2)> = spots
                .iter()
                .map(|s| s.pos)
                .filter(|&c| (0..=9).all(|i| dry_and_clear(c - Vec2::new(10.0 * i as f32, 0.0))))
                .filter_map(|c| {
                    let from = c - Vec2::new(90.0, 0.0);
                    // Off the road, where traffic won't run them over first.
                    let crowd = (0..24)
                        .map(|i| from + Vec2::from_angle(0.8 + i as f32 * 0.2) * if i % 2 == 0 { 70.0 } else { 90.0 })
                        .find(|&p| dry_and_clear(p) && !city.plan().on_road(p) && spots.iter().all(|o| o.pos.distance(p) > 24.0))?;
                    Some((c, crowd))
                })
                .collect();
            candidates.sort_by(|a, b| a.0.distance(pos.0).total_cmp(&b.0.distance(pos.0)));
            let Some(&(car, _)) = candidates.first() else {
                error!("boom demo: no parking spot on the island with open ground west of it and room for a crowd");
                plan.step = 99;
                return;
            };
            info!("boom demo: {} parking spots fit; trying the nearest", candidates.len());
            plan.candidates = candidates;
            plan.tried = 0;
            pos.0 = car - Vec2::new(90.0, 0.0);
            plan.since = now;
            plan.step = 10;
        }
        // Standing by the spot: once the chunks and its car are in, check
        // nothing hides the car, the ground and the crowd; else the next spot.
        10 if in_step > 1.5 => {
            let (car, crowd) = plan.candidates[plan.tried];
            let parked = cars.iter().any(|c| c.state.pos.distance(car) < 3.0);
            let visible = seen(car) && (0..=9).all(|i| seen(car - Vec2::new(10.0 * i as f32, 0.0))) && seen(crowd);
            if parked && visible && cars.iter().all(|o| o.state.pos.distance(crowd) > 24.0) {
                plan.car = car;
                plan.crowd = crowd;
                select(&mut arsenal, Weapon::Rocket);
                info!("boom demo: player at {:.0}, parked car at {car:.0}, {:?}", pos.0, arsenal.current());
                plan.since = now;
                plan.step = 1;
                return;
            }
            plan.tried += 1;
            if plan.tried >= plan.candidates.len().min(40) {
                error!("boom demo: tried {} parking spots, none with its car in sight and the ground open", plan.tried);
                plan.step = 99;
                return;
            }
            pos.0 = plan.candidates[plan.tried].0 - Vec2::new(90.0, 0.0);
            plan.since = now;
        }
        1 if in_step > 0.5 => {
            shots.write(crate::combat::ShootAt(plan.car));
            plan.step = 2;
        }
        2 if in_step > 1.9 => {
            // Six bystanders standing in a loose group.
            for i in 0..6 {
                let at = plan.crowd + Vec2::from_angle(i as f32 * 1.05) * if i == 0 { 0.0 } else { 9.0 };
                let frames = art.people[i % art.people.len()].clone();
                commands.spawn((
                    crate::stacking::render::dynamic_stack(&mut images, frames, at, i as f32),
                    crate::player::Gait::default(),
                    crate::player::Fleeing { vel: Vec2::ZERO, ttl: 30.0 },
                    Name::new("bystander"),
                ));
            }
            info!("boom demo: six bystanders around {:.0}", plan.crowd);
            plan.step = 3;
        }
        3 if in_step > 2.5 => {
            select(&mut arsenal, Weapon::Grenade);
            shots.write(crate::combat::ShootAt(plan.crowd));
            info!("boom demo: {:?} in hand, throwing at the group", arsenal.current());
            plan.step = 4;
        }
        // Five stars bring the helicopter; a rocket brings it down.
        4 if in_step > 5.5 => {
            heat.level = crate::crime::MAX_HEAT;
            select(&mut arsenal, Weapon::Rocket);
            // Cars may get in the way: keep firing (and reloading) until it goes down.
            if helis.iter().any(|h| h.falling()) {
                info!("boom demo t={now:.2}: the helicopter is going down");
                plan.fired = now;
                plan.step = 5;
            } else if let Some(heli) = helis.iter().find(|h| h.ground.distance(pos.0) < 220.0)
                && now - plan.fired > 1.3
            {
                arsenal.add(Weapon::Rocket, 1);
                shots.write(crate::combat::ShootAt(heli.ground));
                plan.fired = now;
                info!("boom demo t={now:.2}: rocket at the helicopter over {:.0}", heli.ground);
            }
        }
        // Then over to the nearest weapon cache, and onto it.
        5 if now > plan.fired + 4.0 => {
            let near = caches.iter().map(|c| c.0).min_by(|a, b| a.distance(pos.0).total_cmp(&b.distance(pos.0)));
            if let Some(cache) = near {
                heat.level = 0.0;
                pos.0 = cache - Vec2::new(0.0, 16.0);
                plan.crowd = cache;
                info!("boom demo t={now:.2}: next to the weapon cache at {cache:.0}");
            }
            plan.step = 6;
        }
        6 if now > plan.fired + 7.0 => {
            pos.0 = plan.crowd;
            plan.step = 7;
        }
        _ => {}
    }
    let lifts: Vec<f32> = bodies.iter().map(|l| l.0).collect();
    let up = lifts.iter().copied().fold(0.0, f32::max);
    plan.highest = plan.highest.max(up);
    if !lifts.is_empty() && now - plan.logged >= 0.1 {
        plan.logged = now;
        let flying = lifts.iter().filter(|l| **l > 0.0).count();
        info!("boom demo t={now:.2}: {} down, {flying} in the air, highest now {up} px, highest so far {} px", lifts.len(), plan.highest);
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
    city: Res<crate::city::City>,
    player: Single<&mut WorldPos, With<Player>>,
) {
    // The tallest building near the middle of the island (from the layout: its
    // sprite is only drawn once the camera gets there).
    let middle = city.plan().world_size() / 2.0;
    let Some(building) = city
        .0
        .buildings
        .iter()
        .filter(|b| b.rect.center().distance(middle) < 450.0)
        .max_by(|a, b| a.floors.cmp(&b.floors).then(a.rect.height().total_cmp(&b.rect.height())))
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


/// Path of the sortall sweep, back and forth across the whole width of the
/// island's land: along every other east/west grid line from the north edge
/// of the land down to its south edge, whatever the size of the map.
fn sweep_path(plan: &crate::city::island::IslandPlan) -> Vec<Vec2> {
    use crate::city::layout::BLOCK;
    let land: Vec<IVec2> = plan.land_blocks().collect();
    let low = land.iter().copied().reduce(IVec2::min).unwrap();
    let high = land.iter().copied().reduce(IVec2::max).unwrap() + 1;
    let mut lines: Vec<i32> = (low.y..=high.y).rev().step_by(2).collect();
    if lines.last() != Some(&low.y) {
        lines.push(low.y);
    }
    let mut path = Vec::new();
    for (k, line) in lines.into_iter().enumerate() {
        let (a, b) = if k % 2 == 0 { (low.x, high.x) } else { (high.x, low.x) };
        path.push(Vec2::new(a as f32, line as f32) * BLOCK);
        path.push(Vec2::new(b as f32, line as f32) * BLOCK);
    }
    path
}

/// The point `distance` along a path of straight legs, and the leg's direction;
/// `None` past its end.
fn along_path(path: &[Vec2], mut distance: f32) -> Option<(Vec2, Vec2)> {
    for leg in path.windows(2) {
        let length = leg[0].distance(leg[1]);
        if distance <= length {
            let dir = (leg[1] - leg[0]).normalize_or_zero();
            return Some((leg[0] + dir * distance, dir));
        }
        distance -= length;
    }
    None
}

/// How fast the sortall sweep goes, in units a second, starting a second in:
/// about three and a half minutes over the island.
const SWEEP_SPEED: f32 = 370.0;

/// Walks the player across the whole city for the sortall check, so every
/// part of it is streamed in (and `zcheck`ed) on the way; logs the totals
/// once across and quits a second later (unless a screenshot is pending).
#[allow(clippy::too_many_arguments)]
fn sweep_city(
    time: Res<Time>,
    mut done: Local<Option<f32>>,
    (capture, reports, mut exit): (Option<Res<Capture>>, Option<Res<ZReports>>, MessageWriter<AppExit>),
    mut dialogue: ResMut<crate::story::Dialogue>,
    mut heat: ResMut<crate::crime::Heat>,
    (streamer, city): (Res<crate::city::stream::Streamer>, Res<crate::city::City>),
    player: Single<&mut WorldPos, With<Player>>,
) {
    heat.level = 0.0;
    while dialogue.line().is_some() {
        dialogue.advance();
    }
    let now = time.elapsed_secs();
    if let Some(at) = *done {
        if now > at + 1.0 && capture.is_none() {
            exit.write(AppExit::Success);
        }
        return;
    }
    if now < 1.0 {
        return;
    }
    let path = sweep_path(city.plan());
    match along_path(&path, (now - 1.0) * SWEEP_SPEED) {
        Some((at, _)) => player.into_inner().0 = at,
        None => {
            *done = Some(now);
            let stats = streamer.stats;
            info!(
                "sortall: swept the city in {:.1} s; chunks loaded {} unloaded {} (late {}), {} loaded now; zcheck reports {}",
                now - 1.0,
                stats.loads,
                stats.unloads,
                stats.late,
                stats.loaded,
                reports.map_or_else(|| "off".to_string(), |r| r.0.to_string())
            );
        }
    }
}

/// A car's top speed, for the stream demo's drive.
const STREAM_SPEED: f32 = 250.0;

#[derive(Default)]
struct StreamDrive {
    step: u32,
    path: Vec<Vec2>,
    driven: f32,
    started: f32,
    logged: f32,
    /// Real frame times while driving: the slowest in this log window and overall.
    window_max: f32,
    worst: f32,
    frames: u32,
    slow: u32,
    total: f32,
}

/// Gets in a car and drives it at top speed round the whole island and back,
/// on its roads: from the garage's road to the road crossings nearest the
/// island's west, north-west, north, north-east and east edges, over a
/// bridge to Saltgarden and back, then south-east, south, south-west and home,
/// the shortest way between each. Logs streaming and frame times.
#[allow(clippy::too_many_arguments)]
fn demo_stream(
    time: Res<Time>,
    real: Res<Time<bevy::time::Real>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut drive: Local<StreamDrive>,
    mut dialogue: ResMut<crate::story::Dialogue>,
    mut heat: ResMut<crate::crime::Heat>,
    (city, streamer): (Res<crate::city::City>, Res<crate::city::stream::Streamer>),
    (mut exit, mut wheel): (MessageWriter<AppExit>, MessageWriter<bevy::input::mouse::MouseWheel>),
    window: Single<Entity, With<Window>>,
    player: Single<(&Player, &mut WorldPos)>,
    mut cars: Query<&mut Car, Without<Player>>,
) {
    use crate::city::island::IslandPlan;
    use crate::city::layout::{BLOCK, nearest_line};
    let now = time.elapsed_secs();
    let (player, mut pos) = player.into_inner();
    keys.release(KeyCode::KeyE);
    heat.level = 0.0;
    while dialogue.line().is_some() {
        dialogue.advance();
    }
    match (drive.step, player.driving) {
        (0, None) if now > 0.5 => {
            let nearest = cars.iter().map(|c| c.state.pos).min_by(|a, b| a.distance(pos.0).total_cmp(&b.distance(pos.0)));
            if let Some(at) = nearest {
                pos.0 = at + Vec2::new(0.0, -12.0);
                keys.press(KeyCode::KeyE);
                drive.step = 1;
            }
            if std::env::var("SINDICATE_ZOOM_OUT").is_ok() {
                use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
                for _ in 0..3 {
                    wheel.write(MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y: -1.0, window: *window, phase: bevy::input::touch::TouchPhase::Moved });
                }
                info!("stream demo: zoomed all the way out");
            }
        }
        (1, Some(_)) => {
            // On the road in front of the garage, then round the city's edge roads.
            let plan = city.plan();
            let start = Vec2::new(city.0.garage_drop.x, nearest_line(city.0.garage_drop.y) as f32 * BLOCK);
            let land: Vec<IVec2> = plan.land_blocks().filter(|b| !plan.islet.contains(*b)).collect();
            let (low, high) = (land.iter().copied().reduce(IVec2::min).unwrap().as_vec2(), (land.iter().copied().reduce(IVec2::max).unwrap() + 1).as_vec2());
            let at = |t: Vec2| IslandPlan::node_pos(plan.nearest_node((low + (high - low) * t) * BLOCK));
            let islet = IslandPlan::node_pos(plan.nearest_node(plan.islet.world().center()));
            let stops = [
                start,
                at(Vec2::new(0.0, 0.5)),
                at(Vec2::new(0.1, 0.9)),
                at(Vec2::new(0.5, 1.0)),
                at(Vec2::new(0.9, 0.9)),
                at(Vec2::new(1.0, 0.5)),
                islet,
                at(Vec2::new(1.0, 0.5)),
                at(Vec2::new(0.9, 0.1)),
                at(Vec2::new(0.5, 0.0)),
                at(Vec2::new(0.1, 0.1)),
                start,
            ];
            drive.path = vec![start];
            for leg in stops.windows(2) {
                drive.path.extend(plan.route(leg[0], leg[1]).into_iter().skip(1));
            }
            drive.path.dedup_by(|a, b| a.distance(*b) < 0.5);
            drive.started = now;
            drive.logged = now;
            let length: f32 = drive.path.windows(2).map(|l| l[0].distance(l[1])).sum();
            let s = streamer.stats;
            info!(
                "stream demo: driving {length:.0} units at {STREAM_SPEED} from {start:.0}; {} chunks loaded, {} baking, {} entities (first frame: {} chunks in {:.0} ms)",
                s.loaded, s.baking, s.entities, s.first_chunks, s.first_ms
            );
            drive.step = 2;
        }
        (2, Some(entity)) => {
            let frame = real.delta_secs() * 1000.0;
            drive.window_max = drive.window_max.max(frame);
            drive.worst = drive.worst.max(frame);
            drive.frames += 1;
            drive.total += frame;
            drive.slow += u32::from(frame > 1000.0 / 30.0);
            drive.driven += STREAM_SPEED * time.delta_secs();
            let Ok(mut car) = cars.get_mut(entity) else { return };
            car.health = 100.0;
            let s = streamer.stats;
            match along_path(&drive.path, drive.driven) {
                Some((at, dir)) => {
                    car.state = crate::vehicle::physics::CarState { pos: at, heading: dir.to_angle(), vel: dir * STREAM_SPEED };
                    if now - drive.logged >= 1.0 {
                        drive.logged = now;
                        info!(
                            "stream demo t={now:.1}: at {at:.0}; chunks loaded {} baking {} entities {}; loads {} unloads {} late {}; slowest bake {:.0} ms; slowest frame this second {:.1} ms",
                            s.loaded, s.baking, s.entities, s.loads, s.unloads, s.late, s.slowest_bake_ms, drive.window_max
                        );
                        drive.window_max = 0.0;
                    }
                }
                None => {
                    info!(
                        "stream demo: done in {:.1} s; loads {} unloads {} late {}; {} chunks loaded, {} entities; frames {} mean {:.1} ms, slowest {:.1} ms, over 33 ms {}",
                        now - drive.started,
                        s.loads,
                        s.unloads,
                        s.late,
                        s.loaded,
                        s.entities,
                        drive.frames,
                        drive.total / drive.frames.max(1) as f32,
                        drive.worst,
                        drive.slow
                    );
                    drive.started = now;
                    drive.step = 3;
                }
            }
        }
        (3, _) if now > drive.started + 0.5 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

type Checked<'a> = (Entity, &'a WorldPos, &'a crate::stacking::render::Depth, &'a Transform, Option<&'a Name>);

/// How many sprites `zcheck` found drawn over a building that should hide them.
#[derive(Resource, Default)]
struct ZReports(usize);

/// Logs every sprite drawn over a building that should hide it.
fn zcheck(
    mut reported: ResMut<ZReports>,
    images: Res<Assets<Image>>,
    buildings: Query<(&crate::city::Building, &Sprite)>,
    things: Query<Checked, Without<crate::city::Building>>,
) {
    if reported.0 > 40 {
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
            reported.0 += 1;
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

/// One block's crowd of the sortall check.
#[derive(Component)]
struct SortCrowd(IVec2);

/// A person every 3 units along every sidewalk, for `zcheck`; with
/// `SINDICATE_SORT_RUN` they all run off in different directions. The island
/// is too big to crowd all at once: each land block gets its crowd once,
/// as the sweep comes within reach of it, and loses it once well past.
fn demo_sort_all(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    art: Res<crate::player::PersonArt>,
    city: Res<crate::city::City>,
    mut done: Local<std::collections::HashSet<IVec2>>,
    player: Single<&WorldPos, With<Player>>,
    crowds: Query<(Entity, &SortCrowd)>,
) {
    const REACH: i32 = 4;
    let here = crate::city::layout::block_of(player.0);
    for (entity, crowd) in &crowds {
        if (crowd.0 - here).abs().max_element() > REACH + 2 {
            commands.entity(entity).despawn();
        }
    }
    let plan = city.plan();
    for by in here.y - REACH..=here.y + REACH {
        for bx in here.x - REACH..=here.x + REACH {
            let block = IVec2::new(bx, by);
            if !plan.is_land(block) || !done.insert(block) {
                continue;
            }
            let rect = crate::street::ring(block);
            let steps = (2.0 * (rect.width() + rect.height()) / 3.0) as usize;
            for i in 0..steps {
                let (pos, _) = crate::street::ring_point(rect, i as f32 * 3.0);
                let person = commands.spawn((crate::stacking::render::dynamic_stack(&mut images, art.people[0].clone(), pos, 0.0), SortCrowd(block))).id();
                if std::env::var("SINDICATE_SORT_RUN").is_ok() {
                    let vel = Vec2::from_angle(i as f32 * 2.399) * 60.0;
                    commands.entity(person).insert((crate::player::Gait::default(), crate::player::Fleeing { vel, ttl: 60.0 }));
                }
            }
        }
    }
}
