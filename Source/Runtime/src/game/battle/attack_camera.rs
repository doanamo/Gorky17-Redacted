//! attack_camera.rs: the camera shows a boss's attack where it lands. Off:
//! `--no-fix-boss-attack-camera`.
//!
//! **The original** (`Runtime/EnemyTurns.md`, "The camera on an attack"): while an enemy's attack
//! shows, `enemy_turn_camera` eases the camera between the enemy and the square it attacks
//! (`ENEMY_CAMERA_TARGET_X`, `_Y`), which the enemy's commit sets from its plan. The Schizo's
//! (the Mutated Dobrovsky) and the Puppet's commits of their own never set it, so their attacks
//! are framed with whatever square was left there: (0, 0), the map's top corner, in a battle
//! where no other enemy has attacked yet, pulling the camera to the room's top middle.
//!
//! **The hook** (`enemy_plan`, after the plan and its commit): a unit whose class commits its own
//! way (`Unit::commits_own_way`) and whose plan attacks gets the plan's target square
//! (`PLAN_TARGET_X`, `_Y`), as `enemy_plan_commit` sets it; the Messiah's commit sets the same.

use bridge::battle::{self, Unit};

/// After `enemy_plan` (hooks.rs): the camera's target square for an enemy whose own commit does
/// not set it.
pub fn planned(unit: Unit) {
    if !crate::state().boss_attack_camera || !unit.commits_own_way() || battle::PLAN_ATTACK.get().is_none() {
        return;
    }
    battle::ENEMY_CAMERA_TARGET_X.set(battle::PLAN_TARGET_X.get());
    battle::ENEMY_CAMERA_TARGET_Y.set(battle::PLAN_TARGET_Y.get());
}
