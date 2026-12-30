//! Miles Sound System (MSS32.DLL): the game's sound library, with real sound (R4).
//!
//! The game uses Miles' "quick" API only, 8 functions (Runtime/Sound.md, "Miles Sound System: what
//! the game calls"). `f_0040fa10` starts it with `AIL_quick_startup(1, 0, 44100,
//! 16, 2)` (digital sound at 44.1 kHz, 16 bits, stereo; no MIDI) and keeps the result in its
//! sound flag (`sound::MILES_ON`); the video player shuts it down before each video and starts it again
//! after. Sounds come as whole files in memory (`AIL_quick_load_mem`): **WAV** (uncompressed;
//! the effects) and **MP3** (the music, MPEG-1, and the speech, MPEG-2). Both are decoded at once
//! into the mixer's format (ffmpeg.rs: MP3 through FFmpeg, WAV here, both resampled to 44.1 kHz
//! stereo) and played by audio.rs. One effect, the city's crow (`portcrow1`), is a WAV in
//! Microsoft's ADPCM, which Miles refuses: the original never plays it (`FIX_MISSING`).
//!
//! **What the game sees follows the clock** (clock.rs), in every mode: a sound started at time t
//! plays until t + its length × its play count, so `AIL_quick_status` (1 done, 2 loaded, 3
//! playing) is the same in every deterministic run, and audio.rs's thread only makes it
//! audible.
//!
//! **Shutdown keeps the loaded sounds** (stops them): the game starts Miles again after each
//! video, and keeping its handles valid is the safe choice whether or not it loads them again.

use bridge::windows::miles::{QSTAT_DONE, QSTAT_LOADED, QSTAT_PLAYING};
use bridge::windows::WinCall;
use std::sync::Arc;
use std::time::Duration;

/// The setting `fix-missing-sounds`: sounds Miles refuses, so that the original never plays them,
/// are loaded: WAVs in Microsoft's ADPCM.
pub static FIX_MISSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Miles' sound handles as the game gets them: SOUND_HANDLES + 4 × number (never 0).
const SOUND_HANDLES: u32 = 0x0000_9000;

struct Sound {
    samples: Arc<Vec<i16>>,
    /// Since when it plays and how many times (0 = for ever); None: loaded, not started.
    started: Option<(Duration, u32)>,
    /// Stopped (AIL_quick_halt) or done.
    halted: bool,
    volume: u32,
    pan: u32,
    /// The track's name, loaded by the game's music player (load_music): Cmd+M turns it off, and
    /// it may go on where it stopped (resume_music.rs).
    music: Option<String>,
}

impl Sound {
    fn length(&self) -> Duration {
        Duration::from_nanos((self.samples.len() / 2) as u64 * 1_000_000_000 / crate::platform::mac::ffmpeg::MIX_RATE as u64)
    }

    fn status(&self, now: Duration) -> u32 {
        match self.started {
            None => QSTAT_LOADED,
            Some(_) if self.halted => QSTAT_DONE,
            Some((_, 0)) => QSTAT_PLAYING,
            Some((t, plays)) if now < t + self.length() * plays => QSTAT_PLAYING,
            Some(_) => QSTAT_DONE,
        }
    }

    /// It stops now (halted, unloaded or Miles shut down): notes where, if it is music playing.
    fn note_stop(&self, now: Duration) {
        if let (Some(name), Some((t, _)), false) = (&self.music, self.started, self.halted) {
            crate::state().resume_music.stopped(name, position(now.saturating_sub(t), self.length()));
        }
    }

    /// The two sides' volumes: Miles' volume 0-127 and pan 0 (left) - 127 (right), 64 the centre.
    fn sides(&self) -> (f32, f32) {
        let v = self.volume.min(127) as f32 / 127.0;
        let pan = self.pan.min(127) as f32;
        // 64 the centre: both sides full there; 63 steps to the right, 64 to the left.
        (v * ((127.0 - pan) / 63.0).min(1.0), v * (pan / 64.0).min(1.0))
    }
}

