//! panel_hero.rs: the battle panel's item list (the backpack button) stays open when the player
//! switches the active hero, showing the new hero's items, in walk mode and in combat (the
//! user asked for it; TODO.md).
//!
//! **The original:** `set_active_hero` (`f_0045acb0`) stores the new hero at 0x651cb0 and calls
//! `panel_hero_changed` (`f_004b2c30`, cdecl, one argument: the hero; its only caller, at
//! 0x45ad05). That function always clears the item list's open flag 0x6c6248 (0x4b2c3a). The
//! two other popups follow the hero instead: if the stats popup (0x6c624a) or the weapon skills
//! popup (0x6c6249) is open and the hero is not the last one shown (0x6c6028), it opens it again
//! for the new hero. Then it calls `f_004b2ca0`(1) and stores 0x6c6028 = hero. The list is
//! exclusive with those two popups (opening it clears 0x6c6249 and 0x6c624a at 0x4b2a6b), so
//! while it is open neither popup is, and the original's whole work is: close the list,
//! `f_004b2ca0`(1), remember the hero.
//!
//! **The hook** (`replace` on `panel_hero_changed`): when the list is open and no item is being
//! picked (0x6c624b), it does that work but keeps the list open, refilled for the new hero the
//! way the backpack button opens it (`item_list_open` `f_004b0ed0`, thiscall on 0x6c61e0: the
//! active hero's items and scroll position). Otherwise the original runs.
//! `--original-item-list-switch` turns it off.

use crate::call_guest;
use crate::cpu::{Cpu, rd32, rd8, wr32};

/// The item list's open flag (byte).
const OPEN_FLAG: u32 = 0x006c_6248;
/// Set while an item from the list waits for a target (byte; item_list.rs).
const PICKING: u32 = 0x006c_624b;
/// The hero the panel last showed.
const LAST_HERO: u32 = 0x006c_6028;
/// The item list panel (`item_list_open`'s this).
const ITEM_LIST: u32 = 0x006c_61e0;
const ITEM_LIST_OPEN: u32 = 0x004b_0ed0;
/// `f_004b2ca0`: called by the original with 1 at its end (battle panel refresh; not studied).
const PANEL_REFRESH: u32 = 0x004b_2ca0;

/// Hook on `panel_hero_changed` (f_004b2c30): true when it did the function's work itself.
pub fn hero_changed(c: &mut Cpu) -> bool {
    if rd8(OPEN_FLAG) == 0 || rd8(PICKING) != 0 || crate::state().original_item_list_switch {
        return false;
    }
    let hero = rd32(c.esp + 4);
    if hero != rd32(LAST_HERO) {
        c.ecx = ITEM_LIST;
        call_guest(c, ITEM_LIST_OPEN, &[]);
        eprintln!("gorky17: item list: kept open for hero {hero:#x}");
    }
    call_guest(c, PANEL_REFRESH, &[1]);
    wr32(LAST_HERO, hero);
    c.esp += 4; // ret: cdecl, the caller pops the argument
    true
}
