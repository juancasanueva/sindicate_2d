//! Sound effects synthesized at startup and packed as 16-bit mono WAV.

use std::f32::consts::TAU;

use crate::util::rng::Rng;

pub const RATE: u32 = 22_050;

fn seconds(s: f32) -> usize {
    (s * RATE as f32) as usize
}

/// Packs samples in [-1, 1] as a 16-bit mono PCM WAV file.
pub fn wav_bytes(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
    }
    out
}

/// Short attack and release so one-shots never click.
fn envelope(i: usize, len: usize, attack: usize, release: usize) -> f32 {
    let a = (i as f32 / attack.max(1) as f32).min(1.0);
    let r = ((len - i) as f32 / release.max(1) as f32).min(1.0);
    a * r
}

/// A two-note car horn.
pub fn horn() -> Vec<f32> {
    let len = seconds(0.45);
    (0..len)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let tone = (TAU * 349.0 * t).sin() + (TAU * 440.0 * t).sin();
            (tone * 2.5).tanh() * 0.45 * envelope(i, len, seconds(0.01), seconds(0.04))
        })
        .collect()
}

/// A wailing siren, one seamless loop: the pitch sweep is scaled so the loop
/// holds a whole number of cycles.
pub fn siren() -> Vec<f32> {
    let len = seconds(2.4);
    let pitch = |i: usize| {
        let p = (i as f32 / len as f32 * 2.0).fract();
        let tri = 1.0 - (p * 2.0 - 1.0).abs();
        650.0 + 500.0 * tri
    };
    let cycles: f32 = (0..len).map(|i| pitch(i) / RATE as f32).sum();
    let scale = cycles.round() / cycles;
    let mut phase = 0.0f32;
    (0..len)
        .map(|i| {
            let s = (TAU * phase).sin();
            phase = (phase + pitch(i) * scale / RATE as f32).fract();
            (s * 1.8).tanh() * 0.35
        })
        .collect()
}

/// Helicopter rotor: a thump per blade pass over a low turbine whine, one
/// seamless loop (whole numbers of thumps and whine cycles).
pub fn rotor() -> Vec<f32> {
    const PASSES: usize = 22;
    let len = seconds(2.0);
    let period = len / PASSES;
    let len = period * PASSES;
    let mut rng = Rng::new(17);
    let mut low = 0.0f32;
    (0..len)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let p = (i % period) as f32 / period as f32;
            // Each thump rises fast and has died away by the next one.
            let env = (p * 12.0).min(1.0) * (1.0 - p).powi(4);
            low += (rng.range_f32(-1.0, 1.0) - low) * 0.12;
            let thump = (TAU * 55.0 * p * period as f32 / RATE as f32).sin() * 0.8 + low * 1.6;
            let whine = (TAU * (len as f32 / RATE as f32 * 410.0).round() / (len as f32 / RATE as f32) * t).sin() * 0.04;
            ((thump * env) * 1.6).tanh() * 0.6 + whine
        })
        .collect()
}

/// Steady rain hiss with droplet ticks; crossfaded so it loops without a seam.
pub fn rain() -> Vec<f32> {
    let (len, fade) = (seconds(4.0), seconds(0.5));
    let mut rng = Rng::new(9);
    let mut low = 0.0f32;
    let raw: Vec<f32> = (0..len + fade)
        .map(|_| {
            low += (rng.range_f32(-1.0, 1.0) - low) * 0.18;
            let tick = if rng.chance(0.0015) { rng.range_f32(-0.6, 0.6) } else { 0.0 };
            low * 0.5 + tick
        })
        .collect();
    (0..len)
        .map(|i| {
            if i < fade {
                let k = i as f32 / fade as f32;
                raw[i] * k + raw[len + i] * (1.0 - k)
            } else {
                raw[i]
            }
        })
        .collect()
}

/// A gunshot: a noise crack over a low thump.
pub fn gunshot() -> Vec<f32> {
    let len = seconds(0.4);
    let mut rng = Rng::new(3);
    (0..len)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let crack = rng.range_f32(-1.0, 1.0) * (-t * 30.0).exp();
            let thump = (TAU * 85.0 * t).sin() * (-t * 16.0).exp();
            ((crack + thump) * 2.0).tanh() * 0.8 * envelope(i, len, 8, seconds(0.02))
        })
        .collect()
}

