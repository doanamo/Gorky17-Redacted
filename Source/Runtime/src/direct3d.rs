//! Direct3D 6 on Metal (Phase 4b): the game's triangles drawn by the GPU at a higher resolution.
//!
//! **What the game sends** (RUNTIME.md, "What the game draws through Direct3D"): pretransformed
//! vertices only (screen x and y in 640×480 pixels, z, 1/w, two colours, texture coordinates),
//! triangle lists and fans and some lines, 16-bit textures, and D3D5-style render states. So the
//! GPU only rasterizes; scaling the picture means scaling x and y, which are floats.
//!
//! **Layers** (PROJECT.md, "Decisions in force"). The game also draws with its own code into the same
//! back buffer and Z-buffer (about 5 `Lock`s a frame), and reads them back (the Z-buffer, in
//! `measure_zbuffer_depths`). So each 640×480 surface the GPU draws into has a high-resolution
//! twin here, as large as the picture's rectangle in the window (the Z-buffer one in 32-bit
//! floats):
//! - Direct3D's drawing goes into the twin only, which is then newer than guest memory.
//! - `lock`: if the twin is newer, a GPU pass shrinks it to 640×480 (colour: the average of the
//!   twin pixels a game pixel covers; depth: the one at its middle) into guest memory; then a
//!   copy of the memory is kept.
//! - `unlock`: the pixels that differ from the copy are what the game drew; only they are
//!   painted into the twin, scaled as the window scales the software picture (sharp bilinear).
//!   (Shrunk colours carry a mark, `MARK`, so even a write of the same colour counts; depths
//!   use "mixed" pixels instead, `paint_depths`.)
//!   Everything else keeps the high-resolution picture.
//! - `flip`: the twins swap with the surfaces' memory (as ddraw.rs swaps it), and the front
//!   twin goes to the window (display.rs, `submit_texture`).
//!
//! **Resolution:** the twins are exactly the picture's rectangle in the window (display.rs,
//! `fit`), so the GPU's pixels are the screen's, with no scaling afterwards; or 640×480 times
//! `--metal-scale`. Checked at every flip.
//!
//! **Pixel centres:** Direct3D 6 puts a pixel's centre at whole coordinates, Metal at .5: every
//! vertex moves half a pixel. **Perspective:** textures and colours are interpolated
//! perspective-correctly (the original turns that off); `--affine-textures` gives the original's
//! straight interpolation.
//!
//! All Metal work goes to the queue the window also uses (display.rs, `metal`), so it runs in
//! the order it was sent. The only waits are the reads back into guest memory.

use bridge::Flow;
use bridge::windows::Buffer as GuestBuffer;
use crate::display::HEIGHT;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::*;
use std::collections::{BTreeMap, HashMap};
use std::ptr::NonNull;

const H: usize = HEIGHT;

/// The game's surfaces' width in pixels: 640, or wider with widescreen (widescreen.rs, fixed for
/// the run). The twins cover all of it; a frame uses its first `widescreen::active()` columns.
fn cols() -> usize {
    crate::widescreen::width() as usize
}

// sprite_shadow_draw (`f_0041bdb0`): the carried item's soft shadow (`shadow_alpha`).

/// The rectangles (x0, y0, x1, y1) `sprite_shadow_draw` may darken since the interface Lock.
static SHADOWS: std::sync::Mutex<Vec<[usize; 4]>> = std::sync::Mutex::new(Vec::new());

/// sprite_shadow_draw is called (the sprite set; x, y, frame): notes the
/// rectangle it may darken, the frame's own moved 3 rows down, so that only pixels there can be
/// taken as shadow. Elsewhere a drawn colour that happens to equal such a darkening of the
/// background in memory showed the GPU's picture through the interface (the level-up screen
/// over fire). The original then runs.
pub fn shadow_drawn(sprites: bridge::sprites::SpriteSet, x: i32, y: i32, frame: u32) -> Flow {
    let Some((size, _)) = sprites.frame(frame) else { return Flow::RunOriginal };
    let (x, y) = (x as i64, y as i64 + 3);
    let (w, h) = ((size & 0x7fff) as i64, (size >> 16) as i64);
    let clamp = |v: i64, max: usize| v.clamp(0, max as i64) as usize;
    let r = [clamp(x, cols()), clamp(y, H), clamp(x + w, cols()), clamp(y + h, H)];
    if r[0] < r[2] && r[1] < r[3] {
        SHADOWS.lock().unwrap().push(r);
    }
    Flow::RunOriginal
}

/// Pixel (x, y) lies in one of `shadows`' rectangles.
fn shadowed(shadows: &[[usize; 4]], x: usize, y: usize) -> bool {
    shadows.iter().any(|r| (r[0]..r[2]).contains(&x) && (r[1]..r[3]).contains(&y))
}

/// A vertex as our shader reads it (32 bytes): the game's vertex in any format is converted to
/// this (ddraw.rs). Colours are Direct3D's 0xAARRGGBB.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub rhw: f32,
    pub diffuse: u32,
    pub specular: u32,
    pub u: f32,
    pub v: f32,
}

/// A 640×480 surface in guest memory: its object, pixels and row length.
#[derive(Clone, Copy, Debug)]
pub struct Mem {
    pub surface: u32,
    pub pixels: u32,
    pub pitch: u32,
}

impl Mem {
    /// The 16-bit value at (x, y) of a locked Z-buffer.
    pub fn depth(&self, x: u32, y: u32) -> u16 {
        GuestBuffer::at(self.pixels + y * self.pitch + 2 * x, 2).map_or(0, |b| b.with(|v| u16::from_le_bytes([v[0], v[1]])))
    }
}

/// A texture's surface as the game filled it, for uploading.
pub struct TextureSource {
    pub surface: u32,
    pub pixels: u32,
    pub pitch: u32,
    pub width: u32,
    pub height: u32,
    /// DDPIXELFORMAT: size, flags, FourCC, bits, then the red, green, blue and alpha masks.
    pub format: [u32; 8],
    /// A facing arrow's draw (facing_arrows.rs): drawn with our own texture (arrow_texture.rs).
    pub facing_arrow: bool,
}

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
pub(crate) type CommandBuffer = Retained<ProtocolObject<dyn MTLCommandBuffer>>;
type Encoder = Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>;
pub(crate) type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;

/// Metal objects made again and again for a frame (the paints' 640×480 values, MetalFX's input
/// and output): each is kept with the command buffer that last used it and given out again
/// once the GPU has finished that command buffer, instead of being made new (making them costs
/// about a tenth of a frame).
pub(crate) struct Reuse<T> {
    items: Vec<(T, CommandBuffer)>,
}

impl<T> Reuse<T> {
    const KEPT: usize = 16;

    pub(crate) fn new() -> Reuse<T> {
        Reuse { items: Vec::new() }
    }

    /// One the GPU no longer uses, if any.
    pub(crate) fn take(&mut self) -> Option<T> {
        let i = self.items.iter().position(|(_, c)| matches!(c.status(), MTLCommandBufferStatus::Completed | MTLCommandBufferStatus::Error))?;
        Some(self.items.swap_remove(i).0)
    }

    /// `item` is used by `commands` (committed, or to be).
    pub(crate) fn keep(&mut self, item: T, commands: CommandBuffer) {
        if self.items.len() >= Self::KEPT {
            self.items.remove(0);
        }
        self.items.push((item, commands));
    }
}

/// A texture's surface on the GPU (`Renderer::texture`). The game rewrites some textures every
/// frame (the shadows: `shadow_resolution.rs`), so instead of a new Metal texture at each
/// rewrite, a few are kept per surface: each holds a copy of the 16-bit texels it was last
/// given, and the command buffer that last drew with it. A rewrite goes into one the GPU has
/// finished with (never one an earlier draw of the frame still has to read), and only its
/// changed rows are converted and uploaded.
struct TextureCopies {
    width: usize,
    height: usize,
    masks: [u32; 4],
    alpha: bool,
    copies: Vec<TextureCopy>,
    /// The copy that holds guest memory as it is now.
    current: usize,
    /// The game has unlocked the surface since `current` was filled.
    stale: bool,
    /// `current` upscaled by MetalFX, with mipmaps (texture_upscale.rs); dropped at a change.
    upscaled: Option<Texture>,
    /// The flip at which the content last changed.
    changed_at: u64,
    /// A 3D font's (drawn by `draw_menu_char`): `current`'s distance fields and its fill and
    /// outline colours, for sharp letter edges (text_edges.rs); dropped at a change.
    font: Option<FontLook>,
    /// The hash of `current`'s texels as a font (`font_key`), the key into `Renderer::fonts`;
    /// dropped at a change.
    font_key: Option<u64>,
}

/// A 3D font's look (text_edges.rs): its distance fields (shape in alpha, fill in red) and its
/// fill and outline colours.
#[derive(Clone)]
struct FontLook {
    fields: Texture,
    fill: [f32; 4],
    outline: [f32; 4],
}

/// A font's fields (`Renderer::fonts`): being worked out on a thread (with the texture's width
/// and height), or ready.
enum FontMaking {
    Pending(std::sync::mpsc::Receiver<crate::text_edges::FontFields>, usize, usize),
    Ready(FontLook),
}

struct TextureCopy {
    texture: Texture,
    /// Its texels as the game wrote them (width × height; empty: never filled).
    held: Vec<u16>,
    /// The command buffer that last drew with it (committed or not).
    used: Option<CommandBuffer>,
}

impl TextureCopy {
    fn free(&self) -> bool {
        self.used.as_ref().is_none_or(|c| matches!(c.status(), MTLCommandBufferStatus::Completed | MTLCommandBufferStatus::Error))
    }
}

/// A surface's high-resolution twin.
struct Target {
    surface: u32,
    /// The picture (with multisampling: resolved from `samples` at the end of every pass).
    color: Texture,
    /// With multisampling: the picture with all its samples, which the GPU draws into.
    samples: Option<Texture>,
    /// Drawn by the GPU since guest memory last got its picture.
    newer: bool,
    /// The interface was painted over the picture without shrinking it first (`lock`, the
    /// write-only Lock): guest memory lacks the GPU's drawing, so `sync` and a resize must
    /// shrink this twin although `newer` is false.
    lagging: bool,
    /// The guest pixels that still hold a shrunk colour (with `MARK`), not one the game wrote.
    marked: Vec<bool>,
    /// Per game pixel: the colour last painted into the twin there (`paint_pixels`), and
    /// whether the GPU drew over it since (a draw, clear or stretch whose screen rectangle
    /// covers it: `drawn_over`). A pixel the game writes with the colour already painted and not
    /// drawn over since is not painted again: the game redraws its whole background every
    /// frame, so otherwise the whole twin was painted (and upscaled) every frame even with the
    /// camera standing still (`RUNTIME.md`, "Painting only what changed").
    painted: Vec<u16>,
    drawn: Vec<bool>,
    /// The GPU's picture was shrunk into guest memory since this twin became the back buffer:
    /// what the game paints now is its interface over the 3D scene (`paint_filter`).
    interface: bool,
}

/// The work buffers of `Renderer::paint_pixels`, kept between calls: per game pixel the masks
/// of what the game wrote (`changed`), what the twin lacks (`needed`), what is painted with the
/// neighbours (`painted`, `across`: `grow_into`'s middle step), and the values the pass reads.
#[derive(Default)]
struct PaintScratch {
    changed: Vec<u8>,
    needed: Vec<u8>,
    painted: Vec<u8>,
    across: Vec<u8>,
    values: Vec<u32>,
    row: Vec<u16>,
}

/// The last picture MetalFX upscaled (opaque 0xAARRGGBB, 640×480) and its output: the same
/// picture again needs no upscale (`Renderer::upscaled`).
struct UpscaleCache {
    opaque: Vec<u32>,
    input: Texture,
    output: Texture,
    size: (usize, usize),
}

/// The arena `Renderer::upload` slices: the buffer being filled with the offset used and the
/// command buffer of the pass using it, and the buffers waiting for their passes to finish.
struct Arena {
    current: Option<(Buffer, usize, CommandBuffer)>,
    pool: Reuse<Buffer>,
}

/// An open render pass into one target (and the depth twin).
struct Pass {
    surface: u32,
    commands: CommandBuffer,
    encoder: Encoder,
}

/// The game's current screen (`program::CURRENT_SCREEN`): 1 a location (battles too), 3 the
/// main menu (and the in-game menu).
use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION as LOCATION_SCREEN, SCREEN_MENU as MENU_SCREEN};

/// How far (in game pixels) a filter reads around a pixel: bilinear 1, Catmull-Rom 2; MetalFX
/// doesn't say, so a safe 4.
fn reach(filter: Filter) -> usize {
    match filter {
        Filter::Sharp => 1,
        Filter::Smooth => 2,
        Filter::MetalFx => 4,
    }
}

/// Flipped in every colour shrunk into guest memory: the lowest bit of red, green and blue
/// (`shrink_into_memory`). Black reads 0x0821 in memory until the game writes the pixel.
pub const MARK: u16 = 0x0821;

/// Render states the drawing reads (D3DRENDERSTATETYPE).
const ZENABLE: u32 = 7;
const FILLMODE: u32 = 8;
const ZWRITEENABLE: u32 = 14;
const TEXTUREMAG: u32 = 17;
const TEXTUREMIN: u32 = 18;
const SRCBLEND: u32 = 19;
const DESTBLEND: u32 = 20;
const TEXTUREMAPBLEND: u32 = 21;
const ZFUNC: u32 = 23;
const ALPHABLENDENABLE: u32 = 27;
const SPECULARENABLE: u32 = 29;
const TEXTUREADDRESSU: u32 = 44;
const TEXTUREADDRESSV: u32 = 45;

const SHADER: &str = r#"
#include <metal_stdlib>
using namespace metal;

// --- The game's triangles ---
struct InVertex { float4 p; uint diffuse; uint specular; float2 uv; };
struct Out {
    float4 position [[position]];
    float4 diffuse INTERPOLATION;
    float4 specular INTERPOLATION;
    float2 uv INTERPOLATION;
    float point_size [[point_size]];
};

vertex Out vertex_3d(uint id [[vertex_id]], const device InVertex *vertices [[buffer(0)]],
                     constant float &point_size [[buffer(1)]]) {
    InVertex v = vertices[id];
    // Direct3D's pixel centres are at whole coordinates, Metal's at .5.
    float2 ndc = float2((v.p.x + 0.5) / GAME_HALF_W - 1.0, 1.0 - (v.p.y + 0.5) / 240.0);
    float w = v.p.w > 0.0 ? 1.0 / v.p.w : 1.0;
    Out o;
    o.position = float4(ndc * w, v.p.z * w, w);
    o.diffuse = unpack_unorm4x8_to_float(v.diffuse).zyxw;   // 0xAARRGGBB
    o.specular = unpack_unorm4x8_to_float(v.specular).zyxw;
    o.uv = v.uv;
    o.point_size = point_size;
    return o;
}

// texture_alpha: 0 none, 1 the texture's own, 2 from `alpha_tex` (an upscaled texture: MetalFX
// gives colour only, its alpha comes from the game's texture; texture_upscale.rs), 3 a 3D font's:
// `alpha_tex` holds its distance fields (alpha: the shape, red: the fill; 128 + 32 per texel,
// positive inside), drawn as edges one screen pixel wide, the outline between them in its colour
// and opacity (text_edges.rs); 4 the same, its colour premultiplied by its opacity: for a blend
// that ignores the source's alpha (additive, the battle's status labels), where the game's font is
// black outside its letters. `fill` and `outline` are the font's (modes 3 and 4 only).
struct Shading { uint textured; uint blend; uint specular; uint texture_alpha; float4 fill; float4 outline; };

// A distance field's coverage: its zero level as an edge one screen pixel wide.
static float field_coverage(float v) {
    float d = (v * 255.0 - 128.0) / 32.0;                   // texels, positive inside
    float change = length(float2(dfdx(d), dfdy(d)));        // per screen pixel
    return change > 0.0 ? saturate(d / change + 0.5) : step(0.0, d);
}

struct Shaded { float4 color [[color(0)]]; float depth [[depth(any)]]; };

fragment Shaded fragment_3d(Out in [[stage_in]], texture2d<float> tex [[texture(0)]],
                            sampler smp [[sampler(0)]], constant Shading &s [[buffer(0)]],
                            texture2d<float> alpha_tex [[texture(1)]]) {
    float4 c = in.diffuse;
    if (s.textured != 0) {
        float4 t = tex.sample(smp, in.uv);
        if (s.texture_alpha == 2) t.a = alpha_tex.sample(smp, in.uv).a;
        if (s.texture_alpha >= 3) {
            float4 f = alpha_tex.sample(smp, in.uv);
            float inner = field_coverage(f.r);
            t = mix(s.outline, s.fill, inner) * float4(1.0, 1.0, 1.0, field_coverage(f.a));
            if (s.texture_alpha == 4) t.rgb *= t.a;
        }
        switch (s.blend) {                                  // D3DTEXTUREBLEND
            case 1: case 7: c = t; break;                   // decal, copy
            case 3: c = float4(mix(c.rgb, t.rgb, t.a), c.a); break; // decal alpha
            case 4: c = c * t; break;                       // modulate alpha
            case 8: c = float4(c.rgb + t.rgb, c.a); break;  // add
            default: c = float4(c.rgb * t.rgb, s.texture_alpha != 0 ? t.a : c.a); // modulate
        }
    }
    if (s.specular != 0) c.rgb += in.specular.rgb;
    Shaded o;
    o.color = saturate(c);
    // The game's Z-buffer has 16 bits, and the game writes the backgrounds' depths into it: a
    // triangle lying on the ground (the battle grid) passes the test only if its depth is
    // rounded to 16 bits as well, as the hardware did.
    o.depth = round(saturate(in.position.z) * 65535.0) / 65535.0;
    return o;
}

// --- Clearing rectangles (Clear2): x1, y1, x2, y2 in game pixels ---
struct Clear { float4 rect; float4 color; float z; };
struct Plain { float4 position [[position]]; };

vertex Plain vertex_clear(uint id [[vertex_id]], constant Clear &c [[buffer(0)]]) {
    const float2 corners[6] = { {0,0}, {1,0}, {0,1}, {1,0}, {1,1}, {0,1} };
    float2 p = mix(c.rect.xy, c.rect.zw, corners[id]);
    Plain o;
    o.position = float4(p.x / GAME_HALF_W - 1.0, 1.0 - p.y / 240.0, c.z, 1.0);
    return o;
}
fragment float4 fragment_clear(Plain in [[stage_in]], constant Clear &c [[buffer(0)]]) { return c.color; }

// --- Whole-picture passes: one triangle over everything ---
vertex Plain vertex_full(uint id [[vertex_id]]) {
    float2 uv = float2((id << 1) & 2, id & 2);
    Plain o;
    o.position = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}

// Where a twin pixel lies in the game's 640x480 picture: the twin's size, and the whole
// number each game pixel is first blown up by in sharp bilinear scaling (display.rs).
struct Fit { float2 size; float prescale; float smooth; };

float2 game_position(float2 twin_position, constant Fit &f) {
    return twin_position * float2(GAME_W, 480.0) / f.size;
}

uint2 game_pixel(float2 p) {
    return min(uint2(p), uint2(GAME_LAST, 479));
}

float4 game_color(const device uint *pixels, int2 p) {
    p = clamp(p, int2(0), int2(GAME_LAST, 479));
    return unpack_unorm4x8_to_float(pixels[p.y * GAME_COLS + p.x]).zyxw;
}

// The game's own drawing into the twin: one 32-bit value per game pixel, 0xAARRGGBB, alpha 0 =
// not drawn by the game (keep the twin's pixels). Scaled like the window's software picture:
// sharp bilinear (flat inside a game pixel, a narrow smooth band at its edges).
float4 filtered(const device uint *pixels, float2 texel, float prescale, float smooth);
fragment float4 fragment_paint(Plain in [[stage_in]], const device uint *pixels [[buffer(0)]],
                               constant Fit &f [[buffer(1)]]) {
    float2 texel = game_position(in.position.xy, f);
    uint2 n = game_pixel(texel);
    if ((pixels[n.y * GAME_COLS + n.x] >> 24) == 0) discard_fragment();
    return filtered(pixels, texel, f.prescale, f.smooth);
}

// The game's colour at `texel` (game pixels, centres at .5): sharp bilinear (flat inside a game
// pixel, a narrow smooth band at its edges, `prescale` twin pixels per game pixel), or with
// `smooth` Catmull-Rom bicubic.
float4 filtered(const device uint *pixels, float2 texel, float prescale, float smooth) {
    if (smooth != 0.0) {
        // --filter smooth: Catmull-Rom bicubic over the 4x4 game pixels around.
        float2 t = texel - 0.5;
        int2 i = int2(floor(t));
        float2 g = t - floor(t);
        float2 w[4] = { g * (-0.5 + g * (1.0 - 0.5 * g)), 1.0 + g * g * (-2.5 + 1.5 * g),
                        g * (0.5 + g * (2.0 - 1.5 * g)), g * g * (-0.5 + 0.5 * g) };
        float3 sum = 0.0;
        for (int y = 0; y < 4; y++)
            for (int x = 0; x < 4; x++)
                sum += game_color(pixels, i + int2(x - 1, y - 1)).rgb * w[x].x * w[y].y;
        return float4(saturate(sum), 1.0);
    }
    float2 d = fract(texel) - 0.5;
    float range = 0.5 - 0.5 / prescale;
    float2 t = floor(texel) + (d - clamp(d, -range, range)) * prescale + 0.5 - 0.5;
    int2 i = int2(floor(t));
    float2 w = t - floor(t);
    float4 top = mix(game_color(pixels, i), game_color(pixels, i + int2(1, 0)), w.x);
    float4 bottom = mix(game_color(pixels, i + int2(0, 1)), game_color(pixels, i + int2(1, 1)), w.x);
    return float4(mix(top, bottom, w.y).rgb, 1.0);
}

// --filter metalfx: the same, with each pixel taken from MetalFX's upscaled picture of the
// whole 640x480 picture (`upscaled`, the twin's size).
fragment float4 fragment_paint_upscaled(Plain in [[stage_in]], const device uint *pixels [[buffer(0)]],
                                        constant Fit &f [[buffer(1)]], texture2d<float> upscaled [[texture(0)]]) {
    uint2 n = game_pixel(game_position(in.position.xy, f));
    if ((pixels[n.y * GAME_COLS + n.x] >> 24) == 0) discard_fragment();
    return float4(upscaled.read(uint2(in.position.xy)).rgb, 1.0);
}

// The hardware zoom (ddraw.rs, Blt): the rectangle `rect` (x1, y1, x2, y2 in game pixels,
// fractions allowed) of a 640x480 picture stretched over the whole twin, with the same filters
// as the painting. The picture's pixels outside the rectangle repeat its edge (`stretch`).
struct Stretch { float2 size; float prescale; float smooth; float4 rect; };

float2 stretch_position(float2 twin_position, constant Stretch &s) {
    return s.rect.xy + twin_position / s.size * (s.rect.zw - s.rect.xy);
}

fragment float4 fragment_stretch(Plain in [[stage_in]], const device uint *pixels [[buffer(0)]],
                                 constant Stretch &s [[buffer(1)]]) {
    return filtered(pixels, stretch_position(in.position.xy, s), s.prescale, s.smooth);
}

// --filter metalfx: from MetalFX's upscaled picture of the whole 640x480 picture, bilinear.
fragment float4 fragment_stretch_upscaled(Plain in [[stage_in]], constant Stretch &s [[buffer(1)]],
                                          texture2d<float> upscaled [[texture(0)]]) {
    constexpr sampler linear(filter::linear, address::clamp_to_edge);
    return float4(upscaled.sample(linear, stretch_position(in.position.xy, s) / float2(GAME_W, 480.0)).rgb, 1.0);
}

