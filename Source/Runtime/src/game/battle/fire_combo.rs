//! fire_combo.rs: enemies whose attack sets a flammable target on fire go for the flammable
//! heroes. A Hornet's sting makes a hero flammable; Garcia's Long Attack (and the Headnail's)
//! then sets that hero burning, which the original's planner never aims for.
//!
//! **The original** (`RUNTIME.md`, "Enemy AI"): the planner's score sums each attack's hit cells,
//! a hero counting (the attack's damage + 5) × the reach tile's range efficiency; it reads
//! neither the target's flammable count nor what the attack's hit does, so a flammable hero
//! counts as any other. Garcia's own copy of the score (`garcia_plan_score`) weighs its Long
//! Attack only while Garcia is below half its health and its Short Attack only from there up, so
//! a healthy Garcia never even tries the Long Attack.
//!
//! **The hooks:** `enemy_plan` notes the grid cells of the flammable heroes whose armour does not
//! stop fire before the game plans (none: nothing changes). Then:
//! - an attack in `IGNITING_ATTACK_KINDS` that the enemy's score would leave out at its health
//!   (Garcia's Long Attack, `secondary`, at half health or more) has `secondary` cleared while
//!   the enemy plans, so it is weighed next to the Short Attack, and put back after;
//! - while the enemy plans, `weapon_reach` of an igniting attack raises the efficiency of each
//!   reach tile whose hit covers one of those cells to `COMBO_EFFICIENCY` in the list it hands
//!   the planner: that hit counts 2.55 times as much as at its usual 100%, the most a tile can
//!   say, so the enemy picks that attack, that target and a square from which it reaches it over
//!   the plain hits. An attack only let in by the first step has its other tiles set to 0, so it
//!   counts only for setting a hero on fire.
//!
//! The plan keeps only the tile's x, y and nothing but the score reads `secondary`. The commit
//! rolls the attack's damage (`attack_start`) inside `enemy_plan`, and its efficiency comes
//! through `weapon_reach` as well, so the changes end with the search (`end_search`, before the
//! commit) and only the choice changes. Off: `--no-garcia-flammable-ai`.
//!
//! Prints `gorky17: fire combo: NAME …` for each enemy planned while a flammable hero stands
//! (also with `--no-garcia-flammable-ai`).

use bridge::battle::{self, ReachList, Unit};
use bridge::items::{IGNITING_ATTACK_KINDS, Item, SECONDARY_ATTACK_HEALTH};
use bridge::{Flow, Var, world};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// The efficiency a reach tile gets when its hit would set a flammable hero on fire (the most a
/// byte holds; the usual one is 100).
const COMBO_EFFICIENCY: u8 = 255;

/// The most reach tiles looked at (the planner's buffer holds about a thousand).
const MOST_TILES: i32 = 1000;

/// The most world objects looked through for the enemy's attacks.
const MOST_OBJECTS: usize = 10_000;

/// The grid cells of the flammable heroes while an enemy plans; empty otherwise.
static TARGETS: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());

/// The attacks let in for the plan that runs (`secondary` cleared), with the value to put back.
static LET_IN: Mutex<Vec<(Item, i32)>> = Mutex::new(Vec::new());

/// True while `reach` works out a list's changes: the hit tiles it asks for go through the
/// weapon's reach list again (`weapon_area`, `weapon_reach_at`, `weapon_reach`), and those calls
/// are left alone.
static IN_REACH: AtomicBool = AtomicBool::new(false);

/// The changes worked out in the plan that runs, per attack and square: the score asks for the
/// same list again for each tile's hit (through `weapon_reach_at`), and gets the same changes.
static DECIDED: Mutex<Vec<Decided>> = Mutex::new(Vec::new());

/// An igniting attack's reach list changes from one square: (tile index, new efficiency).
struct Decided {
    attack: Item,
    from: (i32, i32),
    changes: Vec<(u32, u8)>,
}

/// Hook on `enemy_plan`: notes the flammable heroes and lets in the igniting attacks, lets the
/// game plan, puts the attacks back and logs the plan.
pub fn plan(unit: Unit) -> Flow<()> {
    let targets = flammable_heroes();
    if targets.is_empty() {
        return Flow::RunOriginal;
    }
    if crate::state().fire_combo {
        *TARGETS.lock().unwrap() = targets.clone();
        let_in(unit);
    }
    battle::enemy_plan::original(unit);
    end_search();
    log_plan(unit, &targets);
    Flow::Done(())
}

/// Ends the changes once the search is over, before `enemy_plan_commit` rolls the attack
/// (`attack_start`, whose efficiency comes through `weapon_reach` too): the let-in attacks put
/// back, the targets and the worked-out changes dropped. Called from the commit's hook after the
/// second search (enemy_ai.rs), and after `enemy_plan` for classes with a commit of their own.
pub fn end_search() {
    for (attack, secondary) in LET_IN.lock().unwrap().drain(..) {
        if let Some(at) = attack.secondary().get_checked() {
            at.set(secondary);
        }
    }
    TARGETS.lock().unwrap().clear();
    DECIDED.lock().unwrap().clear();
}

