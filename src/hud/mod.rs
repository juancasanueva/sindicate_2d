//! Screen-space HUD: a status panel (cash, health, heat), a job box, the
//! minimap with GPS distance and the radio station, short messages, and the
//! full-screen map (M).

pub mod map;
pub mod minimap;

use bevy::prelude::*;

use self::minimap::{METRES_PER_UNIT, Minimap, gps_route, route_length};
use crate::audio::radio::Radio;
use crate::combat::weapons::Arsenal;
use crate::combat::{Health, MAX_ARMOUR, PLAYER_HP};
use crate::crime::{Heat, MAX_HEAT};
use crate::game::{GameSet, dt};
use crate::jobs::{Waypoint, Wallet};
use crate::story::Story;
use crate::player::Player;
use crate::stacking::render::WorldPos;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Toast>()
            .init_resource::<Objective>()
            .init_resource::<JobHud>()
            .add_plugins(map::MapPlugin)
            .add_systems(Startup, (minimap::setup, spawn_hud).chain())
            .add_systems(Update, (update_hud, minimap::redraw).in_set(GameSet::Present));
    }
}

/// A short message in the middle of the screen.
#[derive(Resource, Default)]
pub struct Toast {
    text: String,
    ttl: f32,
}

impl Toast {
    pub fn show(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.ttl = 2.5;
    }

    /// Shows the message unless it is already up (for conditions that hold every frame).
    pub fn show_once(&mut self, text: &str) {
        if self.ttl <= 0.0 || self.text != text {
            self.show(text);
        } else {
            self.ttl = self.ttl.max(0.5);
        }
    }
}

#[derive(Resource, Default)]
pub struct Objective(pub String);

/// What a job with its own rules shows besides the objective: the stage
/// it is at, and a meter at the top of the screen.
#[derive(Resource, Default, Debug)]
pub struct JobHud {
    /// "STAGE 2/3  BOMB RUN"-style line over the objective.
    pub stage: Option<String>,
    pub meter: Option<Meter>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Meter {
    /// Seconds left for something, with what it is for.
    Countdown { label: &'static str, secs: f32 },
    /// A speed against the line it must stay over (world units per second);
    /// `armed` once the line counts.
    Speed { speed: f32, min: f32, armed: bool },
}

/// World units per second as km/h, for the speed readout.
pub fn kmh(speed: f32) -> f32 {
    speed * METRES_PER_UNIT * 3.6
}

/// Seconds as "m:ss", rounded up so 0:00 means time is up.
pub fn format_clock(secs: f32) -> String {
    let whole = secs.max(0.0).ceil() as u32;
    format!("{}:{:02}", whole / 60, whole % 60)
}

impl Meter {
    /// The text and whether it is a warning (red).
    pub fn text(&self) -> (String, bool) {
        match *self {
            Meter::Countdown { label, secs } => (format!("{label}  {}", format_clock(secs)), secs < 10.0),
            Meter::Speed { speed, min, armed } => {
                let (now, line) = (kmh(speed).round(), kmh(min).round());
                if armed {
                    (format!("{now:.0} km/h   MIN {line:.0}"), speed < min)
                } else {
                    (format!("{now:.0} km/h   ARMS AT {line:.0}"), false)
                }
            }
        }
    }
}

#[derive(Component)]
enum HudText {
    Cash,
    Weapon,
    Stage,
    Objective,
    Progress,
    Gps,
    Radio,
    Toast,
    Meter,
}

#[derive(Component)]
struct MeterPanel;

#[derive(Component)]
struct HealthFill;

#[derive(Component)]
struct ArmourFill;

#[derive(Component)]
struct HeatPip(u32);

const AMBER: Color = Color::srgb(1.0, 0.72, 0.32);
const COLD: Color = Color::srgb(0.72, 0.8, 0.95);
const PANEL: Color = Color::srgba(0.05, 0.06, 0.11, 0.78);
const EDGE: Color = Color::srgba(1.0, 0.72, 0.32, 0.55);
const DIM: Color = Color::srgba(0.7, 0.75, 0.85, 0.55);

/// Thousands separators: 12345 -> "12,345".
pub fn format_cash(cash: i32) -> String {
    let digits = cash.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    format!("{}${out}", if cash < 0 { "-" } else { "" })
}

fn label(content: &str, size: f32, color: Color) -> impl Bundle {
    (Text::new(content), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color))
}

fn panel(node: Node) -> impl Bundle {
    (
        Node { padding: UiRect::all(px(10)), border: UiRect::left(px(3)), border_radius: BorderRadius::all(px(6)), ..node },
        BackgroundColor(PANEL),
        BorderColor::all(EDGE),
    )
}

fn absolute(left: Option<f32>, right: Option<f32>, top: Option<f32>, bottom: Option<f32>) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: left.map_or(Val::Auto, Val::Px),
        right: right.map_or(Val::Auto, Val::Px),
        top: top.map_or(Val::Auto, Val::Px),
        bottom: bottom.map_or(Val::Auto, Val::Px),
        ..default()
    }
}

