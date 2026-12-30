//! Sound output: one mixer, played through `cpal` (Core Audio) on its own audio thread.
//!
//! Sounds come in the mixer's format (ffmpeg.rs, MIX_RATE: 44.1 kHz, stereo, 16-bit). A voice is
//! one sound playing, with its volume for each side and how many times it plays. The mixer adds
//! the voices at 44.1 kHz; the audio thread asks for samples at the device's own rate (usually
//! 48 kHz) and channel count, so it mixes short pieces (CHUNK frames) and converts them with
//! libswresample (`ffmpeg::OutputResampler`, a band-limited filter); taking the nearest earlier
//! sample instead adds distortion only 32 dB below the music.
//!
//! **Deterministic runs open no device:** the voices are kept but nothing plays them (unless
//! --save-sound records them, following the virtual clock), and
//! miles.rs follows a sound's progress by the clock alone (in every mode), so what the game sees
//! never depends on the audio thread.
//!
//! **Music on and off** (Cmd+M, window.rs): the voices of the game's music (miles.rs marks them)
//! fade out over MUSIC_FADE and stay silent, while the game goes on playing them as before, so
//! they fade back in where the music has got to. Nothing the game sees changes.
//!
//! **Paused with the game** (the setting `pause-sound`): while the game waits in `WaitMessage`
//! (its window hidden, user32.rs) the mixer keeps every voice where the game stopped: it notes
//! each voice's place, fades out over PAUSE_FADE, puts the voices back at the noted places and
//! stays silent; once the game goes on, they fade back in from there. miles.rs moves its sounds'
//! start times on by the pause, so speech ends when the dialogue's timer, which counts the game's
//! ticks, says it does. With the setting `background-sound` the music plays on through the pause
//! and only the other voices are kept.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
struct Voice {
    /// The game's handle for the sound playing (miles.rs).
    id: u32,
    samples: Arc<Vec<i16>>,
    /// Position in sample frames (left and right).
    at: usize,
    /// Plays left, 0 = for ever.
    plays: u32,
    left: f32,
    right: f32,
    /// Stopped: its fade-out; None while it plays.
    fading: Option<FadeOut>,
    /// Frames left of its fade-in (MUSIC_RISE long), when it goes on from its middle.
    rising: usize,
    /// One of the game's music tracks (Cmd+M silences those).
    music: bool,
}

/// A stopped voice's fade-out: frames left and its length (FADE, or MUSIC_STOP for music).
#[derive(Clone)]
struct FadeOut {
    left: usize,
    length: usize,
}

/// A stopped sound fades out over this many frames (10 ms) instead of ending mid-wave, which
/// clicked (the game halts its click `keyaccept.wav` as soon as a save starts loading).
const FADE: usize = 441;
/// Frames (0.15 s) a stopped music track takes to fade out with the setting `resume-music`: it
/// ends almost at once, but not as a cut.
const MUSIC_STOP: usize = 6_615;
/// Frames (0.75 s) music that goes on where it stopped takes to fade in (resume_music.rs).
const MUSIC_RISE: usize = 33_075;

/// A stopped music track fades out over MUSIC_STOP instead of FADE (the setting `resume-music`, main.rs).
pub static SOFT_MUSIC_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The volume `done` of the way (0-1) through music's fade-in: it starts and ends gently.
fn rise_gain(done: f32) -> f32 {
    done * done * (3.0 - 2.0 * done)
}

/// The id of voices fading out: no longer the game's sound (it may start the same handle again).
const FADED: u32 = u32::MAX;

/// Frames (0.1 s) the sound takes to fade out when the game pauses and back in when it goes on.
const PAUSE_FADE: usize = 4410;

/// The mixer pauses with the game (the setting `pause-sound`, main.rs).
pub static PAUSE_SOUND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Seconds the music takes to fade out or back in at Cmd+M.
const MUSIC_FADE: f32 = 0.25;

/// The player has turned the music off (Cmd+M); the mixer fades it towards this.
static MUSIC_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Cmd+M turns the music off and on (the setting `music-toggle`, main.rs); off, the key goes to the game.
pub static MUSIC_TOGGLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Cmd+M: turns the music off, or on again; returns whether it is now off.
pub fn toggle_music() -> bool {
    !MUSIC_OFF.fetch_xor(true, std::sync::atomic::Ordering::Relaxed)
}

