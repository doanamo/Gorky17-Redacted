//! enemy_turn.rs: shorter pauses in the enemies' turn. The game waits on fixed countdowns
//! between the enemies' actions; each one it sets is cut to a share of its length (a third by
//! default; the pause before the next enemy removed, and so is the Invisible's wait once it has
//! faded out after its attack). Walking, attacks and their animations keep their own timing.
//!
//! **The original** (`RUNTIME.md`, "Enemy turn pauses"): the enemy turn mode's update
//! (`enemy_turn_mode_update` `f_00454c80`, once per tick) runs the turn's controller
//! (`enemy_turn_update` `f_00498650`), which waits while these countdowns run:
//! - the turn's start: 80 ticks (the "Enemy Turn" text), and 90 after each time bomb or Incubus mine
//!   that explodes then;
//! - after an enemy whose plan ends in an attack, before the next enemy: 80 ticks;
//! - after each start- or end-of-turn effect shown on a unit: 60 ticks;
//! - the acting enemy's own countdown, for its action queue's wait actions before an attack:
//!   15 ticks, then 45 with the camera on the attacker and the target;
//! - the Invisible's attack (`attack_queue_steps`, class 0x78) ends with its fade-out and a wait
//!   of 80 ticks in its own queue, which the turn waits for: the fade is over in about 17 ticks,
//!   and nothing shows for the rest.
//!
//! **The hook** (`replace` on `enemy_turn_mode_update`, the original always runs after it):
//! each tick, a countdown that has gone up since the last tick was just set, and is cut to the
//! share (at least 1 tick unless the share is 0). The acting enemy's counter (the attacking
//! one's while several enemies' plans play, enemy_moves.rs) is cut only while its current action
//! is one of the two waits. The Invisible's wait after its fade-out is a pause after an attacking
//! enemy: it ends once it has run the gap's share and the body is unseen (opacity 0), at once by
//! default. `--enemy-pauses PERCENT` sets the share, `--enemy-gap PERCENT` the
//! share of the pause after an attacking enemy (before the next one starts); 100 keeps the
//! original lengths.

use bridge::battle::{self, ACTION_WAIT_BEFORE_ATTACK, ACTION_WAIT_SHOWING_TARGET};
use bridge::characters::{ACTION_DRAW_STATE, ACTION_END_STATE, ACTION_QUEUE_LENGTH, ACTION_WAIT, Character};
use bridge::{Flow, Var};
use std::sync::Mutex;

/// A countdown and the value it had after the last tick's check.
type Seen = Option<(Var<i32>, i32)>;

/// Per countdown: what it was after the last tick.
static SEEN: Mutex<[Seen; 4]> = Mutex::new([None; 4]);

/// The wait after a fade-out under way: its index in the queue and its ticks when it started.
static FADED_WAIT: Mutex<Option<(Character, u32, i32)>> = Mutex::new(None);

/// Hook on `enemy_turn_mode_update`: cuts the countdowns set since the last tick. Always lets
/// the original run.
pub fn update() -> Flow<u32> {
    let (share, gap) = (crate::state().enemy_pauses, crate::state().enemy_gap);
    if share >= 100 && gap >= 100 {
        return Flow::RunOriginal;
    }
    let mut seen = SEEN.lock().unwrap();
    shorten(&mut seen[0], battle::ENEMY_TURN_START_WAIT, share, true, "turn start");
    shorten(&mut seen[1], battle::ENEMY_TURN_AFTER_ATTACK_WAIT, gap, true, "before the next enemy");
    shorten(&mut seen[2], battle::ENEMY_TURN_EFFECT_WAIT, share, true, "effect");
    // The enemy whose attack plays (several enemies' plans may play at once, enemy_moves.rs),
    // else the acting one.
    if let Some(enemy) = super::enemy_moves::attacking().or_else(|| battle::ACTING_ENEMY.get()) {
        let kind = enemy.action().get().map_or(0, |action| action.kind().get());
        let waiting = kind == ACTION_WAIT_BEFORE_ATTACK || kind == ACTION_WAIT_SHOWING_TARGET;
        let what = if kind == ACTION_WAIT_SHOWING_TARGET { "showing the target" } else { "before an attack" };
        shorten(&mut seen[3], enemy.action_wait(), share, waiting, what);
        end_faded_wait(enemy.character(), gap);
    }
    Flow::RunOriginal
}

/// Ends the wait after a fade-out (`ACTION_DRAW_STATE`, `ACTION_WAIT`, `ACTION_END_STATE` in the
/// queue: the Invisible's attack) once `share` percent of it (the gap after an attack) has run
/// and the body is unseen.
fn end_faded_wait(character: Character, share: u32) {
    let mut faded = FADED_WAIT.lock().unwrap();
    let next = character.queue_read().get() % ACTION_QUEUE_LENGTH;
    let index = (next + ACTION_QUEUE_LENGTH - 1) % ACTION_QUEUE_LENGTH;
    let current = character.action().get().filter(|&current| {
        current == character.queued(index)
            && current.kind().get() == ACTION_WAIT
            && character.queued(index + ACTION_QUEUE_LENGTH - 1).kind().get() == ACTION_DRAW_STATE
            && next != character.queue_write().get() % ACTION_QUEUE_LENGTH
            && character.queued(next).kind().get() == ACTION_END_STATE
    });
    let Some(current) = current else {
        *faded = None;
        return;
    };
    let count = current.count().get();
    let start = match *faded {
        Some((c, i, start)) if c == character && i == index => start,
        _ => count,
    };
    *faded = Some((character, index, start));
    let run = start - count;
    if share < 100 && count > 1 && character.opacity().get() == 0 && run as i64 * 100 >= start as i64 * share as i64 {
        current.count().set(1);
        eprintln!("gorky17: enemy turn: pause after fading out {start} -> {} ticks", run + 1);
    }
}

/// Cuts `countdown` to `share` percent when it has gone up since the last check (or is new) and
/// `allowed`.
fn shorten(seen: &mut Seen, countdown: Var<i32>, share: u32, allowed: bool, what: &str) {
    let mut value = countdown.get();
    let set = match *seen {
        Some((last, last_value)) => last != countdown || value > last_value,
        None => true,
    };
    if set && allowed && value > 1 && share < 100 {
        let cut = if share == 0 { 0 } else { ((value as i64 * share as i64 + 99) / 100).max(1) as i32 };
        countdown.set(cut);
        eprintln!("gorky17: enemy turn: pause {what} {value} -> {cut} ticks");
        value = cut;
    }
    *seen = Some((countdown, value));
}
