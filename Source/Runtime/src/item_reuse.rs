//! item_reuse.rs: after an item is used on a hero (a bandage, a medikit), the next one of the same
//! kind stays picked, so the player can use it on another hero without opening the item list
//! again (TODO.md: "Using an item should keep that item as the active selected item"; the user
//! asked for it).
//!
//! **The original:** out of battle, a click on an item in the item list (`item_list_update`,
//! `f_004b0f90`, here item_list.rs; the list opens with the arrow right of the hand on the panel)
//! puts the item in the active hero's hand (hero+0x3250; the weapon there goes back to the bag)
//! and enters the *use mode* `use_item_mode_update` (`f_00450af0`; the mode object holds the item
//! at +0x68 and the previous mode at +0x6c; `use_item_mode_enter` `f_00450ad0`). A left click on a
//! hero (portrait or on the ground) uses the item: `use_healing_item` (`f_0047b900`) heals through
//! `hero_apply_healing_item` (`f_0048ff50`), takes the item out of the hand (`hero_unequip_item`
//! `f_0042b2d0`, which also clears its owner) and marks it deleted (+0x60). Every item of a
//! "stack" is an object of its own: the list only counts the hero's items with the same id. Then
//! the mode ends (`f_00450e80` puts the previous mode back), the hand is empty, and the next
//! bandage has to be picked from the list again.
//!
//! **The hook** (`replace` on `use_item_mode_update`, after aim.rs): runs the original update
//! itself (a flag lets that call through). When the click used the item (its deleted mark went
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
//! four bandages in one turn (2026-11-23), so battles keep the original.
//! `--original-item-use` turns it off.

use crate::cpu::{Cpu, rd32, read_cstr, wr32};
use crate::{call_guest, state};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Set while our code calls the original update (rt_replaced then lets it run).
static CALLING: AtomicBool = AtomicBool::new(false);
/// The mode object we kept current after a use, and the hero who used the item (0 if none).
static KEPT_MODE: AtomicU32 = AtomicU32::new(0);
static KEPT_HERO: AtomicU32 = AtomicU32::new(0);
/// The item we put in that mode (a mode entered again from the list holds another one).
static KEPT_ITEM: AtomicU32 = AtomicU32::new(0);

/// `use_item_mode_update` (f_00450af0; fastcall, ecx = the mode's object, returns 1).
pub const USE_ITEM_MODE_UPDATE: u32 = 0x0045_0af0;
/// Its cancel (f_00450e80; fastcall, ecx = the mode's object): the previous mode back.
const USE_ITEM_MODE_CANCEL: u32 = 0x0045_0e80;
/// The mode object's fields: the item, the previous mode.
const MODE_ITEM: u32 = 0x68;
const MODE_PREVIOUS: u32 = 0x6c;

/// The current mode's object.
const CURRENT_MODE: u32 = 0x0065_1cbc;
/// The active hero.
const HERO: u32 = 0x0065_1cb0;
/// The level's objects: the list's head, an object's next.
const OBJECTS: u32 = 0x0063_bcb8;
const NEXT: u32 = 0x2c0;
/// Object fields: the item id, the deleted mark, the pointer to the place (1 bag, 0xb hand), the
/// pointer to the owner's name.
const ID: u32 = 0x58;
const DELETED: u32 = 0x60;
const PLACE: u32 = 0x344;
const OWNER: u32 = 0x354;
const PLACE_BAG: u32 = 1;
const PLACE_HAND: u32 = 0xb;
/// The vtable's "is an item" method.
const V_IS_ITEM: u32 = 0x68;
/// Hero field: the item in the hand.
const HAND: u32 = 0x3250;
/// `item_set_place` (f_004add00): thiscall on an item, (place).
const ITEM_SET_PLACE: u32 = 0x004a_dd00;
/// `hero_update_held` (f_0042b300): thiscall on a hero, updates what the hero holds.
const HERO_UPDATE_HELD: u32 = 0x0042_b300;

/// True while our own call of the original update runs: the hook must let it through.
pub fn calling_original() -> bool {
    CALLING.load(Ordering::Relaxed)
}

