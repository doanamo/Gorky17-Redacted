//! party.rs: a hero who leaves the party hands the items he or she carries to the party's leader
//! (Sullivan) instead of taking them away for good.
//!
//! **The original:** every object of the level is in one linked list (head 0x63bcb8, next at
//! +0x2c0). An item belongs to a hero by name: item+0x354 points to the owner's name, and the
//! backpack lists the items whose owner name equals the active hero's. A hero leaves the party
//! when a script sets the flag the pointer at hero+0x24a40 points to (`HERO_EnableEnumerate`
//! `f_004c1970` with 0, or `SETHERO` with 0; 1 = not in the party), and both then call
//! `party_refresh` (`f_00481ce0`), which rebuilds the party array (0x6b4e78, sorted by hero id)
//! from the heroes whose flag is 0. Nothing moves the items: they stay owned by the one who left,
//! out of reach, until (if ever) the hero returns. (`DisableHeroes` is something else: it only
//! sets hero+0x5c, so heroes stay in the party.)
//!
//! **A hero who dies in a cutscene** is deleted instead, party flag still 0: MacFadden's
//! `city-macfadden_death_B` ends in `DELETEOBJECT("MacFadden")`, whose branch in
//! `run_scriptlet_command` (`f_004763f0`, 0x477c69) finds the object by name
//! (`find_object_by_name` `f_00431b40`) and sets its deleted mark (+0x60). The location's tick
//! (`debug_keys_update` `f_004201d0`, 0x420365) then hands every marked object to
//! `world_object_remove` (`f_00431ce0`: unlinked from the list, destructor), and for a hero sets
//! 0x592864 so the party is rebuilt. Her items stay, owned by her name, out of reach (seen
//! 2026-11-19, `ReproMacFadden.sh`: 23 items).
//!
//! **Here** `world_object_remove` is hooked at its start (the object is still whole): a hero
//! who is in the party (flag 0) hands her items to the leader as below before she goes.
//!
//! `party_refresh` is hooked at its start (the flags are already set). We remember each
//! hero's flag from the previous call; a hero whose flag has just gone from 0 to 1 passes every
//! item it owns to the leader (the hero in the party with the lowest id). Exception: **Medusa
//! gives nothing**: she cannot take items, only has her own attacks ("Medusa Long
//! Attack" 0x3fc, "Medusa Short Attack" 0x3fd), which leave with her (the user, 2026-11-19; they
//! went to Sullivan's bag when she turned hostile). Heroes who have not joined yet (flag 1 from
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
//!   (`f_004adad0`: the item's script variable "Owner", which +0x354 is then read from; writing
//!   +0x354 alone left the variable saying the old owner), and stops being the leaving hero's
//!   equipped weapon or armour (hero+0x3250, +0x3258);
//! - then `hero_update_held` (`f_0042b300`) on the leaving hero, as the give does, to update what it holds.

use crate::call_guest;
use crate::cpu::{Cpu, rd32, wr32};
use std::sync::Mutex;

/// The first object of the level's list, and where the next one is.
const OBJECTS: u32 = 0x0063_bcb8;
const NEXT: u32 = 0xb0 * 4;
/// Hero fields: id, "away" (hidden by a cutscene) at +0x3114, the pointer to the party flag.
const ID: u32 = 0x58;
const AWAY: u32 = 0xc45 * 4;
const FLAG_PTR: u32 = 0x9290 * 4;
/// An item's owner: a pointer to the owner's name.
const OWNER: u32 = 0x354;
/// Methods in the object's vtable (offsets): "is a hero", the name, "is an item".
const V_IS_HERO: u32 = 0x64;
const V_NAME: u32 = 0x18;
const V_IS_ITEM: u32 = 0x68;
/// `find_owner_item_stack` (f_0047d880): (item id, owner name) -> the owner's item of that id.
const FIND_STACK: u32 = 0x0047_d880;
/// `set_item_owner` (f_004adad0): thiscall on the item, (owner name).
const SET_OWNER: u32 = 0x004a_dad0;
/// `hero_update_held` (f_0042b300): thiscall on a hero, updates what the hero holds (the give calls it).
const HERO_UPDATE: u32 = 0x0042_b300;
/// Item fields: the pointers to the kind, the count and the place (1 = the bag).
const KIND: u32 = 0x368;
const COUNT: u32 = 0x36c;
const PLACE: u32 = 0x344;
const KIND_AMMO: u32 = 10;
/// Hero fields: the equipped weapon and armour (item pointers).
const EQUIPPED: [u32; 2] = [0x3250, 0x3258];

/// The hero whose items never change hands (she can only have her own attacks).
const KEEPS_ITEMS: &str = "Medusa";

/// An object's deleted mark (DELETEOBJECT; `world_object_remove` removes it in the next tick).
const DELETED: u32 = 0x60;

/// The party flag of each hero seen at the last call: (hero, flag). Only the game's thread
/// touches it.
static SEEN: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

fn vcall(c: &mut Cpu, obj: u32, method: u32) -> u32 {
    c.ecx = obj;
    call_guest(c, rd32(rd32(obj) + method), &[])
}

/// The heroes of the level (objects of kind 6 with a party flag). Also used by `studies.rs`.
pub fn heroes(c: &mut Cpu) -> Vec<u32> {
    let mut v = Vec::new();
    let mut o = rd32(OBJECTS);
    while o != 0 {
        // As HERO_EnableEnumerate does: ask the object if it is a hero before touching the flag
        // (enemies are kind 6 too and have no party flag; reading past a small object is junk).
        if vcall(c, o, V_IS_HERO) != 0 && rd32(o + FLAG_PTR) > 0x1_0000 {
            v.push(o);
        }
        o = rd32(o + NEXT);
    }
    v
}