#[derive(Default)]
pub struct Miles {
    started: bool,
    /// The start-up line was printed (Miles starts again after every video).
    announced: bool,
    audio: Option<crate::platform::mac::audio::Audio>,
    /// By handle number (handle = SOUND_HANDLES + 4 × index); None once unloaded.
    sounds: Vec<Option<Sound>>,
}

impl Miles {
    /// The handle's index in `sounds`, if it is a loaded sound.
    fn index(&self, handle: u32) -> Option<usize> {
        let i = (handle.checked_sub(SOUND_HANDLES)? / 4) as usize;
        self.sounds.get(i)?.as_ref().map(|_| i)
    }
}

/// Where in a track of `length` that plays for ever it is after playing for `played`.
fn position(played: Duration, length: Duration) -> Duration {
    Duration::from_nanos((played.as_nanos() % length.as_nanos().max(1)) as u64)
}

/// A sound file in memory in the mixer's format, with a line describing it.
fn decode(data: &[u8]) -> Result<(Vec<i16>, String), String> {
    if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WAVE" {
        let (mut format, mut pcm, mut fact) = (None, None, None);
        let mut at = 12;
        while at + 8 <= data.len() {
            let size = u32::from_le_bytes(data[at + 4..at + 8].try_into().unwrap()) as usize;
            let body = &data[at + 8..(at + 8 + size).min(data.len())];
            match &data[at..at + 4] {
                b"fmt " if body.len() >= 16 => {
                    let u16_at = |i: usize| u16::from_le_bytes([body[i], body[i + 1]]) as u32;
                    format = Some((u16_at(0), u16_at(2), u32::from_le_bytes(body[4..8].try_into().unwrap()), u16_at(14), body));
                }
                b"data" => pcm = Some(body),
                b"fact" if body.len() >= 4 => fact = Some(u32::from_le_bytes(body[..4].try_into().unwrap()) as usize),
                _ => {}
            }
            at += 8 + size + (size & 1);
        }
        let ((tag, channels, rate, bits, header), pcm) = (format.ok_or("WAV without a format")?, pcm.ok_or("WAV without data")?);
        let samples: Vec<i16> = match (tag, bits) {
            (1, 16) => pcm.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect(),
            (1, 8) => pcm.iter().map(|&b| (b as i16 - 128) << 8).collect(),
            (2, 4) if FIX_MISSING.load(std::sync::atomic::Ordering::Relaxed) => {
                let mut samples = decode_ms_adpcm(pcm, channels as usize, header).ok_or("WAV with a broken ADPCM header")?;
                // The last block is filled up; `fact` has the sound's own length.
                samples.truncate(fact.unwrap_or(usize::MAX).saturating_mul(channels as usize));
                samples
            }
            _ => return Err(format!("WAV format {tag}, {bits} bits: not supported yet")),
        };
        if channels == 0 || rate == 0 {
            return Err("WAV with no channels or rate".into());
        }
        let out = crate::platform::mac::ffmpeg::convert_pcm16(&samples, rate, channels)?;
        return Ok((out, format!("WAV, {rate} Hz, {channels} channel(s), {bits} bits")));
    }
    let out = crate::platform::mac::ffmpeg::decode_mp3(data)?;
    Ok((out, "MP3".to_string()))
}

