//! Screen-space text: cash, heat, objective, controls and short messages.

use bevy::prelude::*;

use crate::crime::{Heat, MAX_HEAT};
use crate::game::{GameSet, dt};
use crate::jobs::Wallet;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Toast>()
            .init_resource::<Objective>()
            .add_systems(Startup, spawn_hud)
            .add_systems(Update, update_hud.in_set(GameSet::Present));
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
    Heat,
    Objective,
    Toast,
}

const AMBER: Color = Color::srgb(1.0, 0.75, 0.35);
const COLD: Color = Color::srgb(0.7, 0.8, 0.95);

fn spawn_hud(mut commands: Commands) {
    let text = |content: &str, size: f32, color: Color, node: Node| {
        (Text::new(content), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color), node)
    };
    let corner = |left: Option<f32>, right: Option<f32>, top: Option<f32>, bottom: Option<f32>| Node {
        position_type: PositionType::Absolute,
        left: left.map_or(Val::Auto, Val::Px),
        right: right.map_or(Val::Auto, Val::Px),
        top: top.map_or(Val::Auto, Val::Px),
        bottom: bottom.map_or(Val::Auto, Val::Px),
        ..default()
    };
    commands.spawn((text("$0", 26.0, AMBER, corner(Some(18.0), None, Some(14.0), None)), HudText::Cash));
    let red = Color::srgb(1.0, 0.3, 0.35);
    commands.spawn((text("", 26.0, red, corner(None, Some(18.0), Some(14.0), None)), HudText::Heat));
    commands.spawn((text("", 18.0, COLD, corner(Some(18.0), None, None, Some(40.0))), HudText::Objective));
    commands.spawn(text(
        "WASD move/drive   Shift jog   E enter/exit   Space handbrake   Wheel zoom",
        13.0,
        Color::srgba(0.7, 0.75, 0.85, 0.6),
        corner(Some(18.0), None, None, Some(16.0)),
    ));
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(30.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(text("", 30.0, AMBER, Node::default()), HudText::Toast)],
    ));
}

fn update_hud(
    time: Res<Time>,
    wallet: Res<Wallet>,
    heat: Res<Heat>,
    objective: Res<Objective>,
    mut toast: ResMut<Toast>,
    mut texts: Query<(&HudText, &mut Text)>,
) {
    toast.ttl -= dt(&time);
    let stars: String = (0..MAX_HEAT as u32).map(|i| if i < heat.stars() { '*' } else { '.' }).collect();
    for (kind, mut text) in &mut texts {
        let content = match kind {
            HudText::Cash => format!("${}", wallet.cash),
            HudText::Heat => if heat.stars() > 0 { format!("HEAT {stars}") } else { String::new() },
            HudText::Objective => objective.0.clone(),
            HudText::Toast => if toast.ttl > 0.0 { toast.text.clone() } else { String::new() },
        };
        if text.0 != content {
            text.0 = content;
        }
    }
}
