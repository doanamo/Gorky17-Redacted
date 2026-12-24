//! gas_antidote.rs: the combat gas antidote ("Odtrutka na gaz bojowy") cures a poisoned hero.
//!
//! **The original** (`Runtime/Items.md`, "Healing items"): `hero_apply_healing_item` has a case for the
//! antidote's item id that clears the poisoned count and heals nothing, but the function first
//! returns without doing anything when the item's healing value is 0, and the antidote's script
//! (`ci_gas_antidotes.s`) sets `hp = 0`. The antidote is used up and nothing happens.
//!
//! **The hook** (`replace` on `hero_apply_healing_item`): for the antidote with a value of 0, the
//! value is set to 1 for the original's call and back to 0 after it, so the original's own case
//! runs: the poison is cleared and the hero is not healed. The script's value stays 0. Off:
//! `--no-working-gas-antidote`.

use bridge::heroes::{Hero, hero_apply_healing_item};
use bridge::items::{GAS_ANTIDOTE, Item};
use bridge::Flow;

/// Hook on `hero_apply_healing_item`: the antidote gets past the original's zero check.
pub fn apply(target: Hero, item: Item, user: u32) -> Flow<u32> {
    if !crate::state().gas_antidote || item.id().get() != GAS_ANTIDOTE {
        return Flow::RunOriginal;
    }
    let Some(value) = item.healing().get().filter(|v| v.get() == 0) else {
        return Flow::RunOriginal;
    };
    let fighter = target.object().as_character();
    let before = fighter.map_or(0, |f| f.poisoned().get());
    value.set(1);
    let used = hero_apply_healing_item::original(target, item, user);
    value.set(0);
    let after = fighter.map_or(0, |f| f.poisoned().get());
    eprintln!("gorky17: gas antidote: {} poisoned {before} -> {after}", target.name_text());
    Flow::Done(used)
}