fn spawn_hud(mut commands: Commands, minimap: Res<Minimap>) {
    // Status: cash, then a health bar, then five heat pips.
    let column = Node { flex_direction: FlexDirection::Column, row_gap: px(6), ..absolute(Some(16.0), None, Some(14.0), None) };
    commands.spawn(panel(column)).with_children(|status| {
        status.spawn((label("$0", 24.0, AMBER), HudText::Cash));
        status
            .spawn(Node { width: px(170), height: px(8), ..default() })
            .insert(BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.08)))
            .with_child((
                Node { width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
                BackgroundColor(Color::srgb(0.85, 0.22, 0.3)),
                HealthFill,
            ));
        // Armour: a thin bar right under health, empty without a vest.
        status.spawn(Node { width: px(170), height: px(3), ..default() }).with_child((
            Node { width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() },
            BackgroundColor(Color::srgb(0.4, 0.65, 1.0)),
            ArmourFill,
        ));
        status.spawn(Node { column_gap: px(4), align_items: AlignItems::Center, ..default() }).with_children(|row| {
            row.spawn(label("HEAT", 11.0, DIM));
            for i in 0..MAX_HEAT as u32 {
                row.spawn((
                    Node { width: px(22), height: px(6), ..default() },
                    BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.1)),
                    HeatPip(i),
                ));
            }
        });
        status.spawn((label("", 13.0, COLD), HudText::Weapon));
    });

    // Job box, bottom left.
    let job = Node { flex_direction: FlexDirection::Column, row_gap: px(4), width: px(400), ..absolute(Some(16.0), None, None, Some(34.0)) };
    commands.spawn(panel(job)).with_children(|job| {
        job.spawn(label("JOB", 11.0, AMBER));
        job.spawn((label("", 12.0, AMBER), HudText::Stage));
        job.spawn((label("", 16.0, COLD), HudText::Objective));
        job.spawn((label("", 12.0, DIM), HudText::Progress));
    });
    commands.spawn((
        label("WASD move/drive   Shift jog   E enter/exit/talk   LMB shoot/throw   Q weapon   Space handbrake/next line   Wheel zoom   M map   N radio", 12.0, DIM),
        absolute(Some(18.0), None, None, Some(12.0)),
    ));

    // A job's countdown or speed, top middle.
    commands
        .spawn((
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), top: px(14), justify_content: JustifyContent::Center, ..default() },
            Visibility::Hidden,
            MeterPanel,
        ))
        .with_children(|row| {
            row.spawn(panel(Node { padding: UiRect::axes(px(16), px(8)), ..default() }))
                .with_child((label("", 26.0, AMBER), HudText::Meter));
        });

    // Minimap with the GPS distance under it, bottom right.
    let size = minimap::SIZE as f32;
    let corner = Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: px(6), ..absolute(None, Some(16.0), None, Some(14.0)) };
    commands.spawn(corner).with_children(|corner| {
        corner.spawn((
            ImageNode::new(minimap.image.clone()),
            Node { width: px(size), height: px(size), border: UiRect::all(px(2)), border_radius: BorderRadius::MAX, ..default() },
            BorderColor::all(EDGE),
        ));
        corner.spawn((label("", 14.0, AMBER), HudText::Gps));
        corner.spawn((label("", 12.0, COLD), HudText::Radio));
    });

    commands.spawn((
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), top: Val::Percent(28.0), justify_content: JustifyContent::Center, ..default() },
        children![(label("", 28.0, AMBER), HudText::Toast)],
    ));
}

