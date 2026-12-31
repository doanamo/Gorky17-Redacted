//! The text canvas (2D drawing on the locked picture), the fonts and the game's texts.

use bridge_macros::{game_function, game_struct};
use crate::value::fixed;
use crate::{GameStr, TextBuffer};

/// A picture the game draws into or saves (its surface object).
#[game_struct]
pub struct Surface {}

impl Surface {
    /// It as the canvas it is: the game draws on both alike.
    pub fn canvas(self) -> TextCanvas {
        TextCanvas(self.0)
    }
}

/// A 3D font (menu_font_new makes one; 0x1418 bytes).
#[game_struct]
pub struct MenuFont {
    /// Its textures' width and height in texels (256): `draw_menu_char` divides a cell's
    /// texels by them for its texture coordinates.
    #[at(0x4)]
    texture_width: u32,
    #[at(0x8)]
    texture_height: u32,
    /// Its two textures' numbers (loaded by name, made at their first use).
    #[at(0xc)]
    first_texture: u32,
    #[at(0x10)]
    second_texture: u32,
    /// Each character code's cell (0-255), as `draw_menu_char` reads it.
    #[at(0x18, stride = 0x14)]
    cell: [MenuFontCell],
}

/// A 3D font character's cell (20 bytes): the rectangle of its texture `draw_menu_char` draws
/// as the character's square, and that texture.
#[game_struct]
pub struct MenuFontCell {
    /// The cell's left and top texel.
    #[at(0x0)]
    x: u32,
    #[at(0x4)]
    y: u32,
    /// Its width and height: its texture coordinates run from x to x + width (and y to
    /// y + height); the square drawn is one texel more in each.
    #[at(0x8)]
    width: u32,
    #[at(0xc)]
    height: u32,
    /// The texture's number (one of the font's two; given to `set_texture`).
    #[at(0x10)]
    texture: u32,
}

impl MenuFont {
    /// Room for a new font from the game's heap (menu_font_new makes it there).
    pub fn allocate() -> Option<MenuFont> {
        crate::crt::allocate(0x1418).map(MenuFont)
    }
}

/// The menu's font's name, "3d_menu" (build_main_menu makes the menu's font with it: 256, 256, -6).
pub const MENU_FONT_NAME: GameStr = GameStr(fixed(0x0051_db34));

/// The game's file object (0x44 bytes; made on the stack): the constructor, open, close and the
/// destructor below.
#[game_struct]
pub struct GameFile {
    /// Not 0 when opening failed.
    #[at(0x20)]
    error: u32,
}

/// Runs `f` with a game file object on the game thread's stack, made and destroyed around it.
pub fn with_game_file<R>(f: impl FnOnce(GameFile) -> R) -> R {
    crate::value::with_stack_bytes(&[0; 0x44], |at| {
        let file = GameFile(at);
        game_file_new(file);
        let result = f(file);
        game_file_drop(file);
        result
    })
}

/// Reads a line of an open game file (thiscall; buffer, size; ret 8): up to and with its line feed, at most size - 1 bytes, a CR LF ending made LF, zero-terminated; the buffer, or None at the file's end (or for a size below 2). The game reads its text files with it: lang.dat's string.tab (f_0040f470), items.inf (f_0047d420) and dialogues (f_00458910), and the scripts; hooked (texts.rs: the corrections of text_localization.txt, and the commands restored_lines.rs adds to a scriptlet).
#[game_function(0x0040_3050, thiscall, guess, hook = replace)]
pub fn game_file_read_line(this: GameFile, buffer: Option<GameStr>, size: u32) -> Option<GameStr>;

/// The buffer game_file_read_line filled: the line it returned and its size argument.
pub fn read_line_buffer(line: GameStr, size: u32) -> TextBuffer {
    TextBuffer::of(line, size)
}

/// The game file object's constructor (vtable 0x5082ec, nothing open).
#[game_function(0x0040_32c0, thiscall, guess)]
pub fn game_file_new(this: GameFile);

/// The game file object's destructor (closes it first).
#[game_function(0x0040_3350, thiscall, guess)]
pub fn game_file_drop(this: GameFile);

/// Opens a game file (path, mode: 'c' creates, a flag).
#[game_function(0x0040_33c0, thiscall, guess)]
pub fn game_file_open(this: GameFile, path: GameStr, mode: u32, flag: u32);

/// Closes a game file (its vtable +8, then the handle).
#[game_function(0x0040_35c0, thiscall, guess)]
pub fn game_file_close(this: GameFile);

/// The text canvas (0x53d438) made from the target's pixels 0x54b1e4, width 0x53d52c, height, pitch; every text drawing gets it.
#[game_function(0x0040_84c0, untyped, guess)]
pub fn text_canvas();

