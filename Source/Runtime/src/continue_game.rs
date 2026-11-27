//! continue_game.rs: a "continue" item at the top of the main menu that loads the newest save.
//!
//! **The original's menu** (`f_004134e0`, built each time the menu screen is entered, torn down
//! by `f_00416100`): one root menu object (0x56e204) whose items are objects with a vtable, a
//! text (+8) and, for a plain button, a callback (+0xc, `f_00414a30` sets it; vtable 0x5084c4).
//! `f_00412dc0` (thiscall on the menu) appends an item (+0x28 array, +0x2c end, +0x18 count); the
//! items are laid out in array order. "Resume" exists only in a running game (0x592840 != 0).
//! A click on a save slot of the load menu (`f_00415470`, activate) does: `sprintf(buf, "%d",
//! slot)`, check the file opens (`f_0044a910(9, buf)` is its path, `fopen`/`fclose`), fade
//! (`f_004200b0`), `f_00472400(path)` loads, `f_00416100()` leaves the menu.
//!
//! **Here** `f_004134e0` is hooked (replace): the original builds the menu, then in the main menu
//! (no game running) with at least one save we add a button before "new game". Its callback is a
//! placeholder address of ours (like a Windows function): when clicked it picks the newest
//! numbered slot (`SaveGame\1.sav`-`30.sav` by last-write time, as the game's own search for the
//! newest, `f_00412f70`; `battle.sav` is not a slot) and does what a click on that slot does.

use bridge::raw::call_guest;
use bridge::raw::{Cpu, rd32, wr8, wr32, write_bytes};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

const BUILD_MENU: u32 = 0x0041_34e0;
const ROOT_MENU: u32 = 0x0056_e204;
/// Non-zero while a game is running (the menu then has "resume").
const GAME_RUNNING: u32 = 0x0059_2840;
/// The load menu's slots.
const SLOTS: u32 = crate::quick_save::SLOT;
/// The callback's name for the placeholder address (main.rs dispatch).
pub const CALLBACK: &str = "GORKY17!continue_game";
/// The button's text, in the style of the menu's others.
const TEXT: &[u8] = b"continue\0";

// The game's functions we call (all cdecl unless noted).
const MALLOC: u32 = 0x0040_2950;
const SPRINTF: u32 = 0x004f_7355;
const SAVE_PATH: u32 = 0x0044_a910;
const FOPEN: u32 = 0x004f_6883;
const FCLOSE: u32 = 0x004f_6896;
const PLAY_SOUND: u32 = 0x0043_27f0;
const FADE: u32 = 0x0042_00b0;
const LOAD_SAVE: u32 = 0x0047_2400;
const LEAVE_MENU: u32 = 0x0041_6100;
/// thiscall: set the item's text (arg: text); set callback (args: function, text or 0); add an
/// item to a menu (arg: item).
const ITEM_SET_TEXT: u32 = 0x0041_4740;
const ITEM_SET_CALLBACK: u32 = 0x0041_4a30;
const MENU_ADD: u32 = 0x0041_2dc0;
/// Item vtables: the plain item (text only) and the button (with callback).
const VTABLE_ITEM: u32 = 0x0050_84f4;
const VTABLE_BUTTON: u32 = 0x0050_84c4;
/// Data: the format "%d", the mode "rb", the sound names, the sound's data and volume 1.0.
const FMT_D: u32 = 0x0051_c948;
const MODE_RB: u32 = 0x0051_dbec;
const SND_KEYACCEPT: u32 = 0x0051_dbf0;
const SND_DATA: u32 = 0x0069_71f8;
const ONE: u32 = 0x3f80_0000;
const FADE_STEP: u32 = 0xbd4c_cccd;
const FADE_FLAG: u32 = 0x0059_2850;

static BUILDING: AtomicBool = AtomicBool::new(false);