// The game's depths into the depth twin: negative = not written by the game. Nearest.
struct Depth { float depth [[depth(any)]]; };
fragment Depth fragment_paint_depth(Plain in [[stage_in]], const device float *depths [[buffer(0)]],
                                    constant Fit &f [[buffer(1)]]) {
    uint2 p = game_pixel(game_position(in.position.xy, f));
    float z = depths[p.y * GAME_COLS + p.x];
    if (z < 0.0) discard_fragment();
    Depth o;
    o.depth = z;
    return o;
}

// The shadow maps' pass (shadow_map.rs, step 3): every pixel the 3D scene shows (scenery and
// characters) is taken back into camera space from its depth and darkened by how much of a small
// area around it in the shadow map lies nearer the light. A character's depth is its camera depth;
// the scenery's goes through the location's line (calibrated from the feet). The area grows from
// the feet to the tip of the nearest caster's shadow, as the soft edge does.
struct ShadowParams {
    float4 light[4];                       // camera space to the map: rows; z linear 0..1
    float frame_w; float frame_h; float k; uint perspective;
    float slope; float offset; float strength; float bias;
    uint feet; float factor; float max_radius; float map_size;
    uint debug; float inv_range; float lit_scale; float body;   // --shadow-debug; 1 / the map's depth range (camera units); facing buffer pixels per game pixel
    float4 light_at;                       // the light: a point (w 1) or toward it (w 0), camera space
};
float4 light_clip(constant ShadowParams &s, float3 p) {
    return float4(dot(s.light[0].xyz, p) + s.light[0].w, dot(s.light[1].xyz, p) + s.light[1].w,
                  dot(s.light[2].xyz, p) + s.light[2].w, dot(s.light[3].xyz, p) + s.light[3].w);
}
float2 map_uv(float4 c) { return float2(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5); }
fragment float4 fragment_shadow(Plain in [[stage_in]], DEPTH_TEXTURE depth [[texture(0)]],
                                depth2d<float> map [[texture(1)]], const device float *scenery [[buffer(0)]],
                                constant ShadowParams &s [[buffer(1)]], constant float4 *feet [[buffer(2)]],
                                constant Fit &f [[buffer(3)]], const device float *smooth [[buffer(4)]],
                                texture2d<float> facing [[texture(2)]], texture2d<ushort> owners [[texture(3)]],
                                texture2d<float> min_map [[texture(4)]]) {
    constexpr sampler nearest(coord::normalized, filter::nearest, address::clamp_to_edge);
    // Compares with the map and blends the 2 x 2 nearest texels' answers (hardware filtering):
    // 1 where the point is lit. Outside the map (and where no caster was drawn, depth 1) lit.
    constexpr sampler lit(coord::normalized, filter::linear, address::clamp_to_edge, compare_func::less_equal);
    float d = DEPTH_READ(uint2(in.position.xy), 0);
    if (d >= 1.0 || s.debug == 3) return float4(1.0);
    float2 g = game_position(in.position.xy, f);
    uint2 gp = game_pixel(g);
    // In front of the scenery's own depth: a character (its depth is the camera depth).
    float zs = scenery[gp.y * GAME_COLS + gp.x];
    bool character = d < zs - 0.0002;
    // The scenery's depth from the smoothed picture (no terraces), bilinear between game pixels;
    // where a neighbour lies across an edge (more than two steps away) the pixel's own.
    float scenery_z = d;
    if (!character) {
        float2 q = clamp(g - 0.5, float2(0.0), float2(GAME_LAST, 479));
        uint2 a = uint2(q);
        uint2 b = min(a + 1, uint2(GAME_LAST, 479));
        float2 t = q - float2(a);
        float z00 = smooth[a.y * GAME_COLS + a.x], z10 = smooth[a.y * GAME_COLS + b.x];
        float z01 = smooth[b.y * GAME_COLS + a.x], z11 = smooth[b.y * GAME_COLS + b.x];
        float own = smooth[gp.y * GAME_COLS + gp.x];
        float edge = 2.0 * 220.0 / 65535.0;
        if (abs(z00 - own) < edge && abs(z10 - own) < edge && abs(z01 - own) < edge && abs(z11 - own) < edge)
            scenery_z = mix(mix(z00, z10, t.x), mix(z01, z11, t.x), t.y);
        else
            scenery_z = own;
    }
    // A vertex's screen depth is 0.998 x its camera depth (shadow_map.rs, SCREEN_DEPTH).
    float camera_depth = character ? d / 0.998 : (scenery_z - s.offset) / s.slope;
    if (s.debug == 1) return character ? float4(1.0, 0.3, 0.3, 1.0) : float4(0.3, 1.0, 0.3, 1.0);
    // On the characters only a share of the strength (`--shadow-body`): lit from behind, nearly
    // all of a body the camera sees is turned from the light (full strength is too dark).
    float strength = character ? s.strength * s.body : s.strength;
    // A character's own lighting from the shadows' light (shadow_map.rs, vertex_facing): n · L of
    // its smooth normals, from the facing buffer where its surface there is this pixel's (within
    // 1% of the depth); a side turned from the light darkens like a shadow, by up to `strength`.
    float lit_by = 1.0;
    bool found = false;
    if (character) {
        uint2 fp = min(uint2(g * s.lit_scale), uint2(facing.get_width() - 1, facing.get_height() - 1));
        float2 fl = facing.read(fp).xy;
        found = fl.y > 0.0 && abs(fl.y - camera_depth) < 0.01 * camera_depth;
        if (found) lit_by = smoothstep(-0.1, 0.5, fl.x);
    }
    if (s.debug == 7) return !character ? float4(0.6, 0.6, 0.6, 1.0) : (found ? float4(float3(lit_by), 1.0) : float4(1.0, 0.2, 0.2, 1.0));
    float2 sc = g - 0.5;                   // Direct3D's pixel centres at whole coordinates
    float nx = 2.0 * sc.x / s.frame_w - 1.0, ny = 1.0 - 2.0 * sc.y / s.frame_h;
    float cz = -camera_depth;
    // Screen x, y also 0.998 x the camera's (shadow_map.rs, SCREEN_DEPTH).
    float3 p = s.perspective != 0 ? float3(nx * cz / (s.k * 0.998), ny * cz / (s.k * 0.998), cz) : float3(nx / 0.998, ny / 0.998, cz);
    // The surface's normal from how the rebuilt position changes between neighbouring pixels,
    // turned toward the camera; and the way to the light.
    float3 n = cross(dfdx(p), dfdy(p));
    n = length(n) > 0.0 ? normalize(n) : float3(0.0, 0.0, 1.0);
    if (dot(n, -p) < 0.0 && s.perspective != 0) n = -n;
    if (dot(n, float3(0.0, 0.0, 1.0)) < 0.0 && s.perspective == 0) n = -n;
    float3 to_light = normalize(s.light_at.w != 0.0 ? s.light_at.xyz - p : s.light_at.xyz);
    if (s.debug == 4) {
        // How well a character's own surface finds itself in the map (no offset, no bias): within
        // a texel's depth green, behind red, in front (the map deeper: geometry missing or moved)
        // blue; scenery grey.
        if (!character) return float4(0.6, 0.6, 0.6, 1.0);
        float4 c4 = light_clip(s, p);
        float2 uv4 = map_uv(c4);
        float m4 = map.sample(nearest, uv4);
        float2 e4 = map_uv(light_clip(s, p + float3(0.01, 0.0, 0.0))) - uv4;
        float tw = 0.01 / (max(length(e4), 1e-6) * s.map_size) * s.inv_range;
        float diff = (c4.z - m4) / tw;
        return abs(diff) < 1.0 ? float4(0.3, 1.0, 0.3, 1.0) : (diff > 0.0 ? float4(1.0, 0.3, 0.3, 1.0) : float4(0.3, 0.3, 1.0, 1.0));
    }
    // The map holds the casters' faces turned from the light (shadow_map.rs, away_from_light), so
    // a character's side turned from the light finds itself there, not its other side: it stays
    // the game's lighting's to darken, and what lies between it and the light still shades it.
    if (s.debug == 6 && character && dot(n, to_light) < 0.1) return float4(1.0, 1.0, 0.3, 1.0);
    // Normal offset: the point moved by 1.5 map texels along its normal toward the light's side
    // before the lookup (on a side turned from the light into the body, in front of its own
    // face in the map), so a surface doesn't shade itself.
    float4 c0 = light_clip(s, p);
    float2 e1 = map_uv(light_clip(s, p + float3(0.01, 0.0, 0.0))) - map_uv(c0);
    float2 e2 = map_uv(light_clip(s, p + float3(0.0, 0.01, 0.0))) - map_uv(c0);
    float texel_world = 0.01 / (max(max(length(e1), length(e2)), 1e-6) * s.map_size);
    // Measured in the map: the walk's camera space is squashed in depth (height becomes a small
    // depth difference), so a step of texel_world along a normal facing the camera can cross many
    // texels; the step is cut to what moves the lookup 1.5 texels.
    float3 toward = dot(n, to_light) < 0.0 ? -n : n;
    float2 per = map_uv(light_clip(s, p + toward * texel_world)) - map_uv(c0);
    float moved = length(per) * s.map_size;
    // Only on characters: the map holds only the casters, never the scenery, so the ground can't
    // shade itself, and lifting it toward the light opens a gap between the feet and their
    // shadow (with the bias below).
    if (character) p += toward * 1.5 * texel_world / max(moved, 1.0);
    float4 c = light_clip(s, p);
    if (c.w <= 0.0) return float4(float3(1.0 - strength * (1.0 - lit_by)), 1.0);
    float2 uv = map_uv(c);
    if (any(uv < 0.0) || any(uv > 1.0)) return s.debug == 2 ? float4(0.3, 0.3, 1.0, 1.0) : float4(float3(1.0 - strength * (1.0 - lit_by)), 1.0);
    if (s.debug == 5) {
        // How far in front of the point (toward the light) the surface that shades it is: lit
        // green; shaded yellow when it is close (its own neighbouring faces), red when far.
        float m = map.sample(nearest, uv);
        if (m >= 1.0 || c.z - s.bias <= m) return float4(0.3, 1.0, 0.3, 1.0);
        float t = clamp((c.z - m) / s.inv_range / 0.02, 0.0, 1.0);
        return float4(1.0, 1.0 - t, 0.2, 1.0);
    }
    if (s.debug == 2 || s.debug == 6) {
        float m = map.sample(nearest, uv);
        return m >= 1.0 ? float4(0.3, 0.3, 1.0, 1.0) : (c.z - s.bias > m ? float4(1.0, 0.3, 0.3, 1.0) : float4(0.3, 1.0, 0.3, 1.0));
    }
    // Early out: where no map texel within the taps' reach is nearer to the light than this point
    // (less the smallest bias it can have), every tap answers lit and `shadowed` is 0. The
    // closed map's minimum depths in a pyramid (`Gpu::close`: level l holds the minimum of
    // 2^(l+1) texels square) are read over the texels the taps can touch, at most 2 x 2 blocks
    // of one level. The same colour as the loop below returns with `shadowed` 0.
    if (s.debug == 0) {
        float r_cam_max = character ? 0.0 : s.max_radius * 2.0 / s.frame_w * (s.perspective != 0 ? camera_depth / abs(s.k) : 1.0);
        float4 c1 = light_clip(s, p + float3(r_cam_max, 0.0, 0.0));
        float4 c2 = light_clip(s, p + float3(0.0, r_cam_max, 0.0));
        if (c1.w > 0.0 && c2.w > 0.0) {
            float reach = max(max(length(map_uv(c1) - uv), length(map_uv(c2) - uv)), 1.5 / s.map_size);
            float bias_min = character ? s.bias : 1e-5;
            float ref = min(c.z - bias_min, 1.0);
            int last = int(s.map_size) - 1;
            int2 lo = clamp(int2(floor((uv - reach) * s.map_size - 0.5)) - 1, int2(0), int2(last));
            int2 hi = clamp(int2(floor((uv + reach) * s.map_size - 0.5)) + 2, int2(0), int2(last));
            int span = max(hi.x - lo.x + 1, hi.y - lo.y + 1);
            int level = clamp(int(ceil(log2(float(span)))) - 1, 0, 10);
            int2 i0 = lo >> (level + 1), i1 = hi >> (level + 1);
            float m = 1.0;
            for (int y = i0.y; y <= i1.y; y++)
                for (int x = i0.x; x <= i1.x; x++)
                    m = min(m, min_map.read(uint2(x, y), uint(level)).r);
            if (m >= ref) return float4(float3(1.0 - strength * (1.0 - min(1.0, lit_by))), 1.0);
        }
    }
    // The soft edge: from the distance d to the feet of the caster whose shadow this is (screen
    // pixels, at most the shadow's length L), at most max_radius, turned into the map's units
    // at this point. Whose shadow: the casters the map holds at points around this one on
    // screen (5 x 5 over the widest blur; each through the light on its own, as in the walk the
    // light sees the ground nearly edge-on), the one with the nearest feet; none found, the
    // nearest feet of all. (Always the nearest feet: where one caster's shadow reaches nearer
    // another's feet its blur drops at once, a line across it.)
    float best = 1e30, length_ = 1.0;
    bool owned = false;
    if (!character && s.feet > 0) {
        float step = 0.5 * s.max_radius * 2.0 / s.frame_w * (s.perspective != 0 ? camera_depth / abs(s.k) : 1.0);
        for (int j = -2; j <= 2; j++)
            for (int i = -2; i <= 2; i++) {
                float2 tu = map_uv(light_clip(s, p + float3(float(i) * step, float(j) * step, 0.0)));
                if (any(tu < 0.0) || any(tu >= 1.0)) continue;
                uint o = owners.read(uint2(tu * s.map_size)).r;
                if (o == 0 || o > s.feet) continue;
                float2 to = feet[o - 1].xy - sc;
                float dd = dot(to, to);
                if (dd < best) { best = dd; length_ = feet[o - 1].z; owned = true; }
            }
    }
    if (!owned)
        for (uint i = 0; i < s.feet; i++) {
            float2 to = feet[i].xy - sc;
            float dd = dot(to, to);
            if (dd < best) { best = dd; length_ = feet[i].z; }
        }
    float dist = min(sqrt(best), length_);
    // Whose shadow: green where the map named a caster, red where the nearest feet were taken.
    if (s.debug == 10) return character ? float4(0.5, 0.5, 0.5, 1.0) : (owned ? float4(0.3, 1.0, 0.3, 1.0) : float4(1.0, 0.3, 0.3, 1.0));
    // Only on the scenery: a character's pixel is far from its feet on screen because it stands
    // higher, not because a long shadow reaches it, and what shades it (an arm, its own side)
    // is right beside it. Characters get the sharp test (one texel).
    // Growing with the distance to the power 1.5 (the cube leaves the lower half sharp, then
    // the blur starts; linear blurs too much too soon; the square is close but should be more
    // linear; a pixel of blur at the feet is worse than sharp feet; a blur from the blockers'
    // distance (physical) is too weak at the tip): `factor` x L at the tip,
    // 0.35 of it halfway, 0 at the feet.
    float t = dist / max(length_, 1.0);
    float r = s.feet > 0 && !character ? min(s.factor * length_ * t * sqrt(t), s.max_radius) : 0.0;
    // The soft edge's radius: black 0, white max_radius (characters grey).
    if (s.debug == 8) return character ? float4(0.5, 0.5, 0.5, 1.0) : float4(float3(r / s.max_radius), 1.0);
    float r_camera = r * 2.0 / s.frame_w * (s.perspective != 0 ? camera_depth / abs(s.k) : 1.0);
    float2 u1 = map_uv(light_clip(s, p + float3(r_camera, 0.0, 0.0))) - uv;
    float2 u2 = map_uv(light_clip(s, p + float3(0.0, r_camera, 0.0))) - uv;
    // At least 1.5 texels, so the map's texels never show as steps (near the feet the soft
    // edge is nearly 0).
    float radius = max(max(length(u1), length(u2)), 1.5 / s.map_size);
    // The wider the area, the more of a curved surface's own nearer parts it holds: the bias
    // grows with it (1.5 x its radius in depth), or bodies shade themselves all over; and with
    // the map's texel (2 texels' worth), against speckles where texels are large.
    float bias = s.bias + (1.5 * r_camera + 2.0 * texel_world) * s.inv_range;
    // The scenery: nearly none (as with the normal offset above). The bias hid what lies within
    // it of the ground, the lower legs and boots: in the walk, whose light is nearly level in
    // camera space, the shadow began a few pixels from the feet.
    if (!character) bias = 1e-5;
    float shadowed = 0.0;
    for (int j = -2; j <= 2; j++)
        for (int i = -2; i <= 2; i++)
            shadowed += 1.0 - map.sample_compare(lit, uv + float2(i, j) * 0.5 * radius, min(c.z - bias, 1.0));
    return float4(float3(1.0 - strength * (1.0 - min(1.0 - shadowed / 25.0, lit_by))), 1.0);
}

// The twins shrunk to 640x480 for guest memory: the average colour of the twin pixels each game
// pixel covers, the depth at its middle, and whether those depths differ (a "mixed" pixel: see
// `paint_depths`).
struct Shrunk { float4 color [[color(0)]]; float2 depth [[color(1)]]; };
fragment Shrunk fragment_shrink(Plain in [[stage_in]], texture2d<float> color [[texture(0)]],
                                DEPTH_TEXTURE depth [[texture(1)]], constant Fit &f [[buffer(0)]]) {
    float2 game = floor(in.position.xy);
    float2 per = f.size / float2(GAME_W, 480.0);
    // The twin pixels whose centres lie in this game pixel, as the painting passes take them
    // (`game_pixel(game_position(...))`). From the left edge instead (floor(g x per)), at a scale
    // that isn't whole a column or row on some boundaries counted here for one game pixel but
    // was painted from the one before: a character's depth left there was marked "mixed" on a
    // pixel whose painting never reached it, and stayed until the whole twin was painted again
    // (a camera move): lit specks in the shadows (seen at 4.72 x).
    uint2 from = uint2(max(ceil(game * per - 0.5), 0.0));
    uint2 to = max(uint2(ceil((game + 1.0) * per - 0.5)), from + 1);
    to = min(to, uint2(f.size));
    float4 sum = 0.0;
    float low = 1.0, high = 0.0;
    for (uint y = from.y; y < to.y; y++)
        for (uint x = from.x; x < to.x; x++) {
            sum += color.read(uint2(x, y));
            for (uint s = 0; s < SAMPLES; s++) {
                float z = DEPTH_READ(uint2(x, y), s);
                low = min(low, z);
                high = max(high, z);
            }
        }
    Shrunk o;
    o.color = sum / float((to.x - from.x) * (to.y - from.y));
    uint2 middle = min(uint2((game + 0.5) * per), uint2(f.size) - 1);
    o.depth = float2(DEPTH_READ(middle, 0), high - low);
    return o;
}

// The same without the depths: a Lock that only needs the colours (the Z-buffer's depths are
// read back, or painted afresh, at the Z-buffer's own Lock).
fragment float4 fragment_shrink_color(Plain in [[stage_in]], texture2d<float> color [[texture(0)]],
                                      constant Fit &f [[buffer(0)]]) {
    float2 game = floor(in.position.xy);
    float2 per = f.size / float2(GAME_W, 480.0);
    uint2 from = uint2(max(ceil(game * per - 0.5), 0.0));
    uint2 to = max(uint2(ceil((game + 1.0) * per - 0.5)), from + 1);
    to = min(to, uint2(f.size));
    float4 sum = 0.0;
    for (uint y = from.y; y < to.y; y++)
        for (uint x = from.x; x < to.x; x++)
            sum += color.read(uint2(x, y));
    return sum / float((to.x - from.x) * (to.y - from.y));
}

// The game's interface over the GPU's picture (the Lock after the 3D, `Renderer::lock`): the
// pixels the game wrote are blended over the twin, premultiplied (alpha 0xff: the game's
// colour; less, with black: the carried item's shadow darkening the twin, `shadow_alpha`), with
// the same filters as `filtered` but the taps that the game did not write counting as
// transparent: the twin's own pixels, not guest memory's, show through at the edges.
float4 overlay_tap(const device uint *pixels, int2 p) {
    p = clamp(p, int2(0), int2(GAME_LAST, 479));
    return unpack_unorm4x8_to_float(pixels[p.y * GAME_COLS + p.x]).zyxw;
}
fragment float4 fragment_paint_overlay(Plain in [[stage_in]], const device uint *pixels [[buffer(0)]],
                                       constant Fit &f [[buffer(1)]]) {
    float2 texel = game_position(in.position.xy, f);
    uint2 n = game_pixel(texel);
    if ((pixels[n.y * GAME_COLS + n.x] >> 24) == 0) discard_fragment();
    if (f.smooth != 0.0) {
        float2 t = texel - 0.5;
        int2 i = int2(floor(t));
        float2 g = t - floor(t);
        float2 w[4] = { g * (-0.5 + g * (1.0 - 0.5 * g)), 1.0 + g * g * (-2.5 + 1.5 * g),
                        g * (0.5 + g * (2.0 - 1.5 * g)), g * g * (-0.5 + 0.5 * g) };
        float4 sum = 0.0;
        for (int y = 0; y < 4; y++)
            for (int x = 0; x < 4; x++)
                sum += overlay_tap(pixels, i + int2(x - 1, y - 1)) * w[x].x * w[y].y;
        return saturate(sum);
    }
    float2 d = fract(texel) - 0.5;
    float range = 0.5 - 0.5 / f.prescale;
    float2 t = floor(texel) + (d - clamp(d, -range, range)) * f.prescale;
    int2 i = int2(floor(t));
    float2 w = t - floor(t);
    float4 top = mix(overlay_tap(pixels, i), overlay_tap(pixels, i + int2(1, 0)), w.x);
    float4 bottom = mix(overlay_tap(pixels, i + int2(0, 1)), overlay_tap(pixels, i + int2(1, 1)), w.x);
    return mix(top, bottom, w.y);
}
"#;

/// How the game's own 640×480 picture is scaled into the twins (`--filter`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    /// Sharp bilinear (flat game pixels, a narrow smooth band at their edges); also where
    /// MetalFX can't.
    Sharp,
    /// Catmull-Rom bicubic.
    Smooth,
    /// Apple's MetalFX spatial upscaler (edge-adaptive, sharpening): the default.
    MetalFx,
}

/// MetalFX's spatial scaler for one input and output size (an Objective-C object: MetalFX has
/// no Rust binding in our crates, so it is called through the Objective-C runtime). Also used by
/// the window for the videos (display.rs).
pub(crate) struct Upscaler {
    scaler: Retained<objc2::runtime::AnyObject>,
    /// The input picture's size.
    pub(crate) input: (u32, u32),
    pub(crate) size: (u32, u32),
    pub(crate) input_usage: MTLTextureUsage,
    pub(crate) output_usage: MTLTextureUsage,
}

