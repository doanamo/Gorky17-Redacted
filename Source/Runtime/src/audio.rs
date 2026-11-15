//! Sound output: one mixer, played through `cpal` (Core Audio) on its own audio thread.
//!
//! Sounds come in the mixer's format (ffmpeg.rs, MIX_RATE: 44.1 kHz, stereo, 16-bit). A voice is
//! one sound playing, with its volume for each side and how many times it plays. The audio
//! thread asks for samples at the device's own rate (usually 48 kHz) and channel count; the mixer
//! steps through each sound at 44.1/device-rate per sample (nearest sample) and adds the voices.
//!
//! **Deterministic runs open no device:** the voices are kept but nothing plays them (unless
//! --save-sound records them, following the virtual clock), and
//! miles.rs follows a sound's progress by the clock alone (in every mode), so what the game sees
//! never depends on the audio thread.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};

struct Voice {
    /// The game's handle for the sound playing (miles.rs).
    id: u32,
    samples: Arc<Vec<i16>>,
    /// Position in sample frames (left and right), fractional.
    at: f64,
    /// Plays left, 0 = for ever.
    plays: u32,
    left: f32,
    right: f32,
}

#[derive(Default)]
struct Mixer {
    voices: Vec<Voice>,
}

impl Mixer {
    /// Adds the voices into `out` (`channels` per frame, the first two used), `step` sound
    /// frames per output frame.
    fn mix(&mut self, out: &mut [f32], channels: usize, step: f64) {
        out.fill(0.0);
        self.voices.retain_mut(|v| {
            let frames = v.samples.len() / 2;
            for frame in out.chunks_mut(channels) {
                let mut i = v.at as usize;
                if i >= frames {
                    if v.plays == 1 || frames == 0 {
                        return false;
                    }
                    if v.plays > 1 {
                        v.plays -= 1;
                    }
                    v.at -= frames as f64;
                    i = v.at as usize;
                }
                let (l, r) = (v.samples[2 * i] as f32 / 32768.0, v.samples[2 * i + 1] as f32 / 32768.0);
                frame[0] += l * v.left;
                if channels > 1 {
                    frame[1] += r * v.right;
                } else {
                    frame[0] += r * v.right;
                }
                v.at += step;
            }
            true
        });
        for s in out.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
    }
}

pub struct Audio {
    mixer: Arc<Mutex<Mixer>>,
    /// The device's stream; None in deterministic runs or without a device.
    stream: Option<cpal::Stream>,
    /// --save-sound: what was mixed (44.1 kHz stereo) and up to when (clock time).
    recording: Option<(Vec<i16>, std::time::Duration)>,
}

impl Audio {
    /// The mixer, with the Mac's default output device when `device` is true; recording from
    /// clock time `record_from` on when given (--save-sound).
    pub fn new(device: bool, record_from: Option<std::time::Duration>) -> Audio {
        let mixer = Arc::new(Mutex::new(Mixer::default()));
        let stream = if device {
            match open(mixer.clone()) {
                Ok((stream, line)) => {
                    eprintln!("gorky17: sound: {line}");
                    Some(stream)
                }
                Err(e) => {
                    eprintln!("gorky17: sound: no output device ({e}); the game's sounds are silent");
                    None
                }
            }
        } else {
            None
        };
        Audio { mixer, stream, recording: record_from.map(|t| (Vec::new(), t)) }
    }

