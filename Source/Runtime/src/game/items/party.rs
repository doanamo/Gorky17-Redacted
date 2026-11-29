//! party.rs: a hero who leaves the party hands the items he or she carries to the party's leader
//! (Sullivan) instead of taking them away for good (`--no-items-to-leader`: as the original).
//!
//! **The original:** every object of the level is in one linked list. An item belongs to a hero
//! by name: the item points to its owner's name, and the backpack lists the items whose owner
//! name equals the active hero's. A hero leaves the party when a script sets the hero's party
//! flag (`HERO_EnableEnumerate` `f_004c1970` with 0, or `SETHERO` with 0; 1 = not in the party),
//! and both then call `party_refresh` (`f_00481ce0`), which rebuilds the party (sorted by hero
//! id) from the heroes whose flag is 0. Nothing moves the items: they stay owned by the one who left,
//! out of reach, until (if ever) the hero returns. (`DisableHeroes` is something else: it only
//! sets a field of the hero, so heroes stay in the party.)
//!
//! **A hero who dies in a cutscene** is deleted instead, party flag still 0: MacFadden's
//! `city-macfadden_death_B` ends in `DELETEOBJECT("MacFadden")`, whose branch in
//! `run_scriptlet_command` (`f_004763f0`) finds the object by name (`find_object_by_name`
//! `f_00431b40`) and sets its deleted mark. The location's tick (`debug_keys_update`
//! `f_004201d0`) then hands every marked object to `world_object_remove` (`f_00431ce0`: unlinked
//! from the list, destructor), and for a hero has the party rebuilt. Her items stay, owned by her name, out of reach
//! (`ReproMacFadden.sh`: her 4 items and 9 ammo stacks).
//!
//! **Here** `world_object_remove` is hooked at its start (the object is still whole): a hero
//! who is in the party (flag 0) hands her items to the leader as below before she goes.
//!
//! `party_refresh` is hooked at its start (the flags are already set). We remember each
//! hero's flag from the previous call; a hero whose flag has just gone from 0 to 1 passes every
//! item it owns to the leader (the hero in the party with the lowest id). Exception: **Medusa
//! gives nothing**: she cannot take items, only has her own attacks ("Medusa Long
//! Attack" 0x3fc, "Medusa Short Attack" 0x3fd), which leave with her (handed over, they would
//! land in Sullivan's bag when she turns hostile). Heroes who have not joined yet (flag 1 from
//! the start) never go from 0 to 1, so their items stay put.
//!
//! **Each item is handed over the way the game's own give does** (`item_count_transfer`
//! `f_004b3630`, the count dialog after an item is dropped on another hero's portrait; it is a
//! method of the dialog, so it is followed step by step rather than called):
//! - an ammo stack (kind 10): its count is added to the leader's stack of that ammo
//!   (`find_owner_item_stack` `f_0047d880`) and the leaving hero's stack is left at 0 (heroes
//!   keep a stack of every ammo; one stack per ammo is what the game's code expects). If the
//!   leader has no such stack, the stack itself changes owner (as `chest_take.rs` does);
//! - anything else goes back to the bag (place 1), changes owner through `set_item_owner`
//!   (`f_004adad0`: the item's script variable "Owner", which the item's owner name is then read
//!   from; writing the name alone left the variable saying the old owner), and stops being the
//!   leaving hero's equipped weapon or armour;
//! - then `hero_update_held` (`f_0042b300`) on the leaving hero, as the give does, to update what it holds.

use bridge::Flow;
use bridge::heroes::{Hero, hero_update_held};
use bridge::items::{Item, KIND_AMMO, find_owner_item_stack, set_item_owner};
use bridge::world::{self, WorldObject};
use std::sync::Mutex;

/// The hero whose items never change hands (she can only have her own attacks).
const KEEPS_ITEMS: &[u8] = b"Medusa";

/// At most this many objects are walked in the level's list (a guard against a broken list).
const MAX_OBJECTS: usize = 100_000;

/// The party flag of each hero seen at the last call: (hero, flag). Only the game's thread
/// touches it.
static SEEN: Mutex<Vec<(Hero, u32)>> = Mutex::new(Vec::new());

/// The heroes of the level (objects that say they are heroes and have a party flag). Also used
/// by `testing/studies.rs`.
pub fn heroes() -> Vec<Hero> {
    // As HERO_EnableEnumerate does: ask the object if it is a hero before touching the flag
    // (enemies are characters too and have no party flag; reading past a small object is junk).
    world::objects(MAX_OBJECTS).filter_map(WorldObject::as_hero).filter(|hero| hero.party_flag().get_checked().is_some()).collect()
}

