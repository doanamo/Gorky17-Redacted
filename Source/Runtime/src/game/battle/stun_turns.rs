//! stun_turns.rs: the player's stunning weapons stun a boss (or, opt-in, every enemy) for one
//! turn. A dart, a stun grenade, the stun gun (tranquilized) or the liquid nitrogen thrower
//! (frozen, which also makes the enemy take more damage) hit in the player's turn make it miss
//! only its next turn, so stunning sets up the team's attacks instead of taking it out of the
//! fight.
//!
//! **The original** (`Runtime/Interface.md`, "States and the status label"): `fighter_start_state` sets a
//! fixed count of turns, 2 for frozen and tranquilized (3 in the enemies' turn); the weapon's
//! `effect_time` is not read. A fighter misses its side's turns while the count is above 0, and
//! the count goes down at the end of its own side's turn, so an enemy stunned in the player's
//! turn misses its next two turns. A hero stunned in the player's turn would miss one (its count
//! goes down as the player's turn ends; not checked in a run).
//!
//! **The hook** (`replace` on `fighter_start_state`): when it starts frozen or tranquilized on
//! an enemy in the player's turn, the count is set to 1 if the switches below cover it. Heroes, and states started in the
//! enemies' turn (the enemies' own weapons), keep the original's counts. Any stun started on a
//! fighter that is not a hero then goes to stun_resistance.rs, which shares this hook. By
//! default only the bosses' stuns are cut (enemy_health.rs notes the bosses at the battle's
//! start; `--no-short-boss-stuns` leaves them); the opt-in `--short-stuns` cuts every enemy's.

use bridge::battle::ENEMY_TURN_RUNNING;
use bridge::characters::Character;
use bridge::heroes::{STATE_FROZEN, STATE_TRANQUILIZED, fighter_start_state};
use bridge::{Flow, place};

/// Hook on `fighter_start_state`: nothing for a stun the enemy resists, else the state started,
/// then one turn for a stunned boss (every enemy with `--short-stuns`), and the stun noted for its
/// resistance (stun_resistance.rs).
pub fn start(target: Character, kind: u32, attacker: u32) -> Flow<u32> {
    let state = crate::state();
    if !(state.short_stuns || state.short_boss_stuns || state.stun_resistance) || !matches!(kind, STATE_FROZEN | STATE_TRANQUILIZED) {
        return Flow::RunOriginal;
    }
    if super::stun_resistance::resisted_start(target, kind) {
        return Flow::Done(0);
    }
    let started = fighter_start_state::original(target, kind, attacker);
    if started == 0 || target.object().is_hero_class() {
        return Flow::Done(started);
    }
    let short = state.short_stuns || (state.short_boss_stuns && super::enemy_health::is_boss(target));
    if short && ENEMY_TURN_RUNNING.get() == 0 {
        let (count, what) = if kind == STATE_FROZEN { (target.frozen(), "frozen") } else { (target.tranquilized(), "tranquilized") };
        let boss = if state.short_stuns { "" } else { " (boss)" };
        eprintln!("gorky17: stun turns: {:x}{boss} {what} {} -> 1 turn", place(target), count.get());
        count.set(1);
    }
    super::stun_resistance::stunned(target, kind);
    Flow::Done(started)
}
