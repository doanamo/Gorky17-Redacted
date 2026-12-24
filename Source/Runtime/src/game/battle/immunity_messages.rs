//! immunity_messages.rs: an enemy's immunity says so every time it holds, not only the first
//! time its kind shows it.
//!
//! **The original** (`Runtime/Attacks.md`, "The bestiary"): `bestiary_reveal` answers whether a unit's
//! kind is immune in a slot (1-8: a damage type, a state, a Decoy). The first time it finds the
//! immunity, it floats "Osłona przed …" (`string.tab` 800 + slot) over the unit and marks the
//! slot shown; after that it answers the same without a message, so a player who missed the
//! one message never learns why a hit, a state or the Decoy did nothing.
//!
//! **The hook** (`replace` on `bestiary_reveal`): an immunity slot marked shown is put back to
//! immune before the original runs, which shows the message and marks it shown again. Its
//! callers are single events (a hit, a state, an enemy's plan while a Decoy stands), so a
//! message comes once each. The armour class (slot 9) is left alone. Prints
//! `gorky17: immunity message: UNIT slot N again` for each message it brings back. Off:
//! `--no-immunity-messages`.

use bridge::battle::{Bestiary, Unit};
use bridge::{Flow, Var, place};

/// The bestiary's immunity slots.
const IMMUNITY_SLOTS: std::ops::RangeInclusive<u32> = 1..=8;

/// An immunity slot's value once its message has been shown.
const SHOWN: i32 = 2;

/// An immunity slot's value while its message has not been shown.
pub(super) const IMMUNE: i32 = 1;

/// Room for kinds in the bestiary.
const MOST_KINDS: i32 = 50;

/// Hook on `bestiary_reveal`: a shown immunity is made unshown, so the original shows it again.
pub fn reveal(bestiary: Bestiary, unit: Unit, slot: u32) -> Flow<u32> {
    if !crate::state().immunity_messages || !IMMUNITY_SLOTS.contains(&slot) {
        return Flow::RunOriginal;
    }
    if let Some(value) = kind_slot(bestiary, unit, slot)
        && value.get() == SHOWN
    {
        eprintln!("gorky17: immunity message: {:x} slot {slot} again", place(unit));
        value.set(IMMUNE);
    }
    Flow::RunOriginal
}

/// The bestiary's value for the unit's kind in an immunity slot (1-8); None when the bestiary
/// has no entry for its kind.
pub(super) fn kind_slot(bestiary: Bestiary, unit: Unit, slot: u32) -> Option<Var<i32>> {
    let id = unit.id().get();
    let count = bestiary.kind_count().get().clamp(0, MOST_KINDS) as u32;
    (0..count).map(|i| bestiary.kind(i)).find(|kind| kind.id().get() == id).map(|kind| kind.slot(slot - 1))
}