impl Upscaler {
    /// A spatial scaler from `input` BGRA 8 to `size`, or why not.
    pub(crate) fn new(device: &ProtocolObject<dyn MTLDevice>, input: (u32, u32), size: (u32, u32)) -> Result<Upscaler, String> {
        use objc2::{class, msg_send, msg_send_id};
        // SAFETY: MTLFXSpatialScalerDescriptor's documented properties (MetalFX headers,
        // macOS 13); MTLPixelFormat and NSUInteger values; a perceptual colour mode (0).
        unsafe {
            let supported: bool = msg_send![class!(MTLFXSpatialScalerDescriptor), supportsDevice: device];
            if !supported {
                return Err("this GPU has no MetalFX spatial scaler".into());
            }
            let d: Retained<objc2::runtime::AnyObject> = msg_send_id![class!(MTLFXSpatialScalerDescriptor), new];
            let _: () = msg_send![&d, setColorTextureFormat: MTLPixelFormat::BGRA8Unorm];
            let _: () = msg_send![&d, setOutputTextureFormat: MTLPixelFormat::BGRA8Unorm];
            let _: () = msg_send![&d, setInputWidth: input.0 as usize];
            let _: () = msg_send![&d, setInputHeight: input.1 as usize];
            let _: () = msg_send![&d, setOutputWidth: size.0 as usize];
            let _: () = msg_send![&d, setOutputHeight: size.1 as usize];
            let _: () = msg_send![&d, setColorProcessingMode: 0isize];
            let scaler: Option<Retained<objc2::runtime::AnyObject>> = msg_send_id![&d, newSpatialScalerWithDevice: device];
            let scaler = scaler.ok_or_else(|| format!("MetalFX made no spatial scaler {}x{} -> {}x{}", input.0, input.1, size.0, size.1))?;
            let input_usage: MTLTextureUsage = msg_send![&scaler, colorTextureUsage];
            let output_usage: MTLTextureUsage = msg_send![&scaler, outputTextureUsage];
            Ok(Upscaler { scaler, input, size, input_usage, output_usage })
        }
    }

    /// Commits a command buffer that upscales `input` (the scaler's input size) into `output`
    /// (its output size).
    fn encode(&self, queue: &ProtocolObject<dyn MTLCommandQueue>, input: &Texture, output: &Texture) -> CommandBuffer {
        let commands = queue.commandBuffer().expect("Direct3D on Metal: no command buffer");
        self.encode_into(&commands, input, output);
        commands.commit();
        commands
    }

    /// Records the upscale of `input` into `output` in `commands` (not committed).
    pub(crate) fn encode_into(&self, commands: &ProtocolObject<dyn MTLCommandBuffer>, input: &ProtocolObject<dyn MTLTexture>, output: &ProtocolObject<dyn MTLTexture>) {
        use objc2::msg_send;
        // SAFETY: the scaler's documented properties and its encode method; textures of the sizes,
        // format and usages it asked for.
        unsafe {
            let _: () = msg_send![&self.scaler, setColorTexture: input];
            let _: () = msg_send![&self.scaler, setOutputTexture: output];
            let _: () = msg_send![&self.scaler, setInputContentWidth: self.input.0 as usize];
            let _: () = msg_send![&self.scaler, setInputContentHeight: self.input.1 as usize];
            let _: () = msg_send![&self.scaler, encodeToCommandBuffer: commands];
        }
    }
}

/// Blending, depth and sampling choices that need their own Metal state objects.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct BlendKey {
    enabled: bool,
    source: u32,
    destination: u32,
}

