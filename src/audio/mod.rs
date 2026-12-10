//! Game audio: synthesized one-shots played where things happen, plus rain,
//! siren and helicopter rotor loops, and the car radio.

pub mod radio;
pub mod synth;

use bevy::audio::Volume;
use bevy::prelude::*;

use crate::crime::Heat;
use crate::game::GameSet;
use crate::heli::Helicopter;
use crate::player::Player;
use crate::stacking::render::WorldPos;
use crate::vehicle::PoliceDriver;

/// Beyond this distance from the player a sound is silent.
const HEARING: f32 = 420.0;

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Sounds>()
            .add_message::<Sfx>()
            .add_systems(Startup, start_loops)
            .add_plugins(radio::RadioPlugin)
            .add_systems(Update, (play_sfx, siren_volume, rotor_volume).in_set(GameSet::Present));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Horn,
    Gunshot,
    Crash,
    Explosion,
    /// A rocket leaving the launcher.
    Launch,
    /// A car going into the water.
    Splash,
}

/// Play a one-shot at a world position, `loudness` in 0..=1.
#[derive(Message, Clone, Copy, Debug)]
pub struct Sfx {
    pub sound: Sound,
    pub pos: Vec2,
    pub loudness: f32,
}

#[derive(Resource)]
pub struct Sounds {
    horn: Handle<AudioSource>,
    gunshot: Handle<AudioSource>,
    crash: Handle<AudioSource>,
    explosion: Handle<AudioSource>,
    launch: Handle<AudioSource>,
    splash: Handle<AudioSource>,
    siren: Handle<AudioSource>,
    rotor: Handle<AudioSource>,
    rain: Handle<AudioSource>,
}

impl FromWorld for Sounds {
    fn from_world(world: &mut World) -> Self {
        let mut sources = world.resource_mut::<Assets<AudioSource>>();
        let mut add = |samples: Vec<f32>| sources.add(AudioSource { bytes: synth::wav_bytes(&samples).into() });
        Self {
            horn: add(synth::horn()),
            gunshot: add(synth::gunshot()),
            crash: add(synth::crash()),
            explosion: add(synth::explosion()),
            launch: add(synth::launch()),
            splash: add(synth::splash()),
            siren: add(synth::siren()),
            rotor: add(synth::rotor()),
            rain: add(synth::rain()),
        }
    }
}

/// The siren loop; its volume follows the nearest police car.
#[derive(Component)]
struct SirenLoop;

/// The rotor loop; its volume follows the helicopter.
#[derive(Component)]
struct RotorLoop;

fn start_loops(mut commands: Commands, sounds: Res<Sounds>) {
    commands.spawn((AudioPlayer::new(sounds.rain.clone()), PlaybackSettings::LOOP.with_volume(Volume::Linear(0.35))));
    commands.spawn((
        AudioPlayer::new(sounds.siren.clone()),
        PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
        SirenLoop,
    ));
    commands.spawn((
        AudioPlayer::new(sounds.rotor.clone()),
        PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
        RotorLoop,
    ));
}

/// Volume for a sound `distance` away from the listener.
pub fn falloff(distance: f32) -> f32 {
    (1.0 - distance / HEARING).clamp(0.0, 1.0).powi(2)
}

fn play_sfx(
    mut commands: Commands,
    mut requests: MessageReader<Sfx>,
    sounds: Res<Sounds>,
    listener: Single<&WorldPos, With<Player>>,
) {
    for sfx in requests.read() {
        let volume = sfx.loudness * falloff(listener.0.distance(sfx.pos));
        if volume < 0.02 {
            continue;
        }
        let source = match sfx.sound {
            Sound::Horn => &sounds.horn,
            Sound::Gunshot => &sounds.gunshot,
            Sound::Crash => &sounds.crash,
            Sound::Explosion => &sounds.explosion,
            Sound::Launch => &sounds.launch,
            Sound::Splash => &sounds.splash,
        };
        commands.spawn((AudioPlayer::new(source.clone()), PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume))));
    }
}

fn siren_volume(
    heat: Res<Heat>,
    listener: Single<&WorldPos, With<Player>>,
    police: Query<&WorldPos, With<PoliceDriver>>,
    mut siren: Query<&mut AudioSink, With<SirenLoop>>,
) {
    let nearest = police.iter().map(|p| p.0.distance(listener.0)).fold(f32::INFINITY, f32::min);
    let volume = if heat.level > 0.0 { 0.45 * falloff(nearest) } else { 0.0 };
    for mut sink in &mut siren {
        sink.set_volume(Volume::Linear(volume));
    }
}

fn rotor_volume(
    listener: Single<&WorldPos, With<Player>>,
    helis: Query<&Helicopter>,
    mut rotor: Query<&mut AudioSink, With<RotorLoop>>,
) {
    // Heard from further than street sounds: it is overhead.
    let nearest = helis.iter().map(|h| h.ground.distance(listener.0)).fold(f32::INFINITY, f32::min);
    let volume = 0.55 * falloff(nearest * 0.6);
    for mut sink in &mut rotor {
        sink.set_volume(Volume::Linear(volume));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_fade_with_distance() {
        assert_eq!(falloff(0.0), 1.0);
        assert!(falloff(100.0) > falloff(200.0));
        assert_eq!(falloff(HEARING + 1.0), 0.0);
    }
}