#[allow(clippy::too_many_arguments)]
fn update_hud(
    time: Res<Time>,
    (wallet, story): (Res<Wallet>, Res<Story>),
    heat: Res<Heat>,
    (objective, job): (Res<Objective>, Res<JobHud>),
    (waypoint, radio, city): (Res<Waypoint>, Res<Radio>, Res<crate::city::City>),
    mut toast: ResMut<Toast>,
    player: Single<(&WorldPos, &Health, &Arsenal, &Player)>,
    mut texts: Query<(&HudText, &mut Text, &mut TextColor)>,
    mut meter: Single<&mut Visibility, With<MeterPanel>>,
    mut fill: Single<&mut Node, (With<HealthFill>, Without<ArmourFill>)>,
    mut armour: Single<&mut Node, (With<ArmourFill>, Without<HealthFill>)>,
    mut pips: Query<(&HeatPip, &mut BackgroundColor)>,
) {
    toast.ttl -= dt(&time);
    let (pos, health, arsenal, driver) = player.into_inner();
    let (weapon, ammo) = arsenal.current();
    let gps = waypoint.0.map(|target| route_length(&gps_route(city.plan(), pos.0, target)) * METRES_PER_UNIT);
    **meter = if job.meter.is_some() { Visibility::Inherited } else { Visibility::Hidden };
    let blink = ((time.elapsed_secs() * 5.0) as u32).is_multiple_of(2);
    for (kind, mut text, mut color) in &mut texts {
        let content = match kind {
            HudText::Cash => format_cash(wallet.cash),
            HudText::Weapon => format!("{}  {ammo}", weapon.spec().name),
            HudText::Stage => job.stage.clone().unwrap_or_default(),
            HudText::Meter => {
                let (content, warn) = job.meter.map(|m| m.text()).unwrap_or_default();
                color.0 = if warn && blink { Color::srgb(1.0, 0.3, 0.35) } else { AMBER };
                content
            }
            HudText::Objective => objective.0.clone(),
            HudText::Progress => story.progress(&wallet),
            HudText::Gps => gps.map_or(String::new(), |m| format!("GPS  {:.0} m", (m / 10.0).round() * 10.0)),
            HudText::Radio => radio.playing(driver.driving.is_some()).map_or(String::new(), |_| format!("RADIO  {}", radio.label())),
            HudText::Toast => if toast.ttl > 0.0 { toast.text.clone() } else { String::new() },
        };
        if text.0 != content {
            text.0 = content;
        }
    }
    fill.width = Val::Percent(100.0 * health.hp / PLAYER_HP);
    armour.width = Val::Percent(100.0 * health.armour / MAX_ARMOUR);
    let flash = ((time.elapsed_secs() * 4.0) as u32).is_multiple_of(2);
    for (pip, mut color) in &mut pips {
        color.0 = if pip.0 < heat.stars() {
            if flash { Color::srgb(1.0, 0.25, 0.35) } else { Color::srgb(0.3, 0.5, 1.0) }
        } else {
            Color::srgba(1.0, 1.0, 1.0, 0.1)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks_count_whole_seconds_up() {
        assert_eq!(format_clock(0.0), "0:00");
        assert_eq!(format_clock(0.2), "0:01");
        assert_eq!(format_clock(65.0), "1:05");
        assert_eq!(format_clock(-3.0), "0:00");
    }

    #[test]
    fn the_speed_meter_warns_only_under_the_line_once_armed() {
        let under = Meter::Speed { speed: 80.0, min: 100.0, armed: true };
        let over = Meter::Speed { speed: 120.0, min: 100.0, armed: true };
        let unarmed = Meter::Speed { speed: 10.0, min: 100.0, armed: false };
        assert!(under.text().1 && !over.text().1 && !unarmed.text().1);
        assert_eq!(over.text().0, "86 km/h   MIN 72");
        assert_eq!(Meter::Countdown { label: "LOSE THE HEAT", secs: 61.5 }.text(), ("LOSE THE HEAT  1:02".into(), false));
    }

    #[test]
    fn cash_gets_thousands_separators() {
        assert_eq!(format_cash(0), "$0");
        assert_eq!(format_cash(999), "$999");
        assert_eq!(format_cash(1000), "$1,000");
        assert_eq!(format_cash(1234567), "$1,234,567");
        assert_eq!(format_cash(-2500), "-$2,500");
    }
}
