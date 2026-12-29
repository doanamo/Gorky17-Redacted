//! 2D pictures: sprite sets and their frames, textured rectangles, JPEG pictures.

use crate::world::Point;
use bridge_macros::{game_function, game_struct};
use crate::{GameStr, Var};
use crate::value::fixed;

/// A sprite set (a .spr file loaded): its frames.
#[game_struct]
pub struct SpriteSet {
    /// How many frames it has.
    #[at(0x8)]
    frame_count: u32,
    /// Its frame table: per frame (8 bytes) where its pixels start (from `pixels`) and its
    /// dims (width in the low 15 bits, a "plain" flag 0x8000, height in the high 16 bits).
    #[at(0xc)]
    frame_table: u32,
    /// Where the frames' pixel data starts.
    #[at(0x10)]
    pixels: u32,
}

/// 16-bit words of a sprite frame's data (`SpriteSet::frame`).
#[game_struct]
pub struct SpriteWords {
    /// Word `index` from the frame's start.
    #[at(0x0)]
    word: [u16],
}

impl SpriteWords {
    /// The words as pixels in guest memory (to lend them as a slice, `Pixels::with_slice`).
    pub fn as_pixels(self) -> crate::renderer::Pixels {
        crate::renderer::Pixels(self.0)
    }
    /// Where the words lie in guest memory.
    pub fn address(self) -> u32 {
        self.0.get()
    }
}

impl SpriteSet {
    /// Frame `index`'s dims and pixel data, None for a frame it doesn't have.
    pub fn frame(self, index: u32) -> Option<(u32, SpriteWords)> {
        if index >= self.frame_count().get() {
            return None;
        }
        let entry = self.frame_table().get().wrapping_add(8 * index);
        let (offset, dims) = (crate::machine::rd32(entry), crate::machine::rd32(entry + 4));
        let data = std::num::NonZeroU32::new(self.pixels().get().wrapping_add(offset))?;
        Some((dims, SpriteWords(data)))
    }
}

/// Where `draw_sprite_frame` draws: the picture and its clip rectangle.
#[game_struct]
pub struct SpriteTarget {
    /// The picture's bytes per row.
    #[at(0x0)]
    pitch: u32,
    /// The picture's pixels (16-bit).
    #[at(0x4)]
    pixels: Option<SpriteWords>,
    /// The map point at the picture's corner (`draw_sprite_frame_at` draws a map point x, y at
    /// x - this, y - `origin_y`): the camera's whole-pixel position.
    #[at(0xc)]
    origin_x: i32,
    /// The same for y.
    #[at(0x10)]
    origin_y: i32,
}

/// `draw_sprite_frame`'s target.
pub const SPRITE_TARGET: SpriteTarget = SpriteTarget(fixed(0x0054_c14c));
/// `draw_sprite_frame`'s clip rectangle (right and bottom included).
pub const SPRITE_CLIP: Rect = Rect(fixed(0x0054_c170));

/// Runs `f` with `draw_sprite_frame`'s target moved to `pixels` (`pitch` bytes a row) and its
/// clip rectangle to `clip` (left, top, right, bottom, inclusive), then puts both back.
pub fn with_sprite_target<R>(pixels: crate::renderer::Pixels, pitch: u32, clip: [i32; 4], f: impl FnOnce() -> R) -> R {
    let (old_pitch, old_pixels) = (SPRITE_TARGET.pitch().get(), SPRITE_TARGET.pixels().get());
    let old_clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get()];
    let set_clip = |c: [i32; 4]| {
        SPRITE_CLIP.left().set(c[0]);
        SPRITE_CLIP.top().set(c[1]);
        SPRITE_CLIP.right().set(c[2]);
        SPRITE_CLIP.bottom().set(c[3]);
    };
    SPRITE_TARGET.pitch().set(pitch);
    SPRITE_TARGET.pixels().set(Some(SpriteWords(pixels.0)));
    set_clip(clip);
    let r = f();
    SPRITE_TARGET.pitch().set(old_pitch);
    SPRITE_TARGET.pixels().set(old_pixels);
    set_clip(old_clip);
    r
}

