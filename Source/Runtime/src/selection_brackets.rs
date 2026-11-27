//! selection_brackets.rs: the brackets around the active hero placed where the hero is drawn.
//!
//! The four corner brackets (`selection_brackets_draw`, f_0045b920, called by the modes' draws
//! at the end of `location_frame`) are sprites at the hero's screen rectangle (hero object
//! 0x651cb0, +0x64..+0x70: left, top, right, bottom). The game works that rectangle out only on
//! a tick: the location's tick (`debug_keys_update`, f_004201d0) calls every object's vtable
//! +0x5c, for characters `character_screen_rect` (f_0042a930), which projects the model and its
//! attachments with the tick's position and camera. Once the characters and the camera were
//! drawn between ticks (characters.rs, camera.rs), the brackets ran up to a tick ahead of the
//! walking hero and jumped 30 times a second.
//!
//! **How:** when the brackets are drawn, the rectangle is worked out again by the game's own
//! function from what this drawing shows (the blended position, camera and projection), the
//! brackets drawn there, and the tick's rectangle and depth (+0x325c, which the function sets
//! too) put back, so the game's decisions see the original's state. Only inside a drawing that
//! blends something (`ui_mouse::drawing`). `--tick-brackets` turns this off (the original).
//! With `--log-camera` a line per drawing: the tick's rectangle and the one drawn.

use bridge::raw::{rd32, wr32, Cpu};
use std::cell::Cell;

pub const SELECTION_BRACKETS_DRAW: u32 = 0x0045_b920;
const HERO: u32 = 0x0065_1cb0; // the active hero
const SCREEN_RECT_ENTRY: u32 = 0x5c; // vtable entry the location's tick calls
const CHARACTER_SCREEN_RECT: u32 = 0x0042_a930;
/// Fields the function writes: the rectangle (+0x64..+0x70) and the nearest depth (+0x325c).
const FIELDS: [u32; 5] = [0x64, 0x68, 0x6c, 0x70, 0x325c];

thread_local! {
    /// Inside our call of the original: the hook lets it run.
    static CALLING: Cell<bool> = const { Cell::new(false) };
}

fn pointer_ok(p: u32) -> bool {
    (0x40_0000..0x7ff0_0000).contains(&p)
}

/// `selection_brackets_draw` has been called. True: drawn here (through the original).
pub fn draw(c: &mut Cpu) -> bool {
    if crate::state().tick_brackets || CALLING.with(Cell::get) || !crate::ui_mouse::drawing() {
        return false;
    }
    let hero = rd32(HERO);
    if !pointer_ok(hero) || !pointer_ok(rd32(hero)) || rd32(rd32(hero) + SCREEN_RECT_ENTRY) != CHARACTER_SCREEN_RECT {
        return false;
    }
    let tick = FIELDS.map(|o| rd32(hero + o));
    c.ecx = hero;
    bridge::raw::call_guest(c, CHARACTER_SCREEN_RECT, &[]);
    if crate::state().log_camera {
        let shown = FIELDS.map(|o| rd32(hero + o) as i32);
        eprintln!(
            "gorky17: brackets: tick {},{},{},{} shown {},{},{},{}",
            tick[0] as i32, tick[1] as i32, tick[2] as i32, tick[3] as i32, shown[0], shown[1], shown[2], shown[3]
        );
    }
    CALLING.with(|f| f.set(true));
    bridge::raw::call_guest(c, SELECTION_BRACKETS_DRAW, &[]);
    CALLING.with(|f| f.set(false));
    for (o, v) in FIELDS.iter().zip(tick) {
        wr32(hero + o, v);
    }
    c.esp += 4; // no arguments: only the return address
    true
}
