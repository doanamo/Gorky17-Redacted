//! The launcher's sounds: the game's own, read from the player's game folder
//! (`dat/common/sound.dat`) as the look is, never kept or built in. As in its main menu, `menu1.wav`
//! plays when the mouse moves onto another item and `click.wav` when one is chosen, but a tick box
//! has the sound of an item picked in the inventory (`itemchoose.wav`), and what starts the game
//! that of a save slot loading its save (`keyaccept.wav`).
//!
//! They are mixed on a thread of their own, which holds the sound device only while there is
//! something to play: an open launcher keeps no device awake, and each time takes the device the
//! system then plays through.

use settings::archive::{Archive, u32_at};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eframe::egui;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long the device stays open after the last sound, so the next one starts at once.
const IDLE: Duration = Duration::from_secs(3);

/// The longest the closing launcher waits for its last sound (`keyaccept.wav` takes 1.2 s).
const LAST_SOUND: Duration = Duration::from_millis(1500);

/// Which sound to play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    /// The mouse moved onto another button, tab or the like.
    Point,
    /// One was chosen, with the mouse or a key.
    Choose,
    /// A tick box was ticked or cleared.
    Tick,
    /// The game was started.
    Start,
}

/// The sounds' files, in `Cue`'s order.
const FILES: [&str; 4] = ["menu1.wav", "click.wav", "itemchoose.wav", "keyaccept.wav"];

/// A sound's samples from -1 to 1, one channel.
#[derive(Clone, Debug, PartialEq)]
struct Sound {
    rate: u32,
    samples: Vec<f32>,
}

/// The game's sounds and the thread that plays them.
pub struct Sounds {
    /// Each sound to play, with its volume.
    cues: Sender<(Cue, f32)>,
    /// Closed by the thread as it ends.
    ended: Receiver<()>,
}

impl Sounds {
    /// The sounds of the game in `folder`; Err: why they can't be read.
    pub fn load(folder: &Path) -> Result<Sounds, String> {
        let sounds = read(folder)?;
        let (cues, wanted) = channel();
        let (ending, ended) = channel();
        std::thread::spawn(move || {
            play_all(&sounds, &wanted);
            drop(ending);
        });
        Ok(Sounds { cues, ended })
    }

    /// Plays a sound at `volume` (0 to 1) over those still playing.
    pub fn play(&self, cue: Cue, volume: f32) {
        if volume > 0.0 {
            let _ = self.cues.send((cue, volume));
        }
    }

    /// Lets the sounds still playing end, as the launcher closes.
    pub fn finish(self) {
        drop(self.cues);
        let _ = self.ended.recv_timeout(LAST_SOUND);
    }
}

/// The sounds from the game's archive, in `Cue`'s order.
fn read(folder: &Path) -> Result<Vec<Sound>, String> {
    let mut archive = Archive::open(&folder.join("dat").join("common").join("sound.dat"))?;
    let sound = |name: &str| {
        let data = archive.read(name)?;
        wave(&data).ok_or_else(|| format!("Cannot read the sound {name} in {}.", archive.name))
    };
    FILES.into_iter().map(sound).collect()
}

/// A WAV file's sound: 16-bit PCM of one channel, as all of the game's effects are.
fn wave(data: &[u8]) -> Option<Sound> {
    if data.get(..4)? != b"RIFF" || data.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut rate) = (12, None);
    loop {
        let (name, size) = (data.get(at..at + 4)?, u32_at(data, at + 4)? as usize);
        let chunk = data.get(at + 8..(at + 8).checked_add(size)?)?;
        match name {
            b"fmt " => {
                // PCM (1) of one channel, the rate, then the bytes a second and a sample, 16 bits.
                if chunk.get(..4)? != [1, 0, 1, 0] || chunk.get(14..16)? != [16, 0] {
                    return None;
                }
                rate = u32_at(chunk, 4).filter(|rate| (8_000..=192_000).contains(rate));
            }
            b"data" => {
                let samples = chunk.chunks_exact(2).map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0);
                return Some(Sound { rate: rate?, samples: samples.collect() });
            }
            _ => {}
        }
        at += 8 + size + size % 2;
    }
}

