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
//!   margin (they are lifted off the grid while that way is measured), instead of the
//!   original's flat 100, so the enemy closes in behind them; with no way even then (walls,
//!   crates), the straight distance plus a larger margin;
//! - aicAttack is multiplied, so any attack it can make wins over not attacking, the strongest
//!   first.
//!
//! Plans with an attack are kept, as are enemies that guard a point or stand still (aiMode 2
//! and 3) or cannot move (moveLock). Off: `--no-aggressive-enemies`.
//!
//! **Lured enemies** (a Decoy stands and the enemy follows it, `heading_to_points`): the planner
//! scores no attack and pulls the enemy to the nearest Decoy by its walking distance, 10000 times
//! as hard as anything else. With no free way there (other enemies around it or in a passage)
//! every square counts the original's flat 100, so the pull is lost and the threat alone moves
//! the enemy (for the Hornet, aicPlayerDist 3000, the product even overflows and the planner
//! prefers squares with no way). The Garcia's class scores with its own copy, which ignores the
//! Decoy, so a lured Garcia attacks as if none stood. And a walk ends facing its last step, so a
//! lured enemy that stops short does not look lured. The same second search runs for lured
//! enemies, a Garcia scored by the shared score, with the way to the Decoy measured through the
//! heroes and enemies (as if they had moved on; walls and crates still block, else the straight
//! distance plus a margin): the Decoy lures for one turn, so a lured enemy takes the short way
//! and waits behind the units in it rather than walk a long way round. The plan then ends with
//! a turn to face the nearest Decoy. The game lets an enemy go only once it walks beside the
//! Decoy, for the rest of the battle, and the Decoy stands to the battle's end (its item comes
//! back to the bag only then), so an enemy that cannot reach it never attacks again and one
//! that did follows no later Decoy: a lured enemy stays lured after its plan, and the Decoy
//! expires at the end of the enemies' turn after it is placed, so it costs each lured enemy that
//! one turn, every Decoy anew. The threat
//! cap and the attack boost only with the change above. Off: `--no-better-decoy`, with the
//! Decoy's other changes (empty_attack.rs).

use bridge::battle::{self, ACTION_WALK, BattleGrid, Unit};
use bridge::characters::{ACTION_QUEUE_LENGTH, ACTION_RUN_END, ACTION_RUN_START, ACTION_START_FADE};
use bridge::effects::{DISTURB_RINGS, Disturb, disturb_update};
use bridge::world;
use bridge::{Flow, place};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};

/// The threat cap while the second search runs; below 0 outside it or without a cap.
static THREAT_CAP: AtomicI32 = AtomicI32::new(-1);

/// True while the second search runs: a distance with no free way is measured anyway.
static SEARCHING: AtomicBool = AtomicBool::new(false);

/// True while the second search runs for an enemy a Decoy lures.
static LURED_SEARCH: AtomicBool = AtomicBool::new(false);

/// The plan cache (`search`, `distance`): `--no-plan-cache` measures every distance anew,
/// `--check-plan-cache` measures each kept one again and reports a difference (main.rs).
#[derive(Clone, Copy, PartialEq)]
pub enum CacheMode {
    Off,
    On,
    Check,
}

static CACHE_MODE: OnceLock<CacheMode> = OnceLock::new();

/// Sets the plan cache's mode, once at start-up (main.rs).
pub fn set_cache_mode(mode: CacheMode) {
    let _ = CACHE_MODE.set(mode);
}

fn cache_mode() -> CacheMode {
    CACHE_MODE.get().copied().unwrap_or(CacheMode::On)
}

/// The search running (`search`): the distances asked and measured, and the answers kept by
/// (from x, y, to x, y).
struct Search {
    known: HashMap<(i32, i32, i32, i32), f64>,
    asked: u32,
    measured: u32,
    differ: u32,
}

static SEARCH: Mutex<Option<Search>> = Mutex::new(None);