/// A crunch of metal.
pub fn crash() -> Vec<f32> {
    let len = seconds(0.55);
    let mut rng = Rng::new(5);
    let mut low = 0.0f32;
    (0..len)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            low += (rng.range_f32(-1.0, 1.0) - low) * 0.3;
            let body = low * (-t * 8.0).exp();
            let clank = ((TAU * 1170.0 * t).sin() + (TAU * 1630.0 * t).sin()) * 0.2 * (-t * 12.0).exp();
            ((body + clank) * 2.2).tanh() * 0.7 * envelope(i, len, 20, seconds(0.03))
        })
        .collect()
}

/// A blast: a sharp crack into a long, low, rolling rumble.
pub fn explosion() -> Vec<f32> {
    let len = seconds(1.6);
    let mut rng = Rng::new(9);
    let (mut low, mut lower) = (0.0f32, 0.0f32);
    (0..len)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let noise = rng.range_f32(-1.0, 1.0);
            low += (noise - low) * 0.08;
            lower += (low - lower) * 0.05;
            let crack = noise * (-t * 40.0).exp();
            let rumble = lower * 9.0 * (-t * 2.2).exp();
            let boom = (TAU * 48.0 * t).sin() * (-t * 5.0).exp();
            ((crack + rumble + boom) * 1.8).tanh() * 0.9 * envelope(i, len, 10, seconds(0.2))
        })
        .collect()
}

/// A rocket launch: a hard pop, then a hissing whoosh that rises and fades.
pub fn launch() -> Vec<f32> {
    let len = seconds(0.7);
    let mut rng = Rng::new(11);
    let mut low = 0.0f32;
    (0..len)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let noise = rng.range_f32(-1.0, 1.0);
            // The filter opens as the rocket speeds away: the hiss gets brighter.
            low += (noise - low) * (0.08 + t * 0.6).min(0.6);
            let pop = (TAU * 70.0 * t).sin() * (-t * 30.0).exp();
            let hiss = low * 1.6 * (-t * 3.0).exp();
            ((pop + hiss) * 1.6).tanh() * 0.75 * envelope(i, len, 12, seconds(0.12))
        })
        .collect()
}

/// A heavy splash: a slap of white water, a roar that dulls as it falls
/// back, then a few gulping bubbles.
pub fn splash() -> Vec<f32> {
    let len = seconds(1.2);
    let mut rng = Rng::new(13);
    let mut low = 0.0f32;
    (0..len)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let noise = rng.range_f32(-1.0, 1.0);
            // The filter closes as the spray falls back.
            low += (noise - low) * (0.5 * (-t * 3.0).exp() + 0.04);
            let slap = noise * (-t * 25.0).exp();
            let roar = low * 1.4 * (-t * 3.2).exp();
            let gulp = (TAU * (180.0 + 90.0 * (t * 9.0).fract()) * t).sin() * 0.25 * ((t - 0.35).max(0.0) * 6.0).min(1.0) * (-t * 2.5).exp();
            ((slap + roar + gulp) * 1.5).tanh() * 0.8 * envelope(i, len, 10, seconds(0.15))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Radio music. Every station is a loop of whole bars, mixed on a circle: a
// note or drum hit that rings past the end comes back in at the start, and
// whole-mix filters run around the loop twice so their state matches at the
// seam. So each loop repeats without a click or a gap.

/// Tempo and length of a radio loop (4/4 time).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tune {
    pub bpm: f32,
    pub bars: usize,
}

impl Tune {
    /// Samples per beat, whole so every bar has the same length.
    pub fn beat(self) -> usize {
        (RATE as f32 * 60.0 / self.bpm).round() as usize
    }

    /// Samples in the whole loop.
    pub fn samples(self) -> usize {
        self.beat() * 4 * self.bars
    }

