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
}
