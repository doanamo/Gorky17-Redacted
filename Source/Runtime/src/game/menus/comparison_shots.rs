//! comparison_shots.rs: F2 saves two pictures of the same moment, for comparing the port with
//! the original: the frame as the player sees it (the launch settings: Direct3D on Metal at the
//! window's resolution, widescreen, every improvement) and that moment drawn again as the original
//! game draws it (render/original_look.rs: the game's own Software Renderer, 640×480, the port's
//! drawing features off). Into `Screenshots/` in the saves folder, as `<date>_<time>_redacted.bmp`
//! and `_original.bmp`, with a short message on screen (quick_save.rs' toast). F3 saves only the
//! look the window shows: the port's frame, or (during a fade to it too) the original's drawing
//! of the moment, as F2's second picture.
//!
//! F1 switches the window between the port's look and the original's, fading in 0.4 s
//! (`original_look::switch`), with a short message saying which.
//!
//! The keys come from `window.rs` (real keys) and `user32.rs` (scripted keys) through `key`, which
//! swallows them; the switch is made in the game thread before the next frame is drawn
//! (`before_draw`), the pictures are taken right after it is drawn (ui_mouse.rs' hook on
//! `draw_screen`, `after_draw`), so both show the moment that frame shows.

use std::sync::atomic::{AtomicBool, Ordering};
use winit::keyboard::KeyCode;

/// The keys are on (the setting `comparison-shots`, main.rs); off, F1, F2 and F3 go to the game.
pub static ENABLED: AtomicBool = AtomicBool::new(false);

/// F2 was pressed: the next frame drawn is saved twice.
static REQUESTED: AtomicBool = AtomicBool::new(false);
/// F3 was pressed: the next frame drawn is saved in the look shown.
static REQUESTED_SHOWN: AtomicBool = AtomicBool::new(false);
/// F1 was pressed: the look switches before the next frame.
static SWITCH: AtomicBool = AtomicBool::new(false);

/// A key event of the window or of a script: true when it is ours (F1, F2, F3) and so not for the
/// game.
pub fn key(code: KeyCode, pressed: bool, repeat: bool) -> bool {
    if !ENABLED.load(Ordering::Relaxed) {
        return false;
    }
    let request = match code {
        KeyCode::F2 => &REQUESTED,
        KeyCode::F3 => &REQUESTED_SHOWN,
        KeyCode::F1 => &SWITCH,
        _ => return false,
    };
    if pressed && !repeat {
        request.store(true, Ordering::Relaxed);
    }
    true
}

/// Before a frame is drawn (ui_mouse.rs): F1's switch of the look.
pub fn before_draw() {
    if SWITCH.swap(false, Ordering::Relaxed) {
        let original = crate::render::original_look::switch();
        eprintln!("gorky17: the window switches to the {} look", if original { "original's" } else { "port's" });
        crate::game::menus::quick_save::look_toast(if original { "original_look" } else { "redacted_look" });
    }
}

/// Whether F2 waits for a frame: then the port's look is drawn, even while the window shows the
/// original's.
pub fn requested() -> bool {
    REQUESTED.load(Ordering::Relaxed)
}

/// Whether F2 or F3 waits for a frame (so that `draw_screen`'s hook draws through itself).
pub fn pending() -> bool {
    requested() || REQUESTED_SHOWN.load(Ordering::Relaxed)
}

/// After a frame is drawn and shown (ui_mouse.rs): F2 saves it and its original-look twin, F3
/// the look shown (both at once: F2's pictures alone).
pub fn after_draw() {
    let shown_only = REQUESTED_SHOWN.swap(false, Ordering::Relaxed);
    if REQUESTED.swap(false, Ordering::Relaxed) {
        save(false);
    } else if shown_only {
        save(true);
    }
}

/// Saves the pictures: both looks, or with `shown_only` the one the window shows.
fn save(shown_only: bool) {
    let s = crate::state();
    let folder = s.files.saves_folder().join("Screenshots");
    if let Err(e) = std::fs::create_dir_all(&folder) {
        eprintln!("gorky17: warning: can't make {}: {e}", folder.display());
        return;
    }
    let d = crate::platform::clock::mac_local_time();
    let stem = format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}-{:03}", d.year, d.month, d.day, d.hour, d.minute, d.second, d.milliseconds);
    let redacted = folder.join(format!("{stem}_redacted.bmp"));
    let original = folder.join(format!("{stem}_original.bmp"));
    if shown_only {
        let (path, saved) = if crate::render::original_look::shown() {
            (&original, crate::render::original_look::twin_picture(original.clone()))
        } else {
            (&redacted, crate::platform::ddraw::save_shown_frame(&redacted))
        };
        if saved {
            eprintln!("gorky17: screenshot saved: {}", path.display());
            crate::game::menus::quick_save::toast("screenshot_saved");
        }
        return;
    }
    let saved = crate::platform::ddraw::save_shown_frame(&redacted) && crate::render::original_look::twin_picture(original.clone());
    if saved {
        eprintln!("gorky17: comparison shots saved: {} and {}", redacted.display(), original.display());
        crate::game::menus::quick_save::toast("comparison_saved");
    }
}
