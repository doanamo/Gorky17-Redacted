//! The Software Renderer: its switches, the rasterizer, span routines and generated pixel converters.

use bridge_macros::game_function;

/// The call of patch_span_lit_ztest_stipple at 0x43d506 (in draw_triangle_spans): it patches the copy of 0x43be40, which is patch_span_lit_stipple's routine (span_patch.rs).
pub const SPAN_PATCH_SLIP: crate::Caller = crate::Caller(0x0043_d50b);
/// The two right calls of patch_span_lit_ztest_stipple (0x43cfc3 and 0x43d453, in draw_triangle_spans): they patch the copy of its own routine, 0x43bd00.
pub const SPAN_PATCH_RIGHT: [crate::Caller; 2] = [crate::Caller(0x0043_cfc8), crate::Caller(0x0043_d458)];

/// The Software Renderer's translucency: an opacity (float) picks the stipple pattern at 0x51fdf4: below 0 nothing (0x63e064), above 11 opaque (0x51fdd4), else one of the patterns at 0x51fe00.
#[game_function(0x0043_8d50, cdecl, sure)]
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
