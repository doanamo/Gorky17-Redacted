//! The Software Renderer: its switches, the rasterizer, span routines and generated pixel converters.

use bridge_macros::game_function;

/// The call of patch_span_lit_ztest_stipple at 0x43d506 (in draw_triangle_spans): it patches the copy of 0x43be40, which is patch_span_lit_stipple's routine (span_patch.rs).
pub const SPAN_PATCH_SLIP: crate::Caller = crate::Caller(0x0043_d50b);
/// The two right calls of patch_span_lit_ztest_stipple (0x43cfc3 and 0x43d453, in draw_triangle_spans): they patch the copy of its own routine, 0x43bd00.
pub const SPAN_PATCH_RIGHT: [crate::Caller; 2] = [crate::Caller(0x0043_cfc8), crate::Caller(0x0043_d458)];

/// The Software Renderer's translucency: an opacity (float) picks the stipple pattern at 0x51fdf4: below 0 nothing (0x63e064), above 11 opaque (0x51fdd4), else one of the patterns at 0x51fe00 (12, of 8 rows of 32 bits; the sixth a checkerboard); hooked (original_look.rs).
#[game_function(0x0043_8d50, cdecl, sure, hook = replace)]
pub fn set_stipple_opacity(opacity: f32);

/// The Software Renderer's depth test on or off (byte 0x51fdf9; set_depth_test, pop_depth_test).
#[game_function(0x0043_8e50, untyped, sure)]
pub fn set_software_depth_test();

/// The Software Renderer's depth write on or off (byte 0x51fdf8; set_depth_write, pop_depth_write).
#[game_function(0x0043_8e60, untyped, sure)]
pub fn set_software_depth_write();

/// The software rasterizer: splits a triangle into lines drawn by the span routines.
#[game_function(0x0043_ca40, untyped, sure)]
pub fn draw_triangle_spans();

/// Patches the copy of span routine 0x43bd00 (lit, z test, stippled) with a triangle's frame, z buffer, texture, light table and size (a shift); hooked (span_patch.rs).
#[game_function(0x0043_d880, cdecl, sure, hook = replace)]
pub fn patch_span_lit_ztest_stipple(copy: u32, frame: u32, z_buffer: u32, texture: u32, light_table: u32, size_shift: u32);

/// Patches the copy of span routine 0x43be40 (lit, stippled, no z) with a triangle's frame, texture, light table and size: the same arguments as patch_span_lit_ztest_stipple, z_buffer unused.
#[game_function(0x0043_d8d0, cdecl, sure)]
pub fn patch_span_lit_stipple(copy: u32, frame: u32, z_buffer: u32, texture: u32, light_table: u32, size_shift: u32);

/// The software rasterizer for flat-shaded triangles.
#[game_function(0x0043_e6e0, untyped, sure)]
pub fn draw_triangle_flat();

/// Writes x86 code converting a row of pixels between two formats into a buffer, returns it (generated_code.c).
#[game_function(0x0043_fae0, untyped, sure)]
pub fn pixel_converter_generate();

/// pixel_converter_generate's template: argument loads, the jump over the loop (patched later).
#[game_function(0x0043_fd60, untyped, sure)]
pub fn converter_write_prologue();

/// pixel_converter_generate's template: dec/jnz back, epilogue; patches both loop jumps.
#[game_function(0x0043_fdf0, untyped, sure)]
pub fn converter_write_loop_end();

/// pixel_converter_generate's template: load a 1-4 byte source pixel into ebx.
#[game_function(0x0043_fe40, untyped, sure)]
pub fn converter_write_load();

/// pixel_converter_generate's template: ebx = palette[source byte].
#[game_function(0x0043_ff40, untyped, sure)]
pub fn converter_write_palette_load();

/// pixel_converter_generate's template: store edx as a 1-4 byte destination pixel.
#[game_function(0x0043_ffb0, untyped, sure)]
pub fn converter_write_store();

/// pixel_converter_generate's template: mov edx, the value the output starts from.
#[game_function(0x0044_00b0, untyped, sure)]
pub fn converter_write_start();

/// pixel_converter_generate's template: eax = ebx & source mask, shifted (or a constant).
#[game_function(0x0044_00f0, untyped, sure)]
pub fn converter_write_extract();

/// pixel_converter_generate's template: shift eax, AND destination mask, OR into edx.
#[game_function(0x0044_01b0, untyped, sure)]
pub fn converter_write_insert();

/// Copies a row of 1-byte pixels (pixel_converter_generate's pick for identical formats).
#[game_function(0x0044_0346, untyped, sure)]
pub fn copy_pixels_8();

/// Copies a row of 2-byte pixels (same, identical formats).
#[game_function(0x0044_03ad, untyped, sure)]
pub fn copy_pixels_16();

/// Copies a row of 3-byte pixels (same, identical formats).
#[game_function(0x0044_0414, untyped, sure)]
pub fn copy_pixels_24();

/// Copies a row of 4-byte pixels (same, identical formats).
#[game_function(0x0044_0448, untyped, sure)]
pub fn copy_pixels_32();

