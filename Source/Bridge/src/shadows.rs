//! The characters' shadows: casters, the shadow buffer and its texture.

use bridge_macros::game_function;

/// (Direct3D path) makes the shadow texture (the argument's side; 0x100 from main_loop) and the N x N byte buffer its texels come from (N = 0x54bf0c, twice the side), and the 8 x 8 screen cells (shadow_cells_make).
#[game_function(0x0040_cc30, untyped, guess)]
pub fn shadow_texture_create();

/// The 64 shadow cells at 0x54b200 (0x34 bytes: used, ..., screen x0 y0 x1 y1 at +0x14, texture u0 v0 u1 v1): 80 x 60 pixels each, a 640 x 480 screen (widescreen spreads them).
#[game_function(0x0040_cf70, untyped, guess)]
pub fn shadow_cells_make();

/// (Direct3D path) locks the shadow texture, turns each used cell's 2 x 2 buffer blocks into texels (the copied routine at 0x53d100) and draws the used cells as textured squares.
#[game_function(0x0040_d150, untyped, guess)]
pub fn shadow_texture_upload();

/// One shadow triangle, from the view's -1..1 scaled by N x 0.5, into the shadow buffer (f_0043e100; the Software Renderer: f_0043e6e0).
#[game_function(0x0040_d810, untyped, guess)]
pub fn shadow_fill_triangle();

/// Per frame: the casters' count and the cells' used flags to 0, each caster rectangle to 642 x 482 .. 0.
#[game_function(0x0041_8d50, untyped, guess)]
pub fn shadow_frame_reset();

/// Registers a shadow caster and projects its bounding box for the shadow buffer (thiscall on the shadow object: ground height, two mesh words, the box's min and max, the object, the model; ret 1Ch); hooked (shadow_penumbra.rs notes the caster's feet).
#[game_function(0x0041_9970, untyped, guess)]
pub fn shadow_project_caster();

/// (thiscall, ret 8) after an object's draw, every registered caster's triangles projected from the light onto the ground into the shadow buffer (f_00446890); view_setup_c first, f_00438d50(1.0) last.
#[game_function(0x0041_a8c0, untyped, guess)]
pub fn shadow_fill_casters();

/// Fills a triangle into the N x N byte shadow buffer (0x54bf04, side 0x54bf0c).
#[game_function(0x0043_e100, untyped, guess)]
pub fn shadow_buffer_triangle();

/// One projected caster triangle (three linked points) clipped and handed to shadow_fill_triangle (f_0040d810).
#[game_function(0x0044_6890, untyped, guess)]
pub fn shadow_fill_clipped();