pub struct Renderer {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    library: Retained<ProtocolObject<dyn MTLLibrary>>,
    /// The twins' size in pixels.
    size: (u32, u32),
    /// `--metal-scale`: a fixed size, 640×480 times it (fractions allowed: 3.2 is 2048×1536).
    fixed_scale: Option<f32>,
    /// Samples per pixel (multisampling, `--msaa`); 1 = off.
    samples: usize,
    /// What `new` was asked for (`--affine-textures`, `--msaa`, `--filter`), and whether the
    /// renderer was made for Low Power Mode (no multisampling, sharp filter: `low_power`).
    asked: (bool, u32, Filter),
    low_power: bool,
    /// How the game's own pixels are scaled into the twins (`--filter`).
    filter: Filter,
    /// --filter metalfx: the scaler for the twins' size (made when first needed).
    upscaler: Option<Upscaler>,
    paint_upscaled: Pipeline,
    paint_overlay: Pipeline,
    targets: Vec<Target>,
    depth: Texture,
    /// The depth twin has been filled from guest memory (or cleared) at least once.
    depth_ready: bool,
    /// The GPU drew depths since guest memory last got them.
    depth_newer: bool,
    /// Per game pixel: the depth twin's block holds different depths (seen at the last
    /// shrink, until painted over).
    depth_mixed: Vec<bool>,
    /// The Z-buffer's `Lock` skipped its shrink: the next `Unlock` of it paints every depth.
    depth_repaint: bool,
    /// While the game measures its Z-buffer (`measure_zbuffer_depths`): a 640×480 Z-buffer
    /// rasterized on the CPU with Direct3D 6's own rules, which the Z-buffer's `Lock` returns
    /// (`exact_depth_triangle`).
    exact_depth: Option<Vec<u16>>,
    /// Uploaded textures, by surface (`TextureCopies`); stale when the game unlocks the surface
    /// (rewritten), dropped when it releases it.
    textures: HashMap<u32, TextureCopies>,
    /// 16-bit texel to BGRA 8, all 65536 values, by channel masks (`convert_texel`).
    texel_tables: HashMap<[u32; 4], Vec<u32>>,
    pipelines: HashMap<BlendKey, Pipeline>,
    depth_states: HashMap<(u32, bool), Retained<ProtocolObject<dyn MTLDepthStencilState>>>,
    samplers: HashMap<(u32, u32, u32, u32), Retained<ProtocolObject<dyn MTLSamplerState>>>,
    /// `--texture-scale` above 1: textures upscaled by MetalFX (texture_upscale.rs).
    texture_upscaler: Option<crate::texture_upscale::TextureUpscaler>,
    /// Our facing arrow's texture with its mipmaps (arrow_texture.rs), made at its first draw.
    arrow: Option<Texture>,
    /// The 3D fonts' fields by their texels' hash (`font_key`): started ahead by `precache_font`
    /// (text_edges.rs: when a font is made and at each loading screen), else at the font's first
    /// character; kept for the run, so a font texture made again finds them ready.
    fonts: HashMap<u64, FontMaking>,
    /// `--dump-textures` (a study, texture_study.rs).
    texture_dump: Option<crate::texture_study::TextureDump>,
    clear_pipelines: [Pipeline; 3],
    paint: Pipeline,
    paint_depth: Pipeline,
    shrink: Pipeline,
    shrink_color: Pipeline,
    /// The hardware zoom's stretch (`stretch`), and the same from MetalFX's picture.
    stretch: Pipeline,
    /// The shadow maps' pass (`shadow_pass`): multiplies the twin by the light.
    shadow: Pipeline,
    stretch_upscaled: Pipeline,
    pass: Option<Pass>,
    /// Guest memory as it was at Lock, by surface.
    locked: HashMap<u32, Vec<u16>>,
    /// The surfaces locked write-only (`lock`) until their Unlock: the game's writes are painted
    /// over the twin as an overlay (`paint_pixels`), not over a shrunk copy of it.
    overlay_locked: std::collections::HashSet<u32>,
    /// With a render scale (the twins smaller than the window's picture): the pixels the game
    /// wrote in the frame's interface pass (0xAARRGGBB, alpha 0xff where written), which the window
    /// draws as a layer at its own resolution over the upscaled picture (display.rs). The twin
    /// holds them too (upscaled with the rest), so a draw after them, a Lock or a fade stays
    /// right without the layer.
    interface_layer: Vec<u32>,
    /// `interface_layer` holds this frame's interface and no draw has come after it.
    interface_on: bool,
    /// `--save-screens`: the layer of the frame just flipped (`save_twin`).
    saved_interface: Option<Vec<u32>>,
    /// The next colour Lock is the location's interface pass (empty_locks.rs).
    interface_next: bool,
    /// The rectangles sprite_shadow_draw darkened in the interface Lock being painted
    /// (`SHADOWS`, taken at its Unlock).
    shadows: Vec<[usize; 4]>,
    /// The next colour Lock is the location's background pass before the 3D (empty_locks.rs).
    background_next: bool,
    /// `paint_pixels`' work buffers, and the opaque copy of its values that MetalFX reads
    /// (`upscaled`).
    paint_scratch: PaintScratch,
    opaque_scratch: Vec<u32>,
    /// `--study-lock-fill`: the surfaces locked with the study's fill, until their Unlock.
    studied: std::collections::HashSet<u32>,
    /// The pictures handed to the window, copies of the front twin, each with the frame it last
    /// held: reused once the window's queue is done with that frame (display.rs, `Metal`).
    shown: Vec<(Texture, u64)>,
    /// The frames handed to the window so far, and the copies made for them (`--log-bridge`).
    frames: u64,
    shown_made: u64,
    shrunk_color: Texture,
    shrunk_depth: Texture,
    /// White 1×1, for drawing without a texture.
    white: Texture,
    /// `--log-bridge`: a study, a line per Lock, Unlock, draw and Flip of the twins.
    log: bool,
    /// `--paint-all`: no skipping of pixels the twin already shows (`Target::painted`).
    paint_all: bool,
    /// The game pixels a full pass may touch (x1, y1, x2, y2; the right and bottom excluded):
    /// the paint's painted pixels, so the GPU runs the shader only there (`full_pass_with`).
    scissor: std::cell::Cell<Option<[usize; 4]>>,
    /// `--log-bridge`: the committed command buffers not yet counted, the last Flip, and the
    /// time waited for the GPU since (`timing`).
    timing: (Vec<(&'static str, CommandBuffer)>, Option<std::time::Instant>, std::time::Duration),
    /// The full passes' 640×480 value buffers (`full_pass_with`), for reuse.
    value_buffers: std::cell::RefCell<Reuse<Buffer>>,
    /// MetalFX's input (640×480) and output (the twins' size) textures (`upscaled`), for reuse.
    upscale_textures: Reuse<(Texture, Texture)>,
    upscale_cache: Option<UpscaleCache>,
    /// The depths of the last all-depths paint and their values buffer (`paint_depths`).
    depth_cache: Option<(Vec<u16>, Buffer)>,
    /// The Z-buffer read for the shadow pass (`scenery_values`), kept between frames.
    scenery_scratch: Vec<u16>,
    vertex_arena: std::cell::RefCell<Arena>,
}

fn function(library: &ProtocolObject<dyn MTLLibrary>, name: &str) -> Result<Retained<ProtocolObject<dyn MTLFunction>>, String> {
    library.newFunctionWithName(&NSString::from_str(name)).ok_or_else(|| format!("no {name} in the shader"))
}

impl Renderer {
    /// Sets up the GPU side. `affine`: the original's straight (not perspective-correct)
    /// interpolation; `fixed_scale`: a fixed resolution (1-8); `samples`: multisampling (1 = off;
    /// the largest the GPU supports up to it).
    pub fn new(affine: bool, fixed_scale: Option<f32>, samples: u32, filter: Filter) -> Result<Renderer, String> {
        let samples_asked = samples;
        let metal = crate::display::metal()?;
        let (device, queue) = (metal.device.clone(), metal.queue.clone());
        let samples = [8, 4, 2, 1].into_iter().find(|&n| n <= samples.max(1) as usize && device.supportsTextureSampleCount(n)).unwrap_or(1);
        let (depth_texture_type, depth_read) = if samples > 1 { ("depth2d_ms<float>", "depth.read(p, s)") } else { ("depth2d<float>", "depth.read(p)") };
        let source = SHADER
            .replace("INTERPOLATION", if affine { "[[center_no_perspective]]" } else { "" })
            .replace("DEPTH_TEXTURE", depth_texture_type)
            .replace("SAMPLES", &samples.to_string());
        // The surfaces' width (widescreen.rs): GAME_W game pixels across.
        let w = cols();
        let source = format!("#define DEPTH_READ(p, s) {depth_read}\n#define GAME_W {w}.0\n#define GAME_HALF_W {}.0\n#define GAME_LAST {}\n#define GAME_COLS {w}\n{source}", w / 2, w - 1);
        let library = device
            .newLibraryWithSource_options_error(&NSString::from_str(&source), None)
            .map_err(|e| format!("the Direct3D shader doesn't compile: {e}"))?;
        let size = wanted_size(fixed_scale);
        let depth = depth_texture(&device, size, samples)?;
        let pipeline = |vertex: &str, fragment: &str, colors: &[MTLPixelFormat], depth: bool, mask: MTLColorWriteMask| -> Result<Pipeline, String> {
            let d = MTLRenderPipelineDescriptor::new();
            if depth {
                d.setRasterSampleCount(samples); // the passes into the twins
            }
            d.setVertexFunction(Some(&*function(&library, vertex)?));
            d.setFragmentFunction(Some(&*function(&library, fragment)?));
            for (i, f) in colors.iter().enumerate() {
                // SAFETY: indexes below 8 exist.
                let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(i) };
                a.setPixelFormat(*f);
                a.setWriteMask(mask);
            }
            if depth {
                d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            }
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
        };
        let bgra = [MTLPixelFormat::BGRA8Unorm];
        let clear_pipelines = [
            pipeline("vertex_clear", "fragment_clear", &bgra, true, MTLColorWriteMask::All),
            pipeline("vertex_clear", "fragment_clear", &bgra, true, MTLColorWriteMask::None),
            pipeline("vertex_clear", "fragment_clear", &bgra, true, MTLColorWriteMask::All),
        ];
        let paint = pipeline("vertex_full", "fragment_paint", &bgra, true, MTLColorWriteMask::All)?;
        let paint_upscaled = pipeline("vertex_full", "fragment_paint_upscaled", &bgra, true, MTLColorWriteMask::All)?;
        let paint_overlay = {
            let d = MTLRenderPipelineDescriptor::new();
            d.setRasterSampleCount(samples);
            d.setVertexFunction(Some(&*function(&library, "vertex_full")?));
            d.setFragmentFunction(Some(&*function(&library, "fragment_paint_overlay")?));
            // SAFETY: attachment 0 exists.
            let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(0) };
            a.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            // Premultiplied: the shader's colour plus what shows through its alpha.
            a.setBlendingEnabled(true);
            a.setSourceRGBBlendFactor(MTLBlendFactor::One);
            a.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            a.setSourceAlphaBlendFactor(MTLBlendFactor::One);
            a.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline fragment_paint_overlay: {e}"))?
        };

        let paint_depth = pipeline("vertex_full", "fragment_paint_depth", &bgra, true, MTLColorWriteMask::None)?;
        let shrink = pipeline("vertex_full", "fragment_shrink", &[MTLPixelFormat::BGRA8Unorm, MTLPixelFormat::RG32Float], false, MTLColorWriteMask::All)?;
        let shrink_color = pipeline("vertex_full", "fragment_shrink_color", &[MTLPixelFormat::BGRA8Unorm], false, MTLColorWriteMask::All)?;
        let stretch = pipeline("vertex_full", "fragment_stretch", &bgra, true, MTLColorWriteMask::All)?;
        let stretch_upscaled = pipeline("vertex_full", "fragment_stretch_upscaled", &bgra, true, MTLColorWriteMask::All)?;
        let shadow = {
            let d = MTLRenderPipelineDescriptor::new();
            d.setRasterSampleCount(samples);
            d.setVertexFunction(Some(&*function(&library, "vertex_full")?));
            d.setFragmentFunction(Some(&*function(&library, "fragment_shadow")?));
            // SAFETY: attachment 0 exists.
            let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(0) };
            a.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            // The twin times the shader's light: source · destination.
            a.setBlendingEnabled(true);
            a.setSourceRGBBlendFactor(MTLBlendFactor::DestinationColor);
            a.setDestinationRGBBlendFactor(MTLBlendFactor::Zero);
            a.setSourceAlphaBlendFactor(MTLBlendFactor::Zero);
            a.setDestinationAlphaBlendFactor(MTLBlendFactor::One);
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline fragment_shadow: {e}"))?
        };
        let [a, b, c] = clear_pipelines;
        let clear_pipelines = [a?, b?, c?];
        let shrunk_color = texture(&device, MTLPixelFormat::BGRA8Unorm, cols(), H, MTLTextureUsage::RenderTarget, MTLStorageMode::Shared)?;
        let shrunk_depth = texture(&device, MTLPixelFormat::RG32Float, cols(), H, MTLTextureUsage::RenderTarget, MTLStorageMode::Shared)?;
        let white = texture(&device, MTLPixelFormat::BGRA8Unorm, 1, 1, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared)?;
        replace(&white, 1, 1, &[0xffff_ffffu32]);
        eprintln!("gorky17: Direct3D on Metal: {}x{}, {} textures, {}{}", size.0, size.1, if affine { "affine" } else { "perspective-correct" }, if samples > 1 { format!("{samples}x multisampling") } else { "no multisampling".into() }, match filter { Filter::Sharp => "", Filter::Smooth => ", smooth filter", Filter::MetalFx => ", MetalFX upscaling" });
        Ok(Renderer {
            device,
            queue,
            library,
            size,
            fixed_scale,
            samples,
            asked: (affine, samples_asked, filter),
            low_power: false,
            filter,
            upscaler: None,
            paint_upscaled,
            paint_overlay,
            targets: Vec::new(),
            depth,
            depth_ready: false,
            depth_newer: false,
            depth_mixed: vec![false; cols() * H],
            depth_repaint: false,
            exact_depth: None,
            textures: HashMap::new(),
            texel_tables: HashMap::new(),
            pipelines: HashMap::new(),
            depth_states: HashMap::new(),
            samplers: HashMap::new(),
            texture_dump: crate::state().dump_textures.clone().map(crate::texture_study::TextureDump::new),
            texture_upscaler: Some(crate::state().texture_scale).filter(|&s| s > 1).map(crate::texture_upscale::TextureUpscaler::new),
            arrow: None,
            fonts: HashMap::new(),
            clear_pipelines,
            paint,
            paint_depth,
            shrink,
            shrink_color,
            stretch,
            stretch_upscaled,
            shadow,
            pass: None,
            locked: HashMap::new(),
            overlay_locked: std::collections::HashSet::new(),
            interface_layer: Vec::new(),
            interface_on: false,
            saved_interface: None,
            interface_next: false,
            shadows: Vec::new(),
            background_next: false,
            paint_scratch: PaintScratch::default(),
            opaque_scratch: Vec::new(),
            studied: std::collections::HashSet::new(),
            shown: Vec::new(),
            frames: 0,
            shown_made: 0,
            shrunk_color,
            shrunk_depth,
            white,
            log: crate::state().log_bridge,
            paint_all: crate::state().paint_all,
            scissor: std::cell::Cell::new(None),
            timing: (Vec::new(), None, std::time::Duration::ZERO),
            value_buffers: std::cell::RefCell::new(Reuse::new()),
            upscale_textures: Reuse::new(),
            upscale_cache: None,
            depth_cache: None,
            scenery_scratch: Vec::new(),
            vertex_arena: std::cell::RefCell::new(Arena { current: None, pool: Reuse::new() }),
        })
    }

    /// Where twin pixels lie in the game's picture, and the filter (the shaders' `Fit`).
    fn fit(&self) -> [f32; 4] {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        [w, h, (w / cols() as f32).min(h / H as f32).floor().max(1.0), (self.filter == Filter::Smooth) as u32 as f32]
    }

    fn target_index(&self, surface: u32) -> Option<usize> {
        self.targets.iter().position(|t| t.surface == surface)
    }

    /// The render pass into `target`'s twin (and the depth twin), opened if needed. A new twin
    /// is filled from guest memory first, the depth twin too the first time.
    fn encoder(&mut self, target: Mem, depth: Option<Mem>) -> Encoder {
        if let Some(p) = &self.pass {
            if p.surface == target.surface {
                return p.encoder.clone();
            }
            self.end_pass();
        }
        let new = self.target_index(target.surface).is_none();
        if new {
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            let color = texture(&self.device, MTLPixelFormat::BGRA8Unorm, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private)
                .expect("Direct3D on Metal: no texture for a render target");
            let samples = (self.samples > 1).then(|| {
                multisampled(&self.device, MTLPixelFormat::BGRA8Unorm, (w as u32, h as u32), self.samples).expect("Direct3D on Metal: no multisampled texture")
            });
            self.targets.push(Target { surface: target.surface, color, samples, newer: false, lagging: false, marked: vec![false; cols() * H], painted: vec![0; cols() * H], drawn: vec![true; cols() * H], interface: false });
        }
        let index = self.target_index(target.surface).expect("target");
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachment 0 exists; the textures are live.
        unsafe {
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            let t = &self.targets[index];
            match &t.samples {
                // Multisampled: drawn with all samples (kept for the next pass), resolved into
                // the picture at the end of the pass.
                Some(m) => {
                    c.setTexture(Some(m));
                    c.setResolveTexture(Some(&t.color));
                    c.setStoreAction(MTLStoreAction::StoreAndMultisampleResolve);
                }
                None => {
                    c.setTexture(Some(&t.color));
                    c.setStoreAction(MTLStoreAction::Store);
                }
            }
            c.setLoadAction(if new { MTLLoadAction::Clear } else { MTLLoadAction::Load });
            c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 1.0 });
            let d = pass.depthAttachment();
            d.setTexture(Some(&self.depth));
            d.setLoadAction(if self.depth_ready { MTLLoadAction::Load } else { MTLLoadAction::Clear });
            d.setClearDepth(1.0);
            d.setStoreAction(MTLStoreAction::Store);
        }
        let commands = self.queue.commandBuffer().expect("Direct3D on Metal: no command buffer");
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass).expect("Direct3D on Metal: no render pass");
        encoder.setViewport(MTLViewport { originX: 0.0, originY: 0.0, width: self.size.0 as f64, height: self.size.1 as f64, znear: 0.0, zfar: 1.0 });
        // Pretransformed vertices aren't clipped in depth by Direct3D: clamp instead.
        encoder.setDepthClipMode(MTLDepthClipMode::Clamp);
        self.pass = Some(Pass { surface: target.surface, commands, encoder: encoder.clone() });
        if new {
            let all = read_surface(target.pixels, target.pitch);
            self.paint_pixels(&encoder, index, &all, None, false);
        }
        if !self.depth_ready {
            if let Some(d) = depth {
                let all = read_surface(d.pixels, d.pitch);
                self.paint_depths(&encoder, &all, None, false);
            }
            self.depth_ready = true;
        }
        encoder
    }

    /// The shadow map's command buffers (shadow_map.rs): counted in the bridge timing like the
    /// renderer's own.
    pub fn note_committed(&mut self, what: &'static str, commands: &CommandBuffer) {
        self.committed(what, commands);
    }

    /// `--log-bridge`: `commands` was committed; its GPU time is counted at a Flip once done.
    fn committed(&mut self, what: &'static str, commands: &CommandBuffer) {
        if self.log || crate::fps_overlay::enabled() {
            self.timing.0.push((what, commands.clone()));
        }
    }

    /// `--log-bridge`, at a Flip: the time since the last Flip, the time the CPU waited for the
    /// GPU in it, and the GPU's busy time of the command buffers finished since (summed, and
    /// from the first one's start to the last one's end).
    /// The fps overlay (fps_overlay.rs) gets the same GPU and waiting times.
    fn log_timing(&mut self) {
        let overlay = crate::fps_overlay::enabled();
        if !self.log && !overlay {
            self.timing.0.clear();
            self.timing.2 = std::time::Duration::ZERO;
            return;
        }
        let now = std::time::Instant::now();
        let frame = self.timing.1.map(|t| now - t).unwrap_or_default();
        let (done, waiting): (Vec<_>, Vec<_>) = self.timing.0.drain(..).partition(|(_, c)| c.status() == MTLCommandBufferStatus::Completed);
        self.timing.0 = waiting;
        // SAFETY: GPU times of completed command buffers (seconds).
        let spans: Vec<(f64, f64)> = done.iter().map(|(_, c)| unsafe { (c.GPUStartTime(), c.GPUEndTime()) }).collect();
        let each: Vec<String> = done.iter().zip(&spans).map(|((what, _), (a, b))| format!("{what} {:.3}", (b - a) * 1e3)).collect();
        let busy: f64 = spans.iter().map(|(a, b)| b - a).sum();
        let first = spans.iter().map(|s| s.0).fold(f64::MAX, f64::min);
        let last = spans.iter().map(|s| s.1).fold(0.0, f64::max);
        if overlay {
            crate::fps_overlay::game_gpu(&spans, self.timing.2);
        }
        if !self.log {
            self.timing.1 = Some(now);
            self.timing.2 = std::time::Duration::ZERO;
            return;
        }
        eprintln!(
            "bridge: timing frame {:.3} ms, cpu waited {:.3} ms, gpu busy {:.3} ms in {} buffers, span {:.3} ms ({}); window done {} of {}, {} copies made",
            frame.as_secs_f64() * 1e3,
            self.timing.2.as_secs_f64() * 1e3,
            busy * 1e3,
            spans.len(),
            if spans.is_empty() { 0.0 } else { (last - first) * 1e3 },
            each.join(", "),
            // SAFETY: reading a shared event's value.
            crate::display::metal().map(|m| unsafe { m.done.signaledValue() }).unwrap_or(0),
            self.frames,
            self.shown_made
        );
        self.timing.1 = Some(now);
        self.timing.2 = std::time::Duration::ZERO;
    }

    fn end_pass(&mut self) {
        if let Some(p) = self.pass.take() {
            p.encoder.endEncoding();
            p.commands.commit();
            self.committed("pass", &p.commands);
        }
    }

    /// `values` in a shared buffer for the open pass: a slice of a big buffer (an arena, one per
    /// pass at a time, given out again once the GPU is done with its pass) instead of a new
    /// Metal buffer for every draw (about 5% of the game thread in the Trabant battle). Returns
    /// the buffer and the offset (a multiple of 256).
    fn arena_slice<T>(&self, values: &[T]) -> (Buffer, usize) {
        const SIZE: usize = 1 << 20;
        let bytes = std::mem::size_of_val(values);
        let span = (bytes.max(4) + 255) & !255;
        let Some(commands) = self.pass.as_ref().map(|p| p.commands.clone()) else { return (buffer(&self.device, values), 0) };
        if span > SIZE {
            return (buffer(&self.device, values), 0);
        }
        let mut arena = self.vertex_arena.borrow_mut();
        let fits = arena.current.as_ref().is_some_and(|(b, used, last)| Retained::as_ptr(last) == Retained::as_ptr(&commands) && used + span <= b.length());
        if !fits {
            // The arena used so far belongs to an earlier pass (or is full): free again when that pass is done.
            if let Some((b, _, last)) = arena.current.take() {
                arena.pool.keep(b, last);
            }
            let fresh = match arena.pool.take() {
                Some(b) => b,
                None => self.device.newBufferWithLength_options(SIZE, MTLResourceOptions::MTLResourceStorageModeShared).expect("Direct3D on Metal: no buffer"),
            };
            arena.current = Some((fresh, 0, commands));
        }
        let (b, used, _) = arena.current.as_mut().expect("arena");
        let offset = *used;
        // SAFETY: `span` bytes at `offset` are inside the buffer (checked) and no draw of a
        // pass the GPU still runs uses this arena's bytes there.
        if bytes > 0 {
            unsafe { std::ptr::copy_nonoverlapping(values.as_ptr() as *const u8, (b.contents().as_ptr() as *mut u8).add(offset), bytes) };
        }
        *used += span;
        (b.clone(), offset)
    }

    /// Paints game pixels (RGB 565) into the open pass's twin (target `index`): all, or those
    /// that differ from `before` and their neighbours as far as the filter reads (`reach`).
    /// Returns how many changed. Every pixel goes to the GPU with its colour, alpha marking the
    /// painted ones.
    ///
    /// The neighbours: the filter blends each game pixel into the twin pixels around it, so a
    /// painted pixel leaves a faint fringe of its colour beside it. When it changes again (a
    /// tooltip or a dragged item drawn over the background, then the background back), the
    /// fringe must go too, or a ghost of the old picture stays (the inventory's smear). A
    /// neighbour that still holds a shrunk colour is painted with the mark taken off.
    fn paint_pixels(&mut self, encoder: &Encoder, index: usize, pixels: &[u16], before: Option<&[u16]>, overlay: bool) -> usize {
        // Only the rows between the first and the last changed one are compared and grown.
        let (y0, y1) = match before {
            Some(b) => match changed_rows(pixels, b) {
                Some(rows) => rows,
                None => return 0,
            },
            None => (0, H),
        };
        // The work buffers are the renderer's, kept from one call to the next (a fresh 300 KB
        // to 1.2 MB each time was page faults and zeroing: 5% of the game thread).
        let mut s = std::mem::take(&mut self.paint_scratch);
        let n = self.paint_pixels_with(&mut s, encoder, index, pixels, before, overlay, (y0, y1));
        self.paint_scratch = s;
        n
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_pixels_with(&mut self, s: &mut PaintScratch, encoder: &Encoder, index: usize, pixels: &[u16], before: Option<&[u16]>, overlay: bool, (y0, y1): (usize, usize)) -> usize {
        let total = cols() * H;
        // `changed`: the game wrote the pixel; `needed`: and the twin doesn't show that colour
        // already (painted with it and not drawn over since).
        s.changed.clear();
        s.changed.resize(total, 0);
        s.needed.clear();
        s.needed.resize(total, 0);
        let mut n = 0;
        let t = &self.targets[index];
        match before {
            Some(b) => {
                for y in y0..y1 {
                    let row = y * cols()..(y + 1) * cols();
                    if pixels[row.clone()] == b[row.clone()] {
                        continue;
                    }
                    let (px, bf) = (&pixels[row.clone()], &b[row.clone()]);
                    let (pc, dr) = (&t.painted[row.clone()], &t.drawn[row.clone()]);
                    let (ch, nd) = (&mut s.changed[row.clone()], &mut s.needed[row.clone()]);
                    let all = self.paint_all;
                    let mut count = 0usize;
                    for i in 0..px.len() {
                        let written = px[i] != bf[i];
                        let need = written && (all || px[i] != pc[i] || dr[i]);
                        ch[i] = written as u8;
                        nd[i] = need as u8;
                        count += need as usize;
                    }
                    n += count;
                }
            }
            None => {
                s.changed.fill(1);
                s.needed.fill(1);
                n = total;
            }
        }
        // The location's interface pass with a render scale: every pixel the game wrote also goes
        // into the layer the window draws at its own resolution (those the twin shows already too).
        if overlay && self.layer_wanted() {
            self.fill_interface_layer(&s.changed, pixels, before.expect("an overlay has its Lock's picture"), (y0, y1));
        }
        if n == 0 {
            // Only `marked` changes: the game wrote what the twin already shows.
            let marked = &mut self.targets[index].marked;
            for (m, &c) in marked[y0 * cols()..y1 * cols()].iter_mut().zip(&s.changed[y0 * cols()..y1 * cols()]) {
                if c != 0 {
                    *m = false;
                }
            }
            return 0;
        }
        let filter = self.paint_filter(index);
        // An overlay (the write-only Lock) paints only what the game wrote: the neighbours' own
        // colours in guest memory are the background's, not the GPU's picture.
        let painted: &[u8] = if overlay || before.is_none() {
            &s.needed
        } else {
            grow_into(&s.needed, reach(filter), (y0, y1), &mut s.across, &mut s.painted);
            &s.painted
        };
        let t = &mut self.targets[index];
        let mut bounds = [cols(), H, 0, 0];
        // Right of the frame's width (a 640 screen such as the menu over a wide location), the
        // game's pixels are not part of the picture: neither painted (their bookkeeping stays, so
        // a wider frame later paints them as before) nor read by the filter beside the frame's
        // last column, which gets black there instead. The menu's flare writes up to column 643
        // (clipped to the surface, not the screen), and the location stays in those columns:
        // both showed as a thin light line at the menu's right edge. `--original-picture-edges`
        // keeps them.
        let active = if crate::state().original_picture_edges { cols() } else { (crate::widescreen::active() as usize).min(cols()) };
        // One 0xAARRGGBB value per game pixel: alpha 0xff where painted. An overlay's shader
        // reads only the alpha of the pixels it doesn't paint, so those stay 0 and only the
        // changed rows are visited; the shadow's darkened pixels are black with less alpha.
        if overlay {
            s.values.clear();
            s.values.resize(total, 0);
        } else if s.values.len() != total {
            s.values.resize(total, 0);
        }
        let rows = if overlay { y0..y1 } else { 0..H };
        let end = active.min(cols());
        s.row.resize(cols(), 0);
        for y in rows {
            let o = y * cols();
            let (px, ch, pa) = (&pixels[o..o + cols()], &s.changed[o..o + cols()], &painted[o..o + cols()]);
            let (mk, pc, dr) = (&mut t.marked[o..o + cols()], &mut t.painted[o..o + cols()], &mut t.drawn[o..o + cols()]);
            let out = &mut s.values[o..o + cols()];
            let row = &mut s.row[..];
            // The colour the game sees at each pixel: its own where it wrote, else the shrunk
            // colour with the mark taken off; a written pixel is no longer marked.
            let end_row = &mut row[..end];
            for (((r, &p), m), &c) in end_row.iter_mut().zip(&px[..end]).zip(mk[..end].iter_mut()).zip(&ch[..end]) {
                let written = c != 0;
                *r = p ^ if !written && *m { MARK } else { 0 };
                *m = *m && !written;
            }
            // The values (alpha 0xff where painted; an overlay leaves the others 0, its shader
            // reads only their alpha) and the painted pixels' bookkeeping, without branches.
            let keep = if overlay { 0 } else { u32::MAX };
            for ((((o, &r), &a), c), d) in out[..end].iter_mut().zip(&end_row[..]).zip(&pa[..end]).zip(pc[..end].iter_mut()).zip(dr[..end].iter_mut()) {
                let is_painted = a != 0;
                let v = widen565(r);
                *c = if is_painted { r } else { *c };
                *d = *d && !is_painted;
                *o = if is_painted { 0xff00_0000 | v } else { v & keep };
            }
            if let (true, Some(b)) = (overlay, before) {
                // The carried item's shadow, darkening what the twin shows (the GPU's picture,
                // not guest memory's background): drawn over again at the next paint.
                let b = &b[o..o + cols()];
                for r in self.shadows.iter().filter(|r| (r[1]..r[3]).contains(&y)) {
                    for x in r[0]..r[2].min(end) {
                        let k = if pa[x] != 0 { shadow_alpha(b[x], px[x]) } else { 0 };
                        if k != 0 {
                            out[x] = k << 24;
                            dr[x] = true;
                        }
                    }
                }
            }
            for x in end..cols() {
                if ch[x] != 0 {
                    mk[x] = false;
                }
                out[x] = 0;
            }
            let lo = pa[..end].iter().position(|&v| v != 0).unwrap_or(cols());
            let hi = pa[..end].iter().rposition(|&v| v != 0).map_or(0, |x| x + 1);
            if hi > lo {
                bounds = [bounds[0].min(lo), bounds[1].min(y), bounds[2].max(hi), bounds[3].max(y + 1)];
            }
        }
        self.scissor.set(Some(bounds));
        if overlay {
            self.full_pass(encoder, &self.paint_overlay, &s.values, self.depth_state(8, false));
        } else {
            match if filter == Filter::MetalFx { self.upscaled(&s.values) } else { None } {
                Some(upscaled) => {
                    // SAFETY: texture 0 is the shader's `upscaled`, the twin's size.
                    unsafe { encoder.setFragmentTexture_atIndex(Some(&upscaled), 0) };
                    self.full_pass(encoder, &self.paint_upscaled, &s.values, self.depth_state(8, false));
                }
                None => self.full_pass(encoder, &self.paint, &s.values, self.depth_state(8, false)),
            }
        }
        self.scissor.set(None);
        n
    }

    /// The filter a paint into target `index` uses. With `--filter metalfx` (the default) MetalFX
    /// only for the location's background (screen 1, battles too, before the 3D picture is
    /// shrunk for the interface over it) and the main menu (screen 3, which is also the in-game
    /// menu); the interface (over the 3D scene, and every other screen: inventory, map,
    /// dialogues, load and save) is pixel art, which the sharp filter shows truer (it also saves
    /// MetalFX's second upscale of a battle frame).
    fn paint_filter(&self, index: usize) -> Filter {
        if self.filter != Filter::MetalFx {
            return self.filter;
        }
        match CURRENT_SCREEN.get() {
            MENU_SCREEN => Filter::MetalFx,
            LOCATION_SCREEN if !self.targets[index].interface => Filter::MetalFx,
            _ => Filter::Sharp,
        }
    }

    /// --filter metalfx: the whole 640×480 picture (`values`, 0xAARRGGBB) upscaled by MetalFX
    /// to the twins' size, in a command buffer committed now, so before the open pass that reads
    /// it. A new output each time (a pass may paint more than once). None: other filters, or
    /// MetalFX can't (said once; then sharp bilinear).
    fn upscaled(&mut self, values: &[u32]) -> Option<Texture> {
        if self.filter != Filter::MetalFx {
            return None;
        }
        if self.upscaler.as_ref().is_none_or(|u| u.size != self.size || u.input != (cols() as u32, H as u32)) {
            match Upscaler::new(&self.device, (cols() as u32, H as u32), self.size) {
                Ok(u) => self.upscaler = Some(u),
                Err(e) => {
                    eprintln!("gorky17: warning: {e}; sharp bilinear instead");
                    self.filter = Filter::Sharp;
                    return None;
                }
            }
        }
        let u = self.upscaler.as_ref().expect("upscaler");
        let mut opaque = std::mem::take(&mut self.opaque_scratch);
        opaque.clear();
        opaque.extend(values.iter().map(|v| v | 0xff00_0000));
        let size = (self.size.0 as usize, self.size.1 as usize);
        // The same picture again (the background of a camera standing still): MetalFX's spatial
        // upscale is a function of its input, so the last output serves.
        if let Some(c) = self.upscale_cache.as_ref().filter(|c| c.size == size && c.opaque == opaque) {
            let output = c.output.clone();
            self.opaque_scratch = opaque;
            return Some(output);
        }
        let (input, output) = match self.upscale_textures.take().filter(|(_, o)| (o.width(), o.height()) == size) {
            Some(pair) => pair,
            None => (
                texture(&self.device, MTLPixelFormat::BGRA8Unorm, cols(), H, u.input_usage | MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).ok()?,
                texture(&self.device, MTLPixelFormat::BGRA8Unorm, size.0, size.1, u.output_usage | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok()?,
            ),
        };
        replace(&input, cols(), H, &opaque);
        let commands = u.encode(&self.queue, &input, &output);
        self.committed("upscale", &commands);
        // This picture and its output are the cache now; the pair it replaces is free again when
        // the open pass that may read it is done (it runs after the upscale).
        let new = UpscaleCache { opaque, input, output: output.clone(), size };
        if let Some(old) = self.upscale_cache.replace(new) {
            self.opaque_scratch = old.opaque;
            if let Some(p) = &self.pass {
                self.upscale_textures.keep((old.input, old.output), p.commands.clone());
            }
        }
        Some(output)
    }

    /// The same for depths (16-bit, 0..65535 = 0..1). A mixed block (`depth_mixed`) is
    /// painted even if its value didn't change: guest memory has only its middle depth, so the
    /// game may have written exactly that, and the block's other depths (left from an earlier
    /// frame, a step nearer or farther) would make the next triangles on the ground fail the
    /// depth test in streaks.
    fn paint_depths(&mut self, encoder: &Encoder, depths: &[u16], before: Option<&[u16]>, repaint: bool) -> usize {
        if repaint {
            // Every depth is painted (the Z-buffer's Lock skipped its shrink): the game writes
            // the same depths every frame while the camera stands still, so the last frame's
            // values buffer (never written again, so the GPU may still read it) serves.
            self.depth_mixed.fill(false);
            let buffer = match self.depth_cache.as_ref().filter(|(d, _)| d.as_slice() == depths) {
                Some((_, b)) => b.clone(),
                None => {
                    let values: Vec<f32> = depths.iter().map(|&z| z as f32 / 65535.0).collect();
                    let b = buffer(&self.device, &values);
                    self.depth_cache = Some((depths.to_vec(), b.clone()));
                    b
                }
            };
            self.encode_full(encoder, &self.paint_depth, &buffer, &self.fit(), self.depth_state(8, true));
            return depths.len();
        }
        let mut n = 0;
        let mixed = &mut self.depth_mixed;
        let values: Vec<f32> = depths
            .iter()
            .enumerate()
            .map(|(i, &z)| {
                if before.is_some_and(|b| b[i] == z) && !mixed[i] {
                    -1.0
                } else {
                    n += 1;
                    mixed[i] = false;
                    z as f32 / 65535.0
                }
            })
            .collect();
        if n > 0 {
            self.full_pass(encoder, &self.paint_depth, &values, self.depth_state(8, true));
        }
        n
    }

    fn full_pass<T>(&self, encoder: &Encoder, pipeline: &Pipeline, values: &[T], depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>) {
        self.full_pass_with(encoder, pipeline, values, &self.fit(), depth);
    }

    /// A pass over the whole twin: `values` (640×480) as buffer 0, `params` (the shader's
    /// `Fit` or `Stretch`) as buffer 1.
    fn full_pass_with<T, P>(&self, encoder: &Encoder, pipeline: &Pipeline, values: &[T], params: &P, depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>) {
        let bytes = std::mem::size_of_val(values);
        let commands = self.pass.as_ref().map(|p| p.commands.clone());
        let reused = commands.as_ref().and_then(|_| self.value_buffers.borrow_mut().take()).filter(|b| b.length() == bytes);
        let buffer = match reused {
            Some(b) => {
                // SAFETY: the buffer has `bytes` bytes (checked) and the GPU is done with it.
                unsafe { std::ptr::copy_nonoverlapping(values.as_ptr() as *const u8, b.contents().as_ptr() as *mut u8, bytes) };
                b
            }
            None => buffer(&self.device, values),
        };
        if let Some(c) = commands {
            self.value_buffers.borrow_mut().keep(buffer.clone(), c);
        }
        self.encode_full(encoder, pipeline, &buffer, params, depth);
    }

    /// The pass over the whole twin with `buffer` (640×480 values) as buffer 0 and `params` as
    /// buffer 1.
    fn encode_full<P>(&self, encoder: &Encoder, pipeline: &Pipeline, buffer: &Buffer, params: &P, depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>) {
        encoder.setRenderPipelineState(pipeline);
        encoder.setDepthStencilState(Some(&depth));
        // Only the twin pixels of the game pixels in `scissor` (one game pixel more on every
        // side for the filter's edges), put back to the whole twin afterwards.
        let scissor = self.scissor.get().filter(|b| b[0] < b[2] && b[1] < b[3]);
        if let Some([x1, y1, x2, y2]) = scissor {
            let (sx, sy) = (self.size.0 as f32 / cols() as f32, self.size.1 as f32 / H as f32);
            let (tx1, ty1) = ((x1.saturating_sub(1) as f32 * sx).floor() as usize, (y1.saturating_sub(1) as f32 * sy).floor() as usize);
            let (tx2, ty2) = ((((x2 + 1).min(cols())) as f32 * sx).ceil() as usize, (((y2 + 1).min(H)) as f32 * sy).ceil() as usize);
            let (tx2, ty2) = (tx2.min(self.size.0 as usize), ty2.min(self.size.1 as usize));
            encoder.setScissorRect(MTLScissorRect { x: tx1, y: ty1, width: tx2 - tx1, height: ty2 - ty1 });
        }
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        // SAFETY: buffer 0 is the shader's per-pixel values (640x480), buffer 1 its parameters.
        unsafe {
            encoder.setFragmentBuffer_offset_atIndex(Some(buffer), 0, 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(params).cast(), std::mem::size_of::<P>(), 1);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        if scissor.is_some() {
            encoder.setScissorRect(MTLScissorRect { x: 0, y: 0, width: self.size.0 as usize, height: self.size.1 as usize });
        }
    }

    /// The hardware zoom (ddraw.rs, `Blt` with stretching): the rectangle `rect` of `source`
    /// (x1, y1, x2, y2 in game pixels, fractions allowed: the zoom's exact view) stretched over
    /// the whole of `target`'s twin, at the twin's resolution and with the painting's filter. The
    /// game drew only the pixels inside `bounds` (whole pixels, right and bottom excluded), so the
    /// ones outside repeat its edge, for the filters that read beyond it.
    /// `width`: the game pixels across it covers (the frame's width, widescreen.rs; the twin's
    /// columns past it are not shown).
    pub fn stretch(&mut self, source: Mem, rect: [f32; 4], bounds: [u32; 4], target: Mem, depth: Option<Mem>, width: u32) {
        self.drop_interface_layer();
        let picture = read_surface(source.pixels, source.pitch);
        let [x1, y1, x2, y2] = bounds.map(|v| v as usize);
        let cols = cols();
        let (x2, y2) = (x2.clamp(x1 + 1, cols), y2.clamp(y1 + 1, H));
        // Row by row: the pixels inside the bounds, their edge repeated beyond.
        let mut values = Vec::with_capacity(cols * H);
        for y in 0..H {
            let row = &picture[y.clamp(y1, y2 - 1) * cols..][..cols];
            let (left, right) = (0xff00_0000 | widen565(row[x1]), 0xff00_0000 | widen565(row[x2 - 1]));
            values.extend(std::iter::repeat_n(left, x1));
            values.extend(row[x1..x2].iter().map(|&p| 0xff00_0000 | widen565(p)));
            values.extend(std::iter::repeat_n(right, cols - x2));
        }
        let encoder = self.encoder(target, depth);
        let mut fit = self.fit();
        // The stretch covers the frame's first `width` game pixels of the twin.
        fit[0] *= width.clamp(1, cols as u32) as f32 / cols as f32;
        let magnified = (fit[0] / (rect[2] - rect[0]).max(1.0)).min(fit[1] / (rect[3] - rect[1]).max(1.0));
        let params = [fit[0], fit[1], magnified.floor().max(1.0), fit[3], rect[0], rect[1], rect[2], rect[3]];
        let depth_state = self.depth_state(8, false);
        match self.upscaled(&values) {
            Some(upscaled) => {
                // SAFETY: texture 0 is the shader's `upscaled`, the twin's size.
                unsafe { encoder.setFragmentTexture_atIndex(Some(&upscaled), 0) };
                self.full_pass_with(&encoder, &self.stretch_upscaled, &values, &params, depth_state);
            }
            None => self.full_pass_with(&encoder, &self.stretch, &values, &params, depth_state),
        }
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols as f32, H as f32]);
    }

    /// A depth state: D3DCMPFUNC (1 never … 8 always) and depth writing.
    fn depth_state(&self, function: u32, write: bool) -> Retained<ProtocolObject<dyn MTLDepthStencilState>> {
        let make = || {
            // SAFETY: plain descriptor setters.
            let d = unsafe { MTLDepthStencilDescriptor::new() };
            d.setDepthCompareFunction(MTLCompareFunction(function.clamp(1, 8) as usize - 1));
            d.setDepthWriteEnabled(write);
            self.device.newDepthStencilStateWithDescriptor(&d).expect("Direct3D on Metal: no depth state")
        };
        // The cache needs &mut; states are cheap to look up, so cache through a cell-free path.
        match self.depth_states.get(&(function, write)) {
            Some(s) => s.clone(),
            None => make(),
        }
    }

    fn cached_depth_state(&mut self, function: u32, write: bool) -> Retained<ProtocolObject<dyn MTLDepthStencilState>> {
        if let Some(s) = self.depth_states.get(&(function, write)) {
            return s.clone();
        }
        let s = self.depth_state(function, write);
        self.depth_states.insert((function, write), s.clone());
        s
    }

    /// The scenery's depths for the shadow pass (0..1 as floats, `cols()` × 480) from the Z-buffer
    /// `z` in guest memory, as a values buffer: the one the last depth paint made, when it held
    /// these depths (the game writes the same ones every frame while the camera stands still),
    /// else a new one, which then stands in the depth cache. No allocation in steady state.
    pub fn scenery_values(&mut self, z: Mem) -> Buffer {
        crate::display::read_picture_rows_into(z.pixels, z.pitch, cols(), H, &mut self.scenery_scratch);
        if let Some((_, b)) = self.depth_cache.as_ref().filter(|(d, _)| *d == self.scenery_scratch) {
            return b.clone();
        }
        let values: Vec<f32> = self.scenery_scratch.iter().map(|&v| v as f32 / 65535.0).collect();
        let b = buffer(&self.device, &values);
        match self.depth_cache.as_mut() {
            Some((d, old)) => {
                std::mem::swap(d, &mut self.scenery_scratch);
                *old = b.clone();
            }
            None => self.depth_cache = Some((std::mem::take(&mut self.scenery_scratch), b.clone())),
        }
        b
    }

    /// The shadow maps' pass (shadow_map.rs): `target`'s twin multiplied by the light at each
    /// pixel (`fragment_shadow`), from the depth twin, the shadow `map`, the scenery's depths
    /// (`scenery`: the Z-buffer in guest memory, 0..1, `cols()` × 480, from `scenery_values`), the parameters (the
    /// shader's `ShadowParams`), the casters' feet (x, y, length, 0) and the map's minimum-depth
    /// pyramid (`min_map`).
    pub fn shadow_pass(&mut self, target: Mem, map: &ProtocolObject<dyn MTLTexture>, owner: &ProtocolObject<dyn MTLTexture>, facing: &ProtocolObject<dyn MTLTexture>, scenery: &Buffer, smooth: &ProtocolObject<dyn MTLBuffer>, min_map: &ProtocolObject<dyn MTLTexture>, params: &[u8], feet: &[[f32; 4]]) {
        let Some(index) = self.target_index(target.surface) else { return };
        if !self.depth_ready {
            return;
        }
        self.end_pass();
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachment 0 exists; the textures are live.
        unsafe {
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            let t = &self.targets[index];
            match &t.samples {
                Some(m) => {
                    c.setTexture(Some(m));
                    c.setResolveTexture(Some(&t.color));
                    c.setStoreAction(MTLStoreAction::StoreAndMultisampleResolve);
                }
                None => {
                    c.setTexture(Some(&t.color));
                    c.setStoreAction(MTLStoreAction::Store);
                }
            }
            c.setLoadAction(MTLLoadAction::Load);
        }
        let commands = self.queue.commandBuffer().expect("Direct3D on Metal: no command buffer");
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass).expect("Direct3D on Metal: no render pass");
        encoder.setRenderPipelineState(&self.shadow);
        let feet = if feet.is_empty() { &[[0.0f32; 4]][..] } else { feet };
        let feet_bytes = std::mem::size_of_val(feet);
        let feet_buffer = (feet_bytes > 4096).then(|| buffer(&self.device, feet));
        let fit = self.fit();
        // SAFETY: textures and buffers as the shader declares them.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
            encoder.setFragmentTexture_atIndex(Some(map), 1);
            encoder.setFragmentTexture_atIndex(Some(facing), 2);
            encoder.setFragmentTexture_atIndex(Some(owner), 3);
            encoder.setFragmentTexture_atIndex(Some(min_map), 4);
            encoder.setFragmentBuffer_offset_atIndex(Some(scenery), 0, 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::new(params.as_ptr() as *mut std::ffi::c_void).unwrap(), params.len(), 1);
            match &feet_buffer {
                Some(b) => encoder.setFragmentBuffer_offset_atIndex(Some(b), 0, 2),
                None => encoder.setFragmentBytes_length_atIndex(NonNull::new(feet.as_ptr() as *mut std::ffi::c_void).unwrap(), feet_bytes, 2),
            }
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), 16, 3);
            encoder.setFragmentBuffer_offset_atIndex(Some(smooth), 0, 4);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.endEncoding();
        commands.commit();
        self.committed("shadow", &commands);
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols() as f32, H as f32]);
    }

    /// Clear2: fills rectangles (game pixels) of the target's twin with a colour (flags 1)
    /// and of the depth twin with a depth (flags 2). Guest memory is cleared by ddraw.rs.
    pub fn clear(&mut self, target: Mem, depth: Option<Mem>, rects: &[[i32; 4]], flags: u32, color: u32, z: f32) {
        if self.log {
            eprintln!("bridge: clear {:#x} flags {flags:#x}", target.surface);
        }
        self.drop_interface_layer();
        let pipeline = match flags & 3 {
            0 => return,
            1 => 0,
            2 => 1,
            _ => 2,
        };
        if let Some(exact) = self.exact_depth.as_mut().filter(|_| flags & 2 != 0) {
            let value = (z.clamp(0.0, 1.0) * 65535.0).round() as u16;
            for r in rects {
                for y in r[1].clamp(0, H as i32)..r[3].clamp(0, H as i32) {
                    for x in r[0].clamp(0, cols() as i32)..r[2].clamp(0, cols() as i32) {
                        exact[y as usize * cols() + x as usize] = value;
                    }
                }
            }
        }
        let encoder = self.encoder(target, depth);
        let state = self.cached_depth_state(8, flags & 2 != 0);
        encoder.setRenderPipelineState(&self.clear_pipelines[pipeline]);
        encoder.setDepthStencilState(Some(&state));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        let c = [(color >> 16) & 0xff, (color >> 8) & 0xff, color & 0xff].map(|v| v as f32 / 255.0);
        for r in rects {
            #[repr(C)]
            struct Clear([f32; 4], [f32; 4], f32, [f32; 3]);
            let u = Clear(r.map(|v| v as f32), [c[0], c[1], c[2], 1.0], z.clamp(0.0, 1.0), [0.0; 3]);
            // SAFETY: buffer 0 is the shader's `Clear` (48 bytes with padding).
            unsafe {
                encoder.setVertexBytes_length_atIndex(NonNull::from(&u).cast(), std::mem::size_of::<Clear>(), 0);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&u).cast(), std::mem::size_of::<Clear>(), 0);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 6);
            }
        }
        // Guest memory got the same values: nothing newer there. The twin's painted colours
        // are gone there, though.
        if flags & 1 != 0 {
            for r in rects {
                self.drawn_over(target.surface, r.map(|v| v as f32));
            }
        }
    }

    /// Draws one DrawPrimitive/DrawIndexedPrimitive call: `kind` is D3DPRIMITIVETYPE (1 points,
    /// 2 lines, 3 line strip, 4 triangles, 5 strip, 6 fan), `states` the render states.
    /// `coverage`: the triangles (a list) whose pixels count as drawn over, when not the drawn
    /// ones (a smoothed mesh part: the game's own triangles, which hold its many small ones within
    /// the margin; smooth_models.rs).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, target: Mem, depth: Option<Mem>, kind: u32, vertices: &[Vertex], indices: Option<&[u16]>, states: &BTreeMap<u32, u32>, texture: Option<TextureSource>, coverage: Option<(&[Vertex], &[u16])>) {
        if self.log {
            eprintln!("bridge: draw {:#x}", target.surface);
        }
        self.drop_interface_layer();
        if crate::state().log_slivers {
            log_sliver(kind, vertices, indices, states, texture.is_some());
        }
        let state = |s: u32, default: u32| states.get(&s).copied().unwrap_or(default);
        let (primitive, indices) = match primitive(kind, vertices.len(), indices) {
            Some(p) => p,
            None => return,
        };
        if vertices.is_empty() || indices.as_ref().is_some_and(|i| i.is_empty()) {
            return;
        }
        let texture_surface = texture.as_ref().map(|t| t.surface);
        let texture_masks = texture.as_ref().map(|t| [t.format[4], t.format[5], t.format[6], t.format[7]]);
        // A facing arrow: our texture instead of the game's (which is then not even uploaded).
        let texture = match texture {
            Some(t) if t.facing_arrow => self.arrow_texture().map(|a| (a, true, None)),
            t => t.map(|t| self.texture(t)),
        };
        // A 3D font's character: its distance fields and colours (text_edges.rs).
        let font = match (texture_surface, &texture) {
            (Some(surface), Some((_, true, _))) if crate::text_edges::drawing_char() => self.font_look(surface),
            _ => None,
        };
        let original = texture_surface.and_then(|s| self.textures.get(&s)).map(|e| e.copies[e.current].texture.clone());
        if let (Some(dump), Some(t), Some(surface), Some(masks)) = (self.texture_dump.as_mut(), original.as_ref(), texture_surface, texture_masks) {
            let sampling = crate::texture_study::Sampling { mag: state(TEXTUREMAG, 2), min: state(TEXTUREMIN, 2), u: state(TEXTUREADDRESSU, 1), v: state(TEXTUREADDRESSV, 1), blend: [state(ALPHABLENDENABLE, 0), state(SRCBLEND, 2), state(DESTBLEND, 1), state(TEXTUREMAPBLEND, 2)] };
            dump.drawn(&self.device, &self.queue, surface, t, masks, sampling);
            let order: Vec<usize> = match &indices {
                Some(i) => i.iter().map(|&v| v as usize).collect(),
                None => (0..vertices.len()).collect(),
            };
            let corner = |i: usize| (vertices[i].x, vertices[i].y, vertices[i].u, vertices[i].v);
            let triangles: Vec<[(f32, f32, f32, f32); 3]> = match primitive {
                MTLPrimitiveType::Triangle => order.chunks_exact(3).map(|t| [corner(t[0]), corner(t[1]), corner(t[2])]).collect(),
                MTLPrimitiveType::TriangleStrip => order.windows(3).map(|t| [corner(t[0]), corner(t[1]), corner(t[2])]).collect(),
                _ => Vec::new(),
            };
            dump.covered(surface, (t.width(), t.height()), self.size.0 as f32 / cols() as f32, &triangles);
        }
        let blend = BlendKey {
            enabled: state(ALPHABLENDENABLE, 0) != 0,
            source: state(SRCBLEND, 2),
            destination: state(DESTBLEND, 1),
        };
        let pipeline = self.pipeline(blend);
        let (function, write) = if state(ZENABLE, 1) != 0 { (state(ZFUNC, 4), state(ZWRITEENABLE, 1) != 0) } else { (8, false) };
        let depth_state = self.cached_depth_state(function, write);
        if self.exact_depth.is_some() && primitive == MTLPrimitiveType::Triangle {
            let order: Vec<usize> = match &indices {
                Some(i) => i.iter().map(|&v| v as usize).collect(),
                None => (0..vertices.len()).collect(),
            };
            for t in order.chunks_exact(3) {
                self.exact_depth_triangle([vertices[t[0]], vertices[t[1]], vertices[t[2]]], function, write);
            }
        }
        let sampler = self.sampler(state(TEXTUREMAG, 2), state(TEXTUREMIN, 2), state(TEXTUREADDRESSU, 1), state(TEXTUREADDRESSV, 1));
        let encoder = self.encoder(target, depth);
        if let (Some(surface), Some(pass)) = (texture_surface, &self.pass) {
            if let Some(t) = self.textures.get_mut(&surface) {
                t.copies[t.current].used = Some(pass.commands.clone());
            }
        }
        encoder.setRenderPipelineState(&pipeline);
        encoder.setDepthStencilState(Some(&depth_state));
        encoder.setCullMode(MTLCullMode::None);
        encoder.setTriangleFillMode(if state(FILLMODE, 3) == 3 { MTLTriangleFillMode::Fill } else { MTLTriangleFillMode::Lines });
        #[repr(C)]
        struct Shading(u32, u32, u32, u32, [f32; 4], [f32; 4]);
        // A font drawn with a blend that ignores the source's alpha (the status labels' additive
        // one) must be black outside its letters, as the game's texture is.
        let premultiplied = !(blend.enabled && matches!(blend.source, 5 | 6 | 11));
        let texture_alpha = match &texture {
            Some(_) if font.is_some() => 3 + premultiplied as u32,
            Some((_, true, Some(_))) => 2,
            Some((_, true, None)) => 1,
            _ => 0,
        };
        let (fill, outline) = font.as_ref().map_or(([1.0; 4], [1.0; 4]), |f| (f.fill, f.outline));
        let shading = Shading(texture.is_some() as u32, state(TEXTUREMAPBLEND, 2), (state(SPECULARENABLE, 0) != 0) as u32, texture_alpha, fill, outline);
        let point_size = (self.size.0 as f32 / cols() as f32).max(1.0);
        // Geometry ending inside the picture's first or last pixel: see `snap_to_picture_edge`.
        let mut indices = indices;
        let expanded: Vec<Vertex>;
        let vertices: &[Vertex] = match primitive == MTLPrimitiveType::Triangle && !crate::state().original_picture_edges {
            true => match snap_triangles(vertices, indices.as_deref(), crate::widescreen::active() as f32, H as f32, self.asked.0) {
                Some(e) => {
                    expanded = e;
                    indices = None;
                    &expanded
                }
                None => vertices,
            },
            false => vertices,
        };
        let (vertex_buffer, vertex_offset) = self.arena_slice(vertices);
        // SAFETY: buffers and textures as the shader declares them; indices below the vertex count
        // (checked in `primitive`).
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&vertex_buffer), vertex_offset, 0);
            encoder.setVertexBytes_length_atIndex(NonNull::from(&point_size).cast(), 4, 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&shading).cast(), std::mem::size_of::<Shading>(), 0);
            encoder.setFragmentTexture_atIndex(Some(texture.as_ref().map(|t| &t.0).unwrap_or(&self.white)), 0);
            encoder.setFragmentSamplerState_atIndex(Some(&sampler), 0);
            encoder.setFragmentTexture_atIndex(Some(font.as_ref().map(|f| &f.fields).or(texture.as_ref().and_then(|t| t.2.as_ref())).unwrap_or(&self.white)), 1);
            match &indices {
                Some(i) => {
                    let (index_buffer, index_offset) = self.arena_slice(i);
                    encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset(primitive, i.len(), MTLIndexType::UInt16, &index_buffer, index_offset);
                }
                None => encoder.drawPrimitives_vertexStart_vertexCount(primitive, 0, vertices.len()),
            }
        }
        self.mark_newer(target.surface);
        // Where it drew: each triangle's (line's, point's) rectangle, not the whole draw's (the
        // battle grid's tiles are one draw over half the screen). Two game pixels more on every
        // side: a point is as large as a twin pixel per game pixel, lines have width.
        let order: Vec<usize> = match (coverage, &indices) {
            (Some((_, i)), _) => i.iter().map(|&v| v as usize).collect(),
            (None, Some(i)) => i.iter().map(|&v| v as usize).collect(),
            (None, None) => (0..vertices.len()).collect(),
        };
        let vertices = coverage.map_or(vertices, |c| c.0);
        let groups: Vec<&[usize]> = match primitive {
            MTLPrimitiveType::Triangle => order.chunks(3).collect(),
            MTLPrimitiveType::TriangleStrip => order.windows(3).collect(),
            MTLPrimitiveType::Line => order.chunks(2).collect(),
            MTLPrimitiveType::LineStrip => order.windows(2).collect(),
            _ => order.chunks(1).collect(),
        };
        let (mut area, mut largest, count) = (0f32, [0f32; 4], groups.len());
        for g in groups {
            let r = g.iter().filter_map(|&i| vertices.get(i)).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, v| [r[0].min(v.x), r[1].min(v.y), r[2].max(v.x), r[3].max(v.y)]);
            let r = [r[0] - 2.0, r[1] - 2.0, r[2] + 2.0, r[3] + 2.0];
            if self.log {
                let a = (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0);
                area += a;
                if a > (largest[2] - largest[0]) * (largest[3] - largest[1]) {
                    largest = r;
                }
            }
            let corners = match g {
                &[a, b, c] => vertices.get(a).zip(vertices.get(b)).zip(vertices.get(c)).map(|((a, b), c)| [a, b, c]),
                _ => None,
            };
            match corners {
                Some([a, b, c]) if primitive == MTLPrimitiveType::Triangle || primitive == MTLPrimitiveType::TriangleStrip => {
                    self.drawn_over_triangle(target.surface, [[a.x, a.y], [b.x, b.y], [c.x, c.y]], r)
                }
                _ => self.drawn_over(target.surface, r),
            }
        }
        if self.log {
            eprintln!("bridge: drawn over {area:.0} pixels in {count} rectangles, largest {:.0},{:.0} to {:.0},{:.0}, blend {}", largest[0], largest[1], largest[2], largest[3], blend.enabled);
        }
        if write {
            self.depth_newer = true;
        }
    }

    fn mark_newer(&mut self, surface: u32) {
        if let Some(i) = self.target_index(surface) {
            self.targets[i].newer = true;
        }
    }

    /// The GPU drew a triangle (corners in game pixels) into `surface`'s twin: the game pixels
    /// whose centre lies within 2 pixels of it are marked (`drawn_over`), not its whole
    /// rectangle `rect` (the battle grid's diamond tiles cover half of theirs). A triangle too
    /// thin to measure marks its rectangle.
    fn drawn_over_triangle(&mut self, surface: u32, v: [[f32; 2]; 3], rect: [f32; 4]) {
        const MARGIN: f32 = 2.0;
        let area = (v[1][0] - v[0][0]) * (v[2][1] - v[0][1]) - (v[2][0] - v[0][0]) * (v[1][1] - v[0][1]);
        let edges: [(f32, f32, f32); 3] = std::array::from_fn(|k| {
            // The edge from v[k] to v[k+1] as a line a·x + b·y + c = signed distance, positive inside.
            let (p, q) = (v[k], v[(k + 1) % 3]);
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let len = (dx * dx + dy * dy).sqrt() * area.signum();
            (-dy / len, dx / len, (dy * p[0] - dx * p[1]) / len)
        });
        if area.abs() < 1.0 || !area.is_finite() || edges.iter().any(|e| !e.0.is_finite() || !e.1.is_finite()) {
            return self.drawn_over(surface, rect);
        }
        let Some(i) = self.target_index(surface) else { return };
        let cols = cols();
        let (x1, x2) = (rect[0].floor().clamp(0.0, cols as f32) as usize, (rect[2].ceil() + 1.0).clamp(0.0, cols as f32) as usize);
        let (y1, y2) = (rect[1].floor().clamp(0.0, H as f32) as usize, (rect[3].ceil() + 1.0).clamp(0.0, H as f32) as usize);
        let drawn = &mut self.targets[i].drawn;
        for y in y1..y2 {
            if let Some((lo, hi)) = covered_run(&edges, MARGIN, y as f32, x1, x2) {
                drawn[y * cols + lo..y * cols + hi].fill(true);
            }
        }
    }

    /// The GPU drew into `surface`'s twin within `rect` (x1, y1, x2, y2 in game pixels; one
    /// pixel more on every side for the rasterizer's and multisampling's edges): those pixels
    /// are painted again when the game next writes them (`Target::drawn`).
    fn drawn_over(&mut self, surface: u32, rect: [f32; 4]) {
        let Some(i) = self.target_index(surface) else { return };
        let [x1, y1, x2, y2] = if rect.iter().all(|v| v.is_finite()) { rect } else { [0.0, 0.0, cols() as f32, H as f32] };
        let (x1, x2) = ((x1.floor() - 1.0).clamp(0.0, cols() as f32) as usize, (x2.ceil() + 1.0).clamp(0.0, cols() as f32) as usize);
        let (y1, y2) = ((y1.floor() - 1.0).clamp(0.0, H as f32) as usize, (y2.ceil() + 1.0).clamp(0.0, H as f32) as usize);
        let drawn = &mut self.targets[i].drawn;
        for y in y1..y2 {
            drawn[y * cols() + x1..y * cols() + x2].fill(true);
        }
    }

    /// The pipeline for a blend (D3DBLEND factors) and our one vertex format.
    fn pipeline(&mut self, key: BlendKey) -> Pipeline {
        if let Some(p) = self.pipelines.get(&key) {
            return p.clone();
        }
        let d = MTLRenderPipelineDescriptor::new();
        d.setVertexFunction(Some(&*function(&self.library, "vertex_3d").expect("vertex_3d")));
        d.setFragmentFunction(Some(&*function(&self.library, "fragment_3d").expect("fragment_3d")));
        d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
        d.setRasterSampleCount(self.samples);
        // SAFETY: attachment 0 exists.
        let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(0) };
        a.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        // The back buffer has no alpha (RGB 565): ours stays 1, so DESTALPHA reads 1 as on Windows.
        a.setWriteMask(MTLColorWriteMask::Red | MTLColorWriteMask::Green | MTLColorWriteMask::Blue);
        if key.enabled {
            let (source, destination) = match (key.source, key.destination) {
                (12, _) => (5, 6), // BOTHSRCALPHA
                (13, _) => (6, 5), // BOTHINVSRCALPHA
                (s, d) => (s, d),
            };
            a.setBlendingEnabled(true);
            a.setSourceRGBBlendFactor(blend_factor(source));
            a.setSourceAlphaBlendFactor(blend_factor(source));
            a.setDestinationRGBBlendFactor(blend_factor(destination));
            a.setDestinationAlphaBlendFactor(blend_factor(destination));
        }
        let p = self.device.newRenderPipelineStateWithDescriptor_error(&d).expect("Direct3D on Metal: no pipeline");
        self.pipelines.insert(key, p.clone());
        p
    }

    /// A sampler: D3DFILTER for magnification and minification (1 nearest, else linear),
    /// D3DTEXTUREADDRESS per axis (1 wrap, 2 mirror, 3 clamp, 4 border).
    fn sampler(&mut self, mag: u32, min: u32, u: u32, v: u32) -> Retained<ProtocolObject<dyn MTLSamplerState>> {
        if let Some(s) = self.samplers.get(&(mag, min, u, v)) {
            return s.clone();
        }
        let filter = |f| if f == 1 { MTLSamplerMinMagFilter::Nearest } else { MTLSamplerMinMagFilter::Linear };
        let address = |a| match a {
            2 => MTLSamplerAddressMode::MirrorRepeat,
            3 => MTLSamplerAddressMode::ClampToEdge,
            4 => MTLSamplerAddressMode::ClampToZero,
            _ => MTLSamplerAddressMode::Repeat,
        };
        let d = MTLSamplerDescriptor::new();
        d.setMagFilter(filter(mag));
        d.setMinFilter(filter(min));
        // The upscaled textures' mipmaps (texture_upscale.rs); the game's own have one level.
        d.setMipFilter(MTLSamplerMipFilter::Linear);
        d.setSAddressMode(address(u));
        d.setTAddressMode(address(v));
        let s = self.device.newSamplerStateWithDescriptor(&d).expect("Direct3D on Metal: no sampler");
        self.samplers.insert((mag, min, u, v), s.clone());
        s
    }

    /// The texture of a surface, uploaded (converted to BGRA 8) unless already there; and
    /// whether its format has alpha. See `TextureCopies`: after a rewrite only the rows that
    /// differ from what the chosen copy holds are converted and uploaded.
    fn texture(&mut self, t: TextureSource) -> (Texture, bool, Option<Texture>) {
        let surface = t.surface;
        self.upload(t);
        self.drawn_texture(surface)
    }

    /// What a draw samples for a surface `upload` has seen: its current copy, or that copy
    /// upscaled by MetalFX once it has stayed the same for `STABLE_FLIPS` flips
    /// (texture_upscale.rs).
    /// Also, for an upscaled texture with alpha: the current copy, which holds its alpha
    /// (MetalFX upscales colour only and gives opaque alpha).
    fn drawn_texture(&mut self, surface: u32) -> (Texture, bool, Option<Texture>) {
        let frames = self.frames;
        let e = self.textures.get_mut(&surface).expect("uploaded texture");
        let copy = e.copies[e.current].texture.clone();
        let alpha_source = e.alpha.then(|| copy.clone());
        if let Some(u) = &e.upscaled {
            return (u.clone(), e.alpha, alpha_source);
        }
        if let Some(up) = self.texture_upscaler.as_mut().filter(|_| frames >= e.changed_at + crate::texture_upscale::STABLE_FLIPS) {
            if let Some((t, commands)) = up.upscale(&self.device, &self.queue, &copy) {
                if self.log {
                    eprintln!("bridge: texture {surface:#x} {}x{} upscaled {}x ({} so far)", copy.width(), copy.height(), up.scale, up.made);
                    self.timing.0.push(("texture upscale", commands));
                }
                e.upscaled = Some(t.clone());
                return (t, e.alpha, alpha_source);
            }
        }
        (copy, e.alpha, None)
    }

    /// Our facing arrow's texture (arrow_texture.rs), with all its mipmap levels; made once.
    fn arrow_texture(&mut self) -> Option<Texture> {
        if self.arrow.is_none() {
            let levels = crate::arrow_texture::levels();
            let size = crate::arrow_texture::SIZE;
            // SAFETY: plain descriptor setters; each level's region and bytes match its size.
            let made = unsafe {
                let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::BGRA8Unorm, size, size, true);
                d.setUsage(MTLTextureUsage::ShaderRead);
                d.setStorageMode(MTLStorageMode::Shared);
                self.device.newTextureWithDescriptor(&d)
            }?;
            for (level, (w, texels)) in levels.iter().enumerate() {
                let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: *w, height: *w, depth: 1 } };
                // SAFETY: `texels` holds w × w words, rows of w × 4 bytes; the level exists.
                unsafe { made.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, level, NonNull::new(texels.as_ptr() as *mut _).unwrap(), w * 4) };
            }
            self.arrow = Some(made);
        }
        self.arrow.clone()
    }

    /// A font texture's look (text_edges.rs, `font_fields`): its distance fields, `text_edges::SCALE`
    /// times larger, and colours, made once from the texels its current copy holds. None before
    /// the copy was filled, and while the fields are worked out (some 35 ms on other threads):
    /// the letters are then drawn the game's way. The fonts the game makes are normally started
    /// ahead (`precache_font`), so they are ready by the first character.
    fn font_look(&mut self, surface: u32) -> Option<FontLook> {
        let e = self.textures.get_mut(&surface)?;
        if let Some(f) = &e.font {
            return Some(f.clone());
        }
        let key = match e.font_key {
            Some(key) => key,
            None => {
                let held = &e.copies.get(e.current)?.held;
                if held.len() != e.width * e.height {
                    return None;
                }
                let argb: Vec<u32> = held.iter().map(|&p| convert_texel(p as u32, e.masks)).collect();
                let (width, height) = (e.width, e.height);
                let key = font_key(&argb, width, height);
                e.font_key = Some(key);
                self.start_font(key, argb, width, height);
                key
            }
        };
        let look = self.finished_font(key)?;
        if let Some(e) = self.textures.get_mut(&surface) {
            e.font = Some(look.clone());
        }
        Some(look)
    }

    /// Starts working out a font texture's fields ahead of its first character (text_edges.rs,
    /// `precache_fonts`): the surface's texels as they are in guest memory now. Textures without
    /// alpha are no fonts. Returns whether the work was started (false: done or under way).
    pub fn precache_font(&mut self, t: &TextureSource) -> bool {
        let masks = [t.format[4], t.format[5], t.format[6], t.format[7]];
        if masks[3] == 0 {
            return false;
        }
        let (w, h) = (t.width.max(1) as usize, t.height.max(1) as usize);
        let argb: Vec<u32> = guest_texels(t).into_iter().map(|p| convert_texel(p as u32, masks)).collect();
        let key = font_key(&argb, w, h);
        if self.fonts.contains_key(&key) {
            return false;
        }
        self.start_font(key, argb, w, h);
        true
    }

    /// A thread works out the fields of the font texels `argb` (`key`), unless already done or
    /// under way.
    fn start_font(&mut self, key: u64, argb: Vec<u32>, width: usize, height: usize) {
        if self.fonts.contains_key(&key) {
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            crate::text_edges::utility_priority();
            let _ = send.send(crate::text_edges::font_fields(&argb, width, height));
        });
        self.fonts.insert(key, FontMaking::Pending(receive, width, height));
    }

    /// The font's look once its thread is done (deterministic runs wait for it), made into a
    /// Metal texture the first time.
    fn finished_font(&mut self, key: u64) -> Option<FontLook> {
        let (made, width, height) = match self.fonts.get(&key)? {
            FontMaking::Ready(look) => return Some(look.clone()),
            FontMaking::Pending(receive, width, height) => {
                let made = if crate::state().clock.is_deterministic() { receive.recv().ok()? } else { receive.try_recv().ok()? };
                (made, *width, *height)
            }
        };
        let (w, h) = (width * crate::text_edges::SCALE, height * crate::text_edges::SCALE);
        let fields = texture(&self.device, MTLPixelFormat::BGRA8Unorm, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).ok()?;
        replace(&fields, w, h, &made.texels);
        if self.log {
            eprintln!("bridge: font {key:016x} {width}x{height}: distance fields {w}x{h}, fill {:.2?}, outline {:.2?} {:.2} texels wide", made.fill, made.outline, made.outline_width);
        }
        let look = FontLook { fields, fill: made.fill, outline: made.outline };
        self.fonts.insert(key, FontMaking::Ready(look.clone()));
        Some(look)
    }

    /// A surface's texels into its current copy, unless already there (see `texture`).
    fn upload(&mut self, t: TextureSource) {
        let (w, h) = (t.width.max(1) as usize, t.height.max(1) as usize);
        let masks = [t.format[4], t.format[5], t.format[6], t.format[7]];
        let frames = self.frames;
        if let Some(e) = self.textures.get(&t.surface) {
            if !e.stale && (e.width, e.height, e.masks) == (w, h, masks) {
                return;
            }
        }
        // Guest memory as it is now.
        let now = guest_texels(&t);
        let entry = self.textures.entry(t.surface).or_insert_with(|| TextureCopies { width: w, height: h, masks, alpha: masks[3] != 0, copies: Vec::new(), current: 0, stale: true, upscaled: None, changed_at: frames, font: None, font_key: None });
        if (entry.width, entry.height, entry.masks) != (w, h, masks) {
            *entry = TextureCopies { width: w, height: h, masks, alpha: masks[3] != 0, copies: Vec::new(), current: 0, stale: true, upscaled: None, changed_at: frames, font: None, font_key: None };
        }
        entry.stale = false;
        if entry.copies.get(entry.current).is_some_and(|c| c.held == now) {
            return;
        }
        entry.upscaled = None;
        entry.font = None;
        entry.font_key = None;
        entry.changed_at = frames;
        // A copy the GPU has finished with (the current one too), else a new one.
        let index = match entry.copies.iter().position(TextureCopy::free) {
            Some(i) => i,
            None => {
                let texture = texture(&self.device, MTLPixelFormat::BGRA8Unorm, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).expect("Direct3D on Metal: no texture");
                entry.copies.push(TextureCopy { texture, held: Vec::new(), used: None });
                entry.copies.len() - 1
            }
        };
        let table = self.texel_tables.entry(masks).or_insert_with(|| (0..=u16::MAX as u32).map(|p| convert_texel(p, masks)).collect());
        let count = entry.copies.len();
        let copy = &mut entry.copies[index];
        // Runs of changed rows, each uploaded as one rectangle as wide as its changed columns.
        let changed = |y: usize| copy.held.is_empty() || copy.held[y * w..(y + 1) * w] != now[y * w..(y + 1) * w];
        let mut texels = Vec::new();
        let mut uploaded = 0;
        let mut y = 0;
        while y < h {
            if !changed(y) {
                y += 1;
                continue;
            }
            let start = y;
            while y < h && changed(y) {
                y += 1;
            }
            let (mut x0, mut x1) = (0, w);
            if !copy.held.is_empty() {
                let differs = |x: usize| (start..y).any(|r| copy.held[r * w + x] != now[r * w + x]);
                x0 = (0..w).find(|&x| differs(x)).unwrap_or(0);
                x1 = (x0..w).rev().find(|&x| differs(x)).map_or(w, |x| x + 1);
            }
            texels.clear();
            for r in start..y {
                texels.extend(now[r * w + x0..r * w + x1].iter().map(|&p| table[p as usize]));
            }
            replace_rect(&copy.texture, (x0, start), (x1 - x0, y - start), &texels);
            uploaded += texels.len();
        }
        if self.log {
            eprintln!("bridge: texture {:#x} {w}x{h} copy {index} of {} uploaded {} texels", t.surface, count, uploaded);
        }
        copy.held = now;
        entry.current = index;
    }

    /// The next `lock` is the location's interface pass after the 3D (empty_locks.rs).
    pub fn next_lock_is_interface(&mut self) {
        self.interface_next = true;
    }

    /// The next `lock` is the location's background pass before the 3D: it writes the whole
    /// picture, so a twin that only lags behind memory (`Target::lagging`) needs no shrink.
    pub fn next_lock_is_background(&mut self) {
        self.background_next = true;
    }

    /// Lock of a surface: if it has a twin (or is the Z-buffer) that the GPU drew into since,
    /// guest memory gets the shrunk picture first; then its memory is kept, for `unlock`.
    pub fn lock(&mut self, surface: Mem, depth: Option<Mem>) {
        let interface = std::mem::take(&mut self.interface_next);
        let background = std::mem::take(&mut self.background_next);
        self.overlay_locked.remove(&surface.surface);
        let is_depth = depth.is_some_and(|d| d.surface == surface.surface);
        let index = self.target_index(surface.surface);
        if index.is_none() && !is_depth {
            return;
        }
        if !is_depth && !interface {
            // Another write into a twin after the interface pass (a Lock: the console, a fade).
            self.drop_interface_layer();
        }
        let drew = index.is_some_and(|i| self.targets[i].newer);
        // Any other Lock of a twin that lags behind memory (an interface painted over it
        // without a read-back) gets the picture first, as one the GPU drew into.
        let color_newer = drew || index.is_some_and(|i| self.targets[i].lagging && !background);
        // The location's interface pass after the 3D: the game only writes over the picture
        // (the lock study), so it is not shrunk into memory; memory keeps the background it
        // wrote before the 3D, with `MARK` flipped so that any write counts, and the Unlock
        // paints the written pixels over the twin (`paint_pixels`, overlay).
        let overlay = interface && drew && !is_depth && !crate::state().original_interface_lock && crate::state().study_lock_fill.is_none();
        if self.log {
            eprintln!("bridge: lock {:#x}{} newer {} depth_newer {}", surface.surface, if is_depth { " (Z)" } else { "" }, color_newer, self.depth_newer);
        }
        let skip_depth_shrink = !crate::state().original_depth_lock;
        if overlay {
            let i = index.expect("colour Lock");
            SHADOWS.lock().unwrap().clear();
            xor_picture(surface.pixels, surface.pitch, MARK);
            let t = &mut self.targets[i];
            t.marked.fill(true);
            t.interface = true;
            t.newer = false;
            t.lagging = true;
            self.overlay_locked.insert(surface.surface);
        } else if color_newer || (is_depth && self.depth_newer) {
            if is_depth && skip_depth_shrink {
                // The game writes every depth at this Lock (the lock study: all 307,200 at every
                // Z-buffer Lock), so nothing is read back: every depth is painted at the Unlock
                // (`depth_repaint`, and all blocks mixed), also where memory happens to equal it.
                self.depth_mixed.fill(true);
                self.depth_newer = false;
                self.depth_repaint = true;
            } else {
                // Shrink the locked twin's colour (or any twin, for the Z-buffer) and the depths
                // (a colour Lock leaves the depths to the next Z-buffer Lock unless the original
                // way is asked for).
                let color = index.or(if self.targets.is_empty() { None } else { Some(0) });
                self.shrink_into_memory(color.map(|i| (i, if is_depth { None } else { Some(surface) })), depth.filter(|_| !skip_depth_shrink || is_depth));
                if let (Some(fill), false, Some(_)) = (crate::state().study_lock_fill, is_depth, index) {
                    write_picture(surface.pixels, surface.pitch, &vec![fill; cols() * H]);
                    self.studied.insert(surface.surface);
                }
            }
        }
        if let Some(exact) = self.exact_depth.as_ref().filter(|_| is_depth) {
            write_picture(surface.pixels, surface.pitch, exact);
        }
        if let (Some(fill), true) = (crate::state().study_depth_fill, is_depth && self.exact_depth.is_none()) {
            write_picture(surface.pixels, surface.pitch, &vec![fill; cols() * H]);
            self.studied.insert(surface.surface);
        }
        self.locked.insert(surface.surface, read_surface(surface.pixels, surface.pitch));
    }

    /// `measure_zbuffer_depths` (f_0040bba0) starts or ends (depth_calibration.rs). It draws
    /// 256×256 triangles of one pixel, each with a corner exactly on a pixel's centre, and
    /// reads the Z-buffer back into the table that turns the backgrounds' depths into Z values.
    /// The shrink takes each game pixel's depth from the twin pixel nearest its centre, which
    /// at most window sizes lies just outside such a tiny triangle: the table got a neighbour's
    /// or the cleared depth, the backgrounds were written too far away, and the characters
    /// showed in front of scenery that should hide them (seen at 2.84 times 640×480). So while
    /// it runs, its triangles also go into a 640×480 Z-buffer on the CPU, rasterized as
    /// Direct3D 6 does, and its `Lock` reads that one. Afterwards every depth is painted again
    /// at the next `Unlock` of the Z-buffer (`depth_mixed`), so the twin follows guest memory.
    pub fn exact_depth(&mut self, on: bool) {
        self.exact_depth = on.then(|| vec![u16::MAX; cols() * H]);
        if !on {
            self.depth_mixed.fill(true);
        }
    }

    /// One triangle into `exact_depth`, as Direct3D 6 rasterizes it: pixel centres at whole
    /// coordinates, the top-left fill rule (a centre exactly on an edge belongs to the
    /// triangle if the edge is a top or a left one), depth interpolated linearly in screen
    /// space and stored as the GPU stores it (16 bits), with the depth test `function`.
    fn exact_depth_triangle(&mut self, v: [Vertex; 3], function: u32, write: bool) {
        if let Some(exact) = self.exact_depth.as_mut() {
            exact_triangle(exact, v, function, write);
        }
    }

    /// Unlock of a surface that isn't a screen (a texture): uploaded again when next used, into
    /// a copy the GPU is done with, only what changed (`TextureCopies`).
    pub fn texture_rewritten(&mut self, surface: u32) {
        if let Some(t) = self.textures.get_mut(&surface) {
            t.stale = true;
        }
    }

    /// A surface released: its textures go.
    pub fn forget_texture(&mut self, surface: u32) {
        self.textures.remove(&surface);
    }

    /// Unlock: what the game changed goes into the twin. A texture's surface is uploaded again
    /// the next time it is used.
    pub fn unlock(&mut self, surface: Mem, target: Mem, depth: Option<Mem>) {
        if let Some(t) = self.textures.get_mut(&surface.surface) {
            t.stale = true;
        }
        let overlay = self.overlay_locked.remove(&surface.surface);
        self.shadows.clear();
        if overlay {
            std::mem::swap(&mut self.shadows, &mut *SHADOWS.lock().unwrap());
        }
        let Some(before) = self.locked.remove(&surface.surface) else { return };
        let after = read_surface(surface.pixels, surface.pitch);
        if self.studied.remove(&surface.surface) {
            study(self.frames, surface.surface, &before, &after);
        }
        if self.log {
            let changed = after.iter().zip(&before).filter(|(a, b)| a != b).count();
            let rows = after.chunks_exact(cols()).zip(before.chunks_exact(cols())).filter(|(a, b)| a != b).count();
            eprintln!("bridge: unlock {:#x} changed {changed} rows {rows}", surface.surface);
        }
        // A Z-buffer Lock that skipped its shrink has memory holding last frame's depths, so
        // "unchanged" says nothing about the twin: paint every depth.
        let repaint = depth.is_some_and(|d| d.surface == surface.surface) && std::mem::take(&mut self.depth_repaint);
        if after == before && !repaint {
            return;
        }
        if depth.is_some_and(|d| d.surface == surface.surface) {
            let encoder = self.encoder(target, depth);
            self.paint_depths(&encoder, &after, Some(&before), repaint);
        } else if self.target_index(surface.surface).is_some() {
            let encoder = self.encoder(surface, depth);
            let index = self.target_index(surface.surface).expect("target");
            let needed = self.paint_pixels(&encoder, index, &after, Some(&before), overlay);
            if self.log {
                eprintln!("bridge: painted {needed} pixels the twin did not show yet");
            }
        }
    }

    /// Shrinks twins into guest memory: target `index`'s colour (into `color`'s memory, if
    /// given) and the depths (into `depth`, if the GPU drew depths since). Waits for the GPU.
    fn shrink_into_memory(&mut self, index: Option<(usize, Option<Mem>)>, depth: Option<Mem>) {
        let Some((index, color)) = index else { return };
        self.end_pass();
        let want_depth = depth.is_some() && self.depth_newer;
        let commands = self.encode_shrink(index, want_depth);
        commands.commit();
        self.committed("shrink", &commands);
        let waiting = std::time::Instant::now();
        // SAFETY: waits until the GPU is done; then the shared textures hold the result.
        unsafe { commands.waitUntilCompleted() };
        self.timing.2 += waiting.elapsed();
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: cols(), height: H, depth: 1 } };
        if let Some(m) = color {
            let pixels = read_shrunk_color(&self.shrunk_color);
            write_picture(m.pixels, m.pitch, &pixels);
            self.targets[index].newer = false;
            self.targets[index].lagging = false;
            self.targets[index].interface = true;
            self.targets[index].marked.fill(true);
        }
        if let Some(d) = depth.filter(|_| want_depth) {
            let mut z = vec![[0f32; 2]; cols() * H];
            // SAFETY: a 640x480 RG32Float texture into 640x480 pairs of floats.
            unsafe { self.shrunk_depth.getBytes_bytesPerRow_fromRegion_mipmapLevel(NonNull::new(z.as_mut_ptr().cast()).unwrap(), cols() * 8, region, 0) };
            let depths: Vec<u16> = z.iter().map(|&[v, _]| (v.clamp(0.0, 1.0) * 65535.0).round() as u16).collect();
            for (m, [_, spread]) in self.depth_mixed.iter_mut().zip(&z) {
                *m = *spread > 0.0;
            }
            write_picture(d.pixels, d.pitch, &depths);
            self.depth_newer = false;
        }
    }

    /// Encodes the shrink of target `index`'s twin into `shrunk_color`, and the depths into
    /// `shrunk_depth` if `depths` (both 640×480, shared with the CPU); not committed.
    fn encode_shrink(&self, index: usize, depths: bool) -> CommandBuffer {
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachments 0 (and 1) exist; the textures are live.
        unsafe {
            let textures: &[&Texture] = if depths { &[&self.shrunk_color, &self.shrunk_depth] } else { &[&self.shrunk_color] };
            for (i, t) in textures.iter().enumerate() {
                let a = pass.colorAttachments().objectAtIndexedSubscript(i);
                a.setTexture(Some(t));
                a.setLoadAction(MTLLoadAction::DontCare);
                a.setStoreAction(MTLStoreAction::Store);
            }
        }
        let commands = self.queue.commandBuffer().expect("Direct3D on Metal: no command buffer");
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass).expect("Direct3D on Metal: no render pass");
        encoder.setRenderPipelineState(if depths { &self.shrink } else { &self.shrink_color });
        // SAFETY: textures 0 and 1 and buffer 0 as the shader declares them.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&self.targets[index].color), 0);
            if depths {
                encoder.setFragmentTexture_atIndex(Some(&self.depth), 1);
            }
            let fit = self.fit();
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), 16, 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.endEncoding();
        commands
    }

    /// Guest memory of `surface` gets its twin's picture if the GPU drew since (for saving
    /// screens and hashes).
    pub fn sync(&mut self, surface: Mem) {
        if let Some(i) = self.target_index(surface.surface).filter(|&i| self.targets[i].newer || self.targets[i].lagging) {
            self.shrink_into_memory(Some((i, Some(surface))), None);
        }
    }

    /// Saves `surface`'s twin, at full resolution, as a 24-bit BMP (`--save-screens`).
    pub fn save_twin(&mut self, surface: u32, path: &std::path::Path) -> std::io::Result<()> {
        self.end_pass();
        let Some(i) = self.target_index(surface) else { return Ok(()) };
        let source = self.targets[i].color.clone();
        let (w, h) = (source.width(), source.height());
        let copy = texture(&self.device, MTLPixelFormat::BGRA8Unorm, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).map_err(std::io::Error::other)?;
        let commands = self.queue.commandBuffer().expect("Direct3D on Metal: no command buffer");
        let blit = commands.blitCommandEncoder().expect("Direct3D on Metal: no blit encoder");
        // SAFETY: same size and format; then wait and read the shared copy (rows of w*4 bytes).
        let mut bgra = vec![0u8; w * h * 4];
        unsafe {
            blit.copyFromTexture_toTexture(&source, &copy);
            blit.endEncoding();
            commands.commit();
            commands.waitUntilCompleted();
            let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
            copy.getBytes_bytesPerRow_fromRegion_mipmapLevel(NonNull::new(bgra.as_mut_ptr().cast()).unwrap(), w * 4, region, 0);
        }
        // With a fixed `--metal-scale` and a render scale the twin is smaller than the output:
        // the window's final upscale of it too (`frame_N_shown.bmp`, render_scale.rs).
        if let Some(s) = self.fixed_scale {
            let s = s.clamp(1.0, 8.0);
            let (width, height) = ((crate::widescreen::active() as f32 * s).round() as usize, (H as f32 * s).round() as usize);
            if height != h {
                let columns = crate::display::Columns { width: (crate::widescreen::active() as usize).min(cols()), of: cols() };
                let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().replacen("_full", "_shown", 1));
                crate::display::save_shown(&path.with_file_name(name), &copy, columns, self.saved_interface.as_deref(), width, height);
            }
        }
        let row = (w * 3 + 3) & !3;
        let mut out = Vec::with_capacity(54 + row * h);
        out.extend_from_slice(b"BM");
        for v in [54 + row * h, 0, 54, 40, w, h] {
            out.extend_from_slice(&(v as u32).to_le_bytes());
        }
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        for v in [0u32, (row * h) as u32, 2835, 2835, 0, 0] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for y in (0..h).rev() {
            let start = out.len();
            for x in 0..w {
                out.extend_from_slice(&bgra[(y * w + x) * 4..(y * w + x) * 4 + 3]);
            }
            out.resize(start + row, 0);
        }
        std::fs::write(path, out)
    }

    /// Flip: ddraw.rs has swapped the front and back surfaces' memory; the twins swap the same
    /// way, and the front one goes to the window. Then the resolution follows the window.
    pub fn flip(&mut self, front: Mem, back: Mem, depth: Option<Mem>) {
        if let Some(dump) = self.texture_dump.as_mut() {
            dump.flipped();
        }
        if self.log {
            eprintln!("bridge: flip front {:#x} back {:#x}", front.surface, back.surface);
        }
        self.end_pass();
        let (f, b) = (self.target_index(front.surface), self.target_index(back.surface));
        match (f, b) {
            (Some(f), Some(b)) => {
                self.targets[f].surface = back.surface;
                self.targets[b].surface = front.surface;
            }
            (None, Some(b)) => self.targets[b].surface = front.surface,
            (Some(f), None) => self.targets[f].surface = back.surface,
            (None, None) => {}
        }
        // The back twin starts a new frame: the location's background comes first again.
        if let Some(b) = self.target_index(back.surface) {
            self.targets[b].interface = false;
        }
        // The front twin (made from memory if the GPU never drew into it: the game's own picture).
        if self.target_index(front.surface).is_none() {
            let _ = self.encoder(front, depth);
            self.end_pass();
        }
        let i = self.target_index(front.surface).expect("front twin");
        let source = self.targets[i].color.clone();
        let (w, h) = (source.width(), source.height());
        // A copy the window no longer reads (all its frames done), or a new one: the game never
        // waits for the window. At most 4 are kept; a dropped one lives on while the window's
        // command buffers still hold it.
        let metal = crate::display::metal().expect("Metal");
        // SAFETY: reading a shared event's value.
        let done = unsafe { metal.done.signaledValue() };
        self.shown.retain(|(t, _)| (t.width(), t.height()) == (w, h));
        let shown = match self.shown.iter().position(|&(_, frame)| frame <= done) {
            Some(i) => self.shown.swap_remove(i).0,
            None => {
                self.shown_made += 1;
                if self.shown.len() >= 4 {
                    self.shown.remove(0);
                }
                texture(&self.device, MTLPixelFormat::BGRA8Unorm, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Private).expect("Direct3D on Metal: no texture")
            }
        };
        self.frames += 1;
        let frame = self.frames;
        self.shown.push((shown.clone(), frame));
        let commands = self.queue.commandBuffer().expect("Direct3D on Metal: no command buffer");
        let blit = commands.blitCommandEncoder().expect("Direct3D on Metal: no blit encoder");
        // SAFETY: same size and format.
        unsafe { blit.copyFromTexture_toTexture(&source, &shown) };
        blit.endEncoding();
        commands.encodeSignalEvent_value(ProtocolObject::from_ref(&*metal.ready), frame);
        commands.commit();
        self.committed("flip", &commands);
        self.log_timing();
        // The frame uses the first `active()` of the twin's columns (widescreen.rs).
        let columns = crate::display::Columns { width: (crate::widescreen::active() as usize).min(cols()), of: cols() };
        let interface = self.interface_on.then(|| std::mem::replace(&mut self.interface_layer, vec![0; cols() * H]));
        self.interface_on = false;
        self.saved_interface = interface.clone().filter(|_| crate::state().save_screens.is_some());
        crate::display::submit_texture(shown, frame, columns, interface);
        self.follow_window(front, back, depth);
        self.follow_power(front, back, depth);
    }

    /// Low Power Mode (vsync.rs) turned on or off: the renderer is made again, without
    /// multisampling and with the sharp filter while it is on (about half the GPU's work at
    /// 60 Hz), as asked otherwise.
    /// Multisampling is part of the pipelines, so everything is made again; the twins are shrunk
    /// into guest memory first and made again from it, as for a new window size. The frame
    /// count and the window's copies carry over (the window's events count on them).
    fn follow_power(&mut self, front: Mem, back: Mem, depth: Option<Mem>) {
        let low = crate::vsync::low_power_active();
        if low == self.low_power {
            return;
        }
        let (affine, samples, filter) = self.asked;
        let (samples, filter) = if low { (1, Filter::Sharp) } else { (samples, filter) };
        let mut next = match Renderer::new(affine, self.fixed_scale, samples, filter) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("gorky17: warning: Direct3D on Metal for Low Power Mode: {e}; unchanged");
                self.low_power = low;
                return;
            }
        };
        self.shrink_twins(front, back, depth);
        next.asked = self.asked;
        next.low_power = low;
        next.size = self.size;
        next.depth = depth_texture(&next.device, next.size, next.samples).expect("Direct3D on Metal: no depth texture");
        next.frames = self.frames;
        next.shown_made = self.shown_made;
        next.shown = std::mem::take(&mut self.shown);
        next.timing = std::mem::replace(&mut self.timing, (Vec::new(), None, std::time::Duration::ZERO));
        next.exact_depth = self.exact_depth.take();
        *self = next;
        eprintln!("gorky17: Direct3D on Metal: {}", if low { "Low Power Mode: no multisampling, sharp filter" } else { "Low Power Mode off: settings as asked" });
    }

    /// Shrinks the front and back twins (and the depths) into guest memory where the GPU drew,
    /// before the twins are dropped and made again from memory.
    fn shrink_twins(&mut self, front: Mem, back: Mem, depth: Option<Mem>) {
        for m in [front, back] {
            if let Some(i) = self.target_index(m.surface) {
                let d = if self.depth_newer { depth } else { None };
                if self.targets[i].newer || self.targets[i].lagging || d.is_some() {
                    self.shrink_into_memory(Some((i, Some(m))), d);
                }
            }
        }
    }

    /// A new size if the window's picture has one: twins are shrunk into memory where the GPU
    /// drew, then dropped and made again from memory at the new size.
    fn follow_window(&mut self, front: Mem, back: Mem, depth: Option<Mem>) {
        let wanted = wanted_size(self.fixed_scale);
        if wanted == self.size {
            return;
        }
        self.shrink_twins(front, back, depth);
        self.targets.clear();
        self.size = wanted;
        self.depth = depth_texture(&self.device, wanted, self.samples).expect("Direct3D on Metal: no depth texture");
        self.depth_ready = false;
        self.depth_mixed.fill(false);
        eprintln!("gorky17: Direct3D on Metal: now {}x{}", wanted.0, wanted.1);
    }

    /// The twins are smaller than the window's picture (render scale): the interface goes to the
    /// window as a layer at its own resolution as well (`interface_layer`).
    fn layer_wanted(&self) -> bool {
        (self.size.1 as u32) < output_height(self.fixed_scale)
    }

    /// Something is written into a twin after the interface pass (a draw, a clear, a stretch, a
    /// Lock): the layer would lie over it, so this frame shows the twin's own copy of the
    /// interface, in the right order.
    fn drop_interface_layer(&mut self) {
        if self.interface_on {
            self.interface_on = false;
            self.interface_layer.fill(0);
        }
    }

    /// The game's writes of the interface pass (`changed`, over the rows `y0..y1`) into the layer,
    /// but for the carried item's shadow (`shadow_alpha`: the twin shows it, darkened).
    fn fill_interface_layer(&mut self, changed: &[u8], pixels: &[u16], before: &[u16], (y0, y1): (usize, usize)) {
        let total = cols() * H;
        if self.interface_layer.len() != total {
            self.interface_layer = vec![0; total];
        }
        let end = (crate::widescreen::active() as usize).min(cols());
        for y in y0..y1 {
            let o = y * cols();
            for (x, ((layer, &c), &p)) in self.interface_layer[o..o + end].iter_mut().zip(&changed[o..o + end]).zip(&pixels[o..o + end]).enumerate() {
                if c != 0 && !(shadowed(&self.shadows, x, y) && shadow_alpha(before[o + x], p) != 0) {
                    *layer = 0xff00_0000 | widen565(p);
                }
            }
        }
        self.interface_on = true;
    }
}

