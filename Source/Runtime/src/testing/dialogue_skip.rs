//! `--skip-dialogues`: every dialogue moves on by itself after a short look at each line, so a
//! repro or test run doesn't wait for the speech or for clicks.
//!
//! The game's own way on is `dialogue_next` (`f_004593c0`): a left click calls it, and so does
//! the speech timer `dialogue_tick` (`f_00459a20`) once a part's share of the speech is over. The
//! timer runs once a tick both for a whole dialogue (a location's or a battle's, from its update)
//! and for a cutscene's page (`DIALOG_DISPLAY`, from the scriptlet's wait), so the hook on it
//! covers both: after the game's own tick, a part shown for `SHOWN_TICKS` gets `dialogue_next`, as
//! the timer itself would. A line without speech, or with speech off, goes the same way.

use bridge::Flow;
use bridge::dialogue::{DialogueMode, dialogue_next, dialogue_tick};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// --skip-dialogues.
pub static SKIP_DIALOGUES: AtomicBool = AtomicBool::new(false);

/// How long each part of a line is shown: half a second (the game runs 30 ticks a second).
const SHOWN_TICKS: u32 = 15;

/// The part being shown (its dialogue, line and part) and the ticks it has been shown.
static SHOWN: Mutex<Option<(DialogueMode, i32, i32, u32)>> = Mutex::new(None);

/// Hook on `dialogue_tick`: the game's timer, then the next part once this one has had its time.
pub fn tick(this: DialogueMode) -> Flow<bool> {
    if !SKIP_DIALOGUES.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    if dialogue_tick::original(this) {
        return Flow::Done(true);
    }
    let (line, part) = (this.line().get(), this.part().get());
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    let ticks = match *shown {
        Some((dialogue, l, p, ticks)) if dialogue == this && l == line && p == part => ticks + 1,
        _ => 1,
    };
    if ticks < SHOWN_TICKS {
        *shown = Some((this, line, part, ticks));
        return Flow::Done(false);
    }
    *shown = None;
    let (lines, speech) = (this.line_count().get(), this.speech_seconds().get());
    eprintln!("gorky17: dialogue skipped: line {} of {lines}, part {}, speech {speech:.1} s", line + 1, part + 1);
    Flow::Done(dialogue_next(this))
}
