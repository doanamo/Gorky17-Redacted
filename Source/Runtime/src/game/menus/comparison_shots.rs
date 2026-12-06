//! comparison_shots.rs: F12 saves two pictures of the same moment, for comparing the port with
//! the original: the frame as the player sees it (the launch settings: Direct3D on Metal at the
//! window's resolution, widescreen, every improvement) and that moment drawn again as the original
//! game draws it (render/original_look.rs: the game's own Software Renderer, 640×480, the port's
//! drawing features off). Into `Screenshots/` in the saves folder, as `<date>_<time>_revisited.bmp`
//! and `_original.bmp`, with a short message on screen (quick_save.rs' toast).
//!
//! F10 switches the window between the port's look and the original's (`original_look::live`),
//! with a short message saying which.
//!
//! The keys come from `window.rs` (real keys) and `user32.rs` (scripted keys) through `key`, which
//! swallows them; the switch is made in the game thread before the next frame is drawn
//! (`before_draw`), the pictures are taken right after it is drawn (ui_mouse.rs' hook on
//! `draw_screen`, `after_draw`), so both show the moment that frame shows.

use std::sync::atomic::{AtomicBool, Ordering};
use winit::keyboard::KeyCode;

/// The key is on (the setting `comparison-shots`, main.rs); off, F12 goes to the game.
pub static ENABLED: AtomicBool = AtomicBool::new(false);

/// F12 was pressed: the next frame drawn is saved twice.
static REQUESTED: AtomicBool = AtomicBool::new(false);
/// F10 was pressed: the look switches before the next frame.
static SWITCH: AtomicBool = AtomicBool::new(false);

/// A key event of the window or of a script: true when it is ours (F12, F10) and so not for the
/// game.
pub fn key(code: KeyCode, pressed: bool, repeat: bool) -> bool {
    if !ENABLED.load(Ordering::Relaxed) {
        return false;
    }
    let request = match code {
        KeyCode::F12 => &REQUESTED,
        KeyCode::F10 => &SWITCH,
        _ => return false,
    };
    if pressed && !repeat {
        request.store(true, Ordering::Relaxed);
    }
    true
}

/// Before a frame is drawn (ui_mouse.rs): F10's switch of the look.
pub fn before_draw() {
    if SWITCH.swap(false, Ordering::Relaxed) {
        let original = crate::render::original_look::toggle_live();
        crate::game::widescreen::look_switched(original);
        eprintln!("gorky17: the window shows the {} look", if original { "original's" } else { "port's" });
        crate::game::menus::quick_save::toast(if original { "original_look" } else { "revisited_look" });
    }
}

/// Whether a frame is waiting to be saved (so that `draw_screen`'s hook draws through itself).
pub fn requested() -> bool {
    REQUESTED.load(Ordering::Relaxed)
}

/// After a frame is drawn and shown (ui_mouse.rs): saves it and its original-look twin.
pub fn after_draw() {
    if !REQUESTED.swap(false, Ordering::Relaxed) {
        return;
    }
    let s = crate::state();
    let folder = s.files.saves_folder().join("Screenshots");
    if let Err(e) = std::fs::create_dir_all(&folder) {
        eprintln!("gorky17: warning: can't make {}: {e}", folder.display());
        return;
    }
    let d = crate::platform::clock::mac_local_time();
    let stem = format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}-{:03}", d.year, d.month, d.day, d.hour, d.minute, d.second, d.milliseconds);
    let revisited = folder.join(format!("{stem}_revisited.bmp"));
    let original = folder.join(format!("{stem}_original.bmp"));
    let saved = crate::platform::ddraw::save_shown_frame(&revisited) && crate::render::original_look::twin_picture(original.clone());
    if saved {
        eprintln!("gorky17: comparison shots saved: {} and {}", revisited.display(), original.display());
        crate::game::menus::quick_save::toast("comparison_saved");
    }
}
