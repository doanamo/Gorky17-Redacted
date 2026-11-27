//! The Software Renderer: its switches, the rasterizer, span routines and generated pixel converters.

game_functions! {
    /// The Software Renderer's translucency: an opacity (float) picks the stipple pattern at 0x51fdf4: below 0 nothing (0x63e064), above 11 opaque (0x51fdd4), else one of the patterns at 0x51fe00.
    sure 0x0043_8d50 untyped set_stipple_opacity;
    /// The Software Renderer's depth test on or off (byte 0x51fdf9; set_depth_test, pop_depth_test).
    sure 0x0043_8e50 untyped set_software_depth_test;
    /// The Software Renderer's depth write on or off (byte 0x51fdf8; set_depth_write, pop_depth_write).
    sure 0x0043_8e60 untyped set_software_depth_write;
    /// The software rasterizer: splits a triangle into lines drawn by the span routines.
    sure 0x0043_ca40 untyped draw_triangle_spans;
    /// Patches the copy of span routine 0x43bd00 (lit, z test, stippled) with a triangle's frame, z buffer, texture, light table and size.
    sure 0x0043_d880 untyped patch_span_lit_ztest_stipple;
    /// Patches the copy of span routine 0x43be40 (lit, stippled, no z) with a triangle's frame, texture, light table and size.
    sure 0x0043_d8d0 untyped patch_span_lit_stipple;
    /// The software rasterizer for flat-shaded triangles.
    sure 0x0043_e6e0 untyped draw_triangle_flat;
    /// Writes x86 code converting a row of pixels between two formats into a buffer, returns it (generated_code.c).
    sure 0x0043_fae0 untyped pixel_converter_generate;
    /// pixel_converter_generate's template: argument loads, the jump over the loop (patched later).
    sure 0x0043_fd60 untyped converter_write_prologue;
    /// pixel_converter_generate's template: dec/jnz back, epilogue; patches both loop jumps.
    sure 0x0043_fdf0 untyped converter_write_loop_end;
    /// pixel_converter_generate's template: load a 1-4 byte source pixel into ebx.
    sure 0x0043_fe40 untyped converter_write_load;
    /// pixel_converter_generate's template: ebx = palette[source byte].
    sure 0x0043_ff40 untyped converter_write_palette_load;
    /// pixel_converter_generate's template: store edx as a 1-4 byte destination pixel.
    sure 0x0043_ffb0 untyped converter_write_store;
    /// pixel_converter_generate's template: mov edx, the value the output starts from.
    sure 0x0044_00b0 untyped converter_write_start;
    /// pixel_converter_generate's template: eax = ebx & source mask, shifted (or a constant).
    sure 0x0044_00f0 untyped converter_write_extract;
    /// pixel_converter_generate's template: shift eax, AND destination mask, OR into edx.
    sure 0x0044_01b0 untyped converter_write_insert;
    /// Copies a row of 1-byte pixels (pixel_converter_generate's pick for identical formats).
    sure 0x0044_0346 untyped copy_pixels_8;
    /// Copies a row of 2-byte pixels (same, identical formats).
    sure 0x0044_03ad untyped copy_pixels_16;
    /// Copies a row of 3-byte pixels (same, identical formats).
    sure 0x0044_0414 untyped copy_pixels_24;
    /// Copies a row of 4-byte pixels (same, identical formats).
    sure 0x0044_0448 untyped copy_pixels_32;
    /// Copies 16-bit pixels except those of the key color (plain sprite frames with a transparent color).
    sure 0x0044_048c untyped copy_pixels_keyed;
}
