//! enemy_ai.rs: enemies join the fight. An enemy that cannot attack this turn walks toward the
//! heroes, taking the safest of the squares that bring it closest, instead of keeping out of the
//! heroes' reach; one that can attack somewhere does, even against the odds.
//!
//! **The original** (`RUNTIME.md`, "Enemy AI"): `enemy_plan` searches every path the enemy's
//! walk range allows and scores the square each ends on: the best attack along the path ×
//! aicAttack, minus the heroes' threat on the square (`threat_at`, a sum over the heroes) ×
//! aicDefense, minus the walking distance to the nearest hero × aicPlayerDist when there is no
//! attack. Out of attack range the threat often outweighs many steps of distance, so the enemy
//! keeps away from the fight; an attack whose square is threatened can lose to a safe square too.
//!
//! **The hook** (`replace` on `enemy_plan_commit`, which queues the chosen plan): when the plan
//! has no attack, the game's own search runs again before the plan is queued, with two changes
//! while it runs:
//! - the threat a square counts is capped (`threat_at`), so its penalty is never more than one
//!   square of distance: the enemy goes as near as it can and picks the least threatened of the
//!   squares about as near;
//! - a hero with no way to it (other units in the way, often the other enemies in a passage)
//!   counts the way through the heroes and enemies, as if they will have moved on, plus a small
//!   margin (`grid_cell_free` lets them through while that way is measured), instead of the
//!   original's flat 100, so the enemy closes in behind them; with no way even then (walls,
//!   crates), the straight distance plus a larger margin;
//! - aicAttack is multiplied, so any attack it can make wins over not attacking, the strongest
//!   first.
//!
//! Plans with an attack are kept, as are enemies that guard a point or stand still (aiMode 2
//! and 3), cannot move (moveLock), or that a script sends to points. Off: `--original-enemy-ai`.

use bridge::battle::{self, BattleGrid, Unit};
use bridge::{Flow, place};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// The threat cap while the second search runs; below 0 outside it.
static THREAT_CAP: AtomicI32 = AtomicI32::new(-1);

/// True while a distance is measured through the heroes and enemies.
static THROUGH_UNITS: AtomicBool = AtomicBool::new(false);

/// How much more an attack counts in the second search: enough that any attack outscores the
/// threat and distance of the squares without one.
const ATTACK_BOOST: i32 = 100;

/// What a way through the heroes and enemies counts on top of its length: a square with a free
/// way stays better unless its way is this much longer.
const THROUGH_UNITS_MARGIN: f64 = 2.0;

/// What a hero with no way to it at all counts on top of its straight distance.
const NO_WAY_MARGIN: f64 = 10.0;

/// The game's pause after an enemy whose plan ends in an attack, which `enemy_plan` sets before
/// the commit (80 ticks; enemy_turn.rs cuts it).
const AFTER_ATTACK_WAIT: i32 = 80;