/// The carried item's soft shadow (`sprite_shadow_draw`, `f_0041bdb0`) reads the pixels under
/// the item and darkens each channel to ½, ⅝ or ¾ (shifts and masks of RGB 565). In the write-only
/// interface Lock memory holds the background without the 3D picture, so its result is not what
/// the screen should show: such a pixel is drawn as black of this alpha (255 × (1 − factor))
/// over the twin instead, darkening the GPU's picture as much. 0: `after` is no such darkening of
/// `before` (a colour the game drew). Asked only inside the rectangles the shadow was drawn in
/// (`shadow_drawn`); a colour drawn there over it that happens to equal one counts as shadow.
fn shadow_alpha(before: u16, after: u16) -> u32 {
    let half = (before >> 1) & 0x7bef;
    if after == half {
        128
    } else if after == half + ((before >> 3) & 0x18e3) {
        96
    } else if after == half + ((before >> 2) & 0x39e7) {
        64
    } else {
        0
    }
}

/// The twins' size: the window's picture rectangle (at least 640×480, at most 8 times it), or
/// 640×480 times a fixed scale; then lowered by the render scale (render_scale.rs: the window
/// upscales the twins to the rectangle, display.rs).
fn wanted_size(fixed_scale: Option<f32>) -> (u32, u32) {
    let output = output_height(fixed_scale);
    let h = crate::render_scale::internal_height(output, fixed_scale.is_some(), crate::vsync::low_power_active());
    if let (Some(s), true) = (fixed_scale, h == output) {
        return ((cols() as f32 * s.clamp(1.0, 8.0)).round() as u32, output);
    }
    // The window's picture shows the frame's width (640 in a window); the twins cover all the
    // surfaces' columns at the same scale (widescreen.rs).
    ((cols() as f64 * h as f64 / H as f64).round() as u32, h)
}

