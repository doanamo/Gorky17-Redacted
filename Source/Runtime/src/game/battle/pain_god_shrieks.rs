//! pain_god_shrieks.rs: the Pain Gods shriek now and then, not all the time, and more quietly.
//!
//! **The original** (`Runtime/Sound.md`, "The Pain Gods' shriek"): each Pain God shrieks with one
//! of its idle animations, at full volume. Several of them shriek without a pause.
//!
//! **How:** the shriek has a sound file of its own, which no other animation plays. Where the
//! game starts a sound (`sound_slot_play`), a shriek is left out until a gap after the last one heard
//! is over, whichever Pain God it came from; the animation plays on without it. Each gap is drawn
//! anew (`GAPS`): with many Pain Gods one is always ready to shriek, so a fixed one would make a
//! rhythm. One that starts is given `VOLUME`. The game keeps a sound's given volume but puts the
//! one from its place over it, at the start and at every update, so that one is lowered for the
//! shriek's slot (`lower`).
//!
//! Off: `--no-quieter-pain-gods`.

use bridge::sound::{SOUND_SLOTS, sound_slot_play};
use bridge::world::Point;
use bridge::{Flow, GameStr, Var, program};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

/// The setting `quieter-pain-gods`.
pub static ENABLED: AtomicBool = AtomicBool::new(false);

const SHRIEK: &[u8] = b"pain_idle.wav";
/// From one shriek's start to the next one's at the least, in ticks (30 a second): 3 to 7 seconds.
const GAPS: std::ops::RangeInclusive<u32> = 90..=210;
/// A shriek's volume, a share of the original's. Every other sound is given 1.
const VOLUME: f32 = 0.5;

/// A shriek is being started: its slot isn't known yet.
static STARTING: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Option<Shriek>> = Mutex::new(None);
/// The gaps' random numbers, apart from the game's: those decide the battle, and replays need them.
static SEED: AtomicU32 = AtomicU32::new(1);

/// The last shriek heard.
#[derive(Clone, Copy)]
struct Shriek {
    slot: u32,
    /// The tick it started at.
    at: u32,
    /// The ticks from then until the next one may be heard.
    gap: u32,
}

/// Hook on `sound_slot_play`.
pub fn play(name: GameStr, place: Var<f32>, volume: f32) -> Flow<i32> {
    if !ENABLED.load(Relaxed) || !name.eq_ignore_ascii_case(SHRIEK) {
        return Flow::RunOriginal;
    }
    let now = program::TICKS.get();
    // The ticks begin again with each location: a later tick of the last one is long ago.
    let last = *LAST.lock().unwrap();
    if last.is_some_and(|last| now.wrapping_sub(last.at) < last.gap) {
        log(now, "left out");
        return Flow::Done(-1);
    }
    STARTING.store(true, Relaxed);
    let slot = sound_slot_play::original(name, place, volume * VOLUME);
    STARTING.store(false, Relaxed);
    // One too far away to be heard starts no sound, and the next may be heard.
    let heard = u32::try_from(slot).ok().filter(|&slot| SOUND_SLOTS.slot(slot).sound().get() != 0);
    if let Some(slot) = heard {
        *LAST.lock().unwrap() = Some(Shriek { slot, at: now, gap: next_gap() });
    }
    log(now, if heard.is_some() { "heard" } else { "too far away" });
    Flow::Done(slot)
}

/// A gap from `GAPS`, each as likely (the C runtime's rand, with a seed of its own).
fn next_gap() -> u32 {
    let seed = SEED.load(Relaxed).wrapping_mul(214_013).wrapping_add(2_531_011);
    SEED.store(seed, Relaxed);
    GAPS.start() + ((seed >> 16) & 0x7fff) % (GAPS.end() - GAPS.start() + 1)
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
    LAST.lock().unwrap().is_some_and(|last| {
        let slot = SOUND_SLOTS.slot(last.slot);
        slot.place() == place && slot.volume().get() == VOLUME
    })
}

fn log(tick: u32, what: &str) {
    if crate::state().trace_game {
        eprintln!("gorky17: Pain God's shriek at tick {tick}: {what}");
    }
}