/// The mixer while the game is paused.
struct Pause {
    /// The voices as they were when the game paused; they play on from there afterwards.
    noted: Vec<Voice>,
    /// Frames left of the fade-out; 0: silent, the voices back where they were noted (`noted`
    /// is then empty).
    fading: usize,
    /// The game went on during the fade-out: fade back in once it is over.
    resumed: bool,
}

#[derive(Default)]
struct Mixer {
    voices: Vec<Voice>,
    /// How far the music is faded down: 0 heard in full, 1 silent.
    music_down: f32,
    /// The game is paused (`pause`); None while it runs.
    pause: Option<Pause>,
    /// Frames left of the fade-in after a pause.
    fading_in: usize,
    /// A pause leaves the music playing (the setting `background-sound`).
    music_plays_on: bool,
}

impl Mixer {
    /// The game pauses: notes where every voice is and starts the fade-out.
    fn pause(&mut self) {
        if self.pause.is_none() {
            self.pause = Some(Pause { noted: self.voices.clone(), fading: PAUSE_FADE, resumed: false });
        }
    }

    /// The game goes on: the voices fade back in from where it paused (after the fade-out, if
    /// that is not over yet).
    fn resume(&mut self) {
        match self.pause.as_mut() {
            Some(p) if p.fading > 0 => p.resumed = true,
            Some(_) => {
                self.pause = None;
                self.fading_in = PAUSE_FADE;
            }
            None => {}
        }
    }

    /// The voices the pause kept go back to where it began; the music stays where it has got to if
    /// it plays on.
    fn put_back(&mut self, noted: Vec<Voice>) {
        if self.music_plays_on {
            self.voices.retain(|v| v.music);
            self.voices.extend(noted.into_iter().filter(|v| !v.music));
        } else {
            self.voices = noted;
        }
    }

    /// Before the game changes a voice: a pause ends at once (the voices back where it began, if
    /// its fade-out is not over yet), so the change applies to the voices that go on.
    fn settle(&mut self) {
        if let Some(p) = self.pause.take() {
            if p.fading > 0 {
                self.put_back(p.noted);
            }
            self.fading_in = PAUSE_FADE;
        }
    }

    /// The voices `which` picks start their fade-out (music's `music_length` frames long) and stop
    /// being the game's sounds.
    fn fade_out(&mut self, music_length: usize, which: impl Fn(&Voice) -> bool) {
        for v in self.voices.iter_mut().filter(|v| v.id != FADED && which(v)) {
            v.id = FADED;
            let length = if v.music { music_length } else { FADE };
            v.fading = Some(FadeOut { left: length, length });
        }
    }

    /// Adds the voices into `out`: stereo frames at the mixer's rate, one sound frame each.
    fn mix(&mut self, out: &mut [f32]) {
        self.mix_music_off(out, MUSIC_OFF.load(std::sync::atomic::Ordering::Relaxed));
    }

