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
//! **Here** `party_refresh` is hooked at its start (the flags are already set). We remember each
//! hero's flag from the previous call; a hero whose flag has just gone from 0 to 1 passes every
//! item it owns to the leader (the hero in the party with the lowest id), by pointing the item's
//! owner at the leader's name. Exception: the hero's own special items, the game's table of
//! `hero_has_special_item` (`f_00481f50`, the heroes with weapons only they use, such as Medusa's),
//! stay with them. Heroes who have not joined yet (flag 1 from the start) never go from 0 to 1,
//! so their items stay put.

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
/// `hero_has_special_item` (f_00481f50): (hero id, item id) -> 1 if the item is the hero's own.
const HAS_SPECIAL: u32 = 0x0048_1f50;

/// The party flag of each hero seen at the last call: (hero, flag). Only the game's thread
/// touches it.
static SEEN: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

fn vcall(c: &mut Cpu, obj: u32, method: u32) -> u32 {
    c.ecx = obj;
    call_guest(c, rd32(rd32(obj) + method), &[])
}

/// The heroes of the level (objects of kind 6 with a party flag).
fn heroes(c: &mut Cpu) -> Vec<u32> {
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

fn flag(hero: u32) -> u32 {
    rd32(rd32(hero + FLAG_PTR))
}

fn same_name(a: u32, b: u32) -> bool {
    a > 0x1_0000 && b > 0x1_0000 && crate::cpu::read_cstr(a).eq_ignore_ascii_case(&crate::cpu::read_cstr(b))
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
    // The leader: the hero in the party (as party_refresh counts it) with the lowest id.
    let leader = now
        .iter()
        .copied()
        .filter(|&h| flag(h) == 0 && rd32(h + AWAY) == 0)
        .min_by_key(|&h| rd32(h + ID));
    let Some(leader) = leader else { return false };
    let leader_name = vcall(c, leader, V_NAME);
    for hero in left {
        let name = vcall(c, hero, V_NAME);
        let mut moved = 0;
        let mut kept = 0;
        let mut o = rd32(OBJECTS);
        while o != 0 {
            let next = rd32(o + NEXT);
            // Only an item has an owner name at OWNER: ask first (other objects have junk there).
            if vcall(c, o, V_IS_ITEM) != 0 && rd32(o + OWNER) > 0x1_0000 && same_name(rd32(o + OWNER), name) {
                if call_guest(c, HAS_SPECIAL, &[rd32(hero + ID), rd32(o + ID)]) & 0xff != 0 {
                    kept += 1;
                } else {
                    wr32(o + OWNER, leader_name);
                    moved += 1;
                }
            }
            o = next;
        }
        eprintln!(
            "gorky17: {} left the party: {moved} items to {}, {kept} special ones kept",
            String::from_utf8_lossy(&crate::cpu::read_cstr(name)),
            String::from_utf8_lossy(&crate::cpu::read_cstr(leader_name))
        );
    }
    false
}
