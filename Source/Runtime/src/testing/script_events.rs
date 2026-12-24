//! What an input script (`--input`) can wait for, so that a test acts as soon as the game lets it
//! and doesn't depend on how long a dialogue's speech or an enemies' turn takes:
//!
//! - `wait turn`: the heroes' next turn starts (battle_replay.rs' tracker) after the action before
//!   the wait. A turn that had already started when that action was made doesn't count.
//! - `wait ready`: the game takes the player's input: in a battle its normal mode in the heroes'
//!   turn with no unit acting (not while aiming, nor once the battle is won), elsewhere where the
//!   Escape menu offers "save" (not in a dialogue or cutscene). Not before `SETTLE` frames after the last action, which needs
//!   a tick or two to show.
//!
//! The location's tick (`tick`) looks at the game; the script (user32.rs) asks here between frames.

use crate::platform::input::Event;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Frames after an action before `ready` can be true again: the game reads a click on its next
/// tick, and the unit starts to act on the one after.
const SETTLE: u32 = 10;
/// The location ticks at least once in this many frames (it draws between ticks); a `ready` seen
/// longer ago is from before a menu or another screen.
const FRESH: u32 = 4;

/// The heroes' turns started so far, in all battles.
static TURNS: AtomicU32 = AtomicU32::new(0);
/// The last frame, plus one, at which the location's tick found the game ready.
static READY_AT: AtomicU32 = AtomicU32::new(0);

/// A heroes' turn starts (battle_replay.rs).
pub fn turn_started() {
    TURNS.fetch_add(1, Relaxed);
}

/// The heroes' turns started so far.
pub fn turns() -> u32 {
    TURNS.load(Relaxed)
}

/// The location's tick, once the turn tracker has run: whether the game is `ready`.
pub fn tick(ready: bool) {
    if ready {
        READY_AT.store(crate::state().ddraw.frames + 1, Relaxed);
    }
}

/// How far a script's waits have got.
#[derive(Default)]
pub struct Waits {
    /// The frame the last wait ended at: the script's frames count from it.
    base: u32,
    /// The frame of the last action, and the turns started by then.
    acted_at: u32,
    acted_turns: u32,
}

impl Waits {
    /// The script's own count of frames.
    pub fn script_frame(&self, frames: u32) -> u32 {
        frames - self.base
    }

    /// An action of the script was made.
    pub fn acted(&mut self, frames: u32) {
        (self.acted_at, self.acted_turns) = (frames, turns());
    }

    /// Whether the event has happened; then the script's frames count from here.
    pub fn over(&mut self, event: Event, frames: u32) -> bool {
        self.over_at(event, frames, turns(), READY_AT.load(Relaxed))
    }

    fn over_at(&mut self, event: Event, frames: u32, turns: u32, ready_at: u32) -> bool {
        let over = match event {
            Event::Turn => turns > self.acted_turns,
            Event::Ready => ready_at > self.acted_at + SETTLE && ready_at + FRESH > frames,
        };
        if over {
            (self.base, self.acted_at, self.acted_turns) = (frames, frames, turns);
        }
        over
    }

    /// The frames since the script's last action or wait (`--quit-after-script`).
    pub fn frames_since(&self, frames: u32) -> u32 {
        frames - self.acted_at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits() {
        let mut w = Waits::default();
        assert!(!w.over_at(Event::Turn, 300, 0, 0));
        assert!(w.over_at(Event::Turn, 870, 1, 0));
        assert_eq!((w.script_frame(870), w.script_frame(880)), (0, 10));
        // The same turn doesn't count twice, the next does.
        assert!(!w.over_at(Event::Turn, 900, 1, 0));
        assert!(w.over_at(Event::Turn, 1200, 2, 0));
        // Ready again only some frames after the last action, and only if seen just now.
        assert!(!w.over_at(Event::Ready, 1205, 2, 1206));
        assert!(!w.over_at(Event::Ready, 1300, 2, 1250));
        assert!(w.over_at(Event::Ready, 1300, 2, 1300));
        assert_eq!(w.frames_since(1330), 30);
    }
}
