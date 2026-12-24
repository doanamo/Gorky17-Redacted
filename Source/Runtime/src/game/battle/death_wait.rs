//! death_wait.rs: the enemies' turn goes on once a unit that died there has played its death
//! animation, instead of waiting for its body to fade out.
//!
//! **The original** (`Runtime/EnemyTurns.md`, "Deaths in the enemies' turn"): the effect phases of
//! `enemy_turn_update` (`f_00498650`: the start-of-turn effects on the enemies, the end-of-turn
//! ones on the heroes) show each effect on a unit (ACTING_ENEMY) and wait while that unit is
//! dead (`Unit::away`). Only `fighter_tick` (`f_0048e970`) clears it, when the body's fade-out has
//! ended, so a unit that a poison or a fire kills holds the turn through its death animation,
//! the actor_fade_delay wait and the whole fade.
//!
//! **The hook** (called first from the hook on `enemy_turn_mode_update`, which lets the original
//! run after it): when ACTING_ENEMY is dead and its death animation is over (its action is the
//! wait before `ACTION_START_FADE`, the fade has started, or nothing is left in its queue), it is
//! cleared, as the original clears it at the fade's end. The body goes on waiting and fading
//! while the turn moves on. `--no-skip-death-wait` keeps the original.

use bridge::battle;
use bridge::characters::{Character, ACTION_START_FADE, ACTION_WAIT};

/// Before `enemy_turn_update`: lets go of a dead ACTING_ENEMY whose death animation is over.
pub fn release() {
    if crate::state().original_death_wait {
        return;
    }
    let Some(unit) = battle::ACTING_ENEMY.get() else { return };
    if unit.away().get() == 0 || !death_animation_over(unit.character()) {
        return;
    }
    battle::ACTING_ENEMY.set(None);
    eprintln!("gorky17: death wait: {} fallen, the turn goes on", unit.object().name_text());
}

/// Whether a dead character's death animation is over: its current step is the wait before
/// the fade (`character_die`'s queue), the fade has started, or it has nothing left to do.
fn death_animation_over(this: Character) -> bool {
    if this.fading().get() != 0 {
        return true;
    }
    let next = this.queue_read().get();
    let queue_empty = next == this.queue_write().get();
    match this.action().get_checked() {
        Some(step) => step.kind().get() == ACTION_WAIT && !queue_empty && this.queued(next).kind().get() == ACTION_START_FADE,
        None => queue_empty,
    }
}
