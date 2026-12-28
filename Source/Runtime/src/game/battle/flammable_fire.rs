//! flammable_fire.rs: a flammable fighter has no protection from fire. A vodka or petrol bottle
//! makes even a kind immune to fire (or a hero in a vest that stops it) burn, until the
//! flammability runs out or a hit has set it on fire.
//!
//! **The original** (`Runtime/Interface.md`, "States and the status label"): no kind of enemy resists
//! flammability, so those immune to fire do become flammable, but the igniting hit then uses the
//! flammability up and starts nothing: `fighter_start_state` refuses burning to a fighter whose
//! kind (`bestiary_reveal`, slot 1) or armour (`Item::immune` 0) stops fire, and
//! `fighter_take_hit` lets no fire damage through, by the same two checks.
//!
//! **The hooks:** while a fighter is unprotected, `bestiary_reveal` and `bestiary_known` answer no
//! for the fire slot (so no "Osłona przed ogniem" floats and its card has no fire icon), and its
//! armour's fire immunity is 0 while `fighter_start_state` or `fighter_take_hit` runs. The hits
//! clear the flammable count before they ask, so the fighters flammable as an impact
//! (`weapon_hit`) begins stay unprotected until it is over. Once burning, the fighter is
//! protected again: the burning itself runs its turns, as it asks no immunity.
//!
//! Prints `gorky17: flammable: UNIT …` when burning starts on a fighter immune to fire. Off:
//! `--no-flammable-beats-immunity`.

use bridge::battle::{BESTIARY, GRID, IMMUNITY_FIRE, Unit};
use bridge::characters::Character;
use bridge::heroes::STATE_BURNING;
use bridge::{Flow, Var};
use std::sync::Mutex;

/// The fighters flammable when the impact that runs began; empty outside one.
static HIT_FLAMMABLE: Mutex<Vec<Unit>> = Mutex::new(Vec::new());

/// True when the unit's flammability takes its protection from fire away.
pub fn unprotected(unit: Unit) -> bool {
    crate::state().flammable_fire && (unit.flammable().get() > 0 || HIT_FLAMMABLE.lock().unwrap().contains(&unit))
}

/// Around `weapon_hit`: the fighters flammable now stay unprotected while `hit` runs.
pub fn impact(hit: impl FnOnce() -> u32) -> u32 {
    if !crate::state().flammable_fire {
        return hit();
    }
    let outer = std::mem::replace(&mut *HIT_FLAMMABLE.lock().unwrap(), flammable_units());
    let result = hit();
    *HIT_FLAMMABLE.lock().unwrap() = outer;
    result
}

/// The flammable units on the battle's grid.
fn flammable_units() -> Vec<Unit> {
    let Some(grid) = GRID.get() else { return Vec::new() };
    let mut units = Vec::new();
    for y in 0..grid.height().get() {
        for x in 0..grid.width().get() {
            if let Some(unit) = grid.cell(x, y).and_then(|cell| cell.battle_unit())
                && unit.flammable().get() > 0
                && !units.contains(&unit)
            {
                units.push(unit);
            }
        }
    }
    units
}

/// The unit's armour's fire immunity, when it has one that is set.
fn armour_immunity(unit: Unit) -> Option<Var<i32>> {
    unit.armour().get()?.immune(0).get_checked().filter(|immune| immune.get() != 0)
}

/// The unit's armour is immune to fire and its flammability doesn't take that away.
pub fn fire_proof_armour(unit: Unit) -> bool {
    armour_immunity(unit).is_some() && !unprotected(unit)
}

/// Runs `ask`, which may look at the unit's armour, with the armour's fire immunity off while
/// the unit is unprotected.
pub fn without_armour_immunity<T>(unit: Unit, ask: impl FnOnce() -> T) -> T {
    let Some(immune) = armour_immunity(unit).filter(|_| unprotected(unit)) else { return ask() };
    let own = immune.get();
    immune.set(0);
    let result = ask();
    immune.set(own);
    result
}

/// Around `fighter_start_state`: burning starts on an unprotected fighter whatever its armour.
pub fn start(target: Character, kind: u32, start: impl FnOnce() -> u32) -> u32 {
    let unit = Unit::of(target.object()).filter(|_| kind == STATE_BURNING);
    let Some(unit) = unit.filter(|&unit| unprotected(unit)) else { return start() };
    let armour = armour_immunity(unit).is_some();
    let immune = armour || super::immunity_messages::kind_slot(BESTIARY, unit, IMMUNITY_FIRE).is_some_and(|slot| slot.get() != 0);
    let started = without_armour_immunity(unit, start);
    if immune && started != 0 {
        eprintln!("gorky17: flammable: {} burns despite its fire immunity", unit.object().name_text());
    }
    started
}

/// The answer to `bestiary_reveal` or `bestiary_known` for the slot, when flammability decides it.
pub fn immunity<T: Default>(unit: Unit, slot: u32) -> Flow<T> {
    if slot == IMMUNITY_FIRE && unprotected(unit) { Flow::Done(T::default()) } else { Flow::RunOriginal }
}