/// A hero's party flag: 0 in the party, 1 not.
pub fn flag(hero: Hero) -> u32 {
    hero.party_flag().get_checked().map_or(1, |flag| flag.get())
}

/// Gives every item `hero` owns to `leader` the way the game's give does (see the top of the
/// file), nothing at all from Medusa. Returns (items moved, ammo stacks added to the leader's).
/// Also used by `save_repair.rs`.
pub fn give_items(hero: Hero, leader: Hero) -> (u32, u32) {
    // A hero without a name (half torn down, not fully loaded) owns nothing by name.
    let (Some(name), Some(leader_name)) = (hero.name(), leader.name()) else { return (0, 0) };
    if name.eq_ignore_ascii_case(KEEPS_ITEMS) {
        return (0, 0);
    }
    let name_bytes = name.to_bytes();
    // The items first, then the changes: a change of owner must not affect the walk.
    // Only an item has an owner name: ask first (other objects have junk there).
    let items: Vec<Item> = world::objects(MAX_OBJECTS)
        .filter_map(WorldObject::as_item)
        .filter(|item| item.owner().get_checked().is_some_and(|owner| owner.eq_ignore_ascii_case(&name_bytes)))
        .collect();
    let (mut moved, mut merged) = (0, 0);
    for item in items {
        if item.kind_number() == KIND_AMMO {
            let stack = find_owner_item_stack(item.id().get(), leader_name);
            if let Some(stack) = stack.filter(|&stack| stack != item)
                && let (Some(count), Some(stack_count)) = (item.count().get(), stack.count().get())
            {
                stack_count.update(|n| n.wrapping_add(count.get()));
                count.set(0);
                merged += 1;
                continue;
            }
        } else {
            item.put_in_bag();
            for slot in [hero.hand(), hero.armour()] {
                if slot.get() == Some(item) {
                    slot.set(None);
                }
            }
        }
        set_item_owner(item, leader_name);
        moved += 1;
    }
    hero_update_held(hero);
    (moved, merged)
}

/// The party's leader: the hero in the party (as party_refresh counts it) with the lowest id.
pub fn leader() -> Option<Hero> {
    heroes()
        .into_iter()
        .filter(|&h| flag(h) == 0 && h.away().get() == 0 && h.deleted().get() == 0)
        .min_by_key(|h| h.id().get())
}

/// The hero of the level with this name (any case), in the party or not.
pub fn hero_named(name: &str) -> Option<Hero> {
    heroes().into_iter().find(|h| h.is_named(name.as_bytes()))
}

/// Hook on `party_refresh` (f_00481ce0): always lets the original run.
pub fn refresh() -> Flow {
    if crate::state().original_party_items {
        return Flow::RunOriginal;
    }
    let now = heroes();
    let left: Vec<Hero> = {
        let mut seen = SEEN.lock().unwrap();
        let left = now.iter().copied().filter(|&h| flag(h) != 0 && seen.iter().any(|&(s, f)| s == h && f == 0)).collect();
        *seen = now.iter().map(|&h| (h, flag(h))).collect();
        left
    };
    if left.is_empty() {
        return Flow::RunOriginal;
    }
    let Some(leader) = leader() else { return Flow::RunOriginal };
    for hero in left {
        let (moved, merged) = give_items(hero, leader);
        eprintln!(
            "gorky17: {} left the party: {moved} items to {}, {merged} ammo stacks added to theirs",
            hero.name_text(),
            leader.name_text()
        );
    }
    Flow::RunOriginal
}

/// Hook on `world_object_remove` (f_00431ce0; its callers pass only objects with the deleted
/// mark): a hero still in the party hands her items to the leader before she is removed. Always
/// lets the original run.
pub fn removed(object: WorldObject) -> Flow {
    if crate::state().original_party_items {
        return Flow::RunOriginal;
    }
    let Some(hero) = object.as_hero() else { return Flow::RunOriginal };
    if hero.deleted().get() == 0 || hero.party_flag().get_checked().is_none() || flag(hero) != 0 {
        return Flow::RunOriginal;
    }
    let Some(leader) = leader() else { return Flow::RunOriginal };
    let (moved, merged) = give_items(hero, leader);
    eprintln!(
        "gorky17: {} was deleted in the party: {moved} items to {}, {merged} ammo stacks added to theirs",
        hero.name_text(),
        leader.name_text()
    );
    Flow::RunOriginal
}