pub fn flag(hero: u32) -> u32 {
    rd32(rd32(hero + FLAG_PTR))
}

fn same_name(a: u32, b: u32) -> bool {
    a > 0x1_0000 && b > 0x1_0000 && crate::cpu::read_cstr(a).eq_ignore_ascii_case(&crate::cpu::read_cstr(b))
}

/// Gives every item `hero` owns to `leader` the way the game's give does (see the top of the
/// file), nothing at all from Medusa. Returns (items moved, ammo stacks added to the leader's).
/// Also used by `save_repair.rs`.
pub fn give_items(c: &mut Cpu, hero: u32, leader: u32) -> (u32, u32) {
    let name = vcall(c, hero, V_NAME);
    if name > 0x1_0000 && crate::cpu::read_cstr(name).eq_ignore_ascii_case(KEEPS_ITEMS.as_bytes()) {
        return (0, 0);
    }
    let leader_name = vcall(c, leader, V_NAME);
    // The items first, then the changes: a change of owner must not affect the walk.
    let mut items = Vec::new();
    let mut o = rd32(OBJECTS);
    while o != 0 {
        // Only an item has an owner name at OWNER: ask first (other objects have junk there).
        if vcall(c, o, V_IS_ITEM) != 0 && rd32(o + OWNER) > 0x1_0000 && same_name(rd32(o + OWNER), name) {
            items.push(o);
        }
        o = rd32(o + NEXT);
    }
    let (mut moved, mut merged) = (0, 0);
    for item in items {
        let id = rd32(item + ID);
        if rd32(rd32(item + KIND)) == KIND_AMMO {
            let stack = call_guest(c, FIND_STACK, &[id, leader_name]);
            if stack != 0 && stack != item {
                let count = rd32(rd32(item + COUNT));
                wr32(rd32(stack + COUNT), rd32(rd32(stack + COUNT)).wrapping_add(count));
                wr32(rd32(item + COUNT), 0);
                merged += 1;
                continue;
            }
        } else {
            wr32(rd32(item + PLACE), 1);
            for field in EQUIPPED {
                if rd32(hero + field) == item {
                    wr32(hero + field, 0);
                }
            }
        }
        c.ecx = item;
        call_guest(c, SET_OWNER, &[leader_name]);
        moved += 1;
    }
    c.ecx = hero;
    call_guest(c, HERO_UPDATE, &[]);
    (moved, merged)
}

/// The party's leader: the hero in the party (as party_refresh counts it) with the lowest id.
pub fn leader(c: &mut Cpu) -> Option<u32> {
    heroes(c).into_iter().filter(|&h| flag(h) == 0 && rd32(h + AWAY) == 0 && rd32(h + DELETED) == 0).min_by_key(|&h| rd32(h + ID))
}

/// The hero of the level with this name (any case), in the party or not.
pub fn hero_named(c: &mut Cpu, name: &str) -> Option<u32> {
    heroes(c).into_iter().find(|&h| {
        let n = vcall(c, h, V_NAME);
        n > 0x1_0000 && String::from_utf8_lossy(&crate::cpu::read_cstr(n)).eq_ignore_ascii_case(name)
    })
}

/// Hook on `party_refresh` (f_00481ce0): always lets the original run.
pub fn refresh(c: &mut Cpu) -> bool {
    let now = heroes(c);
    let mut seen = SEEN.lock().unwrap();
    let left: Vec<u32> = now
        .iter()
        .copied()
        .filter(|&h| flag(h) != 0 && seen.iter().any(|&(s, f)| s == h && f == 0))
        .collect();
    *seen = now.iter().map(|&h| (h, flag(h))).collect();
    drop(seen);
    if left.is_empty() {
        return false;
    }
    let Some(leader) = leader(c) else { return false };
    let leader_name = vcall(c, leader, V_NAME);
    for hero in left {
        let name = vcall(c, hero, V_NAME);
        let (moved, merged) = give_items(c, hero, leader);
        eprintln!(
            "gorky17: {} left the party: {moved} items to {}, {merged} ammo stacks added to theirs",
            String::from_utf8_lossy(&crate::cpu::read_cstr(name)),
            String::from_utf8_lossy(&crate::cpu::read_cstr(leader_name))
        );
    }
    false
}

/// Hook on `world_object_remove` (f_00431ce0, cdecl (object); its callers pass only objects with
/// the deleted mark): a hero still in the party hands her items to the leader before she is
/// removed. Always lets the original run.
pub fn removed(c: &mut Cpu) -> bool {
    let hero = rd32(c.esp + 4);
    if hero == 0 || rd32(hero + DELETED) == 0 || vcall(c, hero, V_IS_HERO) == 0 || rd32(hero + FLAG_PTR) <= 0x1_0000 || flag(hero) != 0 {
        return false;
    }
    let Some(leader) = leader(c) else { return false };
    let (name, leader_name) = (vcall(c, hero, V_NAME), vcall(c, leader, V_NAME));
    let (moved, merged) = give_items(c, hero, leader);
    eprintln!(
        "gorky17: {} was deleted in the party: {moved} items to {}, {merged} ammo stacks added to theirs",
        String::from_utf8_lossy(&crate::cpu::read_cstr(name)),
        String::from_utf8_lossy(&crate::cpu::read_cstr(leader_name))
    );
    false
}
