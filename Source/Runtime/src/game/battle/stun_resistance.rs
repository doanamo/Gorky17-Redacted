//! stun_resistance.rs: an enemy can be frozen once and tranquilized once in a battle. After
//! that it resists that kind of stun until the battle ends, shown as the game's own immunity
//! (a change from the original), so stuns buy the party a turn or two but never keep an enemy,
//! a boss above all, out of the fight.
//!
//! **The original** (`Runtime/Interface.md`, "States and the status label"): `fighter_start_state` starts
//! frozen or tranquilized whenever the unit's kind is not immune (`bestiary_reveal`, slots 5
//! and 6 of the bestiary) and its armour lets it, as often as the party hits it, so darts, stun
//! grenades and the stun gun can stun an enemy again each turn.
//!
//! **The hooks** (a fighter's stuns are kept here, by unit, and forgotten when a level is made):
//! - `fighter_start_state` (stun_turns.rs's hook calls `resisted_start` before the game's code
//!   and `stunned` after it): frozen or tranquilized started on a fighter that is not a hero
//!   marks it as resisting that state's slot. A later start of it does nothing and floats the
//!   immunity's own text over the unit ("Osłona przed …", `string.tab` 805 and 806), as the
//!   game does for an immune kind: the original floats it only for a kind marked immune and not
//!   yet shown, so the slot is marked so for the call and then put back.
//! - `replace` on `bestiary_known`: a resisting unit is known to be immune in that slot, so its
//!   card (the game's hover info and the unit cards) shows the immunity's icon among its others.
//!   The resistance is to the state only: the same slot is the stun weapons' damage type, which
//!   the game asks of `bestiary_reveal` at each hit, right after the state starts, so that and
//!   the attack preview's damage (`bestiary_known`'s original) are left alone.
//!
//! Prints `gorky17: stun resistance: UNIT …` when a unit starts resisting and at each stun it
//! resists. Battle replays keep it (`resists` in an enemy's block). Off: `--no-stun-resistance`.

use super::immunity_messages::{self, IMMUNE};
use bridge::battle::{BESTIARY, Bestiary, IMMUNITY_FREEZE, IMMUNITY_TRANQUILIZER, Unit, bestiary_reveal};
use bridge::characters::Character;
use bridge::heroes::{STATE_FROZEN, STATE_TRANQUILIZED};
use bridge::{Flow, Place, place};
use std::sync::Mutex;

/// The units that resist a stun, with the stun's bestiary slot. Locked only briefly, never
/// across a call into game code.
static RESISTING: Mutex<Vec<(Place, u32)>> = Mutex::new(Vec::new());

/// The stuns' slots, in the order of `resisted`.
const SLOTS: [u32; 2] = [IMMUNITY_FREEZE, IMMUNITY_TRANQUILIZER];

/// The bestiary slot of a stun state.
fn slot(kind: u32) -> Option<u32> {
    match kind {
        STATE_FROZEN => Some(IMMUNITY_FREEZE),
        STATE_TRANQUILIZED => Some(IMMUNITY_TRANQUILIZER),
        _ => None,
    }
}

/// True when the switch is on and the unit has had the stun of this slot.
fn resists(unit: Unit, slot: u32) -> bool {
    crate::state().stun_resistance && SLOTS.contains(&slot) && RESISTING.lock().unwrap().contains(&(place(unit), slot))
}

/// Entry hook on `level_init`: a new level (a battle, or a load) has new units.
pub fn level_made() {
    RESISTING.lock().unwrap().clear();
}

/// From the `fighter_start_state` hook, after a state started: a stun on an enemy is its one of
/// that kind.
pub fn stunned(target: Character, kind: u32) {
    let Some(slot) = slot(kind) else { return };
    if !crate::state().stun_resistance || target.object().is_hero_class() {
        return;
    }
    let key = (place(target), slot);
    let mut resisting = RESISTING.lock().unwrap();
    if !resisting.contains(&key) {
        resisting.push(key);
        eprintln!("gorky17: stun resistance: {:x} resists slot {slot} from now on", key.0);
    }
}

/// From the `fighter_start_state` hook, before the game's code: true when the target resists the
/// stun, which then does nothing but float the immunity's text.
pub fn resisted_start(target: Character, kind: u32) -> bool {
    let Some(slot) = slot(kind) else { return false };
    let Some(unit) = Unit::of(target.object()) else { return false };
    if !resists(unit, slot) {
        return false;
    }
    eprintln!("gorky17: stun resistance: {:x} resists slot {slot}", place(unit));
    if let Some(value) = immunity_messages::kind_slot(BESTIARY, unit, slot) {
        let own = value.get();
        value.set(IMMUNE);
        bestiary_reveal::original(BESTIARY, unit, slot);
        value.set(own);
    }
    true
}

/// Hook on `bestiary_known`: a stun the unit resists is known.
pub fn known(_bestiary: Bestiary, unit: Unit, slot: u32) -> Flow<i32> {
    if resists(unit, slot) { Flow::Done(1) } else { Flow::RunOriginal }
}

/// Whether the unit resists freezing and the tranquilizer (battle replays).
pub fn resisted(unit: Unit) -> [bool; 2] {
    let resisting = RESISTING.lock().unwrap();
    SLOTS.map(|slot| resisting.contains(&(place(unit), slot)))
}

/// Sets which stuns the unit resists (a battle replay's restore).
pub fn set_resisted(unit: Unit, resists: [bool; 2]) {
    let mut resisting = RESISTING.lock().unwrap();
    resisting.retain(|&(at, _)| at != place(unit));
    for (slot, _) in SLOTS.into_iter().zip(resists).filter(|&(_, on)| on) {
        resisting.push((place(unit), slot));
    }
}
