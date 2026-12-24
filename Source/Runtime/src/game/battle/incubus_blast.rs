//! incubus_blast.rs: an Incubus is not hurt by Incubus blasts. The Incubus's attack lays a blast on
//! the target's squares that goes off at the start of the enemies' turn after next, and neither
//! the game's planner nor ours knows where the blasts lie, so an Incubus can walk onto its own or
//! another Incubus's and kill itself.
//!
//! **The original** (`Runtime/Attacks.md`, "Delayed blasts"): the blast object holds the weapon and the
//! attacker and, when its count runs out, calls the weapon's `weapon_hit` with them; the hit
//! lands on every unit in the area through `fighter_take_hit`, the Incubi included.
//!
//! **The hook** (around `fighter_take_hit`, hooks.rs): a hit with the Incubus's attack kind on a
//! unit of the attacker's kind (the template's id: every Incubus is one kind) deals nothing.
//! Everyone else in the blast is hit as in the original. Off: `--no-incubus-self-immunity`.

use bridge::battle::Unit;
use bridge::items::{INCUBUS_ATTACK_KIND, Item};
use bridge::place;

/// Whether this hit is an Incubus blast landing on an Incubus, to be skipped.
pub fn spared(target: Unit, weapon: Option<Item>, attacker: Option<Unit>) -> bool {
    if !crate::state().incubus_self_immunity {
        return false;
    }
    let Some(attacker) = attacker else { return false };
    let by_incubus = weapon.is_some_and(|w| w.attack_kind().get_checked().is_some_and(|kind| kind.get() == INCUBUS_ATTACK_KIND));
    let spared = by_incubus && target.id().get() == attacker.id().get();
    if spared {
        eprintln!("gorky17: incubus blast: {:x} is not hurt by the blast of {:x}", place(target), place(attacker));
    }
    spared
}
