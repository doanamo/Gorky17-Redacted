//! pain_god_shrieks.rs: the Pain Gods shriek now and then, not all the time, and more quietly.
//!
//! **The original** (`Runtime/Sound.md`, "The Pain Gods' shriek"): each Pain God shrieks with one
//! of its idle animations, at full volume. Several of them shriek without a pause.
//!
//! **How:** the shriek has a sound file of its own, which no other animation plays. Where the
//! game starts a sound (`sound_slot_play`), a shriek is left out while the last one heard is less
//! than `GAP` ago, whichever Pain God it came from; the animation plays on without it. One that
//! starts is given `VOLUME`. The game keeps a sound's given volume but puts the one from its place
//! over it, at the start and at every update, so that one is lowered for the shriek's slot
//! (`lower`).
//!
//! Off: `--no-quieter-pain-gods`.

use bridge::sound::{SOUND_SLOTS, sound_slot_play};
use bridge::world::Point;
use bridge::{Flow, GameStr, Var, program};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The setting `quieter-pain-gods`.
pub static ENABLED: AtomicBool = AtomicBool::new(false);

const SHRIEK: &[u8] = b"pain_idle.wav";
/// From one shriek's start to the next one's, in ticks (30 a second): 4 seconds.
const GAP: u32 = 120;
/// A shriek's volume, a share of the original's. Every other sound is given 1.
const VOLUME: f32 = 0.5;

/// A shriek is being started: its slot isn't known yet.
static STARTING: AtomicBool = AtomicBool::new(false);
/// The last shriek heard: its slot and the tick it started at.
static LAST: Mutex<Option<(u32, u32)>> = Mutex::new(None);

/// Hook on `sound_slot_play`.
pub fn play(name: GameStr, place: Var<f32>, volume: f32) -> Flow<i32> {
    if !ENABLED.load(Relaxed) || !name.eq_ignore_ascii_case(SHRIEK) {
        return Flow::RunOriginal;
    }
    let now = program::TICKS.get();
    // The ticks begin again with each location: a later tick of the last one is long ago.
    let since = LAST.lock().unwrap().map(|(_, at)| now.wrapping_sub(at));
    if since.is_some_and(|since| since < GAP) {
        log(now, "left out");
        return Flow::Done(-1);
    }
    STARTING.store(true, Relaxed);
    let slot = sound_slot_play::original(name, place, volume * VOLUME);
    STARTING.store(false, Relaxed);
    // One too far away to be heard starts no sound, and the next may be heard.
    let heard = u32::try_from(slot).ok().filter(|&slot| SOUND_SLOTS.slot(slot).sound().get() != 0);
    if let Some(slot) = heard {
        *LAST.lock().unwrap() = Some((slot, now));
    }
    log(now, if heard.is_some() { "heard" } else { "too far away" });
    Flow::Done(slot)
}

/// After `sound_place_volume_pan` has set the volume of the sound at `place`: a shriek's is lowered.
pub fn lower(place: Point, volume: Var<f32>) {
    if STARTING.load(Relaxed) || is_shriek(place) {
        volume.set(volume.get() * VOLUME);
    }
}

/// Whether `place` is that of the slot the last shriek started in, which still holds it: another
/// sound started there since has a volume of its own.
fn is_shriek(place: Point) -> bool {
    LAST.lock().unwrap().is_some_and(|(slot, _)| {
        let slot = SOUND_SLOTS.slot(slot);
        slot.place() == place && slot.volume().get() == VOLUME
    })
}

fn log(tick: u32, what: &str) {
    if crate::state().trace_game {
        eprintln!("gorky17: Pain God's shriek at tick {tick}: {what}");
    }
}