/// Runs one search of the planner (`enemy_plan_step`, from `enemy_plan` or the second search),
/// keeping `path_distance`'s answers, and logs its time and the distances asked and measured.
/// The search reaches each square by many paths and scores it each time, and the distance (a
/// walk over the grid) is most of the cost. The search moves only the enemy it plans and scores a
/// square right after moving it there, so the grid is the same each time a distance from that
/// square is asked: the same answer. Kept for one search: the second measures differently.
pub fn search<T>(run: impl FnOnce() -> T) -> T {
    let started = std::time::Instant::now();
    *SEARCH.lock().unwrap() = Some(Search { known: HashMap::new(), asked: 0, measured: 0, differ: 0 });
    let result = run();
    if let Some(done) = SEARCH.lock().unwrap().take() {
        let differ = if cache_mode() == CacheMode::Check { format!(", {} differ", done.differ) } else { String::new() };
        eprintln!(
            "gorky17: enemy ai: search took {:.1} ms: {} distances asked, {} measured{differ}",
            started.elapsed().as_secs_f64() * 1000.0,
            done.asked,
            done.measured
        );
    }
    result
}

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

/// Hook on `enemy_plan_commit`: a second search when the plan has no attack, or when the enemy
/// is lured by a Decoy. Always lets the original queue the plan.
pub fn commit(unit: Unit) -> Flow<()> {
    let state = crate::state();
    let lured = heading_to_points(unit);
    let aggressive = state.aggressive_enemies && battle::PLAN_ATTACK.get().is_none();
    if !(if lured { !state.original_decoy } else { aggressive }) {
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
    // The Decoy pulls whatever the enemy's mode (aiMode 2 makes no plan at all).
    let modes: &[i32] = if lured { &[0, 1, 3] } else { &[0, 1] };
    if !modes.contains(&mode.get()) || move_lock.get() != 0 {
        return Flow::RunOriginal;
    }
    let first = battle::plan_snapshot();
    let first_end = battle::plan_square(battle::PLAN_LENGTH.get() - 1);

    // One square of distance is worth aicPlayerDist; the threat may cost at most that.
    let (defense, distance) = (defense.get(), distance.get().max(0));
    let attack_weight = attack.get();
    if aggressive {
        THREAT_CAP.store(if defense > 0 { distance / defense } else { i32::MAX }, Ordering::Relaxed);
        attack.set(attack_weight.max(1).saturating_mul(ATTACK_BOOST));
    }
    SEARCHING.store(true, Ordering::Relaxed);
    LURED_SEARCH.store(lured, Ordering::Relaxed);
    battle::PLAN_SCORE.set(i32::MIN);
    let (x, y) = (unit.grid_x().get(), unit.grid_y().get());
    let second_search = || {
        search(|| battle::enemy_plan_step(unit, 0, x, y, walk.get() as f32, 0, 0, 0, 0, 0));
        battle::unit_grid_move(unit, x, y, 0);
    };
    if lured {
        // The Garcia's own score ignores the Decoy: score its squares by the shared one.
        unit.with_shared_score(second_search);
    } else {
        second_search();
    }
    SEARCHING.store(false, Ordering::Relaxed);
    LURED_SEARCH.store(false, Ordering::Relaxed);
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
        "gorky17: enemy ai: {:x} from ({x}, {y}): ({}, {}) {} -> ({}, {}){}",
        place(unit),
        first_end.0,
        first_end.1,
        if lured { "lured" } else { "without an attack" },
        battle::plan_square(length - 1).0,
        battle::plan_square(length - 1).1,
        if attacks { " with an attack" } else { "" }
    );
    Flow::RunOriginal
}

/// A Decoy stands and the enemy follows it (the planner then pulls it there above all).
fn heading_to_points(unit: Unit) -> bool {
    unit.heading_to_points().get() != 0 && battle::GOAL_POINT_COUNT.get() > 0
}

/// Before `enemy_plan_commit`: whether the enemy follows a Decoy with the port's change on (the
/// commit may clear `heading_to_points`, so this is asked first).
pub fn lured(unit: Unit) -> bool {
    !crate::state().original_decoy && heading_to_points(unit)
}

