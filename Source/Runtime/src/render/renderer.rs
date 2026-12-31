//! Direct3D 6 on Metal: the game's triangles drawn by the GPU at a higher resolution.
//!
//! **What the game sends** (Runtime/Direct3D.md, "What the game draws through Direct3D"): pretransformed
//! vertices only (screen x and y in 640×480 pixels, z, 1/w, two colours, texture coordinates),
//! triangle lists and fans and some lines, 16-bit textures, and D3D5-style render states. So the
//! GPU only rasterizes; scaling the picture means scaling x and y, which are floats.
//!
//! **Layers** (Decisions.md, "Runtime"). The game also draws with its own code into the same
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
//! perspective-correctly (the original turns that off); `--no-perspective-textures` gives the original's
//! straight interpolation.
//!
//! All Metal work goes to the queue the window also uses (display.rs, `metal`), so it runs in
//! the order it was sent. The only waits are the reads back into guest memory.

use bridge::windows::directx::*;
use bridge::Flow;
use bridge::windows::Buffer as GuestBuffer;
use crate::platform::mac::display::HEIGHT;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::*;
use std::collections::{BTreeMap, HashMap};
use std::ptr::NonNull;

use crate::render::scenery_detail::SceneryDetail;
use crate::render::scenery_pictures;
use crate::render::model_light::Look;
use crate::render::upscale_model::finer::{self, Finer};
use crate::render::upscale_model::{Kind, every_picture};
use crate::render::upscale_model::tiles::Source;
use crate::render::textures::shirt;
use crate::render::zoom::View;
use crate::platform::mac::cursor::Frame;

mod apart;
mod behind;
mod dust;
mod effect_lights;
mod embers;
mod scorch;
mod screen_copies;
mod blood;
mod fire;
mod mist;
mod bloom;
mod colour_grade;
mod depth_of_field;
mod materials;
mod models;
mod motion_blur;
pub mod smaa;
pub use apart::{Apart, ApartDraw, ApartLight};

const H: usize = HEIGHT;

/// The game's surfaces' width in pixels: 640, or wider with widescreen (widescreen.rs, fixed for
/// the run). The twins cover all of it; a frame uses its first `widescreen::active()` columns.
fn cols() -> usize {
    crate::game::widescreen::width() as usize
}

// sprite_shadow_draw (`f_0041bdb0`): the carried item's soft shadow (`shadow_alpha`).

/// The rectangles (x0, y0, x1, y1) `sprite_shadow_draw` may darken since the interface Lock.
static SHADOWS: std::sync::Mutex<Vec<[usize; 4]>> = std::sync::Mutex::new(Vec::new());

/// sprite_shadow_draw is called (the sprite set; x, y, frame): notes the
/// rectangle it may darken, the frame's own moved 3 rows down, so that only pixels there can be
/// taken as shadow. Elsewhere a drawn colour that happens to equal such a darkening of the
/// background in memory showed the GPU's picture through the interface (the level-up screen
/// over fire). The original then runs; in the interface pass render/pictures.rs runs it and
/// notes the shadow as a picture the window draws.
pub fn shadow_drawn(sprites: bridge::sprites::SpriteSet, x: i32, y: i32, frame: u32) -> Flow {
    let Some((size, _)) = sprites.frame(frame) else { return Flow::RunOriginal };
    shadow_rect(x, y + 3, (size & 0x7fff) as i32, (size >> 16) as i32);
    // In the interface pass, a picture the window draws (render/pictures.rs).
    if crate::render::pictures::shadow(sprites, x, y, frame) {
        return Flow::Done(());
    }
    // An item's icon's, drawn into a picture that is read (render/portraits.rs).
    crate::render::portraits::draw_shadow(sprites, x, y, frame)
}

/// Notes `width` × `height` at `x`, `y` as a rectangle the game or the port may darken by
/// `shadow_alpha`'s shifts (the carried item's shadow, the tooltip's box, pictures.rs `darken`).
pub fn shadow_rect(x: i32, y: i32, width: i32, height: i32) {
    let (x, y) = (x as i64, y as i64);
    let clamp = |v: i64, max: usize| v.clamp(0, max as i64) as usize;
    let r = [clamp(x, cols()), clamp(y, H), clamp(x + width as i64, cols()), clamp(y + height as i64, H)];
    // Screens with no interface pass (the inventory) never clear them: each is kept once, and
    // the oldest go past `MAX_SHADOWS`.
    let mut noted = SHADOWS.lock().unwrap();
    if r[0] < r[2] && r[1] < r[3] && !noted.contains(&r) {
        if noted.len() >= MAX_SHADOWS {
            noted.remove(0);
        }
        noted.push(r);
    }
}

/// At most this many rectangles are kept between interface passes.
const MAX_SHADOWS: usize = 1024;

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
#[derive(Clone, Copy)]
pub struct TextureSource {
    pub surface: u32,
    pub pixels: u32,
    pub pitch: u32,
    pub width: u32,
    pub height: u32,
    /// DDPIXELFORMAT: size, flags, FourCC, bits, then the red, green, blue and alpha masks.
    pub format: [u32; 8],
    /// A facing arrow's draw (facing_arrows.rs): drawn with our own texture (render/textures/arrow.rs).
    pub facing_arrow: bool,
}

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
pub(crate) type CommandBuffer = Retained<ProtocolObject<dyn MTLCommandBuffer>>;
type Encoder = Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>;
pub(crate) type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;

/// Nanoseconds the game thread waited in `command_buffer` since the last Flip.
static QUEUE_WAIT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A new command buffer of the game's queue (the renderer's and the shadow map's). Metal blocks
/// here while the queue already holds as many command buffers as it allows that the GPU hasn't
/// finished: the game thread waiting for the GPU, counted with the read-backs' waits
/// (`--log-bridge`'s `cpu waited`, the fps overlay).
pub(crate) fn command_buffer(queue: &ProtocolObject<dyn MTLCommandQueue>) -> Option<CommandBuffer> {
    let start = std::time::Instant::now();
    let commands = queue.commandBuffer();
    QUEUE_WAIT.fetch_add(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
    commands
}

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

    /// One the GPU no longer uses that `fits`, if any (the others stay).
    pub(crate) fn take_fitting(&mut self, fits: impl Fn(&T) -> bool) -> Option<T> {
        let i = self.items.iter().position(|(t, c)| fits(t) && matches!(c.status(), MTLCommandBufferStatus::Completed | MTLCommandBufferStatus::Error))?;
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
/// frame (the shadows: `render/shadows/resolution.rs`), so instead of a new Metal texture at each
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
    /// `current` upscaled by MetalFX, with mipmaps (render/textures/upscale.rs); dropped at a change.
    upscaled: Option<Texture>,
    /// The model's picture of `current`, asked for (upscale_model/finer.rs); `upscaled` becomes it once it has faded in.
    finer: Option<Finer>,
    is_finer: bool,
    /// What the skin is made of (renderer/materials.rs); dropped at a change.
    material: materials::Made,
    /// It was looked for among the main menu's (`menu_texture`).
    is_looked_up: bool,
    /// The flip at which the content last changed.
    changed_at: u64,
    /// A 3D font's (drawn by `draw_menu_char`): `current`'s distance fields and its fill and
    /// outline colours, for sharp letter edges (text_edges.rs); dropped at a change.
    font: Option<FontLook>,
    /// The hash of `current`'s texels as a font (`font_key`), the key into `Renderer::fonts`;
    /// dropped at a change.
    font_key: Option<u64>,
}

impl TextureCopies {
    /// The current copy's, BGRA 8.
    fn texels(&self) -> Vec<u32> {
        let (w, h) = (self.width, self.height);
        let mut texels = vec![0u32; w * h];
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
        // SAFETY: the copy is a shared BGRA 8 texture of w × h, `texels` as many words; the GPU only reads it.
        unsafe { self.copies[self.current].texture.getBytes_bytesPerRow_fromRegion_mipmapLevel(NonNull::from(&mut texels[..]).cast(), w * 4, region, 0) };
        texels
    }

    /// The model's picture as it is drawn now; once it is whole, whoever draws the texture from then on takes it alone.
    fn shows(&mut self, (texture, weight): (Texture, f32)) -> (Texture, f32) {
        if weight >= 1.0 {
            (self.upscaled, self.finer, self.is_finer) = (Some(texture.clone()), None, true);
        }
        (texture, weight)
    }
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
    Pending(std::sync::mpsc::Receiver<crate::render::text_edges::FontFields>, usize, usize),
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
    /// The picture, one sample a pixel (a multisampled pass ends resolved into it).
    color: Texture,
    /// This frame's background was drawn over the whole twin (`plane_covers`).
    covered: bool,
    /// The original hardware look's: the picture with its 2D sharp (`Crisp`), once drawn into.
    crisp: Option<Texture>,
    /// Drawn by the GPU since guest memory last got its picture.
    newer: bool,
    /// The interface was painted over the picture without shrinking it first (`lock`, the
    /// write-only Lock): guest memory lacks the GPU's drawing, so `sync` and a resize must
    /// shrink this twin although `newer` is false.
    lagging: bool,
    /// The guest pixels that still hold a shrunk colour (with `MARK`), not one the game wrote.
    marked: Vec<bool>,
    /// The interface pass over it was left unread (`interface_blind`): memory still holds the
    /// background the game wrote, unmarked, so the next background Lock counts every pixel as
    /// written (`all_written`).
    unread: bool,
    /// All black (`blacken`), and nothing drawn into it since.
    black: bool,
    /// This frame's interface over it is noted for the window: light drawn from now on goes over
    /// that (`light_pass`).
    noted: bool,
    /// Nothing was noted since the last of its layers of light (`Shown::lights`).
    light_open: bool,
    /// Per game pixel: the colour last painted into the twin there (`paint_pixels`), and
    /// whether the GPU drew over it since (a draw, clear or stretch whose screen rectangle
    /// covers it: `drawn_over`). A pixel the game writes with the colour already painted and not
    /// drawn over since is not painted again: the game redraws its whole background every
    /// frame, so otherwise the whole twin was painted (and upscaled) every frame even with the
    /// camera standing still (`Runtime/FramePacing.md`, "Painting only what changed").
    painted: Vec<u16>,
    drawn: Vec<bool>,
    /// What the GPU drew over since `drawn` was last brought up to date, not marked there yet
    /// (`drawn_over`): marked at the next paint (`mark_drawn`), or dropped when something covers
    /// the whole twin first. The shadow pass does after every frame's 3D drawing, so the
    /// triangles' coverage, worked out row by row, is rarely needed.
    pending: Vec<Covered>,
    /// The GPU's picture was shrunk into guest memory since this twin became the back buffer:
    /// what the game paints now is its interface over the 3D scene (`paint_filter`).
    interface: bool,
    /// The world shift `painted` was painted with: another one paints every pixel again.
    painted_shift: [f32; 2],
    /// The pixel fonts' letters and the portraits taken out of this twin, which the window draws
    /// again in their replacement fonts and upscaled (fonts.rs, pictures.rs).
    letters: crate::render::fonts::Shown,
    /// The screen (CURRENT_SCREEN) `letters` were noted on.
    noted_on: u32,
}

/// The original hardware look's sharp 2D. The game draws its interface, texts and scenery itself,
/// 640×480 pixels, into the picture its triangles go to: in a twin at 1024×768 each of them
/// covers 1.6 pixels, a blur. So such a target has a second picture (`Target::crisp`), `CRISP`
/// times the game's size: the game's pixels are painted there as whole blocks, and what the
/// triangles did to the twin, at its resolution, is laid over it before the game's next pixels
/// (`lay_3d`), in the order the game drew them. The window, the screenshots and the game's own
/// reading of the picture take this one.
struct Crisp {
    /// The twin as it was before the triangles drawn since (`before_3d`), whose surface is `over`.
    before: Option<Texture>,
    over: Option<u32>,
    paint: Pipeline,
    stretch: Pipeline,
    lay: Pipeline,
    /// Sets the twin's alpha to 1: in this look it holds how much of the picture before the
    /// triangles still shows through them (`through_factors`).
    whole: Pipeline,
}

/// `Crisp`'s pixels per game pixel, each way: whole, and about a large screen's.
const CRISP: usize = 4;

/// A part of a twin the GPU drew over, in game pixels (`Renderer::drawn_over`).
#[derive(Clone, Copy)]
enum Covered {
    /// The pixels whose centre lies within 2 pixels of a triangle (its corners and its
    /// rectangle with that margin).
    Triangle([[f32; 2]; 3], [f32; 4]),
    /// A rectangle (x1, y1, x2, y2), one pixel more on every side.
    Rect([f32; 4]),
}

/// The work buffers of `Renderer::paint_pixels`, kept between calls: per game pixel the masks
/// of what the game wrote (`changed`), what the twin lacks (`needed`), what is painted with the
/// neighbours (`painted`, `across`: `grow_into`'s middle step). The values the pass reads are
/// written straight into its buffer (`Renderer::values_buffer`).
#[derive(Default)]
struct PaintScratch {
    changed: Vec<u8>,
    needed: Vec<u8>,
    painted: Vec<u8>,
    across: Vec<u8>,
    /// One row of MetalFX's picture (`upscale_key`), before it is compared with the last one.
    row: Vec<u16>,
    /// A whole paint's colours, all rows of `row` (`WholePaint::colours`).
    colours: Vec<u16>,
}

/// The power a renderer is made for (`Renderer::follow_power`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Power {
    Standard,
    Battery,
    Low,
}

/// A paint of a picture the game wrote all over (`Renderer::repeat_paint`).
struct WholePaint {
    index: usize,
    /// Its masks: the pixels the game wrote, those it needed to paint and those it painted
    /// (`needed` grown by the filter's reach); and the colours (cols() × 480, black right of
    /// the frame's width): the game's where it wrote, the shrunk ones under the mark elsewhere.
    changed: Vec<u8>,
    needed: Vec<u8>,
    painted: Vec<u8>,
    colours: Vec<u16>,
    /// Every pixel within the frame's width painted.
    all_painted: bool,
    values: Buffer,
    shift: [f32; 2],
    filter: Filter,
    /// The frame's width it painted up to, and its scissor.
    end: usize,
    bounds: [usize; 4],
}

/// MetalFX's last output and the input texture it was made from: the same picture again
/// (`Renderer::upscale_key`) needs no upscale (`Renderer::upscaled_key`).
struct UpscaleCache {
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

/// `Pass::surface` of a pass into a layer of light (`Renderer::light_pass`): no surface's address.
const LIGHT_LAYER: u32 = 1;

/// An open render pass into one target (and the depth twin).
struct Pass {
    /// The render target whose twin it draws into, or `LIGHT_LAYER`.
    surface: u32,
    commands: CommandBuffer,
    encoder: Encoder,
    /// It has written depths, which what reads the depth twin must find (`end_pass_for_depths`).
    depths: bool,
    /// It is multisampled, in tile memory (`open_pass`).
    many: bool,
    /// Multisampled and opened for the background, which is not drawn yet: it has none of the
    /// picture so far.
    undrawn: bool,
}

/// A pipeline of the twins' passes: for those with one sample a pixel and for the multisampled ones
/// (the same without multisampling).
#[derive(Clone)]
struct Sampled {
    one: Pipeline,
    many: Pipeline,
}

impl Sampled {
    /// `make`: the pipeline for that many samples.
    fn new(samples: usize, make: impl Fn(usize) -> Result<Pipeline, String>) -> Result<Sampled, String> {
        let one = make(1)?;
        Ok(Sampled { many: if samples > 1 { make(samples)? } else { one.clone() }, one })
    }

    fn of(&self, pass: &Option<Pass>) -> &Pipeline {
        if pass.as_ref().is_some_and(|p| p.many) { &self.many } else { &self.one }
    }
}

/// What a pass about to open draws over whole (`Renderer::open_pass`): not loaded for it.
#[derive(Clone, Copy, Default)]
struct Covers {
    colours: bool,
    depths: bool,
}

/// The legs' grid of the scenery's light (`Shading`).
const LEGS: usize = crate::render::scenery_light::LEG_COLUMNS * crate::render::scenery_light::LEG_ROWS;

/// The shader's `Shading`, field by field.
#[repr(C)]
struct Shading(u32, u32, u32, u32, [f32; 4], [f32; 4], [f32; 4], [f32; 4], [f32; 4], [[f32; 4]; LEGS], [f32; 4], [f32; 4], [[u32; 2]; 2], [u32; 4], [[f32; 4]; 3], [u32; 4], [f32; 4], Look);

/// Four numbers as the shaders take them.
pub(crate) type Vector4 = [f32; 4];

/// The outlines' number of what no light tells apart (a thrown thing), kept for `smaa` alone.
const NOBODY: u32 = 254;

/// A body's draw of the open pass: its object's number (`Renderer::outline_number`) and
/// its vertices and indices in the pass's buffers.
struct OutlineDraw {
    number: u32,
    mesh: Drawn,
}

/// What a draw drew.
enum Drawn {
    Vertices { primitive: MTLPrimitiveType, vertices: (Buffer, usize), indices: Option<(Buffer, usize)>, count: usize },
    Model(models::ModelDraw),
}

/// The game's current screen (`program::CURRENT_SCREEN`): 1 a location (battles too), 3 the
/// main menu (and the in-game menu).
use bridge::world::WorldObject;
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

/// The largest side of a background map's upscale (background_plane.rs): 2600 × 1916 at 3× is
/// about 180 MB; a bigger scale is reached by sampling between its pixels.
const PLANE_LIMIT: usize = 8192;

/// `recut_depths`: how far around (game pixels) a fine pixel looks for the scenery's edge, how
/// alike two colours must be to count (RGB distance, 0..1: about one spread apart counts a third
/// as much), how close (game pixels), how much the game's own side counts before any colour and by
/// how much of all the votes (colours that hardly differ, as a rung's shaded edge and the floor
/// behind it, then leave the edge where the game has it), and how far along a straight edge its
/// pixels settle their side together (game pixels).
const RECUT_RADIUS: i32 = 8;
const RECUT_COLOUR: f32 = 0.08;
const RECUT_SPACE: f32 = 4.0;
const RECUT_PRIOR: f32 = 0.5;
const RECUT_TRUST: f32 = 0.4;
const RECUT_ALONG: f32 = 2.5;

/// At most this many background sprites' frames are kept upscaled (`plane_sprite`); past it
/// they are all made again as they are drawn.
const PLANE_SPRITES_KEPT: usize = 1024;

/// What guest memory's picture is filled with while the background is drawn as a plane
/// (`plane_colours`): the interface's Lock flips it into `PLANE_FILL ^ MARK`, magenta (0xf81f),
/// a colour the game's interface does not draw.
const PLANE_FILL: u16 = 0xf81f ^ MARK;
/// What the Z-buffer's memory is filled with in its Lock while the background's depths are drawn
/// as a plane (`plane_depths`): the background sprites' depths are what differs from it (one of
/// exactly this value would be missed).
pub const PLANE_DEPTH_FILL: u16 = 0xfffe;


const SHADER: &str = concat!(include_str!("renderer.metal"), include_str!("mist.metal"), include_str!("motion_blur.metal"), include_str!("depth_of_field.metal"), include_str!("dust.metal"), include_str!("effect_lights.metal"), include_str!("embers.metal"), include_str!("scorch.metal"), include_str!("blood.metal"), include_str!("fire.metal"), include_str!("smaa.metal"), include_str!("bloom.metal"), include_str!("colour_grade.metal"), include_str!("screen_copies.metal"), include_str!("models.metal"), include_str!("model_light.metal"));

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
    /// False for the depth-only pass of a model faded as a whole (`ModelPass::Depths`).
    colour: bool,
    /// A smooth model the GPU works out (`vertex_3d_smooth`).
    model: bool,
}

impl BlendKey {
    /// Without blending; the factors, which then say nothing, always the same.
    fn opaque(colour: bool) -> BlendKey {
        BlendKey { enabled: false, source: 2, destination: 1, colour, model: false }
    }
}

/// How the draws of a model faded as a whole are drawn (`Renderer::set_model_pass`;
/// render/whole_fade.rs).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModelPass {
    /// As the game asks.
    Normal,
    /// Only the model's nearest depths, written whatever the game's depth write says: no colour.
    Depths,
    /// The colours where the model is nearest: its depths pass where they equal those written
    /// (LESS taken as LESSEQUAL).
    Front,
}

/// The frame's light, mist and fires on a body drawn after they were laid over the frame, one fading out
/// (render/whole_fade.rs): worked out for it alone once its depths are drawn (`shadow_pass`,
/// `own_mist` and `own_fire`), and put on its colours as they are drawn (`ModelPass::Front`).
#[derive(Default)]
struct Own {
    /// What the depths' draws cover (game pixels, as drawn): left, top, right, bottom.
    area: Option<[f32; 4]>,
    /// As `Renderer::light` and the mist's `full`, right only within the area.
    light: Option<Texture>,
    mist: Option<Texture>,
    /// The fires' colour, and how much shows through them (as minus its logarithm) and their light.
    fire: Option<[Texture; 2]>,
    /// Whether each is worked out for the body being drawn.
    lit: bool,
    misty: bool,
    burnt: bool,
}

/// A location's whole background (background_plane.rs) on the GPU: `key` names its pixels,
/// `twins` the twins' size it was upscaled for.
struct BackgroundMap {
    key: u64,
    size: (usize, usize),
    twins: (u32, u32),
    texture: Texture,
    /// How many times as large as the map the animated scenery is upscaled.
    scale: usize,
    /// The model's picture of it, asked for (upscale_model/finer.rs); `texture` becomes it once it has faded in.
    finer: Option<Finer>,
    /// `texture` is the model's.
    is_finer: bool,
    /// Where `finer` is there while it grows.
    there: Option<MapThere>,
    /// The depth picture as the game's 16-bit values (R16 unorm, the map's size), and a copy for
    /// the CPU's few readers (`scenery_depth`). None: the location has none of the map's size.
    depths: Option<(Texture, Vec<u16>)>,
    /// The depths upscaled as the colours (`recut_depths`), which the depth twin gets; and their
    /// edges' soft form with the depth on the other side (the ground mist's scaling up).
    fine_depths: Option<Texture>,
    fine_edges: Option<Texture>,
}

/// Where a growing map is there: a texel for each of partly.rs' squares.
struct MapThere {
    texture: Texture,
    columns: usize,
    weights: Vec<u8>,
}

impl MapThere {
    fn is_whole_in(&self, [left, top, right, bottom]: [i32; 4]) -> bool {
        const SQUARE: i32 = crate::render::upscale_model::SQUARE as i32;
        let squares = |from: i32, to: i32, count: usize| (from.max(0) / SQUARE) as usize..(to.max(0) as usize).div_ceil(SQUARE as usize).min(count);
        let rows = squares(top, bottom, self.weights.len() / self.columns);
        rows.into_iter().all(|y| squares(left, right, self.columns).all(|x| self.weights[y * self.columns + x] == 255))
    }
}

/// The shader's `Plane`.
type PlaneParams = [f32; 18];

/// The clip rectangle `clip` (game pixels, inclusive) of a world moved by `shift`, as left, top,
/// right and bottom before the move (the ends exclusive). A side at the edge of the `frame`
/// (width, height) stays there: moved with the world, it would leave up to a game pixel of the
/// frame undrawn, with what an earlier frame left in it.
fn moved_clip(clip: [i32; 4], shift: [f32; 2], frame: [f32; 2]) -> [f32; 4] {
    let start = |k: usize| if clip[k] <= 0 { -shift[k] } else { clip[k] as f32 };
    let end = |k: usize| {
        let end = (clip[k + 2] + 1) as f32;
        if end >= frame[k] { frame[k] - shift[k] } else { end }
    };
    [start(0), start(1), end(0), end(1)]
}

/// The background's depths drawn from the map this frame (`plane_depths`): where, and the world
/// objects' own depths written over them, once the Z-buffer's Unlock has painted them.
#[derive(Clone)]
struct PlaneDepths {
    view: View,
    clip: [i32; 4],
    /// The Z-buffer surface the objects may write into (its Lock was not skipped).
    locked: Option<u32>,
    /// The objects' depths (0..1, negative where none), cols() × 480, once painted.
    objects: Option<Buffer>,
    /// Bumped whenever the scenery's depths may differ (`scenery_values`' version).
    version: u64,
    /// The `Plane` it was drawn with (the shadow pass reads the same depths).
    params: PlaneParams,
}

