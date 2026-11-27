//! 2D pictures: sprite sets and their frames, textured rectangles, JPEG pictures.

use bridge_macros::game_function;

/// Draws a textured, colored rectangle, clipped to the screen: DrawPrimitive (fan of 4), or two triangles of the Software Renderer.
#[game_function(0x0040_c0d0, untyped, sure)]
pub fn draw_sprite();

/// A filled, translucent rectangle (x, y, w, h, alpha) as a Direct3D quad (the location's fade at 0x420b55; the timed bar of f_0045aad0 at y 440).
#[game_function(0x0040_c8e0, untyped, guess)]
pub fn draw_rect_quad();

/// Returns the sprite set (.spr) of that name, loading it the first time; later calls count references.
#[game_function(0x0041_69e0, untyped, sure)]
pub fn load_sprite_set();

/// Draws one frame of a sprite set (this) at x, y (frame, part rectangle or 0) into the target at 0x54c150, clipped to 0x54c170; the cursor is mouse.spr drawn at the mouse.
#[game_function(0x0041_b920, untyped, sure)]
pub fn draw_sprite_frame();

/// A sprite frame's soft shadow: pixels the frame leaves uncovered but offset copies of its shape cover are darkened to 1/2, 5/8 or 3/4 per channel, read and written back (the carried item's, in the give and use modes' draws).
#[game_function(0x0041_bdb0, untyped, sure)]
pub fn sprite_shadow_draw();

/// Copies 16-bit pixels with MMX (8 bytes at a time); draw_sprite_row_mmx's copy.
#[game_function(0x0041_c3a0, untyped, sure)]
pub fn copy_pixels_mmx();

/// draw_sprite_row for CPUs with MMX (0x659114): the same pixels, copied by copy_pixels_mmx.
#[game_function(0x0041_c5a0, untyped, sure)]
pub fn draw_sprite_row_mmx();

/// Draws one row of a compressed sprite frame: skip n pixels (< 0x8000), n times one color (0x8000), n pixels as they are (0xc000), 0 ends.
#[game_function(0x0041_c8a0, untyped, sure)]
pub fn draw_sprite_row();

/// Thiscall on a sprite set: draws a frame as a camera-facing sprite at a world position (float[3] pointer) with size, alpha and colour; hooked (effects.rs blends the position, size and alpha between ticks).
#[game_function(0x0045_e150, untyped, guess)]
pub fn sprite_draw_world();

/// Decodes a JPEG ("JPEG: sx=..." debug line) row by row into a surface through a generated converter.
#[game_function(0x004a_e1e0, untyped, guess)]
pub fn load_jpeg_to_surface();