/// After `enemy_plan_commit` for a lured enemy: it stays lured, and the plan's last step
/// (`ACTION_RUN_END`) becomes a turn to the nearest Decoy, from where its walk ends, and the run
/// ends after it.
pub fn lured_committed(unit: Unit) {
    // The commit lets an enemy go once it is beside the Decoy, and the game sets the flag again
    // only on the heroes, so it would follow no later Decoy and, acting twice, attack in the
    // Decoy's turn. The Decoy's expiry (`decoy_expires`) is the release instead.
    unit.heading_to_points().set(1);
    let character = unit.character();
    let end = character.queue_write().get();
    let at = |back: u32| (end + ACTION_QUEUE_LENGTH - back) % ACTION_QUEUE_LENGTH;
    let last = character.queued(at(1));
    if last.kind().get() != ACTION_RUN_END {
        eprintln!("gorky17: enemy ai: {:x} lured, its plan does not end as expected: no turn to the Decoy", place(unit));
        return;
    }
    // Where it ends: its last walk step's point, else where it stands.
    let walked = (2..ACTION_QUEUE_LENGTH)
        .map(|back| character.queued(at(back)))
        .take_while(|step| step.kind().get() != ACTION_RUN_START)
        .find(|step| step.kind().get() == ACTION_WALK)
        .map(|step| step.walk_point());
    let standing = character.x().get_checked().zip(character.y().get_checked()).map(|(x, y)| [x.get(), y.get(), 0.0]);
    let Some([x, y, _]) = walked.or(standing) else { return };
    let (square_x, square_y) = battle::plan_square(battle::PLAN_LENGTH.get() - 1);
    let decoy = (0..battle::GOAL_POINT_COUNT.get())
        .filter_map(battle::goal_point)
        .min_by_key(|decoy| (decoy.grid_x().get() - square_x).abs().max((decoy.grid_y().get() - square_y).abs()));
    let Some((decoy_x, decoy_y)) = decoy.and_then(|decoy| {
        let decoy = decoy.character();
        decoy.x().get_checked().zip(decoy.y().get_checked()).map(|(x, y)| (x.get(), y.get()))
    }) else {
        return;
    };
    let angle = (decoy_y - y).atan2(decoy_x - x).rem_euclid(std::f32::consts::TAU);
    last.set_turn(angle);
    eprintln!("gorky17: enemy ai: {:x} turns to the Decoy, {:.0} degrees", place(unit), angle.to_degrees());
    character.queued(end).kind().set(ACTION_RUN_END);
    character.queue_write().set((end + 1) % ACTION_QUEUE_LENGTH);
}

/// Hook at `enemy_turn_end`'s start: the Decoy has had its turn. Each Distractor leaves the grid
/// and fades out (away, then `ACTION_START_FADE`; the game deletes it once faded) and its rings
/// die out, so no enemy follows it from the next turn on; the item stays out of the bag until
/// the battle ends, as the game keeps it.
pub fn decoy_expires() {
    if crate::state().original_decoy {
        return;
    }
    for decoy in (0..battle::GOAL_POINT_COUNT.get()).filter_map(battle::goal_point) {
        battle::unit_grid_remove(decoy);
        let character = decoy.character();
        // The fade counts down only for a character that is away, as after `character_die`.
        character.away().set(1);
        let write = character.queue_write().get();
        character.queued(write).kind().set(ACTION_START_FADE);
        character.queue_write().set((write + 1) % ACTION_QUEUE_LENGTH);
        eprintln!("gorky17: enemy ai: the Decoy {:x} has had its turn and fades out", place(decoy));
        // Its rings, the nearest to it, die out with it (`rings_update`).
        let at = character.x().get_checked().zip(character.y().get_checked()).map(|(x, y)| (x.get(), y.get()));
        let rings = at.and_then(|(x, y)| {
            world::objects(5000)
                .filter_map(|object| object.as_disturb())
                .filter(|rings| rings.ticks().get() & RINGS_DIE_OUT == 0)
                .min_by(|a, b| {
                    let far = |r: &Disturb| (r.point().x().get() - x).hypot(r.point().y().get() - y);
                    far(a).total_cmp(&far(b))
                })
        });
        if let Some(rings) = rings {
            rings.ticks().set(rings.ticks().get() | RINGS_DIE_OUT);
        }
    }
    battle::GOAL_POINT_COUNT.set(0);
}

/// Set in the tick count of the rings of a Decoy that has had its turn. The count only grows by
/// one a tick from 0, so it never reaches this bit by itself.
const RINGS_DIE_OUT: u32 = 1 << 30;

