//! render/shadows/resolution.rs: the shadows (Direct3D path) at a higher resolution than the game's
//! (512 × 512 by default: the soft edge, render/shadows/penumbra.rs, blurs most of the edges anyway, so
//! 1024 would buy little for four times the cost).
//!
//! **The original:** `main_loop` (`f_00405ca0`) calls `shadow_texture_create`
//! (`f_0040cc30`) with 0x100. It makes a 256 × 256 texture and a 512 × 512 byte buffer (side
//! N = 2 × the argument, plus 5 spare rows). Each frame the shadow polygons are filled into the
//! buffer (`shadow_fill_triangle` → `shadow_buffer_triangle`, `f_0040d810` → `f_0043e100`, scaled by N × 0.5 from the view's −1..1), and
//! `shadow_texture_upload` (`f_0040d150`) turns every 2 × 2 block of it into one texel (four
//! levels of darkness: a copied routine, `copied_code.c`) and draws the used
//! cells of the 8 × 8 grid (`shadow_cells_make`, `f_0040cf70`) as textured squares over the
//! screen. So a 640 × 480 screen gets 256 × 256 texels: 2.5 × 1.9 screen pixels each, and
//! smoothed by the texture filter on top.
//!
//! Everything after the argument is worked out from N (the buffer, the fill's scale, the
//! copied routine's patches, the cells' texture coordinates), so asking for 0x200 gives a
//! 512 × 512 texture from a 1024 × 1024 buffer, 0x400 a 1024 × 1024 one from 2048 × 2048:
//! shadows of the same shape, two or four times as sharp. The game calls it again with N / 2
//! when the display mode changes (`f_00406e10`), which is then already our side.
//!
//! **The hook** (`replace` on `shadow_texture_create`, the original always runs): the argument
//! 0x100 becomes the side the setting `shadow-texture` chooses (256, 512 or 1024);
//! `--no-soft-shadows` keeps 0x100.

use bridge::Flow;
use bridge::shadows::shadow_texture_create;

/// The game's texture side.
pub const ORIGINAL: u32 = 0x100;

/// The side the setting `shadow-texture` names (main.rs): 256, 512 or 1024. The default, 512,
/// has twice as many texels each way as the game's; not 1024: with the soft edge, 1024 costs
/// about 1.5 ms a frame and 512 about 0.2 ms, and the blur hides the difference except right at
/// the feet (`Runtime/Light.md`, "The game's shadows sharper and soft-edged").
pub fn parse(text: &str) -> Option<u32> {
    text.parse().ok().filter(|n| [256, 512, 1024].contains(n))
}

/// Hook on `shadow_texture_create`: the original, with our side for the game's.
pub fn create(side: u32) -> Flow<u32> {
    // The port's own shadows (shadow maps) don't use it: the original hardware look draws the
    // game's shadows with it (original_look.rs), as the game made it.
    let ours = if crate::state().shadow_maps { ORIGINAL } else { crate::state().shadow_texture };
    if side != ORIGINAL || ours == ORIGINAL {
        return Flow::RunOriginal;
    }
    eprintln!("gorky17: shadows: texture {ours} x {ours} (the game's {ORIGINAL})");
    Flow::Done(shadow_texture_create::original(ours))
}