    /// --save-sound: mixes everything playing up to clock time `now` into the recording, at the
    /// mixer's own rate (called at every flipped frame, ddraw.rs).
    pub fn record_until(&mut self, now: std::time::Duration) {
        let Some((samples, upto)) = self.recording.as_mut() else { return };
        let rate = crate::ffmpeg::MIX_RATE as u128;
        let frames = (now.as_nanos() * rate / 1_000_000_000).saturating_sub(upto.as_nanos() * rate / 1_000_000_000) as usize;
        if frames == 0 {
            return;
        }
        let mut out = vec![0.0f32; 2 * frames];
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).mix(&mut out, 2, 1.0);
        samples.extend(out.iter().map(|&x| (x * 32767.0) as i16));
        *upto = now;
    }

    /// --save-sound: writes the recording as a WAV file (44.1 kHz, 16-bit, stereo).
    pub fn save_recording(&self, path: &std::path::Path) -> std::io::Result<usize> {
        let Some((samples, _)) = &self.recording else { return Ok(0) };
        let data = (samples.len() * 2) as u32;
        let mut wav = Vec::with_capacity(44 + data as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        let rate = crate::ffmpeg::MIX_RATE;
        for v in [16u32, 1 | 2 << 16, rate, rate * 4, 4 | 16 << 16] {
            wav.extend_from_slice(&v.to_le_bytes()); // size; PCM, 2 channels; rates; block 4, 16 bits
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data.to_le_bytes());
        for s in samples {
            wav.extend_from_slice(&s.to_le_bytes());
        }
        std::fs::write(path, wav)?;
        Ok(samples.len() / 2)
    }

    pub fn has_device(&self) -> bool {
        self.stream.is_some()
    }

    fn voices(&self) -> std::sync::MutexGuard<'_, Mixer> {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner())
    }

    // Each change first records what played up to `now` (--save-sound), so it lands at the
    // right moment of the recording even where no frame was flipped (videos).

    /// Starts sound `id` from its beginning (stopping it first if it plays), `plays` times
    /// (0 = for ever), at the given volumes (0.0-1.0 each side).
    pub fn play(&mut self, now: std::time::Duration, id: u32, samples: Arc<Vec<i16>>, plays: u32, left: f32, right: f32) {
        self.record_until(now);
        let mut m = self.voices();
        m.voices.retain(|v| v.id != id);
        m.voices.push(Voice { id, samples, at: 0.0, plays, left, right });
    }

    pub fn set_volume(&mut self, now: std::time::Duration, id: u32, left: f32, right: f32) {
        self.record_until(now);
        for v in self.voices().voices.iter_mut().filter(|v| v.id == id) {
            v.left = left;
            v.right = right;
        }
    }

    pub fn stop(&mut self, now: std::time::Duration, id: u32) {
        self.record_until(now);
        self.voices().voices.retain(|v| v.id != id);
    }

    pub fn stop_all(&mut self, now: std::time::Duration) {
        self.record_until(now);
        self.voices().voices.clear();
    }
}

/// Opens the default output device and starts its stream (32-bit float samples, its own rate
/// and channels). Returns the stream and a line describing it.
fn open(mixer: Arc<Mutex<Mixer>>) -> Result<(cpal::Stream, String), String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("none found")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?.config();
    let (channels, rate) = (config.channels as usize, config.sample_rate);
    let step = crate::ffmpeg::MIX_RATE as f64 / rate as f64;
    let stream = device
        .build_output_stream::<f32, _, _>(
            config,
            move |out: &mut [f32], _| mixer.lock().unwrap_or_else(|e| e.into_inner()).mix(out, channels, step),
            |e| eprintln!("gorky17: sound: output error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, format!("output {rate} Hz, {channels} channels (mixing at {} Hz)", crate::ffmpeg::MIX_RATE)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixing() {
        // Two frames of a sound, played twice at 44.1 kHz into a 44.1 kHz stereo device: the
        // samples appear twice, at their volumes; then the voice is gone.
        let mut m = Mixer::default();
        let s = Arc::new(vec![16384i16, -16384, 8192, 0]);
        m.voices.push(Voice { id: 1, samples: s.clone(), at: 0.0, plays: 2, left: 1.0, right: 0.5 });
        let mut out = [9.0f32; 10];
        m.mix(&mut out, 2, 1.0);
        assert_eq!(out[..8], [0.5, -0.25, 0.25, 0.0, 0.5, -0.25, 0.25, 0.0]);
        assert!(m.voices.is_empty());
        // For ever (0): still there after many rounds.
        m.voices.push(Voice { id: 2, samples: s, at: 0.0, plays: 0, left: 1.0, right: 1.0 });
        let mut big = [0.0f32; 1000];
        m.mix(&mut big, 2, 1.0);
        assert_eq!(m.voices.len(), 1);
    }
}