/// `sound` at the device's `rate`: each sample from the 32 around it, weighted by a windowed sinc,
/// so the rise from 22,050 Hz adds no tones of its own.
fn resampled(sound: &Sound, rate: u32) -> Vec<f32> {
    use std::f64::consts::PI;
    const SIDE: i64 = 16;
    if sound.rate == rate {
        return sound.samples.clone();
    }
    let step = f64::from(sound.rate) / f64::from(rate);
    // Below 1 when the device is the slower one: what it can't hold is left out.
    let band = (1.0 / step).min(1.0);
    let count = (sound.samples.len() as f64 / step).ceil() as usize;
    let sample = |i: usize| {
        let place = i as f64 * step;
        let middle = place.floor() as i64;
        let sum: f64 = (middle - SIDE + 1..=middle + SIDE)
            .filter_map(|at| {
                let value = *sound.samples.get(usize::try_from(at).ok()?)?;
                let away = place - at as f64;
                let x = PI * away * band;
                let sinc = if x == 0.0 { 1.0 } else { x.sin() / x };
                Some(f64::from(value) * band * sinc * (0.5 + 0.5 * (PI * away / SIDE as f64).cos()))
            })
            .sum();
        sum as f32
    };
    (0..count).map(sample).collect()
}

/// A sound being played: its samples at the device's rate, the next one and its volume.
struct Voice {
    samples: Arc<Vec<f32>>,
    at: usize,
    volume: f32,
}

/// Fills `out`, of `channels` a frame, with the voices' sum, the same in every channel, and drops
/// those that end.
fn mix(voices: &mut Vec<Voice>, out: &mut [f32], channels: usize) {
    for frame in out.chunks_mut(channels) {
        let sum: f32 = voices.iter_mut().map(|voice| {
            voice.at += 1;
            voice.samples.get(voice.at - 1).map_or(0.0, |sample| sample * voice.volume)
        }).sum();
        frame.fill(sum.clamp(-1.0, 1.0));
    }
    voices.retain(|voice| voice.at < voice.samples.len());
}

/// The open device and the sounds at its rate.
struct Output {
    /// Plays until it is dropped.
    _stream: cpal::Stream,
    voices: Arc<Mutex<Vec<Voice>>>,
    sounds: Vec<Arc<Vec<f32>>>,
}

impl Output {
    fn open(sounds: &[Sound]) -> Result<Output, String> {
        let device = cpal::default_host().default_output_device().ok_or("no sound device")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?.config();
        let (channels, rate) = (usize::from(config.channels), config.sample_rate);
        let voices = Arc::new(Mutex::new(Vec::new()));
        let playing = voices.clone();
        let stream = device
            .build_output_stream::<f32, _, _>(
                config,
                move |out: &mut [f32], _| mix(&mut playing.lock().unwrap_or_else(|e| e.into_inner()), out, channels),
                |e| eprintln!("launcher: sound: {e}"),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Output { _stream: stream, voices, sounds: sounds.iter().map(|sound| Arc::new(resampled(sound, rate))).collect() })
    }

    fn silent(&self) -> bool {
        self.voices.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }
}

