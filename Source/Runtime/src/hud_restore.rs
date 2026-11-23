//! hud_restore.rs: the interface panel (the HUD) hidden with Space comes back by itself when a
//! battle starts or ends, a cutscene starts or ends, or a new location has loaded (the user
//! asked for it: pressed by accident, the hidden panel looked lost).
//!
//! **The original:** `game_keys_update` (`f_0045a870`) flips the "panel shown" byte 0x5247d0
//! on Space. Only `load_interface_sprites` (`f_0045a190`, at start) and `f_004b23d0` (a panel
//! button) ever set it back to 1, so a panel hidden on one location stays hidden through
//! battles, cutscenes and location changes until Space is pressed again.
//!
//! **The change:** once per drawn frame (`draw_screen`, f_00405e10, hooked by ui_mouse.rs) we
//! compare "a battle is running" (0x696ea0 non-zero) and "the cutscene letterbox is on"
//! (PANORAMA_ON, 0x64eb14 non-zero) with the last frame's; on any change the byte is set to 1.
//! The end of the loading screen (`stop_loading_animation`, f_004110a0: every location change,
//! battles and loaded saves included) does the same. Space still hides the panel as before
//! between those moments. `--original-hud` turns this off.

use crate::cpu::{rd32, wr8};
use std::sync::atomic::{AtomicU32, Ordering};

/// The "panel shown" byte flipped by Space (1 shown, 0 hidden).
const PANEL_SHOWN: u32 = 0x0052_47d0;
/// Non-zero while a battle is running.
const IN_BATTLE: u32 = 0x0069_6ea0;
/// Non-zero while the cutscene letterbox is on (PANORAMA_ON).
const PANORAMA: u32 = 0x0064_eb14;

/// Last frame's state: bit 0 a battle, bit 1 a cutscene.
static LAST: AtomicU32 = AtomicU32::new(0);

/// Called on every `draw_screen`: shows the panel when a battle or a cutscene starts or ends.
pub fn frame() {
    let now = (rd32(IN_BATTLE) != 0) as u32 | ((rd32(PANORAMA) != 0) as u32) << 1;
    let last = LAST.swap(now, Ordering::Relaxed);
    let changed = now ^ last;
    if changed & 1 != 0 {
        restore(if now & 1 != 0 { "battle started" } else { "battle ended" });
    }
    if changed & 2 != 0 {
        restore(if now & 2 != 0 { "cutscene started" } else { "cutscene ended" });
    }
}

/// Shows the panel if Space had hidden it (unless `--original-hud`).
pub fn restore(why: &str) {
    if crate::state().original_hud || crate::cpu::rd8(PANEL_SHOWN) != 0 {
        return;
    }
    wr8(PANEL_SHOWN, 1);
    eprintln!("gorky17: hud: shown again ({why})");
}