    /// Sample where `beats` (from the start of the loop) falls.
    fn at(self, beats: f32) -> usize {
        (beats * self.beat() as f32).round() as usize
    }

    /// Seconds in `beats`.
    fn secs(self, beats: f32) -> f32 {
        beats * self.beat() as f32 / RATE as f32
    }
}

/// Synthwave: four on the floor, a pulsing octave bass, a plucked arpeggio over pads.
pub const NEON_DRIFT: Tune = Tune { bpm: 108.0, bars: 8 };
/// Lo-fi: a lazy swung beat under electric piano sevenths and vinyl crackle.
pub const SLOW_STEAM: Tune = Tune { bpm: 76.0, bars: 4 };
/// Noir jazz: a walking bass, ride and brushes, minor comping and a vibraphone line.
pub const BLUE_HOUR: Tune = Tune { bpm: 88.0, bars: 4 };
/// Teo's pirate station: a half-time dub break, gritty sub bass, echoing offbeat
/// stabs, a call-sign beep and static, band-limited like a weak signal.
pub const UNDERTOW: Tune = Tune { bpm: 140.0, bars: 8 };

/// A loop being mixed: whatever runs past the end comes back in at the start.
struct Mix(Vec<f32>);

impl Mix {
    fn new(tune: Tune) -> Self {
        Self(vec![0.0; tune.samples()])
    }

    fn add(&mut self, start: usize, gain: f32, sound: &[f32]) {
        let n = self.0.len();
        for (i, s) in sound.iter().enumerate() {
            self.0[(start + i) % n] += s * gain;
        }
    }

    /// A one-pole low-pass over the whole loop (`k` in 0..1, higher is brighter).
    /// The first lap only settles the filter, so the seam matches.
    fn low_pass(&mut self, k: f32) {
        let mut y = 0.0f32;
        for lap in 0..2 {
            for s in self.0.iter_mut() {
                y += (*s - y) * k;
                if lap == 1 {
                    *s = y;
                }
            }
        }
    }

    /// Removes what the low-pass with `k` would keep (a gentle high-pass).
    fn high_pass(&mut self, k: f32) {
        let dry = self.0.clone();
        self.low_pass(k);
        for (s, d) in self.0.iter_mut().zip(dry) {
            *s = d - *s;
        }
    }

    /// Scaled so the loudest sample sits at `peak`: never clips.
    fn master(self, peak: f32) -> Vec<f32> {
        let loudest = self.0.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-6);
        self.0.into_iter().map(|s| s * peak / loudest).collect()
    }
}

/// Frequency of a MIDI note number (69 = A4 = 440 Hz).
fn midi(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

/// A held note: attack, hold for `secs`, then release.
fn note_env(t: f32, secs: f32, attack: f32, release: f32) -> f32 {
    let a = (t / attack).min(1.0);
    let r = if t > secs { (1.0 - (t - secs) / release).max(0.0) } else { 1.0 };
    a * r
}

/// Renders `secs` of sound, `f` called with the time since the start.
fn render(secs: f32, mut f: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..seconds(secs)).map(|i| f(i as f32 / RATE as f32)).collect()
}

/// A band-limited sawtooth: at most `partials` harmonics, none above 8 kHz.
fn saw(freq: f32, t: f32, partials: usize) -> f32 {
    let mut s = 0.0;
    let mut k = 1;
    while k <= partials && freq * k as f32 <= 8000.0 {
        s += (TAU * freq * k as f32 * t).sin() / k as f32;
        k += 1;
    }
    s * 0.6
}

fn kick() -> Vec<f32> {
    let mut phase = 0.0f32;
    render(0.42, |t| {
        let pitch = 44.0 + 110.0 * (-t * 30.0).exp();
        phase += pitch / RATE as f32;
        ((TAU * phase).sin() * 1.4).tanh() * (-t * 7.0).exp() * (t * 900.0).min(1.0) * note_env(t, 0.36, 1.0, 0.06)
    })
}

