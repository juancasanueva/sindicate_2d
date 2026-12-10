//! Top-level wiring: system ordering, shared resources and every plugin.

use bevy::prelude::*;

use crate::audio::SoundPlugin;
use crate::camera::CameraPlugin;
use crate::city::CityPlugin;
use crate::combat::CombatPlugin;
use crate::crime::CrimePlugin;
use crate::debug::DebugPlugin;
use crate::heli::HeliPlugin;
use crate::hud::HudPlugin;
use crate::jobs::JobsPlugin;
use crate::player::PlayerPlugin;
use crate::stacking::render::{place_on_screen, redraw_dynamic_stacks, resort_moved_sprites};
use crate::street::StreetPlugin;
use crate::util::rng::Rng;
use crate::vehicle::VehiclePlugin;
use crate::weather::WeatherPlugin;

/// Frame phases, run in this order every update.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum GameSet {
    /// Read input that changes who controls what.
    Input,
    /// Decide what every driver wants to do.
    Ai,
    /// Move things and resolve collisions.
    Physics,
    /// Game rules reacting to the new state.
    Rules,
    /// Turn the simulation into sprites.
    Present,
}

#[derive(Resource)]
pub struct GameRng(pub Rng);

/// The seed of the game's dice.
pub const GAME_SEED: u64 = 0x5EED_CAFE;

/// Frame time, clamped so a hitch never tunnels cars through walls.
pub fn dt(time: &Time) -> f32 {
    time.delta_secs().min(1.0 / 30.0)
}

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb_u8(12, 13, 22)))
            .insert_resource(GameRng(Rng::new(GAME_SEED)))
            .configure_sets(
                Update,
                (GameSet::Input, GameSet::Ai, GameSet::Physics, GameSet::Rules, GameSet::Present).chain(),
            )
            .add_plugins((
                CityPlugin,
                VehiclePlugin,
                PlayerPlugin,
                CrimePlugin,
                JobsPlugin,
                WeatherPlugin,
                CameraPlugin,
                HudPlugin,
                DebugPlugin,
            ))
            .add_plugins((
                StreetPlugin,
                CombatPlugin,
                SoundPlugin,
                crate::story::StoryPlugin,
                HeliPlugin,
                crate::missions::MissionsPlugin,
                crate::cheats::CheatsPlugin,
            ))
            .add_systems(
                Update,
                (redraw_dynamic_stacks, (place_on_screen, crate::city::sort_around_buildings, resort_moved_sprites).chain()).in_set(GameSet::Present),
            );
    }
}