    /// `mix`, with the music fading towards off (`music_off`) or on.
    fn mix_music_off(&mut self, out: &mut [f32], music_off: bool) {
        out.fill(0.0);
        let silent = self.pause.as_ref().is_some_and(|p| p.fading == 0);
        let music_plays_on = self.music_plays_on;
        if silent && !music_plays_on {
            return;
        }
        // The volume of the voices a pause keeps, `frames` more frames on: its fade-out, or the
        // fade-in after it.
        let (falling, rising) = (self.pause.as_ref().map(|p| p.fading), self.fading_in);
        let pause_gain = |frames: usize| match falling {
            Some(left) => left.saturating_sub(frames) as f32 / PAUSE_FADE as f32,
            None => 1.0 - rising.saturating_sub(frames) as f32 / PAUSE_FADE as f32,
        };
        let (from, target) = (self.music_down, if music_off { 1.0 } else { 0.0 });
        let step = 1.0 / (MUSIC_FADE * crate::platform::mac::ffmpeg::MIX_RATE as f32);
        // How far down the music is after `frames` more frames.
        let down = |frames: usize| if from < target { (from + step * frames as f32).min(target) } else { (from - step * frames as f32).max(target) };
        self.voices.retain_mut(|v| {
            let kept = !(music_plays_on && v.music);
            if silent && kept {
                return true;
            }
            let frames = v.samples.len() / 2;
            for (k, frame) in out.chunks_mut(2).enumerate() {
                let fade = match v.fading.as_mut() {
                    Some(FadeOut { left: 0, .. }) => return false,
                    Some(f) => {
                        f.left -= 1;
                        f.left as f32 / f.length as f32
                    }
                    None => 1.0,
                } * if v.music { 1.0 - down(k + 1) } else { 1.0 }
                    * if v.rising > 0 { rise_gain(1.0 - v.rising as f32 / MUSIC_RISE as f32) } else { 1.0 }
                    * if kept { pause_gain(k + 1) } else { 1.0 };
                v.rising = v.rising.saturating_sub(1);
                if v.at >= frames {
                    if v.plays == 1 || frames == 0 {
                        return false;
                    }
                    if v.plays > 1 {
                        v.plays -= 1;
                    }
                    v.at = 0;
                }
                let i = v.at;
                frame[0] += v.samples[2 * i] as f32 / 32768.0 * v.left * fade;
                frame[1] += v.samples[2 * i + 1] as f32 / 32768.0 * v.right * fade;
                v.at += 1;
            }
            true
        });
        self.music_down = down(out.len() / 2);
        match self.pause.as_mut() {
            Some(p) => p.fading = p.fading.saturating_sub(out.len() / 2),
            None => self.fading_in = self.fading_in.saturating_sub(out.len() / 2),
        }
        // The fade-out is over: the voices put back, then silence, or the fade-in if the game went on.
        if let Some(p) = self.pause.take_if(|p| !silent && p.fading == 0) {
            self.put_back(p.noted);
            if p.resumed {
                self.fading_in = PAUSE_FADE;
            } else {
                self.pause = Some(Pause { noted: Vec::new(), fading: 0, resumed: false });
            }
        }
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
        let rate = crate::platform::mac::ffmpeg::MIX_RATE as u128;
        let frames = (now.as_nanos() * rate / 1_000_000_000).saturating_sub(upto.as_nanos() * rate / 1_000_000_000) as usize;
        if frames == 0 {
            return;
        }
        let mut out = vec![0.0f32; 2 * frames];
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).mix(&mut out);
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
        let rate = crate::platform::mac::ffmpeg::MIX_RATE;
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

    /// How long stopped music fades out.
    fn music_fade() -> usize {
        if SOFT_MUSIC_STOP.load(std::sync::atomic::Ordering::Relaxed) { MUSIC_STOP } else { FADE }
    }

    fn voices(&self) -> std::sync::MutexGuard<'_, Mixer> {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner())
    }

    // Each change first records what played up to `now` (--save-sound), so it lands at the
    // right moment of the recording even where no frame was flipped (videos).

    /// Starts sound `id` at `from` (fading in unless that is its beginning; stopping it first if
    /// it plays), `plays` times (0 = for ever), at the given volumes (0.0-1.0 each side); `music`: one of the game's
    /// music tracks.
    pub fn play(&mut self, now: std::time::Duration, id: u32, samples: Arc<Vec<i16>>, from: std::time::Duration, plays: u32, left: f32, right: f32, music: bool) {
        self.record_until(now);
        let mut m = self.voices();
        m.settle();
        m.fade_out(Self::music_fade(), |v| v.id == id);
        let at = (from.as_nanos() * crate::platform::mac::ffmpeg::MIX_RATE as u128 / 1_000_000_000) as usize;
        let rising = if at > 0 { MUSIC_RISE } else { 0 };
        m.voices.push(Voice { id, samples, at, plays, left, right, fading: None, rising, music });
    }

    pub fn set_volume(&mut self, now: std::time::Duration, id: u32, left: f32, right: f32) {
        self.record_until(now);
        let mut m = self.voices();
        m.settle();
        for v in m.voices.iter_mut().filter(|v| v.id == id) {
            v.left = left;
            v.right = right;
        }
    }

    pub fn stop(&mut self, now: std::time::Duration, id: u32) {
        self.record_until(now);
        let mut m = self.voices();
        m.settle();
        m.fade_out(Self::music_fade(), |v| v.id == id);
    }

    pub fn stop_all(&mut self, now: std::time::Duration) {
        self.record_until(now);
        let mut m = self.voices();
        m.settle();
        m.fade_out(FADE, |_| true); // a video starts: no music over it
    }

    /// The game pauses (`true`, waiting in `WaitMessage`) or goes on (`false`): with the setting
    /// `pause-sound`, its sounds (but the music with `background-sound`) stop where they are and
    /// go on from there.
    pub fn set_paused(&mut self, paused: bool) {
        if !PAUSE_SOUND.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let mut m = self.voices();
        if paused {
            m.music_plays_on = crate::platform::mac::window::BACKGROUND_SOUND.load(std::sync::atomic::Ordering::Relaxed);
            m.pause()
        } else {
            m.resume()
        }
    }
}

