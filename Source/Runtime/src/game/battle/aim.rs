//! aim.rs: a click on the battle panel while choosing a target cancels that mode and works as a
//! plain click.
//!
//! In a battle the game is in one *mode* at a time (`DAT_00651cbc` points at the mode's object;
//! each mode has an update and a draw function in its vtable). The normal mode's update
//! (`battle_mode_update`, `f_00454fb0`) first gives the mouse to the battle panel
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
//!   attack aim), `f_00452ac0` (cursor frame 5) and `f_00452ec0` (the facing mode: turns the active
//!   hero toward a tile next to it; it calls the panel but then goes on to the ground even when the panel used the click);
//! - **unit** modes act on the unit under the mouse, found first among the hero portraits on the
//!   panel (`panel_portrait_at_mouse`, `f_004b1a20`), then on the ground: giving or using an item,
//!   out of battle and in a battle (`give_item_mode_update` `f_00450770`, `use_item_mode_update`
//!   `f_00450af0`, `battle_give_item_mode_update` `f_004536e0`, `battle_use_item_mode_update`
//!   `f_00453ce0`; item_reuse.rs also hooks `f_00450af0`).
//!   A click on a portrait is a target on purpose, so those clicks are left to the game.
//!
//! **The hook** (each update is a replacement hook, hooks.rs): on a left click (bit
//! 1 of the "pressed this frame" mask `MOUSE_PRESSED`, what `f_00404810(1)` tests) with the panel
//! shown (`PANEL_SHOWN`), and not on a portrait in a unit mode, it calls `battle_panel_update`, as
//! the normal mode does.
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

use crate::state;
use bridge::battle::{self, BattleMode};
use bridge::input::{LEFT_BUTTON, MOUSE_PRESSED};
use bridge::{Flow, Function};
use std::collections::BTreeSet;
use std::sync::Mutex;

/// The modes whose update has run so far (--trace-game prints each once).
static SEEN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

/// A target mode: its update function, its cancel function and whether the target can be a
/// hero portrait on the panel.
pub struct TargetMode {
    update: Function,
    cancel: fn(BattleMode),
    portraits: bool,
}

pub const AIM: TargetMode = TargetMode { update: battle::aim_mode_update::FUNCTION, cancel: battle::aim_mode_cancel, portraits: false };
pub const TARGET_GROUND: TargetMode =
    TargetMode { update: battle::target_ground_mode_update::FUNCTION, cancel: battle::target_ground_mode_cancel, portraits: false };
pub const FACING: TargetMode = TargetMode { update: battle::facing_mode_update::FUNCTION, cancel: battle::facing_mode_cancel, portraits: false };
pub const GIVE_ITEM: TargetMode =
    TargetMode { update: battle::give_item_mode_update::FUNCTION, cancel: battle::give_item_mode_cancel, portraits: true };
pub const USE_ITEM: TargetMode =
    TargetMode { update: battle::use_item_mode_update::FUNCTION, cancel: battle::use_item_mode_cancel, portraits: true };
pub const BATTLE_GIVE_ITEM: TargetMode = TargetMode {
    update: battle::battle_give_item_mode_update::FUNCTION,
    cancel: battle::battle_give_item_mode_cancel,
    portraits: true,
};
pub const BATTLE_USE_ITEM: TargetMode = TargetMode {
    update: battle::battle_use_item_mode_update::FUNCTION,
    cancel: battle::battle_use_item_mode_cancel,
    portraits: true,
};

/// A target mode's update has been called (`this`: the mode's object). Done: our code did its
/// work instead and returns 1, as the original does after a right click.
pub fn update(this: BattleMode, mode: &TargetMode) -> Flow<u32> {
    let function = mode.update;
    if state().trace_game && SEEN.lock().unwrap().insert(function.name()) {
        eprintln!("gorky17: aim: mode {function:#x} is running");
    }
    if !state().click_cancels_aim {
        return Flow::RunOriginal;
    }
    if !battle::PANEL_SHOWN.get() || MOUSE_PRESSED.get() & LEFT_BUTTON == 0 {
        return Flow::RunOriginal;
    }
    // A portrait is a target in the unit modes: the game's own code takes it.
    if mode.portraits && battle::panel_portrait_at_mouse().is_some() {
        return Flow::RunOriginal;
    }
    // Ask the panel whether the mouse is over it with the press hidden from it: it then only
    // looks (hover), and presses no button, picks no hero, opens nothing. The click only cancels
    // the mode; the panel's buttons work on the next click, as in the normal mode. (Letting the
    // panel act on the same click pressed buttons that were disabled in the mode, or left a
    // button looking pressed without doing anything, and could enter the mode again.)
    let pressed = MOUSE_PRESSED.get();
    MOUSE_PRESSED.set(pressed & !LEFT_BUTTON);
    if !battle::battle_panel_update() {
        MOUSE_PRESSED.set(pressed); // the click is the original's
        return Flow::RunOriginal;
    }
    let cancelled = battle::CURRENT_MODE.get() == Some(this);
    if cancelled {
        (mode.cancel)(this);
    }
    if state().trace_game {
        eprintln!(
            "gorky17: aim: click on the battle panel in mode {function:#x}, {}",
            if cancelled { "cancelled" } else { "mode already changed" }
        );
    }
    Flow::Done(1)
}
