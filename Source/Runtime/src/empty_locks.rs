//! empty_locks.rs: locks of the render target that would write nothing, or only a black border,
//! skipped with Direct3D on Metal.
//!
//! **Why:** every `lock_render_target` (`f_00407f50`) after Direct3D drawing makes the bridge
//! shrink the whole high-resolution twin into guest memory and wait for the GPU
//! (direct3d.rs, `lock`), and an `Unlock` with changes paints and upscales again. The main menu
//! did that twice a frame for next to nothing: at 3.5x the GPU was busy 11.3 ms a frame, the
//! shrinks 6.1 of it (`RUNTIME.md`, "Locks that skip the read-back").
//!
//! **The locks** (by the call's return address):
//! - `draw_main_menu` (`f_00416330`) locks for `menu_draw_software` (`f_00416110`), which calls
//!   each visible item's method +0x20 (`f_00413160`): only the load and save slots draw there
//!   (their picture and text); the other items' method only returns (`ret 4`, or `mov eax, 1;
//!   ret 4` as the main menu's item 0x414900). When every visible item's does, the lock is
//!   skipped (as if it failed: the game then skips the pass). The load and save menus keep it.
//! - `draw_main_menu` then locks to draw the picture's 1-pixel black border (four
//!   `canvas_draw_line`, `f_00435200`, colour 0, at the frame's edges). That lock is skipped
//!   with either renderer, so the border is not drawn (TODO, original bugs, 4); with
//!   `--original-border` and Metal the border is a Direct3D target clear of the same four
//!   rectangles (guest memory and twin), and the Software Renderer draws it as the game does.
//! - `draw_screen` (`f_00405e10`) locks on every screen for `console_lines_draw`
//!   (`f_00417f40`), which draws only when its object's byte +0x76dc is set: skipped otherwise.
//!   (Without this the menu's shrink would only move to this lock.)
//!
//! A skipped lock returns 0 without touching the pointer, pitch or size it would set: the
//! callers test the result and use none of them then. The Software Renderer keeps every lock
//! but the border's. `--original-locks` keeps them all, the border's excepted (that one is
//! `--original-border`).

use crate::cpu::{rd32, rd8, Cpu};
use std::sync::atomic::{AtomicBool, Ordering};

/// `--original-locks`: every lock as the game makes it.
pub static ORIGINAL_LOCKS: AtomicBool = AtomicBool::new(false);

/// `--original-border`: the main menu's 1-pixel black frame, drawn as the game does.
pub static ORIGINAL_BORDER: AtomicBool = AtomicBool::new(false);

/// `lock_render_target` (`f_00407f50`, cdecl: pointer out, pitch out, two flags).
pub const LOCK_RENDER_TARGET: u32 = 0x0040_7f50;
/// Return addresses of the calls: `draw_main_menu`'s for `menu_draw_software` and for the border,
/// `draw_screen`'s for `console_lines_draw`, and `location_frame`'s for the interface pass after
/// the 3D (`FROM_LOCATION_INTERFACE`: not skipped, but written over the picture without a
/// read-back, direct3d.rs `lock`).
const FROM_MENU_SOFTWARE: u32 = 0x0041_6712;
const FROM_MENU_BORDER: u32 = 0x0041_6949;
const FROM_CONSOLE: u32 = 0x0040_5f0a;
const FROM_LOCATION_INTERFACE: u32 = 0x0042_0a3a;
/// `location_frame`'s Lock for the background before the 3D: the game writes the whole picture.
const FROM_LOCATION_BACKGROUND: u32 = 0x0042_0837;

const MENU: u32 = 0x0056_dde0; // the current menu (menu_draw_software's `this`)
const CONSOLE: u32 = 0x0056_e260; // the console's object (console_lines_draw's `this`)
const FRAME_WIDTH: u32 = 0x0051_cbc0; // the border's width and height (draw_main_menu)
const FRAME_HEIGHT: u32 = 0x0051_cbc4;

/// Replacement hook for `lock_render_target`: true (lock skipped, al = 0) at the calls above
/// when they would write nothing but the border.
pub fn lock(c: &mut Cpu) -> bool {
    let from = rd32(c.esp);
    let skip = if from == FROM_MENU_BORDER && !ORIGINAL_BORDER.load(Ordering::Relaxed) {
        true // no border to draw: either renderer
    } else if ORIGINAL_LOCKS.load(Ordering::Relaxed) || crate::state().ddraw.metal.is_none() {
        return false;
    } else {
        match from {
            FROM_MENU_SOFTWARE => menu_items_draw_nothing(),
            FROM_MENU_BORDER => border_on_gpu(),
            FROM_CONSOLE => rd8(rd32(CONSOLE).wrapping_add(0x76dc)) == 0,
            FROM_LOCATION_INTERFACE => {
                if let Some(r) = crate::state().ddraw.metal.as_mut() {
                    r.next_lock_is_interface();
                }
                false
            }
            FROM_LOCATION_BACKGROUND => {
                if let Some(r) = crate::state().ddraw.metal.as_mut() {
                    r.next_lock_is_background();
                }
                false
            }
            _ => false,
        }
    };
    if skip {
        c.eax &= !0xff;
        c.esp += 4; // cdecl: the caller removes the arguments
    }
    skip
}

/// Whether every visible item of the current menu has an empty method +0x20 (`empty_method`), as
/// `f_00413160` walks them: indexes from +0x14, +0x38 of them, those in 0..+0x18, the items'
/// table at +0x28.
fn menu_items_draw_nothing() -> bool {
    let menu = rd32(MENU);
    if menu == 0 {
        return false; // as the game does it
    }
    let first = rd32(menu + 0x14) as i32;
    let end = first.wrapping_add(rd32(menu + 0x38) as i32);
    let count = rd32(menu + 0x18) as i32;
    let items = rd32(menu + 0x28);
    (first..end).filter(|&i| i > -1 && i < count).all(|i| {
        let method = rd32(rd32(rd32(items + 4 * i as u32)) + 0x20);
        empty_method(method)
    })
}

/// Whether the method at `at` only returns: `ret 4`, or `mov eax, value; ret 4` (the main
/// menu's item, 0x414900, returns 1).
fn empty_method(at: u32) -> bool {
    let ret4 = |a: u32| [rd8(a), rd8(a + 1), rd8(a + 2)] == [0xc2, 0x04, 0x00];
    ret4(at) || (rd8(at) == 0xb8 && ret4(at + 5))
}

/// The black border as four target clears (the lines' pixels, right and bottom edges
/// included as `canvas_draw_line` draws them). False if there is no Metal target.
fn border_on_gpu() -> bool {
    let (w, h) = (rd32(FRAME_WIDTH) as i32, rd32(FRAME_HEIGHT) as i32);
    let rects = [[0, 0, w, 1], [0, h - 1, w, h], [0, 0, 1, h], [w - 1, 0, w, h]];
    crate::state().ddraw.clear_target(&rects, 0)
}