/// Frames mixed at a time for the device (5.8 ms at 44.1 kHz): what the device gets runs at most
/// this far ahead of the mix.
const CHUNK: usize = 256;

/// Seconds the sound takes to fade out or in when the window loses or gets the focus or is hidden
/// (not with `background-sound`).
const FADE_WINDOW: f32 = 0.6;

/// The audio thread's side: the mix at 44.1 kHz converted to the device's rate, handed out in
/// the device's channel layout. Buffers are made once, so the thread doesn't allocate.
struct Output {
    mixer: Arc<Mutex<Mixer>>,
    resampler: crate::platform::mac::ffmpeg::OutputResampler,
    /// One piece of the mix (stereo, CHUNK frames).
    piece: Vec<f32>,
    /// Converted stereo frames not yet handed out, from `ready_at` (a frame index) on.
    ready: Vec<f32>,
    ready_at: usize,
    /// The master volume (0 to 1) and its step per frame: it fades out when the window is not
    /// the active one or not visible, and back in when it is (FADE_WINDOW), unless
    /// `background-sound` is on (window.rs, `quiet`).
    gain: f32,
    gain_step: f32,
    /// Whether the window's state moves the volume (the device's stream; not the tests').
    follows_window: bool,
}

impl Output {
    fn new(mixer: Arc<Mutex<Mixer>>, rate: u32) -> Result<Output, String> {
        let resampler = crate::platform::mac::ffmpeg::OutputResampler::new(rate)?;
        let room = resampler.room(CHUNK) * 4 + 8192;
        Ok(Output { mixer, resampler, piece: vec![0.0; 2 * CHUNK], ready: Vec::with_capacity(2 * room), ready_at: 0, gain: 1.0, gain_step: 1.0 / (FADE_WINDOW * rate as f32), follows_window: false })
    }

    /// Fills `out` (`channels` per frame; the first two get left and right, a mono device both).
    fn fill(&mut self, out: &mut [f32], channels: usize) {
        let target = if self.follows_window && crate::platform::mac::window::quiet() { 0.0 } else { 1.0 };
        for frame in out.chunks_mut(channels) {
            self.gain = if self.gain < target { (self.gain + self.gain_step).min(target) } else { (self.gain - self.gain_step).max(target) };
            if self.ready_at * 2 >= self.ready.len() {
                self.ready.clear();
                self.ready_at = 0;
                while self.ready.is_empty() {
                    self.mixer.lock().unwrap_or_else(|e| e.into_inner()).mix(&mut self.piece);
                    self.resampler.convert(&self.piece, &mut self.ready);
                }
            }
            // The filter can overshoot a mix at full scale slightly: clamp again.
            let (l, r) = (self.ready[2 * self.ready_at].clamp(-1.0, 1.0) * self.gain, self.ready[2 * self.ready_at + 1].clamp(-1.0, 1.0) * self.gain);
            self.ready_at += 1;
            if channels > 1 {
                frame[0] = l;
                frame[1] = r;
                frame[2..].fill(0.0);
            } else {
                frame[0] = ((l + r) * 0.5).clamp(-1.0, 1.0);
            }
        }
    }
}