/// The thread: plays each cue as it comes, until the launcher closes or reads another game's
/// sounds; what still plays then ends first.
fn play_all(sounds: &[Sound], wanted: &Receiver<(Cue, f32)>) {
    let mut output: Option<Output> = None;
    loop {
        // With the device closed there is nothing to do before the next cue.
        let next = if output.is_some() { wanted.recv_timeout(IDLE) } else { wanted.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match next {
            Ok((cue, volume)) => {
                if output.is_none() {
                    // Without a device the launcher is silent; the next cue tries again.
                    output = Output::open(sounds).inspect_err(|e| eprintln!("launcher: sound: {e}")).ok();
                }
                if let Some(output) = &output {
                    let samples = output.sounds[cue as usize].clone();
                    output.voices.lock().unwrap_or_else(|e| e.into_inner()).push(Voice { samples, at: 0, volume });
                }
            }
            Err(RecvTimeoutError::Timeout) => output = None,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if let Some(output) = output {
        let end = std::time::Instant::now() + LAST_SOUND;
        while !output.silent() && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        // The last samples are with the device, not heard yet.
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// What the player did in the pass just laid out, as the game's main menu tells it: a click (or
/// Enter or Space) on a tick box, or on a button, tab or the like, or else the mouse moved onto another
/// one. `pointed` is the one it was last on: back on it from beside it, or content scrolled under a
/// still mouse, plays nothing.
pub fn cue(ctx: &egui::Context, pointed: &mut Option<egui::Id>) -> Option<Cue> {
    use egui::{Role, output::OutputEvent};
    // Texts and text fields take clicks too, to select and to type.
    let chosen = ctx.output(|o| {
        o.events.iter().find_map(|event| match event {
            OutputEvent::Clicked(info) => match info.role {
                Role::Label | Role::TextInput => None,
                Role::CheckBox => Some(Cue::Tick),
                _ => Some(Cue::Choose),
            },
            _ => None,
        })
    });
    let moved = ctx.input(|i| i.focused && i.pointer.delta() != egui::Vec2::ZERO);
    let mut other = false;
    if moved {
        // Those also sense drags; a list's background, which takes clicks as well, is its layer itself.
        let on = ctx.viewport(|v| {
            let widgets = v.interact_widgets.hovered.iter().filter_map(|&id| v.prev_pass.widgets.get(id));
            widgets.filter(|w| w.enabled && w.sense.senses_click() && !w.sense.senses_drag() && w.id != w.layer_id.id).map(|w| w.id).next()
        });
        if on.is_some() && on != *pointed {
            *pointed = on;
            other = true;
        }
    }
    chosen.or(other.then_some(Cue::Point))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAV file of 16-bit samples at 22,050 Hz, with a chunk of odd size before them.
    fn file(channels: u16, samples: &[i16]) -> Vec<u8> {
        let mut data = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0".to_vec();
        data.extend(channels.to_le_bytes());
        data.extend(22_050u32.to_le_bytes());
        data.extend([0, 0, 0, 0, 2, 0, 16, 0]);
        data.extend(b"LIST\x01\0\0\0x\0data");
        data.extend((2 * samples.len() as u32).to_le_bytes());
        data.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        data
    }

    #[test]
    fn reads_a_wave() {
        let data = file(1, &[0, 16384, -32768]);
        assert_eq!(wave(&data), Some(Sound { rate: 22_050, samples: vec![0.0, 0.5, -1.0] }));
        assert_eq!(wave(&data[..data.len() - 1]), None, "cut short");
        assert_eq!(wave(&file(2, &[0, 0])), None, "two channels");
    }

    #[test]
    fn resamples_a_tone() {
        let tone = |rate: u32| (0..rate / 10).map(|i| (f64::from(i) / f64::from(rate) * 1000.0 * std::f64::consts::TAU).sin() as f32).collect::<Vec<f32>>();
        let sound = Sound { rate: 22_050, samples: tone(22_050) };
        for rate in [48_000, 44_100, 16_000] {
            let (out, wanted) = (resampled(&sound, rate), tone(rate));
            assert_eq!(out.len(), wanted.len());
            // The ends lack samples on one side.
            let middle = 100..out.len() - 100;
            let most = out[middle.clone()].iter().zip(&wanted[middle]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(most < 0.01, "{rate}: {most}");
        }
        assert_eq!(resampled(&sound, 22_050), sound.samples);
    }

    #[test]
    fn mixes_voices_over_each_other() {
        let voice = |samples: &[f32], volume| Voice { samples: Arc::new(samples.to_vec()), at: 0, volume };
        let mut voices = vec![voice(&[0.5, 0.5, 0.5], 1.0), voice(&[0.5, 1.0], 0.5)];
        let mut out = [9.0; 4];
        mix(&mut voices, &mut out, 2);
        assert_eq!((out, voices.len()), ([0.75, 0.75, 1.0, 1.0], 1));
        mix(&mut voices, &mut out, 2);
        assert_eq!((out, voices.len()), ([0.5, 0.5, 0.0, 0.0], 0));
    }

    /// A pass over a button, a greyed out one, a text field, a text, a button and a tick box, one below the other;
    /// its cue.
    fn pass(ctx: &egui::Context, pointed: &mut Option<egui::Id>, events: Vec<egui::Event>) -> Option<Cue> {
        let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(200.0, 300.0)));
        let mut heard = None;
        let _ = ctx.run_ui(egui::RawInput { screen_rect, events, focused: true, ..Default::default() }, |ui| {
            let size = egui::vec2(200.0, 40.0);
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            ui.add_sized(size, egui::Button::new("one"));
            ui.add_enabled_ui(false, |ui| ui.add_sized(size, egui::Button::new("off")));
            ui.add_sized(size, egui::TextEdit::singleline(&mut String::new()));
            ui.add_sized(size, egui::Label::new("text"));
            ui.add_sized(size, egui::Button::new("two"));
            ui.add_sized(size, egui::Checkbox::new(&mut false, "tick"));
            heard = heard.or(cue(ui.ctx(), pointed));
        });
        heard
    }

    #[test]
    fn cues_as_the_main_menu_does() {
        use egui::{Event, Key, Modifiers, PointerButton, pos2};
        let (ctx, mut pointed) = (egui::Context::default(), None);
        let mut act = |events: Vec<Event>| pass(&ctx, &mut pointed, events);
        let to = |y: f32| vec![Event::PointerMoved(pos2(100.0, y))];
        let press = |y: f32, pressed: bool| vec![Event::PointerButton { pos: pos2(100.0, y), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }];
        act(vec![]);
        act(to(299.0));
        act(to(298.0));
        assert_eq!(act(to(20.0)), Some(Cue::Point), "onto another button");
        assert_eq!(act(to(25.0)), None, "still on it");
        assert_eq!([act(press(25.0, true)), act(press(25.0, false))], [None, Some(Cue::Choose)], "a click");
        assert_eq!(act(vec![]), None, "once");
        assert_eq!(act(to(60.0)), None, "greyed out");
        assert_eq!([act(press(60.0, true)), act(press(60.0, false))], [None, None], "greyed out");
        assert_eq!(act(to(100.0)), None, "a text field");
        assert_eq!([act(press(100.0, true)), act(press(100.0, false))], [None, None], "a text field");
        assert_eq!(act(to(140.0)), None, "a text");
        assert_eq!([act(press(140.0, true)), act(press(140.0, false))], [None, None], "a text");
        assert_eq!(act(to(20.0)), None, "back on the last one");
        assert_eq!(act(to(180.0)), Some(Cue::Point), "onto another button");
        assert_eq!(act(to(220.0)), Some(Cue::Point), "onto a tick box");
        assert_eq!([act(press(220.0, true)), act(press(220.0, false))], [None, Some(Cue::Tick)], "a tick box");
        act(to(290.0));
        let tab = |key: Key| vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }];
        act(tab(Key::Tab));
        act(vec![]);
        assert_eq!(act(tab(Key::Enter)), Some(Cue::Choose), "Enter on the one with the focus");
    }

    #[test]
    fn refuses_a_folder_without_the_sounds() {
        assert!(read(Path::new("/nowhere")).unwrap_err().contains("sound.dat"));
    }
}