pub struct Renderer {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    library: Retained<ProtocolObject<dyn MTLLibrary>>,
    /// The twins' size in pixels.
    size: (u32, u32),
    /// `--metal-scale`: a fixed size, 640×480 times it (fractions allowed: 3.2 is 2048×1536).
    fixed_scale: Option<f32>,
    /// The original hardware look's renderer (`original`): its size is `fixed_scale`'s alone, its
    /// colours the game's 16 bits, on the screen too.
    plain: bool,
    /// With `plain`: its sharp 2D.
    crisp: Option<Crisp>,
    /// Samples per pixel of the passes that draw the 3D scene (multisampling, `--no-smaa` and
    /// `--msaa`); 1 = off.
    samples: usize,
    /// What a multisampled pass draws into, colours and depths, in tile memory only.
    drawn: Option<(Texture, Texture)>,
    /// A picture and depths to end such a pass into while it reads the twin's (`open_pass`).
    spare: Option<(Texture, Texture)>,
    /// The twin's picture and depths into such a pass. With multisampling only.
    carry: Option<Pipeline>,
    smaa: smaa::Smaa,
    /// The frame's light, mist or blur is laid over its 3D scene: what is drawn from then on has
    /// one sample a pixel.
    laid: bool,
    /// What `new` was asked for (`--no-perspective-textures`, `--msaa`, `--filter`), and the power
    /// the renderer was made for (`follow_power`): Low Power Mode (no multisampling), on battery
    /// (multisampling at most `battery-msaa`). The filter is always the one asked.
    asked: (bool, u32, Filter),
    power: Power,
    /// How the game's own pixels are scaled into the twins (`--filter`).
    filter: Filter,
    /// --filter metalfx: the scaler for the twins' size (made when first needed).
    upscaler: Option<Upscaler>,
    paint_upscaled: Sampled,
    /// The location's background drawn from its whole map, upscaled once (background_plane.rs),
    /// and its depths.
    plane: Sampled,
    plane_depth: Sampled,
    /// After `plane_depth`: each sample on its own side of the scenery's edges. With multisampling only.
    plane_depth_edges: Option<Pipeline>,
    /// The background sprites over the plane (`plane_sprite`), and their frames upscaled as the
    /// map, by look and scale (colours, shape).
    plane_sprite: Sampled,
    /// A scorch mark over the plane (renderer/scorch.rs).
    scorch: Sampled,
    plane_sprite_looks: HashMap<(u64, usize), Option<(Texture, Texture)>>,
    plane_sprite_scalers: HashMap<((usize, usize), usize), Option<Upscaler>>,
    /// The scenery's depths for the shadow pass from the map (`scenery_values`).
    plane_scenery: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    /// The background's depths upscaled and their edges cut along its upscaled colours
    /// (`make_background_map`): `depth_range_x`, `depth_range_y`, `recut_votes`, `recut_depths`, `recut_edges`.
    depth_upscale: [Retained<ProtocolObject<dyn MTLComputePipelineState>>; 5],
    paint_overlay: Sampled,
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
    /// A background Lock of a twin whose interface pass was left unread (`Target::unread`): the
    /// game writes every pixel, also those it leaves as memory has them, so its Unlock counts
    /// each as written.
    all_written: bool,
    /// While the game measures its Z-buffer (`measure_zbuffer_depths`): a 640×480 Z-buffer
    /// rasterized on the CPU with Direct3D 6's own rules, which the Z-buffer's `Lock` returns
    /// (`exact_depth_triangle`).
    exact_depth: Option<Vec<u16>>,
    /// Which pass of a model faded as a whole the draws are (`set_model_pass`).
    model_pass: ModelPass,
    /// The light and mist of the body fading out that is drawn.
    own: Own,
    /// Uploaded textures, by surface (`TextureCopies`); stale when the game unlocks the surface
    /// (rewritten), dropped when it releases it.
    textures: HashMap<u32, TextureCopies>,
    /// 16-bit texel to BGRA 8, all 65536 values, by channel masks (`convert_texel`).
    texel_tables: HashMap<[u32; 4], Vec<u32>>,
    pipelines: HashMap<BlendKey, Sampled>,
    /// The blends still being compiled ahead (`BlendsAhead`); None once all have come.
    blends_ahead: Option<std::sync::mpsc::Receiver<CompiledBlend>>,
    depth_states: HashMap<(u32, bool), Retained<ProtocolObject<dyn MTLDepthStencilState>>>,
    samplers: HashMap<(u32, u32, u32, u32), Retained<ProtocolObject<dyn MTLSamplerState>>>,
    /// `--texture-scale` above 1: textures upscaled by MetalFX (render/textures/upscale.rs).
    texture_upscaler: Option<crate::render::textures::upscale::TextureUpscaler>,
    /// The frame a finer texture was asked for last (`finer_texture`).
    finer_asked_at: u64,
    /// Our facing arrow's texture with its mipmaps (render/textures/arrow.rs), made at its first draw.
    arrow: Option<Texture>,
    /// The 3D fonts' fields by their texels' hash (`font_key`): started ahead by `precache_font`
    /// (text_edges.rs: when a font is made and at each loading screen), else at the font's first
    /// character; kept for the run, so a font texture made again finds them ready.
    fonts: HashMap<u64, FontMaking>,
    /// `--dump-textures` (a study, texture_study.rs).
    texture_dump: Option<crate::testing::texture_study::TextureDump>,
    clear_pipelines: [Sampled; 3],
    paint: Sampled,
    paint_depth: Sampled,
    shrink: Pipeline,
    shrink_color: Pipeline,
    /// A twin's picture in the 16-bit colours of the original's screen (`encode_copy`).
    sixteen_bit: Pipeline,
    /// The hardware zoom's stretch (`stretch`), and the same from MetalFX's picture.
    stretch: Sampled,
    /// The shadow maps' pass with `--shadow-debug` (`shadow_pass`): multiplies the twin by the
    /// shader's colours.
    shadow: Pipeline,
    /// The shadow maps' pass (`shadow_pass`): the light into `light`.
    shadow_light: Pipeline,
    /// The twin times `light`, the first draw of its next pass (`apply_light`).
    apply_light: Pipeline,
    /// The light of the last shadow pass, one sample a twin pixel (R32Float, the twin's size).
    light: Option<Texture>,
    /// `--shadow-light-scale N`: the light at every Nth twin pixel (`fragment_shadow_light_low`),
    /// and the upscale into `light`.
    shadow_light_low: Pipeline,
    light_upscale: Pipeline,
    light_low: Option<Texture>,
    /// The clouds' textures (`cloud_maps`): the map they are of, the sky's share and the pattern.
    cloud_maps: Option<(u64, Texture, Texture)>,
    /// The twin whose next pass is to be multiplied by `light` first (`apply_light`).
    pending_light: Option<Mem>,
    /// The ground mist's pictures (renderer/mist.rs).
    mist: mist::Mist,
    /// The motion blur's pictures (renderer/motion_blur.rs).
    motion_blur: motion_blur::MotionBlur,
    /// The depth of field's pictures (renderer/depth_of_field.rs).
    depth_of_field: depth_of_field::DepthOfField,
    /// The bloom's pictures (renderer/bloom.rs).
    bloom: bloom::Bloom,
    /// `fragment_colour_grade` (renderer/colour_grade.rs); None once it failed.
    colour_grade: Option<Option<Sampled>>,
    /// The game's copies of the screen, for its transitions (renderer/screen_copies.rs).
    screen_copies: screen_copies::ScreenCopies,
    /// The floating dust's pipeline and light (renderer/dust.rs).
    dust: dust::Dust,
    /// The lights of attacks and fire (renderer/effect_lights.rs).
    effect_lights: effect_lights::EffectLights,
    /// The embers' pipeline (renderer/embers.rs); None within once it failed.
    embers: Option<Option<Sampled>>,
    /// The blood's pipelines and pictures (renderer/blood.rs).
    blood: blood::Blood,
    /// The volumetric fires (`fire_pass`).
    fire: fire::Fire,
    stretch_upscaled: Sampled,
    pass: Option<Pass>,
    /// Guest memory as it was at Lock, by surface.
    locked: HashMap<u32, Vec<u16>>,
    /// Picture buffers (`cols()` × 480) given back by `unlock`, for the next Lock's and Unlock's
    /// reads (`read_pooled`), so that a Lock costs no new 600 KB vectors (page faults, zeroing).
    pictures: Vec<Vec<u16>>,
    /// The surfaces locked write-only (`lock`) until their Unlock: the game's writes are painted
    /// over the twin as an overlay (`paint_pixels`), not over a shrunk copy of it. With each,
    /// whether its picture is left unread (`interface_blind`).
    overlay_locked: HashMap<u32, bool>,
    /// The location's whole background upscaled once (`background_map`).
    background_map: Option<BackgroundMap>,
    /// Adds the fine detail to it and to the background sprites (scenery_detail.rs); None: off.
    scenery_detail: Option<SceneryDetail>,
    /// The background's depths drawn from the map this frame (`plane_depths`; None: the
    /// game's blit wrote them), and the versions given out for them.
    plane_depth_state: Option<PlaneDepths>,
    plane_versions: u64,
    /// The scenery's depths the shadow pass got last (`scenery_values`), by what they were made from.
    plane_scenery_last: Option<(u64, Buffer)>,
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
    /// The letters of the last frame shown, for `--save-screens` (fonts.rs).
    saved_letters: Option<std::sync::Arc<crate::render::fonts::Shown>>,
    /// The next colour Lock is the location's interface pass (empty_locks.rs).
    interface_next: bool,
    /// The next `lock` is for a screen that is all interface (`next_lock_is_screen`).
    screen_next: bool,
    /// The next `lock` draws over the frame's interface (`next_lock_is_over`).
    over_next: bool,
    /// The layers of light made so far (`light_pass`), each with the last frame that showed it.
    light_layers: Vec<(Texture, u64)>,
    /// The rectangles sprite_shadow_draw darkened in the interface Lock being painted
    /// (`SHADOWS`, taken at its Unlock).
    shadows: Vec<[usize; 4]>,
    /// The next colour Lock is the location's background pass before the 3D (empty_locks.rs).
    background_next: bool,
    /// The next colour Lock writes a whole new picture (a fade's frame, `next_lock_is_fade`).
    fade_next: bool,
    /// The next colour Lock reads the picture for a copy of the screen (`next_lock_is_copy`).
    copy_next: bool,
    /// The location's world drawn moved by a fraction of a pixel (game pixels; camera.rs, the
    /// camera between whole pixels): set before the location's drawing, off from its interface
    /// pass. `world_paused` while a draw pinned to the screen runs inside it.
    world_shift: Option<[f32; 2]>,
    world_paused: bool,
    /// The shift the depth twin was last painted with (another one paints every depth).
    depth_shift: [f32; 2],
    /// `paint_pixels`' work buffers (its masks).
    paint_scratch: PaintScratch,
    /// `--study-lock-fill`: the surfaces locked with the study's fill, until their Unlock.
    studied: std::collections::HashSet<u32>,
    /// The pictures handed to the window, copies of the front twin, each with the frame it last
    /// held: reused once the window's queue is done with that frame (display.rs, `Metal`).
    shown: Vec<(Texture, u64)>,
    /// The location drawn behind the inventory (renderer/behind.rs).
    behind: behind::Location,
    /// The frames handed to the window so far, and the copies made for them (`--log-bridge`).
    frames: u64,
    shown_made: u64,
    shrunk_color: Texture,
    shrunk_depth: Texture,
    /// White 1×1, for drawing without a texture.
    white: Texture,
    /// `--log-bridge`: a study, a line per Lock, Unlock, draw and Flip of the twins.
    log: bool,
    /// `--log-bridge` or `--log-frame-timing`: the timing line at each Flip (`log_timing`).
    log_timing: bool,
    /// `--no-paint-changes-only`: no skipping of pixels the twin already shows (`Target::painted`).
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
    /// MetalFX's input pictures (0xAARRGGBB, copied into an input texture), for reuse.
    upscale_inputs: Reuse<Buffer>,
    upscale_cache: Option<UpscaleCache>,
    /// MetalFX is not available (said once): every paint uses the sharp filter or `--filter
    /// smooth`'s.
    no_metalfx: bool,
    /// The game's colours (RGB 565, cols() × 480) of the last picture given to MetalFX: the
    /// cache's, if there is one. Half the bytes of its 0xAARRGGBB values, which are made from
    /// it only when the picture changed.
    upscale_key: Vec<u16>,
    /// `upscale_key`'s 8-bit colours (0xAARRGGBB) when they are known (the zoom's, full_colour.rs),
    /// MetalFX's input instead of the 565 values widened.
    upscale_wide: Option<Vec<u32>>,
    /// Each twin's last whole paint of a picture (`repeat_paint`): what it painted and its
    /// values buffer, never written again, so the same picture painted into that twin again
    /// paints from it. Dropped by the twin's next paint that isn't an overlay.
    whole_paints: Vec<WholePaint>,
    /// `--no-repeat-paint`: every whole paint fills its values anew (`repeat_paint`).
    repeat_paints: bool,
    /// The all-depths paints' values buffers (`depth_values`), for reuse.
    depth_buffers: Reuse<Buffer>,
    /// The depths of the last all-depths paint and their values buffer (`paint_depths`), and
    /// how many times it was filled (its version: the buffers are reused, so a buffer doesn't
    /// tell its contents).
    depth_cache: Option<(Vec<u16>, Buffer)>,
    depth_cache_fills: u64,
    /// The Z-buffer surface whose guest memory holds `depth_cache`'s depths: set by its
    /// all-depths paint at the Unlock and by `scenery_values`, cleared by its next Lock or
    /// shrink. The shadow pass then takes the cache without reading the Z-buffer again.
    depth_cache_current: Option<u32>,
    /// The Z-buffer read for the shadow pass (`scenery_values`), kept between frames.
    scenery_scratch: Vec<u16>,
    /// The bodies' outlines (`draw_outlines`), which the rim light follows and a flame looks up
    /// (flame.rs): the frame's objects of the last pass with any (their place gives their number,
    /// `outline_number`), kept until the next one's first, the open pass's
    /// draws, whether they are added to the last pass's, and the texture they go into with its depths.
    outline_objects: Vec<crate::render::flame::Body>,
    outline_draws: Vec<OutlineDraw>,
    models: models::Models,
    outlines_added: bool,
    outlines: Option<Texture>,
    outlines_depth: Option<Texture>,
    outline: [Pipeline; 2],
    outline_added: [Pipeline; 2],
    /// The pipelines of the models drawn apart (`apart.rs`), by blend.
    apart_pipelines: HashMap<BlendKey, Pipeline>,
    vertex_arena: std::cell::RefCell<Arena>,
}

fn function(library: &ProtocolObject<dyn MTLLibrary>, name: &str) -> Result<Retained<ProtocolObject<dyn MTLFunction>>, String> {
    library.newFunctionWithName(&NSString::from_str(name)).ok_or_else(|| format!("no {name} in the shader"))
}

/// The pipeline of a 3D draw (`Renderer::pipeline`).
fn blend_pipeline(device: &ProtocolObject<dyn MTLDevice>, library: &ProtocolObject<dyn MTLLibrary>, samples: usize, plain: bool, key: BlendKey) -> Result<Pipeline, String> {
    let d = MTLRenderPipelineDescriptor::new();
    d.setVertexFunction(Some(&*function(library, if key.model { "vertex_3d_smooth" } else { "vertex_3d" })?));
    d.setFragmentFunction(Some(&*function(library, "fragment_3d")?));
    d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
    d.setRasterSampleCount(samples);
    // SAFETY: attachment 0 exists.
    let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(0) };
    a.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    // The back buffer has no alpha (RGB 565): ours stays 1, so DESTALPHA reads 1 as on Windows.
    a.setWriteMask(if key.colour { MTLColorWriteMask::Red | MTLColorWriteMask::Green | MTLColorWriteMask::Blue } else { MTLColorWriteMask::None });
    if key.enabled {
        let (source, destination) = both_factors(key.source, key.destination);
        a.setBlendingEnabled(true);
        a.setSourceRGBBlendFactor(blend_factor(source));
        a.setSourceAlphaBlendFactor(blend_factor(source));
        a.setDestinationRGBBlendFactor(blend_factor(destination));
        a.setDestinationAlphaBlendFactor(blend_factor(destination));
        if plain {
            a.setSourceRGBBlendFactor(opaque_destination(source));
            a.setDestinationRGBBlendFactor(opaque_destination(destination));
        }
    }
    if plain && key.colour {
        // The twin's alpha: how much of what lay under the triangles still shows (`Crisp`).
        let (source, destination) = if key.enabled { through_factors(key.source, key.destination) } else { (MTLBlendFactor::Zero, MTLBlendFactor::Zero) };
        if !key.enabled {
            a.setBlendingEnabled(true);
            a.setSourceRGBBlendFactor(MTLBlendFactor::One);
            a.setDestinationRGBBlendFactor(MTLBlendFactor::Zero);
        }
        a.setSourceAlphaBlendFactor(source);
        a.setDestinationAlphaBlendFactor(destination);
        a.setWriteMask(MTLColorWriteMask::All);
    }
    device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline fragment_3d: {e}"))
}

/// The blends (D3DBLEND source and destination) the game draws with, those of the main menu first,
/// compiled ahead (`game_blends`); any other is compiled at its first draw.
const GAME_BLENDS: [(u32, u32); 7] = [(2, 2), (1, 4), (2, 5), (1, 5), (2, 4), (9, 1), (5, 6)];

/// The draws without blending and `GAME_BLENDS`.
fn game_blends() -> impl Iterator<Item = BlendKey> {
    let blends = GAME_BLENDS.map(|(source, destination)| BlendKey { enabled: true, source, destination, colour: true, model: false });
    [BlendKey::opaque(true)].into_iter().chain(blends)
}

/// The port's blends, compiled ahead on a thread of their own: compiled at its first draw, each
/// held up a frame in the middle of the game by 12-20 ms when macOS had not kept it.
struct BlendsAhead {
    library: Retained<ProtocolObject<dyn MTLLibrary>>,
    samples: usize,
}
// SAFETY: a Metal library may be used from any thread (Apple's documentation).
unsafe impl Send for BlendsAhead {}

/// A blend compiled ahead, on its way to the renderer; the last one is a model's drawn apart
/// (`apart.rs`), without blending.
enum CompiledBlend {
    Frame(BlendKey, Sampled),
    Apart(BlendKey, Pipeline),
}
// SAFETY: a Metal pipeline state may be used from any thread (Apple's documentation).
unsafe impl Send for CompiledBlend {}

impl BlendsAhead {
    /// `game_blends` and the depth-only pass of `ModelPass::Depths`, and a smooth model's: as the
    /// others, faded and with an effect over it.
    fn keys() -> impl Iterator<Item = BlendKey> {
        let blended = |source, destination| BlendKey { enabled: true, source, destination, colour: true, model: false };
        let models = [BlendKey::opaque(true), BlendKey::opaque(false), blended(5, 6), blended(2, 2)];
        game_blends().chain([BlendKey::opaque(false)]).chain(models.map(|k| BlendKey { model: true, ..k }))
    }

    /// Each is sent as it is ready, so a draw waits only for its own.
    fn start(self) -> std::sync::mpsc::Receiver<CompiledBlend> {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || self.compile(sender));
        receiver
    }

    /// Stops at an error (the draw that needs the blend compiles it again and reports it) and when
    /// the renderer is gone.
    fn compile(self, sender: std::sync::mpsc::Sender<CompiledBlend>) {
        let Ok(metal) = crate::platform::mac::display::metal() else { return };
        for key in BlendsAhead::keys() {
            let Ok(pipeline) = Sampled::new(self.samples, |n| blend_pipeline(&metal.device, &self.library, n, false, key)) else { return };
            if sender.send(CompiledBlend::Frame(key, pipeline)).is_err() {
                return;
            }
        }
        let key = BlendKey::opaque(true);
        if let Ok(pipeline) = blend_pipeline(&metal.device, &self.library, apart::SAMPLES, true, key) {
            // Nobody waits for it when the renderer is gone.
            _ = sender.send(CompiledBlend::Apart(key, pipeline));
        }
    }
}

/// A renderer's shaders and the pipelines made with it, all that takes long when macOS has not
/// kept them compiled from an earlier run (half a second): apart from the renderer so another thread can compile them ahead (`Shaders::original`).
pub struct Shaders {
    samples: usize,
    library: Retained<ProtocolObject<dyn MTLLibrary>>,
    pipelines: HashMap<BlendKey, Sampled>,
    clear_pipelines: [Sampled; 3],
    paint: Sampled,
    paint_upscaled: Sampled,
    plane: Sampled,
    plane_depth: Sampled,
    /// After `plane_depth`: each sample on its own side of the scenery's edges. With multisampling only.
    plane_depth_edges: Option<Pipeline>,
    plane_sprite: Sampled,
    /// A scorch mark over the plane (renderer/scorch.rs).
    scorch: Sampled,
    plane_scenery: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    depth_upscale: [Retained<ProtocolObject<dyn MTLComputePipelineState>>; 5],
    paint_overlay: Sampled,
    paint_depth: Sampled,
    shrink: Pipeline,
    shrink_color: Pipeline,
    sixteen_bit: Pipeline,
    /// With multisampling only.
    carry: Option<Pipeline>,
    crisp: Option<Crisp>,
    stretch: Sampled,
    stretch_upscaled: Sampled,
    shadow: Pipeline,
    shadow_light: Pipeline,
    shadow_light_low: Pipeline,
    outline: [Pipeline; 2],
    outline_added: [Pipeline; 2],
    light_upscale: Pipeline,
    apply_light: Pipeline,
}
// SAFETY: Metal libraries, pipeline states and textures may be used from any thread (Apple's
// documentation), and the rest is plain data; one thread at a time holds them.
unsafe impl Send for Shaders {}

impl Shaders {
    /// The original hardware look's (`Renderer::original`), for surfaces `w` pixels wide. Reads
    /// nothing of the game's state, so any thread can call it.
    pub fn original(w: usize) -> Result<Shaders, String> {
        Shaders::compile(true, 1, true, w)
    }

    /// `samples`: the multisampling asked for; `plain`: for the original hardware look; `w`: the
    /// surfaces' width.
    fn compile(affine: bool, samples: u32, plain: bool, w: usize) -> Result<Shaders, String> {
        let device = &crate::platform::mac::display::metal()?.device;
        let samples = [8, 4, 2, 1].into_iter().find(|&n| n <= samples.max(1) as usize && device.supportsTextureSampleCount(n)).unwrap_or(1);
        let source = SHADER
            .replace("INTERPOLATION", if affine { "[[center_no_perspective]]" } else { "" })
            .replace("SAMPLES", &samples.to_string());
        // The surfaces' width (widescreen.rs): GAME_W game pixels across.
        let source = format!("#define GAME_W {w}.0\n#define GAME_HALF_W {}.0\n#define GAME_LAST {}\n#define GAME_COLS {w}\n{source}", w / 2, w - 1);
        let library = device
            .newLibraryWithSource_options_error(&NSString::from_str(&source), None)
            .map_err(|e| format!("the Direct3D shader doesn't compile: {e}"))?;
        // `twin`: a pass into the twins, with that many samples.
        let pipeline = |vertex: &str, fragment: &str, colors: &[MTLPixelFormat], twin: Option<usize>, mask: MTLColorWriteMask| -> Result<Pipeline, String> {
            let d = MTLRenderPipelineDescriptor::new();
            d.setVertexFunction(Some(&*function(&library, vertex)?));
            d.setFragmentFunction(Some(&*function(&library, fragment)?));
            for (i, f) in colors.iter().enumerate() {
                // SAFETY: indexes below 8 exist.
                let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(i) };
                a.setPixelFormat(*f);
                a.setWriteMask(mask);
            }
            if let Some(samples) = twin {
                d.setRasterSampleCount(samples);
                d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            }
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
        };
        let bgra = [MTLPixelFormat::BGRA8Unorm];
        let sampled = |vertex: &str, fragment: &str, mask: MTLColorWriteMask| Sampled::new(samples, |n| pipeline(vertex, fragment, &bgra, Some(n), mask));
        let clear_pipelines = [
            sampled("vertex_clear", "fragment_clear", MTLColorWriteMask::All)?,
            sampled("vertex_clear", "fragment_clear", MTLColorWriteMask::None)?,
            sampled("vertex_clear", "fragment_clear", MTLColorWriteMask::All)?,
        ];
        let paint = sampled("vertex_full", "fragment_paint", MTLColorWriteMask::All)?;
        let paint_upscaled = sampled("vertex_full", "fragment_paint_upscaled", MTLColorWriteMask::All)?;
        let plane = sampled("vertex_full", "fragment_background_plane", MTLColorWriteMask::All)?;
        let plane_depth = sampled("vertex_full", "fragment_plane_depth", MTLColorWriteMask::None)?;
        let many = |fragment: &str, mask: MTLColorWriteMask| (samples > 1).then(|| pipeline("vertex_full", fragment, &bgra, Some(samples), mask)).transpose();
        let plane_depth_edges = many("fragment_plane_depth_edges", MTLColorWriteMask::None)?;
        let carry = many("fragment_carry", MTLColorWriteMask::All)?;
        // What lies over the twin's picture, premultiplied: a background sprite (its colours blended
        // by its upscaled shape, two frames crossfaded), a scorch mark, the interface.
        let over_twin = |fragment: &str| Sampled::new(samples, |n| {
            let d = MTLRenderPipelineDescriptor::new();
            d.setRasterSampleCount(n);
            d.setVertexFunction(Some(&*function(&library, "vertex_full")?));
            d.setFragmentFunction(Some(&*function(&library, fragment)?));
            // SAFETY: index 0 exists.
            let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(0) };
            a.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            a.setBlendingEnabled(true);
            a.setSourceRGBBlendFactor(MTLBlendFactor::One);
            a.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            a.setSourceAlphaBlendFactor(MTLBlendFactor::One);
            a.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
        });
        let plane_sprite = over_twin("fragment_plane_sprite")?;
        let scorch = over_twin("fragment_scorch")?;
        let paint_overlay = over_twin("fragment_paint_overlay")?;
        let plane_scenery = device
            .newComputePipelineStateWithFunction_error(&*function(&library, "plane_scenery")?)
            .map_err(|e| format!("no pipeline plane_scenery: {e}"))?;
        let kernel = |name: &str| {
            device.newComputePipelineStateWithFunction_error(&*function(&library, name)?).map_err(|e| format!("no pipeline {name}: {e}"))
        };
        let depth_upscale = [kernel("depth_range_x")?, kernel("depth_range_y")?, kernel("recut_votes")?, kernel("recut_depths")?, kernel("recut_edges")?];
        let paint_depth = sampled("vertex_full", "fragment_paint_depth", MTLColorWriteMask::None)?;
        let shrink = pipeline("vertex_full", "fragment_shrink", &[MTLPixelFormat::BGRA8Unorm, MTLPixelFormat::RG32Float], None, MTLColorWriteMask::All)?;
        let shrink_color = pipeline("vertex_full", "fragment_shrink_color", &[MTLPixelFormat::BGRA8Unorm], None, MTLColorWriteMask::All)?;
        let sixteen_bit = pipeline("vertex_full", "fragment_sixteen_bit", &bgra, None, MTLColorWriteMask::All)?;
        let crisp = match plain {
            true => Some(Crisp {
                before: None,
                over: None,
                paint: pipeline("vertex_full", "fragment_paint", &bgra, None, MTLColorWriteMask::All)?,
                stretch: pipeline("vertex_full", "fragment_stretch", &bgra, None, MTLColorWriteMask::All)?,
                lay: pipeline("vertex_full", "fragment_lay_3d", &bgra, None, MTLColorWriteMask::All)?,
                whole: pipeline("vertex_full", "fragment_whole", &bgra, None, MTLColorWriteMask::Alpha)?,
            }),
            false => None,
        };
        let stretch = sampled("vertex_full", "fragment_stretch", MTLColorWriteMask::All)?;
        let stretch_upscaled = sampled("vertex_full", "fragment_stretch_upscaled", MTLColorWriteMask::All)?;
        let shadow = {
            let d = MTLRenderPipelineDescriptor::new();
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
        let shadow_light = pipeline("vertex_full", "fragment_shadow_light", &[MTLPixelFormat::RG32Float], None, MTLColorWriteMask::All)?;
        let shadow_light_low = pipeline("vertex_full", "fragment_shadow_light_low", &[MTLPixelFormat::RGBA32Float], None, MTLColorWriteMask::All)?;
        // Of the models drawn from vertices, and of those the GPU works out.
        let outline = |vertex: &str| -> Result<Pipeline, String> {
            let d = MTLRenderPipelineDescriptor::new();
            d.setVertexFunction(Some(&*function(&library, vertex)?));
            d.setFragmentFunction(Some(&*function(&library, "fragment_outline")?));
            // SAFETY: attachment 0 exists.
            unsafe { d.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(MTLPixelFormat::R32Uint);
            d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline fragment_outline: {e}"))
        };
        let outline = [outline("vertex_3d")?, outline("vertex_3d_smooth")?];
        let outline_added = |vertex: &str| -> Result<Pipeline, String> {
            let d = MTLRenderPipelineDescriptor::new();
            d.setVertexFunction(Some(&*function(&library, vertex)?));
            d.setFragmentFunction(Some(&*function(&library, "fragment_outline_added")?));
            // SAFETY: attachment 0 exists.
            unsafe { d.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(MTLPixelFormat::R32Uint);
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline fragment_outline_added: {e}"))
        };
        let outline_added = [outline_added("vertex_3d")?, outline_added("vertex_3d_smooth")?];
        let light_upscale = pipeline("vertex_full", "fragment_light_upscale", &[MTLPixelFormat::RG32Float], None, MTLColorWriteMask::All)?;
        let apply_light = {
            let d = MTLRenderPipelineDescriptor::new();
            d.setVertexFunction(Some(&*function(&library, "vertex_full")?));
            d.setFragmentFunction(Some(&*function(&library, "fragment_apply_light")?));
            // SAFETY: attachment 0 exists.
            let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(0) };
            a.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            // The twin times the light (the alpha), as `shadow` blends, plus the clouds' rays.
            a.setBlendingEnabled(true);
            a.setSourceRGBBlendFactor(MTLBlendFactor::One);
            a.setDestinationRGBBlendFactor(MTLBlendFactor::SourceAlpha);
            a.setSourceAlphaBlendFactor(MTLBlendFactor::Zero);
            a.setDestinationAlphaBlendFactor(MTLBlendFactor::One);
            d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline fragment_apply_light: {e}"))?
        };
        let mut pipelines = HashMap::new();
        if plain {
            for key in game_blends() {
                pipelines.insert(key, Sampled::new(samples, |n| blend_pipeline(device, &library, n, plain, key))?);
            }
        }
        Ok(Shaders { samples, pipelines, library, clear_pipelines, paint, paint_upscaled, plane, plane_depth, plane_depth_edges, plane_sprite, scorch, plane_scenery, depth_upscale, paint_overlay, paint_depth, shrink, shrink_color, sixteen_bit, carry, crisp, stretch, stretch_upscaled, shadow, shadow_light, shadow_light_low, outline, outline_added, light_upscale, apply_light })
    }
}

impl Renderer {
    /// Sets up the GPU side. `affine`: the original's straight (not perspective-correct)
    /// interpolation; `fixed_scale`: a fixed resolution (1-8); `samples`: multisampling (1 = off;
    /// the largest the GPU supports up to it).
    pub fn new(affine: bool, fixed_scale: Option<f32>, samples: u32, filter: Filter) -> Result<Renderer, String> {
        let shaders = Shaders::compile(affine, samples, false, cols())?;
        let blends = BlendsAhead { library: shaders.library.clone(), samples: shaders.samples };
        let mut renderer = Renderer::make((affine, samples, filter), fixed_scale, false, shaders)?;
        renderer.blends_ahead = Some(blends.start());
        if crate::state().volumetric_fire {
            renderer.prepare_fire();
        }
        Ok(renderer)
    }

    /// The renderer of the original hardware look (render/original_look.rs): Direct3D as a
    /// graphics card of the time drew it, `height` lines high whatever the window's size: no
    /// multisampling, no perspective correction (the game turns it off), the game's textures as
    /// they are, 16-bit colours. `shaders`: `Shaders::original`'s.
    pub fn original(height: u32, shaders: Shaders) -> Result<Renderer, String> {
        Renderer::make((true, 1, Filter::Sharp), Some(height as f32 / H as f32), true, shaders)
    }

    /// `asked`: whether affine, the multisampling and the filter (`Renderer::asked`).
    fn make(asked: (bool, u32, Filter), fixed_scale: Option<f32>, plain: bool, shaders: Shaders) -> Result<Renderer, String> {
        let (affine, _, filter) = asked;
        let Shaders { samples, pipelines, library, clear_pipelines, paint, paint_upscaled, plane, plane_depth, plane_depth_edges, plane_sprite, scorch, plane_scenery, depth_upscale, paint_overlay, paint_depth, shrink, shrink_color, sixteen_bit, carry, crisp, stretch, stretch_upscaled, shadow, shadow_light, shadow_light_low, outline, outline_added, light_upscale, apply_light } = shaders;
        let metal = crate::platform::mac::display::metal()?;
        let (device, queue) = (metal.device.clone(), metal.queue.clone());
        let size = match fixed_scale {
            // Not lowered by the render scale.
            Some(s) if plain => ((cols() as f32 * s).round() as u32, (H as f32 * s).round() as u32),
            _ => wanted_size(fixed_scale),
        };
        let depth = depth_texture(&device, size)?;
        let shrunk_color = texture(&device, MTLPixelFormat::BGRA8Unorm, cols(), H, MTLTextureUsage::RenderTarget, MTLStorageMode::Shared)?;
        let shrunk_depth = texture(&device, MTLPixelFormat::RG32Float, cols(), H, MTLTextureUsage::RenderTarget, MTLStorageMode::Shared)?;
        let white = texture(&device, MTLPixelFormat::BGRA8Unorm, 1, 1, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared)?;
        replace(&white, 1, 1, &[0xffff_ffffu32]);
        eprintln!("gorky17: Direct3D on Metal: {}x{}, {} textures, {}{}", size.0, size.1, if affine { "affine" } else { "perspective-correct" }, if samples > 1 { format!("{samples}x multisampling") } else if crate::state().smaa && !plain { "SMAA".into() } else { "no multisampling".into() }, match filter { Filter::Sharp => "", Filter::Smooth => ", smooth filter", Filter::MetalFx => ", MetalFX upscaling" });
        Ok(Renderer {
            device,
            queue,
            library,
            size,
            fixed_scale,
            plain,
            crisp,
            samples,
            asked,
            power: Power::Standard,
            filter,
            upscaler: None,
            paint_upscaled,
            plane,
            plane_depth,
            plane_depth_edges,
            plane_sprite,
            scorch,
            plane_sprite_looks: HashMap::new(),
            plane_sprite_scalers: HashMap::new(),
            plane_scenery,
            depth_upscale,
            paint_overlay,
            targets: Vec::new(),
            depth,
            depth_ready: false,
            depth_newer: false,
            depth_mixed: vec![false; cols() * H],
            depth_repaint: false,
            all_written: false,
            exact_depth: None,
            model_pass: ModelPass::Normal,
            own: Own::default(),
            textures: HashMap::new(),
            texel_tables: HashMap::new(),
            pipelines,
            blends_ahead: None,
            depth_states: HashMap::new(),
            samplers: HashMap::new(),
            texture_dump: crate::state().dump_textures.clone().map(crate::testing::texture_study::TextureDump::new),
            finer_asked_at: 0,
            texture_upscaler: Some(crate::state().texture_scale).filter(|&s| s > 1 && !plain).map(crate::render::textures::upscale::TextureUpscaler::new),
            arrow: None,
            fonts: HashMap::new(),
            clear_pipelines,
            paint,
            paint_depth,
            shrink,
            shrink_color,
            sixteen_bit,
            carry,
            drawn: None,
            spare: None,
            laid: false,
            smaa: smaa::Smaa::new(),
            stretch,
            stretch_upscaled,
            shadow,
            shadow_light,
            apply_light,
            light: None,
            shadow_light_low,
            light_upscale,
            light_low: None,
            cloud_maps: None,
            pending_light: None,
            mist: mist::Mist::new(),
            motion_blur: motion_blur::MotionBlur::new(),
            depth_of_field: depth_of_field::DepthOfField::new(),
            bloom: bloom::Bloom::new(),
            colour_grade: None,
            screen_copies: screen_copies::ScreenCopies::default(),
            dust: dust::Dust::new(),
            effect_lights: effect_lights::EffectLights::new(),
            embers: None,
            blood: blood::Blood::default(),
            fire: fire::Fire::default(),
            pass: None,
            locked: HashMap::new(),
            pictures: Vec::new(),
            overlay_locked: HashMap::new(),
            scenery_detail: match crate::state().scenery_detail {
                s if s > 0.0 => SceneryDetail::new(&metal.device).map_err(|e| eprintln!("gorky17: warning: no scenery detail: {e}")).ok(),
                _ => None,
            },
            background_map: None,
            plane_depth_state: None,
            plane_versions: 0,
            plane_scenery_last: None,
            interface_layer: Vec::new(),
            interface_on: false,
            saved_interface: None,
            saved_letters: None,
            interface_next: false,
            screen_next: false,
            over_next: false,
            light_layers: Vec::new(),
            shadows: Vec::new(),
            background_next: false,
            fade_next: false,
            copy_next: false,
            world_shift: None,
            world_paused: false,
            depth_shift: [0.0; 2],
            paint_scratch: PaintScratch::default(),
            studied: std::collections::HashSet::new(),
            shown: Vec::new(),
            behind: Default::default(),
            frames: 0,
            shown_made: 0,
            shrunk_color,
            shrunk_depth,
            white,
            log: crate::state().log_bridge,
            log_timing: crate::state().log_bridge || crate::state().log_frame_timing,
            paint_all: crate::state().paint_all,
            scissor: std::cell::Cell::new(None),
            timing: (Vec::new(), None, std::time::Duration::ZERO),
            value_buffers: std::cell::RefCell::new(Reuse::new()),
            upscale_textures: Reuse::new(),
            upscale_inputs: Reuse::new(),
            upscale_key: Vec::new(),
            upscale_wide: None,
            whole_paints: Vec::new(),
            repeat_paints: !crate::state().original_paint_repeat,
            upscale_cache: None,
            no_metalfx: false,
            depth_buffers: Reuse::new(),
            depth_cache: None,
            depth_cache_fills: 0,
            depth_cache_current: None,
            scenery_scratch: Vec::new(),
            outline_objects: Vec::new(),
            outline_draws: Vec::new(),
            models: Default::default(),
            outlines_added: false,
            outlines: None,
            outlines_depth: None,
            outline,
            outline_added,
            apart_pipelines: HashMap::new(),
            vertex_arena: std::cell::RefCell::new(Arena { current: None, pool: Reuse::new() }),
        })
    }