/// Microsoft's ADPCM (WAV format 2), `header` being the file's `fmt ` chunk: blocks that start with
/// each channel's predictor, step and two samples, then 4 bits a sample: how many steps it is from
/// what the predictor makes of the two before it.
fn decode_ms_adpcm(data: &[u8], channels: usize, header: &[u8]) -> Option<Vec<i16>> {
    /// The step's change by the 4 bits, in 256ths.
    const ADAPT: [i32; 16] = [230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230];
    let i16_at = |b: &[u8], i: usize| b.get(i..i + 2).map(|b| i16::from_le_bytes([b[0], b[1]]) as i32);
    let block = i16_at(header, 12)? as u16 as usize;
    if !(1..=2).contains(&channels) || block < 7 * channels {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() * 2);
    for b in data.chunks(block).filter(|b| b.len() >= 7 * channels) {
        // Per channel: the predictor's two weights, the step, the last sample and the one before.
        let mut state = [([0i32; 2], 0i32, 0i32, 0i32); 2];
        for (c, s) in state[..channels].iter_mut().enumerate() {
            let weights = 22 + 4 * b[c] as usize;
            let word = |n: usize| i16_at(b, channels + 2 * (n * channels + c));
            *s = ([i16_at(header, weights)?, i16_at(header, weights + 2)?], word(0)?, word(1)?, word(2)?);
        }
        out.extend(state[..channels].iter().map(|s| s.3 as i16));
        out.extend(state[..channels].iter().map(|s| s.2 as i16));
        for (i, code) in b[7 * channels..].iter().flat_map(|&v| [v >> 4, v & 15]).enumerate() {
            let (weights, step, last, before) = &mut state[i % channels];
            let steps = if code < 8 { code as i32 } else { code as i32 - 16 };
            let guess = (*last * weights[0] + *before * weights[1]) >> 8;
            let sample = (guess + steps * *step).clamp(i16::MIN as i32, i16::MAX as i32);
            (*before, *last) = (*last, sample);
            *step = (ADAPT[code as usize] * *step >> 8).max(16);
            out.push(sample as i16);
        }
    }
    Some(out)
}

/// The mixer, made on first use (the videos' sound, amstream.rs, also plays through it; Miles
/// may not have started yet).
pub fn audio() -> &'static mut crate::platform::mac::audio::Audio {
    let s = crate::state();
    let (now, deterministic, record) = (s.clock.now(), s.clock.is_deterministic(), s.save_sound.is_some());
    let device = !deterministic && !crate::platform::mac::window::background();
    s.miles.audio.get_or_insert_with(|| crate::platform::mac::audio::Audio::new(device, record.then_some(now)))
}

/// The game pauses (it waits in `WaitMessage`, user32.rs): with the setting `pause-sound`, the
/// mixer keeps its sounds where they are (audio.rs).
pub fn game_paused() {
    if let Some(a) = crate::state().miles.audio.as_mut() {
        a.set_paused(true);
    }
}

/// The game goes on after a pause of `paused` (`game_paused`): with the setting `pause-sound`,
/// its sounds go on from where they were, and what it sees of them (`AIL_quick_status`, a
/// video's time, amstream.rs) moves on by the pause, so a sound ends as long after its start as
/// the game has run. With `background-sound` the music played on, so its start stays.
pub fn game_resumed(paused: Duration) {
    if !crate::platform::mac::audio::PAUSE_SOUND.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let music_played_on = crate::platform::mac::window::BACKGROUND_SOUND.load(std::sync::atomic::Ordering::Relaxed);
    let s = crate::state();
    for snd in s.miles.sounds.iter_mut().flatten().filter(|snd| !(music_played_on && snd.music.is_some())) {
        if let Some((t, _)) = snd.started.as_mut() {
            *t += paused;
        }
    }
    s.amstream.paused_for(paused);
    if let Some(a) = s.miles.audio.as_mut() {
        a.set_paused(false);
    }
}

/// At every flipped frame (ddraw.rs): --save-sound records what plays up to now.
pub fn frame_flipped() {
    let s = crate::state();
    let now = s.clock.now();
    if let Some(a) = s.miles.audio.as_mut() {
        a.record_until(now);
    }
}

/// When the program ends with --save-sound: writes the recording.
pub fn save_recording() {
    let s = crate::state();
    if let (Some(path), Some(a)) = (s.save_sound.as_ref(), s.miles.audio.as_ref()) {
        match a.save_recording(path) {
            Ok(frames) => eprintln!("gorky17: sound saved: {} ({:.1} s)", path.display(), frames as f64 / crate::platform::mac::ffmpeg::MIX_RATE as f64),
            Err(e) => eprintln!("gorky17: warning: can't save the sound to {}: {e}", path.display()),
        }
    }
}

