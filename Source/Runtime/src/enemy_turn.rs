//! enemy_turn.rs: shorter pauses in the enemies' turn. The game waits on fixed countdowns
//! between the enemies' actions; each one it sets is cut to a share of its length (a third by
//! default; the pause before the next enemy removed). Walking, attacks and their animations keep
//! their own timing.
//!
//! **The original** (`RUNTIME.md`, "Enemy turn pauses"): the enemy turn mode's update
//! (`enemy_turn_mode_update` `f_00454c80`, once per tick) runs the turn's controller
//! (`enemy_turn_update` `f_00498650`), which waits while these countdowns run:
//! - 0x6c4ea0: 80 ticks at the turn's start (the "Enemy Turn" text), 90 after a spawning
//!   unit's turn;
//! - 0x6c4ea4: 80 ticks after an enemy whose plan ends in an attack, before the next enemy;
//! - 0x6c4ebc: 60 ticks after each start- or end-of-turn effect shown on a unit;
//! - the acting enemy's 0x32bc: its action queue's wait actions before an attack, kind 0x32
//!   (15 ticks) then kind 0x33 (45 ticks, the camera on the attacker and the target).
//!
//! **The hook** (`replace` on `enemy_turn_mode_update`, the original always runs after it):
//! each tick, a countdown that has gone up since the last tick was just set, and is cut to the
//! share (at least 1 tick unless the share is 0). The acting enemy's counter is cut only while its current action is
//! one of the two waits. `--enemy-pauses PERCENT` sets the share, `--enemy-gap PERCENT` the
//! share of the pause after an attacking enemy (before the next one starts);
//! `--original-enemy-pauses` keeps the original lengths.

use crate::cpu::{Cpu, rd32, wr32};
use std::sync::Mutex;

pub const ENEMY_TURN_MODE_UPDATE: u32 = 0x0045_4c80;

/// Ticks before the turn's first enemy (and after a spawning unit's turn).
const START_WAIT: u32 = 0x006c_4ea0;
/// Ticks after an attacking enemy, before the next one.
const AFTER_ATTACK_WAIT: u32 = 0x006c_4ea4;
/// Ticks after an effect shown on a unit at the turn's start or end.
const EFFECT_WAIT: u32 = 0x006c_4ebc;
/// The enemy acting now (0 between enemies).
const ACTING: u32 = 0x006c_4e8c;
/// A unit's current action (pointer; its first word is the kind).
const ACTION: u32 = 0x0002_4568;
/// A unit's countdown for the wait actions.
const ACTION_WAIT: u32 = 0x32bc;
/// The wait actions an enemy queues before attacking.
const WAIT_SHORT: u32 = 0x32;
const WAIT_TARGET: u32 = 0x33;

/// Per countdown: its address and the value it had after the last tick's check.
static SEEN: Mutex<[(u32, i32); 4]> = Mutex::new([(0, 0); 4]);

/// Hook on `enemy_turn_mode_update`: cuts the countdowns set since the last tick. Always lets
/// the original run.
pub fn update(_c: &mut Cpu) -> bool {
    let (share, gap) = (crate::state().enemy_pauses, crate::state().enemy_gap);
    if share >= 100 && gap >= 100 {
        return false;
    }
    let mut seen = SEEN.lock().unwrap();
    shorten(&mut seen[0], START_WAIT, share, true, "turn start");
    shorten(&mut seen[1], AFTER_ATTACK_WAIT, gap, true, "before the next enemy");
    shorten(&mut seen[2], EFFECT_WAIT, share, true, "effect");
    let unit = rd32(ACTING);
    if unit != 0 {
        let action = rd32(unit + ACTION);
        let kind = if action != 0 { rd32(action) } else { 0 };
        let waiting = kind == WAIT_SHORT || kind == WAIT_TARGET;
        shorten(&mut seen[3], unit + ACTION_WAIT, share, waiting, if kind == WAIT_TARGET { "showing the target" } else { "before an attack" });
    }
    false
}

/// Cuts the countdown at `address` to `share` percent when it has gone up since the last check
/// (or is new) and `allowed`.
fn shorten(seen: &mut (u32, i32), address: u32, share: u32, allowed: bool, what: &str) {
    let mut value = rd32(address) as i32;
    let set = seen.0 != address || value > seen.1;
    if set && allowed && value > 1 && share < 100 {
        let cut = if share == 0 { 0 } else { ((value as i64 * share as i64 + 99) / 100).max(1) as i32 };
        wr32(address, cut as u32);
        eprintln!("gorky17: enemy turn: pause {what} {value} -> {cut} ticks");
        value = cut;
    }
    *seen = (address, value);
}
