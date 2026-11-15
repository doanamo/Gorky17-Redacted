//! cursor.rs: the game's mouse cursor.
//!
//! The game draws its cursor itself, into its 640x480 picture: a frame of the sprite set
//! mouse.spr (17 frames, in Game/dat/common/sprite.dat), which load_interface_sprites
//! (f_0045a190) keeps at MOUSE_SPRITES. Some 20 places draw one with draw_sprite_frame
//! (f_0041b920) at the mouse position the game keeps at MOUSE_X/MOUSE_Y: the pointer with its
//! corner there, the battle cursors centred on it, the frame picked by what's under the mouse.
//!
//! draw_sprite_frame is a replacement hook (Source/Native/hooks.txt). For now every call still
//! draws as before; with --trace-cursor each new way of drawing a cursor (caller, frame, size,
//! position relative to the mouse) is printed once. The plan (TODO.md): the Mac's own cursor
//! with the same pictures, which follows the mouse without waiting for the game's frames.

use crate::cpu::{Cpu, rd32};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Where load_interface_sprites keeps the mouse.spr sprite set (0 before it's loaded).
const MOUSE_SPRITES: u32 = 0x0065_1b4c;
/// The mouse position the game draws its cursor at (picture pixels).
const MOUSE_X: u32 = 0x0053_58b4;
const MOUSE_Y: u32 = 0x0053_58b8;

/// --trace-cursor (main.rs).
pub static TRACE: AtomicBool = AtomicBool::new(false);
/// The (caller, frame, x - mouse x, y - mouse y) already printed.
static SEEN: Mutex<BTreeSet<(u32, u32, i32, i32)>> = Mutex::new(BTreeSet::new());

/// A sprite set's frame size: its frame table (set + 0xc) has 8 bytes per frame, the second
/// dword the width (low 15 bits) and the height (high 16 bits), as the game reads them.
fn frame_size(set: u32, frame: u32) -> (u32, u32) {
    let dims = rd32(rd32(set + 0xc) + 8 * frame + 4);
    (dims & 0x7fff, dims >> 16)
}

/// draw_sprite_frame (f_0041b920), thiscall: ecx = the sprite set; x, y, frame, then a clip
/// pointer or 0; ret 0x10. Returns true if it did the drawing instead (not yet: always false).
pub fn draw_sprite_frame(c: &mut Cpu) -> bool {
    let set = c.ecx;
    if set == 0 || set != rd32(MOUSE_SPRITES) || !TRACE.load(Ordering::Relaxed) {
        return false;
    }
    let (x, y, frame) = (rd32(c.esp + 4) as i32, rd32(c.esp + 8) as i32, rd32(c.esp + 12));
    let (dx, dy) = (x - rd32(MOUSE_X) as i32, y - rd32(MOUSE_Y) as i32);
    let caller = rd32(c.esp);
    if SEEN.lock().unwrap().insert((caller, frame, dx, dy)) {
        let (w, h) = if frame < rd32(set + 8) { frame_size(set, frame) } else { (0, 0) };
        eprintln!("gorky17: cursor: frame {frame} ({w}x{h}) at mouse {dx:+},{dy:+} from {caller:#x}");
    }
    false
}
