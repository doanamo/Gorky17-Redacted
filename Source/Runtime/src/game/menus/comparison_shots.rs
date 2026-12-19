//! comparison_shots.rs: F2 saves a screenshot of the look the window shows: the port's frame as
//! the player sees it (the launch settings: Direct3D on Metal, widescreen, the interface, the
//! Mac's cursor and every improvement), drawn as a 4K 16:9 full screen shows it (`SIZE`: a
//! narrower frame in the middle with black bars), or (during a fade to it too) the original's
//! drawing of the moment. F3 saves two pictures of the same moment, for comparing the port with
//! the original: the port's frame and that moment drawn again as the original game draws it
//! (render/original_look.rs: the game's own Software Renderer, 640×480, the port's drawing
//! features off). Into `Screenshots/` in the saves folder, as `<date>_<time>_improved.bmp` and
//! `_original.bmp`, with a short message on screen (quick_save.rs' toast). The interface is in
//! both pictures unless Space has hidden it (bare_screen.rs).
//!
//! F1 switches the window between the port's look and the original's, fading in 0.4 s
//! (`original_look::switch`), with a short message saying which.
//!
//! The keys come from `window.rs` (real keys) and `user32.rs` (scripted keys) through `key`, which
//! swallows them; a key is taken up in the game thread before the next frame is drawn
//! (`before_draw`: F1's switch made, F2's and F3's pictures awaited, so the Flip keeps what the
//! pictures need), and the pictures are taken right after it is drawn (ui_mouse.rs' hook on
//! `draw_screen`, `after_draw`), so both show the moment that frame shows.

use std::sync::atomic::{AtomicBool, Ordering};
use winit::keyboard::KeyCode;

/// The port's picture with Direct3D on Metal: a 4K 16:9 screen, 4.5 picture pixels per game
/// pixel (the Software Renderer's is the game's own size, as the original's).
pub const SIZE: (usize, usize) = (3840, 2160);

/// F2 was pressed: the next frame drawn is saved in the look shown.
static SINGLE_PRESSED: AtomicBool = AtomicBool::new(false);
/// F3 was pressed: the next frame drawn is saved twice, in both looks.
static BOTH_PRESSED: AtomicBool = AtomicBool::new(false);
/// F2's picture awaits the frame being drawn (taken up in `before_draw`).
static SINGLE: AtomicBool = AtomicBool::new(false);
/// F3's pictures await the frame being drawn (taken up in `before_draw`).
static BOTH: AtomicBool = AtomicBool::new(false);
/// F1 was pressed: the look switches before the next frame.
static SWITCH: AtomicBool = AtomicBool::new(false);

/// A key event of the window or of a script: true when it is ours (F1, F2, F3) and so not for the
/// game.
pub fn key(code: KeyCode, pressed: bool, repeat: bool) -> bool {
    let request = match code {
        KeyCode::F2 => &SINGLE_PRESSED,
        KeyCode::F3 => &BOTH_PRESSED,
        KeyCode::F1 => &SWITCH,
        _ => return false,
    };
    if pressed && !repeat {
        request.store(true, Ordering::Relaxed);
    }
    true
}

/// Before a frame is drawn (ui_mouse.rs): F1's switch of the look, and F2's and F3's keys taken
/// up for this frame. A key pressed while the frame is drawn waits for the next one: the
/// frame's interface and panel layers are kept for the pictures at its Flip
/// (`keep_shown_layers`), which a key pressed after it would miss.
pub fn before_draw() {
    if SINGLE_PRESSED.swap(false, Ordering::Relaxed) {
        SINGLE.store(true, Ordering::Relaxed);
    }
    if BOTH_PRESSED.swap(false, Ordering::Relaxed) {
        BOTH.store(true, Ordering::Relaxed);
    }
    if SWITCH.swap(false, Ordering::Relaxed) {
        let original = crate::render::original_look::switch();
        eprintln!("gorky17: the window switches to the {} look", if original { "original's" } else { "port's" });
        crate::game::menus::quick_save::look_toast(if original { "original_look" } else { "improved_look" });
    }
}

/// Whether F3 waits for a frame: then the port's look is drawn, even while the window shows the
/// original's.
pub fn requested() -> bool {
    BOTH.load(Ordering::Relaxed)
}

/// Whether F2 or F3 waits for a frame (so that `draw_screen`'s hook draws through itself).
pub fn pending() -> bool {
    requested() || SINGLE.load(Ordering::Relaxed)
}

/// Whether the frame being flipped keeps its interface and panel layers for a picture of it
/// (render/renderer.rs, display.rs): `--save-screens`, or F2 or F3 waiting.
pub fn keep_shown_layers() -> bool {
    crate::state().save_screens.is_some() || pending()
}

/// After a frame is drawn and shown (ui_mouse.rs): F3 saves it and its original-look twin, F2
/// the look shown (both at once: F3's pictures alone).
pub fn after_draw() {
    let single = SINGLE.swap(false, Ordering::Relaxed);
    if BOTH.swap(false, Ordering::Relaxed) {
        save(false);
    } else if single {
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
    let improved = folder.join(format!("{stem}_improved.bmp"));
    let original = folder.join(format!("{stem}_original.bmp"));
    if shown_only {
        let (path, saved) = if crate::render::original_look::shown() {
            (&original, crate::render::original_look::twin_picture(original.clone()))
        } else {
            (&improved, crate::platform::ddraw::save_shown_frame(&improved))
        };
        if saved {
            eprintln!("gorky17: screenshot saved: {}", path.display());
            crate::game::menus::quick_save::toast("screenshot_saved");
        }
        return;
    }
    let saved = crate::platform::ddraw::save_shown_frame(&improved) && crate::render::original_look::twin_picture(original.clone());
    if saved {
        eprintln!("gorky17: comparison shots saved: {} and {}", improved.display(), original.display());
        crate::game::menus::quick_save::toast("comparison_saved");
    }
}
