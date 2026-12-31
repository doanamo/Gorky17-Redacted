//! empty_locks.rs: locks of the render target that would write nothing, or only a black border,
//! skipped with Direct3D on Metal.
//!
//! **Why:** every `lock_render_target` (`f_00407f50`) after Direct3D drawing makes the bridge
//! shrink the whole high-resolution twin into guest memory and wait for the GPU
//! (render/renderer.rs, `lock`), and an `Unlock` with changes paints and upscales again. The main menu
//! did that twice a frame for next to nothing: at 3.5x the GPU was busy 11.3 ms a frame, the
//! shrinks 6.1 of it (`Runtime/Direct3D.md`, "Locks that skip the read-back").
//!
//! **The locks** (by the call's return address):
//! - `draw_main_menu` (`f_00416330`) locks for `menu_draw_software` (`f_00416110`), which calls
//!   each visible item's software drawing method (`f_00413160`): only the load and save slots
//!   draw there (their picture and text); the other items' method only returns. When every
//!   visible item's does, the lock is skipped (as if it failed: the game then skips the pass).
//!   The load and save menus keep it, as an interface pass over the 3D.
//! - `draw_main_menu` then locks to draw the picture's 1-pixel black border (four
//!   `canvas_draw_line`, `f_00435200`, colour 0, at the frame's edges). With Metal that lock is
//!   skipped, so the border is not drawn: the GPU's frame is drawn whole each time. With
//!   `--no-skip-menu-border` and Metal the border is a Direct3D target clear of the same four
//!   rectangles (guest memory and twin). The Software Renderer always draws it as the game does:
//!   its mesh leaves the bottom and right lines uncovered and nothing else clears them, so the
//!   flare cursor's pixels stayed there (also in the original's look, drawn without Metal).
//! - `draw_screen` (`f_00405e10`) locks on every screen for `console_lines_draw`
//!   (`f_00417f40`), which draws only while the console shows lines: skipped otherwise.
//!   (Without this the menu's shrink would only move to this lock.)
//!
//! A skipped lock returns 0 without touching the pointer, pitch or size it would set: the
//! callers test the result and use none of them then. The Software Renderer keeps every lock. `--no-skip-empty-locks` keeps them all, the border's excepted (that one is
//! `--no-skip-menu-border`).

use bridge::console::CONSOLE;
use bridge::menu::CURRENT_MENU;
use bridge::renderer::{
    LOCK_FOR_CONSOLE, LOCK_FOR_CREDITS, LOCK_FOR_INVENTORY, LOCK_FOR_LOCATION_BACKGROUND, LOCK_FOR_LOCATION_INTERFACE, LOCK_FOR_MENU_BORDER, LOCK_FOR_MENU_SOFTWARE,
    PROJECTION_HEIGHT, PROJECTION_WIDTH,
};
use bridge::{Flow, caller};
use std::sync::atomic::{AtomicBool, Ordering};

/// `--no-skip-empty-locks`: every lock as the game makes it.
pub static ORIGINAL_LOCKS: AtomicBool = AtomicBool::new(false);

/// `--no-skip-menu-border`: the main menu's 1-pixel black frame, drawn as the game does.
pub static ORIGINAL_BORDER: AtomicBool = AtomicBool::new(false);

/// Hook on `lock_render_target`: the lock skipped (false, as if it failed) at the calls above
/// when they would write nothing but the border. The others are told to render/renderer.rs: the
/// location's interface pass after the 3D and the menu's slots are drawn over the picture without a
/// read-back, the location's background before it is the whole picture, the inventory and the
/// credits are all interface, and the console goes over the interface of its screen.
pub fn lock(_pointer: u32, _pitch: u32, _first_flag: u32, _second_flag: u32) -> Flow<bool> {
    let from = caller();
    // The original hardware look (original_look.rs) keeps every lock too.
    let metal = crate::state().ddraw.metal.is_some() && !crate::render::original_look::drawing();
    let skip = if from == LOCK_FOR_MENU_BORDER && metal && !ORIGINAL_BORDER.load(Ordering::Relaxed) {
        true // no border to draw on the GPU's frame
    } else if ORIGINAL_LOCKS.load(Ordering::Relaxed) || !metal {
        return Flow::RunOriginal;
    } else {
        match from {
            LOCK_FOR_MENU_SOFTWARE => {
                let nothing = menu_items_draw_nothing();
                if let Some(r) = crate::state().ddraw.metal.as_mut() {
                    match nothing {
                        true => r.menu_without_interface(),
                        // Read as before where the window doesn't draw the interface.
                        false if crate::render::pictures::interface_enabled() => r.next_lock_is_interface(),
                        false => {}
                    }
                }
                nothing
            }
            LOCK_FOR_MENU_BORDER => border_on_gpu(),
            LOCK_FOR_CONSOLE => {
                let hidden = CONSOLE.get().is_none_or(|console| console.showing().get() == 0);
                if let (false, Some(r)) = (hidden, crate::state().ddraw.metal.as_mut()) {
                    r.next_lock_is_over();
                }
                hidden
            }
            LOCK_FOR_LOCATION_INTERFACE => {
                if let Some(r) = crate::state().ddraw.metal.as_mut() {
                    r.next_lock_is_interface();
                }
                false
            }
            LOCK_FOR_INVENTORY | LOCK_FOR_CREDITS => {
                if let Some(r) = crate::state().ddraw.metal.as_mut() {
                    r.next_lock_is_screen();
                }
                false
            }
            // Skipped when the plane draws the background.
            LOCK_FOR_LOCATION_BACKGROUND if crate::render::background_plane::skip_colour_lock() => true,
            LOCK_FOR_LOCATION_BACKGROUND => {
                if let Some(r) = crate::state().ddraw.metal.as_mut() {
                    r.next_lock_is_background();
                }
                false
            }
            _ => false,
        }
    };
    if skip { Flow::Done(false) } else { Flow::RunOriginal }
}

/// Whether every visible item of the current menu draws nothing in software, as `f_00413160`
/// walks them.
fn menu_items_draw_nothing() -> bool {
    let Some(menu) = CURRENT_MENU.get() else {
        return false; // as the game does it
    };
    let first = menu.first_shown().get();
    let end = first.wrapping_add(menu.shown().get());
    let count = menu.count().get();
    let Some(items) = menu.items().get() else { return false };
    (first..end).filter(|&i| i > -1 && i < count).all(|i| items.item(i as u32).get().is_some_and(|item| item.draws_nothing_in_software()))
}

/// The black border as four target clears (the lines' pixels, right and bottom edges
/// included as `canvas_draw_line` draws them). False if there is no Metal target.
fn border_on_gpu() -> bool {
    let (w, h) = (PROJECTION_WIDTH.get(), PROJECTION_HEIGHT.get());
    let rects = [[0, 0, w, 1], [0, h - 1, w, h], [0, 0, 1, h], [w - 1, 0, w, h]];
    crate::state().ddraw.clear_target(&rects, 0)
}
