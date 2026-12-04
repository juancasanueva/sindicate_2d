//! Screen-space HUD: a status panel (cash, health, heat), a job box, the
//! minimap with GPS distance, and short messages.

pub mod minimap;

use bevy::prelude::*;

use self::minimap::{METRES_PER_UNIT, Minimap, gps_route, route_length};
use crate::combat::weapons::Arsenal;
use crate::combat::{Health, MAX_ARMOUR, PLAYER_HP};
use crate::crime::{Heat, MAX_HEAT};
use crate::game::{GameSet, dt};
use crate::jobs::{GOAL, Waypoint, Wallet};
use crate::player::Player;
use crate::stacking::render::WorldPos;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Toast>()
            .init_resource::<Objective>()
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

#[derive(Component)]
enum HudText {
    Cash,
    Weapon,
    Objective,
    Progress,
    Gps,
    Toast,
}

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
        job.spawn((label("", 16.0, COLD), HudText::Objective));
        job.spawn((label("", 12.0, DIM), HudText::Progress));
    });
    commands.spawn((
        label("WASD move/drive   Shift jog   E enter/exit   LMB shoot   Q weapon   Space handbrake   Wheel zoom", 12.0, DIM),
        absolute(Some(18.0), None, None, Some(12.0)),
    ));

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
    });

    commands.spawn((
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), top: Val::Percent(28.0), justify_content: JustifyContent::Center, ..default() },
        children![(label("", 28.0, AMBER), HudText::Toast)],
    ));
}

#[allow(clippy::too_many_arguments)]
fn update_hud(
    time: Res<Time>,
    wallet: Res<Wallet>,
    heat: Res<Heat>,
    objective: Res<Objective>,
    waypoint: Res<Waypoint>,
    mut toast: ResMut<Toast>,
    player: Single<(&WorldPos, &Health, &Arsenal), With<Player>>,
    mut texts: Query<(&HudText, &mut Text)>,
    mut fill: Single<&mut Node, (With<HealthFill>, Without<ArmourFill>)>,
    mut armour: Single<&mut Node, (With<ArmourFill>, Without<HealthFill>)>,
    mut pips: Query<(&HeatPip, &mut BackgroundColor)>,
) {
    toast.ttl -= dt(&time);
    let (pos, health, arsenal) = player.into_inner();
    let (weapon, ammo) = arsenal.current();
    let gps = waypoint.0.map(|target| route_length(&gps_route(pos.0, target)) * METRES_PER_UNIT);
    for (kind, mut text) in &mut texts {
        let content = match kind {
            HudText::Cash => format_cash(wallet.cash),
            HudText::Weapon => format!("{}  {ammo}", weapon.spec().name),
            HudText::Objective => objective.0.clone(),
            HudText::Progress => format!("{} of {} to buy into the syndicate", format_cash(wallet.cash), format_cash(GOAL)),
            HudText::Gps => gps.map_or(String::new(), |m| format!("GPS  {:.0} m", (m / 10.0).round() * 10.0)),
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
    fn cash_gets_thousands_separators() {
        assert_eq!(format_cash(0), "$0");
        assert_eq!(format_cash(999), "$999");
        assert_eq!(format_cash(1000), "$1,000");
        assert_eq!(format_cash(1234567), "$1,234,567");
        assert_eq!(format_cash(-2500), "-$2,500");
    }
}