/// Hook on the Decoy's rings' tick (`disturb_update`): once its Decoy has had its turn
/// (`RINGS_DIE_OUT`) no new ring starts (a ring starts when the count is a multiple of 32), the
/// rings already growing end as they would, and then the effect is deleted.
pub fn rings_update(rings: Disturb) -> Flow<()> {
    let ticks = rings.ticks().get();
    if ticks & RINGS_DIE_OUT == 0 {
        return Flow::RunOriginal;
    }
    if ticks % 32 == 0 {
        rings.ticks().set(ticks + 1);
    }
    disturb_update::original(rings);
    if (0..DISTURB_RINGS).all(|i| !rings.ring(i).active().get()) {
        rings.deleted().set(1);
        eprintln!("gorky17: enemy ai: the Decoy's rings {:x} have died out", place(rings));
    }
    Flow::Done(())
}

/// Hook on `path_distance`: in the second search, no way counts the way through the heroes and
/// enemies plus `THROUGH_UNITS_MARGIN`, else the straight distance (1.0 straight, 1.5 diagonal)
/// plus `NO_WAY_MARGIN`; a lured enemy's way to a Decoy always goes through them, with no margin.
/// Inside a search, an answer already given is given again (`search`).
pub fn distance(unit: Unit, x: i32, y: i32, target_x: i32, target_y: i32) -> Flow<f64> {
    let (mode, key) = (cache_mode(), (x, y, target_x, target_y));
    let known = match SEARCH.lock().unwrap().as_mut() {
        None => return Flow::Done(measure(unit, x, y, target_x, target_y)),
        Some(search) => {
            search.asked += 1;
            if mode == CacheMode::Off { None } else { search.known.get(&key).copied() }
        }
    };
    if let Some(known) = known
        && mode != CacheMode::Check
    {
        return Flow::Done(known);
    }
    let measured = measure(unit, x, y, target_x, target_y);
    if let Some(search) = SEARCH.lock().unwrap().as_mut() {
        search.measured += 1;
        match known {
            None if mode != CacheMode::Off => {
                search.known.insert(key, measured);
            }
            Some(known) if known.to_bits() != measured.to_bits() => {
                search.differ += 1;
                eprintln!("gorky17: enemy ai: plan cache differs: {:x} from ({x}, {y}) to ({target_x}, {target_y}): kept {known}, measured {measured}", place(unit));
            }
            _ => {}
        }
    }
    Flow::Done(known.unwrap_or(measured))
}

/// What `path_distance` answers in the hook (above).
fn measure(unit: Unit, x: i32, y: i32, target_x: i32, target_y: i32) -> f64 {
    if !SEARCHING.load(Ordering::Relaxed) {
        return battle::path_distance::original(unit, x, y, target_x, target_y);
    }
    // The way to a Decoy goes through the units: a lured enemy takes the short way and waits.
    let to_decoy = LURED_SEARCH.load(Ordering::Relaxed)
        && (0..battle::GOAL_POINT_COUNT.get())
            .filter_map(battle::goal_point)
            .any(|decoy| (decoy.grid_x().get(), decoy.grid_y().get()) == (target_x, target_y));
    if !to_decoy {
        let walked = battle::path_distance::original(unit, x, y, target_x, target_y);
        if walked >= 0.0 {
            return walked;
        }
    }
    let walk = || battle::path_distance::original(unit, x, y, target_x, target_y);
    let through = match battle::GRID.get() {
        Some(grid) => grid.with_units_lifted(|unit| unit.is_fighter(), walk),
        None => walk(),
    };
    if through >= 0.0 {
        return through + if to_decoy { 0.0 } else { THROUGH_UNITS_MARGIN };
    }
    let (dx, dy) = ((x - target_x).abs(), (y - target_y).abs());
    let straight = dx.min(dy) as f64 * 1.5 + (dx - dy).abs() as f64;
    straight + NO_WAY_MARGIN
}

/// Hook on `threat_at`: the threat capped while the second search runs.
pub fn threat(grid: BattleGrid, x: i32, y: i32) -> Flow<i32> {
    let cap = THREAT_CAP.load(Ordering::Relaxed);
    if cap < 0 {
        return Flow::RunOriginal;
    }
    Flow::Done(battle::threat_at::original(grid, x, y).min(cap))
}
