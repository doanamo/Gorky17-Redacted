//! The text canvas (2D drawing on the locked picture), the fonts and the game's texts.

use bridge_macros::game_function;
use crate::GameStr;

/// The text canvas (0x53d438) made from the target's pixels 0x54b1e4, width 0x53d52c, height, pitch; every text drawing gets it.
#[game_function(0x0040_84c0, untyped, guess)]
pub fn text_canvas();

/// Thiscall on the text canvas: copies a rectangle (x, y, width, height) of it into a buffer whose header keeps the size; the game over screen's still.
#[game_function(0x0043_4740, untyped, guess)]
pub fn screen_rect_copy();

/// Thiscall on the text canvas (x, y, buffer; ret 0Ch): draws a screen_rect_copy buffer (header: width, height; pixels from +0x10) at x, y, clipped to the canvas; hooked for game_over_draw's call (widescreen.rs).
#[game_function(0x0043_4930, untyped, sure)]
pub fn screen_rect_draw();

/// Copies a rectangle of a surface into the canvas (this): x, y, surface, source x, y, width, height (ret 1Ch); the slot picture.
#[game_function(0x0043_4f70, untyped, guess)]
pub fn blit_surface_rect();

/// Thiscall on the text canvas: a line from x0, y0 to x1, y1 in a colour (ret 14h); draw_main_menu draws the picture's 1-pixel black border with four of them every frame.
#[game_function(0x0043_5200, untyped, guess)]
pub fn canvas_draw_line();

/// Cdecl (canvas, x, y, format, ...): formats the text (f_004f6a3c, a vsprintf) and draws it on the text canvas at x, y (f_00435820, as draw_text); fps_counter_draw's lines.
#[game_function(0x0043_57b0, untyped, guess)]
pub fn canvas_printf();

/// The text for a string id (the game's language table; wraps 0x0040f370).
#[game_function(0x0045_ba60, cdecl, sure)]
pub fn get_string(id: u32) -> GameStr;

/// The width of a text in the menu font (thiscall, text; in ST0): the sum of the characters' advances.
#[game_function(0x0047_ab90, untyped, sure)]
pub fn menu_text_width();

/// Draws one character of a menu font (thiscall; x, y floats, character, scale, colour, flag; ret 18h): set_texture, then draw_sprite; the advance in ST0; hooked (text_edges.rs).
#[game_function(0x0047_abe0, untyped, sure)]
pub fn draw_menu_char();

/// A 3D font object's constructor (thiscall; name, 256, 256, size; ret 10h): a 0x1418-byte object, its two texture numbers at +0xc and +0x10 (loaded by name, not yet made); made in build_main_menu (3d_menu) and load_interface_sprites (3d_msg); hooked (text_edges.rs).
#[game_function(0x0047_ad40, untyped, guess)]
pub fn menu_font_new();

/// Draws a text in the menu font (thiscall; x, y floats centred on x, text, scale, colour 0x00GGGGGG, flag), one character at a time; the menu draws it with additive blending.
#[game_function(0x0047_b160, untyped, sure)]
pub fn draw_menu_text();

/// Draws a text in a font on the text canvas (text_canvas) at x, y in a colour (the screen's pixel format), with a shadow when asked (f_00435820 twice).
#[game_function(0x0047_b4e0, cdecl, guess)]
pub fn draw_text(font: u32, x: i32, y: i32, text: GameStr, colour: u32, shadow: bool);

/// The width of a text in a font, in pixels.
#[game_function(0x0047_b5e0, cdecl, guess)]
pub fn text_width(font: u32, text: GameStr) -> i32;

/// Draws a text centred on x (its width from text_width), via draw_text; the battle panel's HP numbers.
#[game_function(0x0047_b640, cdecl, guess)]
pub fn draw_text_centred(font: u32, x: i32, y: i32, text: GameStr, colour: u32, shadow: bool);