/// The text canvas the 2D texts and pictures are drawn on.
#[game_struct]
pub struct TextCanvas {
    /// Its size in pixels.
    #[at(0x0)]
    width: u32,
    #[at(0x4)]
    height: u32,
    /// Bytes from one row to the next.
    #[at(0x8)]
    pitch: u32,
    /// Where its (0, 0) lies in the pixels: added to every position drawn at.
    #[at(0xc)]
    origin_x: i32,
    #[at(0x10)]
    origin_y: i32,
    /// Its clip rectangle, inclusive.
    #[at(0x14)]
    left: i32,
    #[at(0x18)]
    top: i32,
    #[at(0x1c)]
    right: i32,
    #[at(0x20)]
    bottom: i32,
    /// Its pixels and the bytes a pixel.
    #[at(0x24)]
    pixels: Option<crate::renderer::Pixels>,
    #[at(0x28)]
    pixel_bytes: u32,
}

/// A letter of a pixel font (`TEXT_FONTS`): its size, one byte a pixel from +0x10, the
/// transparent value.
#[game_struct]
pub struct Glyph {
    #[at(0x0)]
    width: i32,
    #[at(0x4)]
    height: i32,
    /// Bytes a pixel: 1 in the game's fonts (`glyph_blit` draws the others as nothing).
    #[at(0x8)]
    pixel_bytes: u32,
    /// The value of a pixel left transparent.
    #[at(0xc)]
    key: u32,
    #[at(0x10)]
    pixel: [u8],
}

/// A pixel font: a letter (`Glyph`) or none for each of the 256 codes. The game loads four
/// (`load_text_fonts` from other.dat's `<name>_1.fnt`, with the language's variant over it):
/// 0 "01_credits", 1 "02_dialog", 2 "03_small", 3 "04_system"; `draw_text` takes the number.
#[game_struct]
pub struct TextFont {
    #[at(0x0)]
    glyph: [Option<Glyph>],
}

/// The number of pixel fonts `draw_text` takes.
pub const TEXT_FONT_COUNT: u32 = 4;

/// Pixel font `number` (below TEXT_FONT_COUNT).
pub fn text_font(number: u32) -> TextFont {
    assert!(number < TEXT_FONT_COUNT, "text font {number}");
    TextFont(fixed(0x0068_b1e8 + number * 0x404))
}

/// A letter of a sprite font: its rectangle in the font's frame of fonts.spr (inclusive), its
/// advance and its baseline's row (its last row above the baseline; the font's letters are
/// drawn with that row on the line's).
#[game_struct]
pub struct SpriteLetter {
    #[at(0x0)]
    left: i32,
    #[at(0x4)]
    top: i32,
    #[at(0x8)]
    right: i32,
    #[at(0xc)]
    bottom: i32,
    #[at(0x10)]
    advance: i32,
    #[at(0x14)]
    baseline: i32,
}

/// A sprite font (0x1808 bytes; `load_interface_sprites` makes three from fonts.spr: 0 "01_inv",
/// 1 "02_HP", 2 "03_sejf"): its 256 letters, the frame of fonts.spr they are cut from and the
/// pixels added to each advance.
#[game_struct]
pub struct SpriteFont {
    #[at(0x0, stride = 0x18)]
    letter: [SpriteLetter],
    #[at(0x1800)]
    frame: u32,
    #[at(0x1804)]
    spacing: i32,
}

/// The sprite fonts made so far, by number.
#[game_struct]
pub struct SpriteFonts {
    #[at(0x0)]
    font: [Option<SpriteFont>],
}

pub const SPRITE_FONTS: SpriteFonts = SpriteFonts(fixed(0x0069_629c));
/// The number of sprite fonts the game makes.
pub const SPRITE_FONT_COUNT: u32 = 3;

/// A screen_rect_copy picture: its header's width.
#[game_struct]
pub struct ScreenPicture {
    #[at(0x0)]
    width: i32,
}

/// Writes a surface as a BMP into an open game file.
#[game_function(0x0042_c220, cdecl, guess)]
pub fn write_surface_bmp(file: GameFile, surface: Surface);

/// Makes a surface (this) of pixels already in memory: pixels, width, height, pitch and the pixel format (a DDPIXELFORMAT, copied in; ret 14h). The pixels are not copied: the surface reads them where they lie.
#[game_function(0x0043_4250, thiscall, sure)]
pub fn surface_wrap(this: Surface, pixels: u32, width: u32, height: u32, pitch: u32, format: u32);

/// Thiscall on the text canvas (x, y, width, height, colour; ret 14h): fills the rectangle at x,
/// y (plus the canvas's origin), clipped to the canvas, with the colour (the screen's format);
/// location_mode_draw's cutscene letterbox bars; hooked (render/pictures.rs).
#[game_function(0x0043_44f0, thiscall, sure, hook = replace)]
pub fn canvas_fill_rect(this: TextCanvas, x: i32, y: i32, width: i32, height: i32, colour: u32);

/// Thiscall on the text canvas: copies a rectangle (x, y, width, height) of it into a buffer whose header keeps the size; the game over screen's still.
#[game_function(0x0043_4740, untyped, guess)]
pub fn screen_rect_copy();

/// Thiscall on the text canvas (x, y, buffer; ret 0Ch): draws a screen_rect_copy buffer (header: width, height; pixels from +0x10) at x, y, clipped to the canvas; hooked for game_over_draw's call (widescreen.rs).
#[game_function(0x0043_4930, thiscall, sure, hook = replace)]
pub fn screen_rect_draw(this: TextCanvas, x: i32, y: i32, picture: ScreenPicture);

