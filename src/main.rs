use bevy::prelude::*;
use sindicate::game::GamePlugin;

fn main() {
    // SINDICATE_WINDOW=1280x1000 opens a window of that size (for testing).
    let size = std::env::var("SINDICATE_WINDOW")
        .ok()
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1280, 720));
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(ImagePlugin::default_nearest())
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Sindicate".into(),
                        resolution: size.into(),
                        ..default()
                    }),
                    ..default()
                }),
        )
        .add_plugins(GamePlugin)
        .run();
}