/// Copies 16-bit pixels except those of the key color (plain sprite frames with a transparent color).
#[game_function(0x0044_048c, untyped, sure)]
pub fn copy_pixels_keyed();

/// The Software Renderer flag (apply_device sets it from the chosen device; is_software_renderer
/// reads it): every drawing helper that branches between Direct3D and the game's own span code
/// reads it at the time it draws, so a game set up for Direct3D can draw one frame with it.
const SOFTWARE_RENDERER: crate::Var<u32> = crate::Var::at(0x0054_b150);
/// The Software Renderer's depth copy (rows of DEPTH_COPY_PITCH bytes, DEPTH_COPY_ROWS of them),
/// which apply_device makes only for the Software Renderer.
const DEPTH_COPY: crate::Var<u32> = crate::Var::at(0x0054_b154);
const DEPTH_COPY_PITCH: crate::Var<u32> = crate::Var::at(0x0054_b158);
const DEPTH_COPY_ROWS: crate::Var<u32> = crate::Var::at(0x0054_b15c);
/// The screen's red, green and blue masks, which the rasterizer's pixel routines are patched with.
const PIXEL_MASKS: [crate::Var<u32>; 3] = [crate::Var::at(0x0054_b0b0), crate::Var::at(0x0054_b0c0), crate::Var::at(0x0054_b0d0)];
/// What lock_render_target sets: the pointer, the pitch, the width and the rows.
const LOCKED_POINTER: u32 = 0x0053_d668;
const LOCKED_PITCH: u32 = 0x0053_d664;
const LOCKED_WIDTH: crate::Var<u32> = crate::Var::at(0x0053_d52c);
const LOCKED_ROWS: crate::Var<u32> = crate::Var::at(0x0053_d530);
const LOCKED_ROW_BYTES: crate::Var<u32> = crate::Var::at(0x0053_d534);
/// The render target lock_render_target locked (its surface; 0 again once unlock_render_target
/// released it).
const LOCKED_TARGET: crate::Var<u32> = crate::Var::at(0x0054_b1a4);
/// The pixels of the locked render target (lock_render_target sets them).
const CANVAS_PIXELS: crate::Var<u32> = crate::Var::at(0x0054_b1e4);
/// The rasterizer's target: depths, pixels and pitch (`rasterizer_target`). Unlocking leaves them,
/// so outside a lock they are 0 or the last lock's.
const RASTER_TARGET: [crate::Var<u32>; 3] = [crate::Var::at(0x0063_e094), crate::Var::at(0x0063_e090), crate::Var::at(0x0063_e08c)];

/// Sets the rasterizer's target (the depth copy, the pixels, the pitch). `draw_sprite` sets it for
/// a sprite at a depth of its own and otherwise draws into the one an earlier drawing set.
#[game_function(0x0043_8b40, cdecl, sure)]
fn rasterizer_target(depths: u32, pixels: u32, pitch: u32);

/// Whether the game holds the render target locked (`lock_render_target` until
/// `unlock_render_target`).
pub fn target_locked() -> bool {
    LOCKED_TARGET.get() != 0
}

/// Runs `draw`, the port's own drawing through the game's helpers, where the Software Renderer
/// may find no target: the game points the rasterizer at the locked render target before it draws
/// with it, but a hook may draw where the game draws nothing with it (the inventory screen draws
/// its pictures through the canvas alone and never sets the rasterizer's target: a sprite there
/// wrote through a null pointer, a fatal error). With the Software Renderer the target is locked
/// unless a lock is held and the rasterizer pointed at it for `draw` (as `draw_sprite` does for a
/// sprite at a depth of its own), then both are put back. With Direct3D `draw` runs as it is.
/// Nothing is drawn if the lock fails.
pub fn with_target_locked(draw: impl FnOnce()) {
    if !drawing_with_software() {
        draw();
        return;
    }
    let lock_here = !target_locked();
    if lock_here && !crate::renderer::lock_render_target(LOCKED_POINTER, LOCKED_PITCH, 0, 0) {
        return;
    }
    let kept = RASTER_TARGET.map(|v| v.get());
    rasterizer_target(DEPTH_COPY.get(), CANVAS_PIXELS.get(), DEPTH_COPY_PITCH.get());
    draw();
    for (v, k) in RASTER_TARGET.iter().zip(kept) {
        v.set(k);
    }
    if lock_here {
        crate::renderer::unlock_render_target();
    }
}

/// The render states the drawing helpers remember (current texture 0x51c9d4, texture addressing
/// 0x51c9a4, the depth settings apply_device sets to 1 for the Software Renderer, ...): a drawing
/// with the Software Renderer changes them without telling Direct3D, so they are put back after.
const REMEMBERED_STATES: (u32, u32) = (0x0051_c990, 0x0051_c9e0);

/// Patches the rasterizer's three pixel routines (copies at 0x63e0d8..0x63e0e0) with the screen's
/// colour masks; apply_device calls it only for the Software Renderer.
#[game_function(0x0043_c8d0, cdecl, guess)]
fn software_pixel_format_setup(red: u32, green: u32, blue: u32);