    /// Where twin pixels lie in the game's picture, and the filter (the shaders' `Fit`): the
    /// twin's size, the sharp filter's whole-number prescale, the smooth filter, and a shift of
    /// the game's picture in game pixels (none here: `shifted_fit`).
    fn fit(&self) -> [f32; 6] {
        self.shifted_fit([0.0; 2])
    }

    fn shifted_fit(&self, [dx, dy]: [f32; 2]) -> [f32; 6] {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        [w, h, (w / cols() as f32).min(h / H as f32).floor().max(1.0), (self.filter == Filter::Smooth) as u32 as f32, dx, dy]
    }

    /// camera.rs: the location's world in the drawing about to start is moved by `shift` game
    /// pixels (the camera's fraction of a pixel, times the zoom; None: not moved). It applies
    /// to the paints into the render target and its depths, the zoom's stretch and every 3D
    /// draw, until the location's interface pass (`lock`) or the end of the drawing (camera.rs,
    /// `after_draw`), whichever comes first.
    pub fn set_world_shift(&mut self, shift: Option<[f32; 2]>) {
        self.world_shift = shift.filter(|s| s[0] != 0.0 || s[1] != 0.0);
    }

    /// A draw pinned to the screen inside the world's drawing (a turn text) starts (true) or
    /// ends: it is not moved with the world.
    pub fn pause_world_shift(&mut self, paused: bool) {
        self.world_paused = paused;
    }

    /// The world shift for what is drawn now.
    fn world(&self) -> Option<[f32; 2]> {
        self.world_shift.filter(|_| !self.world_paused)
    }

    fn target_index(&self, surface: u32) -> Option<usize> {
        self.targets.iter().position(|t| t.surface == surface)
    }

    /// The render pass into `target`'s twin (and the depth twin), opened if needed. A new twin
    /// is filled from guest memory first, the depth twin too the first time.
    fn encoder(&mut self, target: Mem, depth: Option<Mem>) -> Encoder {
        self.open_pass(target, depth, Covers::default())
    }

    /// Whether a draw blended as `blend` into `target` goes over an interface the window draws: what
    /// only lights up what is under it (the menu's flare over a slot's picture, a message over the
    /// inventory) is drawn into a layer of its own (`light_pass`) that the window lays over the
    /// interface; anything else goes under it. The target's index, and whether it blends as a
    /// screen (one, one minus its colour) or adds (one, one).
    fn light_over(&self, target: Mem, blend: BlendKey) -> Option<(usize, bool)> {
        let screen = match (blend.source, blend.destination) {
            (2, 2) => false,
            (2, 4) => true,
            _ => return None,
        };
        let index = self.target_index(target.surface)?;
        (blend.enabled && blend.colour && self.targets[index].noted).then_some((index, screen))
    }

