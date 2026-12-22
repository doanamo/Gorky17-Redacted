//! item_reuse.rs: after an item is used on a hero (a bandage, a medikit), the next one of the same
//! kind stays picked, so the player can use it on another hero without opening the item list
//! again.
//!
//! **The original:** out of battle, a click on an item in the item list (`item_list_update`,
//! `f_004b0f90`, here item_list.rs; the list opens with the arrow right of the hand on the panel)
//! puts the item in the active hero's hand (the weapon there goes back to the bag) and enters
//! the *use mode* `use_item_mode_update` (`f_00450af0`; the mode object holds the item and the
//! previous mode; `use_item_mode_enter` `f_00450ad0`). A left click on a
//! hero (portrait or on the ground) uses the item: `use_healing_item` (`f_0047b900`) heals through
//! `hero_apply_healing_item` (`f_0048ff50`), takes the item out of the hand (`hero_unequip_item`
//! `f_0042b2d0`, which also clears its owner) and marks it deleted. Every item of a
//! "stack" is an object of its own: the list only counts the hero's items with the same id. Then
//! the mode ends (`f_00450e80` puts the previous mode back), the hand is empty, and the next
//! bandage has to be picked from the list again.
//!
//! **The hook** (`replace` on `use_item_mode_update`, after aim.rs): runs the original update
//! itself (`original`, past the hook). When the click used the item (its deleted mark went
//! from 0 to 1), the hero still owns another item with the same id (in the bag or the hand, not
//! deleted; the owner read before the use) and the mode was ended by its own cancel (the current
//! mode is its previous one again), it puts that item in the mode and in the empty hand, as the
//! list's click does, and makes the mode current again. With the last one used nothing changes:
//! the original's end. A kept mode is ended (its cancel) as soon as the active hero is not the one
//! who used the item or its item is gone. A right click ends it as always.
//!
//! **Not in battle:** there `battle_use_item_mode_update` (`f_00453ce0`, through
//! `battle_use_healing_item` `f_0047ba50`) uses the item as the hero's action for the turn: the
//! portrait is crossed out and the panel's buttons are disabled. Keeping that mode let a hero use
//! four bandages in one turn, so battles keep the original.
//! `--no-keep-item-picked` turns it off.

use crate::state;
use bridge::Flow;
use bridge::battle::{BattleMode, CURRENT_MODE, use_item_mode_cancel, use_item_mode_update};
use bridge::heroes::{ACTIVE_HERO, Hero, hero_update_held};
use bridge::items::{Item, PLACE_BAG, PLACE_HAND, item_set_place};
use bridge::world::{self, WorldObject};
use std::sync::Mutex;

/// At most this many objects are walked in the level's list (a guard against a broken list).
const MAX_OBJECTS: usize = 100_000;

/// A use mode we kept current after a use: the mode, the hero who used the item, and the item
/// we put in it (a mode entered again from the list holds another one).
#[derive(Clone, Copy)]
struct Kept {
    mode: BattleMode,
    hero: Hero,
    item: Item,
}
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// The used item's owner, kept here while the game updates the mode: a game exception may jump
/// over `update`, which holds nothing to drop meanwhile (Recompiler Design section 15).
static OWNER: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// The name of an item's owner (empty if none).
fn owner_name(item: Item) -> Vec<u8> {
    item.owner().get_checked().map_or_else(Vec::new, |name| name.to_bytes())
}

/// Another item with `used`'s id owned by `owner`, in the bag or the hand and not deleted. (The
/// owner is read before the use: taking the item out of the hand clears its owner.)
fn next_of_kind(used: Item, owner: &[u8]) -> Option<Item> {
    if owner.is_empty() {
        return None;
    }
    let id = used.id().get();
    // Id and deleted mark are every object's: they are checked before asking the game whether
    // the object is an item, so only the few candidates cost a call.
    world::objects(MAX_OBJECTS)
        .filter(|&o| o != used.object() && o.id().get() == id && o.deleted().get() == 0)
        .filter_map(WorldObject::as_item)
        .find(|o| {
            let place = o.place().get_checked().map(|p| p.get());
            place.is_some_and(|p| p == PLACE_BAG || p == PLACE_HAND) && o.owner().get_checked().is_some_and(|n| n.eq_ignore_ascii_case(owner))
        })
}

/// Hook on `use_item_mode_update`, when aim.rs did not take the call: runs the original itself
/// and keeps the mode for the next item of the same kind.
pub fn update(this: BattleMode) -> Flow<u32> {
    if state().original_item_use {
        return Flow::RunOriginal;
    }
    let mode = this.as_use_item_mode();
    let hero = ACTIVE_HERO.get();
    let item = mode.item().get();
    // A mode we kept: end it once it no longer fits (another active hero, the item gone).
    let kept = *KEPT.lock().unwrap();
    if let Some(kept) = kept.filter(|k| k.mode == this && Some(k.item) == item)
        && (hero != Some(kept.hero) || item.is_none_or(|i| i.deleted().get() != 0))
    {
        *KEPT.lock().unwrap() = None;
        if CURRENT_MODE.get() == Some(this) {
            use_item_mode_cancel(this);
        }
        if state().trace_game {
            eprintln!("gorky17: item reuse: kept mode ended (hero or item changed)");
        }
        return Flow::Done(1);
    }
    let unused = item.filter(|i| i.deleted().get() == 0);
    *OWNER.lock().unwrap() = unused.map_or_else(Vec::new, owner_name);
    let result = use_item_mode_update::original(this);
    let owner = std::mem::take(&mut *OWNER.lock().unwrap());
    let Some(item) = unused.filter(|i| i.deleted().get() != 0) else {
        return Flow::Done(result);
    };
    // The item was used.
    *KEPT.lock().unwrap() = None;
    let previous = mode.previous().get();
    let ended_by_cancel = CURRENT_MODE.get() == previous && previous != Some(this);
    let next = match hero {
        Some(hero) if ended_by_cancel && ACTIVE_HERO.get() == Some(hero) => next_of_kind(item, &owner).map(|next| (hero, next)),
        _ => None,
    };
    if let Some((hero, next)) = next {
        mode.item().set(Some(next));
        CURRENT_MODE.set(Some(this)); // as its enter function did; the previous mode stays
        if hero.hand().get().is_none() {
            hero.hand().set(Some(next));
            item_set_place(next, PLACE_HAND);
            hero_update_held(hero);
        }
        *KEPT.lock().unwrap() = Some(Kept { mode: this, hero, item: next });
    }
    eprintln!(
        "gorky17: item reuse: item {:#x} used, {}",
        item.id().get(),
        if next.is_some() { "the next one stays picked" } else { "none left: the mode ends" }
    );
    Flow::Done(result)
}
