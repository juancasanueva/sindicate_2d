//! The car radio: N tunes through the stations and off. Music plays only
//! while the player is in a car and is silent on foot; the station tuned is
//! kept. Every change fades: the old voice fades out while the new station
//! fades in from the top of its loop.

use bevy::audio::Volume;
use bevy::prelude::*;

use super::synth;
use crate::game::{GameSet, dt};
use crate::hud::Toast;
use crate::player::Player;

/// A station on the dial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Station {
    pub name: &'static str,
}

pub const STATIONS: [Station; 4] = [
    Station { name: "NEON DRIFT 88.4" },
    Station { name: "SLOW STEAM 93.1" },
    Station { name: "BLUE HOUR 101.7" },
    Station { name: "RADIO UNDERTOW 87.9" },
];

/// Loudness of the radio at full volume.
const RADIO_VOLUME: f32 = 0.45;
/// Seconds for a voice to fade fully in or out.
const FADE: f32 = 0.35;

/// What the radio is tuned to (`None` is off).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Radio {
    pub tuned: Option<usize>,
}

impl Default for Radio {
    fn default() -> Self {
        Self { tuned: Some(0) }
    }
}

impl Radio {
    /// The next station on the dial; after the last one, off; after off, the first.
    pub fn next(&mut self) {
        self.tuned = match self.tuned {
            None => Some(0),
            Some(i) if i + 1 < STATIONS.len() => Some(i + 1),
            Some(_) => None,
        };
    }

    /// The station heard: the one tuned, only while in a car.
    pub fn playing(&self, in_car: bool) -> Option<usize> {
        self.tuned.filter(|_| in_car)
    }

    /// The name shown for the tuning.
    pub fn label(&self) -> &'static str {
        self.tuned.map_or("OFF", |i| STATIONS[i].name)
    }
}

/// A volume `volume` moved toward `target` by one frame of fading.
pub fn fade_toward(volume: f32, target: f32, dt: f32) -> f32 {
    let step = dt / FADE;
    if volume < target { (volume + step).min(target) } else { (volume - step).max(target) }
}

/// The synthesized station loops, one per entry of `STATIONS`.
#[derive(Resource)]
struct RadioTracks(Vec<Handle<AudioSource>>);

impl FromWorld for RadioTracks {
    fn from_world(world: &mut World) -> Self {
        let makers: Vec<fn() -> Vec<f32>> = vec![synth::neon_drift, synth::slow_steam, synth::blue_hour, synth::undertow];
        let loops = crate::util::par::par_map(makers, |make| synth::wav_bytes(&make()));
        let mut sources = world.resource_mut::<Assets<AudioSource>>();
        Self(loops.into_iter().map(|bytes| sources.add(AudioSource { bytes: bytes.into() })).collect())
    }
}

/// One station playing. A voice that is fading out never comes back: the
/// next time that station is wanted it starts again from the top.
#[derive(Component)]
struct RadioVoice {
    station: usize,
    volume: f32,
    leaving: bool,
}

pub struct RadioPlugin;

impl Plugin for RadioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Radio>()
            .init_resource::<RadioTracks>()
            .add_systems(Update, tune.in_set(GameSet::Input))
            .add_systems(Update, play.in_set(GameSet::Present));
    }
}

/// N: the next station.
fn tune(keys: Res<ButtonInput<KeyCode>>, mut radio: ResMut<Radio>, mut toast: ResMut<Toast>, player: Single<&Player>) {
    if !keys.just_pressed(KeyCode::KeyN) {
        return;
    }
    radio.next();
    let on_foot = if player.driving.is_none() && radio.tuned.is_some() { "  (plays in a car)" } else { "" };
    toast.show(format!("RADIO  {}{on_foot}", radio.label()));
}

fn play(
    mut commands: Commands,
    time: Res<Time>,
    radio: Res<Radio>,
    tracks: Res<RadioTracks>,
    player: Single<&Player>,
    mut voices: Query<(Entity, &mut RadioVoice, Option<&mut AudioSink>)>,
) {
    let wanted = radio.playing(player.driving.is_some());
    let mut heard = false;
    for (entity, mut voice, sink) in &mut voices {
        if voice.leaving || Some(voice.station) != wanted {
            voice.leaving = true;
        } else {
            heard = true;
        }
        let target = if voice.leaving { 0.0 } else { 1.0 };
        voice.volume = fade_toward(voice.volume, target, dt(&time));
        if voice.leaving && voice.volume <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(voice.volume * RADIO_VOLUME));
        }
    }
    if let (Some(station), false) = (wanted, heard) {
        commands.spawn((
            AudioPlayer::new(tracks.0[station].clone()),
            PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
            RadioVoice { station, volume: 0.0, leaving: false },
            Name::new(STATIONS[station].name),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n_cycles_through_every_station_then_off_then_back() {
        let mut radio = Radio::default();
        let mut seen = vec![radio.label()];
        for _ in 0..STATIONS.len() + 1 {
            radio.next();
            seen.push(radio.label());
        }
        assert_eq!(seen, ["NEON DRIFT 88.4", "SLOW STEAM 93.1", "BLUE HOUR 101.7", "RADIO UNDERTOW 87.9", "OFF", "NEON DRIFT 88.4"]);
    }

    #[test]
    fn the_radio_is_heard_only_in_a_car_and_keeps_its_station_on_foot() {
        let radio = Radio { tuned: Some(2) };
        assert_eq!(radio.playing(true), Some(2));
        assert_eq!(radio.playing(false), None);
        assert_eq!(Radio { tuned: None }.playing(true), None);
    }

    #[test]
    fn voices_fade_in_and_out_over_the_fade_time() {
        let mut v = 0.0;
        for _ in 0..10 {
            v = fade_toward(v, 1.0, FADE / 10.0);
        }
        assert!((v - 1.0).abs() < 1e-5);
        assert!(fade_toward(0.5, 1.0, FADE * 2.0) <= 1.0);
        assert_eq!(fade_toward(0.1, 0.0, FADE), 0.0);
        assert!(fade_toward(0.6, 0.0, FADE / 4.0) > 0.3);
    }

    #[test]
    fn every_station_has_its_own_name() {
        for (i, a) in STATIONS.iter().enumerate() {
            assert!(STATIONS[i + 1..].iter().all(|b| b.name != a.name));
        }
        assert!(STATIONS.iter().any(|s| s.name.contains("UNDERTOW")), "Teo's station");
    }
}
