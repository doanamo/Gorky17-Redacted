//! aim.rs: a click on the battle panel while aiming cancels the aim and works as a plain click.
//!
//! In a battle the game is in one *mode* at a time (`DAT_00651cbc` points at the mode's object;
//! each mode has an update and a draw function in its vtable). The normal mode's update
//! (`f_00451240`) first gives the mouse to the battle panel (`battle_panel_update`, `f_004b2440`:
//! hover, button presses, the hero portraits; it returns true when the mouse is over the panel)
//! and only when the panel took nothing does it look at the battle ground.
//!
//! The attack aiming mode's update (`aim_mode_update`, `f_00452520`) never asks the panel. The
//! panel is drawn, but a left click anywhere, over the panel too, goes to the tile `f_00497b90`
//! works out under the mouse, which can be a tile hidden behind the panel: the attack hits
//! something the player cannot see. Only a right click cancels (`aim_mode_cancel`, `f_00452a00`).
//!
//! **The hook** (`aim_mode_update` is a replacement hook, Source/Native/hooks.txt): on a left click
//! (bit 1 of the "pressed this frame" mask at 0x5358d8, what `f_00404810(1)` tests) with the panel
//! shown (0x5247d0), it calls `battle_panel_update`, as the normal mode does.
//! - It returns false (the mouse is not over the panel): the original runs as always.
//! - It returns true: the panel has used the click (a button pressed, a hero picked, or just the
//!   panel's background). The aim is cancelled with `aim_mode_cancel`, unless the click has
//!   already switched to another mode (a weapon button, a hero), and the update returns 1 like
//!   the original does after a right click.
//! The button's release is handled by the normal mode on the following frames, so the click works
//! as it does outside aiming.

use crate::cpu::{Cpu, rd8, rd32};
use crate::{call_guest, state};

/// `battle_panel_update` (f_004b2440): no arguments, returns true when the mouse is over the panel.
const BATTLE_PANEL_UPDATE: u32 = 0x004b_2440;
/// `aim_mode_cancel` (f_00452a00), fastcall: ecx = the aim mode's object.
const AIM_MODE_CANCEL: u32 = 0x0045_2a00;
/// The battle panel is shown (the normal mode tests it before `battle_panel_update`).
const PANEL_SHOWN: u32 = 0x0052_47d0;
/// The mouse buttons pressed since the last frame (bit 1 left, bit 2 right).
const PRESSED: u32 = 0x0053_58d8;
/// The current mode's object.
const CURRENT_MODE: u32 = 0x0065_1cbc;

/// `aim_mode_update` (f_00452520), fastcall: ecx = the aim mode's object, no arguments, returns
/// 1. Returns true if our code did its work instead (the original is then not run).
pub fn update(c: &mut Cpu) -> bool {
    if rd8(PANEL_SHOWN) == 0 || rd32(PRESSED) & 1 == 0 {
        return false;
    }
    let this = c.ecx;
    let over_panel = call_guest(c, BATTLE_PANEL_UPDATE, &[]) & 0xff != 0;
    c.ecx = this; // the original starts with it
    if !over_panel {
        return false;
    }
    let cancelled = rd32(CURRENT_MODE) == this;
    if cancelled {
        c.ecx = this;
        call_guest(c, AIM_MODE_CANCEL, &[]);
    }
    if state().trace {
        eprintln!("gorky17: aim: click on the battle panel, aim {}", if cancelled { "cancelled" } else { "replaced by the panel" });
    }
    c.eax = 1;
    c.esp += 4; // the return address: a plain `ret`
    true
}