/// Opens the default output device and starts its stream (32-bit float samples, its own rate
/// and channels). Returns the stream and a line describing it.
fn open(mixer: Arc<Mutex<Mixer>>) -> Result<(cpal::Stream, String), String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("none found")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?.config();
    let (channels, rate) = (config.channels as usize, config.sample_rate);
    let mut output = Output::new(mixer, rate)?;
    output.follows_window = true;
    let stream = device
        .build_output_stream::<f32, _, _>(
            config,
            move |out: &mut [f32], _| output.fill(out, channels),
            |e| eprintln!("gorky17: sound: output error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, format!("output {rate} Hz, {channels} channels (mixing at {} Hz, converted by libswresample)", crate::platform::mac::ffmpeg::MIX_RATE)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixing() {
        // Two frames of a sound, played twice: the samples appear twice, at their volumes; then
        // the voice is gone.
        let mut m = Mixer::default();
        let s = Arc::new(vec![16384i16, -16384, 8192, 0]);
        m.voices.push(Voice { id: 1, samples: s.clone(), at: 0, plays: 2, left: 1.0, right: 0.5, fading: None, rising: 0, music: false });
        let mut out = [9.0f32; 10];
        m.mix(&mut out);
        assert_eq!(out[..8], [0.5, -0.25, 0.25, 0.0, 0.5, -0.25, 0.25, 0.0]);
        assert!(m.voices.is_empty());
        // For ever (0): still there after many rounds.
        m.voices.push(Voice { id: 2, samples: s, at: 0, plays: 0, left: 1.0, right: 1.0, fading: None, rising: 0, music: false });
        let mut big = [0.0f32; 1000];
        m.mix(&mut big);
        assert_eq!(m.voices.len(), 1);
    }

    #[test]
    fn stopping_fades_out() {
        // A steady sound stopped: it falls to 0 over FADE frames, step by step, and is then gone.
        let mut m = Mixer::default();
        m.voices.push(Voice { id: 7, samples: Arc::new(vec![16384i16; 2 * 2000]), at: 0, plays: 0, left: 1.0, right: 1.0, fading: None, rising: 0, music: false });
        m.fade_out(FADE, |v| v.id == 7);
        let mut out = vec![0.0f32; 2 * (FADE + 10)];
        m.mix(&mut out);
        assert!((out[0] - 0.5 * (FADE - 1) as f32 / FADE as f32).abs() < 1e-6);
        assert!(out.chunks(2).zip(out.chunks(2).skip(1)).all(|(a, b)| b[0] <= a[0] && a[0] - b[0] < 0.002));
        assert_eq!(out[2 * (FADE - 1)], 0.0);
        assert!(m.voices.is_empty());
    }

    #[test]
    fn music_stops_soon_and_rises_gently() {
        // A steady track going on from its middle rises to its volume over MUSIC_RISE frames, gently
        // at both ends; one stopped at the same time is gone after MUSIC_STOP, while the other is still faint.
        let mut m = Mixer::default();
        m.voices.push(Voice { id: 1, samples: Arc::new(vec![16384i16; 2 * 1000]), at: 500, plays: 0, left: 1.0, right: 1.0, fading: None, rising: MUSIC_RISE, music: true });
        let mut out = vec![0.0f32; 2 * (MUSIC_RISE + 10)];
        m.mix_music_off(&mut out, false);
        assert_eq!(out[0], 0.0);
        assert!(out.chunks(2).zip(out.chunks(2).skip(1)).all(|(a, b)| b[0] > a[0] - 1e-6 && b[0] - a[0] < 1e-4));
        assert_eq!(out[2 * MUSIC_RISE], 0.5);
        let mut old = Mixer::default();
        old.voices.push(Voice { id: 2, samples: Arc::new(vec![16384i16; 2 * 1000]), at: 0, plays: 0, left: 1.0, right: 1.0, fading: None, rising: 0, music: true });
        old.fade_out(MUSIC_STOP, |v| v.id == 2);
        let mut falling = vec![0.0f32; 2 * (MUSIC_STOP + 10)];
        old.mix_music_off(&mut falling, false);
        assert!(falling.chunks(2).zip(falling.chunks(2).skip(1)).all(|(a, b)| b[0] <= a[0] && a[0] - b[0] < 1e-4));
        assert!(out[2 * MUSIC_STOP] < 0.06);
        assert!(old.voices.is_empty());
    }

    #[test]
    fn music_fades_out_and_back_in() {
        // Music and an effect, both steady: turned off, only the music falls, step by step, to
        // silence after MUSIC_FADE, and stays there while it goes on playing; turned on, it rises
        // back the same way.
        let mut m = Mixer::default();
        let steady = Arc::new(vec![16384i16; 2 * 1000]);
        m.voices.push(Voice { id: 1, samples: steady.clone(), at: 0, plays: 0, left: 1.0, right: 0.0, fading: None, rising: 0, music: true });
        m.voices.push(Voice { id: 2, samples: steady, at: 0, plays: 0, left: 0.0, right: 1.0, fading: None, rising: 0, music: false });
        let fade = (MUSIC_FADE * crate::platform::mac::ffmpeg::MIX_RATE as f32) as usize;
        let mut out = vec![0.0f32; 2 * fade];
        m.mix_music_off(&mut out, true);
        assert!(out[0] < 0.5 && out[0] > 0.499);
        assert!(out.chunks(2).zip(out.chunks(2).skip(1)).all(|(a, b)| b[0] <= a[0] && a[0] - b[0] < 1e-4));
        assert!(out[2 * (fade - 1)].abs() < 1e-6);
        assert!(out.chunks(2).all(|f| f[1] == 0.5));
        m.mix_music_off(&mut out, true);
        assert!(out.chunks(2).all(|f| f[0] == 0.0 && f[1] == 0.5));
        assert_eq!(m.voices.len(), 2);
        m.mix_music_off(&mut out, false);
        assert!(out[0] > 0.0 && out[0] < 0.001);
        assert!(out.chunks(2).zip(out.chunks(2).skip(1)).all(|(a, b)| b[0] >= a[0]));
        assert!((out[2 * (fade - 1)] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn pausing_keeps_the_place() {
        // A sound counting up its frames: paused, it fades out over PAUSE_FADE and is then
        // silent, however long the pause; resumed, it fades back in from the frame it was at
        // when the pause began.
        let ramp: Vec<i16> = (0..20_000).flat_map(|i| [i as i16, i as i16]).collect();
        let mut m = Mixer::default();
        m.voices.push(Voice { id: 1, samples: Arc::new(ramp), at: 0, plays: 1, left: 1.0, right: 1.0, fading: None, rising: 0, music: false });
        let mut out = vec![0.0f32; 2 * 100];
        m.mix(&mut out);
        m.pause();
        let mut long = vec![0.0f32; 2 * (PAUSE_FADE + 50)];
        m.mix(&mut long);
        assert!(long[0] > 0.0 && long[2 * (PAUSE_FADE - 1)] == 0.0);
        assert!(long[2 * PAUSE_FADE..].iter().all(|&x| x == 0.0));
        m.mix(&mut long);
        assert!(long.iter().all(|&x| x == 0.0));
        assert_eq!(m.voices[0].at, 100);
        m.resume();
        let mut back = vec![0.0f32; 2 * (PAUSE_FADE + 10)];
        m.mix(&mut back);
        let frame = |k: usize| (100 + k) as f32 / 32768.0;
        assert!((back[2 * 9] - frame(9) * 10.0 / PAUSE_FADE as f32).abs() < 1e-6);
        assert!((back[2 * (PAUSE_FADE + 5)] - frame(PAUSE_FADE + 5)).abs() < 1e-6);
        // Resumed during the fade-out: it ends first, then the sound comes back from the place.
        let mut m2 = Mixer::default();
        m2.voices.push(Voice { id: 1, samples: Arc::new(vec![100i16; 2 * 20_000]), at: 500, plays: 1, left: 1.0, right: 1.0, fading: None, rising: 0, music: false });
        m2.pause();
        m2.mix(&mut out);
        m2.resume();
        m2.mix(&mut long);
        assert_eq!(m2.voices[0].at, 500);
        assert!(m2.pause.is_none() && m2.fading_in == PAUSE_FADE);
        // A change by the game during the fade-out applies to the voices put back.
        let mut m3 = Mixer::default();
        m3.voices.push(Voice { id: 1, samples: Arc::new(vec![100i16; 2 * 20_000]), at: 500, plays: 1, left: 1.0, right: 1.0, fading: None, rising: 0, music: false });
        m3.pause();
        m3.mix(&mut out);
        m3.settle();
        assert_eq!(m3.voices[0].at, 500);
        assert!(m3.pause.is_none());
    }

    #[test]
    fn music_plays_on_through_a_pause() {
        // Music on the left, an effect on the right, `background-sound` on: paused, the effect
        // fades out and stays at its frame, while the music is heard in full and moves on; both
        // go on when the game does, the music without a fade.
        let steady = Arc::new(vec![16384i16; 2 * 20_000]);
        let mut m = Mixer { music_plays_on: true, ..Default::default() };
        m.voices.push(Voice { id: 1, samples: steady.clone(), at: 0, plays: 0, left: 1.0, right: 0.0, fading: None, rising: 0, music: true });
        m.voices.push(Voice { id: 2, samples: steady, at: 500, plays: 1, left: 0.0, right: 1.0, fading: None, rising: 0, music: false });
        let place = |m: &Mixer, id: u32| m.voices.iter().find(|v| v.id == id).unwrap().at;
        let mut out = vec![0.0f32; 2 * (PAUSE_FADE + 50)];
        m.pause();
        m.mix_music_off(&mut out, false);
        assert!(out.chunks(2).all(|f| f[0] == 0.5));
        assert!(out[1] > 0.0 && out[2 * PAUSE_FADE..].chunks(2).all(|f| f[1] == 0.0));
        m.mix_music_off(&mut out, false);
        assert!(out.chunks(2).all(|f| f[0] == 0.5 && f[1] == 0.0));
        assert_eq!((place(&m, 1), place(&m, 2)), (2 * (PAUSE_FADE + 50), 500));
        m.resume();
        m.mix_music_off(&mut out, false);
        assert!(out.chunks(2).all(|f| f[0] == 0.5));
        assert!(out[1] < 0.001 && out[2 * PAUSE_FADE + 1] == 0.5);
        assert_eq!(place(&m, 2), 500 + PAUSE_FADE + 50);
    }

    /// What the conversion to 48 kHz adds to a tone at -6 dBFS, in dB below the tone: the
    /// output's left side minus the best-fitting 48 kHz sine of that frequency (any phase, so
    /// the filter's delay doesn't count), after the filter has settled.
    fn added_db(hz: f64, channels: usize) -> f64 {
        let rate = 48_000u32;
        let src = crate::platform::mac::ffmpeg::MIX_RATE as f64;
        let n = 44_100;
        let tone: Vec<i16> = (0..n).flat_map(|i| {
            let v = (0.5 * (2.0 * std::f64::consts::PI * hz * i as f64 / src).sin() * 32768.0).round() as i16;
            [v, v]
        }).collect();
        let mixer = Arc::new(Mutex::new(Mixer::default()));
        mixer.lock().unwrap().voices.push(Voice { id: 1, samples: Arc::new(tone), at: 0, plays: 0, left: 1.0, right: 1.0, fading: None, rising: 0, music: false });
        let mut o = Output::new(mixer, rate).unwrap();
        let mut out = vec![0.0f32; 24_000 * channels];
        o.fill(&mut out, channels);
        let y: Vec<f64> = out.chunks(channels).skip(2_000).map(|f| f[0] as f64).collect();
        let w = 2.0 * std::f64::consts::PI * hz / rate as f64;
        let (mut ss, mut sc, mut cc, mut ys, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (k, &v) in y.iter().enumerate() {
            let (s, c) = ((w * (k + 2_000) as f64).sin(), (w * (k + 2_000) as f64).cos());
            ss += s * s; sc += s * c; cc += c * c; ys += v * s; yc += v * c;
        }
        let det = ss * cc - sc * sc;
        let (a, b) = ((ys * cc - yc * sc) / det, (yc * ss - ys * sc) / det);
        let (mut err, mut sig) = (0.0, 0.0);
        for (k, &v) in y.iter().enumerate() {
            let fit = a * (w * (k + 2_000) as f64).sin() + b * (w * (k + 2_000) as f64).cos();
            err += (v - fit) * (v - fit);
            sig += fit * fit;
        }
        10.0 * (err / sig).log10()
    }

    #[test]
    fn conversion_to_the_device_rate_is_clean() {
        // The nearest-sample stepping before gave -21.8, -2.2 and +0.9 dB (MeasurePlayback.py).
        for (hz, limit) in [(1_000.0, -80.0), (10_000.0, -80.0), (15_000.0, -80.0)] {
            let db = added_db(hz, 2);
            eprintln!("{hz} Hz: {db:.1} dB");
            assert!(db < limit, "{hz} Hz: {db:.1} dB");
        }
        // A device with more channels gets the same on its first two.
        assert!(added_db(1_000.0, 6) < -80.0);
    }
}
