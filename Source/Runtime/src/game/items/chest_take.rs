//! chest_take.rs: ammo taken from a chest no longer vanishes when the hero has no stack of it.
//!
//! **The original's bug** (Runtime/Items.md, "Ammo taken from a chest"): `chest_take_items`
//! (f_004570c0, fastcall, `this` = the chest window)
//! walks the picked rows. For an item of kind 10 (ammo, a count in the item) it asks
//! `find_owner_item_stack` (f_0047d880) for the active hero's own stack of the same item id, adds
//! the count to it if there is one, and flags the chest's item deleted either way. A hero
//! without a stack of that ammo loses the count. Any other item gets the script command
//! "SetOwner" (`set_item_owner`, f_004adad0) and keeps its object.
//!
//! **The hook** (`replace`): before the original runs, every picked ammo item the hero has no
//! stack for gets its kind pointer pointed at the kind number of a plain item (found among the
//! location's objects), so the original gives
//! it to the hero with SetOwner: the item becomes the hero's stack, count and all. Only the first
//! such item of each item id is changed, so a second one of the same id finds that new stack and
//! is added to it. The pointers are put back when the original returns. Everything else is the
//! original's. `--no-keep-chest-ammo` turns the hook off.
//!
//! The window's layout is declared in the bridge (`bridge::chest`).

use bridge::chest::{ChestWindow, chest_take_items};
use bridge::heroes::ACTIVE_HERO;
use bridge::items::{Item, KIND_AMMO, KIND_PLAIN, find_owner_item_stack};
use bridge::{Flow, Var, world};

/// At most this many ammo sorts are changed in one take (far more than a chest holds). Fixed
/// arrays, not `Vec`s: a game exception may jump over this hook while it calls the game
/// (Tools/Recompiler/Design.md, section 15), and then nothing may need dropping.
const MAX_CHANGED: usize = 64;

/// Hook on `chest_take_items`: gives each picked ammo item the hero has no stack for a plain
/// item's kind, runs the original, and puts the kinds back.
pub fn take(window: ChestWindow) -> Flow<u32> {
    if crate::state().original_chests {
        return Flow::RunOriginal;
    }
    let rows = window.row_count().get();
    if window.busy().get() >= 1 || !(1..=64).contains(&rows) {
        return Flow::RunOriginal;
    }
    // The kind of a plain item, from the location's objects. The list holds every object
    // (characters, effects, ...): only items have a kind, so each object's own "is an item"
    // method is asked first (the crash this fixes: another object had 0x7472 there).
    let plain_kind = world::objects(100_000)
        .filter_map(|object| object.as_item())
        .find(|item| item.kind_number() == KIND_PLAIN)
        .and_then(|item| item.kind().get());
    let (Some(plain_kind), Some(hero)) = (plain_kind, ACTIVE_HERO.get()) else {
        return Flow::RunOriginal;
    };
    let Some(owner) = hero.name() else { return Flow::RunOriginal };
    let mut changed: [Option<(Item, Option<Var<u32>>)>; MAX_CHANGED] = [None; MAX_CHANGED];
    let mut count = 0;
    for row in (0..rows as u32).map(|r| window.row(r)) {
        if !row.available().get() || !row.picked().get() {
            continue;
        }
        for item in (0..row.item_count().get().min(64)).filter_map(|j| row.item(j).get()) {
            if item.kind_number() != KIND_AMMO || count == MAX_CHANGED {
                continue;
            }
            let id = item.id().get();
            let seen = changed[..count].iter().flatten().any(|(other, _)| other.id().get() == id);
            if seen || find_owner_item_stack(id, owner).is_some() {
                continue;
            }
            changed[count] = Some((item, item.kind().get()));
            item.kind().set(Some(plain_kind));
            count += 1;
        }
    }
    if count > 0 {
        eprintln!("gorky17: chest: {count} ammo item(s) the hero has no stack for are given to the hero");
    }
    let result = chest_take_items::original(window);
    for (item, kind) in changed[..count].iter().flatten() {
        item.kind().set(*kind);
    }
    Flow::Done(result)
}