/// Hook on `weapon_reach`: while an enemy plans with flammable heroes around, an igniting
/// attack's tiles whose hit covers one get `COMBO_EFFICIENCY`, and a let-in attack's other
/// tiles 0.
pub fn reach(weapon: Item, x: i32, y: i32, tiles: Option<ReachList>, count: Option<Var<i32>>, a: i32, b: i32) -> Flow<u32> {
    let (Some(list), Some(counted)) = (tiles, count) else { return Flow::RunOriginal };
    if !igniting(weapon) {
        return Flow::RunOriginal;
    }
    let targets = TARGETS.lock().unwrap().clone();
    if targets.is_empty() {
        return Flow::RunOriginal;
    }
    if IN_REACH.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    let result = battle::weapon_reach::original(weapon, x, y, tiles, count, a, b);
    let mut decided = DECIDED.lock().unwrap();
    let changes = match decided.iter().find(|d| d.attack == weapon && d.from == (x, y)) {
        Some(known) => known.changes.clone(),
        None => {
            IN_REACH.store(true, Ordering::Relaxed);
            let changes = decide(weapon, (x, y), list, counted.get(), &targets);
            IN_REACH.store(false, Ordering::Relaxed);
            decided.push(Decided { attack: weapon, from: (x, y), changes: changes.clone() });
            changes
        }
    };
    for (index, efficiency) in changes {
        list.tile(index).efficiency().set(efficiency);
    }
    Flow::Done(result)
}

/// The efficiencies to change in an igniting attack's reach list from `from`: `COMBO_EFFICIENCY`
/// where its hit covers a target cell, 0 elsewhere for a let-in attack.
fn decide(weapon: Item, from: (i32, i32), list: ReachList, count: i32, targets: &[(i32, i32)]) -> Vec<(u32, u8)> {
    let let_in = LET_IN.lock().unwrap().iter().any(|(attack, _)| *attack == weapon);
    let mut changes = Vec::new();
    for index in 0..count.clamp(0, MOST_TILES) as u32 {
        let tile = list.tile(index);
        if tile.efficiency().get() == 0 {
            continue;
        }
        let to = (tile.x().get() as i32, tile.y().get() as i32);
        if weapon.hit_tiles(from, to).iter().any(|cell| targets.contains(cell)) {
            changes.push((index, COMBO_EFFICIENCY));
        } else if let_in {
            changes.push((index, 0));
        }
    }
    changes
}

/// The weapon is an attack whose hit sets a flammable target on fire.
fn igniting(weapon: Item) -> bool {
    weapon.attack_kind().get_checked().is_some_and(|kind| IGNITING_ATTACK_KINDS.contains(&kind.get()))
}

/// Clears `secondary` on the enemy's igniting attacks (the weapons in play it owns, as the
/// planner lists them) when its health is at or above SECONDARY_ATTACK_HEALTH of its maximum,
/// where Garcia's score leaves the secondary ones out; notes them in LET_IN.
fn let_in(unit: Unit) {
    let character = unit.character();
    let (Some(health), Some(max)) = (character.health().get_checked(), character.max_health().get_checked()) else { return };
    if (health.get() as f64) < max.get() as f64 * SECONDARY_ATTACK_HEALTH.get() {
        return;
    }
    let Some(name) = unit.object().name().map(|n| n.to_bytes()) else { return };
    let mut let_in = LET_IN.lock().unwrap();
    for object in world::objects(MOST_OBJECTS) {
        if object.enabled().get() == 0 {
            continue;
        }
        let Some(attack) = object.as_item() else { continue };
        if !igniting(attack) || !attack.owner().get().is_some_and(|owner| owner.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let Some(secondary) = attack.secondary().get_checked() else { continue };
        if secondary.get() != 0 {
            let_in.push((attack, secondary.get()));
            secondary.set(0);
        }
    }
}

/// The grid cells of the heroes (`is_hero`, as the planner counts them: the allies too) that are
/// flammable and whose armour is not immune to fire (the fire state's own check).
fn flammable_heroes() -> Vec<(i32, i32)> {
    let Some(grid) = battle::GRID.get() else { return Vec::new() };
    let (width, height) = (grid.width().get(), grid.height().get());
    let mut cells = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let Some(object) = grid.cell(x, y).and_then(|cell| cell.unit) else { continue };
            let Some(unit) = Unit::of(object) else { continue };
            if object.is_hero() && unit.flammable().get() > 0 && !fire_proof(unit) {
                cells.push((x, y));
            }
        }
    }
    cells
}

/// The unit's armour is immune to fire (its first immunity, which the fire state checks).
fn fire_proof(unit: Unit) -> bool {
    unit.armour().get().and_then(|armour| armour.immune(0).get_checked()).is_some_and(|immune| immune.get() != 0)
}

/// Logs what the enemy planned while flammable heroes stand: its attack's kind, the damage the
/// commit rolled (`attack_start`) and whether the hit covers one of them.
fn log_plan(unit: Unit, targets: &[(i32, i32)]) {
    let name = unit.object().name_text();
    let Some(attack) = battle::PLAN_ATTACK.get() else {
        eprintln!("gorky17: fire combo: {name} plans no attack ({} flammable hero cells)", targets.len());
        return;
    };
    let kind = attack.attack_kind().get_checked().map_or(-1, |kind| kind.get());
    let covers = (0..battle::PLAN_AREA_COUNT.get()).any(|i| targets.contains(&battle::plan_area_square(i)));
    eprintln!(
        "gorky17: fire combo: {name} attacks ({}, {}) with attack kind {kind}, rolled {}{}",
        battle::PLAN_TARGET_X.get(),
        battle::PLAN_TARGET_Y.get(),
        attack.rolled_damage().get(),
        match (igniting(attack), covers) {
            (true, true) => ", setting a flammable hero on fire",
            (false, true) => ", hitting a flammable hero without fire",
            _ => "",
        }
    );
}