/// The name of an item's owner (empty if none).
fn owner_name(item: u32) -> Vec<u8> {
    let name = rd32(item + OWNER);
    if name > 0x1_0000 { read_cstr(name) } else { Vec::new() }
}

/// Another item with `used`'s id owned by `owner`, in the bag or the hand and not deleted; 0 if
/// none. (The owner is read before the use: taking the item out of the hand clears its owner.)
fn next_of_kind(c: &mut Cpu, used: u32, owner: &[u8]) -> u32 {
    let id = rd32(used + ID);
    if owner.is_empty() {
        return 0;
    }
    let mut o = rd32(OBJECTS);
    while o != 0 {
        if o != used && rd32(o + ID) == id && rd32(o + DELETED) == 0 {
            c.ecx = o;
            let is_item = call_guest(c, rd32(rd32(o) + V_IS_ITEM), &[]) != 0;
            let place = rd32(o + PLACE);
            if is_item && place > 0x1_0000 && [PLACE_BAG, PLACE_HAND].contains(&rd32(place)) && owner_name(o).eq_ignore_ascii_case(owner) {
                return o;
            }
        }
        o = rd32(o + NEXT);
    }
    0
}

/// `use_item_mode_update` has been called and aim.rs did not take it. Returns true if our code
/// did the work (the original then is not run again).
pub fn update(c: &mut Cpu) -> bool {
    if state().original_item_use || calling_original() {
        return false;
    }
    let this = c.ecx;
    let hero = rd32(HERO);
    // A mode we kept: end it once it no longer fits (another active hero, the item gone).
    let item = rd32(this + MODE_ITEM);
    if KEPT_MODE.load(Ordering::Relaxed) == this && KEPT_ITEM.load(Ordering::Relaxed) == item {
        if hero != KEPT_HERO.load(Ordering::Relaxed) || item == 0 || rd32(item + DELETED) != 0 {
            KEPT_MODE.store(0, Ordering::Relaxed);
            if rd32(CURRENT_MODE) == this {
                c.ecx = this;
                call_guest(c, USE_ITEM_MODE_CANCEL, &[]);
            }
            if state().trace {
                eprintln!("gorky17: item reuse: kept mode ended (hero or item changed)");
            }
            c.eax = 1;
            c.esp += 4; // a plain `ret`
            return true;
        }
    }
    let was_deleted = item == 0 || rd32(item + DELETED) != 0;
    let owner = if was_deleted { Vec::new() } else { owner_name(item) };
    CALLING.store(true, Ordering::Relaxed);
    c.ecx = this;
    let result = call_guest(c, USE_ITEM_MODE_UPDATE, &[]);
    CALLING.store(false, Ordering::Relaxed);
    let used = !was_deleted && rd32(item + DELETED) != 0;
    if used {
        KEPT_MODE.store(0, Ordering::Relaxed);
        let previous = rd32(this + MODE_PREVIOUS);
        let ended_by_cancel = rd32(CURRENT_MODE) == previous && previous != this;
        let next = if ended_by_cancel && rd32(HERO) == hero && hero != 0 { next_of_kind(c, item, &owner) } else { 0 };
        if next != 0 {
            wr32(this + MODE_ITEM, next);
            wr32(CURRENT_MODE, this); // as its enter function did; the previous mode stays at +0x6c
            if rd32(hero + HAND) == 0 {
                wr32(hero + HAND, next);
                c.ecx = next;
                call_guest(c, ITEM_SET_PLACE, &[PLACE_HAND]);
                c.ecx = hero;
                call_guest(c, HERO_UPDATE_HELD, &[]);
            }
            KEPT_MODE.store(this, Ordering::Relaxed);
            KEPT_HERO.store(hero, Ordering::Relaxed);
            KEPT_ITEM.store(next, Ordering::Relaxed);
        }
        eprintln!(
            "gorky17: item reuse: item {:#x} used, {}",
            rd32(item + ID),
            if next != 0 { "the next one stays picked" } else { "none left: the mode ends" }
        );
    }
    c.eax = result;
    c.esp += 4; // a plain `ret`
    true
}