/// The newest numbered save slot (1-30), by last-write time; None without saves.
pub fn newest_slot() -> Option<u32> {
    let files = &crate::state().files;
    let mut best: Option<(u32, SystemTime)> = None;
    for n in 1..=SLOTS {
        let Some(path) = files.host_path(&format!("SaveGame\\{n}.sav")) else { continue };
        let Ok(time) = std::fs::metadata(path).and_then(|m| m.modified()) else { continue };
        // Strictly newer, like the game's CompareFileTime == 1: the lowest slot wins a tie.
        if best.is_none_or(|(_, t)| time > t) {
            best = Some((n, time));
        }
    }
    best.map(|(n, _)| n)
}

/// Hook on `f_004134e0` (replace): lets the original build the menu, then adds our button.
pub fn build_menu(c: &mut Cpu) -> bool {
    if BUILDING.swap(true, Ordering::Relaxed) {
        return false; // our own call of the original
    }
    call_guest(c, BUILD_MENU, &[]);
    BUILDING.store(false, Ordering::Relaxed);
    crate::quick_save::add_slots(c);
    if rd32(GAME_RUNNING) == 0 {
        if let Some(slot) = newest_slot() {
            add_button(c);
            eprintln!("gorky17: main menu: continue button added (newest save: slot {slot})");
        }
    }
    c.esp += 4; // return as the original does (no arguments)
    true
}

/// Adds the button as the first item of the root menu.
fn add_button(c: &mut Cpu) {
    let saved = c.esp;
    // The text must be in guest memory for the game to copy: on the stack below the live part.
    let text = c.esp - 0x40;
    c.esp = text;
    write_bytes(text, TEXT);
    let item = call_guest(c, MALLOC, &[0x14]);
    wr32(item, VTABLE_ITEM);
    wr8(item + 4, 1);
    wr32(item + 8, 0);
    c.ecx = item;
    call_guest(c, ITEM_SET_TEXT, &[text]);
    wr32(item, VTABLE_BUTTON);
    wr32(item + 0x10, 0);
    c.ecx = item;
    let callback = crate::kernel32::placeholder(CALLBACK);
    call_guest(c, ITEM_SET_CALLBACK, &[callback, 0]);
    let menu = rd32(ROOT_MENU);
    c.ecx = menu;
    call_guest(c, MENU_ADD, &[item]);
    c.esp = saved;
    // The item went last; move it to the front (the array at +0x28, the count at +0x18).
    let array = rd32(menu + 0x28);
    let count = rd32(menu + 0x18);
    for i in (1..count).rev() {
        wr32(array + 4 * i, rd32(array + 4 * (i - 1)));
    }
    wr32(array, item);
}

/// Whether the slot's save file exists (as the load menu checks: it opens).
pub fn slot_exists(slot: u32) -> bool {
    crate::state().files.host_path(&format!("SaveGame\\{slot}.sav")).is_some_and(|p| p.is_file())
}

/// Does what a click on the slot in the load menu does (`f_00415470`): sound, fade, load, and
/// (`leave_menu`, from a menu) leave the menu.
pub fn load_slot(c: &mut Cpu, slot: u32, leave_menu: bool) {
    let saved = c.esp;
    let buf = c.esp - 0x40;
    c.esp = buf;
    call_guest(c, SPRINTF, &[buf, FMT_D, slot]);
    let path = call_guest(c, SAVE_PATH, &[9, buf]);
    let file = call_guest(c, FOPEN, &[path, MODE_RB]);
    if file != 0 {
        call_guest(c, PLAY_SOUND, &[SND_KEYACCEPT, SND_DATA, ONE]);
        call_guest(c, FCLOSE, &[file]);
        wr32(FADE_FLAG, ONE);
        call_guest(c, FADE, &[0, FADE_STEP]);
        let path = call_guest(c, SAVE_PATH, &[9, buf]);
        eprintln!("gorky17: loading slot {slot}");
        call_guest(c, LOAD_SAVE, &[path]);
        if leave_menu {
            call_guest(c, LEAVE_MENU, &[]);
        }
    }
    c.esp = saved;
}

/// The button was clicked (the callback, cdecl, one argument): loads the newest save.
pub fn call(c: &mut Cpu, name: &str) -> bool {
    if name != CALLBACK {
        return false;
    }
    if let Some(slot) = newest_slot() {
        load_slot(c, slot, true);
    }
    c.esp += 4; // ret
    true
}
