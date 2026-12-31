//! ui_mouse.rs: the UI drawn at the mouse as it is now, not as it was at the last tick.
//!
//! The game decides everything in ticks, 30 a second (`main_loop`, f_00405ca0: `screen_update`
//! on each tick, `draw_screen` on every frame in between). Mouse messages reach the game only
//! on a tick, which sets the mouse position it keeps (MOUSE_X/MOUSE_Y, f_004049b0). So what
//! is drawn at the mouse (the dragged item, tooltips) moved in 33 ms steps, behind the Mac's
//! cursor (cursor.rs), which follows at once: noticeable in the full-screen inventory.
//!
//! **The hook** (on `draw_screen`, f_00405e10, no arguments, called only by `main_loop`): for the drawing, the game's mouse position is the newest one (user32.rs
//! `mouse_now`: the last position put in the game's queue, which the next tick would set
//! anyway); afterwards the tick's position is put back, so the game's decisions see exactly
//! what they saw before. Only drawing that reads the position follows the mouse every frame;
//! what the tick decides (which item is under the mouse, a click) still waits for the tick.
//! `--no-smooth-mouse` turns this off (the original).

use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::program::draw_screen as game_draw_screen;
use bridge::Flow;
use std::sync::atomic::{AtomicBool, Ordering};

/// Inside our call of the original.
static DRAWING: AtomicBool = AtomicBool::new(false);

/// True while `draw_screen` runs through this hook: the drawing shows blended values.
pub fn drawing() -> bool {
    DRAWING.load(Ordering::Relaxed)
}

/// Runs `draw` with the current screen's moment between ticks and frame width set up for it.
fn between_ticks(draw: impl FnOnce()) {
    crate::game::motion::frame_time::before_draw();
    crate::game::motion::camera::before_draw();
    // The frame's width (widescreen.rs).
    crate::game::widescreen::before_draw();
    DRAWING.store(true, Ordering::Relaxed);
    draw();
    DRAWING.store(false, Ordering::Relaxed);
    crate::game::widescreen::after_draw();
    crate::game::motion::camera::after_draw();
    crate::game::motion::frame_time::after_draw();
}

/// Hook on `draw_screen` (f_00405e10): the drawing with the newest mouse position and the
/// features between ticks around it.
pub fn draw_screen() -> Flow {
    // F1's switch of the look; while the original's is shown, it is drawn instead (unless F3
    // wants both pictures of this frame; F2's picture of it is saved after it) (comparison_shots.rs,
    // original_look.rs).
    crate::game::menus::comparison_shots::before_draw();
    crate::render::original_look::fade_frame();
    if crate::render::original_look::live() && !crate::game::menus::comparison_shots::requested() && crate::render::original_look::live_frame() {
        crate::game::menus::comparison_shots::after_draw();
        return Flow::Done(());
    }
    let s = crate::state();
    if s.tick_mouse && s.tick_camera && s.tick_characters && s.tick_effects && s.original_popup_slide && s.frame_arrows && s.frame_shake && !s.log_camera && s.log_objects.is_none() && s.fraction_at_draw && !crate::game::widescreen::enabled() && !s.study_draw_twice && !crate::game::menus::comparison_shots::pending() {
        return Flow::RunOriginal;
    }
    let tick = (MOUSE_X.get(), MOUSE_Y.get());
    if !s.tick_mouse {
        let (x, y) = s.user32.mouse_now();
        MOUSE_X.set(x as i32);
        MOUSE_Y.set(y as i32);
    }
    // Everything between ticks at the time of the refresh (frame_time.rs), then the camera
    // (camera.rs), which shares this hook.
    for _ in 0..if s.study_draw_twice { 2 } else { 1 } {
        // The location behind the inventory first (behind_inventory.rs).
        crate::game::widescreen::behind_inventory::draw(|location| between_ticks(location));
        between_ticks(|| crate::game::widescreen::behind_inventory::keep_camera(game_draw_screen::original));
    }
    // F2's and F3's pictures of the frame just shown (comparison_shots.rs).
    crate::game::menus::comparison_shots::after_draw();
    MOUSE_X.set(tick.0);
    MOUSE_Y.set(tick.1);
    Flow::Done(())
}