/// The height of the picture's rectangle the twins are shown in: the window's (at least 480, at
/// most 8 times it), or 480 times a fixed scale.
fn output_height(fixed_scale: Option<f32>) -> u32 {
    match fixed_scale {
        Some(s) => (H as f32 * s.clamp(1.0, 8.0)).round() as u32,
        None => crate::display::PICTURE_HEIGHT.load(std::sync::atomic::Ordering::Relaxed).clamp(H as u32, 8 * H as u32),
    }
}

/// Metal's primitive and the index list for a Direct3D primitive type; fans (which Metal
/// doesn't have) become triangle lists. None: a type we don't draw, or an index out of range.
pub(crate) fn primitive(kind: u32, vertices: usize, indices: Option<&[u16]>) -> Option<(MTLPrimitiveType, Option<Vec<u16>>)> {
    if indices.is_some_and(|i| i.iter().any(|&v| v as usize >= vertices)) {
        return None;
    }
    let p = match kind {
        1 => MTLPrimitiveType::Point,
        2 => MTLPrimitiveType::Line,
        3 => MTLPrimitiveType::LineStrip,
        4 => MTLPrimitiveType::Triangle,
        5 => MTLPrimitiveType::TriangleStrip,
        6 => {
            let at = |n: usize| indices.map_or(n as u16, |i| i[n]);
            let n = indices.map_or(vertices, |i| i.len());
            let list = (1..n.saturating_sub(1)).flat_map(|k| [at(0), at(k), at(k + 1)]).collect();
            return Some((MTLPrimitiveType::Triangle, Some(list)));
        }
        _ => return None,
    };
    Some((p, indices.map(|i| i.to_vec())))
}

