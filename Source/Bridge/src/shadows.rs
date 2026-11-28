//! The characters' shadows: casters, the shadow buffer and its texture.

use bridge_macros::{game_function, game_struct};
use crate::Var;
use crate::models::Model;
use crate::value::fixed;
use crate::world::{Point, WorldObject};
use std::sync::OnceLock;

/// The shadow object (shadow_project_caster's this).
#[game_struct]
pub struct ShadowCasters {
    /// How many casters it has this frame (shadow_frame_reset sets it to 0).
    #[at(0x2000)]
    count: u32,
    /// The light, in the world.
    #[at(0x240c, inline)]
    light: Point,
}

/// The game's shadow object (its casters this frame, the light).
pub const SHADOW_CASTERS: ShadowCasters = ShadowCasters(fixed(0x0056_f2e8));
/// The shadows setting (the options' shadow detail).
pub const SHADOW_SETTING: Var<u32> = Var::at(0x0059_178c);

/// The shadow buffer: N × N bytes, one per point of the whole screen, 0 or 1 (N = SHADOW_BUFFER_SIDE, twice the texture's side).
#[game_struct]
pub struct ShadowBuffer {
    #[at(0x0)]
    byte: [u8],
}

impl ShadowBuffer {
    /// Copies `out.len()` bytes of the buffer from `offset` on into `out`.
    pub fn read(self, offset: u32, out: &mut [u8]) {
        let base = crate::machine::base();
        // SAFETY: the guest's memory, which the game's buffer lies in; copied out at once.
        let from = unsafe { std::slice::from_raw_parts(base.add((self.0.get() + offset) as usize), out.len()) };
        out.copy_from_slice(from);
    }
}

pub const SHADOW_BUFFER: Var<Option<ShadowBuffer>> = Var::at(0x0054_bf04);
pub const SHADOW_BUFFER_SIDE: Var<u32> = Var::at(0x0054_bf0c);

/// The 64 shadow cells (8 × 8 over the screen; shadow_cells_make).
#[game_struct]
pub struct ShadowCells {
    #[at(0x0, stride = 0x34)]
    cell: [ShadowCell],
}

#[game_struct]
pub struct ShadowCell {
    /// Not 0 when a caster's shadow falls in the cell this frame.
    #[at(0x0)]
    used: f32,
    /// Its screen rectangle's left and right edges (made once for a 640 screen: 80 a cell).
    #[at(0x14)]
    left: f32,
    #[at(0x1c)]
    right: f32,
}

pub const SHADOW_CELLS: ShadowCells = ShadowCells(fixed(0x0054_b200));

/// The texel of each of the five grey levels (0, 0x40, 0x80, 0xc0, 0xff) in the shadow texture's format, as shadow_texture_create fills them (pixels_16bit uses the low 16 bits).
#[game_struct]
pub struct ShadowLevels {
    #[at(0x0)]
    level: [u32],
}

pub const SHADOW_LEVELS: ShadowLevels = ShadowLevels(fixed(0x0053_d320));

/// What writes the shadow texture's rows instead of the game's copy (`set_shadow_texels`): given
/// the buffer, the row and column of the buffer the copy starts at, it fills the texels and
/// answers true, or false to let the game's copy run.
pub type ShadowTexels = fn(buffer: ShadowBuffer, row: u32, column: u32, texels: &mut [u16]) -> bool;

static SHADOW_TEXELS: OnceLock<ShadowTexels> = OnceLock::new();

/// Sets what writes the shadow texture's rows (render/shadows/penumbra.rs), once.
pub fn set_shadow_texels(f: ShadowTexels) {
    let _ = SHADOW_TEXELS.set(f);
}

/// From copied_code.c (`pixels_16bit`, the shadow texture's row copy: `steps` steps of 4
/// texels from 8 buffer bytes; dst the texture row, src the buffer row): writes the row's
/// texels from `set_shadow_texels`' function and returns 1, or 0 to let the game's copy run.
#[unsafe(no_mangle)]
pub extern "C" fn rt_shadow_texels(dst: u32, src: u32, steps: u32) -> i32 {
    let Some(f) = SHADOW_TEXELS.get() else { return 0 };
    let (Some(buffer), side) = (SHADOW_BUFFER.get(), SHADOW_BUFFER_SIDE.get()) else { return 0 };
    let start = buffer.0.get();
    if side == 0 || src < start || src - start >= side.saturating_mul(side) {
        return 0;
    }
    let offset = src - start;
    let mut texels = [0u16; 4096];
    let n = 4 * steps as usize;
    if n > texels.len() || !f(buffer, offset / side, offset % side, &mut texels[..n]) {
        return 0;
    }
    for (i, t) in texels[..n].iter().enumerate() {
        crate::machine::wr16(dst + 2 * i as u32, *t);
    }
    1
}

/// (Direct3D path) makes the shadow texture (the argument's side; 0x100 from main_loop) and the N x N byte buffer its texels come from (N = 0x54bf0c, twice the side), and the 8 x 8 screen cells (shadow_cells_make).
#[game_function(0x0040_cc30, cdecl, guess, hook = replace)]
pub fn shadow_texture_create(side: u32) -> u32;

/// The 64 shadow cells at 0x54b200 (0x34 bytes: used, ..., screen x0 y0 x1 y1 at +0x14, texture u0 v0 u1 v1): 80 x 60 pixels each, a 640 x 480 screen (widescreen spreads them).
#[game_function(0x0040_cf70, untyped, guess)]
pub fn shadow_cells_make();

/// (Direct3D path) locks the shadow texture, turns each used cell's 2 x 2 buffer blocks into texels (the copied routine at 0x53d100) and draws the used cells as textured squares.
#[game_function(0x0040_d150, cdecl, guess, hook = replace)]
pub fn shadow_texture_upload();

/// One shadow triangle, from the view's -1..1 scaled by N x 0.5, into the shadow buffer (f_0043e100; the Software Renderer: f_0043e6e0).
#[game_function(0x0040_d810, untyped, guess)]
pub fn shadow_fill_triangle();

/// Per frame: the casters' count and the cells' used flags to 0, each caster rectangle to 642 x 482 .. 0.
#[game_function(0x0041_8d50, untyped, guess)]
pub fn shadow_frame_reset();

/// Registers a shadow caster and projects its bounding box for the shadow buffer (thiscall on the shadow object: ground height, two mesh words, the box's min and max, the object, the model; ret 1Ch); hooked (render/shadows/penumbra.rs notes the caster's feet).
#[game_function(0x0041_9970, thiscall, guess, hook = replace)]
pub fn shadow_project_caster(
    this: ShadowCasters,
    ground: f32,
    first_mesh_word: u32,
    second_mesh_word: u32,
    min: Point,
    max: Point,
    object: Option<WorldObject>,
    model: Option<Model>,
) -> u32;

/// (thiscall, ret 8) after an object's draw, every registered caster's triangles projected from the light onto the ground into the shadow buffer (f_00446890); view_setup_c first, f_00438d50(1.0) last.
#[game_function(0x0041_a8c0, thiscall, guess, hook = replace)]
pub fn shadow_fill_casters(this: ShadowCasters, first: u32, second: u32);

/// Fills a triangle into the N x N byte shadow buffer (0x54bf04, side 0x54bf0c).
#[game_function(0x0043_e100, untyped, guess)]
pub fn shadow_buffer_triangle();

/// One projected caster triangle (three linked points) clipped and handed to shadow_fill_triangle (f_0040d810).
#[game_function(0x0044_6890, untyped, guess)]
pub fn shadow_fill_clipped();