/// Runs the MSS32.DLL function `name`. False if it isn't one of these.
pub fn call(c: &mut WinCall, name: &str) -> bool {
    let Some(function) = name.strip_prefix("MSS32.DLL!") else { return false };
    let s = crate::state();
    let (trace, now) = (s.trace, s.clock.now());
    let m = &mut s.miles;
    match function {
        "_AIL_quick_startup@20" => {
            // (digital, MIDI, rate, bits, channels): 1 = started.
            audio();
            let m = &mut crate::state().miles;
            if !m.announced {
                m.announced = true;
                eprintln!(
                    "gorky17: sound: Miles started ({} Hz, {} bits, {} channels asked){}",
                    c.arg(2),
                    c.arg(3),
                    c.arg(4),
                    if m.audio.as_ref().is_some_and(|a| a.has_device()) { "" } else { "; no output device (deterministic or background run, or none found): silent" }
                );
            }
            m.started = true;
            c.ret(5, 1);
        }
        "_AIL_quick_shutdown@0" => {
            if let Some(a) = m.audio.as_mut() {
                a.stop_all(now);
            }
            for snd in m.sounds.iter_mut().flatten() {
                snd.note_stop(now);
                if snd.started.is_some() {
                    snd.halted = true;
                }
            }
            m.started = false;
            c.ret(0, 0);
        }
        "_AIL_quick_load_mem@8" => {
            // (data, size) -> handle, 0 = failed.
            let size = c.arg(1);
            let data = c.arg_buffer(0, size).map(|b| b.read()).unwrap_or_default();
            // A music track GOG's soundtrack has (load_music noted it): that instead.
            let decoded = match crate::game::menus::soundtrack::replacement(&data) {
                Some(ost) => Ok((ost, "MP3 from the soundtrack".to_string())),
                None => decode(&data).map(|(samples, what)| (Arc::new(samples), what)),
            };
            let m = &mut crate::state().miles;
            let handle = match decoded {
                Ok((samples, what)) => {
                    let handle = SOUND_HANDLES + 4 * m.sounds.len() as u32;
                    let snd = Sound { samples, started: None, halted: false, volume: 127, pan: 64, music: crate::game::menus::soundtrack::loading_music() };
                    if trace {
                        eprintln!("  sound {handle:#x}: {what}, {size} bytes, {:.2} s", snd.length().as_secs_f64());
                    }
                    m.sounds.push(Some(snd));
                    handle
                }
                Err(e) => {
                    eprintln!("gorky17: warning: sound of {size} bytes not loaded: {e}");
                    0
                }
            };
            c.ret(2, handle);
        }
        "_AIL_quick_unload@4" => {
            let h = c.arg(0);
            if let Some(i) = m.index(h) {
                if let Some(a) = m.audio.as_mut() {
                    a.stop(now, h);
                }
                if let Some(snd) = m.sounds[i].take() {
                    snd.note_stop(now);
                }
            }
            c.ret(1, 0);
        }
        "_AIL_quick_play@8" => {
            // (handle, play count: 0 = for ever) -> 1 = playing.
            let (h, plays) = (c.arg(0), c.arg(1));
            let ok = match m.index(h) {
                Some(i) => {
                    let snd = m.sounds[i].as_mut().unwrap();
                    let at = snd.music.as_deref().map(|name| crate::state().resume_music.start_at(name)).unwrap_or_default();
                    snd.started = Some((now.saturating_sub(at), plays));
                    snd.halted = false;
                    let (l, r) = snd.sides();
                    if let Some(a) = m.audio.as_mut() {
                        a.play(now, h, snd.samples.clone(), at, plays, l, r, snd.music.is_some());
                    }
                    if trace {
                        let from = if at.is_zero() { String::new() } else { format!(" from {} ms", at.as_millis()) };
                        eprintln!("  sound {h:#x} plays {} at {} ms{from}", if plays == 0 { "for ever".to_string() } else { format!("{plays}x") }, now.as_millis());
                    }
                    1
                }
                None => 0,
            };
            c.ret(2, ok);
        }
        "_AIL_quick_halt@4" => {
            let h = c.arg(0);
            if let Some(i) = m.index(h) {
                let snd = m.sounds[i].as_mut().unwrap();
                snd.note_stop(now);
                if snd.started.is_some() {
                    snd.halted = true;
                }
                if let Some(a) = m.audio.as_mut() {
                    a.stop(now, h);
                }
            }
            c.ret(1, 0);
        }
        "_AIL_quick_set_volume@12" => {
            // (handle, volume 0-127, pan 0-127)
            let (h, volume, pan) = (c.arg(0), c.arg(1), c.arg(2));
            if let Some(i) = m.index(h) {
                let snd = m.sounds[i].as_mut().unwrap();
                snd.volume = volume;
                snd.pan = pan;
                let (l, r) = snd.sides();
                if let Some(a) = m.audio.as_mut() {
                    a.set_volume(now, h, l, r);
                }
            }
            c.ret(3, 0);
        }
        "_AIL_quick_status@4" => {
            let status = m.index(c.arg(0)).and_then(|i| m.sounds[i].as_ref()).map(|snd| snd.status(now)).unwrap_or(QSTAT_DONE);
            c.ret(1, status);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microsoft_adpcm_block_is_decoded() {
        // The first two predictors: the last sample again, and the last two carried on in a line.
        let mut header = vec![0u8; 22];
        header[12] = 9; // a block of 9 bytes: 2 samples in its start, 4 after
        for v in [256i16, 0, 512, -256] {
            header.extend_from_slice(&v.to_le_bytes());
        }
        let block = |predictor: u8, codes: [u8; 2]| {
            let mut b = vec![predictor];
            for v in [100i16, 1000, 900] {
                b.extend_from_slice(&v.to_le_bytes()); // the step, the second sample, the first
            }
            b.extend(codes);
            b
        };
        // +1 step of 100, then -1 of 89 (100 x 230 / 256), then none.
        assert_eq!(decode_ms_adpcm(&block(0, [0x1f, 0x00]), 1, &header).unwrap(), [900, 1000, 1100, 1011, 1011, 1011]);
        assert_eq!(decode_ms_adpcm(&block(1, [0x00, 0x00]), 1, &header).unwrap(), [900, 1000, 1100, 1200, 1300, 1400]);
        assert!(decode_ms_adpcm(&block(9, [0, 0]), 1, &header).is_none(), "a predictor the header lacks");
    }

    #[test]
    fn sounds() {
        // A WAV of 0.5 s at 22,050 Hz, mono, 16 bits: 0.5 s in the mixer's format.
        let pcm = vec![0u8; 22_050];
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        for v in [1u16, 1] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(&22_050u32.to_le_bytes());
        wav.extend_from_slice(&44_100u32.to_le_bytes());
        for v in [2u16, 16] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        wav.extend_from_slice(&pcm);
        let (samples, what) = decode(&wav).unwrap();
        assert_eq!(what, "WAV, 22050 Hz, 1 channel(s), 16 bits");
        let mut snd = Sound { samples: Arc::new(samples), started: None, halted: false, volume: 127, pan: 64, music: None };
        assert!((snd.length().as_secs_f64() - 0.5).abs() < 0.002);
        // Status by the clock: loaded, playing twice its length, then done.
        let t = Duration::from_secs(10);
        assert_eq!(snd.status(t), QSTAT_LOADED);
        snd.started = Some((t, 2));
        assert_eq!(snd.status(t + Duration::from_millis(990)), QSTAT_PLAYING);
        assert_eq!(snd.status(t + Duration::from_millis(1010)), QSTAT_DONE);
        // Where a track that plays for ever is: in its second round, 0.1 s in.
        assert_eq!(position(Duration::from_millis(600), Duration::from_millis(500)), Duration::from_millis(100));
        // Volume and pan: full, centre; quiet, hard left.
        assert_eq!(snd.sides(), (1.0, 1.0));
        snd.volume = 0x3f;
        snd.pan = 0;
        assert_eq!(snd.sides(), (63.0 / 127.0, 0.0));
    }
}
