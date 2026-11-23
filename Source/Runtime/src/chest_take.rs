//! chest_take.rs: ammo taken from a chest no longer vanishes when the hero has no stack of it.
//!
//! **The original's bug** (RUNTIME.md, "Darts vanish when
//! taken from a chest"): `chest_take_items` (f_004570c0, fastcall, `this` = the chest window)
//! walks the picked rows. For an item of kind 10 (ammo, a count in the item) it asks
//! `find_owner_item_stack` (f_0047d880) for the active hero's own stack of the same item id, adds
//! the count to it if there is one, and flags the chest's item deleted either way. A hero
//! without a stack of that ammo loses the count. Any other item gets the script command
//! "SetOwner" (`set_item_owner`, f_004adad0) and keeps its object.
//!
//! **The hook** (`replace`): before the original runs, every picked ammo item the hero has no
//! stack for gets its kind pointer (item+0x368, a pointer to the kind number) pointed at the kind
//! number of an item of another kind (kind 0x14, found in the item list), so the original gives
//! it to the hero with SetOwner: the item becomes the hero's stack, count and all. Only the first
//! such item of each item id is changed, so a second one of the same id finds that new stack and
//! is added to it. The pointers are put back when the original returns. Everything else is the
//! original's. `--original-chests` turns the hook off.
//!
//! Window layout (decompiled): +0x64 is 0 while the window takes (the original does nothing
//! when it is above 0), +0x84 the number of rows, row i at +0x88 + 0x40 * i: +4 "available" byte,
//! +5 "picked" byte, +8 the number of items, +0x10 the item pointers.

use crate::call_guest;
use crate::cpu::{Cpu, rd32, wr32};
use std::sync::atomic::{AtomicBool, Ordering};

const TAKE: u32 = 0x0045_70c0;
const FIND_STACK: u32 = 0x0047_d880;
const ITEM_LIST: u32 = 0x0063_bcb8;
const HERO: u32 = 0x0065_1cb0;
const NEXT: u32 = 0x2c0;
const ID: u32 = 0x58;
const KIND: u32 = 0x368;
const KIND_AMMO: u32 = 10;
const KIND_OTHER: u32 = 0x14;
const ROW: u32 = 0x40;

/// Inside our call of the original: the hook lets it run.
static TAKING: AtomicBool = AtomicBool::new(false);

fn byte(addr: u32) -> u8 {
    (rd32(addr & !3) >> (8 * (addr & 3))) as u8
}

/// The vtable's "is an item" method (as in item_reuse.rs).
const V_IS_ITEM: u32 = 0x68;
/// Anything below this is not a guest pointer.
const MIN_POINTER: u32 = 0x1_0000;

/// The kind number of an item whose kind pointer is a real pointer; 0 otherwise.
fn kind(item: u32) -> u32 {
    let p = rd32(item + KIND);
    if p < MIN_POINTER { 0 } else { rd32(p) }
}

/// `chest_take_items` has been called. True: done here (through the original).
pub fn take(c: &mut Cpu) -> bool {
    if TAKING.load(Ordering::Relaxed) || crate::state().original_chests {
        return false;
    }
    let this = c.ecx;
    let rows = rd32(this + 0x84) as i32;
    if rd32(this + 0x64) as i32 >= 1 || !(1..=64).contains(&rows) {
        return false;
    }
    // The kind number of an item of another kind, from the item list.
    let mut other = 0;
    let mut item = rd32(ITEM_LIST);
    let mut n = 0;
    while item != 0 && n < 100_000 {
        // The list holds every object of the level (characters, effects, ...): only items have a
        // kind pointer at +0x368. Asking each object's own "is an item" method (the crash this
        // fixes: another object's +0x368 held 0x7472).
        c.ecx = item;
        if call_guest(c, rd32(rd32(item) + V_IS_ITEM), &[]) != 0 && kind(item) == KIND_OTHER {
            other = rd32(item + KIND);
            break;
        }
        item = rd32(item + NEXT);
        n += 1;
    }
    if other == 0 {
        return false;
    }
    // The active hero's name: hero object (0x651cb0), virtual function at +0x18 (thiscall).
    let hero = rd32(HERO);
    c.ecx = hero;
    let name = call_guest(c, rd32(rd32(hero) + 0x18), &[]);
    let mut changed: Vec<(u32, u32)> = Vec::new();
    let mut ids: Vec<u32> = Vec::new();
    for row in 0..rows as u32 {
        let r = this + 0x88 + ROW * row;
        if byte(r + 4) == 0 || byte(r + 5) == 0 {
            continue;
        }
        for j in 0..rd32(r + 8).min(64) {
            let item = rd32(r + 0x10 + 4 * j);
            if item == 0 || kind(item) != KIND_AMMO {
                continue;
            }
            let id = rd32(item + ID);
            if ids.contains(&id) || call_guest(c, FIND_STACK, &[id, name]) != 0 {
                continue;
            }
            ids.push(id);
            changed.push((item, rd32(item + KIND)));
            wr32(item + KIND, other);
        }
    }
    if !changed.is_empty() {
        eprintln!("gorky17: chest: {} ammo item(s) the hero has no stack for are given to the hero", changed.len());
    }
    c.ecx = this;
    TAKING.store(true, Ordering::Relaxed);
    let result = call_guest(c, TAKE, &[]);
    TAKING.store(false, Ordering::Relaxed);
    for (item, kind_pointer) in changed {
        wr32(item + KIND, kind_pointer);
    }
    c.eax = result;
    c.esp += 4; // pops the return address; the function has no arguments
    true
}
