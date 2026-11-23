//! aim.rs: a click on the battle panel while choosing a target cancels that mode and works as a
//! plain click.
//!
//! In a battle the game is in one *mode* at a time (`DAT_00651cbc` points at the mode's object;
//! each mode has an update and a draw function in its vtable). The normal mode's update
//! (`battle_mode_update`, `f_00451240`) first gives the mouse to the battle panel
//! (`battle_panel_update`, `f_004b2440`: hover, button presses, the hero portraits; it returns
//! true when the mouse is over the panel) and only when the panel took nothing does it look at
//! the battle ground.
//!
//! The modes in which the player picks a target do not. The panel is drawn, but a left click
//! anywhere, over the panel too, goes to the tile or the unit `f_00497b90` / `f_00454eb0` work
//! out under the mouse, which can lie behind the panel: the attack hits, or the item goes to,
//! something the player cannot see. Only a right click cancels (each mode has a cancel function
//! that puts the previous mode back). Seven modes, in two kinds (the names are guesses but the
//! code is the same pattern):
//! - **ground** modes act on the tile under the mouse: `aim_mode_update` (`f_00452520`, the
//!   attack aim), `f_00452ac0` (cursor frame 5) and `f_00452ec0` (a step next to the active hero;
//!   it calls the panel but then goes on to the ground even when the panel used the click);
//! - **unit** modes act on the unit under the mouse, found first among the hero portraits on the
//!   panel (`panel_portrait_at_mouse`, `f_004b1a20`), then on the ground: giving or using an item,
//!   out of battle and in a battle (`give_item_mode_update` `f_00450770`, `use_item_mode_update`
//!   `f_00450af0`, `battle_give_item_mode_update` `f_004536e0`, `battle_use_item_mode_update`
//!   `f_00453ce0`; item_reuse.rs also hooks `f_00450af0`).
//!   A click on a portrait is a target on purpose, so those clicks are left to the game.
//!
//! **The hook** (each update is a replacement hook, Source/Native/hooks.txt): on a left click (bit
//! 1 of the "pressed this frame" mask at 0x5358d8, what `f_00404810(1)` tests) with the panel
//! shown (0x5247d0), and not on a portrait in a unit mode, it calls `battle_panel_update`, as the
//! normal mode does.
//! The press is hidden from the panel during that call (bit 1 of the mask cleared), so the panel
//! only looks: it presses no button and picks no hero.
//! - It returns false (the mouse is not over the panel): the press is put back and the original
//!   runs as always.
//! - It returns true: the click only cancels the mode (its own cancel function, unless something
//!   has already switched to another mode) and the update returns 1 like the original does after a
//!   right click. The panel's buttons work from the next click, as in the normal mode. (Letting
//!   the panel act on the same click pressed buttons that are disabled in the mode, left a button
//!   looking pressed doing nothing, and could enter the same mode again, making it its own
//!   previous mode: a soft lock.)

use crate::cpu::{Cpu, rd8, rd32, wr32};
use crate::{call_guest, state};
use std::collections::BTreeSet;
use std::sync::Mutex;

/// The modes whose update has run so far (--trace prints each once).
static SEEN: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());

/// A target mode: its update function, its cancel function (fastcall, ecx = the mode's object)
/// and whether the target can be a hero portrait on the panel.
struct Mode {
    update: u32,
    cancel: u32,
    portraits: bool,
}

const MODES: [Mode; 7] = [
    Mode { update: 0x0045_2520, cancel: 0x0045_2a00, portraits: false }, // aim_mode_update
    Mode { update: 0x0045_2ac0, cancel: 0x0045_2e50, portraits: false },
    Mode { update: 0x0045_2ec0, cancel: 0x0045_3680, portraits: false },
    Mode { update: 0x0045_0770, cancel: 0x0045_0a90, portraits: true },
    Mode { update: 0x0045_0af0, cancel: 0x0045_0e80, portraits: true },
    Mode { update: 0x0045_36e0, cancel: 0x0045_3c80, portraits: true },
    Mode { update: 0x0045_3ce0, cancel: 0x0045_4230, portraits: true },
];

/// `battle_panel_update` (f_004b2440): no arguments, returns true when the mouse is over the panel.
const BATTLE_PANEL_UPDATE: u32 = 0x004b_2440;
/// `panel_portrait_at_mouse` (f_004b1a20): no arguments, returns the hero whose portrait is under
/// the mouse, or 0.
const PORTRAIT_AT_MOUSE: u32 = 0x004b_1a20;
/// The battle panel is shown (the normal mode tests it before `battle_panel_update`).
const PANEL_SHOWN: u32 = 0x0052_47d0;
/// The mouse buttons pressed since the last frame (bit 1 left, bit 2 right).
const PRESSED: u32 = 0x0053_58d8;
/// The current mode's object.
const CURRENT_MODE: u32 = 0x0065_1cbc;

/// A target mode's update (`function`; fastcall: ecx = the mode's object, no arguments, returns
/// 1) has been called. Returns true if our code did its work instead (the original is then not
/// run).
pub fn update(c: &mut Cpu, function: u32) -> bool {
    if state().trace && SEEN.lock().unwrap().insert(function) {
        eprintln!("gorky17: aim: mode {function:#x} is running");
    }
    if rd8(PANEL_SHOWN) == 0 || rd32(PRESSED) & 1 == 0 {
        return false;
    }
    let Some(mode) = MODES.iter().find(|m| m.update == function) else {
        return false;
    };
    let this = c.ecx;
    // A portrait is a target in the unit modes: the game's own code takes it.
    if mode.portraits && call_guest(c, PORTRAIT_AT_MOUSE, &[]) != 0 {
        c.ecx = this;
        return false;
    }
    // Ask the panel whether the mouse is over it with the press hidden from it: it then only
    // looks (hover), and presses no button, picks no hero, opens nothing. The click only cancels
    // the mode; the panel's buttons work on the next click, as in the normal mode. (Letting the
    // panel act on the same click pressed buttons that were disabled in the mode, or left a
    // button looking pressed without doing anything, and could enter the mode again.)
    let pressed = rd32(PRESSED);
    wr32(PRESSED, pressed & !1);
    let over_panel = call_guest(c, BATTLE_PANEL_UPDATE, &[]) & 0xff != 0;
    c.ecx = this; // the original starts with it
    if !over_panel {
        wr32(PRESSED, pressed); // the click is the original's
        return false;
    }
    let cancelled = rd32(CURRENT_MODE) == this;
    if cancelled {
        c.ecx = this;
        call_guest(c, mode.cancel, &[]);
    }
    if state().trace {
        eprintln!(
            "gorky17: aim: click on the battle panel in mode {function:#x}, {}",
            if cancelled { "cancelled" } else { "mode already changed" }
        );
    }
    c.eax = 1;
    c.esp += 4; // the return address: a plain `ret`
    true
}