fn blend_factor(f: u32) -> MTLBlendFactor {
    match f {
        1 => MTLBlendFactor::Zero,
        3 => MTLBlendFactor::SourceColor,
        4 => MTLBlendFactor::OneMinusSourceColor,
        5 => MTLBlendFactor::SourceAlpha,
        6 => MTLBlendFactor::OneMinusSourceAlpha,
        7 => MTLBlendFactor::DestinationAlpha,
        8 => MTLBlendFactor::OneMinusDestinationAlpha,
        9 => MTLBlendFactor::DestinationColor,
        10 => MTLBlendFactor::OneMinusDestinationColor,
        11 => MTLBlendFactor::SourceAlphaSaturated,
        _ => MTLBlendFactor::One,
    }
}

/// RGB 565 to 0x00RRGGBB.
/// The first changed row and the one after the last, or None if none changed.
/// `--study-lock-fill`: one line per studied Lock/Unlock: the frame, the screen, the surface,
/// how many pixels the game wrote (different from the fill), their rectangle and a hash of
/// their places and values. Two runs with different fills give the same lines where the game
/// only writes; where it reads the pixels under it (blending), the hashes differ.
fn study(frame: u64, surface: u32, fill: &[u16], after: &[u16]) {
    static LOCKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let lock = LOCKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (mut n, mut hash, mut rect) = (0usize, 0xcbf2_9ce4_8422_2325u64, [usize::MAX, usize::MAX, 0, 0]);
    let cols = cols();
    for (i, (&a, &b)) in after.iter().zip(fill).enumerate() {
        if a != b {
            n += 1;
            for byte in (i as u32).to_le_bytes().into_iter().chain(a.to_le_bytes()) {
                hash = (hash ^ byte as u64).wrapping_mul(0x100_0000_01b3);
            }
            let (x, y) = (i % cols, i / cols);
            rect = [rect[0].min(x), rect[1].min(y), rect[2].max(x + 1), rect[3].max(y + 1)];
        }
    }
    eprintln!("gorky17: study: frame {frame} screen {} surface {surface:#x} written {n} rect {},{},{},{} hash {hash:016x}", CURRENT_SCREEN.get(), rect[0], rect[1], rect[2], rect[3]);
    if let Some(dir) = crate::state().study_lock_dump.as_ref().filter(|_| frame % 100 == 0) {
        let bytes: Vec<u8> = after.iter().flat_map(|p| p.to_le_bytes()).collect();
        let path = dir.join(format!("frame-{frame:05}-lock-{lock:05}-surface-{surface:x}-{cols}.raw"));
        if let Err(e) = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&path, bytes)) {
            eprintln!("gorky17: study: cannot write {}: {e}", path.display());
        }
    }
}

/// The pixels `x1..x2` of row `y` whose centre passes all three edge tests a·x + b·y + c >=
/// −margin (`drawn_over_triangle`), as a run `lo..hi`, None if none. Each test is linear in x,
/// so the pixels that pass all three are one run: its ends are worked out from the edges, then
/// moved to where the per-pixel test agrees (the division rounds differently), so the run is
/// exactly the pixels that pass it, without testing every pixel of the rectangle (that took about
/// 9% of the game thread in a location).
fn covered_run(edges: &[(f32, f32, f32); 3], margin: f32, y: f32, x1: usize, x2: usize) -> Option<(usize, usize)> {
    if x1 >= x2 {
        return None;
    }
    let inside = |x: usize| edges.iter().all(|&(a, b, c)| a * x as f32 + b * y + c >= -margin);
    let (mut lo, mut hi) = (x1 as f32, (x2 - 1) as f32);
    for &(a, b, c) in edges {
        let at = (-margin - b * y - c) / a;
        if a > 0.0 {
            lo = lo.max(at.floor());
        } else if a < 0.0 {
            hi = hi.min(at.ceil());
        } else if b * y + c < -margin {
            return None;
        }
    }
    if !(lo <= hi + 1.0) {
        // Clearly empty (more than a pixel apart; NaN too): the run's ends are within a pixel
        // of the edges' answer, so nothing can pass.
        return None;
    }
    // The run lies within a pixel of [lo, hi]: test the few pixels there.
    let lo_start = (lo - 1.0).max(x1 as f32) as usize;
    let hi_end = ((hi + 1.0).max(x1 as f32) as usize).min(x2 - 1);
    let first = (lo_start..=hi_end).find(|&x| inside(x))?;
    let mut last = hi_end;
    while last > first && !inside(last) {
        last -= 1;
    }
    Some((first, last + 1))
}

fn changed_rows(after: &[u16], before: &[u16]) -> Option<(usize, usize)> {
    let differs = |y: &usize| after[y * cols()..(y + 1) * cols()] != before[y * cols()..(y + 1) * cols()];
    let y0 = (0..H).find(differs)?;
    let y1 = (y0..H).rev().find(differs).expect("a changed row") + 1;
    Some((y0, y1))
}

/// A 640×480 mask (0 or 1 per pixel) grown by `r` pixels in every direction (a square around
/// each set pixel). Only rows `y0..y1` may be set; the result is set at most `r` rows beyond.
#[cfg(test)]
fn grow(mask: &[u8], r: usize, rows: (usize, usize)) -> Vec<u8> {
    let (mut across, mut out) = (Vec::new(), Vec::new());
    grow_into(mask, r, rows, &mut across, &mut out);
    out
}

/// `grow` into `out` (all of it written) with `across` as the middle step's buffer, both kept by
/// the caller so that they are not made again every time.
fn grow_into(mask: &[u8], r: usize, (y0, y1): (usize, usize), across: &mut Vec<u8>, out: &mut Vec<u8>) {
    // Across: each row's set pixels spread r to the left and right (a running count over a
    // window of 2r + 1). Only rows y0..y1 are written and read.
    if across.len() != cols() * H {
        across.resize(cols() * H, 0);
    }
    // Rows without a set pixel are skipped (`any`): `across` holds stale data there.
    let mut any = [false; H];
    for y in y0..y1 {
        let (line, row) = (&mask[y * cols()..(y + 1) * cols()], &mut across[y * cols()..(y + 1) * cols()]);
        if !line.iter().any(|&v| v != 0) {
            continue;
        }
        any[y] = true;
        // Each pixel is the OR of the line's pixels within r on either side: shifted copies
        // ORed together (bytes of 0 or 1), which the compiler turns into vector operations.
        row.copy_from_slice(line);
        for k in 1..=r.min(cols() - 1) {
            for (o, v) in row[..cols() - k].iter_mut().zip(&line[k..]) {
                *o |= v;
            }
            for (o, v) in row[k..].iter_mut().zip(&line[..cols() - k]) {
                *o |= v;
            }
        }
    }
    // Down: each output row is the OR of the rows within r above and below.
    out.clear();
    out.resize(cols() * H, 0);
    for y in y0.saturating_sub(r)..(y1 + r).min(H) {
        let row = &mut out[y * cols()..(y + 1) * cols()];
        for source in y.saturating_sub(r).max(y0)..(y + r + 1).min(y1) {
            if !any[source] {
                continue;
            }
            for (o, a) in row.iter_mut().zip(&across[source * cols()..(source + 1) * cols()]) {
                *o |= a;
            }
        }
    }
}

pub fn widen565(p: u16) -> u32 {
    let (r, g, b) = ((p >> 11) as u32 & 31, (p >> 5) as u32 & 63, p as u32 & 31);
    (r << 3 | r >> 2) << 16 | (g << 2 | g >> 4) << 8 | (b << 3 | b >> 2)
}

/// 0xAARRGGBB (a BGRA 8 texel read as a word) to RGB 565, rounded.
pub fn narrow565(v: u32) -> u16 {
    let (r, g, b) = ((v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff);
    (((r * 31 + 127) / 255) << 11 | ((g * 63 + 127) / 255) << 5 | ((b * 31 + 127) / 255)) as u16
}

/// A texture surface's 16-bit texels as they are in guest memory now.
fn guest_texels(t: &TextureSource) -> Vec<u16> {
    let (w, h) = (t.width.max(1) as usize, t.height.max(1) as usize);
    let mut texels = vec![0u16; w * h];
    for (y, row) in texels.chunks_exact_mut(w).enumerate() {
        // The surface's rows (made by ddraw.rs, pitch >= 2 × width).
        let Some(src) = GuestBuffer::at(t.pixels + y as u32 * t.pitch, 2 * w as u32) else { break };
        src.with(|src| {
            for (p, b) in row.iter_mut().zip(src.chunks_exact(2)) {
                *p = u16::from_le_bytes([b[0], b[1]]);
            }
        });
    }
    texels
}

/// A font texture's key in `Renderer::fonts`: the hash of its size and texels (0xAARRGGBB).
fn font_key(argb: &[u32], width: usize, height: usize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (width, height, argb).hash(&mut hasher);
    hasher.finish()
}

/// A 16-bit texel with channel masks (red, green, blue, alpha) to 0xAARRGGBB; no alpha mask:
/// opaque.
fn convert_texel(p: u32, masks: [u32; 4]) -> u32 {
    let channel = |mask: u32, missing: u32| {
        if mask == 0 {
            return missing;
        }
        let max = mask >> mask.trailing_zeros();
        ((p & mask) >> mask.trailing_zeros()) * 255 / max
    };
    channel(masks[3], 255) << 24 | channel(masks[0], 0) << 16 | channel(masks[1], 0) << 8 | channel(masks[2], 0)
}

fn texture(device: &ProtocolObject<dyn MTLDevice>, format: MTLPixelFormat, w: usize, h: usize, usage: MTLTextureUsage, storage: MTLStorageMode) -> Result<Texture, String> {
    // SAFETY: plain descriptor setters.
    unsafe {
        let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, w, h, false);
        d.setUsage(usage);
        d.setStorageMode(storage);
        if storage == MTLStorageMode::Shared {
            // Written or read by the CPU (uploads, MetalFX's input, the shrinks): without the GPU's
            // lossless compression, which the driver otherwise does on the CPU at every write and
            // read (about a tenth of a frame).
            d.setAllowGPUOptimizedContents(false);
        }
        device.newTextureWithDescriptor(&d).ok_or_else(|| format!("no {w}x{h} texture"))
    }
}

/// A BGRA 8 texture in GPU memory for `usage` and sampling, with a full set of mipmaps or none
/// (texture_upscale.rs).
pub(crate) fn private_texture(device: &ProtocolObject<dyn MTLDevice>, w: usize, h: usize, usage: MTLTextureUsage, mipmapped: bool) -> Result<Texture, String> {
    // SAFETY: plain descriptor setters.
    unsafe {
        let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::BGRA8Unorm, w, h, mipmapped);
        d.setUsage(usage | MTLTextureUsage::ShaderRead);
        d.setStorageMode(MTLStorageMode::Private);
        device.newTextureWithDescriptor(&d).ok_or_else(|| format!("no {w}x{h} texture"))
    }
}

/// A BGRA 8 texture the CPU writes or reads, for `usage` and sampling (texture_study.rs).
pub(crate) fn shared_texture(device: &ProtocolObject<dyn MTLDevice>, w: usize, h: usize, usage: MTLTextureUsage) -> Result<Texture, String> {
    texture(device, MTLPixelFormat::BGRA8Unorm, w, h, usage | MTLTextureUsage::ShaderRead, MTLStorageMode::Shared)
}

fn depth_texture(device: &ProtocolObject<dyn MTLDevice>, size: (u32, u32), samples: usize) -> Result<Texture, String> {
    if samples > 1 {
        return multisampled(device, MTLPixelFormat::Depth32Float, size, samples);
    }
    let (w, h) = (size.0 as usize, size.1 as usize);
    texture(device, MTLPixelFormat::Depth32Float, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private)
}

/// A multisampled texture the GPU draws into and reads (`samples` per pixel), in GPU memory.
fn multisampled(device: &ProtocolObject<dyn MTLDevice>, format: MTLPixelFormat, size: (u32, u32), samples: usize) -> Result<Texture, String> {
    // SAFETY: plain descriptor setters.
    unsafe {
        let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, size.0 as usize, size.1 as usize, false);
        d.setTextureType(MTLTextureType::MTLTextureType2DMultisample);
        d.setSampleCount(samples);
        d.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
        d.setStorageMode(MTLStorageMode::Private);
        device.newTextureWithDescriptor(&d).ok_or_else(|| format!("no {}x{} texture with {samples} samples", size.0, size.1))
    }
}

/// `texels` (BGRA 8, `size.0` × `size.1`) into `texture` at `origin`.
fn replace_rect(texture: &ProtocolObject<dyn MTLTexture>, origin: (usize, usize), size: (usize, usize), texels: &[u32]) {
    let region = MTLRegion { origin: MTLOrigin { x: origin.0, y: origin.1, z: 0 }, size: MTLSize { width: size.0, height: size.1, depth: 1 } };
    // SAFETY: `texels` holds size.0 × size.1 words, rows of size.0 × 4 bytes.
    unsafe { texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, NonNull::new(texels.as_ptr() as *mut _).unwrap(), size.0 * 4) };
}

fn replace(texture: &ProtocolObject<dyn MTLTexture>, w: usize, h: usize, texels: &[u32]) {
    let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
    // SAFETY: `texels` holds w*h words, rows of w*4 bytes.
    unsafe { texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, NonNull::new(texels.as_ptr() as *mut _).unwrap(), w * 4) };
}

/// A GPU buffer holding a copy of `values` (the GPU reads the copy later, the caller's data
/// may change).
fn buffer<T>(device: &ProtocolObject<dyn MTLDevice>, values: &[T]) -> Retained<ProtocolObject<dyn MTLBuffer>> {
    let bytes = std::mem::size_of_val(values).max(4);
    let dummy = 0u32;
    let pointer = if values.is_empty() { NonNull::from(&dummy).cast() } else { NonNull::new(values.as_ptr() as *mut std::ffi::c_void).unwrap() };
    // SAFETY: `bytes` readable bytes at `pointer`; shared storage.
    unsafe { device.newBufferWithBytes_length_options(pointer, bytes, MTLResourceOptions::MTLResourceStorageModeShared) }.expect("Direct3D on Metal: no buffer")
}