/// Hook on `enemy_plan_commit`: a second search when the plan has no attack. Always lets the
/// original queue the plan.
pub fn commit(unit: Unit) -> Flow<()> {
    if !crate::state().aggressive_enemies || battle::PLAN_ATTACK.get().is_some() || heading_to_points(unit) {
        return Flow::RunOriginal;
    }
    let (Some(mode), Some(attack), Some(defense), Some(distance), Some(move_lock), Some(walk)) = (
        unit.ai_mode().get_checked(),
        unit.ai_attack().get_checked(),
        unit.ai_defense().get_checked(),
        unit.ai_player_distance().get_checked(),
        unit.move_lock().get_checked(),
        unit.walk_range().get_checked(),
    ) else {
        return Flow::RunOriginal;
    };
    if !matches!(mode.get(), 0 | 1) || move_lock.get() != 0 {
        return Flow::RunOriginal;
    }
    let first = battle::plan_snapshot();
    let first_end = battle::plan_square(battle::PLAN_LENGTH.get() - 1);

    // One square of distance is worth aicPlayerDist; the threat may cost at most that.
    let (defense, distance) = (defense.get(), distance.get().max(0));
    THREAT_CAP.store(if defense > 0 { distance / defense } else { i32::MAX }, Ordering::Relaxed);
    let attack_weight = attack.get();
    attack.set(attack_weight.max(1).saturating_mul(ATTACK_BOOST));
    battle::PLAN_SCORE.set(i32::MIN);
    let (x, y) = (unit.grid_x().get(), unit.grid_y().get());
    battle::enemy_plan_step(unit, 0, x, y, walk.get() as f32, 0, 0, 0, 0, 0);
    battle::unit_grid_move(unit, x, y, 0);
    attack.set(attack_weight);
    THREAT_CAP.store(-1, Ordering::Relaxed);

    if battle::PLAN_SCORE.get() == i32::MIN {
        first.restore();
        return Flow::RunOriginal;
    }
    let length = battle::PLAN_LENGTH.get();
    let attacks = battle::PLAN_ATTACK.get().is_some();
    if attacks && battle::PLAN_ATTACK_STEP.get() == length - 1 {
        battle::ENEMY_TURN_AFTER_ATTACK_WAIT.set(AFTER_ATTACK_WAIT);
    }
    eprintln!(
        "gorky17: enemy ai: {:x} from ({x}, {y}): ({}, {}) without an attack -> ({}, {}){}",
        place(unit),
        first_end.0,
        first_end.1,
        battle::plan_square(length - 1).0,
        battle::plan_square(length - 1).1,
        if attacks { " with an attack" } else { "" }
    );
    Flow::RunOriginal
}

/// A script sends the enemy to points (the planner then pulls it there above all).
fn heading_to_points(unit: Unit) -> bool {
    unit.heading_to_points().get() != 0 && battle::GOAL_POINT_COUNT.get() > 0
}

/// Hook on `path_distance`: in the second search, no way counts the way through the heroes and
/// enemies plus `THROUGH_UNITS_MARGIN`, else the straight distance (1.0 straight, 1.5 diagonal)
/// plus `NO_WAY_MARGIN`.
pub fn distance(unit: Unit, x: i32, y: i32, target_x: i32, target_y: i32) -> Flow<f64> {
    if THREAT_CAP.load(Ordering::Relaxed) < 0 {
        return Flow::RunOriginal;
    }
    let walked = battle::path_distance::original(unit, x, y, target_x, target_y);
    if walked >= 0.0 {
        return Flow::Done(walked);
    }
    THROUGH_UNITS.store(true, Ordering::Relaxed);
    let through = battle::path_distance::original(unit, x, y, target_x, target_y);
    THROUGH_UNITS.store(false, Ordering::Relaxed);
    if through >= 0.0 {
        return Flow::Done(through + THROUGH_UNITS_MARGIN);
    }
    let (dx, dy) = ((x - target_x).abs(), (y - target_y).abs());
    let straight = dx.min(dy) as f64 * 1.5 + (dx - dy).abs() as f64;
    Flow::Done(straight + NO_WAY_MARGIN)
}

/// Hook on `grid_cell_free`: while a distance is measured through the heroes and enemies, a
/// floor cell one of them stands on counts as free.
pub fn cell_free(x: i32, y: i32) -> Flow<bool> {
    if !THROUGH_UNITS.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    let cell = battle::GRID.get().and_then(|grid| grid.cell(x, y));
    Flow::Done(cell.is_some_and(|cell| cell.floor && cell.unit.is_none_or(|unit| unit.is_fighter())))
}

/// Hook on `threat_at`: the threat capped while the second search runs.
pub fn threat(grid: BattleGrid, x: i32, y: i32) -> Flow<i32> {
    let cap = THREAT_CAP.load(Ordering::Relaxed);
    if cap < 0 {
        return Flow::RunOriginal;
    }
    Flow::Done(battle::threat_at::original(grid, x, y).min(cap))
}
