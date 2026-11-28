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
//! 0x100 becomes the side chosen (`--shadow-texture 256|512|1024`, default 512);
//! `--original-shadows` keeps 0x100.

use bridge::Flow;
use bridge::shadows::shadow_texture_create;

/// The game's texture side.
const ORIGINAL: u32 = 0x100;
/// Ours, unless asked otherwise: twice as many texels each way. Not 1024: with the soft edge,
/// 1024 costs about 1.5 ms a frame and 512 about 0.2 ms, and the blur hides the difference
/// except right at the feet; `RUNTIME.md`, "The game's shadows sharper and soft-edged
/// (`--no-shadow-maps`)".
const DEFAULT: u32 = 0x200;

/// The side from the options (main.rs): 256 with --original-shadows, else --shadow-texture's
/// value if it is 256, 512 or 1024, else the default.
pub fn side(original: bool, asked: Option<String>) -> u32 {
    if original {
        return ORIGINAL;
    }
    match asked.as_deref().map(str::parse::<u32>) {
        None => DEFAULT,
        Some(Ok(n @ (256 | 512 | 1024))) => n,
        Some(_) => {
            eprintln!("gorky17: warning: --shadow-texture takes 256, 512 or 1024; using {DEFAULT}");
            DEFAULT
        }
    }
}

/// Hook on `shadow_texture_create`: the original, with our side for the game's.
pub fn create(side: u32) -> Flow<u32> {
    let ours = crate::state().shadow_texture;
    if side != ORIGINAL || ours == ORIGINAL {
        return Flow::RunOriginal;
    }
    eprintln!("gorky17: shadows: texture {ours} x {ours} (the game's {ORIGINAL})");
    Flow::Done(shadow_texture_create::original(ours))
}