/// A snare: a noise crack (its tail set by `decay`) over a short body tone.
fn snare(rng: &mut Rng, decay: f32) -> Vec<f32> {
    let mut low = 0.0f32;
    render(0.5, |t| {
        let n = rng.range_f32(-1.0, 1.0);
        low += (n - low) * 0.3;
        let hiss = (n - low) * (-t * decay).exp();
        let body = (TAU * 185.0 * t).sin() * (-t * 28.0).exp();
        (hiss * 0.9 + body * 0.5) * (t * 1500.0).min(1.0) * note_env(t, 0.44, 1.0, 0.06)
    })
}

/// A hi-hat: bright noise, `decay` sets closed (high) or open (low).
fn hat(rng: &mut Rng, decay: f32) -> Vec<f32> {
    let mut low = 0.0f32;
    render(0.3, |t| {
        let n = rng.range_f32(-1.0, 1.0);
        low += (n - low) * 0.55;
        (n - low) * (-t * decay).exp() * (t * 2000.0).min(1.0) * note_env(t, 0.26, 1.0, 0.04)
    })
}

/// A brush swept across a snare: a soft, dark swish.
fn brush(rng: &mut Rng) -> Vec<f32> {
    let (mut low, mut lower) = (0.0f32, 0.0f32);
    render(0.4, |t| {
        let n = rng.range_f32(-1.0, 1.0);
        low += (n - low) * 0.45;
        lower += (low - lower) * 0.2;
        (low - lower) * (t / 0.03).min(1.0) * (-t * 7.0).exp() * note_env(t, 0.34, 1.0, 0.06)
    })
}

/// A ride cymbal: clangy partials that are not harmonics, over a noise wash.
fn ride(rng: &mut Rng) -> Vec<f32> {
    let mut low = 0.0f32;
    render(0.9, |t| {
        let n = rng.range_f32(-1.0, 1.0);
        low += (n - low) * 0.5;
        let bell: f32 = [3140.0, 4410.0, 5230.0, 6870.0].iter().map(|f| (TAU * f * t).sin()).sum::<f32>() * 0.25;
        (bell * (-t * 4.0).exp() + (n - low) * 0.5 * (-t * 14.0).exp()) * (t * 2000.0).min(1.0) * note_env(t, 0.8, 1.0, 0.1)
    })
}

/// A plucked synth note whose tone darkens as it fades.
fn pluck(freq: f32, secs: f32) -> Vec<f32> {
    let mut low = 0.0f32;
    render(secs + 0.06, |t| {
        let k = (0.06 + 0.7 * (-t * 9.0).exp()).min(0.9);
        low += (saw(freq, t, 12) - low) * k;
        low * (-t * 3.0).exp() * note_env(t, secs, 0.003, 0.06)
    })
}

/// A slow, detuned chord of saws.
fn pad(chord: &[f32], secs: f32) -> Vec<f32> {
    let freqs: Vec<f32> = chord.iter().map(|&n| midi(n)).collect();
    render(secs + 0.5, |t| {
        let s: f32 = freqs.iter().map(|&f| saw(f * 0.997, t, 6) + saw(f * 1.004, t, 6)).sum();
        s / freqs.len() as f32 * note_env(t, secs, 0.35, 0.5)
    })
}

/// An electric piano note: a bell-like strike that mellows, with tremolo;
/// `decay` sets how fast it dies away.
fn epiano(freq: f32, secs: f32, decay: f32) -> Vec<f32> {
    render(secs + 0.3, |t| {
        let w = TAU * freq * t;
        let tone = w.sin() + 0.35 * (2.0 * w).sin() * (-t * 4.0).exp() + 0.12 * (7.0 * w).sin() * (-t * 18.0).exp();
        tone * (-t * decay).exp() * (1.0 + 0.12 * (TAU * 4.2 * t).sin()) * note_env(t, secs, 0.004, 0.3)
    })
}

/// A held bass note; `grit` drives it into saturation.
fn bass(freq: f32, secs: f32, grit: f32) -> Vec<f32> {
    render(secs + 0.05, |t| {
        let w = TAU * freq * t;
        let raw = w.sin() + 0.3 * (2.0 * w).sin();
        (raw * (1.0 + grit * 4.0)).tanh() / (1.0 + grit * 0.5) * note_env(t, secs, 0.006, 0.05)
    })
}

