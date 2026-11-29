//! hud_restore.rs: the interface panel (the HUD) hidden with Space comes back by itself when a
//! battle starts or ends, a cutscene starts or ends, or a new location has loaded (pressed by
//! accident, the hidden panel looks lost).
//!
//! **The original:** `game_keys_update` (`f_0045a870`) flips the "panel shown" byte
//! (`battle::PANEL_SHOWN`) on Space. Only `load_interface_sprites` (`f_0045a190`, at start) and `f_004b23d0` (a panel
//! button) ever set it back to 1, so a panel hidden on one location stays hidden through
//! battles, cutscenes and location changes until Space is pressed again.
//!
//! **The change:** once per drawn frame (`draw_screen`, f_00405e10, hooked by ui_mouse.rs) we
//! compare "a battle is running" and "the cutscene letterbox is on" (PANORAMA_ON) with the last
//! frame's; on any change the byte is set to 1.
//! The end of the loading screen (`stop_loading_animation`, f_004110a0: every location change,
//! battles and loaded saves included) does the same. Space still hides the panel as before
//! between those moments. `--no-panel-returns` turns this off.

use bridge::battle::{BATTLE_RUNNING, PANEL_SHOWN};
use bridge::location::PANORAMA_ON;
use std::sync::atomic::{AtomicU32, Ordering};

/// Last frame's state: bit 0 a battle, bit 1 a cutscene.
static LAST: AtomicU32 = AtomicU32::new(0);

/// Called on every `draw_screen`: shows the panel when a battle or a cutscene starts or ends.
pub fn frame() {
    let now = (BATTLE_RUNNING.get() != 0) as u32 | ((PANORAMA_ON.get() != 0) as u32) << 1;
    let last = LAST.swap(now, Ordering::Relaxed);
    let changed = now ^ last;
    if changed & 1 != 0 {
        restore(if now & 1 != 0 { "battle started" } else { "battle ended" });
    }
    if changed & 2 != 0 {
        restore(if now & 2 != 0 { "cutscene started" } else { "cutscene ended" });
    }
}

/// Shows the panel if Space had hidden it (unless `--no-panel-returns`).
pub fn restore(why: &str) {
    if crate::state().original_hud || PANEL_SHOWN.get() {
        return;
    }
    PANEL_SHOWN.set(true);
    eprintln!("gorky17: hud: shown again ({why})");
}
