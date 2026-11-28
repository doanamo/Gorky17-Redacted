//! stun_turns.rs: the player's stunning weapons stun an enemy for one turn. A dart, a stun
//! grenade, the stun gun (tranquilized) or the liquid nitrogen thrower (frozen, which also makes
//! the enemy take more damage) hit in the player's turn make the enemy miss only its next turn,
//! so stunning sets up the team's attacks instead of taking enemies out of the fight.
//!
//! **The original** (`RUNTIME.md`, "States and the status label"): `fighter_start_state` sets a
//! fixed count of turns, 2 for frozen and tranquilized (3 in the enemies' turn); the weapon's
//! `effect_time` is not read. A fighter misses its side's turns while the count is above 0, and
//! the count goes down at the end of its own side's turn, so an enemy stunned in the player's
//! turn misses its next two turns. A hero stunned in the player's turn would miss one (its count
//! goes down as the player's turn ends; not checked in a run).
//!
//! **The hook** (`replace` on `fighter_start_state`): when it starts frozen or tranquilized on
//! an enemy in the player's turn, the count is set to 1. Heroes, and states started in the
//! enemies' turn (the enemies' own weapons), keep the original's counts. Off:
//! `--original-stun-turns`.

use bridge::battle::ENEMY_TURN_RUNNING;
use bridge::characters::Character;
use bridge::heroes::{STATE_FROZEN, STATE_TRANQUILIZED, fighter_start_state};
use bridge::{Flow, place};

/// Hook on `fighter_start_state`: the state started, then one turn for a stunned enemy.
pub fn start(target: Character, kind: u32, attacker: u32) -> Flow<u32> {
    if !crate::state().short_stuns || !matches!(kind, STATE_FROZEN | STATE_TRANQUILIZED) {
        return Flow::RunOriginal;
    }
    let started = fighter_start_state::original(target, kind, attacker);
    if started != 0 && ENEMY_TURN_RUNNING.get() == 0 && !target.object().is_hero_class() {
        let (count, what) = if kind == STATE_FROZEN { (target.frozen(), "frozen") } else { (target.tranquilized(), "tranquilized") };
        eprintln!("gorky17: stun turns: {:x} {what} {} -> 1 turn", place(target), count.get());
        count.set(1);
    }
    Flow::Done(started)
}