/// A finished shrink's colours (a 640×480 BGRA 8 texture shared with the CPU) as the game's
/// RGB 565, each value with its lowest red, green and blue bits flipped (MARK), so that any
/// write by the game shows at Unlock, even of the very colour the shrink gave: a
/// game pixel covers several twin pixels, and a leftover of an earlier frame among them
/// (a character's edge) moves their average by less than one RGB 565 step. Without
/// the mark, the background drawn over it compared equal and the leftover stayed
/// (dark lines, orange specks). The game sees colours one step off at most.
fn read_shrunk_color(texture: &ProtocolObject<dyn MTLTexture>) -> Vec<u16> {
    let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: cols(), height: H, depth: 1 } };
    let mut bgra = vec![0u32; cols() * H];
    // SAFETY: a 640x480 BGRA 8 texture into 640x480 words.
    unsafe { texture.getBytes_bytesPerRow_fromRegion_mipmapLevel(NonNull::new(bgra.as_mut_ptr().cast()).unwrap(), cols() * 4, region, 0) };
    bgra.iter().map(|&v| narrow565(v) ^ MARK).collect()
}

/// A surface's picture from guest memory, all `cols()` × 480 of it.
fn read_surface(pixels: u32, pitch: u32) -> Vec<u16> {
    crate::display::read_picture_sized(pixels, pitch, cols())
}

/// Writes a 640×480 16-bit picture into guest memory at `pixels`, `pitch` bytes per row.
fn write_picture(pixels: u32, pitch: u32, picture: &[u16]) {
    for (y, row) in picture.chunks_exact(cols()).enumerate() {
        // The surface's rows (made by ddraw.rs, pitch >= 2 × width).
        let Some(dst) = GuestBuffer::at(pixels + y as u32 * pitch, 2 * cols() as u32) else { return };
        dst.with_mut(|dst| {
            for (x, p) in row.iter().enumerate() {
                dst[2 * x..2 * x + 2].copy_from_slice(&p.to_le_bytes());
            }
        });
    }
}

/// Flips `mask` in every pixel of the 640×480 16-bit picture in guest memory at `pixels`.
fn xor_picture(pixels: u32, pitch: u32, mask: u16) {
    for y in 0..H {
        // The surface's rows (made by ddraw.rs, pitch >= 2 × width).
        let Some(row) = GuestBuffer::at(pixels + y as u32 * pitch, 2 * cols() as u32) else { return };
        row.with_mut(|row| {
            for p in row.chunks_exact_mut(2) {
                let v = u16::from_le_bytes([p[0], p[1]]) ^ mask;
                p.copy_from_slice(&v.to_le_bytes());
            }
        });
    }
}

/// `Renderer::exact_depth_triangle`'s work, on a 640×480 Z-buffer.
fn exact_triangle(exact: &mut [u16], v: [Vertex; 3], function: u32, write: bool) {
    let p = v.map(|v| (v.x as f64, v.y as f64, v.z as f64));
    let edge = |a: (f64, f64, f64), b: (f64, f64, f64), x: f64, y: f64| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
    let mut p = p;
    let mut area = edge(p[0], p[1], p[2].0, p[2].1);
    if area == 0.0 {
        return;
    }
    if area < 0.0 {
        p.swap(1, 2);
        area = -area;
    }
    // Interior where all three edge values are positive; an edge's own centres count if
    // the interior is below a horizontal edge (top) or right of the edge (left).
    let edges = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
    let top_left = edges.map(|(a, b)| (b.1 == a.1 && b.0 > a.0) || b.1 < a.1);
    let x0 = p.iter().map(|q| q.0).fold(f64::MAX, f64::min).ceil().max(0.0) as i32;
    let x1 = p.iter().map(|q| q.0).fold(f64::MIN, f64::max).floor().min(cols() as f64 - 1.0) as i32;
    let y0 = p.iter().map(|q| q.1).fold(f64::MAX, f64::min).ceil().max(0.0) as i32;
    let y1 = p.iter().map(|q| q.1).fold(f64::MIN, f64::max).floor().min(H as f64 - 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (fx, fy) = (x as f64, y as f64);
            let w = edges.map(|(a, b)| edge(a, b, fx, fy));
            if (0..3).any(|i| w[i] < 0.0 || (w[i] == 0.0 && !top_left[i])) {
                continue;
            }
            let z = (w[0] * p[0].2 + w[1] * p[1].2 + w[2] * p[2].2) / area;
            let value = (z.clamp(0.0, 1.0) * 65535.0).round() as u16;
            let i = y as usize * cols() + x as usize;
            let old = exact[i];
            let pass = match function {
                1 => false,
                2 => value < old,
                3 => value == old,
                4 => value <= old,
                5 => value > old,
                6 => value != old,
                7 => value >= old,
                _ => true,
            };
            if pass && write {
                exact[i] = value;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapped_vertex_keeps_its_triangles_plane() {
        let v = |x: f32, y: f32, u: f32, rhw: f32, diffuse: u32| Vertex { x, y, z: 0.5, rhw, diffuse, u, ..Default::default() };
        // The menu's left edge at 0.64: u 0 there, 1 at x 100.64; grey 0x80 to 0xff.
        let t = [v(0.64, 10.0, 0.0, 1.0, 0xff80_8080), v(100.64, 10.0, 1.0, 1.0, 0xffff_ffff), v(0.64, 110.0, 0.0, 1.0, 0xff80_8080)];
        let out = snap_triangles(&t, None, 640.0, 480.0, false).unwrap();
        assert_eq!(out[0].x, -0.5625);
        assert!((out[0].u + 1.2025 / 100.0).abs() < 1e-6, "{}", out[0].u);
        assert_eq!(out[1], t[1]);
        assert_eq!(out[0].diffuse, 0xff7e_7e7e); // 0x80 less 1.2 % of the way to 0xff
        // Perspective: 1/w stays linear, u is weighted by it.
        let p = [v(0.5, 0.0, 0.0, 1.0, 0), v(2.5, 0.0, 1.0, 0.5, 0), v(0.5, 10.0, 0.0, 1.0, 0)];
        let q = on_plane(&p, 1.5, 0.0, false).unwrap();
        assert!((q.rhw - 0.75).abs() < 1e-6 && (q.u - 0.25 / 0.75).abs() < 1e-6, "{q:?}");
        // Nothing near the edges: no copy.
        assert!(snap_triangles(&[v(10.0, 10.0, 0.0, 1.0, 0), v(20.0, 10.0, 0.0, 1.0, 0), v(10.0, 20.0, 0.0, 1.0, 0)], None, 640.0, 480.0, false).is_none());
    }

    #[test]
    fn geometry_ending_inside_the_edge_pixels_reaches_the_picture_border() {
        let at = |x: f32, y: f32| {
            let v = snap_to_picture_edge(Vertex { x, y, ..Default::default() }, 640.0, 480.0);
            (v.x, v.y)
        };
        // The menu meshes' corners (0.64, 0.48) and (639.36, 479.52) go just past the outer border.
        assert_eq!(at(0.64, 0.48), (-0.5625, -0.5625));
        assert_eq!(at(639.36, 479.52), (639.5625, 479.5625));
        assert_eq!(at(638.7, -0.3), (639.5625, -0.5625));
        // 0 (the fade's quad from the corner) too: Direct3D covers pixel 0 from there.
        assert_eq!(at(0.0, 0.0), (-0.5625, -0.5625));
        // Other whole coordinates (on a centre), and anything further in, stay.
        assert_eq!(at(0.0, 240.0), (-0.5625, 240.0));
        assert_eq!(at(1.58, 2.5), (1.58, 2.5));
        assert_eq!(at(639.0, 480.0), (639.0, 480.0));
        // A wide frame's edge.
        assert_eq!(snap_to_picture_edge(Vertex { x: 853.4, ..Default::default() }, 854.0, 480.0).x, 853.5625);
    }

    #[test]
    fn calibration_triangles_cover_their_corner_pixel() {
        // measure_zbuffer_depths's triangle: (x, y), (x+1, y), (x+1, y+1). Direct3D 6 fills only
        // pixel (x, y): its centre is the corner, on the top and the left edge.
        let mut z = vec![u16::MAX; cols() * H];
        let at = |x: f32, y: f32| Vertex { x, y, z: 0.5, rhw: 1.0, ..Default::default() };
        for (x, y) in [(10.0, 20.0), (0.0, 0.0), (255.0, 255.0)] {
            exact_triangle(&mut z, [at(x, y), at(x + 1.0, y), at(x + 1.0, y + 1.0)], 4, true);
        }
        let written: Vec<usize> = (0..cols() * H).filter(|&i| z[i] != u16::MAX).collect();
        assert_eq!(written, vec![0, 20 * cols() + 10, 255 * cols() + 255]);
        assert_eq!(z[20 * cols() + 10], 32768);
        // Two triangles sharing an edge fill each pixel once (the other order too).
        let mut z = vec![u16::MAX; cols() * H];
        exact_triangle(&mut z, [at(0.0, 0.0), at(4.0, 0.0), at(0.0, 4.0)], 8, true);
        let mut count = vec![0u8; cols() * H];
        for (i, v) in z.iter().enumerate() { count[i] += (*v != u16::MAX) as u8; }
        let mut z2 = vec![u16::MAX; cols() * H];
        exact_triangle(&mut z2, [at(4.0, 0.0), at(4.0, 4.0), at(0.0, 4.0)], 8, true);
        for (i, v) in z2.iter().enumerate() { count[i] += (*v != u16::MAX) as u8; }
        assert!(count.iter().all(|&c| c <= 1));
        assert_eq!(count.iter().filter(|&&c| c == 1).count(), 16);
    }

    #[test]
    fn covered_runs_match_the_per_pixel_test() {
        // Random triangles (a small xorshift: repeatable), large, small, thin and nearly flat,
        // compared row by row with the per-pixel test `drawn_over_triangle` used before.
        let mut seed = 0x2545_f491_u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32
        };
        let margin = 2.0;
        for n in 0..20000 {
            let scale = [400.0, 40.0, 4.0][n % 3];
            let (cx, cy) = (next() * 640.0, next() * 480.0);
            let mut v: [[f32; 2]; 3] = std::array::from_fn(|_| [cx + (next() - 0.5) * scale, cy + (next() - 0.5) * scale]);
            if n % 7 == 0 {
                v[2][1] = v[0][1] + (next() - 0.5) * 0.01; // nearly horizontal edges
            }
            let area = (v[1][0] - v[0][0]) * (v[2][1] - v[0][1]) - (v[2][0] - v[0][0]) * (v[1][1] - v[0][1]);
            if area.abs() < 1.0 {
                continue;
            }
            let edges: [(f32, f32, f32); 3] = std::array::from_fn(|k| {
                let (p, q) = (v[k], v[(k + 1) % 3]);
                let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
                let len = (dx * dx + dy * dy).sqrt() * area.signum();
                (-dy / len, dx / len, (dy * p[0] - dx * p[1]) / len)
            });
            let xs = v.map(|p| p[0]);
            let ys = v.map(|p| p[1]);
            let rect = [xs.iter().cloned().fold(f32::MAX, f32::min) - 2.0, ys.iter().cloned().fold(f32::MAX, f32::min) - 2.0, xs.iter().cloned().fold(f32::MIN, f32::max) + 2.0, ys.iter().cloned().fold(f32::MIN, f32::max) + 2.0];
            let (x1, x2) = (rect[0].floor().clamp(0.0, 640.0) as usize, (rect[2].ceil() + 1.0).clamp(0.0, 640.0) as usize);
            let (y1, y2) = (rect[1].floor().clamp(0.0, 480.0) as usize, (rect[3].ceil() + 1.0).clamp(0.0, 480.0) as usize);
            for y in y1..y2 {
                let py = y as f32;
                let each: Vec<usize> = (x1..x2).filter(|&x| edges.iter().all(|&(a, b, c)| a * x as f32 + b * py + c >= -margin)).collect();
                let expected = (!each.is_empty()).then(|| (each[0], each[each.len() - 1] + 1));
                assert_eq!(covered_run(&edges, margin, py, x1, x2), expected, "triangle {v:?} row {y}");
                if let Some((lo, hi)) = expected {
                    assert_eq!(each.len(), hi - lo, "a gap in triangle {v:?} row {y}");
                }
            }
        }
    }

    #[test]
    fn masks_grow_into_squares() {
        let mut mask = vec![0u8; cols() * H];
        mask[100 * cols() + 200] = 1; // one pixel
        mask[cols() - 1] = 1; // the top-right corner: the square is cut at the edges
        let grown = grow(&mask, 2, (0, H));
        let set: Vec<(usize, usize)> = (0..cols() * H).filter(|&i| grown[i] != 0).map(|i| (i % cols(), i / cols())).collect();
        let square: Vec<(usize, usize)> = (98..=102).flat_map(|y| (198..=202).map(move |x| (x, y))).collect();
        let corner: Vec<(usize, usize)> = (0..=2).flat_map(|y| (cols() - 3..cols()).map(move |x| (x, y))).collect();
        assert_eq!(set.len(), square.len() + corner.len());
        assert!(square.iter().chain(&corner).all(|p| set.contains(p)));
        assert_eq!(grow(&mask, 0, (0, H)), mask);
        // Only the changed rows given: the same result.
        assert_eq!(grow(&mask, 2, (0, 101)), grown);
        assert_eq!(grow(&mask, 4, changed_rows_of(&mask)), grow(&mask, 4, (0, H)));
    }

    /// The rows `grow` needs for a mask: first and one after the last with a set pixel.
    fn changed_rows_of(mask: &[u8]) -> (usize, usize) {
        let zero = vec![0u16; cols() * H];
        let as_pixels: Vec<u16> = mask.iter().map(|&m| m as u16).collect();
        changed_rows(&as_pixels, &zero).unwrap()
    }

    #[test]
    fn fans_become_triangle_lists() {
        let (p, i) = primitive(6, 4, None).unwrap();
        assert_eq!(p, MTLPrimitiveType::Triangle);
        assert_eq!(i.unwrap(), vec![0, 1, 2, 0, 2, 3]);
        let (_, i) = primitive(6, 5, Some(&[4, 3, 2, 1])).unwrap();
        assert_eq!(i.unwrap(), vec![4, 3, 2, 4, 2, 1]);
        assert!(primitive(4, 3, Some(&[0, 1, 3])).is_none(), "index out of range");
        assert_eq!(primitive(4, 3, None).unwrap().1, None);
    }

    #[test]
    fn colors_convert_both_ways() {
        let rgb = |r: u32, g: u32, b: u32| r << 16 | g << 8 | b;
        assert_eq!(widen565(0xffff), rgb(255, 255, 255));
        assert_eq!(widen565(0xf800), rgb(255, 0, 0));
        for p in [0u16, 0x1234, 0xf800, 0x07e0, 0x001f, 0xffff, 0x8410] {
            assert_eq!(narrow565(widen565(p)), p, "{p:#x}");
        }
        // ARGB 4444 and 1555 texels, and 565 (no alpha: opaque).
        assert_eq!(convert_texel(0xf00f, [0x0f00, 0x00f0, 0x000f, 0xf000]), 0xff0000ff);
        assert_eq!(convert_texel(0x7c00, [0x7c00, 0x03e0, 0x001f, 0x8000]), rgb(255, 0, 0)); // alpha 0
        assert_eq!(convert_texel(0x07e0, [0xf800, 0x07e0, 0x001f, 0]), 0xff00ff00);
    }
}

/// Direct3D 6 fills a pixel when its centre (whole coordinates) is inside a triangle, so geometry
/// that ends inside the picture's first or last pixel row or column covers that pixel or not, as
/// a whole. The main menu's background meshes end at x 0.64 and y 0.48 (and 639.36, 479.52): on a
/// 640 screen pixel 0 stays uncovered (the game paints it black) and pixel 1 is covered. Finer
/// sampling (multisampling, a twin larger than 640 × 480, MetalFX after it) also sees the strip
/// 0.5-0.64 of pixel 1 uncovered, where the meshes, which darken what is under them, leave it
/// bright: a light line along the picture's left and top edges.
///
/// So a coordinate inside the outermost pixel or the one next to it (-1..1 at the start,
/// last-1..last+1 at the end, not on a centre) moves to just outside the picture's outer border
/// (-0.5 or last + 0.5, `EDGE_MARGIN` further): the shape then covers both those pixels whole.
/// Moving it only to the border between them (keeping which centres are inside) was tried first:
/// at 3.5x a twin pixel straddling the two game pixels stayed uncovered and bright, and its
/// brightness got into the shrunk colour of game pixel 1. The outermost pixel is now covered
/// where the original left it uncovered; on the menu the game paints it black anyway (its
/// 1-pixel frame), and the 640 picture differs in scattered single pixels (rounding).
///
/// A coordinate of exactly 0 moves the same way. Direct3D covers pixel 0 whole when an edge lies
/// on its centre (the top-left rule), but an edge at 0 is the middle of pixel 0: finer sampling
/// (a twin above 1x, multisampling) sees its outer half (-0.5..0) uncovered. The location's fade
/// (`draw_rect_quad`, `f_0040c8e0`: a black quad from 0, 0 over the whole frame) left the top row
/// and the left column far brighter than the rest as it faded (saved 640 frame, 2x twin: row 0
/// at 51 against 5 in the middle of the fade-in): faint lines along the top and left edges.
/// `--original-picture-edges` leaves them.
const EDGE_MARGIN: f32 = 1.0 / 16.0;

fn snap_to_picture_edge(mut v: Vertex, w: f32, h: f32) -> Vertex {
    let snap = |a: f32, last: f32| {
        if a == 0.0 {
            -0.5 - EDGE_MARGIN
        } else if a.fract() == 0.0 {
            a
        } else if a > -1.0 && a < 1.0 {
            -0.5 - EDGE_MARGIN
        } else if a > last - 1.0 && a < last + 1.0 {
            last + 0.5 + EDGE_MARGIN
        } else {
            a
        }
    };
    v.x = snap(v.x, w - 1.0);
    v.y = snap(v.y, h - 1.0);
    v
}

/// A triangle list with every vertex near the picture's edge snapped (`snap_to_picture_edge`), as
/// a list of its own (no indices), each moved vertex taking what its triangle had at its new place
/// (depth, 1/w, colours, texture coordinates: from the triangle's plane, perspective-correct like
/// the shader unless `affine`), so the triangle's inside is drawn exactly as before and only its
/// edge moves. None when no vertex moves (the usual case).
fn snap_triangles(vertices: &[Vertex], indices: Option<&[u16]>, w: f32, h: f32, affine: bool) -> Option<Vec<Vertex>> {
    let moves = |v: &Vertex| {
        let s = snap_to_picture_edge(*v, w, h);
        s.x != v.x || s.y != v.y
    };
    if !vertices.iter().any(moves) {
        return None;
    }
    let snapped: Vec<Vertex> = vertices.iter().map(|v| snap_to_picture_edge(*v, w, h)).collect();
    let order: Vec<usize> = match indices {
        Some(i) => i.iter().map(|&k| k as usize).collect(),
        None => (0..vertices.len()).collect(),
    };
    let mut out = Vec::with_capacity(order.len());
    for t in order.chunks_exact(3) {
        let triangle = [vertices[t[0]], vertices[t[1]], vertices[t[2]]];
        for (k, &i) in t.iter().enumerate() {
            let s = snapped[i];
            out.push(if s.x == triangle[k].x && s.y == triangle[k].y { triangle[k] } else { on_plane(&triangle, s.x, s.y, affine).unwrap_or(s) });
        }
    }
    Some(out)
}

/// The vertex a triangle has at (x, y) on its plane (outside it too): depth and 1/w linear in
/// screen space, colours and texture coordinates linear after weighting by 1/w (perspective-correct,
/// as the GPU interpolates them) or straight when `affine`. None for a triangle with no area.
fn on_plane(t: &[Vertex; 3], x: f32, y: f32, affine: bool) -> Option<Vertex> {
    // In double precision: the triangle's inside must come out as before.
    let p = |v: &Vertex| (v.x as f64, v.y as f64);
    let ((ax, ay), (bx, by), (cx, cy)) = (p(&t[0]), p(&t[1]), p(&t[2]));
    let (x64, y64) = (x as f64, y as f64);
    let d = (bx - ax) * (cy - ay) - (cx - ax) * (by - ay);
    if d.abs() < 1e-9 {
        return None;
    }
    let l1 = ((x64 - ax) * (cy - ay) - (cx - ax) * (y64 - ay)) / d;
    let l2 = ((bx - ax) * (y64 - ay) - (x64 - ax) * (by - ay)) / d;
    let l = [1.0 - l1 - l2, l1, l2];
    let q: Vec<f64> = t.iter().map(|v| if affine || v.rhw <= 0.0 { 1.0 } else { v.rhw as f64 }).collect();
    let weight: f64 = (0..3).map(|k| l[k] * q[k]).sum();
    let attribute = |f: &dyn Fn(&Vertex) -> f64| (0..3).map(|k| l[k] * q[k] * f(&t[k])).sum::<f64>() / weight;
    let colour = |f: fn(&Vertex) -> u32| {
        (0..4).fold(0u32, |acc, byte| {
            let value = attribute(&|v: &Vertex| ((f(v) >> (8 * byte)) & 0xff) as f64);
            acc | ((value.round().clamp(0.0, 255.0) as u32) << (8 * byte))
        })
    };
    let linear = |f: fn(&Vertex) -> f32| (0..3).map(|k| l[k] * f(&t[k]) as f64).sum::<f64>() as f32;
    Some(Vertex {
        x,
        y,
        z: linear(|v| v.z),
        rhw: linear(|v| v.rhw),
        diffuse: colour(|v| v.diffuse),
        specular: colour(|v| v.specular),
        u: attribute(&|v: &Vertex| v.u as f64) as f32,
        v: attribute(&|v: &Vertex| v.v as f64) as f32,
    })
}

/// `--log-slivers` (a study): every draw that reaches within 2 pixels of the 640 x 480 picture's
/// edge (or past it), with its bounds and its vertices nearest the edges, for finding geometry that
/// covers no pixel centre on a 640 screen without multisampling (so the original never showed it)
/// but shows with finer sampling.
fn log_sliver(kind: u32, vertices: &[Vertex], indices: Option<&[u16]>, states: &BTreeMap<u32, u32>, textured: bool) {
    if vertices.is_empty() {
        return;
    }
    let bound = |f: fn(&Vertex) -> f32| vertices.iter().map(f).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let (x0, x1) = bound(|v| v.x);
    let (y0, y1) = bound(|v| v.y);
    if x0 >= 2.0 && y0 >= 2.0 && x1 <= 638.0 && y1 <= 478.0 {
        return;
    }
    let near: Vec<String> = vertices
        .iter()
        .filter(|v| v.x < 2.0 || v.y < 2.0 || v.x > 638.0 || v.y > 478.0)
        .take(6)
        .map(|v| format!("({:.2},{:.2} {:#010x} {:.3},{:.3})", v.x, v.y, v.diffuse, v.u, v.v))
        .collect();
    eprintln!("gorky17: sliver: type {kind}{} {} vertices, x {x0:.2}-{x1:.2} y {y0:.2}-{y1:.2}: {}", if textured { " textured" } else { "" }, vertices.len(), near.join(" "));
    if x0 < 1.0 && y0 < 1.0 && indices.is_some() {
        let all: Vec<String> = vertices.iter().enumerate().map(|(i, v)| format!("{i}:({:.2},{:.2} {:.3},{:.3})", v.x, v.y, v.u, v.v)).collect();
        eprintln!("gorky17: sliver mesh: {}", all.join(" "));
        eprintln!("gorky17: sliver mesh indices: {:?}", indices.unwrap_or(&[]));
        eprintln!("gorky17: sliver mesh states: {:?}", states.iter().filter(|(k, _)| matches!(**k, 19 | 20 | 27 | 44 | 45 | 21 | 17 | 18)).collect::<Vec<_>>());
    }
}