/// A plucked upright bass note.
fn upright(freq: f32) -> Vec<f32> {
    render(0.9, |t| {
        let w = TAU * freq * t;
        let tone = w.sin() + 0.45 * (2.0 * w).sin() * (-t * 6.0).exp() + 0.2 * (3.0 * w).sin() * (-t * 9.0).exp();
        tone * (-t * 3.2).exp() * (t * 300.0).min(1.0) * note_env(t, 0.8, 1.0, 0.1)
    })
}

/// A vibraphone note with its motor tremolo.
fn vibes(freq: f32) -> Vec<f32> {
    render(1.6, |t| {
        let w = TAU * freq * t;
        (w.sin() + 0.25 * (4.0 * w).sin() * (-t * 6.0).exp()) * (-t * 1.8).exp() * (1.0 + 0.25 * (TAU * 5.5 * t).sin()) * note_env(t, 1.4, 0.003, 0.2)
    })
}

/// A short, hollow chord stab (odd harmonics).
fn stab(chord: &[f32], secs: f32) -> Vec<f32> {
    let freqs: Vec<f32> = chord.iter().map(|&n| midi(n)).collect();
    render(secs + 0.05, |t| {
        let s: f32 = freqs.iter().map(|&f| (TAU * f * t).sin() + (TAU * 3.0 * f * t).sin() / 3.0 + (TAU * 5.0 * f * t).sin() / 5.0).sum();
        s / freqs.len() as f32 * (-t * 9.0).exp() * note_env(t, secs, 0.003, 0.05)
    })
}

/// A clean sine beep.
fn beep(freq: f32, secs: f32) -> Vec<f32> {
    render(secs + 0.01, |t| (TAU * freq * t).sin() * note_env(t, secs, 0.004, 0.01))
}

/// A loop-long bed of filtered noise whose level swells `swells` times per
/// loop, with sparse crackle pops (`pops` per second).
fn noise_bed(tune: Tune, rng: &mut Rng, k: f32, swells: f32, pops: f32) -> Vec<f32> {
    let len = tune.samples();
    let mut low = 0.0f32;
    let mut pop = 0.0f32;
    (0..len)
        .map(|i| {
            low += (rng.range_f32(-1.0, 1.0) - low) * k;
            if rng.chance(pops / RATE as f32) {
                pop = rng.range_f32(-1.0, 1.0);
            }
            pop *= 0.7;
            let swell = 1.0 + 0.5 * (TAU * swells * i as f32 / len as f32).sin();
            low * swell + pop
        })
        .collect()
}

pub fn neon_drift() -> Vec<f32> {
    let tune = NEON_DRIFT;
    let mut rng = Rng::new(41);
    let mut mix = Mix::new(tune);
    // Am, F, C, G.
    let chords = [[57.0, 60.0, 64.0], [53.0, 57.0, 60.0], [55.0, 60.0, 64.0], [55.0, 59.0, 62.0]];
    let roots = [33.0, 29.0, 36.0, 31.0];
    let pads: Vec<Vec<f32>> = chords.iter().map(|c| pad(c, tune.secs(4.0) - 0.3)).collect();
    let (kick, snare, hat) = (kick(), snare(&mut rng, 7.0), hat(&mut rng, 70.0));
    // Arpeggio steps: chord tone index, octave up from the third step on.
    const ARP: [usize; 8] = [0, 1, 2, 3, 4, 3, 2, 1];
    for bar in 0..tune.bars {
        let b = (bar * 4) as f32;
        let (chord, root) = (chords[bar % 4], roots[bar % 4]);
        mix.add(tune.at(b), 0.32, &pads[bar % 4]);
        for beat in 0..4 {
            mix.add(tune.at(b + beat as f32), 0.9, &kick);
        }
        for beat in [1.0, 3.0] {
            mix.add(tune.at(b + beat), 0.5, &snare);
        }
        for e in 0..8 {
            let off = e % 2 == 1;
            mix.add(tune.at(b + e as f32 * 0.5), if off { 0.22 } else { 0.1 }, &hat);
            let note = root + 12.0 + if off { 12.0 } else { 0.0 };
            mix.add(tune.at(b + e as f32 * 0.5), 0.42, &bass(midi(note), tune.secs(0.4), 0.3));
        }
        for s in 0..16 {
            let step = ARP[s % 8];
            let note = chord[step % 3] + 12.0 * (1 + step / 3) as f32;
            mix.add(tune.at(b + s as f32 * 0.25), 0.16, &pluck(midi(note), tune.secs(0.22)));
        }
    }
    mix.master(0.85)
}

