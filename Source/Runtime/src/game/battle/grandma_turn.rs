//! grandma_turn.rs: Grandma's children dying during the enemies' turn (or after Grandma is dead)
//! no longer restarts the enemies' turn. Off: `--no-fix-grandma-turn`.
//!
//! **The original** (`Runtime/EnemyTurns.md`, "Deaths in the enemies' turn"): a Grandma Child's
//! death (`grandma_child_die`) looks up `"grandma"` and calls `grandma_child_died` with the
//! child's last direct attacker. That sets Grandma's vengeance target (`Grandma::target`, which
//! `grandma_plan_score` targets exclusively) and unconditionally calls `end_turn_button`. During
//! the heroes' turn that immediately ends the turn so Grandma retaliates; during the enemies'
//! turn (fire, poison, explosions or counter-attacks) it switches the current mode back to
//! `END_TURN_MODE`, so the next tick re-runs the heroes' end-of-turn cleanup, shows "Enemy Turn"
//! again and calls `enemy_turn_start` anew (restarting the start-of-turn pause, resetting
//! `effects_done` and `acted`, and ticking down hero statuses and bomb timers again). It also
//! ends the heroes' turn if Grandma is already dead (`away` set) while her body is still fading.
//!
//! **The hook** (`replace` on `grandma_child_died`): when the enemies' turn is already running
//! or Grandma is already dead, sets her target without calling `end_turn_button`.

use bridge::Flow;
use bridge::battle::{self, Grandma, Unit};

/// Hook on `grandma_child_died`: keeps the current turn when the enemies' turn is already
/// running or Grandma is already dead, while still setting her target.
pub fn child_died(grandma: Grandma, killer: Option<Unit>) -> Flow<()> {
    if !crate::state().grandma_turn {
        return Flow::RunOriginal;
    }
    let enemy_turn = battle::ENEMY_TURN_RUNNING.get() != 0;
    let grandma_dead = grandma.as_unit().away().get() != 0;
    if !enemy_turn && !grandma_dead {
        return Flow::RunOriginal;
    }
    grandma.target().set(killer);
    let why = if enemy_turn { "the enemies' turn is already running" } else { "grandma is already dead" };
    eprintln!("gorky17: grandma turn: child died while {why}, keeping the turn");
    Flow::Done(())
}