/// Thiscall on the text canvas (x, y, letter, colour; ret 10h): draws a one-byte-a-pixel letter
/// at x, y (plus the canvas's origin), its pixels that are not the key in the colour (the
/// screen's pixel format), clipped to the canvas; the pixel fonts' letters (f_00435820, for
/// draw_text); hooked (render/fonts.rs).
#[game_function(0x0043_4d10, thiscall, guess, hook = replace)]
pub fn glyph_blit(this: TextCanvas, x: i32, y: i32, glyph: Glyph, colour: u32);

/// Copies a rectangle of a surface into the canvas (this): x, y, surface, source x, y, width, height (ret 1Ch); the slot picture.
#[game_function(0x0043_4f70, thiscall, guess, hook = replace)]
pub fn blit_surface_rect(this: Surface, x: i32, y: i32, surface: Option<Surface>, source_x: i32, source_y: i32, width: i32, height: i32);

/// Thiscall on the text canvas: a line from x0, y0 to x1, y1 in a colour (ret 14h); draw_main_menu draws the picture's 1-pixel black border with four of them every frame.
#[game_function(0x0043_5200, untyped, guess)]
pub fn canvas_draw_line();

/// Cdecl (canvas, x, y, format, ...): formats the text (f_004f6a3c, a vsprintf) and draws it on the text canvas at x, y (f_00435820, as draw_text); fps_counter_draw's lines.
#[game_function(0x0043_57b0, untyped, guess)]
pub fn canvas_printf();

/// The text for a string id (the game's language table; wraps 0x0040f370).
#[game_function(0x0045_ba60, cdecl, sure)]
pub fn get_string(id: u32) -> GameStr;

/// Draws a letter of sprite font `font` with its rectangle's corner at x, y (cdecl; the callers
/// put the letter's baseline row on the line's): draw_sprite_frame with fonts.spr's frame and the
/// letter's rectangle; returns the advance plus the font's spacing; hooked (render/fonts.rs).
#[game_function(0x0047_a6e0, cdecl, guess, hook = replace)]
pub fn sprite_font_draw(x: f32, y: f32, code: u32, font: u32) -> i32;

/// Draws a text in a sprite font (`sprite_font_draw`) centred on x, its baseline at y; the count dialog's count.
#[game_function(0x0047_a970, cdecl, sure)]
pub fn sprite_font_draw_centred(x: i32, y: i32, text: GameStr, font: u32);

/// The width of a text in the menu font (thiscall, text; in ST0): the sum of the characters' advances.
#[game_function(0x0047_ab90, thiscall, sure)]
pub fn menu_text_width(this: MenuFont, text: GameStr) -> f64;

/// Draws one character of a menu font (thiscall; x, y floats, character, scale, colour, flag; ret 18h): set_texture, then draw_sprite; the advance in ST0; hooked (text_edges.rs).
#[game_function(0x0047_abe0, thiscall, sure, hook = replace)]
pub fn draw_menu_char(this: MenuFont, x: f32, y: f32, character: u32, scale: f32, colour: u32, flag: u32) -> f64;

/// A 3D font object's constructor (thiscall; name, 256, 256, size; ret 10h): a 0x1418-byte object, its two texture numbers at +0xc and +0x10 (loaded by name, not yet made); made in build_main_menu (3d_menu) and load_interface_sprites (3d_msg); hooked (text_edges.rs).
#[game_function(0x0047_ad40, thiscall, guess, hook = replace)]
pub fn menu_font_new(this: MenuFont, name: GameStr, width: u32, height: u32, size: i32) -> MenuFont;

/// Draws a text in the menu font (thiscall; x, y floats centred on x, text, scale, colour 0x00GGGGGG, flag), one character at a time; the menu draws it with additive blending.
#[game_function(0x0047_b160, thiscall, sure, hook = replace)]
pub fn draw_menu_text(this: MenuFont, x: f32, y: f32, text: GameStr, scale: f32, colour: u32, flag: u32);

/// Loads the four pixel fonts (`TextFont`) and puts the language's letters over each.
#[game_function(0x0047_b490, cdecl, guess)]
pub fn load_text_fonts();

/// Draws a text in a font on the text canvas (text_canvas) at x, y in a colour (the screen's pixel format), with a shadow when asked (f_00435820 twice).
#[game_function(0x0047_b4e0, cdecl, guess, hook = replace)]
pub fn draw_text(font: u32, x: i32, y: i32, text: GameStr, colour: u32, shadow: bool);

/// The width of a text in a font, in pixels.
#[game_function(0x0047_b5e0, cdecl, guess)]
pub fn text_width(font: u32, text: GameStr) -> i32;

/// Draws a text centred on x (its width from text_width), via draw_text; the battle panel's HP numbers.
#[game_function(0x0047_b640, cdecl, guess)]
pub fn draw_text_centred(font: u32, x: i32, y: i32, text: GameStr, colour: u32, shadow: bool);