pub fn slow_steam() -> Vec<f32> {
    let tune = SLOW_STEAM;
    let mut rng = Rng::new(43);
    let mut mix = Mix::new(tune);
    // Dm9, G13, Cmaj9, A7(b13).
    let chords: [&[f32]; 4] = [&[53.0, 57.0, 60.0, 64.0], &[53.0, 59.0, 64.0], &[52.0, 55.0, 59.0, 62.0], &[55.0, 61.0, 65.0]];
    let roots = [38.0, 43.0, 36.0, 45.0];
    let (kick, snare, hat) = (kick(), snare(&mut rng, 16.0), hat(&mut rng, 55.0));
    let crackle = noise_bed(tune, &mut rng, 0.08, 2.0, 9.0);
    mix.add(0, 0.08, &crackle);
    for bar in 0..tune.bars {
        let b = (bar * 4) as f32;
        for &n in chords[bar % 4] {
            mix.add(tune.at(b), 0.2, &epiano(midi(n), tune.secs(2.5), 0.9));
            mix.add(tune.at(b + 2.75), 0.11, &epiano(midi(n), tune.secs(1.0), 1.6));
        }
        let root = roots[bar % 4];
        mix.add(tune.at(b), 0.5, &bass(midi(root), tune.secs(1.5), 0.0));
        mix.add(tune.at(b + 2.5), 0.45, &bass(midi(root), tune.secs(0.9), 0.0));
        mix.add(tune.at(b + 3.5), 0.4, &bass(midi(root + 7.0), tune.secs(0.4), 0.0));
        for beat in [0.0, 1.75, 2.5] {
            mix.add(tune.at(b + beat), 0.85, &kick);
        }
        for beat in [1.0, 3.0] {
            mix.add(tune.at(b + beat), 0.42, &snare);
        }
        // Swung eighths: the off-beat ones land late.
        for e in 0..8 {
            let swing = if e % 2 == 1 { 0.16 } else { 0.0 };
            mix.add(tune.at(b + e as f32 * 0.5 + swing), if e % 2 == 1 { 0.12 } else { 0.18 }, &hat);
        }
    }
    mix.low_pass(0.55);
    mix.master(0.8)
}

pub fn blue_hour() -> Vec<f32> {
    let tune = BLUE_HOUR;
    let mut rng = Rng::new(47);
    let mut mix = Mix::new(tune);
    // Dm7b5, G7(b9), Cm9, Ab13: a minor two-five-one and a turnaround.
    let chords: [&[f32]; 4] = [&[53.0, 56.0, 60.0], &[53.0, 56.0, 59.0], &[51.0, 55.0, 58.0, 62.0], &[54.0, 58.0, 60.0, 65.0]];
    let walk: [[f32; 4]; 4] = [[38.0, 41.0, 44.0, 48.0], [43.0, 47.0, 50.0, 47.0], [36.0, 39.0, 43.0, 46.0], [44.0, 48.0, 46.0, 39.0]];
    let motif: [&[(f32, f32)]; 4] = [
        &[(0.67, 72.0), (1.33, 68.0), (2.0, 65.0)],
        &[(0.67, 71.0), (2.67, 68.0)],
        &[(0.0, 70.0), (0.67, 67.0), (1.33, 63.0), (2.67, 62.0)],
        &[(1.0, 72.0), (2.0, 70.0), (3.33, 65.0)],
    ];
    let ride = ride(&mut rng);
    let brushes = [brush(&mut rng), brush(&mut rng)];
    for bar in 0..tune.bars {
        let b = (bar * 4) as f32;
        for (beat, &note) in walk[bar % 4].iter().enumerate() {
            mix.add(tune.at(b + beat as f32), 0.7, &upright(midi(note)));
        }
        // Ride: ding, ding-a ding, ding-a (swung triplets).
        for (beat, gain) in [(0.0, 0.16), (1.0, 0.2), (1.67, 0.11), (2.0, 0.16), (3.0, 0.2), (3.67, 0.11)] {
            mix.add(tune.at(b + beat), gain, &ride);
        }
        for beat in 0..4 {
            mix.add(tune.at(b + beat as f32), if beat % 2 == 1 { 0.5 } else { 0.25 }, &brushes[beat % 2]);
        }
        // Comping: on the one, and pushed onto the swung "and" of two.
        for &n in chords[bar % 4] {
            mix.add(tune.at(b), 0.13, &epiano(midi(n), tune.secs(0.6), 2.5));
            mix.add(tune.at(b + 1.67), 0.16, &epiano(midi(n), tune.secs(0.8), 2.0));
        }
        for &(beat, note) in motif[bar % 4] {
            mix.add(tune.at(b + beat), 0.22, &vibes(midi(note)));
        }
    }
    mix.master(0.8)
}