/// Readies the Software Renderer in a game set up for Direct3D, as apply_device does when the
/// Software Renderer is chosen: the pixel routines patched for the screen and the depth copy made
/// (every row 0xff). Once; false when the render target could not be locked.
pub fn prepare_alongside() -> bool {
    if DEPTH_COPY.get() != 0 {
        return true;
    }
    software_pixel_format_setup(PIXEL_MASKS[0].get(), PIXEL_MASKS[1].get(), PIXEL_MASKS[2].get());
    if !crate::renderer::lock_render_target(LOCKED_POINTER, LOCKED_PITCH, 1, 0) {
        return false;
    }
    let (rows, row_bytes, width) = (LOCKED_ROWS.get(), LOCKED_ROW_BYTES.get(), LOCKED_WIDTH.get());
    let Some(block) = crate::crt::allocate(rows * row_bytes + 0x40) else {
        crate::renderer::unlock_render_target();
        return false;
    };
    // Aligned to 32 bytes past the block's start, as the game does (it keeps the block before it).
    let at = (block.get() + 0x23) & !0x1f;
    crate::machine::wr32(at - 4, block.get());
    for row in 0..rows {
        crate::machine::fill(at + row * row_bytes, width * 2, 0xff);
    }
    DEPTH_COPY.set(at);
    DEPTH_COPY_ROWS.set(rows);
    DEPTH_COPY_PITCH.set(row_bytes);
    crate::renderer::unlock_render_target();
    true
}

/// The game's drawing helpers draw with the Software Renderer (true) or Direct3D (false) from now
/// on. Returns the remembered render states to put back with `restore_states` once the drawing
/// with the Software Renderer is over.
pub fn draw_with_software(on: bool) -> Vec<u8> {
    let (from, to) = REMEMBERED_STATES;
    let states = (from..to).map(crate::machine::rd8).collect();
    SOFTWARE_RENDERER.set(on as u32);
    states
}

/// Puts back the render states `draw_with_software` returned.
pub fn restore_states(states: &[u8]) {
    crate::machine::write_bytes(REMEMBERED_STATES.0, states);
}

/// A copy of `bytes` bytes of a picture in guest memory (a surface's pixels), to put back with
/// `put_back`.
pub fn keep(pixels: u32, bytes: u32) -> Vec<u8> {
    (pixels..pixels + bytes).map(crate::machine::rd8).collect()
}

/// Puts back what `keep` copied.
pub fn put_back(pixels: u32, kept: &[u8]) {
    crate::machine::write_bytes(pixels, kept);
}

/// Every value of the depth copy through `remap` (65536 entries): the location's depths, written
/// in another renderer's units, turned into the Software Renderer's.
pub fn remap_depth_copy(remap: &[u16]) {
    let (at, rows, pitch) = (DEPTH_COPY.get(), DEPTH_COPY_ROWS.get(), DEPTH_COPY_PITCH.get());
    if at == 0 || remap.len() != 0x1_0000 {
        return;
    }
    for row in 0..rows {
        let start = at + row * pitch;
        for x in 0..pitch / 2 {
            let a = start + x * 2;
            crate::machine::wr16(a, remap[crate::machine::rd16(a) as usize]);
        }
    }
}



/// A texture's file header as the loader read it (0x60 bytes).
#[bridge_macros::game_struct]
pub struct TextureHeader {
    /// Non-zero once read: `texture_load` then reads only the pixels.
    #[at(0x0)]
    read: u32,
}

/// A texture's record (`TEXTURES`).
#[bridge_macros::game_struct]
pub struct TextureRecord {
    /// Its file's header.
    #[at(0x28)]
    header: Option<TextureHeader>,
}

/// The textures' records, by the index `texture_load` takes.
#[bridge_macros::game_struct]
pub struct TextureRecords {
    #[at(0x0)]
    record: [Option<TextureRecord>],
}

/// The textures' records.
pub const TEXTURES: TextureRecords = TextureRecords(crate::value::fixed(0x0054_a6cc));

/// Loads texture `index` for the renderer the Software Renderer flag picks: the file (with the
/// flag, the software variant where there is one: another file), its header once (then only the
/// pixels; a header read from the other renderer's file makes the read run past the file's end,
/// a fatal error), its form for that renderer (record +8 Direct3D, +0x20 software); hooked
/// (original_look.rs).
#[game_function(0x0040_90c0, cdecl, guess, hook = replace)]
pub fn texture_load(index: u32);

/// Whether the game draws with the Software Renderer (true: the flag set): the question the
/// game's code outside the drawing helpers asks (the helpers and the loaders read the flag
/// itself); hooked (original_look.rs).
#[game_function(0x0040_a690, cdecl, sure, hook = replace)]
pub fn renderer_is_software() -> u32;

/// Whether the game's drawing helpers draw with the Software Renderer now.
pub fn drawing_with_software() -> bool {
    SOFTWARE_RENDERER.get() != 0
}