impl SpriteTarget {
    /// The picture's first pixel, as the 2D drawing's pixels.
    pub fn start(self) -> Option<crate::renderer::Pixels> {
        Some(crate::renderer::Pixels(self.pixels().get()?.0))
    }
    /// The pixel at x, y of the picture (no bounds check: within the clip rectangle).
    pub fn pixel(self, x: i32, y: i32) -> Option<Var<u16>> {
        let pixels = self.pixels().get()?;
        let at = (y as u32).wrapping_mul(self.pitch().get()).wrapping_add(2 * x as u32);
        Some(Var::at(pixels.0.get().wrapping_add(at)))
    }
}

/// The sprite sets loaded so far (`load_sprite_set` counts their references).
#[game_struct]
pub struct SpriteLibrary {}

/// The game's one sprite library.
pub const SPRITE_LIBRARY: SpriteLibrary = SpriteLibrary(fixed(0x0057_1708));

/// Runs `f` with a rectangle in guest memory (on the game thread's stack, until `f` returns),
/// for game functions that take one.
pub fn with_rect<R>(left: i32, top: i32, right: i32, bottom: i32, f: impl FnOnce(Rect) -> R) -> R {
    let bytes: Vec<u8> = [left, top, right, bottom].iter().flat_map(|v| v.to_le_bytes()).collect();
    crate::value::with_stack_bytes(&bytes, |at| f(Rect(at)))
}

/// A rectangle on screen, in pixels.
#[game_struct]
pub struct Rect {
    #[at(0x0)]
    left: i32,
    #[at(0x4)]
    top: i32,
    #[at(0x8)]
    right: i32,
    #[at(0xc)]
    bottom: i32,
}
/// Draws a textured, colored rectangle, clipped to the screen: DrawPrimitive (fan of 4), or two triangles of the Software Renderer.
#[game_function(0x0040_c0d0, cdecl, sure, hook = replace)]
pub fn draw_sprite(x: i32, y: i32, width: i32, height: i32, colour: u32, u0: f32, v0: f32, u1: f32, v1: f32, flag: u32);

/// A filled, translucent rectangle (x, y, w, h, alpha) as a Direct3D quad (the location's fade at 0x420b55; the timed bar of f_0045aad0 at y 440).
#[game_function(0x0040_c8e0, untyped, guess)]
pub fn draw_rect_quad();

/// Returns the sprite set (.spr) of that file, loading it the first time; later calls count references.
#[game_function(0x0041_69e0, thiscall, sure)]
pub fn load_sprite_set(this: SpriteLibrary, file: GameStr) -> Option<SpriteSet>;

/// Draws one frame of a sprite set (this) at map point x, y (frame) into what the camera draws into (+0x50), moved by the camera's position and clipped to its clip rectangle (and row spans): unconditional writes, the frame's key colour or runs left out; the background sprites' (.ba, .aba) colours and depths.
#[game_function(0x0041_b320, untyped, sure)]
pub fn draw_sprite_frame_at();

/// Draws one frame of a sprite set (this) at x, y (frame, part rectangle or 0) into the target at 0x54c150, clipped to 0x54c170; the cursor is mouse.spr drawn at the mouse.
#[game_function(0x0041_b920, thiscall, sure, hook = replace)]
pub fn draw_sprite_frame(this: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>);

/// A sprite frame's soft shadow: pixels the frame leaves uncovered but offset copies of its shape cover are darkened to 1/2, 5/8 or 3/4 per channel, read and written back (the carried item's, in the give and use modes' draws; the battle panel's weapon icon's, every frame).
#[game_function(0x0041_bdb0, thiscall, sure, hook = replace)]
pub fn sprite_shadow_draw(sprites: SpriteSet, x: i32, y: i32, frame: u32);

/// Copies count 16-bit pixels (none unless count > 0) from `from` to `to`, forwards: more than 7 a pixel at a time until `to` is 8-byte aligned, then 8 bytes at a time with MMX (mm0 keeps the last 8; emms leaves the x87 top 0, all empty), then the rest; the background's rows (f_004308b0) and draw_sprite_row_mmx's copy. Hand-written: the sprite rows' loops after it write only cx or ax and go on with the whole register, so eax, ecx and edx as it leaves them matter.
#[game_function(0x0041_c3a0, fastcall, sure)]
pub fn copy_pixels_mmx(to: Option<Var<u16>>, from: Option<Var<u16>>, count: i32);