    /// The pass that draws into the layer of light over target `index`'s interface: black where
    /// there is none, so adding (or, with `screen`, blending as a screen) in the layer and then the layer
    /// over the picture is the same as each draw over the picture. A new layer after more interface
    /// and after a draw that blends the other way.
    fn light_pass(&mut self, index: usize, screen: bool) -> Encoder {
        let t = &self.targets[index];
        let open = t.letters.lights.last().filter(|l| t.light_open && l.screen == screen).map(|l| l.texture.0.clone());
        if let (Some(_), Some(p)) = (&open, &self.pass) {
            if p.surface == LIGHT_LAYER {
                return p.encoder.clone();
            }
        }
        self.end_pass();
        let new = open.is_none();
        let layer = open.unwrap_or_else(|| {
            let layer = self.spare_light_layer();
            let light = crate::render::fonts::Light { texture: crate::platform::mac::display::SharedTexture(layer.clone()), screen, order: crate::render::pictures::next_order() };
            let t = &mut self.targets[index];
            t.letters.lights.push(light);
            t.light_open = true;
            layer
        });
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachment 0 exists; the textures are live, of one size.
        unsafe {
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            c.setTexture(Some(&layer));
            c.setLoadAction(if new { MTLLoadAction::Clear } else { MTLLoadAction::Load });
            c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 1.0 });
            c.setStoreAction(MTLStoreAction::Store);
            let d = pass.depthAttachment();
            d.setTexture(Some(&self.depth));
            d.setLoadAction(if self.depth_ready { MTLLoadAction::Load } else { MTLLoadAction::Clear });
            d.setClearDepth(1.0);
            d.setStoreAction(MTLStoreAction::Unknown);
        }
        let commands = command_buffer(&self.queue).expect("Direct3D on Metal: no command buffer");
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass).expect("Direct3D on Metal: no render pass");
        encoder.setViewport(MTLViewport { originX: 0.0, originY: 0.0, width: self.size.0 as f64, height: self.size.1 as f64, znear: 0.0, zfar: 1.0 });
        encoder.setDepthClipMode(MTLDepthClipMode::Clamp);
        self.pass = Some(Pass { surface: LIGHT_LAYER, commands, encoder: encoder.clone(), depths: false, many: false, undrawn: false });
        encoder
    }

    /// A layer of light no twin has and the window no longer reads, or a new one.
    fn spare_light_layer(&mut self) -> Texture {
        let size = (self.size.0 as usize, self.size.1 as usize);
        self.light_layers.retain(|(t, _)| (t.width(), t.height()) == size);
        // SAFETY: reading a shared event's value.
        let done = crate::platform::mac::display::metal().map_or(0, |m| unsafe { m.done.signaledValue() });
        let held = |t: &Texture| self.targets.iter().flat_map(|x| &x.letters.lights).any(|l| l.texture.0 == *t);
        if let Some((t, _)) = self.light_layers.iter().find(|(t, frame)| *frame <= done && !held(t)) {
            return t.clone();
        }
        let usage = MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead;
        let made = texture(&self.device, MTLPixelFormat::BGRA8Unorm, size.0, size.1, usage, MTLStorageMode::Private).expect("Direct3D on Metal: no texture for a layer of light");
        self.light_layers.push((made.clone(), 0));
        made
    }

    /// `encoder` for a draw that covers the whole twin as `covers` says: a pass opened for it does
    /// not load what the draw replaces. The colours may be drawn later in the pass, by a draw that
    /// says the same (`plane_depths`, then `plane_colours`, which clears `Pass::undrawn`).
    ///
    /// With multisampling the passes that draw the 3D scene are multisampled in tile memory only: each
    /// ends resolved into the twin's one-sample picture and depths (sample 0's, the pixel's own), and
    /// starts from them where it doesn't cover them. What is laid over the finished scene is
    /// worked out once a pixel anyway, so from the light on (`laid`) a frame's passes have one sample.
    fn open_pass(&mut self, target: Mem, depth: Option<Mem>, covers: Covers) -> Encoder {
        if let Some(p) = &self.pass {
            if p.surface == target.surface && (covers.colours || !p.undrawn) {
                return p.encoder.clone();
            }
            self.end_pass();
        }
        let new = self.target_index(target.surface).is_none();
        if new {
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            let color = twin_texture(&self.device, w, h).expect("Direct3D on Metal: no texture for a render target");
            self.targets.push(Target { surface: target.surface, color, covered: false, crisp: None, newer: false, lagging: false, marked: vec![false; cols() * H], unread: false, black: false, noted: false, light_open: false, painted: vec![0; cols() * H], drawn: vec![true; cols() * H], pending: Vec::new(), interface: false, painted_shift: [0.0; 2], letters: Default::default(), noted_on: CURRENT_SCREEN.get() });
        }
        let index = self.target_index(target.surface).expect("target");
        self.targets[index].black = false;
        // What comes from guest memory, and what waits to be laid over the scene, needs one sample.
        let fill = new || !self.depth_ready && !covers.depths;
        let waiting = [self.pending_light, self.mist.pending, self.motion_blur.pending.map(|p| p.0)].into_iter().flatten().any(|m| m.surface == target.surface);
        self.laid |= waiting;
        let many = self.samples > 1 && !fill && !self.laid;
        // The picture and depths a multisampled pass starts from, and it ends into others.
        let mut carried = None;
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        if many {
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            let (colours, depths) = self.drawn.get_or_insert_with(|| {
                let make = |format| multisampled(&self.device, format, self.size, self.samples, MTLStorageMode::Memoryless).expect("Direct3D on Metal: no multisampled texture");
                (make(MTLPixelFormat::BGRA8Unorm), make(MTLPixelFormat::Depth32Float))
            }).clone();
            if !(covers.colours && covers.depths) {
                let spare = self.spare.take().unwrap_or_else(|| {
                    (twin_texture(&self.device, w, h).expect("Direct3D on Metal: no texture for a render target"), depth_texture(&self.device, self.size).expect("Direct3D on Metal: no depth texture"))
                });
                carried = Some((std::mem::replace(&mut self.targets[index].color, spare.0), std::mem::replace(&mut self.depth, spare.1)));
            }
            // SAFETY: attachment 0 exists; the textures are live.
            unsafe {
                let c = pass.colorAttachments().objectAtIndexedSubscript(0);
                c.setTexture(Some(&colours));
                c.setResolveTexture(Some(&self.targets[index].color));
                c.setLoadAction(MTLLoadAction::Clear);
                c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 1.0 });
                // The end says what is kept (`close_pass`).
                c.setStoreAction(MTLStoreAction::Unknown);
                let d = pass.depthAttachment();
                d.setTexture(Some(&depths));
                d.setResolveTexture(Some(&self.depth));
                d.setDepthResolveFilter(MTLMultisampleDepthResolveFilter::Sample0);
                d.setLoadAction(MTLLoadAction::Clear);
                d.setClearDepth(1.0);
                d.setStoreAction(MTLStoreAction::Unknown);
            }
        } else {
            // SAFETY: as above.
            unsafe {
                let c = pass.colorAttachments().objectAtIndexedSubscript(0);
                c.setTexture(Some(&self.targets[index].color));
                c.setLoadAction(if new { MTLLoadAction::Clear } else { MTLLoadAction::Load });
                c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 1.0 });
                c.setStoreAction(MTLStoreAction::Store);
                let d = pass.depthAttachment();
                d.setTexture(Some(&self.depth));
                d.setLoadAction(if self.depth_ready && !covers.depths { MTLLoadAction::Load } else { MTLLoadAction::Clear });
                d.setClearDepth(1.0);
                d.setStoreAction(MTLStoreAction::Unknown);
            }
        }
        let commands = command_buffer(&self.queue).expect("Direct3D on Metal: no command buffer");
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass).expect("Direct3D on Metal: no render pass");
        encoder.setViewport(MTLViewport { originX: 0.0, originY: 0.0, width: self.size.0 as f64, height: self.size.1 as f64, znear: 0.0, zfar: 1.0 });
        // Pretransformed vertices aren't clipped in depth by Direct3D: clamp instead.
        encoder.setDepthClipMode(MTLDepthClipMode::Clamp);
        self.pass = Some(Pass { surface: target.surface, commands, encoder: encoder.clone(), depths: covers.depths || !self.depth_ready, many, undrawn: many && covers.colours && covers.depths });
        if let (Some((colours, depths)), Some(carry)) = (carried, &self.carry) {
            encoder.setRenderPipelineState(carry);
            encoder.setDepthStencilState(Some(&self.depth_state(8, true)));
            // SAFETY: textures 0 and 1 as the shader declares them, the twin's size.
            unsafe {
                encoder.setFragmentTexture_atIndex(Some(&colours), 0);
                encoder.setFragmentTexture_atIndex(Some(&depths), 1);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            }
            self.spare = Some((colours, depths));
        }
        if self.pending_light.is_some_and(|m| m.surface == target.surface) {
            self.pending_light = None;
            self.apply_light(&encoder);
        }
        if self.mist.pending.is_some_and(|m| m.surface == target.surface) {
            self.mist.pending = None;
            self.apply_mist(&encoder);
        }
        if let Some((_, scissor)) = self.motion_blur.pending.take_if(|p| p.0.surface == target.surface) {
            self.apply_motion_blur(&encoder, scissor);
        }
        if self.depth_of_field.pending.take_if(|m| m.surface == target.surface).is_some() {
            self.apply_depth_of_field(&encoder);
        }
        if let Some((_, strength)) = self.bloom.pending.take_if(|p| p.0.surface == target.surface) {
            self.apply_bloom(&encoder, strength);
        }
        if new {
            let all = read_surface(target.pixels, target.pitch);
            self.paint_pixels(&encoder, index, &all, None, false, [0.0; 2]);
        }
        if covers.depths {
            self.depth_ready = true;
        }
        if !self.depth_ready {
            if let Some(d) = depth {
                let all = read_surface(d.pixels, d.pitch);
                self.paint_depths(&encoder, &all, None, false, [0.0; 2]);
            }
            self.depth_ready = true;
        }
        if fill && self.samples > 1 && !self.laid {
            // Filled from guest memory: the 3D scene's pass follows.
            self.end_pass();
            return self.open_pass(target, depth, covers);
        }
        encoder
    }

    /// The shadow map's command buffers (render/shadows/map.rs): counted in the bridge timing like the
    /// renderer's own.
    pub fn note_committed(&mut self, what: &'static str, commands: &CommandBuffer) {
        self.committed(what, commands);
    }

    /// `--log-bridge`, `--log-frame-timing`, the fps overlay: `commands` was committed; its GPU
    /// time is counted at a Flip once done.
    fn committed(&mut self, what: &'static str, commands: &CommandBuffer) {
        if self.log_timing || crate::testing::fps_overlay::enabled() {
            self.timing.0.push((what, commands.clone()));
        }
    }

    /// `--log-bridge` and `--log-frame-timing`, at a Flip: the time since the last Flip, the time the CPU waited for the
    /// GPU in it, and the GPU's busy time of the command buffers finished since (summed, and
    /// from the first one's start to the last one's end).
    /// The fps overlay (fps_overlay.rs) gets the same GPU and waiting times.
    fn log_timing(&mut self) {
        self.timing.2 += std::time::Duration::from_nanos(QUEUE_WAIT.swap(0, std::sync::atomic::Ordering::Relaxed));
        let overlay = crate::testing::fps_overlay::enabled();
        if !self.log_timing && !overlay {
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
            crate::testing::fps_overlay::game_gpu(&spans, self.timing.2);
        }
        if !self.log_timing {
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
            crate::platform::mac::display::metal().map(|m| unsafe { m.done.signaledValue() }).unwrap_or(0),
            self.frames,
            self.shown_made
        );
        self.timing.1 = Some(now);
        self.timing.2 = std::time::Duration::ZERO;
    }

    /// The open pass ends, its picture and depths kept for the next one.
    fn end_pass(&mut self) {
        self.close_pass(false);
    }

    /// The frame's last pass ends. Where its background covered the twin (`Target::covered`) the
    /// next frame's will too, but for a change of scene: the depths, which that frame would only draw
    /// over, are not kept. For anything else drawn next `open_pass` makes them from guest memory (`depth_ready`).
    fn end_frame(&mut self) {
        self.close_pass(true);
        self.laid = false;
        self.smaa.new_frame();
        for t in &mut self.targets {
            t.covered = false;
        }
    }

    /// Before a command buffer that reads the depth twin and is committed ahead of the open pass:
    /// that pass ends only if the reader needs something of it, the depths or the bodies'
    /// outlines (`draw_outlines`). Otherwise it goes on, and the twin is not stored and loaded once more.
    fn end_pass_for_depths(&mut self) {
        if self.pass.as_ref().is_some_and(|p| p.depths) || !self.outline_draws.is_empty() {
            self.end_pass();
        }
    }

    /// The open pass has written depths (`Pass::depths`).
    fn wrote_depths(&mut self) {
        if let Some(p) = &mut self.pass {
            p.depths = true;
        }
    }

    fn close_pass(&mut self, last: bool) {
        if let Some(p) = self.pass.take() {
            // An option that reads the depths back needs them (`lock`).
            let last_depths = last && !crate::state().original_depth_lock && self.exact_depth.is_none();
            let covered = !p.undrawn && self.targets.iter().any(|t| t.surface == p.surface && t.covered);
            let drop_depths = last_depths && covered;
            // SAFETY: attachment 0 exists; it and the depth were given unknown store actions (`open_pass`).
            unsafe {
                if p.many {
                    // (Undrawn: the twin's picture stays as it is.)
                    p.encoder.setColorStoreAction_atIndex(if p.undrawn { MTLStoreAction::DontCare } else { MTLStoreAction::MultisampleResolve }, 0);
                }
                let keep = if p.many { MTLStoreAction::MultisampleResolve } else { MTLStoreAction::Store };
                p.encoder.setDepthStoreAction(if drop_depths { MTLStoreAction::DontCare } else { keep });
            }
            if drop_depths {
                self.depth_ready = false;
                self.depth_mixed.fill(true);
            }
            p.encoder.endEncoding();
            // Submitted first, so the pass finds them drawn.
            self.draw_outlines();
            p.commands.commit();
            self.committed("pass", &p.commands);
        }
    }

    /// The number of `object` among the open pass's outlines, even, or of the weapon in its hands,
    /// one more (0: no room for more), and their texture made if needed. The pass's first forgets
    /// the pass before's, but for a body fading out, which is drawn after the others: it joins them.
    fn outline_number(&mut self, object: WorldObject, weapon: bool, fading: bool) -> u32 {
        if !self.outlines_ready(fading) {
            return 0;
        }
        let at = self.outline_objects.iter().position(|b| b.object == object).unwrap_or_else(|| {
            self.outline_objects.push(crate::render::flame::Body { object, fading, spread: Default::default() });
            self.outline_objects.len() - 1
        });
        if at < 126 { 2 * (at as u32 + 1) + weapon as u32 } else { 0 }
    }

    /// For a draw about to join the outlines: whether there is a texture for them.
    fn outlines_ready(&mut self, fading: bool) -> bool {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        if self.outlines.as_ref().is_none_or(|t| (t.width(), t.height()) != (w, h)) {
            self.outlines_depth = texture(&self.device, MTLPixelFormat::Depth32Float, w, h, MTLTextureUsage::RenderTarget, MTLStorageMode::Memoryless).ok();
            self.outlines = texture(&self.device, MTLPixelFormat::R32Uint, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
            // Nothing is in the new one, so nothing can be added to it.
            if self.outline_draws.is_empty() {
                self.outline_objects.clear();
            }
        }
        if self.outlines.is_none() || self.outlines_depth.is_none() {
            return false;
        }
        if self.outline_draws.is_empty() {
            self.outlines_added = fading && !self.outline_objects.is_empty();
            if !self.outlines_added {
                self.outline_objects.clear();
            }
        }
        true
    }

    /// The bodies the ended pass drew, into `outlines` (`fragment_outline`), in
    /// a command buffer of its own the caller submits the pass after: their draws read the whole
    /// figure's outline of this very frame, though most of it is drawn after them. Those added
    /// to the pass before's (`outlines_added`) go in where they are nearer than what is there.
    fn draw_outlines(&mut self) {
        if self.outline_draws.is_empty() {
            return;
        }
        let draws = std::mem::take(&mut self.outline_draws);
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachment 0 exists; the textures are live.
        unsafe {
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            c.setTexture(self.outlines.as_deref());
            c.setLoadAction(if self.outlines_added { MTLLoadAction::Load } else { MTLLoadAction::Clear });
            c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
            c.setStoreAction(MTLStoreAction::Store);
            if !self.outlines_added {
                let d = pass.depthAttachment();
                d.setTexture(self.outlines_depth.as_deref());
                d.setLoadAction(MTLLoadAction::Clear);
                d.setClearDepth(1.0);
                d.setStoreAction(MTLStoreAction::DontCare);
            }
        }
        let commands = command_buffer(&self.queue).expect("Direct3D on Metal: no command buffer");
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass).expect("Direct3D on Metal: no render pass");
        encoder.setDepthClipMode(MTLDepthClipMode::Clamp);
        if !self.outlines_added {
            encoder.setDepthStencilState(Some(&self.cached_depth_state(4, true)));
        }
        let pipelines = if self.outlines_added { &self.outline_added } else { &self.outline };
        let point_size = 1.0f32;
        // SAFETY: the pass's own vertices and indices, as its draws gave them.
        unsafe {
            encoder.setVertexBytes_length_atIndex(NonNull::from(&point_size).cast(), 4, 1);
            for d in &draws {
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&d.number).cast(), 4, 0);
                match &d.mesh {
                    Drawn::Vertices { primitive, vertices, indices, count } => {
                        encoder.setRenderPipelineState(&pipelines[0]);
                        encoder.setVertexBuffer_offset_atIndex(Some(&vertices.0), vertices.1, 0);
                        match indices {
                            Some((buffer, offset)) => encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset(*primitive, *count, MTLIndexType::UInt16, buffer, *offset),
                            None => encoder.drawPrimitives_vertexStart_vertexCount(*primitive, 0, *count),
                        }
                    }
                    Drawn::Model(model) => {
                        encoder.setRenderPipelineState(&pipelines[1]);
                        self.draw_model(&encoder, model);
                    }
                }
            }
        }
        encoder.endEncoding();
        commands.commit();
        self.committed("outlines", &commands);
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
    fn paint_pixels(&mut self, encoder: &Encoder, index: usize, pixels: &[u16], before: Option<&[u16]>, overlay: bool, shift: [f32; 2]) -> usize {
        // Only the rows between the first and the last changed one are compared and grown
        // (`all_written`: every row).
        let (y0, y1) = match before.filter(|_| !self.all_written) {
            Some(b) => match changed_rows(pixels, b) {
                Some(rows) => rows,
                None => return 0,
            },
            None => (0, H),
        };
        // The work buffers are the renderer's, kept from one call to the next (a fresh 300 KB
        // to 1.2 MB each time was page faults and zeroing: 5% of the game thread).
        let mut s = std::mem::take(&mut self.paint_scratch);
        let n = self.paint_pixels_with(&mut s, encoder, index, pixels, before, overlay, (y0, y1), shift);
        self.paint_scratch = s;
        n
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_pixels_with(&mut self, s: &mut PaintScratch, encoder: &Encoder, index: usize, pixels: &[u16], before: Option<&[u16]>, overlay: bool, (y0, y1): (usize, usize), shift: [f32; 2]) -> usize {
        let total = cols() * H;
        // `changed`: the game wrote the pixel; `needed`: and the twin doesn't show that colour
        // already (painted with it and not drawn over since). An overlay reads only its rows
        // y0..y1, so only those are cleared.
        s.changed.resize(total, 0);
        s.needed.resize(total, 0);
        let used = if overlay { y0 * cols()..y1 * cols() } else { 0..total };
        s.changed[used.clone()].fill(0);
        s.needed[used].fill(0);
        let mut n = 0;
        // A twin painted with another world shift shows each colour somewhere else: every pixel
        // the game wrote is painted again. For the location's background that is all of them:
        // the game draws it whole over memory still holding the last read's MARKed colours.
        let moved = self.targets[index].painted_shift != shift;
        self.targets[index].painted_shift = shift;
        self.mark_drawn(index);
        // A paint over all the rows (the location's background, which the game draws whole) is
        // kept for the next (`WholePaint`), and repeats the last one when it would be the same:
        // compared while the masks are made.
        let filter = self.paint_filter(index);
        let active = (crate::game::widescreen::active() as usize).min(cols());
        let whole = !overlay && before.is_some() && (y0, y1) == (0, H) && self.repeat_paints;
        let kept = self.whole_paints.iter().position(|w| w.index == index).filter(|&i| {
            let w = &self.whole_paints[i];
            whole && w.changed.len() == total && w.shift == shift && w.filter == filter && w.end == active
        });
        let mut differ = 0u16;
        let every = self.all_written;
        let t = &self.targets[index];
        match before {
            Some(b) if kept.is_some() => {
                let w = &self.whole_paints[kept.expect("kept")];
                let all = (self.paint_all || moved || every) as u8;
                for y in 0..H {
                    let row = y * cols()..(y + 1) * cols();
                    let (px, bf, pc, dr, mk) = (&pixels[row.clone()], &b[row.clone()], &t.painted[row.clone()], &t.drawn[row.clone()], &t.marked[row.clone()]);
                    let (ch, nd) = (&mut s.changed[row.clone()], &mut s.needed[row.clone()]);
                    let (wc, wn, co) = (&w.changed[row.clone()], &w.needed[row.clone()], &w.colours[row.clone()]);
                    // The masks as below, each compared with the kept paint's; then the colours
                    // (`paint_pixels_with`'s `r`) within the frame's width. Without short-circuits,
                    // over slices of one length: vector operations.
                    let (mut count, mut masks) = (0u32, 0u8);
                    for (i, &p) in px.iter().enumerate() {
                        let written = (p != bf[i]) as u8 | all;
                        let need = written & (all | (p != pc[i]) as u8 | dr[i] as u8);
                        ch[i] = written;
                        nd[i] = need;
                        count += need as u32;
                        masks |= (written ^ wc[i]) | (need ^ wn[i]);
                    }
                    let mut colours = 0u16;
                    for (i, &p) in px[..active].iter().enumerate() {
                        let unwritten = 1 ^ ch[i];
                        colours |= p ^ (MARK & 0u16.wrapping_sub((unwritten & mk[i] as u8) as u16)) ^ co[i];
                    }
                    differ |= colours | masks as u16;
                    n += count as usize;
                }
            }
            Some(b) => {
                for y in y0..y1 {
                    let row = y * cols()..(y + 1) * cols();
                    if !every && pixels[row.clone()] == b[row.clone()] {
                        continue;
                    }
                    let (px, bf) = (&pixels[row.clone()], &b[row.clone()]);
                    let (pc, dr) = (&t.painted[row.clone()], &t.drawn[row.clone()]);
                    let (ch, nd) = (&mut s.changed[row.clone()], &mut s.needed[row.clone()]);
                    let all = self.paint_all || moved || every;
                    // Without short-circuits and with every slice as long as the row, the
                    // compiler turns this into vector operations.
                    let mut count = 0u32;
                    for (i, &p) in px.iter().enumerate() {
                        let written = p != bf[i] || every;
                        let need = written & (all | (p != pc[i]) | dr[i]);
                        ch[i] = written as u8;
                        nd[i] = need as u8;
                        count += need as u32;
                    }
                    n += count as usize;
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
        self.paint_crisp(index, &s.needed, pixels, (y0, y1), shift);
        if let (Some(k), 0) = (kept, differ) {
            self.repeat_paint(encoder, index, k, &s.changed, shift);
            return n;
        }
        // An overlay (the write-only Lock) paints only what the game wrote: the neighbours' own
        // colours in guest memory are the background's, not the GPU's picture.
        let painted: &[u8] = if overlay || before.is_none() {
            &s.needed
        } else {
            grow_into(&s.needed, reach(filter), (y0, y1), &mut s.across, &mut s.painted);
            &s.painted
        };
        let mut bounds = [cols(), H, 0, 0];
        // Right of the frame's width (a 640 screen such as the menu over a wide location), the
        // game's pixels are not part of the picture: neither painted (their bookkeeping stays, so
        // a wider frame later paints them as before) nor read by the filter beside the frame's
        // last column, which gets black there instead. The menu's flare writes up to column 643
        // (clipped to the surface, not the screen), and the location stays in those columns:
        // both showed as a thin light line at the menu's right edge.
        // One 0xAARRGGBB value per game pixel, written straight into the pass's values buffer
        // (stale contents: one the GPU is done with): alpha 0xff where painted. An overlay's
        // shader reads only the alpha of the pixels it doesn't paint, so those are 0 and only the
        // changed rows are visited; the shadow's darkened pixels are black with less alpha.
        // Its pass reads no row more than OVERLAY_REACH from them (its scissor and filter),
        // so only those rows around them are cleared.
        let values = self.values_buffer(total * 4);
        // SAFETY: a buffer no command buffer uses (`values_buffer`), of `total` values.
        let out_all = unsafe { contents_mut::<u32>(&values, total) };
        if overlay {
            out_all[y0.saturating_sub(OVERLAY_REACH) * cols()..y0 * cols()].fill(0);
            out_all[y1 * cols()..(y1 + OVERLAY_REACH).min(H) * cols()].fill(0);
        }
        let rows = if overlay { y0..y1 } else { 0..H };
        let end = active.min(cols());
        // MetalFX's picture (the background's paint): the colours the twin shows, black right of
        // the frame's width, compared row by row with the last one's (`upscale_key`), which they
        // replace. `same`: no row differs, so the cached upscale serves (`upscaled_key`).
        let upscale = !overlay && filter == Filter::MetalFx;
        let mut key = std::mem::take(&mut self.upscale_key);
        let mut same = upscale && key.len() == total;
        if upscale && key.len() != total {
            key.clear();
            key.resize(total, 0);
        }
        s.row.clear();
        s.row.resize(cols(), 0);
        let t = &mut self.targets[index];
        for y in rows {
            let o = y * cols();
            let (px, ch, pa) = (&pixels[o..o + cols()], &s.changed[o..o + cols()], &painted[o..o + cols()]);
            let (mk, pc, dr) = (&mut t.marked[o..o + cols()], &mut t.painted[o..o + cols()], &mut t.drawn[o..o + cols()]);
            let out = &mut out_all[o..o + cols()];
            // Per pixel: the colour the game sees (its own where it wrote, else the shrunk colour
            // with the mark taken off; a written pixel is no longer marked), its value (alpha
            // 0xff where painted; an overlay leaves the others 0, its shader reads only their
            // alpha) and the painted pixels' bookkeeping. One loop over slices of one length,
            // its choices made with masks of 0 or all ones rather than branches or bool logic,
            // so that the compiler turns it into vector operations (`changed` and `painted` are
            // 0 or 1; zipped loops or bool logic stay scalar, several times slower).
            let keep = if overlay { 0 } else { u32::MAX };
            {
                let (px, ch, pa, mk, pc, dr, out) = (&px[..end], &ch[..end], &pa[..end], &mut mk[..end], &mut pc[..end], &mut dr[..end], &mut out[..end]);
                let kr = &mut s.row[..end];
                for (i, &p) in px.iter().enumerate() {
                    let unwritten = 1 ^ ch[i];
                    let m = mk[i] as u8;
                    let r = p ^ (MARK & 0u16.wrapping_sub((unwritten & m) as u16));
                    mk[i] = m & unwritten != 0;
                    let a = pa[i];
                    let v = widen565(r);
                    let (a16, a32) = (0u16.wrapping_sub(a as u16), 0u32.wrapping_sub(a as u32));
                    pc[i] = (r & a16) | (pc[i] & !a16);
                    dr[i] = dr[i] as u8 & (1 ^ a) != 0;
                    out[i] = ((0xff00_0000 | v) & a32) | (v & keep & !a32);
                    kr[i] = r;
                }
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
            if upscale {
                let k = &mut key[o..o + cols()];
                if *k != s.row[..] {
                    k.copy_from_slice(&s.row);
                    same = false;
                }
            }
            if whole {
                s.colours.resize(total, 0);
                s.colours[o..o + cols()].copy_from_slice(&s.row);
            }
            let lo = pa[..end].iter().position(|&v| v != 0).unwrap_or(cols());
            let hi = pa[..end].iter().rposition(|&v| v != 0).map_or(0, |x| x + 1);
            if hi > lo {
                bounds = [bounds[0].min(lo), bounds[1].min(y), bounds[2].max(hi), bounds[3].max(y + 1)];
            }
        }
        self.upscale_key = key;
        self.upscale_wide = None;
        // A shifted picture reaches the twin's pixels beside its painted rectangle too.
        if shift != [0.0; 2] {
            bounds = [bounds[0].saturating_sub(1), bounds[1].saturating_sub(1), (bounds[2] + 1).min(cols()), (bounds[3] + 1).min(H)];
        }
        // An overlay painting nothing inside the frame's width (its scissor would be empty,
        // and the pass without one would read rows not written) has nothing to show.
        if overlay && (bounds[0] >= bounds[2] || bounds[1] >= bounds[3]) {
            return n;
        }
        self.scissor.set(Some(bounds));
        if overlay {
            self.encode_full(encoder, &self.paint_overlay, &values, &self.shifted_fit(shift), self.depth_state(8, false));
            self.keep_values(&values);
        } else {
            self.encode_picture(encoder, &values, upscale, same, shift);
            // A whole paint is kept for `repeat_paint`; the one it replaces, or any other, goes
            // back for reuse (its vectors kept for the next, without new memory every frame).
            let old = self.whole_paints.iter().position(|w| w.index == index).map(|i| self.whole_paints.swap_remove(i));
            if let Some(o) = &old {
                self.keep_values(&o.values);
            }
            if whole {
                let (mut ch, mut nd, mut pa, mut co) = old.map(|o| (o.changed, o.needed, o.painted, o.colours)).unwrap_or_default();
                for (to, from) in [(&mut ch, &s.changed[..]), (&mut nd, &s.needed[..]), (&mut pa, painted)] {
                    to.clear();
                    to.extend_from_slice(from);
                }
                std::mem::swap(&mut co, &mut s.colours);
                let all_painted = (0..H).all(|y| pa[y * cols()..y * cols() + end].iter().all(|&a| a != 0));
                self.whole_paints.push(WholePaint { index, changed: ch, needed: nd, painted: pa, colours: co, all_painted, values, shift, filter, end, bounds });
            } else {
                self.keep_values(&values);
            }
        }
        self.scissor.set(None);
        n
    }

    /// The location's picture painted from `values`: through MetalFX's upscale of `upscale_key`
    /// (`same`: unchanged since the last, whose upscale serves) or the paint's own filter.
    fn encode_picture(&mut self, encoder: &Encoder, values: &Buffer, upscale: bool, same: bool, shift: [f32; 2]) {
        let fit = self.shifted_fit(shift);
        match upscale.then(|| self.upscaled_key(same)).flatten() {
            Some(upscaled) => {
                // SAFETY: texture 0 is the shader's `upscaled`, the twin's size.
                unsafe { encoder.setFragmentTexture_atIndex(Some(&upscaled), 0) };
                self.encode_full(encoder, &self.paint_upscaled, values, &fit, self.depth_state(8, false));
            }
            None => self.encode_full(encoder, &self.paint, values, &fit, self.depth_state(8, false)),
        }
    }

    /// The kept whole paint `kept` (`whole_paints`) again, for a paint found the same while its
    /// masks were made (`paint_pixels_with`): the same pixels written and needed, the same
    /// colours, shift, filter and frame width. Its values, scissor and MetalFX picture then come
    /// out the same, so the kept values buffer serves, and only the twin's bookkeeping is set as
    /// the paint would leave it (the filter's growth and the values loop are most of the paint's
    /// cost). With the camera still, this is nearly every frame of a location: the game redraws
    /// the same background each time, and the twin needs it all again after the 3D drawing.
    fn repeat_paint(&mut self, encoder: &Encoder, index: usize, kept: usize, changed: &[u8], shift: [f32; 2]) {
        let w = &self.whole_paints[kept];
        let (end, bounds, values, filter) = (w.end, w.bounds, w.values.clone(), w.filter);
        // As `paint_pixels_with` leaves it: written pixels no longer marked; where painted, the
        // colour painted and not drawn over since (within the frame's width).
        let t = &mut self.targets[index];
        let changed = &changed[..t.marked.len()];
        let mk = &mut t.marked[..changed.len()];
        for (i, &c) in changed.iter().enumerate() {
            mk[i] = mk[i] as u8 & (1 ^ c) != 0;
        }
        for y in 0..H {
            let o = y * cols();
            let (co, pa) = (&w.colours[o..o + end], &w.painted[o..o + end]);
            let (pc, dr) = (&mut t.painted[o..o + end], &mut t.drawn[o..o + end]);
            if w.all_painted {
                pc.copy_from_slice(co);
                dr.fill(false);
                continue;
            }
            for (i, &a) in pa.iter().enumerate() {
                let a16 = 0u16.wrapping_sub(a as u16);
                pc[i] = (co[i] & a16) | (pc[i] & !a16);
                dr[i] = dr[i] as u8 & (1 ^ a) != 0;
            }
        }
        // MetalFX's picture is these colours; the other twin's paint may have given it others.
        let upscale = filter == Filter::MetalFx;
        let same = upscale && self.upscale_key == w.colours;
        if upscale && !same {
            self.upscale_key.clone_from(&w.colours);
            self.upscale_wide = None;
        }
        self.scissor.set(Some(bounds));
        self.encode_picture(encoder, &values, upscale, same, shift);
        self.scissor.set(None);
    }

    /// The filter a paint into target `index` uses. `--filter` (MetalFX by default) for the
    /// location's background (screen 1, battles too, before the 3D picture is shrunk for the
    /// interface over it) and the main menu (screen 3, which is also the in-game menu). Any
    /// other screen's picture (the inventory, the credits) is interface: MetalFX with
    /// `upscale-interface`, else the sharp filter, which shows pixel art as crisp blocks (or
    /// `--filter smooth`'s). The interface over the 3D scene is the sharp filter's: MetalFX of the
    /// whole picture would upscale the 3D picture a second time. With `gpu-interface` the window
    /// draws all of the interface upscaled (render/pictures.rs) and its Locks paint nothing.
    fn paint_filter(&self, index: usize) -> Filter {
        let interface = if self.filter == Filter::MetalFx { Filter::Sharp } else { self.filter };
        match CURRENT_SCREEN.get() {
            MENU_SCREEN => self.filter,
            LOCATION_SCREEN if !self.targets[index].interface => self.filter,
            LOCATION_SCREEN => interface,
            _ if self.upscale_interface() => Filter::MetalFx,
            _ => interface,
        }
    }

    /// `upscale-interface`, while MetalFX is available.
    fn upscale_interface(&self) -> bool {
        crate::state().upscale_interface && !self.no_metalfx
    }

    /// MetalFX's scaler from the 640×480 picture (cols() × 480) to the twins' size is made; false
    /// if MetalFX can't (said once; from then on every paint is sharp bilinear or smooth).
    fn upscaler_ready(&mut self) -> bool {
        if self.no_metalfx {
            return false;
        }
        if self.upscaler.as_ref().is_none_or(|u| u.size != self.size || u.input != (cols() as u32, H as u32)) {
            match Upscaler::new(&self.device, (cols() as u32, H as u32), self.size) {
                Ok(u) => self.upscaler = Some(u),
                Err(e) => {
                    eprintln!("gorky17: warning: {e}; sharp bilinear instead");
                    self.no_metalfx = true;
                    if self.filter == Filter::MetalFx {
                        self.filter = Filter::Sharp;
                    }
                    return false;
                }
            }
        }
        true
    }

    /// --filter metalfx: the whole 640×480 picture (`key`, the game's colours: the zoom's; `wide`,
    /// their 0xAARRGGBB values with the 8-bit colours known) upscaled by MetalFX (`upscaled_key`).
    fn upscaled(&mut self, key: Vec<u16>, wide: Vec<u32>) -> Option<Texture> {
        if self.filter != Filter::MetalFx {
            return None;
        }
        let same = key == self.upscale_key && self.upscale_wide.as_ref() == Some(&wide);
        self.upscale_key = key;
        self.upscale_wide = Some(wide);
        self.upscaled_key(same)
    }

    /// --filter metalfx: the whole 640×480 picture in `upscale_key` upscaled by MetalFX to the
    /// twins' size, in a command buffer committed now, so before the open pass that reads it:
    /// the picture's opaque 0xAARRGGBB values copied into MetalFX's input texture on the GPU (no
    /// texture upload on the CPU), then upscaled. A new output each time (a pass may paint more
    /// than once). `same`: the picture is the one of the cached output, if any (the background
    /// of a camera standing still): MetalFX's spatial upscale is a function of its input, so
    /// that output serves. None: other filters, or MetalFX can't (said once; then sharp
    /// bilinear).
    fn upscaled_key(&mut self, same: bool) -> Option<Texture> {
        if self.no_metalfx {
            return None;
        }
        let size = (self.size.0 as usize, self.size.1 as usize);
        if let Some(c) = self.upscale_cache.as_ref().filter(|c| same && c.size == size) {
            return Some(c.output.clone());
        }
        // The cached output is another picture's now: its textures are free again when the open
        // pass that may read it is done (it runs after the upscale).
        if let Some(old) = self.upscale_cache.take() {
            if let Some(p) = &self.pass {
                self.upscale_textures.keep((old.input, old.output), p.commands.clone());
            }
        }
        if !self.upscaler_ready() {
            return None;
        }
        let n = cols() * H;
        let opaque = self.upscale_inputs.take_fitting(|b| b.length() == n * 4).unwrap_or_else(|| new_buffer(&self.device, n * 4));
        // SAFETY: a buffer no command buffer uses (`take_fitting`), of `n` values.
        let out = unsafe { contents_mut::<u32>(&opaque, n) };
        match self.upscale_wide.as_ref().filter(|w| w.len() == n) {
            Some(wide) => out.copy_from_slice(wide),
            None => {
                for (o, &k) in out.iter_mut().zip(&self.upscale_key) {
                    *o = 0xff00_0000 | widen565(k);
                }
            }
        }
        let u = self.upscaler.as_ref().expect("upscaler");
        let (input, output) = match self.upscale_textures.take().filter(|(_, o)| (o.width(), o.height()) == size) {
            Some(pair) => pair,
            None => (
                texture(&self.device, MTLPixelFormat::BGRA8Unorm, cols(), H, u.input_usage | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok()?,
                texture(&self.device, MTLPixelFormat::BGRA8Unorm, size.0, size.1, u.output_usage | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok()?,
            ),
        };
        let commands = command_buffer(&self.queue).expect("Direct3D on Metal: no command buffer");
        let blit = commands.blitCommandEncoder().expect("Direct3D on Metal: no blit encoder");
        // SAFETY: the buffer holds cols() × 480 values, rows of cols() × 4 bytes; the texture is
        // that size, BGRA 8 (the values' byte order).
        unsafe {
            blit.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                &opaque, 0, cols() * 4, n * 4, MTLSize { width: cols(), height: H, depth: 1 }, &input, 0, 0, MTLOrigin { x: 0, y: 0, z: 0 },
            );
        }
        blit.endEncoding();
        u.encode_into(&commands, &input, &output);
        commands.commit();
        self.committed("upscale", &commands);
        self.upscale_inputs.keep(opaque, commands.clone());
        self.upscale_cache = Some(UpscaleCache { input, output: output.clone(), size });
        Some(output)
    }

    /// The same for depths (16-bit, 0..65535 = 0..1). A mixed block (`depth_mixed`) is
    /// painted even if its value didn't change: guest memory has only its middle depth, so the
    /// game may have written exactly that, and the block's other depths (left from an earlier
    /// frame, a step nearer or farther) would make the next triangles on the ground fail the
    /// depth test in streaks.
    fn paint_depths(&mut self, encoder: &Encoder, depths: &[u16], before: Option<&[u16]>, repaint: bool, shift: [f32; 2]) -> usize {
        // Depths painted with another world shift lie elsewhere in the twin: all painted again.
        if self.depth_shift != shift {
            self.depth_shift = shift;
            self.depth_mixed.fill(true);
        }
        self.wrote_depths();
        let fit = self.shifted_fit(shift);
        if repaint {
            // Every depth is painted (the Z-buffer's Lock skipped its shrink): the game writes
            // the same depths every frame while the camera stands still, so the last frame's
            // values buffer (never written again, so the GPU may still read it) serves.
            self.depth_mixed.fill(false);
            let buffer = match self.depth_cache.as_ref().filter(|(d, _)| d.as_slice() == depths) {
                Some((_, b)) => b.clone(),
                None => self.cache_depths(depths),
            };
            self.encode_full(encoder, &self.paint_depth, &buffer, &fit, self.depth_state(8, true));
            return depths.len();
        }
        let mut n = 0;
        let values = self.values_buffer(depths.len() * 4);
        // SAFETY: a buffer no command buffer uses (`values_buffer`), of that many values.
        let out = unsafe { contents_mut::<f32>(&values, depths.len()) };
        for (i, (v, &z)) in out.iter_mut().zip(depths).enumerate() {
            *v = if before.is_some_and(|b| b[i] == z) && !self.depth_mixed[i] {
                -1.0
            } else {
                n += 1;
                self.depth_mixed[i] = false;
                z as f32 / 65535.0
            };
        }
        if n > 0 {
            self.encode_full(encoder, &self.paint_depth, &values, &fit, self.depth_state(8, true));
            // Over the plane's depths: the background sprites' own, which the shadow pass's
            // scenery takes too (`scenery_values`); held, not reused, while they stand.
            match self.plane_depth_state.as_mut().filter(|p| p.locked.is_some()) {
                Some(p) => {
                    p.objects = Some(values);
                    self.plane_versions += 1;
                    p.version = self.plane_versions;
                }
                None => self.keep_values(&values),
            }
        }
        n
    }

    /// `depths` (cols() × 480) into the depth cache, with their values buffer (0..1 floats)
    /// filled into one the GPU is done with. The one it replaces is reused once the open pass,
    /// committed after every earlier reader of it, is done.
    fn cache_depths(&mut self, depths: &[u16]) -> Buffer {
        self.depth_cache_fills += 1;
        let bytes = depths.len() * 4;
        let b = self.depth_buffers.take_fitting(|b| b.length() == bytes).unwrap_or_else(|| new_buffer(&self.device, bytes));
        // SAFETY: a buffer no command buffer uses (new, or taken from `depth_buffers`).
        for (v, &z) in unsafe { contents_mut::<f32>(&b, depths.len()) }.iter_mut().zip(depths) {
            *v = z as f32 / 65535.0;
        }
        match self.depth_cache.as_mut() {
            Some((d, old)) => {
                d.clear();
                d.extend_from_slice(depths);
                let old = std::mem::replace(old, b.clone());
                if let Some(p) = &self.pass {
                    self.depth_buffers.keep(old, p.commands.clone());
                }
            }
            None => self.depth_cache = Some((depths.to_vec(), b.clone())),
        }
        b
    }

    /// A pass over the whole twin: `values` (640×480) as buffer 0, `params` (the shader's
    /// `Fit` or `Stretch`) as buffer 1.
    fn full_pass_with<T: Copy, P>(&self, encoder: &Encoder, pipeline: &Sampled, values: &[T], params: &P, depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>) {
        let buffer = self.values_buffer(std::mem::size_of_val(values));
        // SAFETY: a buffer no command buffer uses (`values_buffer`), of that many values.
        unsafe { contents_mut::<T>(&buffer, values.len()) }.copy_from_slice(values);
        self.encode_full(encoder, pipeline, &buffer, params, depth);
        self.keep_values(&buffer);
    }

    /// A values buffer of `bytes` bytes for a pass in the open command buffer, its contents
    /// stale, for the caller to fill: one the GPU is done with (`value_buffers`), or a new one.
    /// Handed back with `keep_values` once encoded.
    fn values_buffer(&self, bytes: usize) -> Buffer {
        let reused = self.pass.as_ref().and_then(|_| self.value_buffers.borrow_mut().take_fitting(|b| b.length() == bytes));
        reused.unwrap_or_else(|| new_buffer(&self.device, bytes))
    }

    /// A values buffer the open pass reads, for reuse once it is done.
    fn keep_values(&self, buffer: &Buffer) {
        if let Some(p) = &self.pass {
            self.value_buffers.borrow_mut().keep(buffer.clone(), p.commands.clone());
        }
    }

    /// The pass over the whole twin with `buffer` (640×480 values) as buffer 0 and `params` as
    /// buffer 1.
    fn encode_full<P>(&self, encoder: &Encoder, pipeline: &Sampled, buffer: &Buffer, params: &P, depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>) {
        encoder.setRenderPipelineState(pipeline.of(&self.pass));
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
    /// columns past it are not shown). `wide`: puts the 8-bit colours of the source's row y,
    /// from column x, into its values where they are known (full_colour.rs).
    pub fn stretch(&mut self, source: Mem, rect: [f32; 4], bounds: [u32; 4], target: Mem, depth: Option<Mem>, width: u32, wide: impl Fn(usize, usize, &[u16], &mut [u32])) {
        self.drop_interface_layer();
        // The world's shift (screen game pixels) moves the source rectangle the other way, in
        // its own pixels.
        let rect = match self.world() {
            Some([dx, dy]) => {
                let (kx, ky) = ((rect[2] - rect[0]) / width.max(1) as f32, (rect[3] - rect[1]) / H as f32);
                [rect[0] - dx * kx, rect[1] - dy * ky, rect[2] - dx * kx, rect[3] - dy * ky]
            }
            None => rect,
        };
        let picture = read_surface(source.pixels, source.pitch);
        let [x1, y1, x2, y2] = bounds.map(|v| v as usize);
        let cols = cols();
        let (x2, y2) = (x2.clamp(x1 + 1, cols), y2.clamp(y1 + 1, H));
        // Row by row: the pixels inside the bounds, their edge repeated beyond.
        let mut key = Vec::with_capacity(cols * H);
        for y in 0..H {
            let row = &picture[y.clamp(y1, y2 - 1) * cols..][..cols];
            key.extend(std::iter::repeat_n(row[x1], x1));
            key.extend_from_slice(&row[x1..x2]);
            key.extend(std::iter::repeat_n(row[x2 - 1], cols - x2));
        }
        let mut values: Vec<u32> = key.iter().map(|&p| 0xff00_0000 | widen565(p)).collect();
        for y in y1..y2 {
            let row = y * cols;
            if self.plain {
                continue;
            }
            wide(y, x1, &key[row + x1..row + x2], &mut values[row + x1..row + x2]);
        }
        // The repeated edges take the edge's values.
        for y in 0..H {
            let from = y.clamp(y1, y2 - 1) * cols;
            let row = y * cols;
            if from != row {
                let edge: Vec<u32> = values[from..from + cols].to_vec();
                values[row..row + cols].copy_from_slice(&edge);
            }
            let (l, r) = (values[row + x1], values[row + x2 - 1]);
            values[row..row + x1].fill(l);
            values[row + x2..row + cols].fill(r);
        }
        self.lay_3d();
        let encoder = self.encoder(target, depth);
        let mut fit = self.fit();
        // The stretch covers the frame's first `width` game pixels of the twin.
        fit[0] *= width.clamp(1, cols as u32) as f32 / cols as f32;
        let magnified = (fit[0] / (rect[2] - rect[0]).max(1.0)).min(fit[1] / (rect[3] - rect[1]).max(1.0));
        let params = [fit[0], fit[1], magnified.floor().max(1.0), fit[3], rect[0], rect[1], rect[2], rect[3]];
        self.stretch_crisp(target.surface, &values, params, magnified);
        let depth_state = self.depth_state(8, false);
        match self.upscaled(key, values.clone()) {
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
    /// else one filled now, which then stands in the depth cache. With the cache's version: the
    /// same version, the same depths (its buffers are reused, so their identity says nothing).
    pub fn scenery_values(&mut self, z: Mem) -> (Buffer, u64) {
        if let Some(made) = self.plane_scenery_values() {
            return made;
        }
        if let Some((_, b)) = self.depth_cache.as_ref().filter(|_| self.depth_cache_current == Some(z.surface)) {
            return (b.clone(), self.depth_cache_fills);
        }
        self.depth_cache_current = Some(z.surface);
        let mut depths = std::mem::take(&mut self.scenery_scratch);
        crate::platform::mac::display::read_picture_rows_into(z.pixels, z.pitch, cols(), H, &mut depths);
        let b = match self.depth_cache.as_ref().filter(|(d, _)| *d == depths) {
            Some((_, b)) => b.clone(),
            None => self.cache_depths(&depths),
        };
        self.scenery_scratch = depths;
        (b, self.depth_cache_fills)
    }

    /// `scenery_values` while the plane drew the background's depths (`plane_depths`): made on
    /// the GPU from the depth map and the background sprites' depths (`plane_scenery`), in a
    /// command buffer committed now, before the shadow pass's; the last one again while nothing
    /// changed (the same version).
    fn plane_scenery_values(&mut self) -> Option<(Buffer, u64)> {
        let p = self.plane_depth_state.clone()?;
        let map = self.background_map.as_ref()?;
        let depths = map.depths.as_ref()?.0.clone();
        if let Some((version, b)) = self.plane_scenery_last.as_ref().filter(|(v, _)| *v == p.version) {
            return Some((b.clone(), *version));
        }
        let out = new_buffer(&self.device, cols() * H * 4);
        let objects = p.objects.clone().unwrap_or_else(|| out.clone());
        // `PlaneScenery`: the plane, the value outside, objects on.
        #[repr(C)]
        struct Params(PlaneParams, f32, u32);
        let params = Params(p.params, 1.0, p.objects.is_some() as u32);
        let commands = self.queue.commandBuffer()?;
        let encoder = commands.computeCommandEncoder()?;
        encoder.setComputePipelineState(&self.plane_scenery);
        // SAFETY: the kernel's texture 0, buffers 0 (read only while `use_objects`), 1 and 2.
        unsafe {
            encoder.setTexture_atIndex(Some(&depths), 0);
            encoder.setBuffer_offset_atIndex(Some(&objects), 0, 0);
            encoder.setBuffer_offset_atIndex(Some(&out), 0, 1);
            encoder.setBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of::<Params>(), 2);
        }
        encoder.dispatchThreads_threadsPerThreadgroup(MTLSize { width: cols(), height: H, depth: 1 }, MTLSize { width: 16, height: 16, depth: 1 });
        encoder.endEncoding();
        commands.commit();
        self.committed("plane scenery", &commands);
        self.plane_scenery_last = Some((p.version, out.clone()));
        Some((out, p.version))
    }

    /// The shadow maps' pass (render/shadows/map.rs): `target`'s twin multiplied by the light at each
    /// pixel (`fragment_shadow`), from the depth twin, the shadow `map`, the scenery's depths
    /// (`scenery`: the Z-buffer in guest memory, 0..1, `cols()` × 480, from `scenery_values`), the parameters (the
    /// shader's `ShadowParams`), the casters' feet (x, y, how much they shadow lower floors, offset from the scenery's line)
    /// and the map's minimum-depth pyramid (`min_map`); `clouds`: the clouds' shadows with it
    /// (render/clouds.rs), none indoors. `own`: only where the body fading out was just drawn, for
    /// its own draws (`Own`); the twin has its light already.
    pub fn shadow_pass(&mut self, target: Mem, map: &ProtocolObject<dyn MTLTexture>, owner: &ProtocolObject<dyn MTLTexture>, facing: &ProtocolObject<dyn MTLTexture>, scenery: &Buffer, smooth: &ProtocolObject<dyn MTLBuffer>, min_map: &ProtocolObject<dyn MTLTexture>, params: &[u8], feet: &[[f32; 4]], clouds: Option<(&crate::render::clouds::Params, &crate::render::clouds::Share)>, own: bool) {
        let Some(index) = self.target_index(target.surface) else { return };
        // `--shadow-debug` shows its colours on what the pass itself finds.
        if !self.depth_ready || own && (self.own.area.is_none() || crate::state().shadow_debug != 0) {
            return;
        }
        let cloud_maps = clouds.map(|(_, share)| self.cloud_maps(share));
        // The last pass's light first, and the pass ends: the shader reads the depth twin.
        self.settle_light();
        self.end_pass();
        // With `--shadow-debug` straight into the twin (the shader's colours). Otherwise only the
        // light, into a texture of its own: the twin isn't loaded and stored once more for it, its next
        // pass multiplies it (`apply_light`).
        let debug = crate::state().shadow_debug != 0;
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        let (w, h) = (self.targets[index].color.width(), self.targets[index].color.height());
        let light = if own { &mut self.own.light } else { &mut self.light };
        if !debug && light.as_ref().is_none_or(|l| (l.width(), l.height()) != (w, h)) {
            *light = Some(texture(&self.device, MTLPixelFormat::RG32Float, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).expect("Direct3D on Metal: no light texture"));
        }
        // `--shadow-light-scale N`: the light at every Nth pixel first (`light_low`, with its
        // depths), then scaled up into `light` by depth (`fragment_light_upscale`).
        let scale = crate::state().shadow_light_scale.max(1) as usize;
        let low = (!debug && scale > 1).then(|| (w.div_ceil(scale), h.div_ceil(scale)));
        if let Some((lw, lh)) = low.filter(|&size| self.light_low.as_ref().is_none_or(|l| (l.width(), l.height()) != size)) {
            self.light_low = Some(texture(&self.device, MTLPixelFormat::RGBA32Float, lw, lh, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).expect("Direct3D on Metal: no light texture"));
        }
        let light = if own { &self.own.light } else { &self.light };
        // SAFETY: attachment 0 exists; the textures are live.
        unsafe {
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            let t = &self.targets[index];
            match if low.is_some() { &self.light_low } else { light } {
                Some(l) if !debug => {
                    // Every pixel that is read is written (one triangle over the whole texture, or its own part).
                    c.setTexture(Some(l));
                    c.setLoadAction(MTLLoadAction::DontCare);
                }
                _ => {
                    c.setTexture(Some(&t.color));
                    c.setLoadAction(MTLLoadAction::Load);
                }
            }
            c.setStoreAction(MTLStoreAction::Store);
        }
        let commands = command_buffer(&self.queue).expect("Direct3D on Metal: no command buffer");
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass).expect("Direct3D on Metal: no render pass");
        // The upscale reads the low pixels around.
        if let Some(part) = own.then(|| self.own_scissor(low.unwrap_or((w, h)), if low.is_some() { scale } else { 1 }, 2)).flatten() {
            encoder.setScissorRect(part);
        }
        encoder.setRenderPipelineState(if debug { &self.shadow } else if low.is_some() { &self.shadow_light_low } else { &self.shadow_light });
        let feet = if feet.is_empty() { &[[0.0f32; 4]][..] } else { feet };
        let feet_bytes = std::mem::size_of_val(feet);
        let feet_buffer = (feet_bytes > 4096).then(|| buffer(&self.device, feet));
        // The twin's pixels back to the game's screen: without the world's shift (this pass
        // follows the 3D scene, before the interface pass ends the shift).
        let fit = self.shifted_fit(self.world_shift.unwrap_or([0.0; 2]));
        // The background's upscaled and game depths and where the plane drew them, for
        // `fine_scenery`; else stand-ins the shader doesn't read.
        let fine = self.plane_depth_state.as_ref().zip(self.background_map.as_ref()).and_then(|(p, m)| Some((m.fine_depths.clone()?, m.depths.as_ref()?.0.clone(), p.params)));
        let (fine_depths, low_depths, plane) = fine.unwrap_or_else(|| (self.shrunk_color.clone(), self.shrunk_color.clone(), [0.0; 18]));
        // SAFETY: textures and buffers as the shader declares them.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
            encoder.setFragmentTexture_atIndex(Some(map), 1);
            encoder.setFragmentTexture_atIndex(Some(facing), 2);
            encoder.setFragmentTexture_atIndex(Some(owner), 3);
            encoder.setFragmentTexture_atIndex(Some(min_map), 4);
            encoder.setFragmentTexture_atIndex(Some(&fine_depths), 5);
            encoder.setFragmentTexture_atIndex(Some(&low_depths), 6);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&plane).cast(), std::mem::size_of_val(&plane), 6);
            encoder.setFragmentBuffer_offset_atIndex(Some(scenery), 0, 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::new(params.as_ptr() as *mut std::ffi::c_void).unwrap(), params.len(), 1);
            match &feet_buffer {
                Some(b) => encoder.setFragmentBuffer_offset_atIndex(Some(b), 0, 2),
                None => encoder.setFragmentBytes_length_atIndex(NonNull::new(feet.as_ptr() as *mut std::ffi::c_void).unwrap(), feet_bytes, 2),
            }
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 3);
            encoder.setFragmentBuffer_offset_atIndex(Some(smooth), 0, 4);
            // Without clouds (their `kind` 0) stand-ins the shader doesn't read.
            let (sky, pattern) = cloud_maps.unwrap_or_else(|| (self.shrunk_color.clone(), self.shrunk_color.clone()));
            let cloud_params = clouds.map_or([0.0; 26], |(p, _)| *p);
            encoder.setFragmentTexture_atIndex(Some(&sky), 7);
            encoder.setFragmentTexture_atIndex(Some(&pattern), 8);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&cloud_params).cast(), std::mem::size_of_val(&cloud_params), 7);
            let scale = scale as f32;
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&scale).cast(), 4, 5);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.endEncoding();
        if let (Some(_), Some(light), Some(light_low)) = (low, if own { &self.own.light } else { &self.light }, &self.light_low) {
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            // SAFETY: attachment 0 exists; the textures are live and as the shader declares them.
            unsafe {
                let c = pass.colorAttachments().objectAtIndexedSubscript(0);
                c.setTexture(Some(light));
                c.setLoadAction(MTLLoadAction::DontCare);
                c.setStoreAction(MTLStoreAction::Store);
                let encoder = commands.renderCommandEncoderWithDescriptor(&pass).expect("Direct3D on Metal: no render pass");
                if let Some(part) = own.then(|| self.own_scissor((w, h), 1, 2)).flatten() {
                    encoder.setScissorRect(part);
                }
                encoder.setRenderPipelineState(&self.light_upscale);
                encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
                encoder.setFragmentTexture_atIndex(Some(light_low), 1);
                let scale = scale as f32;
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&scale).cast(), 4, 5);
                encoder.setFragmentBuffer_offset_atIndex(Some(scenery), 0, 0);
                encoder.setFragmentBytes_length_atIndex(NonNull::new(params.as_ptr() as *mut std::ffi::c_void).unwrap(), params.len(), 1);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 3);
                encoder.setFragmentTexture_atIndex(Some(&fine_depths), 5);
                encoder.setFragmentTexture_atIndex(Some(&low_depths), 6);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&plane).cast(), std::mem::size_of_val(&plane), 6);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
                encoder.endEncoding();
            }
        }
        commands.commit();
        self.committed(if own { "own light" } else { "shadow" }, &commands);
        if own {
            self.own.lit = true;
            return;
        }
        if !debug {
            self.pending_light = Some(target);
        }
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols() as f32, H as f32]);
    }

    /// The clouds' textures: the location's sky share (made anew for another map) and the pattern.
    fn cloud_maps(&mut self, share: &crate::render::clouds::Share) -> (Texture, Texture) {
        use crate::render::clouds::{PATTERN, pattern};
        if let Some((_, sky, pattern)) = self.cloud_maps.as_ref().filter(|m| m.0 == share.key) {
            return (sky.clone(), pattern.clone());
        }
        let make = |format, w: usize, h: usize, bytes: &[u8]| {
            let t = texture(&self.device, format, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).expect("Direct3D on Metal: no clouds' texture");
            assert_eq!(bytes.len() % (w * h), 0);
            let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
            // SAFETY: `bytes` holds h rows of w texels; the texture is new, so nothing reads it yet.
            unsafe { t.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, NonNull::new(bytes.as_ptr() as *mut std::ffi::c_void).unwrap(), bytes.len() / h) };
            t
        };
        let sky = make(MTLPixelFormat::RG8Unorm, share.width, share.height, &share.values);
        let pattern = match self.cloud_maps.take() {
            Some((_, _, pattern)) => pattern,
            None => make(MTLPixelFormat::RG16Unorm, PATTERN, PATTERN, &pattern().iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()),
        };
        self.cloud_maps = Some((share.key, sky.clone(), pattern.clone()));
        (sky, pattern)
    }

    /// The open pass's twin times `light` (its pass's first draw, `pending_light`): what the
    /// shadow pass used to blend into it, sample by sample the same.
    fn apply_light(&self, encoder: &Encoder) {
        let Some(light) = &self.light else { return };
        encoder.setRenderPipelineState(&self.apply_light);
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        // SAFETY: texture 0 as the shader declares it, the twin's size.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(light), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
    }

    /// A light still waiting for its twin's next pass is applied now (that pass opened), before
    /// the twin is read (a Flip, a shrink, a saved picture) or another shadow pass; the ground
    /// mist, the motion blur, the depth of field and the bloom too.
    fn settle_light(&mut self) {
        if let Some(m) = self.pending_light.or(self.mist.pending).or(self.motion_blur.pending.map(|p| p.0)).or(self.depth_of_field.pending).or(self.bloom.pending.map(|p| p.0)) {
            let _ = self.encoder(m, None);
        }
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
        if flags & 1 != 0 {
            self.before_3d(target, depth);
        }
        let encoder = self.encoder(target, depth);
        if flags & 2 != 0 {
            self.wrote_depths();
        }
        let state = self.cached_depth_state(8, flags & 2 != 0);
        encoder.setRenderPipelineState(self.clear_pipelines[pipeline].of(&self.pass));
        encoder.setDepthStencilState(Some(&state));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        let c = [(color >> 16) & 0xff, (color >> 8) & 0xff, color & 0xff].map(|v| v as f32 / 255.0);
        for r in rects {
            #[repr(C)]
            struct Clear([f32; 4], [f32; 4], f32, [f32; 3]);
            let u = Clear(r.map(|v| v as f32), [c[0], c[1], c[2], if self.plain { 0.0 } else { 1.0 }], z.clamp(0.0, 1.0), [0.0; 3]);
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
            // A cleared picture shows no letters (fonts.rs).
            if let Some(i) = self.target_index(target.surface) {
                self.targets[i].letters.clear();
            }
        }
    }

    /// Draws one DrawPrimitive/DrawIndexedPrimitive call: `kind` is D3DPRIMITIVETYPE (1 points,
    /// 2 lines, 3 line strip, 4 triangles, 5 strip, 6 fan), `states` the render states.
    /// `coverage`: the triangles (a list) whose pixels count as drawn over, when not the drawn
    /// ones (a smoothed mesh part: the game's own triangles, which hold its many small ones within
    /// the margin; render/models/mod.rs). `light`: the scenery's light on it (scenery_light.rs).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, target: Mem, depth: Option<Mem>, kind: u32, vertices: &[Vertex], indices: Option<&[u16]>, states: &BTreeMap<u32, u32>, texture: Option<TextureSource>, coverage: Option<(&[Vertex], &[u16])>, light: Option<crate::render::scenery_light::Light>, model: Option<&std::rc::Rc<crate::render::models::SmoothModel>>) {
        if self.log {
            eprintln!("bridge: draw {:#x}", target.surface);
        }
        self.drop_interface_layer();
        self.note_for_mist(target, depth, kind, vertices, indices, states, texture, model);
        // The world's shift (camera.rs): every vertex moved by it, the coverage too, in copies
        // (moving the viewport instead would clip the right and bottom edges).
        let (moved, moved_coverage): (Vec<Vertex>, Vec<Vertex>);
        let (vertices, coverage) = match self.world() {
            Some([dx, dy]) => {
                let shift = |v: &[Vertex]| v.iter().map(|&v| Vertex { x: v.x + dx, y: v.y + dy, ..v }).collect::<Vec<_>>();
                moved = shift(vertices);
                moved_coverage = coverage.map(|c| shift(c.0)).unwrap_or_default();
                (&moved[..], coverage.map(|c| (&moved_coverage[..], c.1)))
            }
            None => (vertices, coverage),
        };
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
        // A glowing effect's draw, for the lights (render/lights.rs).
        let glow_texels = texture.as_ref().filter(|t| !t.facing_arrow && crate::render::lights::gathering()).map(|t| crate::render::lights::Texels { surface: t.surface, pixels: t.pixels, pitch: t.pitch, width: t.width, height: t.height, masks: [t.format[4], t.format[5], t.format[6], t.format[7]] });
        // A facing arrow: our texture instead of the game's (which is then not even uploaded).
        let texture = match texture {
            Some(t) if t.facing_arrow => self.arrow_texture().map(|a| (a, true, None)),
            t => t.map(|t| self.texture(t)),
        };
        // A 3D font's character: its distance fields and colours (text_edges.rs).
        let font = match (texture_surface, &texture) {
            (Some(surface), Some((_, true, _))) if crate::render::text_edges::drawing_char() => self.font_look(surface),
            _ => None,
        };
        let original = texture_surface.and_then(|s| self.textures.get(&s)).map(|e| e.copies[e.current].texture.clone());
        if let (Some(dump), Some(t), Some(surface), Some(masks)) = (self.texture_dump.as_mut(), original.as_ref(), texture_surface, texture_masks) {
            let sampling = crate::testing::texture_study::Sampling { mag: state(D3DRENDERSTATE_TEXTUREMAG, 2), min: state(D3DRENDERSTATE_TEXTUREMIN, 2), u: state(D3DRENDERSTATE_TEXTUREADDRESSU, 1), v: state(D3DRENDERSTATE_TEXTUREADDRESSV, 1), blend: [state(D3DRENDERSTATE_ALPHABLENDENABLE, 0), state(D3DRENDERSTATE_SRCBLEND, 2), state(D3DRENDERSTATE_DESTBLEND, 1), state(D3DRENDERSTATE_TEXTUREMAPBLEND, 2)] };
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
        let colour = self.model_pass != ModelPass::Depths;
        let blend = match state(D3DRENDERSTATE_ALPHABLENDENABLE, 0) {
            0 => BlendKey::opaque(colour),
            _ => BlendKey { enabled: true, source: state(D3DRENDERSTATE_SRCBLEND, 2), destination: state(D3DRENDERSTATE_DESTBLEND, 1), colour, model: false },
        };
        let blend = BlendKey { model: model.is_some(), ..blend };
        if blend.enabled && primitive == MTLPrimitiveType::Triangle && crate::render::lights::gathering() && !self.mist.again {
            crate::render::lights::note(blend.source, blend.destination, vertices, indices.as_deref(), glow_texels);
        }
        let finer = texture_surface.filter(|_| texture.is_some()).and_then(|s| match blend.enabled {
            false => self.finer_texture(s),
            true if CURRENT_SCREEN.get() == MENU_SCREEN || crate::render::text_edges::drawing_char() => self.menu_texture(s),
            true => None,
        });
        let pipeline = self.pipeline(blend);
        let (function, write) = if state(D3DRENDERSTATE_ZENABLE, 1) != 0 { (state(D3DRENDERSTATE_ZFUNC, 4), state(D3DRENDERSTATE_ZWRITEENABLE, 1) != 0) } else { (8, false) };
        // A model faded as a whole: its nearest depths first, then its colours only there.
        let (function, write) = match self.model_pass {
            ModelPass::Normal => (function, write),
            ModelPass::Depths => (function, true),
            ModelPass::Front => (if function == D3DCMP_LESS { D3DCMP_LESSEQUAL } else { function }, write),
        };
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
        let sampler = self.sampler(state(D3DRENDERSTATE_TEXTUREMAG, 2), state(D3DRENDERSTATE_TEXTUREMIN, 2), state(D3DRENDERSTATE_TEXTUREADDRESSU, 1), state(D3DRENDERSTATE_TEXTUREADDRESSV, 1));
        let light_over = self.light_over(target, blend);
        if blend.colour && light_over.is_none() {
            self.before_3d(target, depth);
        }
        let encoder = match light_over {
            Some((index, screen)) => self.light_pass(index, screen),
            None => self.encoder(target, depth),
        };
        if let (Some(surface), Some(pass)) = (texture_surface, &self.pass) {
            if let Some(t) = self.textures.get_mut(&surface) {
                t.copies[t.current].used = Some(pass.commands.clone());
            }
        }
        encoder.setRenderPipelineState(pipeline.of(&self.pass));
        encoder.setDepthStencilState(Some(&depth_state));
        encoder.setCullMode(MTLCullMode::None);
        encoder.setTriangleFillMode(if state(D3DRENDERSTATE_FILLMODE, 3) == 3 { MTLTriangleFillMode::Fill } else { MTLTriangleFillMode::Lines });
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
        // The scenery's light (`Shading`'s `light`, `feet`, `scale`, `legs`): the body's and
        // whether to show it alone; the feet (moved by the world's shift, as the vertices) and
        // the legs' grid's spacing; game pixels per twin pixel and the object's number among the
        // pass's outlines, 0 without a rim light; the legs' grid.
        let rim = light.and_then(|l| l.rim);
        let number = light.and_then(|l| l.outline).map_or(0, |object| self.outline_number(object, rim.is_some_and(|r| r.weapon), light.is_some_and(|l| l.fading)));
        let rim = rim.filter(|_| number > 0);
        // What is added to the picture is a glow (a nearly invisible enemy's ghost), no surface for light to fall on.
        let surface = light.filter(|l| !l.over_body && !(blend.enabled && blend.destination == 2));
        let material = texture_surface.filter(|_| texture.is_some() && surface.is_some()).and_then(|s| self.material(s));
        let look = surface.map_or_else(Look::default, |l| crate::render::model_light::look(&l, number, model.is_some_and(|m| !m.normals.is_empty()), material.is_some(), material.as_ref().is_some_and(|m| m.is_flesh)));
        // The flame over a burning character (render/flame.rs): the bodies it covers by where they
        // stand and its own, how it fades (1 by its alpha, 2 by its colours; 0: no flame), and the
        // place on the ground of a point on screen, with where the body lies there.
        let flame = crate::render::flame::burning().filter(|_| self.outlines.is_some()).and_then(|b| crate::render::flame::flame(b, &self.outline_objects));
        let f = flame.unwrap_or_default();
        let ground = [f.across, f.along, f.line].map(|[a, b, c]| [a, b, c, 0.0]);
        let sides = f.sides.map(|bits| [bits as u32, (bits >> 32) as u32]);
        let fades = flame.map_or(0, |_| 1 + premultiplied as u32);
        let (body, feet, mut scale, legs) = match light {
            Some(l) => {
                let [r, g, b] = l.body;
                let shift = self.world().unwrap_or([0.0; 2]);
                (
                    [r, g, b, l.debug as f32],
                    [l.feet[0] + shift[0], l.feet[1] + shift[1], l.spacing[0], l.spacing[1]],
                    [cols() as f32 / self.size.0 as f32, H as f32 / self.size.1 as f32, if rim.is_some() { number as f32 } else { 0.0 }, 0.0],
                    l.legs.map(|[r, g, b]| [r, g, b, 0.0]),
                )
            }
            None => ([1.0, 1.0, 1.0, 0.0], [0.0, f32::MAX, 1.0, 1.0], [0.0; 4], [[1.0; 4]; LEGS]),
        };
        if self.plain && blend.enabled && through_colour(blend.source, blend.destination) {
            scale[3] = 1.0;
        }
        let rim = rim.unwrap_or_default();
        let ([r, g, b], [right, down]) = (rim.colour, rim.from);
        // Where the draw lies in the ground mist (renderer/mist.rs, `mist_layer`).
        let mist_layer = self.mist_layer(blend);
        // The frame's light and mist on a body drawn after them (`Own`).
        let own = self.model_pass == ModelPass::Front;
        let (own_light, own_mist) = (self.own.light.clone().filter(|_| own && self.own.lit), self.own.mist.clone().filter(|_| own && self.own.misty));
        let own_fire = self.own.fire.clone().filter(|_| own && self.own.burnt);
        let own = [own_light.is_some() as u32, own_mist.is_some() as u32, self.mist_rays() as u32];
        let shading = Shading(texture.is_some() as u32, state(D3DRENDERSTATE_TEXTUREMAPBLEND, 2), (state(D3DRENDERSTATE_SPECULARENABLE, 0) != 0) as u32, texture_alpha, fill, outline, body, feet, scale, legs, [r, g, b, crate::state().rim_light_strength], [right, down, rim.width, rim.tall], sides, [fades, own_fire.is_some() as u32, 0, 0], ground, [mist_layer, own[0], own[1], own[2]], [finer.as_ref().map_or(0.0, |f| f.1), 0.0, 0.0, 0.0], look);
        let point_size = (self.size.0 as f32 / cols() as f32).max(1.0);
        // Where a smooth model's surface lies, which goes past the game's vertices.
        let bounds = model.map(|m| {
            let ([l, t, r, b], [dx, dy]) = (m.bounds(), self.world().unwrap_or_default());
            [l + dx, t + dy, r + dx, b + dy]
        });
        // Geometry ending inside the picture's first or last pixel: see `snap_to_picture_edge`.
        let mut indices = indices;
        let expanded: Vec<Vertex>;
        let vertices: &[Vertex] = match primitive == MTLPrimitiveType::Triangle && model.is_none() {
            true => match snap_triangles(vertices, indices.as_deref(), crate::game::widescreen::active() as f32, H as f32, self.asked.0) {
                Some(e) => {
                    expanded = e;
                    indices = None;
                    &expanded
                }
                None => vertices,
            },
            false => vertices,
        };
        if self.model_pass == ModelPass::Depths {
            self.own.area = Some(covered(self.own.area, vertices, bounds));
        }
        let model = model.map(|m| self.model_draw(m));
        let (vertex_buffer, vertex_offset) = if model.is_none() { self.arena_slice(vertices) } else { self.arena_slice::<Vertex>(&[]) };
        // SAFETY: buffers and textures as the shader declares them; indices below the vertex count
        // (checked in `primitive`).
        let mut index_slice = None;
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&vertex_buffer), vertex_offset, 0);
            encoder.setVertexBytes_length_atIndex(NonNull::from(&point_size).cast(), 4, 1);
            if number > 0 || flame.is_some() {
                encoder.setFragmentTexture_atIndex(self.outlines.as_ref().map(|o| &**o), 2);
            }
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&shading).cast(), std::mem::size_of::<Shading>(), 0);
            encoder.setFragmentTexture_atIndex(Some(texture.as_ref().map(|t| &t.0).unwrap_or(&self.white)), 0);
            encoder.setFragmentSamplerState_atIndex(Some(&sampler), 0);
            encoder.setFragmentTexture_atIndex(Some(font.as_ref().map(|f| &f.fields).or(texture.as_ref().and_then(|t| t.2.as_ref())).unwrap_or(&self.white)), 1);
            encoder.setFragmentTexture_atIndex(Some(own_mist.as_ref().or(self.mist.full.as_ref().filter(|_| mist_layer != 0)).unwrap_or(&self.white)), 3);
            if let Some(m) = &material {
                encoder.setFragmentTexture_atIndex(Some(&m.slopes), 8);
                encoder.setFragmentTexture_atIndex(Some(&m.surface), 9);
            }
            if let Some((t, _)) = &finer {
                encoder.setFragmentTexture_atIndex(Some(t), 7);
            }
            if own_light.is_some() {
                encoder.setFragmentTexture_atIndex(own_light.as_deref(), 4);
            }
            for (i, t) in own_fire.iter().flatten().enumerate() {
                encoder.setFragmentTexture_atIndex(Some(t), 5 + i);
            }
            match &indices {
                _ if model.is_some() => model.iter().for_each(|m| self.draw_model(&encoder, m)),
                Some(i) => {
                    let (index_buffer, index_offset) = self.arena_slice(i);
                    encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset(primitive, i.len(), MTLIndexType::UInt16, &index_buffer, index_offset);
                    index_slice = Some((index_buffer, index_offset));
                }
                None => encoder.drawPrimitives_vertexStart_vertexCount(primitive, 0, vertices.len()),
            }
        }
        // A model faded as a whole is drawn twice, the same: once is enough.
        let solid = !blend.enabled && write && matches!(primitive, MTLPrimitiveType::Triangle);
        let number = if number == 0 && self.smaa_ahead() && (solid || light.is_some_and(|l| !l.over_body)) && crate::render::scenery_light::in_location() && self.outlines_ready(false) { NOBODY } else { number };
        if let Some(m) = model.as_ref().filter(|m| solid && self.model_pass != ModelPass::Front && !m.model.normals.is_empty() && crate::state().effect_lights) {
            self.effect_lights.models.push((m.model.clone(), m.shift));
        }
        if number > 0 && self.model_pass != ModelPass::Front {
            self.smaa.drawn(vertices, bounds);
            if let Some(body) = self.outline_objects.get_mut(number as usize / 2 - 1).filter(|b| number != NOBODY && crate::render::flame::burns(b.object)) {
                if let Some(ground) = crate::render::flame::Ground::now() {
                    body.spread.add(&ground, vertices);
                }
            }
            self.outline_draws.push(OutlineDraw {
                number,
                mesh: match model {
                    Some(model) => Drawn::Model(model),
                    None => Drawn::Vertices { primitive, vertices: (vertex_buffer, vertex_offset), indices: index_slice, count: indices.as_ref().map_or(vertices.len(), |i| i.len()) },
                },
            });
        }
        if light_over.is_some() {
            return; // The twin is as it was.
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
            self.wrote_depths();
        }
    }

    fn mark_newer(&mut self, surface: u32) {
        if let Some(i) = self.target_index(surface) {
            self.targets[i].newer = true;
        }
    }

    /// The GPU drew a triangle (corners in game pixels) into `surface`'s twin: the game pixels
    /// whose centre lies within 2 pixels of it are to be marked (`drawn_over`, `mark_drawn`),
    /// not its whole rectangle `rect` (the battle grid's diamond tiles cover half of theirs).
    fn drawn_over_triangle(&mut self, surface: u32, v: [[f32; 2]; 3], rect: [f32; 4]) {
        if let Some(i) = self.target_index(surface) {
            self.cover(i, Covered::Triangle(v, rect));
        }
    }

    /// The GPU drew into `surface`'s twin within `rect` (x1, y1, x2, y2 in game pixels; one
    /// pixel more on every side for the rasterizer's and multisampling's edges): those pixels
    /// are painted again when the game next writes them (`Target::drawn`). The whole twin is
    /// marked at once, dropping what is pending; anything smaller waits for `mark_drawn`.
    fn drawn_over(&mut self, surface: u32, rect: [f32; 4]) {
        let Some(i) = self.target_index(surface) else { return };
        let t = &mut self.targets[i];
        if !rect.iter().all(|v| v.is_finite()) || (rect[0] <= 0.0 && rect[1] <= 0.0 && rect[2] >= cols() as f32 && rect[3] >= H as f32) {
            t.pending.clear();
            t.drawn.fill(true);
        } else {
            self.cover(i, Covered::Rect(rect));
        }
    }

    /// `covered` joins target `index`'s pending coverage. A screen drawn only on the GPU (the
    /// main menu) never paints, so past `MAX_PENDING` the coverage is marked at once.
    fn cover(&mut self, index: usize, covered: Covered) {
        const MAX_PENDING: usize = 8192;
        self.targets[index].pending.push(covered);
        if self.targets[index].pending.len() >= MAX_PENDING {
            self.mark_drawn(index);
        }
    }

    /// Target `index`'s pending coverage (`Target::pending`) marked in `drawn`.
    /// The game's pictures were drawn without the renderer for a while (the original's look in
    /// the window, original_look.rs): the twins still show the frames from before, guest memory
    /// the game's own. Each twin of `mems` is set up as after an interface pass painted over it
    /// without a read-back (lagging, and `unread`: the next background Lock counts every write the
    /// game makes and paints it; no interface over it yet). Left as it was, the first background
    /// Lock read the twin back, which marked it as the interface's, so the location's background
    /// was painted with the sharp filter instead of MetalFX until a cut.
    pub fn forget_painted(&mut self, mems: &[Mem]) {
        for m in mems {
            let Some(i) = self.target_index(m.surface) else { continue };
            let t = &mut self.targets[i];
            t.marked.fill(false);
            t.unread = true;
            t.drawn.fill(true);
            t.newer = false;
            t.lagging = true;
            t.interface = false;
            t.painted_shift = [f32::NAN; 2];
            t.letters.clear();
        }
        self.behind = Default::default();
        self.whole_paints.clear();
        self.upscale_key.clear();
        // Guest memory's depths are another drawing's too: the next Z-buffer Lock paints all.
        self.depth_newer = true;
    }

    /// The frames counted so far, which the window's events count on (`Metal`): a renderer that
    /// takes over goes on from the other's (`go_on_from`).
    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn go_on_from(&mut self, frames: u64) {
        self.frames = self.frames.max(frames);
    }

    fn mark_drawn(&mut self, index: usize) {
        let t = &mut self.targets[index];
        // Drained, not taken: the queue keeps its memory for the next frame instead of growing
        // a new one every frame.
        for c in t.pending.drain(..) {
            match c {
                Covered::Triangle(v, rect) => mark_triangle(&mut t.drawn, v, rect),
                Covered::Rect(rect) => mark_rect(&mut t.drawn, rect),
            }
        }
    }

    /// Takes the next blend compiled ahead, waiting for it; false when there are no more.
    fn next_compiled(&mut self) -> bool {
        match self.blends_ahead.as_ref().map(|ahead| ahead.recv()) {
            Some(Ok(CompiledBlend::Frame(key, pipeline))) => _ = self.pipelines.insert(key, pipeline),
            Some(Ok(CompiledBlend::Apart(key, pipeline))) => _ = self.apart_pipelines.insert(key, pipeline),
            _ => {
                self.blends_ahead = None;
                return false;
            }
        }
        true
    }

    /// The pipeline for a blend (D3DBLEND factors) and our one vertex format.
    fn pipeline(&mut self, key: BlendKey) -> Sampled {
        // A pass that writes no colour is the same whatever its blend.
        let key = if key.colour { key } else { BlendKey { model: key.model, ..BlendKey::opaque(false) } };
        while !self.pipelines.contains_key(&key) && BlendsAhead::keys().any(|k| k == key) {
            if !self.next_compiled() {
                break;
            }
        }
        if let Some(p) = self.pipelines.get(&key) {
            return p.clone();
        }
        let p = Sampled::new(self.samples, |n| blend_pipeline(&self.device, &self.library, n, self.plain, key)).expect("Direct3D on Metal: no pipeline");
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
        // The upscaled textures' mipmaps (render/textures/upscale.rs); the game's own have one level.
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
    /// (render/textures/upscale.rs).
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
        if let Some(up) = self.texture_upscaler.as_mut().filter(|_| frames >= e.changed_at + crate::render::textures::upscale::STABLE_FLIPS) {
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

    /// The model's picture of a surface's texture and its weight while that fades in, for a solid draw: asked for once the texture has
    /// stayed the same as long as `drawn_texture` waits, one a frame, as its texels are read back.
    fn finer_texture(&mut self, surface: u32) -> Option<(Texture, f32)> {
        let e = self.textures.get_mut(&surface)?;
        let changes = self.frames < e.changed_at + crate::render::textures::upscale::STABLE_FLIPS;
        if self.plain || !crate::render::upscale_model::on(Kind::Textures) || e.alpha || e.is_finer || changes || e.width.max(e.height) > every_picture::LARGEST_TEXTURE {
            return None;
        }
        let Some(finer) = &e.finer else {
            if self.finer_asked_at != self.frames {
                self.finer_asked_at = self.frames;
                let (size, texels) = ((e.width, e.height), e.texels());
                e.finer = finer::ask(Kind::Textures, every_picture::TEXTURE.into(), Source { picture: std::sync::Arc::new(texels), size, part: None }, 0);
            }
            return None;
        };
        let now = finer.now().map(|(t, weight)| (t.clone(), weight));
        now.map(|now| e.shows(now))
    }

    /// The same for the main menu's background, logo and letters, which the game doesn't draw solid: asked for at the launch (from_launch.rs), so it is
    /// normally there at its first draw.
    fn menu_texture(&mut self, surface: u32) -> Option<(Texture, f32)> {
        let e = self.textures.get_mut(&surface)?;
        if self.plain || e.alpha || e.is_finer {
            return None;
        }
        if !std::mem::replace(&mut e.is_looked_up, true) {
            e.finer = crate::render::upscale_model::from_launch::menu_texture(&e.texels());
        }
        let now = e.finer.as_ref()?.now().map(|(t, weight)| (t.clone(), weight));
        now.map(|now| e.shows(now))
    }

    /// Our facing arrow's texture (render/textures/arrow.rs), with all its mipmap levels; made once.
    fn arrow_texture(&mut self) -> Option<Texture> {
        if self.arrow.is_none() {
            let levels = crate::render::textures::arrow::levels();
            let size = crate::render::textures::arrow::SIZE;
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
                self.start_font(key, argb, width, height, Vec::new());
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
    /// `precache_fonts`): the surface's texels as they are in guest memory now, and the cells
    /// the font draws its characters from in it (`text_edges::Cell`). Textures without alpha are
    /// no fonts. Returns whether the work was started (false: done or under way).
    pub fn precache_font(&mut self, t: &TextureSource, cells: Vec<crate::render::text_edges::Cell>) -> bool {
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
        self.start_font(key, argb, w, h, cells);
        true
    }

    /// A thread works out the fields of the font texels `argb` (`key`) and its `cells`, unless
    /// already done or under way.
    fn start_font(&mut self, key: u64, argb: Vec<u32>, width: usize, height: usize, cells: Vec<crate::render::text_edges::Cell>) {
        if self.fonts.contains_key(&key) {
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            crate::render::text_edges::utility_priority();
            let _ = send.send(crate::render::text_edges::font_fields(&argb, width, height, &cells));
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
        let (w, h) = (width * crate::render::text_edges::SCALE, height * crate::render::text_edges::SCALE);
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
        let entry = self.textures.entry(t.surface).or_insert_with(|| TextureCopies { width: w, height: h, masks, alpha: masks[3] != 0, copies: Vec::new(), current: 0, stale: true, upscaled: None, finer: None, is_finer: false, material: Default::default(), is_looked_up: false, changed_at: frames, font: None, font_key: None });
        if (entry.width, entry.height, entry.masks) != (w, h, masks) {
            *entry = TextureCopies { width: w, height: h, masks, alpha: masks[3] != 0, copies: Vec::new(), current: 0, stale: true, upscaled: None, finer: None, is_finer: false, material: Default::default(), is_looked_up: false, changed_at: frames, font: None, font_key: None };
        }
        entry.stale = false;
        if entry.copies.get(entry.current).is_some_and(|c| c.held == now) {
            return;
        }
        entry.upscaled = None;
        entry.material = Default::default();
        (entry.finer, entry.is_finer, entry.is_looked_up) = (None, false, false);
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
        let (mut uploaded, mut full) = (0, 0);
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
                let row = &now[r * w + x0..r * w + x1];
                let at = texels.len();
                texels.extend(row.iter().map(|&p| table[p as usize]));
                // The texture's 8-bit colours where the game narrowed them from its palette.
                if masks == RGB565 && !self.plain {
                    full += crate::render::full_colour::refine(t.pixels + r as u32 * t.pitch + 2 * x0 as u32, row, &mut texels[at..]);
                }
            }
            replace_rect(&copy.texture, (x0, start), (x1 - x0, y - start), &texels);
            uploaded += texels.len();
        }
        // McFadden's shirt, without what is painted on its bust.
        if masks == RGB565 && !self.plain && !crate::state().original_shirt && shirt::is_shirt(&now, w, h) {
            let (left, top, width, height) = shirt::AREA;
            texels.clear();
            for r in top..top + height {
                let row = &now[r * w + left..][..width];
                let at = texels.len();
                texels.extend(row.iter().map(|&p| table[p as usize]));
                crate::render::full_colour::refine(t.pixels + r as u32 * t.pitch + 2 * left as u32, row, &mut texels[at..]);
            }
            shirt::smooth(&mut texels);
            replace_rect(&copy.texture, (left, top), (width, height), &texels);
            if self.log {
                eprintln!("bridge: texture {:#x} is McFadden's: her shirt smoothed", t.surface);
            }
        }
        if self.log {
            eprintln!("bridge: texture {:#x} {w}x{h} copy {index} of {} uploaded {} texels, {full} in 8-bit colours", t.surface, count, uploaded);
        }
        copy.held = now;
        entry.current = index;
    }

    /// The next `lock` is the location's interface pass after the 3D (empty_locks.rs).
    pub fn next_lock_is_interface(&mut self) {
        self.interface_next = true;
    }

    /// The next `lock` is for a screen that is all interface, drawn whole (empty_locks.rs).
    pub fn next_lock_is_screen(&mut self) {
        self.screen_next = true;
    }

    /// The menu draws no interface this frame: what the last one's window drew over it goes.
    pub fn menu_without_interface(&mut self) {
        for t in self.targets.iter_mut().filter(|t| t.unread && t.noted_on == MENU_SCREEN) {
            t.letters.clear();
            (t.unread, t.noted) = (false, false);
        }
    }

    /// The next `lock` draws over the frame's interface (empty_locks.rs).
    pub fn next_lock_is_over(&mut self) {
        self.over_next = true;
    }

    /// The next `lock` is the location's background pass before the 3D: it writes the whole
    /// picture, so a twin that only lags behind memory (`Target::lagging`) needs no shrink.
    pub fn next_lock_is_background(&mut self) {
        self.background_next = true;
    }

    /// Whether `m` is locked now (between its Lock and Unlock).
    pub fn is_locked(&self, m: Mem) -> bool {
        self.locked.contains_key(&m.surface)
    }

    /// Whether the location's background may be drawn as a plane (background_plane.rs): the
    /// game's pixels go through MetalFX (the plane is its upscale), or the model makes it finer. Otherwise the other filters keep
    /// the paint.
    pub fn plane_wanted(&self) -> bool {
        self.filter == Filter::MetalFx && !self.no_metalfx || crate::render::upscale_model::draws(Kind::Backgrounds)
    }

    /// background_plane.rs: the location's whole background (`size` map pixels, named by `key`)
    /// on the GPU, made now from `colours` (0xAARRGGBB, as drawn: background_plane.rs, `colours`)
    /// and `depths` (the game's 16-bit depths, the same size; None: none) if not there yet. False
    /// if it can't be.
    pub fn background_map(&mut self, key: u64, size: (usize, usize), colours: impl FnOnce() -> std::sync::Arc<Vec<u32>>, depths: impl FnOnce() -> Option<Vec<u16>>) -> bool {
        if self.background_map.as_ref().is_none_or(|m| m.key != key || m.size != size || m.twins != self.size) {
            // The old one goes first: a big map's upscale is hundreds of megabytes.
            self.background_map = None;
            self.background_map = self.make_background_map(key, size, &colours(), depths());
        }
        self.background_map.is_some()
    }

    /// The `Plane` parameters (the shader's) for the map seen in `view`, moved with the world,
    /// inside the clip rectangle `clip` (game pixels, inclusive; `moved_clip`).
    fn plane_params(&self, view: View, clip: [i32; 4]) -> Option<PlaneParams> {
        let size = self.background_map.as_ref()?.size;
        let shift = self.world().unwrap_or([0.0; 2]);
        let fit = self.shifted_fit(shift);
        let active = (crate::game::widescreen::active() as usize).min(cols());
        let [left, top, right, bottom] = moved_clip(clip, shift, [active as f32, H as f32]);
        let ([x, y], [cx, cy]) = (view.camera.map(|v| v as f32), view.centre);
        // Zoomed, the game puts the view on whole pixels, up to one past the map's edge.
        let past = if view.zoom == 1.0 { 0.0 } else { 1.0 };
        Some([
            fit[0], fit[1], fit[2], fit[3], fit[4], fit[5], x, y, size.0 as f32, size.1 as f32, left, top, right, bottom,
            cx, cy, view.pull(), past,
        ])
    }

    /// Whether the plane drawn with `params` covers every pixel of the twin (the shader's test,
    /// `fragment_background_plane`, at the corner pixels' centres and a little beyond): not where
    /// its clip or the map ends in the frame, or columns lie past the frame's.
    fn plane_covers(&self, params: &PlaneParams) -> bool {
        let &[w, h, _, _, dx, dy, x, y, map_w, map_h, left, top, right, bottom, cx, cy, pull, past] = params;
        const SPARE: f32 = 0.01;
        let covers = |size: f32, game: usize, shift: f32, [from, to]: [f32; 2], camera: f32, centre: f32, map: f32| {
            [0.5 / size, 1.0 - 0.5 / size].iter().zip([-SPARE, SPARE]).all(|(at, spare)| {
                let game = at * game as f32 - shift + spare;
                let on_map = camera + game + (game - centre) * pull;
                (from..to).contains(&game) && (-past..=map + past).contains(&on_map)
            })
        };
        covers(w, cols(), dx, [left, right], x, cx, map_w) && covers(h, H, dy, [top, bottom], y, cy, map_h)
    }

    /// The map's colours, and the model's picture of them with its weight while that fades in, or with where it is there (partly.rs) while
    /// it grows.
    fn map_textures(&mut self) -> Option<(Texture, Option<(Texture, f32)>, Option<Texture>)> {
        let map = self.background_map.as_mut()?;
        if let Some(partly) = map.finer.as_ref().and_then(Finer::partly).cloned() {
            if partly.is_settled() {
                (map.texture, map.finer, map.is_finer, map.there) = (partly.texture.clone(), None, true, None);
                return Some((map.texture.clone(), None, None));
            }
            let (columns, weights) = partly.weights();
            let there = map.there.take().filter(|t| t.weights.len() == weights.len());
            let mut there = match there {
                Some(there) => there,
                None => {
                    let rows = weights.len() / columns;
                    let texture = texture(&self.device, MTLPixelFormat::R8Unorm, columns, rows, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).ok()?;
                    MapThere { texture, columns, weights: Vec::new() }
                }
            };
            if there.weights != weights {
                let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: columns, height: weights.len() / columns, depth: 1 } };
                // SAFETY: one byte for each texel, in rows of `columns`. A frame still being drawn may take some of them already: they
                // only rise a little each frame.
                unsafe { there.texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, NonNull::new(weights.as_ptr() as *mut _).unwrap(), columns) };
                there.weights = weights;
            }
            let mask = there.texture.clone();
            map.there = Some(there);
            return Some((map.texture.clone(), Some((partly.texture.clone(), 1.0)), Some(mask)));
        }
        let finer = map.finer.as_ref().and_then(Finer::now).map(|(t, weight)| (t.clone(), weight));
        match finer {
            Some((t, 1.0..)) => {
                (map.texture, map.finer, map.is_finer) = (t, None, true);
                Some((map.texture.clone(), None, None))
            }
            finer => Some((map.texture.clone(), finer, None)),
        }
    }

    /// Whether the model's picture of the map is what shows in `rect` (left, top, right, bottom), all of it.
    pub fn map_is_finer(&self, rect: [i32; 4]) -> bool {
        self.background_map.as_ref().is_some_and(|m| m.is_finer || m.there.as_ref().is_some_and(|t| t.is_whole_in(rect)))
    }

    /// background_plane.rs, instead of the game's blit of the background's colours: draws the
    /// map (`background_map`) into the render target's twin (`target`, its Z-buffer `depth`),
    /// as seen in `view` inside `clip` (`plane_params`). Guest memory, which then holds no
    /// background, is filled with `PLANE_FILL`: the interface's Lock, which flips `MARK` in what
    /// it finds, always finds the same.
    pub fn plane_colours(&mut self, target: Mem, depth: Option<Mem>, view: View, clip: [i32; 4]) -> bool {
        let Some(index) = self.target_index(target.surface) else { return false };
        let Some((map, finer, there)) = self.map_textures() else { return false };
        let Some(params) = self.plane_params(view, clip) else { return false };
        fill_picture(target.pixels, target.pitch, PLANE_FILL);
        // The plane covers the picture but for the panel's rows: every pixel the game writes over
        // it is painted, and none of the last paint's bookkeeping holds; memory holds no colour
        // the twin shows.
        self.all_written = false;
        let t = &mut self.targets[index];
        t.marked.fill(false);
        t.unread = false;
        t.drawn.fill(true);
        t.newer = false;
        t.lagging = true;
        t.interface = false;
        if let Some(i) = self.whole_paints.iter().position(|w| w.index == index) {
            let old = self.whole_paints.swap_remove(i);
            self.keep_values(&old.values);
        }
        let covers = Covers { colours: self.plane_covers(&params), depths: false };
        let encoder = self.open_pass(target, depth, covers);
        let weight = [finer.as_ref().map_or(0.0, |f| f.1), there.is_some() as u32 as f32];
        // SAFETY: textures 1 and 2 and buffer 2 are the shader's finer map, where it is there, and its weight and whether that counts.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(finer.as_ref().map_or(&map, |f| &f.0)), 1);
            encoder.setFragmentTexture_atIndex(Some(there.as_ref().unwrap_or(&map)), 2);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&weight).cast(), 8, 2);
        }
        self.encode_plane(&encoder, self.plane.of(&self.pass), &map, &params, self.depth_state(8, false));
        self.targets[index].covered = covers.colours;
        if let Some(p) = &mut self.pass {
            p.undrawn = false;
        }
        true
    }

    /// background_plane.rs, instead of the game's blit of the background's depths: draws the
    /// map's depth picture into the depth twin as the blit would write it (nearest, the game's
    /// values), in `view` inside `clip`. `locked`: in the Z-buffer's Lock (the background
    /// sprites write their depths after it): its memory is filled with `PLANE_DEPTH_FILL`, so the
    /// Unlock paints exactly theirs over the plane's, as they overwrite the blit's. Until the next
    /// frame's depths, the shadow pass and the CPU's readers take the scenery's depths from the
    /// map and those (`scenery_values`, `scenery_depth`), not from guest memory.
    pub fn plane_depths(&mut self, target: Mem, depth: Mem, view: View, clip: [i32; 4], locked: bool) -> bool {
        let Some(map) = self.background_map.as_ref().and_then(|m| m.fine_depths.clone().or_else(|| m.depths.as_ref().map(|d| d.0.clone()))) else { return false };
        let Some(params) = self.plane_params(view, clip) else { return false };
        if locked {
            fill_picture(depth.pixels, depth.pitch, PLANE_DEPTH_FILL);
            if let Some(before) = self.locked.get_mut(&depth.surface) {
                before.clear();
                before.resize(cols() * H, PLANE_DEPTH_FILL);
            }
        }
        // Not every depth painted at the Unlock (`lock`'s skipped shrink): only what changes.
        self.depth_repaint = false;
        self.depth_mixed.fill(false);
        self.depth_cache_current = None;
        let shift = self.world().unwrap_or([0.0; 2]);
        if self.depth_shift != shift {
            self.depth_shift = shift;
        }
        let same = self.plane_depth_state.as_ref().is_some_and(|p| p.view == view && p.clip == clip && p.objects.is_none() && !locked);
        self.plane_versions += (!same) as u64;
        self.plane_depth_state = Some(PlaneDepths { view, clip, locked: locked.then_some(depth.surface), objects: None, version: self.plane_versions, params });
        // The background's colours follow (`plane_colours`), over the same pixels.
        let covered = self.plane_covers(&params);
        let encoder = self.open_pass(target, Some(depth), Covers { colours: covered, depths: covered });
        self.wrote_depths();
        self.encode_plane(&encoder, self.plane_depth.of(&self.pass), &map, &params, self.depth_state(8, true));
        if let (Some(pipeline), Some(edges)) = (self.plane_depth_edges.as_ref().filter(|_| self.pass.as_ref().is_some_and(|p| p.many)), self.background_map.as_ref().and_then(|m| m.fine_edges.as_ref())) {
            // SAFETY: texture 1 is the shader's edges, the size of its depths.
            unsafe { encoder.setFragmentTexture_atIndex(Some(edges), 1) };
            self.encode_plane(&encoder, pipeline, &map, &params, self.depth_state(8, true));
        }
        true
    }

    /// Whether the depth twin's background depths this frame are upscaled (the shadow pass then
    /// tells characters from them by those depths: texture 5, 6 and buffer 6 of `shadow_pass`).
    pub fn fine_scenery(&self) -> bool {
        self.plane_depth_state.is_some() && self.background_map.as_ref().is_some_and(|m| m.fine_depths.is_some())
    }

    /// The background is drawn by the game's blit this frame (another filter): the
    /// scenery's depths are guest memory's again.
    pub fn plane_off(&mut self) {
        self.plane_depth_state = None;
    }

    /// The twin pixels of the map's part from `from` to `to` (map points) that lie within the clip of
    /// `plane` (`plane_params`), moved with the world; None when there are none.
    fn plane_scissor(&self, plane: &PlaneParams, view: View, from: [f32; 2], to: [f32; 2]) -> Option<MTLScissorRect> {
        let (from, to) = (view.screen_point(from), view.screen_point(to));
        let from = [from[0].max(plane[10]), from[1].max(plane[11])];
        let to = [to[0].min(plane[12]), to[1].min(plane[13])];
        if !(from[0] < to[0] && from[1] < to[1]) {
            return None;
        }
        let (sx, sy) = (self.size.0 as f32 / cols() as f32, self.size.1 as f32 / H as f32);
        let twin = |g: f32, shift: f32, s: f32, limit: u32| ((g + shift) * s).clamp(0.0, limit as f32);
        let (x1, y1) = (twin(from[0], plane[4], sx, self.size.0).floor() as usize, twin(from[1], plane[5], sy, self.size.1).floor() as usize);
        let (x2, y2) = (twin(to[0], plane[4], sx, self.size.0).ceil() as usize, twin(to[1], plane[5], sy, self.size.1).ceil() as usize);
        (x1 < x2 && y1 < y2).then(|| MTLScissorRect { x: x1, y: y1, width: x2 - x1, height: y2 - y1 })
    }

    /// background_plane.rs, instead of a background sprite's frame written over the background:
    /// `layers[0]`, its frame now (a frame, its look's key and the map point its corner lies
    /// at), and `layers[1]`, the frame before it, crossfaded: the frame now weighs
    /// `t` (0-1), the one before the rest; in `view`, inside `clip` (inclusive). Each is upscaled as the map
    /// is (MetalFX; its shape upscaled the same way into the alpha, as the interface's pictures),
    /// moved with the world. Over the plane just drawn into `target` (`plane_colours`). `finer`: the model's pictures of both
    /// (finer_frames.rs) and their weight; the shapes stay.
    pub fn plane_sprite(&mut self, target: Mem, depth: Option<Mem>, layers: [(&Frame, u64, [i32; 2], Option<&[u32]>); 2], t: f32, finer: Option<([Texture; 2], f32)>, view: View, clip: [i32; 4]) {
        if layers.iter().any(|l| l.0.width == 0 || l.0.height == 0) {
            return;
        }
        let Some(map) = self.background_map.as_ref() else { return };
        let scale = map.scale;
        let Some(plane) = self.plane_params(view, clip) else { return };
        let rect = |(f, _, at, _): (&Frame, u64, [i32; 2], Option<&[u32]>)| [at[0] as f32, at[1] as f32, at[0] as f32 + f.width as f32, at[1] as f32 + f.height as f32];
        let (now, before) = (rect(layers[0]), rect(layers[1]));
        let Some(scissor) = self.plane_scissor(&plane, view, [now[0].min(before[0]), now[1].min(before[1])], [now[2].max(before[2]), now[3].max(before[3])]) else { return };
        let Some((colour, shape)) = self.plane_sprite_textures(layers[0].0, layers[0].1, layers[0].2, layers[0].3, scale) else { return };
        let Some((colour_before, shape_before)) = self.plane_sprite_textures(layers[1].0, layers[1].1, layers[1].2, layers[1].3, scale) else { return };
        // `PlaneSprite`: the plane's parameters, each frame's corner and size, the weight.
        let mut params = [0.0f32; 28];
        params[..18].copy_from_slice(&plane);
        params[18..22].copy_from_slice(&[now[0], now[1], now[2] - now[0], now[3] - now[1]]);
        params[22..26].copy_from_slice(&[before[0], before[1], before[2] - before[0], before[3] - before[1]]);
        params[26] = t.clamp(0.0, 1.0);
        params[27] = finer.as_ref().map_or(0.0, |f| f.1);
        let [finer_now, finer_before] = finer.map_or_else(|| [colour.clone(), colour_before.clone()], |f| f.0);
        let depth_state = self.depth_state(8, false);
        let encoder = self.encoder(target, depth);
        encoder.setRenderPipelineState(self.plane_sprite.of(&self.pass));
        encoder.setDepthStencilState(Some(&depth_state));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        encoder.setScissorRect(scissor);
        // SAFETY: textures 0 to 5 are the shader's colours and shapes (the frame now, then the
        // one before) and the model's colours, buffer 1 its `PlaneSprite` (28 floats).
        unsafe {
            for (i, t) in [&colour, &shape, &colour_before, &shape_before, &finer_now, &finer_before].into_iter().enumerate() {
                encoder.setFragmentTexture_atIndex(Some(t), i);
            }
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of_val(&params), 1);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.setScissorRect(MTLScissorRect { x: 0, y: 0, width: self.size.0 as usize, height: self.size.1 as usize });
    }

    /// A background sprite's frame (`key`; `wide`, its colours as drawn when not its 565
    /// values: background_plane.rs) upscaled `scale` times, its colours and its shape
    /// (pictures.rs, `upscaler_input`), made the first time it is drawn at that scale; `at`, its
    /// corner's map point, for the scenery's detail (scenery_detail.rs). The colours are `--filter`'s, as the map's
    /// (`make_background_map`); the shape is MetalFX's.
    fn plane_sprite_textures(&mut self, frame: &Frame, key: u64, at: [i32; 2], wide: Option<&[u32]>, scale: usize) -> Option<(Texture, Texture)> {
        if let Some(made) = self.plane_sprite_looks.get(&(key, scale)) {
            return made.clone();
        }
        if self.plane_sprite_looks.len() >= PLANE_SPRITES_KEPT {
            self.plane_sprite_looks.clear();
        }
        if self.plane_sprite_scalers.len() >= PLANE_SPRITES_KEPT {
            self.plane_sprite_scalers.clear();
        }
        let (w, h) = (frame.width, frame.height);
        let device = &self.device;
        // --scenery-pictures: the frame upscaled outside the game.
        if scale == scenery_pictures::SCALE {
            let started = std::time::Instant::now();
            if let Some((colours, shape)) = scenery_pictures::frame_picture(frame, at) {
                let upload = |format, bytes: &[u8], pixel: usize| {
                    let (w, h) = (w * scale, h * scale);
                    assert_eq!(bytes.len(), w * h * pixel);
                    let t = texture(device, format, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).ok()?;
                    let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
                    // SAFETY: the region is the whole texture, the bytes `h` rows of `w` × `pixel`;
                    // no command buffer reads it yet.
                    unsafe { t.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, NonNull::new(bytes.as_ptr() as *mut _).unwrap(), w * pixel) };
                    Some(t)
                };
                let made = upload(MTLPixelFormat::BGRA8Unorm, &colours, 4).zip(upload(MTLPixelFormat::R8Unorm, &shape, 1));
                if self.log {
                    eprintln!("bridge: background sprite {w}x{h} at {}, {} from its picture in {:.1} ms", at[0], at[1], started.elapsed().as_secs_f64() * 1e3);
                }
                self.plane_sprite_looks.insert((key, scale), made.clone());
                return made;
            }
        }
        let scaler = self.plane_sprite_scalers.entry(((w, h), scale)).or_insert_with(|| {
            (scale > 1).then(|| Upscaler::new(device, (w as u32, h as u32), ((w * scale) as u32, (h * scale) as u32))
                .map_err(|e| eprintln!("gorky17: warning: a background sprite {w}x{h} drawn without MetalFX: {e}"))
                .ok())
            .flatten()
        });
        let usage = scaler.as_ref().map_or(MTLTextureUsage::ShaderRead, |s| s.input_usage);
        let (colour, shape) = crate::render::pictures::upscaler_input_coloured(frame, false, None, wide);
        let upload = |bytes: &[u8]| {
            let t = shared_texture(device, w, h, usage).ok()?;
            let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
            // SAFETY: the region is the whole texture, the bytes `h` rows of `w` × 4; no command
            // buffer reads it yet.
            unsafe { t.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, NonNull::new(bytes.as_ptr() as *mut _).unwrap(), w * 4) };
            Some(t)
        };
        let mut commands_made = None;
        let plain = self.filter != Filter::MetalFx;
        let blocks = (self.filter == Filter::Sharp && scale > 1).then(|| crate::render::pictures::resized(&colour, &shape, (w, h), (w * scale, h * scale)).0);
        let blocks = blocks.and_then(|b| {
            let t = shared_texture(device, w * scale, h * scale, MTLTextureUsage::ShaderRead).ok()?;
            replace(&t, w * scale, h * scale, &b.as_chunks::<4>().0.iter().map(|p| u32::from_le_bytes(*p)).collect::<Vec<_>>());
            Some(t)
        });
        let made = upload(&colour).zip(upload(&shape)).map(|(colour, shape)| {
            let upscaled = scaler.as_ref().and_then(|scaler| {
                let output = || private_texture(device, w * scale, h * scale, scaler.output_usage, false).ok();
                let (colour_out, shape_out) = (output()?, output()?);
                let commands = self.queue.commandBuffer()?;
                scaler.encode_into(&commands, &colour, &colour_out);
                scaler.encode_into(&commands, &shape, &shape_out);
                // The map's own detail where the frame lies, so it doesn't stand out from it.
                let detailed = self.scenery_detail.as_ref().filter(|_| !plain).and_then(|d| d.add(device, &commands, &colour, &colour_out, at, scale, crate::state().scenery_detail));
                commands.commit();
                commands_made = Some(commands);
                let colours = if plain { colour.clone() } else { detailed.unwrap_or(colour_out) };
                Some((colours, shape_out))
            });
            let (colour, shape) = upscaled.unwrap_or((colour, shape));
            (blocks.unwrap_or(colour), shape)
        });
        if let Some(commands) = commands_made {
            if self.log {
                eprintln!("bridge: background sprite {w}x{h} upscaled {scale}x");
            }
            self.committed("background sprite", &commands);
        }
        self.plane_sprite_looks.insert((key, scale), made.clone());
        made
    }

    /// One whole-twin pass of a plane shader: `map` as texture 0, `params` (`Plane`) as buffer 1.
    fn encode_plane(&self, encoder: &Encoder, pipeline: &Pipeline, map: &Texture, params: &PlaneParams, depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>) {
        encoder.setRenderPipelineState(pipeline);
        encoder.setDepthStencilState(Some(&depth));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        // SAFETY: texture 0 is the shader's map, buffer 1 its `Plane`.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(map), 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(params).cast(), std::mem::size_of_val(params), 1);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
    }

    /// Encodes the upscale of the depth picture `low` (R16, the map's size) `scale` times into
    /// `commands`, its edges cut again along the colours MetalFX upscaled (`fine_colours`):
    /// each game pixel's depth range within `RECUT_RADIUS` (`depth_range_x`, `_y`), then
    /// each fine pixel's votes (`recut_votes`), then `recut_depths`: the depths, and
    /// `recut_edges`: their edges' soft form. None if no texture for it.
    fn encode_depth_upscale(&self, commands: &CommandBuffer, low: &Texture, fine_colours: &Texture, scale: usize) -> Option<(Texture, Texture)> {
        let (lw, lh) = (low.width(), low.height());
        let (w, h) = (lw * scale, lh * scale);
        let ranges = [0, 1].map(|_| texture(&self.device, MTLPixelFormat::RG32Float, lw, lh, MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite, MTLStorageMode::Private).ok());
        let [Some(across), Some(range)] = ranges else { return None };
        let written = |format| texture(&self.device, format, w, h, MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite, MTLStorageMode::Private).ok();
        let (out, edges, sides, votes) = (written(MTLPixelFormat::R16Unorm)?, written(MTLPixelFormat::RG16Unorm)?, written(MTLPixelFormat::RG16Unorm)?, written(MTLPixelFormat::RGBA16Unorm)?);
        let radius = RECUT_RADIUS;
        // `Recut`: the scale; the depths one surface spans (two of the depth picture's steps on a
        // floor, as the shadow pass's smoothing takes them); the window; the colours' and the
        // place's spread (squared: colour distance in 0..1 RGB, place in game pixels); the game's
        // own side's head start, fixed and as a share of the votes; the settling's length.
        #[repr(C)]
        struct Params(u32, f32, i32, f32, f32, f32, f32, f32);
        let params = Params(scale as u32, 2.0 * 220.0 / 65535.0, radius, RECUT_COLOUR * RECUT_COLOUR, RECUT_SPACE * RECUT_SPACE, RECUT_PRIOR, RECUT_TRUST, RECUT_ALONG);
        let encoder = commands.computeCommandEncoder()?;
        let threads = MTLSize { width: 16, height: 16, depth: 1 };
        // SAFETY: each kernel's textures and buffer 0, as its signature has them.
        unsafe {
            for (k, (from, to)) in [(low, &across), (&across, &range)].into_iter().enumerate() {
                encoder.setComputePipelineState(&self.depth_upscale[k]);
                encoder.setTexture_atIndex(Some(from), 0);
                encoder.setTexture_atIndex(Some(to), 1);
                encoder.setBytes_length_atIndex(NonNull::from(&radius).cast(), 4, 0);
                encoder.dispatchThreads_threadsPerThreadgroup(MTLSize { width: lw, height: lh, depth: 1 }, threads);
            }
            encoder.setComputePipelineState(&self.depth_upscale[2]);
            encoder.setTexture_atIndex(Some(low), 0);
            encoder.setTexture_atIndex(Some(&range), 1);
            encoder.setTexture_atIndex(Some(fine_colours), 2);
            encoder.setTexture_atIndex(Some(&votes), 3);
            encoder.setBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of::<Params>(), 0);
            encoder.dispatchThreads_threadsPerThreadgroup(MTLSize { width: w, height: h, depth: 1 }, threads);
            encoder.setComputePipelineState(&self.depth_upscale[3]);
            encoder.setTexture_atIndex(Some(&votes), 0);
            encoder.setTexture_atIndex(Some(&out), 1);
            encoder.setTexture_atIndex(Some(&sides), 2);
            encoder.dispatchThreads_threadsPerThreadgroup(MTLSize { width: w, height: h, depth: 1 }, threads);
            encoder.setComputePipelineState(&self.depth_upscale[4]);
            encoder.setTexture_atIndex(Some(&sides), 0);
            encoder.setTexture_atIndex(Some(&edges), 1);
            encoder.dispatchThreads_threadsPerThreadgroup(MTLSize { width: w, height: h, depth: 1 }, threads);
        }
        encoder.endEncoding();
        Some((out, edges))
    }

    /// The scenery's depth at game pixel (`x`, `y`) as the game's Z-buffer `z` would hold it:
    /// with the plane's depths this frame (`plane_depths`), the map's (or a background sprite's
    /// written over it); else guest memory's.
    pub fn scenery_depth(&self, z: &Mem, x: u32, y: u32) -> u16 {
        let (Some(p), Some(map)) = (self.plane_depth_state.as_ref(), self.background_map.as_ref()) else { return z.depth(x, y) };
        let Some((_, cpu)) = map.depths.as_ref() else { return z.depth(x, y) };
        if p.locked == Some(z.surface) {
            let v = z.depth(x, y);
            if v != PLANE_DEPTH_FILL {
                return v;
            }
        }
        let (gx, gy) = (x as i32, y as i32);
        let at = p.view.map_point([x as f32 + 0.5, y as f32 + 0.5]);
        // Up to a pixel past the edge when zoomed (`plane_params`), the edge's.
        let past = p.params[17];
        let (w, h) = (map.size.0 as f32, map.size.1 as f32);
        let inside = (p.clip[0]..=p.clip[2]).contains(&gx) && (p.clip[1]..=p.clip[3]).contains(&gy) && at[0] >= -past && at[1] >= -past && at[0] <= w + past && at[1] <= h + past;
        if inside { cpu[at[1].clamp(0.0, h - 1.0) as usize * map.size.0 + at[0].clamp(0.0, w - 1.0) as usize] } else { u16::MAX }
    }

    /// The whole background `values` (`size`, see `background_map`) on the GPU, upscaled by
    /// MetalFX to about the twins' scale (the next whole number up, kept under `PLANE_LIMIT`
    /// pixels a side), in a command buffer committed now, before the pass that samples it. With another `--filter` the
    /// colours show as that has them until the model's are there; the depths are cut along MetalFX's all the same, as they stay.
    /// None if MetalFX can't and the model isn't wanted.
    fn make_background_map(&mut self, key: u64, size: (usize, usize), values: &std::sync::Arc<Vec<u32>>, depths: Option<Vec<u16>>) -> Option<BackgroundMap> {
        let (w, h) = size;
        let ratio = self.size.1 as f32 / H as f32;
        let largest = PLANE_LIMIT / w.max(h);
        // A picture upscaled outside the game (`--scenery-pictures`), or by the model in an earlier one, comes at its own scale.
        let large = largest >= scenery_pictures::SCALE;
        let outside = if large { scenery_pictures::picture(size, values) } else { None };
        let kept = if large && outside.is_none() { crate::render::upscale_model::kept_map(&scenery_pictures::map_name(), size, values) } else { None };
        let is_finer = kept.is_some();
        let asked = large && outside.is_none() && !is_finer;
        let made = outside.is_some() || is_finer;
        let scale = if made { scenery_pictures::SCALE } else { (ratio.ceil() as usize).min(largest).max(1) };
        let started = std::time::Instant::now();
        let input = texture(&self.device, MTLPixelFormat::BGRA8Unorm, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).ok()?;
        replace(&input, w, h, values);
        let upscaler = Upscaler::new(&self.device, (w as u32, h as u32), ((w * scale) as u32, (h * scale) as u32))
            .map_err(|e| eprintln!("gorky17: warning: the background drawn without MetalFX: {e}"))
            .ok();
        if upscaler.is_none() && !crate::render::upscale_model::draws(Kind::Backgrounds) {
            return None;
        }
        // Another filter's look: crisp blocks, or the map as it is, which the plane samples smoothly.
        let filtered = match self.filter {
            _ if made => None,
            Filter::MetalFx => None,
            Filter::Smooth => Some(input.clone()),
            Filter::Sharp => {
                let picture = texture(&self.device, MTLPixelFormat::BGRA8Unorm, w * scale, h * scale, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).ok()?;
                replace(&picture, w * scale, h * scale, &blocks(values, w, scale));
                Some(picture)
            }
        };
        let outside = outside.or_else(|| (upscaler.is_none() && !is_finer).then(|| blocks(values, w, scale)));
        let usage = upscaler.as_ref().map_or((MTLTextureUsage::ShaderRead, MTLTextureUsage::ShaderRead), |u| (u.input_usage, u.output_usage));
        let source = private_texture(&self.device, w, h, usage.0, false).ok()?;
        let output = match kept {
            Some(kept) => kept,
            None => private_texture(&self.device, w * scale, h * scale, usage.1, false).ok()?,
        };
        let commands = self.queue.commandBuffer()?;
        let blit = commands.blitCommandEncoder()?;
        // SAFETY: same sizes and format (BGRA 8).
        unsafe { blit.copyFromTexture_toTexture(&input, &source) };
        blit.endEncoding();
        match &outside {
            _ if is_finer => {}
            Some(values) => {
                let picture = texture(&self.device, MTLPixelFormat::BGRA8Unorm, w * scale, h * scale, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).ok()?;
                replace(&picture, w * scale, h * scale, values);
                let blit = commands.blitCommandEncoder()?;
                // SAFETY: same sizes and format (BGRA 8).
                unsafe { blit.copyFromTexture_toTexture(&picture, &output) };
                blit.endEncoding();
            }
            None => upscaler.iter().for_each(|u| u.encode_into(&commands, &source, &output)),
        }
        // The depths as they are: 16-bit values the shaders read nearest, as the blit copies them;
        // and upscaled as the colours, guided by them (`recut_depths`), for the depth twin.
        let depths = depths.filter(|d| d.len() == w * h).and_then(|d| {
            let t = texture(&self.device, MTLPixelFormat::R16Unorm, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).ok()?;
            let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
            // SAFETY: `d` holds w*h 16-bit values, rows of w*2 bytes.
            unsafe { t.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, NonNull::new(d.as_ptr() as *mut _).unwrap(), w * 2) };
            Some((t, d))
        });
        let (fine_depths, fine_edges) = match (&depths, scale > 1) {
            (Some((low, _)), true) => self.encode_depth_upscale(&commands, low, &output, scale).unzip(),
            _ => (None, None),
        };
        // After the depths, which follow the colours' own edges.
        let detail = crate::state().scenery_detail;
        let detailed = self.scenery_detail.as_ref().filter(|_| !made && filtered.is_none()).and_then(|d| d.add(&self.device, &commands, &source, &output, [0, 0], scale, detail));
        let texture = filtered.or(detailed).unwrap_or(output);
        commands.commit();
        if self.log {
            eprintln!("bridge: background map {w}x{h} upscaled {scale}x for twins {}x{} ({:.1?} on the CPU)", self.size.0, self.size.1, started.elapsed());
        }
        self.committed("background map", &commands);
        let finer = if asked { finer::ask(Kind::Backgrounds, scenery_pictures::map_name(), Source { picture: values.clone(), size, part: None }, 0) } else { None };
        Some(BackgroundMap { key, size, twins: self.size, texture, scale, finer, is_finer, there: None, depths, fine_depths, fine_edges })
    }

    /// Lock of a surface: if it has a twin (or is the Z-buffer) that the GPU drew into since,
    /// guest memory gets the shrunk picture first; then its memory is kept, for `unlock`.
    pub fn lock(&mut self, surface: Mem, depth: Option<Mem>) {
        let interface = std::mem::take(&mut self.interface_next);
        let screen = std::mem::take(&mut self.screen_next);
        let over = std::mem::take(&mut self.over_next);
        let background = std::mem::take(&mut self.background_next);
        let fade = std::mem::take(&mut self.fade_next);
        let copy = std::mem::take(&mut self.copy_next);
        if interface {
            // The interface over the world stays where the game puts it.
            self.world_shift = None;
        }
        let cut_short = self.overlay_locked.remove(&surface.surface) == Some(true);
        let is_depth = depth.is_some_and(|d| d.surface == surface.surface);
        if is_depth {
            self.depth_cache_current = None;
        }
        // A screen that is all interface (the inventory, the credits) is noted as the interface pass
        // is, over a black twin.
        let screen = screen && !is_depth && !crate::state().original_interface_lock && crate::state().study_lock_fill.is_none() && crate::render::pictures::interface_enabled();
        if screen && self.target_index(surface.surface).is_none() {
            let _ = self.encoder(surface, depth);
        }
        let index = self.target_index(surface.surface);
        if over && index.is_some_and(|i| self.targets[i].unread) && !self.locked.contains_key(&surface.surface) && crate::render::pictures::interface_enabled() {
            // More of an interface left unread: noted after what is, and nothing else changes.
            self.overlay_locked.insert(surface.surface, true);
            let picture = if crate::state().check_interface_lock { self.read_pooled(surface) } else { Vec::new() };
            self.locked.insert(surface.surface, picture);
            return;
        }
        // Over a picture without a noted interface, it is the interface.
        let interface = interface || over && !is_depth && crate::render::pictures::interface_enabled();
        if let Some(i) = index.filter(|_| !is_depth) {
            self.targets[i].noted = false;
        }
        if let (Some(i), true) = (index, cut_short) {
            // A Lock inside an interface pass left unread (the game copies the screen for a
            // fade while it still holds the pass's Lock): this Lock's Unlock ends the pass as a
            // read one, so what the pass has drawn so far becomes the twin's now, as at its own
            // Unlock. Left noted, it went to the next pass's twin.
            let drawn = crate::render::fonts::take_drawn(surface.pitch, cols(), H);
            self.targets[i].letters.take_all(drawn, crate::render::pictures::take(false, cols(), H));
            self.targets[i].noted_on = CURRENT_SCREEN.get();
        }
        let unread = index.is_some_and(|i| self.targets[i].unread);
        if index.is_none() && !is_depth {
            return;
        }
        if !is_depth && !interface {
            // Another write into a twin after the interface pass (a Lock: the console, a fade).
            self.drop_interface_layer();
        }
        if let (Some(i), false, true) = (index, is_depth, fade) {
            self.targets[i].letters.clear();
        }
        let drew = index.is_some_and(|i| self.targets[i].newer);
        let lagging = index.is_some_and(|i| self.targets[i].lagging);
        // A Lock of a twin the GPU drew into gets the picture first, and so does one of a twin
        // that lags behind memory (an interface painted over it without a read-back). But for the
        // background's Lock of a lagging twin: the game writes every pixel (memory `MARK`ed by
        // the interface's Lock, or `all_written`), so each is painted, also where the GPU drew after the interface pass (the
        // toast's text, quick_save.rs). Read back there, the twin counted as the interface's and
        // the background was painted with the sharp filter while a toast showed, each frame
        // waiting for the GPU.
        // Nor is a twin read back that a fade's frame is drawn over whole (`draw_fade`).
        let color_newer = if background && lagging || fade && self.fade_known() { false } else { drew || lagging };
        // The location's interface pass after the 3D: the game only writes over the picture
        // (the lock study), so it is not shrunk into memory; memory keeps the background it
        // wrote before the 3D, with `MARK` flipped so that any write counts, and the Unlock
        // paints the written pixels over the twin (`paint_pixels`, overlay).
        let overlay = interface && drew && !is_depth && !crate::state().original_interface_lock && crate::state().study_lock_fill.is_none();
        if self.log {
            eprintln!("bridge: lock {:#x}{} newer {} depth_newer {}", surface.surface, if is_depth { " (Z)" } else { "" }, color_newer, self.depth_newer);
        }
        let skip_depth_shrink = !crate::state().original_depth_lock;
        // With the interface's sprites on the GPU, all the pass draws is noted as pictures and
        // letters (render/pictures.rs, fonts.rs): its picture is not read (`interface_blind`), but
        // for --check-interface-lock, which compares it at the Unlock. Memory is left as it is:
        // the next background Lock of this twin counts every pixel as written (`all_written`).
        let blind = screen || overlay && crate::render::pictures::interface_enabled();
        self.all_written = background && lagging && index.is_some_and(|i| self.targets[i].unread);
        if overlay || screen {
            let i = index.expect("colour Lock");
            if screen {
                self.blacken(i);
            }
            SHADOWS.lock().unwrap().clear();
            if !blind {
                xor_picture(surface.pixels, surface.pitch, MARK);
            }
            let t = &mut self.targets[i];
            t.marked.fill(!blind);
            t.unread = blind;
            t.interface = true;
            t.newer = false;
            t.lagging = true;
            // The interface is drawn afresh over the new 3D picture, its letters with it.
            t.letters.clear();
            self.overlay_locked.insert(surface.surface, blind);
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
        if let (Some(i), false, true) = (index, is_depth, copy) {
            self.interface_into_memory(i, surface, unread);
            self.keep_screen_copy(i);
        }
        if let Some(exact) = self.exact_depth.as_ref().filter(|_| is_depth) {
            write_picture(surface.pixels, surface.pitch, exact);
        }
        if let (Some(fill), true) = (crate::state().study_depth_fill, is_depth && self.exact_depth.is_none()) {
            write_picture(surface.pixels, surface.pitch, &vec![fill; cols() * H]);
            self.studied.insert(surface.surface);
        }
        // The Z-buffer's all-depths repaint doesn't compare with the picture at the Lock: it
        // isn't read (an empty one), unless a log or study looks at it.
        let picture = if (blind && !crate::state().check_interface_lock) || (is_depth && self.depth_repaint && !self.log && !self.studied.contains(&surface.surface)) {
            let mut p = self.pictures.pop().unwrap_or_default();
            p.clear();
            p
        } else {
            self.read_pooled(surface)
        };
        self.locked.insert(surface.surface, picture);
    }

    /// A Lock that reads target `index`'s picture for a copy of the screen: when its interface
    /// pass was left unread, the twin and guest memory hold none of the interface, which the
    /// window draws from the twin's pictures and letters and the frame's panel layer. The game
    /// fades and squeezes that copy as the whole screen, so memory gets the frame as the window
    /// would show it (`picture_as_shown`). The twin stays as it is. `unread`: whether the pass
    /// was left unread, as the target said before this Lock's read-back.
    fn interface_into_memory(&mut self, index: usize, surface: Mem, unread: bool) {
        let t = &self.targets[index];
        if !unread {
            return;
        }
        let letters = t.letters.clone();
        let width = (crate::game::widescreen::active() as usize).min(cols());
        let layer = crate::platform::mac::display::layer_copy();
        if letters.is_empty() && layer.is_none() {
            return;
        }
        let Some((picture, width)) = self.picture_as_shown(surface.surface, width, None, &letters, layer) else { return };
        for (y, row) in picture.chunks_exact(width).enumerate() {
            // The surface's rows (made by ddraw.rs, pitch >= 2 × width).
            let Some(dst) = GuestBuffer::at(surface.pixels + y as u32 * surface.pitch, 2 * width as u32) else { return };
            dst.with_mut(|dst| {
                for (x, p) in row.iter().enumerate() {
                    dst[2 * x..2 * x + 2].copy_from_slice(&p.to_le_bytes());
                }
            });
        }
    }

    /// `surface`'s picture from guest memory (as `read_surface`) into a buffer from `pictures`.
    fn read_pooled(&mut self, surface: Mem) -> Vec<u16> {
        let mut picture = self.pictures.pop().unwrap_or_default();
        crate::platform::mac::display::read_picture_rows_into(surface.pixels, surface.pitch, cols(), H, &mut picture);
        picture
    }

    /// Unlock's two pictures back into `pictures` (a few are kept: Locks nest at most two deep).
    fn recycle(&mut self, pictures: [Vec<u16>; 2]) {
        for p in pictures {
            if self.pictures.len() < 4 {
                self.pictures.push(p);
            }
        }
    }

    /// Which pass of a model faded as a whole the next draws are (render/whole_fade.rs).
    pub fn set_model_pass(&mut self, pass: ModelPass) {
        self.model_pass = pass;
        // Drawn over the finished scene, its colours look for its own depths in a later pass: both with
        // one sample, as an edge's samples have depths of their own.
        if pass == ModelPass::Depths && self.samples > 1 && !self.laid && crate::render::shadows::map::is_light_laid() {
            self.end_pass();
            self.laid = true;
        }
        if pass != ModelPass::Front {
            (self.own.area, self.own.lit, self.own.misty, self.own.burnt) = (None, false, false, false);
        }
    }

    /// Whether any of the body whose depths were drawn is in the picture.
    pub fn own_seen(&self) -> bool {
        self.own_scissor((self.size.0 as usize, self.size.1 as usize), 1, 0).is_some()
    }

    /// The part of a texture with a pixel for every `scale` × `scale` of the twin's that covers the body
    /// whose depths were drawn, and `spare` pixels around it; None out of the picture.
    fn own_scissor(&self, size: (usize, usize), scale: usize, spare: usize) -> Option<MTLScissorRect> {
        let [left, top, right, bottom] = self.own.area?;
        let per = [self.size.0 as f32 / cols() as f32, self.size.1 as f32 / H as f32].map(|p| p / scale as f32);
        let low = |v: f32, per: f32| ((v * per).floor().max(0.0) as usize).saturating_sub(spare);
        let high = |v: f32, per: f32, end: usize| ((v * per).ceil().max(0.0) as usize + spare).min(end);
        let (x, y) = (low(left, per[0]), low(top, per[1]));
        let (x1, y1) = (high(right, per[0], size.0), high(bottom, per[1], size.1));
        (x < x1 && y < y1).then(|| MTLScissorRect { x, y, width: x1 - x, height: y1 - y })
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

    /// Whether an interface pass has a twin locked and is drawn without its picture
    /// being read (`lock`): the game's own drawing into memory can be left out.
    pub fn interface_blind(&self) -> bool {
        self.overlay_locked.values().any(|&blind| blind)
    }

    /// Unlock of a surface that isn't a screen (a texture): uploaded again when next used, into
    /// a copy the GPU is done with, only what changed (`TextureCopies`).
    pub fn texture_rewritten(&mut self, surface: u32) {
        crate::render::lights::forget_texture(surface);
        if let Some(t) = self.textures.get_mut(&surface) {
            t.stale = true;
        }
    }

    /// A surface released: its textures go.
    pub fn forget_texture(&mut self, surface: u32) {
        crate::render::lights::forget_texture(surface);
        self.textures.remove(&surface);
    }

    /// Unlock: what the game changed goes into the twin. A texture's surface is uploaded again
    /// the next time it is used.
    pub fn unlock(&mut self, surface: Mem, target: Mem, depth: Option<Mem>) {
        if let Some(t) = self.textures.get_mut(&surface.surface) {
            t.stale = true;
        }
        let locked = self.overlay_locked.remove(&surface.surface);
        let (overlay, blind) = (locked.is_some(), locked == Some(true));
        self.shadows.clear();
        if overlay {
            std::mem::swap(&mut self.shadows, &mut *SHADOWS.lock().unwrap());
        }
        let Some(before) = self.locked.remove(&surface.surface) else { return };
        if blind {
            // Nothing is read: the pass's pictures and letters are all the window's.
            if let Some(i) = self.target_index(surface.surface) {
                let drawn = crate::render::fonts::take_drawn(surface.pitch, cols(), H);
                self.targets[i].letters.take_all(drawn, crate::render::pictures::take(false, cols(), H));
                let t = &mut self.targets[i];
                t.noted_on = CURRENT_SCREEN.get();
                (t.noted, t.light_open) = (!t.letters.is_empty(), false);
            }
            // --check-interface-lock: nothing noted was written, so any pixel written is a
            // drawing the window doesn't have.
            let after = if before.is_empty() { Vec::new() } else { self.read_pooled(surface) };
            if !after.is_empty() {
                report_left(self.frames, "interface pass", &before, &after, cols());
            }
            self.recycle([before, after]);
            return;
        }
        let mut after = self.read_pooled(surface);
        let is_depth = depth.is_some_and(|d| d.surface == surface.surface);
        if let (Some(i), false) = (self.target_index(surface.surface), is_depth) {
            // The pixel fonts' letters and the portraits drawn since go out of the picture the
            // twin gets (fonts.rs, pictures.rs).
            let drawn = crate::render::fonts::take_drawn(surface.pitch, cols(), H);
            let portraits = crate::render::portraits::take_drawn(surface.pitch, cols(), H);
            // Another screen than the one the interface was noted on draws all of its picture: none of
            // the notes is part of it. Told by the pixels written alone, letters of the stats popup
            // half under the inventory's right edge stayed.
            if self.targets[i].noted_on != CURRENT_SCREEN.get() {
                self.targets[i].letters.clear();
            }
            self.targets[i].letters.unlock(drawn, portraits, &before, &mut after, cols(), (crate::game::widescreen::active() as usize).min(cols()));
            self.targets[i].noted_on = CURRENT_SCREEN.get();
            if self.draw_fade(surface, depth) {
                self.recycle([before, after]);
                return;
            }
            if let Some(still) = self.draw_still(surface, depth) {
                self.unlock_with(surface, target, depth, overlay, &still, &after);
                self.recycle([before, after]);
                return;
            }
        }
        let squeeze = crate::render::screen_copies::take_squeeze().filter(|s| !is_depth && self.squeeze_ready(s, &mut after));
        self.unlock_with(surface, target, depth, overlay, &before, &after);
        if let Some(s) = squeeze {
            self.draw_squeeze(surface, depth, &s);
        }
        self.recycle([before, after]);
    }

    /// `unlock` with guest memory as it was at the Lock (`before`) and is now (`after`).
    fn unlock_with(&mut self, surface: Mem, target: Mem, depth: Option<Mem>, overlay: bool, before: &[u16], after: &[u16]) {
        if self.studied.remove(&surface.surface) {
            study(self.frames, surface.surface, before, after);
        }
        if self.log {
            let changed = after.iter().zip(before).filter(|(a, b)| a != b).count();
            let rows = after.chunks_exact(cols()).zip(before.chunks_exact(cols())).filter(|(a, b)| a != b).count();
            eprintln!("bridge: unlock {:#x} changed {changed} rows {rows}", surface.surface);
        }
        // A Z-buffer Lock that skipped its shrink has memory holding last frame's depths, so
        // "unchanged" says nothing about the twin: paint every depth.
        let repaint = depth.is_some_and(|d| d.surface == surface.surface) && std::mem::take(&mut self.depth_repaint);
        if after == before && !repaint && !self.all_written {
            return;
        }
        // An empty picture at the Lock (not read, `lock`): every pixel counts as changed.
        let before = Some(before).filter(|b| b.len() == after.len());
        // The world's shift applies to the render target's picture and depths; another surface
        // (the zoom's) is moved by its stretch.
        let shift = self.world().unwrap_or([0.0; 2]);
        if depth.is_some_and(|d| d.surface == surface.surface) {
            // No colours: a background still to come goes on covering them.
            let undrawn = self.pass.as_ref().is_some_and(|p| p.surface == target.surface && p.undrawn);
            let encoder = self.open_pass(target, depth, Covers { colours: undrawn, depths: false });
            self.paint_depths(&encoder, after, before, repaint, shift);
            if repaint {
                self.depth_cache_current = Some(surface.surface);
            }
        } else if self.target_index(surface.surface).is_some() {
            self.lay_3d();
            let encoder = self.encoder(surface, depth);
            let index = self.target_index(surface.surface).expect("target");
            let shift = if surface.surface == target.surface && !overlay { shift } else { [0.0; 2] };
            let needed = self.paint_pixels(&encoder, index, after, before, overlay, shift);
            self.all_written = false;
            if self.log {
                eprintln!("bridge: painted {needed} pixels the twin did not show yet");
            }
        }
    }

    /// Shrinks twins into guest memory: target `index`'s colour (into `color`'s memory, if
    /// given) and the depths (into `depth`, if the GPU drew depths since). Waits for the GPU.
    fn shrink_into_memory(&mut self, index: Option<(usize, Option<Mem>)>, depth: Option<Mem>) {
        let Some((index, color)) = index else { return };
        self.settle_light();
        self.end_pass();
        self.lay_3d();
        let want_depth = depth.is_some() && self.depth_newer && self.depth_ready;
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
            self.targets[index].unread = false;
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
            self.depth_cache_current = None;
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
        let commands = command_buffer(&self.queue).expect("Direct3D on Metal: no command buffer");
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass).expect("Direct3D on Metal: no render pass");
        encoder.setRenderPipelineState(if depths { &self.shrink } else { &self.shrink_color });
        // SAFETY: textures 0 and 1 and buffer 0 as the shader declares them.
        unsafe {
            let color = if depths { self.targets[index].color.clone() } else { self.finished(index) };
            encoder.setFragmentTexture_atIndex(Some(&color), 0);
            if depths {
                encoder.setFragmentTexture_atIndex(Some(&self.depth), 1);
            }
            let mut fit = self.fit();
            (fit[0], fit[1]) = (color.width() as f32, color.height() as f32);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 0);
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

    /// Saves `surface`'s twin, at full resolution, as an 8-bit RGB PNG (`--save-screens`).
    /// `shown`: the frame last flipped, `shown` game pixels wide, as the window shows it instead
    /// (the Mac's cursor included), sized to the frame's own aspect ratio at 2160p
    /// (`comparison_shots::size_for`, no black bars; F2's and F3's pictures come after
    /// `draw_screen`, when the active width is back at 640).
    pub fn save_twin(&mut self, surface: u32, path: &std::path::Path, shown: Option<u32>) -> std::io::Result<()> {
        let Some(copy) = self.twin_copy(surface)? else { return Ok(()) };
        let (w, h) = (copy.width(), copy.height());
        if let Some(width) = shown {
            let columns = crate::platform::mac::display::Columns { width: (width as usize).min(cols()), of: cols() };
            let (w, h) = crate::game::menus::comparison_shots::size_for(crate::platform::mac::display::shown_behind().map_or(columns.width, |b| b.columns.width));
            // The Mac's cursor too, which the window shows over the frame, placed by the same fit.
            let mut bgra = crate::platform::mac::display::render_shown(&copy, columns, self.saved_interface.as_deref(), self.saved_letters.as_deref(), w, h).map_err(std::io::Error::other)?;
            let (x, y, _, fit_h) = crate::platform::mac::display::fit_picture(columns.width as u32, w as u32, h as u32);
            crate::platform::mac::cursor::draw_over_bgra(&mut bgra, w, h, (x as f64, y as f64), fit_h as f64 / H as f64);
            return crate::platform::mac::display::save_png_bgra(path, &bgra, w, h);
        }
        let columns = crate::platform::mac::display::Columns { width: (crate::game::widescreen::active() as usize).min(cols()), of: cols() };
        let mut bgra = vec![0u8; w * h * 4];
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
        // SAFETY: the shared copy, finished (`twin_copy` waited), rows of w*4 bytes.
        unsafe { copy.getBytes_bytesPerRow_fromRegion_mipmapLevel(NonNull::new(bgra.as_mut_ptr().cast()).unwrap(), w * 4, region, 0) };
        // With a fixed `--metal-scale`, when the twin is smaller than the output (a render
        // scale), the window draws letters or pictures over it (fonts.rs, pictures.rs) or a
        // wide frame's panel layer, or darkens it (loading_fade.rs) or fades another over it (battle_return.rs): the frame as the window shows it too (`frame_N_shown.png`,
        // render/scale.rs).
        if let Some(s) = self.fixed_scale {
            let s = s.clamp(1.0, 8.0);
            let behind = crate::platform::mac::display::shown_behind();
            let across = behind.as_ref().map_or(crate::game::widescreen::active() as usize, |b| b.columns.width);
            let (width, height) = ((across as f32 * s).round() as usize, (H as f32 * s).round() as usize);
            if height != h || behind.is_some() || self.saved_letters.as_ref().is_some_and(|l| !l.is_empty()) || crate::platform::mac::display::shown_layer_waiting(columns.width) || crate::platform::mac::display::dark() > 0.0 || crate::platform::mac::display::shown_fade_waiting() {
                let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().replacen("_full", "_shown", 1));
                crate::platform::mac::display::save_shown(&path.with_file_name(name), &copy, columns, self.saved_interface.as_deref(), self.saved_letters.as_deref(), width, height);
            }
        }
        crate::platform::mac::display::save_png_bgra(path, &bgra, w, h)
    }

    /// A copy of `surface`'s twin in shared storage, once the GPU has drawn all it was given.
    fn twin_copy(&mut self, surface: u32) -> std::io::Result<Option<Texture>> {
        self.settle_light();
        self.end_pass();
        self.lay_3d();
        let Some(i) = self.target_index(surface) else { return Ok(None) };
        let source = self.finished(i);
        let copy = texture(&self.device, MTLPixelFormat::BGRA8Unorm, source.width(), source.height(), self.copy_usage(), MTLStorageMode::Shared).map_err(std::io::Error::other)?;
        let commands = command_buffer(&self.queue).expect("Direct3D on Metal: no command buffer");
        self.encode_copy(&commands, &source, &copy);
        commands.commit();
        // SAFETY: waited for before the copy is read.
        unsafe { commands.waitUntilCompleted() };
        Ok(Some(copy))
    }

    /// The frame `surface`'s twin holds (`width` game pixels wide) as the window shows it
    /// (`display::render_shown`: the interface, its pictures and letters, a wide frame's panel),
    /// at the game's size (`width` × 480, RGB 565): drawn at the whole multiple of that size
    /// nearest the twin's and each block of pixels averaged. For the pictures a save or a replay
    /// keeps (ddraw.rs, `shown_picture`); None if the twin can't be read or drawn.
    pub fn shown_picture(&mut self, surface: u32, width: usize) -> Option<(Vec<u16>, usize)> {
        let (interface, letters) = (self.saved_interface.clone(), self.saved_letters.clone().unwrap_or_default());
        self.picture_as_shown(surface, width, interface.as_deref(), &letters, crate::platform::mac::display::shown_layer())
    }

    /// `shown_picture` of `surface`'s twin with the given interface layer, letters and pictures
    /// and panel layer over it.
    fn picture_as_shown(&mut self, surface: u32, width: usize, interface: Option<&[u32]>, letters: &crate::render::fonts::Shown, layer: Option<crate::platform::mac::display::Layer>) -> Option<(Vec<u16>, usize)> {
        let copy = self.twin_copy(surface).ok()??;
        let columns = crate::platform::mac::display::Columns { width: width.min(cols()), of: cols() };
        let k = (copy.height() as f32 / H as f32).round().max(1.0) as usize;
        let (w, h) = (columns.width * k, H * k);
        let bgra = crate::platform::mac::display::render_shown_with(&copy, columns, interface, Some(letters), layer, None, 0.0, w, h)
            .map_err(|e| eprintln!("gorky17: warning: the frame shown not drawn: {e}"))
            .ok()?;
        let n = (k * k) as u32;
        let picture = (0..H * columns.width)
            .map(|i| {
                let (x, y) = (i % columns.width * k, i / columns.width * k);
                let mut sum = [0u32; 3];
                for dy in 0..k {
                    for p in bgra[((y + dy) * w + x) * 4..][..k * 4].chunks_exact(4) {
                        (0..3).for_each(|c| sum[c] += p[c] as u32);
                    }
                }
                let [b, g, r] = sum.map(|v| (v + n / 2) / n);
                ((r >> 3) << 11 | (g >> 2) << 5 | b >> 3) as u16
            })
            .collect();
        Some((picture, columns.width))
    }

    /// Flip: ddraw.rs has swapped the front and back surfaces' memory; the twins swap the same
    /// way, and the front one goes to the window. Then the resolution follows the window.
    pub fn flip(&mut self, front: Mem, back: Mem, depth: Option<Mem>) {
        // A model faded as a whole ends within one frame (whole_fade.rs).
        self.model_pass = ModelPass::Normal;
        if let Some(dump) = self.texture_dump.as_mut() {
            dump.flipped();
        }
        if self.log {
            eprintln!("bridge: flip front {:#x} back {:#x}", front.surface, back.surface);
        }
        self.leave_still();
        self.settle_light();
        self.end_frame();
        // The outlines are this frame's: a flame in the next, with no body drawn, must not find them.
        self.outline_objects.clear();
        self.effect_lights.models.clear();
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
            self.targets[b].noted = false;
        }
        // The front twin (made from memory if the GPU never drew into it: the game's own picture).
        if self.target_index(front.surface).is_none() {
            let _ = self.encoder(front, depth);
            self.end_pass();
        }
        let i = self.target_index(front.surface).expect("front twin");
        let (shown, frame) = self.copy_for_window(i);
        self.log_timing();
        // The frame uses the first `active()` of the twin's columns (widescreen.rs).
        let columns = crate::platform::mac::display::Columns { width: (crate::game::widescreen::active() as usize).min(cols()), of: cols() };
        let interface = self.interface_on.then(|| std::mem::replace(&mut self.interface_layer, vec![0; cols() * H]));
        self.interface_on = false;
        self.saved_interface = interface.as_ref().filter(|_| crate::game::menus::comparison_shots::keep_shown_layers()).cloned();
        // The letters the twin shows drawn again (fonts.rs); those drawn into no twin are dropped.
        let mut letters = self.targets[i].letters.clone();
        for (texture, last) in &mut self.light_layers {
            if letters.lights.iter().any(|l| l.texture.0 == *texture) {
                *last = frame;
            }
        }
        // The location behind the inventory, and the border between them.
        let behind = self.behind.frame.take();
        if behind.is_some() {
            letters.pictures.extend(crate::game::widescreen::behind_inventory::border());
        } else {
            // The inventory is closed: its twin goes.
            self.behind = Default::default();
        }
        let letters = std::sync::Arc::new(letters);
        crate::render::fonts::drop_drawn();
        crate::render::portraits::drop_drawn();
        crate::render::pictures::drop_drawn();
        self.saved_letters = Some(letters.clone());
        crate::platform::mac::display::submit_texture(shown, frame, columns, interface, letters, behind);
        self.follow_window(front, back, depth);
        self.follow_power(front, back, depth);
    }

    /// Target `i`'s picture copied into a texture for the window, which the game's queue signals
    /// `ready` for with the frame number returned.
    fn copy_for_window(&mut self, i: usize) -> (Texture, u64) {
        self.lay_3d();
        let source = self.finished(i);
        let (w, h) = (source.width(), source.height());
        // A copy the window no longer reads (all its frames done), or a new one: the game never
        // waits for the window. At most 4 are kept; a dropped one lives on while the window's
        // command buffers still hold it. (8 with the location behind the inventory: two a frame.)
        let metal = crate::platform::mac::display::metal().expect("Metal");
        // SAFETY: reading a shared event's value.
        let done = unsafe { metal.done.signaledValue() };
        self.shown.retain(|(t, _)| (t.width(), t.height()) == (w, h));
        let shown = match self.shown.iter().position(|&(_, frame)| frame <= done) {
            Some(i) => self.shown.swap_remove(i).0,
            None => {
                self.shown_made += 1;
                if self.shown.len() >= if self.behind.target.is_some() { 8 } else { 4 } {
                    self.shown.remove(0);
                }
                texture(&self.device, MTLPixelFormat::BGRA8Unorm, w, h, self.copy_usage(), MTLStorageMode::Private).expect("Direct3D on Metal: no texture")
            }
        };
        self.frames += 1;
        let frame = self.frames;
        self.shown.push((shown.clone(), frame));
        let commands = command_buffer(&self.queue).expect("Direct3D on Metal: no command buffer");
        self.encode_copy(&commands, &source, &shown);
        commands.encodeSignalEvent_value(ProtocolObject::from_ref(&*metal.ready), frame);
        commands.commit();
        crate::render::upscale_model::headroom::committed(frame);
        self.committed("flip", &commands);
        (shown, frame)
    }

    /// What a texture `encode_copy` writes is for.
    fn copy_usage(&self) -> MTLTextureUsage {
        if self.plain { MTLTextureUsage::ShaderRead | MTLTextureUsage::RenderTarget } else { MTLTextureUsage::ShaderRead }
    }

    /// A twin's picture into `to`, of the same size: as it is, or in the original hardware look
    /// as its 16-bit screen shows it.
    fn encode_copy(&self, commands: &CommandBuffer, from: &Texture, to: &Texture) {
        if !self.plain {
            let blit = commands.blitCommandEncoder().expect("Direct3D on Metal: no blit encoder");
            // SAFETY: same size and format.
            unsafe { blit.copyFromTexture_toTexture(from, to) };
            blit.endEncoding();
            return;
        }
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachment 0 exists; the textures are live.
        unsafe {
            let a = pass.colorAttachments().objectAtIndexedSubscript(0);
            a.setTexture(Some(to));
            a.setLoadAction(MTLLoadAction::DontCare);
            a.setStoreAction(MTLStoreAction::Store);
        }
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass).expect("Direct3D on Metal: no render pass");
        encoder.setRenderPipelineState(&self.sixteen_bit);
        // SAFETY: texture 0 as the shader declares it; 3 vertices make the triangle.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(from), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.endEncoding();
    }

    /// The original hardware look's frame, drawn into `back`, for the window: a texture and its
    /// frame number. Nothing swaps (ddraw.rs, Flip).
    fn original_drawn(&mut self, back: Mem, depth: Option<Mem>) -> (Texture, u64) {
        self.settle_light();
        self.end_pass();
        if self.target_index(back.surface).is_none() {
            // Nothing drawn on the GPU: the game's own picture.
            let _ = self.encoder(back, depth);
            self.end_pass();
        }
        let i = self.target_index(back.surface).expect("back twin");
        self.copy_for_window(i)
    }

    /// Shows the original hardware look's frame in the window.
    pub fn show_original(&mut self, back: Mem, depth: Option<Mem>) {
        let (texture, frame) = self.original_drawn(back, depth);
        let columns = crate::platform::mac::display::Columns { width: crate::game::widescreen::NARROW as usize, of: cols() };
        crate::platform::mac::display::submit_original(texture, frame, columns);
        self.log_timing();
    }

    /// The original hardware look's picture of a moment drawn again, saved or kept (ddraw.rs, `Twin`).
    pub fn original_twin(&mut self, twin: crate::platform::ddraw::Twin, back: Mem, depth: Option<Mem>) {
        use crate::platform::ddraw::{TWIN_KEPT, Twin};
        use crate::platform::mac::display::{FadePicture, SharedTexture};
        let (texture, frame) = self.original_drawn(back, depth);
        match twin {
            Twin::Save(path) => match self.save_original(back.surface, crate::game::widescreen::NARROW as usize, &path) {
                Ok(()) => eprintln!("gorky17: hardware twin saved: {}", path.display()),
                Err(e) => eprintln!("gorky17: warning: {}: {e}", path.display()),
            },
            Twin::Keep => *TWIN_KEPT.lock().unwrap() = Some(FadePicture::Texture(SharedTexture(texture), frame, cols())),
        }
    }

    /// The picture target `i` shows: its twin, or in the original hardware look the one with the
    /// sharp 2D (`Crisp`; `lay_3d` first).
    fn finished(&self, i: usize) -> Texture {
        let t = &self.targets[i];
        t.crisp.as_ref().unwrap_or(&t.color).clone()
    }

    /// A pass over target `index`'s sharp picture (`Crisp`), in a command buffer of its own;
    /// nothing but such passes touches it, so they run in the order they are committed.
    fn crisp_pass(&mut self, index: usize) -> (CommandBuffer, Encoder, [f32; 2]) {
        let (w, h) = (cols() * CRISP, H * CRISP);
        let new = self.targets[index].crisp.is_none();
        if new {
            let t = texture(&self.device, MTLPixelFormat::BGRA8Unorm, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private);
            self.targets[index].crisp = Some(t.expect("Direct3D on Metal: no texture for the sharp picture"));
        }
        let (commands, encoder) = self.colour_pass(self.targets[index].crisp.as_ref().expect("made above"), new);
        (commands, encoder, [w as f32, h as f32])
    }

    /// Target `index`'s picture all black, under a screen the window draws.
    fn blacken(&mut self, index: usize) {
        if self.targets[index].black {
            return;
        }
        self.end_pass();
        for picture in [Some(self.targets[index].color.clone()), self.targets[index].crisp.clone()].into_iter().flatten() {
            let (commands, encoder) = self.colour_pass(&picture, true);
            encoder.endEncoding();
            commands.commit();
            self.committed("black", &commands);
        }
        let t = &mut self.targets[index];
        t.black = true;
        t.drawn.fill(true);
        t.pending.clear();
    }

    /// A pass that draws over `picture`, black first if it is `new`.
    fn colour_pass(&self, picture: &Texture, new: bool) -> (CommandBuffer, Encoder) {
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachment 0 exists; the texture is live.
        unsafe {
            let a = pass.colorAttachments().objectAtIndexedSubscript(0);
            a.setTexture(Some(picture));
            a.setLoadAction(if new { MTLLoadAction::Clear } else { MTLLoadAction::Load });
            a.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 1.0 });
            a.setStoreAction(MTLStoreAction::Store);
        }
        let commands = command_buffer(&self.queue).expect("Direct3D on Metal: no command buffer");
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass).expect("Direct3D on Metal: no render pass");
        (commands, encoder)
    }

    /// The game's pixels painted into target `index`'s twin (`needed`, among the rows `y0..y1`),
    /// into its sharp picture: whole blocks, so none of their neighbours' colours is needed.
    fn paint_crisp(&mut self, index: usize, needed: &[u8], pixels: &[u16], (y0, y1): (usize, usize), shift: [f32; 2]) {
        if self.crisp.is_none() {
            return;
        }
        let end = (crate::game::widescreen::active() as usize).min(cols());
        let values = self.values_buffer(cols() * H * 4);
        // SAFETY: a buffer no command buffer uses (`values_buffer`), of that many values.
        let out = unsafe { contents_mut::<u32>(&values, cols() * H) };
        out.fill(0);
        let mut bounds = [cols(), H, 0, 0];
        for y in y0..y1 {
            let row = y * cols()..y * cols() + end;
            for (x, ((o, &n), &p)) in out[row.clone()].iter_mut().zip(&needed[row.clone()]).zip(&pixels[row]).enumerate() {
                if n != 0 {
                    *o = 0xff00_0000 | widen565(p);
                    bounds = [bounds[0].min(x), bounds[1].min(y), bounds[2].max(x + 1), bounds[3].max(y + 1)];
                }
            }
        }
        if bounds[0] >= bounds[2] {
            return;
        }
        let (commands, encoder, [w, h]) = self.crisp_pass(index);
        // One game pixel more on every side, for a shifted picture.
        let [x1, y1, x2, y2] = [bounds[0].saturating_sub(1), bounds[1].saturating_sub(1), (bounds[2] + 1).min(cols()), (bounds[3] + 1).min(H)].map(|v| v * CRISP);
        encoder.setScissorRect(MTLScissorRect { x: x1, y: y1, width: x2 - x1, height: y2 - y1 });
        let fit = [w, h, CRISP as f32, 0.0, shift[0], shift[1]];
        self.crisp_draw(&commands, &encoder, |c| &c.paint, Some(&values), &fit);
    }

    /// The hardware zoom's `stretch` into the sharp picture of `surface`'s twin, from the same
    /// `values`; `params` and `magnified` are the twin's.
    fn stretch_crisp(&mut self, surface: u32, values: &[u32], mut params: [f32; 8], magnified: f32) {
        let Some(index) = self.target_index(surface).filter(|_| self.crisp.is_some()) else { return };
        let buffer = self.values_buffer(values.len() * 4);
        // SAFETY: a buffer no command buffer uses (`values_buffer`), of that many values.
        unsafe { contents_mut::<u32>(&buffer, values.len()) }.copy_from_slice(values);
        let larger = (H * CRISP) as f32 / self.size.1 as f32;
        params[0] *= (cols() * CRISP) as f32 / self.size.0 as f32;
        params[1] *= larger;
        params[2] = (magnified * larger).floor().max(1.0);
        let (commands, encoder, _) = self.crisp_pass(index);
        self.crisp_draw(&commands, &encoder, |c| &c.stretch, Some(&buffer), &params);
    }

    /// Ends a pass of the sharp picture's: its one triangle, with `values` as buffer 0 and
    /// `params` as buffer 1.
    fn crisp_draw<P>(&mut self, commands: &CommandBuffer, encoder: &Encoder, pipeline: impl Fn(&Crisp) -> &Pipeline, values: Option<&Buffer>, params: &P) {
        encoder.setRenderPipelineState(pipeline(self.crisp.as_ref().expect("the hardware look's")));
        // SAFETY: the buffers as the shaders declare them; 3 vertices make the triangle.
        unsafe {
            if let Some(v) = values {
                encoder.setFragmentBuffer_offset_atIndex(Some(v), 0, 0);
            }
            encoder.setFragmentBytes_length_atIndex(NonNull::from(params).cast(), std::mem::size_of::<P>(), 1);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.endEncoding();
        commands.commit();
        if let Some(v) = values {
            self.value_buffers.borrow_mut().keep(v.clone(), commands.clone());
        }
        self.committed("sharp 2D", commands);
    }

    /// Triangles (or a clear) are about to be drawn into `target`'s twin: the twin as it is now is
    /// kept, for `lay_3d` to tell what they did.
    fn before_3d(&mut self, target: Mem, depth: Option<Mem>) {
        if self.crisp.as_ref().is_none_or(|c| c.over == Some(target.surface)) {
            return;
        }
        self.lay_3d();
        // Made and filled from memory, if it is new.
        let _ = self.encoder(target, depth);
        self.end_pass();
        let index = self.target_index(target.surface).expect("target");
        let color = self.targets[index].color.clone();
        let (w, h) = (color.width(), color.height());
        let kept = self.crisp.as_mut().and_then(|c| c.before.take());
        let before = kept.unwrap_or_else(|| texture(&self.device, MTLPixelFormat::BGRA8Unorm, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Private).expect("Direct3D on Metal: no texture"));
        let copy = command_buffer(&self.queue).expect("Direct3D on Metal: no command buffer");
        let blit = copy.blitCommandEncoder().expect("Direct3D on Metal: no blit encoder");
        // SAFETY: same size and format.
        unsafe { blit.copyFromTexture_toTexture(&color, &before) };
        blit.endEncoding();
        copy.commit();
        let (commands, encoder) = self.colour_pass(&color, false);
        self.crisp_draw(&commands, &encoder, |c| &c.whole, None, &0u32);
        if let Some(c) = self.crisp.as_mut() {
            (c.before, c.over) = (Some(before), Some(target.surface));
        }
    }

    /// What the triangles drawn since `before_3d` did to the twin, laid over its sharp picture:
    /// before the game's next pixels go over them, and before the picture is read.
    fn lay_3d(&mut self) {
        let Some(surface) = self.crisp.as_mut().and_then(|c| c.over.take()) else { return };
        let Some(index) = self.target_index(surface) else { return };
        self.end_pass();
        let color = self.targets[index].color.clone();
        let (commands, encoder, [w, h]) = self.crisp_pass(index);
        // SAFETY: textures 0 and 1 as the shader declares them.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&color), 0);
            encoder.setFragmentTexture_atIndex(self.crisp.as_ref().and_then(|c| c.before.as_deref()), 1);
        }
        let prescale = (h / self.size.1 as f32).floor().max(1.0);
        self.crisp_draw(&commands, &encoder, |c| &c.lay, None, &[w, h, prescale, 0.0]);
    }

    /// Saves the original hardware look's frame drawn into `surface`, `width` game pixels wide, at
    /// its sharp picture's size (`Crisp`; F2's and F3's pictures).
    pub fn save_original(&mut self, surface: u32, width: usize, path: &std::path::Path) -> std::io::Result<()> {
        let Some(copy) = self.twin_copy(surface)? else { return Err(std::io::Error::other("no picture drawn")) };
        let (w, h) = (copy.width(), copy.height());
        let mut bgra = vec![0u8; w * h * 4];
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
        // SAFETY: the shared copy, finished (`twin_copy` waited), rows of w * 4 bytes.
        unsafe { copy.getBytes_bytesPerRow_fromRegion_mipmapLevel(NonNull::new(bgra.as_mut_ptr().cast()).unwrap(), w * 4, region, 0) };
        let shown = ((width * w) as f32 / cols() as f32).round() as usize;
        let rows: Vec<u8> = bgra.chunks_exact(w * 4).flat_map(|row| &row[..shown.min(w) * 4]).copied().collect();
        crate::platform::mac::display::save_png_bgra(path, &rows, shown.min(w), h)
    }

    /// The power changed (vsync.rs): the renderer is made again for it. In Low Power Mode without
    /// multisampling, on battery with at most `battery-msaa` samples, as asked otherwise.
    /// Multisampling is part of the pipelines, so everything is made again; the twins are shrunk
    /// into guest memory first and made again from it, as for a new window size. The frame
    /// count and the window's copies carry over (the window's events count on them).
    fn follow_power(&mut self, front: Mem, back: Mem, depth: Option<Mem>) {
        let power = if crate::platform::mac::vsync::low_power_active() {
            Power::Low
        } else if crate::platform::mac::vsync::on_battery() {
            Power::Battery
        } else {
            Power::Standard
        };
        let (affine, samples, filter) = self.asked;
        let samples = match power {
            Power::Low => 1,
            Power::Battery => samples.min(crate::state().battery_msaa),
            Power::Standard => samples,
        };
        // Nothing to make again when the renderer has these already (a battery limit at or
        // above the multisampling asked).
        if power == self.power || (samples as usize == self.samples && filter == self.filter) {
            self.power = power;
            return;
        }
        let mut next = match Renderer::new(affine, self.fixed_scale, samples, filter) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("gorky17: warning: Direct3D on Metal for {power:?}: {e}; unchanged");
                self.power = power;
                return;
            }
        };
        self.settle_light();
        self.shrink_twins(front, back, depth);
        next.asked = self.asked;
        next.power = power;
        next.size = self.size;
        next.depth = depth_texture(&next.device, next.size).expect("Direct3D on Metal: no depth texture");
        next.frames = self.frames;
        next.shown_made = self.shown_made;
        next.shown = std::mem::take(&mut self.shown);
        next.timing = std::mem::replace(&mut self.timing, (Vec::new(), None, std::time::Duration::ZERO));
        next.exact_depth = self.exact_depth.take();
        *self = next;
        match power {
            Power::Low => eprintln!("gorky17: Direct3D on Metal: Low Power Mode: no multisampling"),
            Power::Battery => eprintln!("gorky17: Direct3D on Metal: on battery: {samples}x multisampling"),
            Power::Standard => eprintln!("gorky17: Direct3D on Metal: settings as asked"),
        }
    }

    /// Shrinks the front and back twins (and the depths) into guest memory where the GPU drew,
    /// before the twins are dropped and made again from memory.
    fn shrink_twins(&mut self, front: Mem, back: Mem, depth: Option<Mem>) {
        for m in [front, back] {
            if let Some(i) = self.target_index(m.surface) {
                let d = if self.depth_newer && self.depth_ready { depth } else { None };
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
        self.settle_light();
        self.end_pass();
        self.pending_light = None;
        self.light = None;
        self.light_low = None;
        self.own = Own::default();
        self.mist.resized();
        self.motion_blur.resized();
        self.depth_of_field.resized();
        self.bloom.resized();
        self.effect_lights.resized();
        self.targets.clear();
        self.behind = Default::default();
        self.size = wanted;
        crate::render::fonts::drop_drawn();
        crate::render::portraits::drop_drawn();
        crate::render::pictures::drop_drawn();
        (self.drawn, self.spare) = (None, None);
        self.smaa.resized();
        self.depth = depth_texture(&self.device, wanted).expect("Direct3D on Metal: no depth texture");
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
        let end = (crate::game::widescreen::active() as usize).min(cols());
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
/// the item and darkens each channel to ½, ⅝ or ¾ (shifts and masks of RGB 565; the port's
/// tooltip box, pictures.rs `darken`, to ⅜ the same way). In the write-only
/// interface Lock memory holds the background without the 3D picture, so its result is not what
/// the screen should show: such a pixel is drawn as black of this alpha (255 × (1 − factor))
/// over the twin instead, darkening the GPU's picture as much. 0: `after` is no such darkening of
/// `before` (a colour the game drew). Asked only inside the rectangles the shadow was drawn in
/// (`shadow_drawn`); a colour drawn there over it that happens to equal one counts as shadow.
pub(crate) fn shadow_alpha(before: u16, after: u16) -> u32 {
    let half = (before >> 1) & 0x7bef;
    if after == half {
        128
    } else if after == half + ((before >> 3) & 0x18e3) {
        96
    } else if after == half + ((before >> 2) & 0x39e7) {
        64
    } else if after == ((before >> 2) & 0x39e7) + ((before >> 3) & 0x18e3) {
        160
    } else {
        0
    }
}

/// The twins' size: the window's picture rectangle (at least 640×480, at most 8 times it), or
/// 640×480 times a fixed scale; then lowered by the render scale (render/scale.rs: the window
/// upscales the twins to the rectangle, display.rs).
fn wanted_size(fixed_scale: Option<f32>) -> (u32, u32) {
    let output = output_height(fixed_scale);
    let h = crate::render::scale::internal_height(output, fixed_scale.is_some(), crate::platform::mac::vsync::low_power_active());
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
        None => crate::platform::mac::display::PICTURE_HEIGHT.load(std::sync::atomic::Ordering::Relaxed).clamp(H as u32, 8 * H as u32),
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

/// D3DBLEND's two modes that name both factors, as the pair they stand for.
fn both_factors(source: u32, destination: u32) -> (u32, u32) {
    match source {
        12 => (5, 6), // BOTHSRCALPHA
        13 => (6, 5), // BOTHINVSRCALPHA
        s => (s, destination),
    }
}

/// `blend_factor` where the twin's alpha isn't the back buffer's (`Crisp`): it reads as 1.
fn opaque_destination(f: u32) -> MTLBlendFactor {
    match f {
        7 => MTLBlendFactor::One,
        8 | 11 => MTLBlendFactor::Zero,
        f => blend_factor(f),
    }
}

/// The blend of the twin's alpha that keeps how much of the picture under a draw still shows
/// through it (`Crisp`): the share of the destination's colour the draw's own blend leaves, one
/// number for its three channels (`through_colour`). A source times the destination's colour
/// leaves the source's share of it too.
fn through_factors(source: u32, destination: u32) -> (MTLBlendFactor, MTLBlendFactor) {
    let (source, destination) = both_factors(source, destination);
    let kept = match destination {
        1 | 8 => MTLBlendFactor::Zero,
        3 | 5 => MTLBlendFactor::SourceAlpha,
        4 | 6 => MTLBlendFactor::OneMinusSourceAlpha,
        _ => MTLBlendFactor::One,
    };
    (if source == 9 { MTLBlendFactor::DestinationAlpha } else { MTLBlendFactor::Zero }, kept)
}

/// Whether that share is the source's colour, which the shader then gives as its alpha: only
/// where the blend itself doesn't read the alpha.
fn through_colour(source: u32, destination: u32) -> bool {
    let (source, destination) = both_factors(source, destination);
    (source == 9 || matches!(destination, 3 | 4)) && !matches!(source, 5 | 6 | 11) && !matches!(destination, 5 | 6)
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

/// The game pixels whose centre lies within 2 pixels of a triangle (corners in game pixels,
/// `rect` its rectangle with that margin) marked in `drawn`. A triangle too thin to measure
/// marks its rectangle.
fn mark_triangle(drawn: &mut [bool], v: [[f32; 2]; 3], rect: [f32; 4]) {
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
        return mark_rect(drawn, rect);
    }
    let cols = cols();
    let (x1, x2) = (rect[0].floor().clamp(0.0, cols as f32) as usize, (rect[2].ceil() + 1.0).clamp(0.0, cols as f32) as usize);
    let (y1, y2) = (rect[1].floor().clamp(0.0, H as f32) as usize, (rect[3].ceil() + 1.0).clamp(0.0, H as f32) as usize);
    for y in y1..y2 {
        if let Some((lo, hi)) = covered_run(&edges, MARGIN, y as f32, x1, x2) {
            drawn[y * cols + lo..y * cols + hi].fill(true);
        }
    }
}

/// A rectangle (x1, y1, x2, y2 in game pixels) marked in `drawn`, one pixel more on every side
/// for the rasterizer's and multisampling's edges.
fn mark_rect(drawn: &mut [bool], [x1, y1, x2, y2]: [f32; 4]) {
    let (x1, x2) = ((x1.floor() - 1.0).clamp(0.0, cols() as f32) as usize, (x2.ceil() + 1.0).clamp(0.0, cols() as f32) as usize);
    let (y1, y2) = ((y1.floor() - 1.0).clamp(0.0, H as f32) as usize, (y2.ceil() + 1.0).clamp(0.0, H as f32) as usize);
    for y in y1..y2 {
        drawn[y * cols() + x1..y * cols() + x2].fill(true);
    }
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
    // Rows without a set pixel are skipped (`any`): `across` holds stale data there. Rows with
    // every pixel set (`full`: most of them in a whole repaint) stay as they are, and every
    // output row within r of one is all set.
    let mut any = [false; H];
    let mut full = [false; H];
    for y in y0..y1 {
        let (line, row) = (&mask[y * cols()..(y + 1) * cols()], &mut across[y * cols()..(y + 1) * cols()]);
        // Folds without an early exit, which the compiler turns into vector operations.
        if line.iter().fold(0u8, |a, &v| a | v) == 0 {
            continue;
        }
        any[y] = true;
        if line.iter().fold(1u8, |a, &v| a & v) != 0 {
            full[y] = true;
            continue;
        }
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
        let sources = y.saturating_sub(r).max(y0)..(y + r + 1).min(y1);
        if sources.clone().any(|s| full[s]) {
            row.fill(1);
            continue;
        }
        for source in sources {
            if !any[source] {
                continue;
            }
            for (o, a) in row.iter_mut().zip(&across[source * cols()..(source + 1) * cols()]) {
                *o |= a;
            }
        }
    }
}

/// A texture's masks (red, green, blue, alpha) when it is RGB 565.
const RGB565: [u32; 4] = [0xf800, 0x07e0, 0x001f, 0];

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
            for (p, b) in row.iter_mut().zip(src.as_chunks::<2>().0) {
                *p = u16::from_le_bytes(*b);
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
/// (render/textures/upscale.rs).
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

/// A twin's picture.
fn twin_texture(device: &ProtocolObject<dyn MTLDevice>, w: usize, h: usize) -> Result<Texture, String> {
    texture(device, MTLPixelFormat::BGRA8Unorm, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private)
}

fn depth_texture(device: &ProtocolObject<dyn MTLDevice>, size: (u32, u32)) -> Result<Texture, String> {
    let (w, h) = (size.0 as usize, size.1 as usize);
    texture(device, MTLPixelFormat::Depth32Float, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private)
}

/// A multisampled texture the GPU draws into (`samples` per pixel): memoryless, it exists only
/// during a pass, in tile memory.
fn multisampled(device: &ProtocolObject<dyn MTLDevice>, format: MTLPixelFormat, size: (u32, u32), samples: usize, storage: MTLStorageMode) -> Result<Texture, String> {
    // SAFETY: plain descriptor setters.
    unsafe {
        let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, size.0 as usize, size.1 as usize, false);
        d.setTextureType(MTLTextureType::MTLTextureType2DMultisample);
        d.setSampleCount(samples);
        d.setUsage(MTLTextureUsage::RenderTarget);
        d.setStorageMode(storage);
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

/// A picture of rows of `w` texels, each a block of `scale` × `scale`.
fn blocks(texels: &[u32], w: usize, scale: usize) -> Vec<u32> {
    let mut out = Vec::with_capacity(texels.len() * scale * scale);
    for row in texels.chunks_exact(w) {
        let start = out.len();
        out.extend(row.iter().flat_map(|&t| std::iter::repeat_n(t, scale)));
        (1..scale).for_each(|_| out.extend_from_within(start..start + w * scale));
    }
    out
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

/// A GPU buffer of `bytes` bytes (at least 4) shared with the CPU, its contents undefined.
fn new_buffer(device: &ProtocolObject<dyn MTLDevice>, bytes: usize) -> Buffer {
    device.newBufferWithLength_options(bytes.max(4), MTLResourceOptions::MTLResourceStorageModeShared).expect("Direct3D on Metal: no buffer")
}

/// `buffer`'s contents as `n` values of `T`, for the CPU to read or write.
///
/// # Safety
/// No command buffer may write the buffer while the slice lives, nor read it if the slice is
/// written, and no other slice of it may be alive (a new buffer, or one taken from a `Reuse`).
unsafe fn contents_mut<'a, T: Copy>(buffer: &'a Buffer, n: usize) -> &'a mut [T] {
    assert!(buffer.length() >= n * std::mem::size_of::<T>(), "a buffer too small for its values");
    // SAFETY: shared storage of at least that many values, page-aligned; exclusive (above).
    unsafe { std::slice::from_raw_parts_mut(buffer.contents().as_ptr().cast::<T>(), n) }
}

/// The interface pass's filter and scissor read no game row more than this many rows above or
/// below the rows it paints (`paint_pixels_with`): the scissor reaches one game pixel past them
/// (and a fraction of another), the bicubic filter's taps two more.
const OVERLAY_REACH: usize = 4;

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
    crate::platform::mac::display::read_picture_sized(pixels, pitch, cols())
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
/// Guest memory's picture at `pixels` all `value`.
pub fn fill_picture(pixels: u32, pitch: u32, value: u16) {
    let cols = cols().min(pitch as usize / 2);
    let row = vec![value; cols];
    for y in 0..H {
        // The surface's rows (made by ddraw.rs, pitch >= 2 × width).
        let Some(dst) = GuestBuffer::at(pixels + y as u32 * pitch, 2 * cols as u32) else { return };
        dst.with_mut(|d| {
            for (b, v) in d.as_chunks_mut::<2>().0.iter_mut().zip(&row) {
                *b = v.to_le_bytes();
            }
        });
    }
}

fn xor_picture(pixels: u32, pitch: u32, mask: u16) {
    for y in 0..H {
        // The surface's rows (made by ddraw.rs, pitch >= 2 × width).
        let Some(row) = GuestBuffer::at(pixels + y as u32 * pitch, 2 * cols() as u32) else { return };
        // Byte by byte (the low byte first), which the compiler turns into vector operations.
        let [lo, hi] = mask.to_le_bytes();
        row.with_mut(|row| {
            for p in row.chunks_exact_mut(2) {
                p[0] ^= lo;
                p[1] ^= hi;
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
    fn a_moved_clip_reaches_the_frames_edges() {
        let frame = [764.0, 480.0];
        // Every side at the frame's edge stays there on the screen (its place plus the shift).
        assert_eq!(moved_clip([0, 0, 763, 479], [-0.25, -0.75], frame), [0.25, 0.75, 764.25, 480.75]);
        // Wider than the frame: to the frame's edge. The panel's rows below move with the world.
        assert_eq!(moved_clip([0, 0, 853, 429], [-0.5, -0.5], frame), [0.5, 0.5, 764.5, 430.0]);
        // Not moved: the rectangle.
        assert_eq!(moved_clip([100, 20, 599, 429], [0.0, 0.0], frame), [100.0, 20.0, 600.0, 430.0]);
    }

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

    /// Rows with every pixel set (a whole repaint's) take `grow_into`'s shortcut: the result is
    /// still each set pixel's square, as counted pixel by pixel.
    #[test]
    fn masks_with_full_rows_grow_as_squares() {
        let mut mask = vec![0u8; cols() * H];
        for y in 10..300 {
            mask[y * cols()..(y + 1) * cols()].fill(1);
        }
        // A few gaps in the full block (pixels the game wrote with the colour already shown),
        // a lone pixel and a short run below it.
        for &(x, y) in &[(0, 10), (320, 150), (639, 299)] {
            mask[y * cols() + x] = 0;
        }
        mask[350 * cols() + 5] = 1;
        mask[400 * cols() + 100..400 * cols() + 120].fill(1);
        let r = 4;
        let expected: Vec<u8> = (0..cols() * H)
            .map(|i| {
                let (x, y) = ((i % cols()) as isize, (i / cols()) as isize);
                let near = (-(r as isize)..=r as isize).any(|dy| {
                    (-(r as isize)..=r as isize).any(|dx| {
                        let (sx, sy) = (x + dx, y + dy);
                        (0..cols() as isize).contains(&sx) && (0..H as isize).contains(&sy) && mask[sy as usize * cols() + sx as usize] != 0
                    })
                });
                near as u8
            })
            .collect();
        assert_eq!(grow(&mask, r, changed_rows_of(&mask)), expected);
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

/// The rectangle around `area`, if any, and a draw: its vertices, or a smooth model's `bounds`.
fn covered(area: Option<[f32; 4]>, vertices: &[Vertex], bounds: Option<[f32; 4]>) -> [f32; 4] {
    let around = |[l, t, r, b]: [f32; 4], [x0, y0, x1, y1]: [f32; 4]| [l.min(x0), t.min(y0), r.max(x1), b.max(y1)];
    let area = area.unwrap_or([f32::MAX, f32::MAX, f32::MIN, f32::MIN]);
    match bounds {
        Some(bounds) => around(area, bounds),
        None => vertices.iter().fold(area, |a, v| around(a, [v.x, v.y, v.x, v.y])),
    }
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

/// `--check-interface-lock`: the pixels of a picture left unread (render/pictures.rs) that were
/// written all the same (`after` against `before`, `columns` wide): drawings the window doesn't
/// draw, reported with their count and rectangle when there are any.
pub fn report_left(frame: u64, what: &str, before: &[u16], after: &[u16], columns: usize) {
    let mut count = 0;
    let mut rect = [usize::MAX, usize::MAX, 0, 0];
    for (i, _) in after.iter().zip(before).enumerate().filter(|(_, (a, b))| a != b) {
        let (x, y) = (i % columns.max(1), i / columns.max(1));
        count += 1;
        rect = [rect[0].min(x), rect[1].min(y), rect[2].max(x), rect[3].max(y)];
    }
    if count > 0 {
        eprintln!("gorky17: interface lock: frame {frame} {what} left {count} pixels in {},{} to {},{}", rect[0], rect[1], rect[2], rect[3]);
    }
}
