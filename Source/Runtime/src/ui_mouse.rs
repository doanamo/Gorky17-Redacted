//! ui_mouse.rs: the UI drawn at the mouse as it is now, not as it was at the last tick.
//!
//! The game decides everything in ticks, 30 a second (`main_loop`, f_00405ca0: `screen_update`
//! on each tick, `draw_screen` on every frame in between). Mouse messages reach the game only
//! on a tick, which sets the mouse position it keeps (MOUSE_X/MOUSE_Y, f_004049b0). So what
//! is drawn at the mouse (the dragged item, tooltips) moved in 33 ms steps, behind the Mac's
//! cursor (cursor.rs), which follows at once: noticeable in the full-screen inventory.
//!
//! **The hook** (`replace` on `draw_screen`, f_00405e10, cdecl, no arguments, called only by
//! `main_loop`): for the drawing, the game's mouse position is the newest one (user32.rs
//! `mouse_now`: the last position put in the game's queue, which the next tick would set
//! anyway); afterwards the tick's position is put back, so the game's decisions see exactly
//! what they saw before. Only drawing that reads the position follows the mouse every frame;
//! what the tick decides (which item is under the mouse, a click) still waits for the tick.
//! `--tick-mouse` turns this off (the original).

use bridge::raw::{Cpu, rd32, wr32};
use std::sync::atomic::{AtomicBool, Ordering};

const DRAW_SCREEN: u32 = 0x0040_5e10;
const MOUSE_X: u32 = 0x0053_58b4;
const MOUSE_Y: u32 = 0x0053_58b8;

/// Inside our call of the original: the hook lets it run.
static DRAWING: AtomicBool = AtomicBool::new(false);

/// True while `draw_screen` runs through this hook: the drawing shows blended values.
pub fn drawing() -> bool {
    DRAWING.load(Ordering::Relaxed)
}

/// `draw_screen` (f_00405e10) has been called. True: drawn here (through the original).
pub fn draw_screen(c: &mut Cpu) -> bool {
    let s = crate::state();
    if (s.tick_mouse && s.tick_camera && s.tick_characters && s.tick_effects && s.original_popup_slide && s.frame_arrows && s.frame_shake && !s.log_camera && s.log_objects.is_none() && !crate::widescreen::enabled()) || DRAWING.load(Ordering::Relaxed) {
        return false;
    }
    let tick = (rd32(MOUSE_X), rd32(MOUSE_Y));
    if !s.tick_mouse {
        let (x, y) = s.user32.mouse_now();
        wr32(MOUSE_X, x);
        wr32(MOUSE_Y, y);
    }
    // The camera between ticks (camera.rs) shares this hook.
    crate::camera::before_draw();
    // The frame's width (widescreen.rs).
    crate::widescreen::before_draw();
    DRAWING.store(true, Ordering::Relaxed);
    let result = bridge::raw::call_guest(c, DRAW_SCREEN, &[]);
    DRAWING.store(false, Ordering::Relaxed);
    crate::widescreen::after_draw();
    crate::camera::after_draw(c);
    wr32(MOUSE_X, tick.0);
    wr32(MOUSE_Y, tick.1);
    c.eax = result;
    c.esp += 4; // cdecl: only the return address
    true
}