pub fn undertow() -> Vec<f32> {
    let tune = UNDERTOW;
    let mut rng = Rng::new(53);
    let mut mix = Mix::new(tune);
    // Em, Em, C, D: two bars each, on a half-time feel (steps are eighths).
    let roots = [40.0, 40.0, 36.0, 38.0];
    let chords = [[52.0, 55.0, 59.0], [52.0, 55.0, 59.0], [52.0, 55.0, 60.0], [54.0, 57.0, 62.0]];
    let (kick, snare, ghost, hat, open) = (kick(), snare(&mut rng, 11.0), snare(&mut rng, 30.0), hat(&mut rng, 80.0), hat(&mut rng, 14.0));
    let bed = noise_bed(tune, &mut rng, 0.6, 3.0, 4.0);
    mix.add(0, 0.07, &bed);
    let step = |bar: usize, s: f32| bar as f32 * 4.0 + s * 0.5;
    for bar in 0..tune.bars {
        let (root, chord) = (roots[(bar / 2) % 4], chords[(bar / 2) % 4]);
        let kicks: &[f32] = if bar % 2 == 0 { &[0.0, 5.0] } else { &[0.0, 3.0, 5.0] };
        for &s in kicks {
            mix.add(tune.at(step(bar, s)), 1.0, &kick);
        }
        mix.add(tune.at(step(bar, 4.0)), 0.6, &snare);
        mix.add(tune.at(step(bar, 7.5)), 0.18, &ghost);
        for s in 0..8 {
            mix.add(tune.at(step(bar, s as f32)), if s == 7 { 0.16 } else { 0.1 }, if s == 7 { &open } else { &hat });
        }
        for (s, len, octave) in [(0.0, 2.6, 0.0), (3.0, 0.8, 12.0), (5.0, 1.8, 0.0)] {
            mix.add(tune.at(step(bar, s)), 0.6, &bass(midi(root + octave - 12.0), tune.secs(len * 0.5), 0.8));
        }
        // Offbeat stabs with a dotted-eighth echo dying away.
        let hit = stab(&chord, tune.secs(0.3));
        for s in [2.0, 6.0] {
            for echo in 0..4 {
                mix.add(tune.at(step(bar, s + echo as f32 * 1.5)), 0.3 * 0.45f32.powi(echo), &hit);
            }
        }
    }
    // The call sign: three quick beeps at the top of the loop.
    for i in 0..3 {
        mix.add(tune.at(i as f32 * 0.25), 0.18, &beep(1250.0, 0.06));
    }
    // A weak signal: thin lows, dull highs.
    mix.high_pass(0.02);
    mix.low_pass(0.6);
    mix.master(0.85)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_describes_the_samples() {
        let bytes = wav_bytes(&[0.0, 1.0, -1.0]);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), RATE);
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 6);
        assert_eq!(bytes.len(), 44 + 6);
        assert_eq!(i16::from_le_bytes([bytes[46], bytes[47]]), i16::MAX);
    }

    #[test]
    fn every_sound_stays_in_range_and_is_audible() {
        for (name, s) in [("horn", horn()), ("siren", siren()), ("rain", rain()), ("rotor", rotor()), ("gunshot", gunshot()), ("crash", crash()), ("explosion", explosion()), ("launch", launch()), ("splash", splash())] {
            assert!(!s.is_empty(), "{name}");
            assert!(s.iter().all(|x| x.abs() <= 1.0), "{name} clips");
            assert!(s.iter().any(|x| x.abs() > 0.1), "{name} is silent");
        }
    }

    #[test]
    fn one_shots_start_and_end_quietly() {
        for s in [horn(), gunshot(), crash(), explosion(), launch(), splash()] {
            assert!(s[0].abs() < 0.05 && s[s.len() - 1].abs() < 0.05);
        }
    }

    #[test]
    fn loops_have_no_seam() {
        for s in [siren(), rain(), rotor()] {
            let max_step = s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
            let seam = (s[0] - s[s.len() - 1]).abs();
            assert!(seam <= max_step * 1.5, "seam {seam} vs step {max_step}");
        }
    }

    fn stations() -> Vec<(&'static str, Tune, Vec<f32>)> {
        vec![
            ("neon drift", NEON_DRIFT, neon_drift()),
            ("slow steam", SLOW_STEAM, slow_steam()),
            ("blue hour", BLUE_HOUR, blue_hour()),
            ("undertow", UNDERTOW, undertow()),
        ]
    }

    #[test]
    fn mixing_wraps_a_tail_past_the_end_to_the_start() {
        let tune = Tune { bpm: 60.0 * RATE as f32 / 4.0, bars: 1 }; // 4 samples a beat, 16 a loop
        let mut mix = Mix::new(tune);
        mix.add(14, 1.0, &[1.0, 2.0, 3.0, 4.0]);
        assert_eq!(mix.0.len(), 16);
        assert_eq!(&mix.0[..2], &[3.0, 4.0]);
        assert_eq!(&mix.0[14..], &[1.0, 2.0]);
    }

    #[test]
    fn radio_loops_are_whole_bars_of_8_to_20_seconds_and_stay_in_range() {
        for (name, tune, s) in stations() {
            assert_eq!(s.len(), tune.samples(), "{name}");
            assert_eq!(s.len() % (tune.beat() * 4), 0, "{name}: whole bars");
            let secs = s.len() as f32 / RATE as f32;
            assert!((8.0..=20.0).contains(&secs), "{name}: {secs} s");
            let peak = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak <= 0.9 && peak > 0.5, "{name}: peak {peak}");
            let rms = (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt();
            assert!(rms > 0.05, "{name}: too quiet, rms {rms}");
        }
    }

    #[test]
    fn radio_loops_have_no_seam() {
        for (name, _, s) in stations() {
            let steps: Vec<f32> = s.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
            let mut sorted = steps.clone();
            sorted.sort_by(f32::total_cmp);
            // The jump from the last sample back to the first is an ordinary step.
            let typical = sorted[sorted.len() * 999 / 1000];
            let seam = (s[0] - s[s.len() - 1]).abs();
            assert!(seam <= typical, "{name}: seam {seam} vs 99.9th percentile step {typical}");
        }
    }

    #[test]
    fn stations_sound_different() {
        let all = stations();
        for (i, (a_name, a_tune, a)) in all.iter().enumerate() {
            for (b_name, b_tune, b) in &all[i + 1..] {
                assert_ne!(a_tune.bpm, b_tune.bpm, "{a_name} / {b_name}: same tempo");
                let n = a.len().min(b.len());
                let dot: f32 = a[..n].iter().zip(&b[..n]).map(|(x, y)| x * y).sum();
                let norm = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>().sqrt();
                let corr = dot / (norm(&a[..n]) * norm(&b[..n]));
                assert!(corr.abs() < 0.2, "{a_name} / {b_name}: correlation {corr}");
            }
        }
    }
}
