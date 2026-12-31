//! time_bombs.rs: the heroes' Time Bombs go off when something damages them, and shots pass over
//! them. Off: `--no-shoot-time-bombs`.
//!
//! **The original** (`Runtime/Attacks.md`, "The Time Bomb's two weapons"): a placed bomb stands on
//! the grid as a unit, so a line of fire ends at it as at any unit, but its class's hit method does
//! nothing: only its count sets it off, at the start of the second enemies' turn.
//!
//! **Only the heroes' bombs** (`WorldObject::as_time_bomb`). The large one the script of
//! `03__museum_redcard` puts down is a class of its own that kills everyone when its longer count
//! runs out; it blocks shots, shrugs off hits and keeps its count as in the original.
//!
//! **The hooks:**
//! - `weapon_reach`, which the aim, the attack and the enemies' planner go through: the bombs are
//!   off the grid while it walks its lines. A bomb's own square stays in reach, so it can be aimed
//!   at; the hit then finds it back on the grid.
//! - `time_bomb_hit`, the bomb's hit method: any damage (a shot, a blow, another blast) sets it off
//!   `DELAY` ticks later from the location's tick, when the impact that hit it is over. The game's
//!   own `time_bomb_explode` then runs with the count at its end, so the blast, its damage and
//!   whose kills they are stay the original's. Bombs in a blast go off one after the other. Hits
//!   that only bring a state (the gas grenade, the Matches) don't reach the method.
//!
//! A blast in the enemies' own moves gives a hero no counter-attack, as the bomb it would be aimed
//! at is gone: at the turn's start, where the original's bombs go off, there is none either.

use std::sync::Mutex;

use bridge::battle::{ENEMY_MAIN_PHASE, GRID, Unit};
use bridge::effects::{TimeBomb, time_bomb_explode};
use bridge::items::Item;
use bridge::world;

/// The ticks from the hit to the explosion (30 a second).
const DELAY: i32 = 4;

/// The attack kinds whose hit is only a state, which a bomb refuses: the Matches and the gas grenade.
const STATE_KINDS: [i32; 2] = [21, 23];

struct State {
    /// The bombs hit, with the ticks left until each goes off.
    lit: Vec<(TimeBomb, i32)>,
    /// The bomb going off: its own blast covers its square.
    exploding: Option<TimeBomb>,
}

static STATE: Mutex<State> = Mutex::new(State { lit: Vec::new(), exploding: None });

/// Never held while the game's code runs, which comes back here through the hooks.
fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Around `weapon_reach`: runs it with the heroes' bombs off the grid when its lines end at units
/// (`stop`).
pub fn shot_over<T>(stop: bool, reach: impl FnOnce() -> T) -> T {
    match GRID.get() {
        Some(grid) if stop && crate::state().shoot_time_bombs => grid.with_units_lifted(|unit| unit.as_time_bomb().is_some(), reach),
        _ => reach(),
    }
}

/// After the bomb's hit method: damage sets it off.
pub fn hit(unit: Unit, damage: i32, apply: u32) {
    if !crate::state().shoot_time_bombs || damage <= 0 || apply == 0 {
        return;
    }
    let Some(bomb) = unit.object().as_time_bomb() else { return };
    let mut state = state();
    if bomb.deleted().get() != 0 || state.exploding == Some(bomb) || state.lit.iter().any(|&(lit, _)| lit == bomb) {
        return;
    }
    eprintln!("gorky17: time bomb: {} hit for {damage}, goes off in {DELAY} ticks", unit.object().name_text());
    state.lit.push((bomb, DELAY));
}

/// In the location's tick: the bombs whose time has come go off.
pub fn tick() {
    let mut due = Vec::new();
    state().lit.retain_mut(|(bomb, left)| {
        *left -= 1;
        if *left <= 0 {
            due.push(*bomb);
        }
        *left > 0
    });
    for bomb in due {
        explode(bomb);
    }
}

/// Sets a bomb off now, if it still stands.
fn explode(bomb: TimeBomb) {
    let Some(object) = world::objects(10_000).find(|o| o.as_time_bomb() == Some(bomb)) else { return };
    if bomb.deleted().get() != 0 {
        return;
    }
    eprintln!("gorky17: time bomb: {} goes off", object.name_text());
    let phase = ENEMY_MAIN_PHASE.get();
    ENEMY_MAIN_PHASE.set(0);
    state().exploding = Some(bomb);
    bomb.turns_left().set(1);
    time_bomb_explode(bomb);
    state().exploding = None;
    ENEMY_MAIN_PHASE.set(phase);
}

/// A level is being made: the last one's bombs are gone.
pub fn level_made() {
    let mut state = state();
    state.lit.clear();
    state.exploding = None;
}

/// Whether an attack does nothing to the unit because it is a bomb (the script's, one while this is
/// off, or one hit only by a state).
pub fn unharmed(unit: Unit, weapon: Item) -> bool {
    let object = unit.object();
    if object.as_time_bomb().is_none() {
        return object.is_large_time_bomb();
    }
    let kind = weapon.attack_kind().get_checked().map_or(0, |k| k.get());
    !crate::state().shoot_time_bombs || STATE_KINDS.contains(&kind) || weapon.damage().get_checked().is_none_or(|d| d.get() <= 0)
}