/// draw_sprite_row for CPUs with MMX (0x659114): the same pixels, copied by copy_pixels_mmx.
#[game_function(0x0041_c5a0, untyped, sure)]
pub fn draw_sprite_row_mmx();

/// Draws one row of a compressed sprite frame: skip n pixels (< 0x8000), n times one color (0x8000), n pixels as they are (0xc000), 0 ends.
#[game_function(0x0041_c8a0, untyped, sure)]
pub fn draw_sprite_row();

/// Draws the world sprites' batch and empties it: the quads sprite_draw_world queued (count 0x658538), turned to face the camera, in one draw with the batch's blend mode (0x525308), depth write off and, unless 0x696ea0 is set, the depth test off; nothing when empty. sprite_draw_world calls it before it queues its own quad, and location_frame after the late pass, so the last sprite queued is drawn only at the next one or there: over anything drawn at once in between (a text).
#[game_function(0x0045_d8d0, cdecl, sure)]
pub fn sprite_batch_flush();

/// Thiscall on a sprite set: draws a frame as a camera-facing sprite at a world position (float[3] pointer) with size, alpha and colour, as a quad queued in the world sprites' batch (sprite_batch_flush first draws the one queued before); hooked (effects.rs blends the position, size and alpha between ticks).
#[game_function(0x0045_e150, thiscall, guess, hook = replace)]
pub fn sprite_draw_world(this: SpriteSet, point: Option<Point>, frame: u32, size: f32, alpha: f32, red: u32, green: u32, blue: u32);

/// Draws a sprite frame with its middle at x, y (nothing without a sprite set).
#[game_function(0x0047_d740, cdecl, sure)]
pub fn draw_sprite_centred(x: i32, y: i32, sprite: Option<SpriteSet>, frame: u32);

/// Fits a sprite frame into a rectangle (rect, sprite set, frame): the frame's width and height, then f_0047d6a0(rect, width, height); how the inventory screen and the battle panel draw item pictures; hooked (item_badges.rs).
#[game_function(0x0047_d7b0, cdecl, guess, hook = replace)]
pub fn fit_sprite_in_rect(rect: Rect, sprite: Option<SpriteSet>, frame: u32);

/// Decodes a JPEG ("JPEG: sx=..." debug line) row by row into a surface through a generated converter.
#[game_function(0x004a_e1e0, untyped, guess)]
pub fn load_jpeg_to_surface();

/// libjpeg 6b's `jpeg_decompress_struct` (0x1b0 bytes, its booleans single bytes: the layout
/// `load_jpeg_to_surface`'s reads of output_width +0x5c, output_components +0x68 and
/// output_scanline +0x78 fit), as far as read here.
#[game_struct]
pub struct JpegDecompress {
    /// How many components the picture has (`num_components`; 3: Y, Cb, Cr).
    #[at(0x24)]
    component_count: i32,
    /// The quantization tables by number (`quant_tbl_ptrs[4]`).
    #[at(0x90)]
    quant_table: [Option<JpegQuantTable>],
    /// The components (`comp_info`), set by jpeg_read_header.
    #[at(0xc4)]
    components: Option<JpegComponents>,
}

/// libjpeg's `jpeg_component_info` array (0x54 bytes each).
#[game_struct]
pub struct JpegComponents {
    #[at(0x0, stride = 0x54)]
    component: [JpegComponent],
}

/// One component: its sampling factors and its quantization table's number.
#[game_struct]
pub struct JpegComponent {
    #[at(0x8)]
    h_samp_factor: i32,
    #[at(0xc)]
    v_samp_factor: i32,
    #[at(0x10)]
    quant_tbl_no: i32,
}

/// libjpeg 6b's `JQUANT_TBL`: the 64 quantizer steps in natural order (row by row: vertical
/// frequency, then horizontal), not the zigzag order of the file's DQT marker.
#[game_struct]
pub struct JpegQuantTable {
    #[at(0x0)]
    step: [u16],
}

/// libjpeg 6b's jpeg_start_decompress(cinfo), after jpeg_read_header: starts the decoder (TRUE
/// when done); called by load_jpeg_to_surface; hooked (full_colour.rs keeps the picture's
/// quantization tables for the scenery's deblocking).
#[game_function(0x004d_ddc0, cdecl, guess, hook = replace)]
pub fn jpeg_start_decompress(cinfo: JpegDecompress) -> u32;
