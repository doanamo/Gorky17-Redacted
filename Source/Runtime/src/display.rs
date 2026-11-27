//! Shows the game's frames in the Mac window through Metal (so the software picture and the
//! Direct3D path share this code).
//!
//! **How a frame gets on screen.** When the game flips (ddraw.rs, `Flip`), the game thread copies
//! the front buffer, 640×480 pixels of RGB 565, into `FRAME` and wakes the window's presenter
//! thread (`Display`). That thread uploads the pixels into a Metal texture of the same format
//! (`B5G6R5Unorm`, which Apple GPUs read directly: no conversion on the CPU) and draws one
//! triangle, sampling that texture, into the window's `CAMetalLayer`.
//!
//! **Its own thread, not the main one:** `nextDrawable` blocks until the layer has a free
//! drawable (at most 3), up to a display refresh or two when the window server holds them
//! longer (full screen with a render scale). On the main thread that also held up the display
//! link counting refreshes (vsync.rs) and the mouse: `Flip` missed every other refresh, 120
//! frames a second fell to 80 (`PERFORMANCE.md`, "Frame pacing"). The main thread only sizes
//! the layer (`resize`); the presenter alone takes drawables and draws.
//!
//! **Any window size, the game's shape kept.** The window can be resized and made full screen;
//! the picture stays 640×480 inside and is drawn as large as fits at 4:3, centred, with black
//! bars beside or above it (`fit`, a Metal viewport). Mouse positions go back through the same
//! rectangle (window.rs, `to_picture`). Scaling is "sharp bilinear": each game pixel is
//! blown up by the largest whole number that fits (nearest, crisp), and only the leftover
//! fraction is smoothed at the pixels' edges. At a whole-number size (640×480, a Retina window's
//! 1280×960) every game pixel is an exact block; at sizes in between (full screen on a 16:10
//! display, 3.75×) the pixels stay even instead of some rows being one screen pixel taller.
//!
//! **Widescreen** (widescreen.rs): a frame may be wider than 640 (the location in full screen);
//! it carries its width (`Columns`), the texture is as wide as the widest frame and the shader
//! samples its first columns only; `fit` and the mouse use the shown frame's width.
//!
//! Only the newest frame matters: if the game flips faster than the screen shows, frames in
//! between are skipped (one wake-up at a time, `PENDING`).
//!
//! The shader is compiled from source when the window opens (Metal's own compiler, part of
//! macOS), so building needs no Xcode tools.
//!
//! **The Direct3D path (Phase 4b, `--direct3d`)** draws its frames on the GPU itself
//! (direct3d.rs) and hands over a finished texture instead (`submit_texture`), larger than
//! 640×480: it is drawn smoothly scaled into the same 4:3 rectangle.
//!
//! **Two command queues** on one Metal device (`metal`): the game's (direct3d.rs) and the
//! window's (here). With one shared queue the GPU runs the window's present in between the game's
//! work, the present waits for the display, and the game's next read-back (`shrink`) waits
//! behind it: every frame is paced by the screen, the CPU waiting up to 6 ms (`RUNTIME.md`,
//! "The window's own command queue"). Two shared events keep the
//! queues in step without the game ever waiting for the window: `ready` (the game's queue has
//! copied frame n into its texture; the window's queue waits for it before drawing it) and
//! `done` (the window's queue has finished with every frame up to n, also signalled for frames
//! it skips; the game reuses a frame's texture only then, and makes a new one otherwise).

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::msg_send;
use objc2_foundation::{CGSize, NSString};
use objc2_metal::{
    MTLSharedEvent, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCreateSystemDefaultDevice, MTLDevice,
    MTLBlendFactor, MTLCommandBufferStatus, MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat, MTLPrimitiveType, MTLRegion,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLViewport, MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLSize,
    MTLStorageMode, MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use winit::window::Window;

/// The game's screen: 640×480, 16 bits per pixel.
pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 480;

/// A frame for the window: a picture from guest memory (`width` × 480), or a finished texture
/// from the Direct3D path (direct3d.rs).
enum Frame {
    Picture(Vec<u16>, usize, Option<Layer>, Option<VideoPicture>),
    /// The texture, its frame number (`ready` and `done` in `Metal`) and the game pixels it
    /// covers across, of which the frame shows the first `width` (widescreen.rs); the panel
    /// layer; and the interface pass's pixels (`columns.of` × 480, 0xAARRGGBB, alpha where the
    /// game wrote) drawn at the window's resolution over it (render scale, direct3d.rs).
    Texture(SharedTexture, u64, Columns, Option<Layer>, Option<Vec<u32>>),
}

/// The location's panel as its own layer over a wide frame (widescreen.rs, `draw_scaled`): the
/// panel's own picture, `width` × 480 (0xAARRGGBB, alpha 0 where the panel didn't draw; the
/// panel and a closed button each side), which the window scales by the frame's width / `width`
/// onto the frame, bottom edges together, in one step
/// from the panel's pixels to the screen's (the frame holds a copy scaled to its own pixels,
/// which a second scaling to the screen would blur).
pub struct Layer {
    pub pixels: Vec<u32>,
    /// The picture's width (at most WIDEST).
    pub width: usize,
    /// The frame's width in game pixels the panel is scaled to.
    pub frame_width: usize,
}

/// The layer for the frame being drawn now (game thread), handed over with it at its Flip.
static NEXT_LAYER: Mutex<Option<Layer>> = Mutex::new(None);

/// Sets the panel layer for the frame being drawn (widescreen.rs).
pub fn set_layer(layer: Layer) {
    *NEXT_LAYER.lock().unwrap() = Some(layer);
}

/// Drops the panel layer of the frame being drawn (widescreen.rs: a fade frame shows a copied
/// picture, its panel already in it; a layer left from drawing that picture would show the panel
/// at full brightness over the fade).
pub fn clear_layer() {
    *NEXT_LAYER.lock().unwrap() = None;
}

/// Changes the panel layer of the frame being drawn, if it has one (widescreen.rs: holes where the
/// game drew over the panel after it).
pub fn edit_layer(f: impl FnOnce(&mut Layer)) {
    if let Some(layer) = NEXT_LAYER.lock().unwrap().as_mut() {
        f(layer);
    }
}

/// A copy of the panel layer of the frame being drawn (`--save-screens`: the picture as shown).
pub fn layer_copy() -> Option<Layer> {
    NEXT_LAYER.lock().unwrap().as_ref().map(|l| Layer { pixels: l.pixels.clone(), width: l.width, frame_width: l.frame_width })
}

/// `picture` (`width` × 480, RGB 565) with the panel layer drawn over it as the window does, but
/// with the nearest layer pixel (no smoothing): what the screen shows, for saved pictures.
pub fn with_layer(picture: &[u16], width: usize, layer: &Layer) -> Vec<u16> {
    let mut out = picture.to_vec();
    let s = layer.width as f32 / layer.frame_width as f32;
    for fy in 0..HEIGHT {
        let y = HEIGHT as f32 - (HEIGHT as f32 - (fy as f32 + 0.5)) * s;
        if y < 0.0 {
            continue;
        }
        let ly = (y as usize).min(HEIGHT - 1);
        for fx in 0..width.min(layer.frame_width) {
            let lx = (((fx as f32 + 0.5) * s) as usize).min(layer.width - 1);
            let v = layer.pixels[ly * layer.width + lx];
            if v >> 24 != 0 {
                out[fy * width + fx] = crate::direct3d::narrow565(v);
            }
        }
    }
    out
}

/// Of a picture `of` game pixels wide, the first `width` are this frame's (widescreen.rs: the
/// surfaces are as wide as the widest frame; a frame in a window uses 640 of them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    pub width: usize,
    pub of: usize,
}

/// A Metal texture handed between threads. Metal objects may be used from any thread (Apple's
/// documentation); the bindings don't mark them so.
pub struct SharedTexture(pub Retained<ProtocolObject<dyn MTLTexture>>);
unsafe impl Send for SharedTexture {}

/// The window's layer handed to the presenter thread. A CAMetalLayer's drawables may be taken
/// and presented from any thread (Apple's documentation); the main thread only sets its size.
struct SendLayer(Retained<CAMetalLayer>);
unsafe impl Send for SendLayer {}

/// The newest frame from the game thread, waiting for the presenter thread.
static FRAME: Mutex<Option<Frame>> = Mutex::new(None);
/// The width in pixels of the picture's rectangle in the window (`fit`), for the Direct3D
/// path's choice of resolution (direct3d.rs).
pub static PICTURE_WIDTH: AtomicU32 = AtomicU32::new(WIDTH as u32);
pub static PICTURE_HEIGHT: AtomicU32 = AtomicU32::new(HEIGHT as u32);
/// The width in game pixels of the frame shown last (640, or wider in full screen:
/// widescreen.rs): where `fit` puts the picture, and so the mouse (window.rs).
static SHOWN_WIDTH: AtomicU32 = AtomicU32::new(WIDTH as u32);

/// The width in game pixels of the frame shown last.
pub fn shown_width() -> u32 {
    SHOWN_WIDTH.load(Ordering::Relaxed)
}

/// The window's drawable size in pixels (width << 32 | height), set by `Display::resize`.
static DRAWABLE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new((640 << 32) | 480);

/// A Metal event both queues signal and wait for.
pub type Event = Retained<ProtocolObject<dyn MTLSharedEvent>>;

/// The one Metal device, the game's command queue (the Direct3D path, game thread) and the
/// window's (the presenter thread), and the events that keep them in step (the module's comment).
pub struct Metal {
    pub device: Retained<ProtocolObject<dyn MTLDevice>>,
    pub queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pub window_queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    /// Signalled by the game's queue with frame n when its texture holds the frame.
    pub ready: Event,
    /// Signalled by the window's queue with frame n when it no longer reads any texture of a
    /// frame up to n.
    pub done: Event,
}
// SAFETY: Metal devices and command queues are thread-safe (Apple's documentation).
unsafe impl Send for Metal {}
unsafe impl Sync for Metal {}

/// The shared Metal device and queue, made on first use; an error if the Mac has no Metal GPU.
pub fn metal() -> Result<&'static Metal, String> {
    static METAL: OnceLock<Result<Metal, String>> = OnceLock::new();
    METAL
        .get_or_init(|| {
            // SAFETY: the system's default GPU; null if there is none.
            let device = unsafe { Retained::from_raw(MTLCreateSystemDefaultDevice()) }.ok_or("no Metal GPU")?;
            let queue = device.newCommandQueue().ok_or("no command queue")?;
            let window_queue = device.newCommandQueue().ok_or("no command queue")?;
            let ready = device.newSharedEvent().ok_or("no Metal event")?;
            let done = device.newSharedEvent().ok_or("no Metal event")?;
            Ok(Metal { device, queue, window_queue, ready, done })
        })
        .as_ref()
        .map_err(|e| e.clone())
}
/// The last picture handed to the presenter (`submit_picture` drops repeats).
static LAST: Mutex<Option<Vec<u16>>> = Mutex::new(None);
/// The fps overlay's text generation last handed over with a picture (`submit_frame`).
static OVERLAY_SUBMITTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);
/// Whether the presenter has been woken for a frame it hasn't taken yet (so only one wake-up).
static PENDING: AtomicBool = AtomicBool::new(false);
/// Wakes the presenter thread (`Display`); None while there is no window.
static PRESENTER: Mutex<Option<std::sync::mpsc::Sender<()>>> = Mutex::new(None);

/// The presenter shows the newest frame (`FRAME`) once it is free.
fn wake_presenter() {
    if !PENDING.swap(true, Ordering::AcqRel) {
        let sent = PRESENTER.lock().unwrap().as_ref().is_some_and(|p| p.send(()).is_ok());
        if !sent {
            PENDING.store(false, Ordering::Release);
        }
    }
}

const SHADER: &str = r#"
#include <metal_stdlib>
using namespace metal;

struct Corner { float4 position [[position]]; float2 uv; };

// One triangle that covers the whole viewport (the picture's rectangle): corners (0,0), (2,0), (0,2) in texture terms.
vertex Corner vertex_main(uint id [[vertex_id]]) {
    float2 uv = float2((id << 1) & 2, id & 2);
    Corner c;
    c.position = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    c.uv = uv;
    return c;
}

// What the fragment shaders are told: the whole number each game pixel is blown up by, and the
// share of the texture's width this frame uses (widescreen: its first columns).
struct Params { float prescale; float used; };

// Sharp bilinear: inside each game pixel the colour is flat; only a band at its edges, as wide
// as one screen pixel of the whole-number scale `prescale`, blends with the neighbour.
fragment float4 fragment_main(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                              constant Params &p [[buffer(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float2 full = float2(picture.get_width(), picture.get_height());
    float2 size = float2(full.x * p.used, full.y);
    float2 texel = c.uv * size;
    float2 d = fract(texel) - 0.5;
    float range = 0.5 - 0.5 / p.prescale;
    float2 f = (d - clamp(d, -range, range)) * p.prescale + 0.5;
    // Never past the frame's last column (the texture goes on to the right).
    float2 at = min(floor(texel) + f, size - 0.5);
    return picture.sample(smooth, at / full);
}

// The panel layer (display.rs, `Layer`): the panel's own picture (p.width x 480) scaled by the
// frame's width / p.width (p.used: p.width / the frame's width), bottom edges together, over
// the frame's rectangle. Sharp bilinear as above (p.prescale: the whole number each panel pixel
// is blown up by), from the drawn pixels only; where the nearest panel pixel is undrawn, the
// frame shows through.
struct LayerParams { float prescale; float used; float width; };

// The fps overlay (fps_overlay.rs): its picture, p.size pixels of the texture, each a block
// of screen pixels (the viewport is a whole multiple of it), blended over the frame.
struct OverlayParams { float2 size; };
fragment float4 fragment_overlay(Corner c [[stage_in]], texture2d<float> text [[texture(0)]],
                                 constant OverlayParams &p [[buffer(0)]]) {
    return text.read(uint2(min(c.uv * p.size, p.size - 1.0)));
}
fragment float4 fragment_layer(Corner c [[stage_in]], texture2d<float> panel [[texture(0)]],
                               constant LayerParams &p [[buffer(0)]]) {
    float last = p.width - 1.0;
    float2 texel = float2(c.uv.x * p.width, 480.0 - (1.0 - c.uv.y) * 480.0 * p.used);
    if (texel.y < 0.0) discard_fragment();
    uint2 n = uint2(min(texel, float2(last, 479.0)));
    if (panel.read(n).a == 0.0) discard_fragment();
    float2 d = fract(texel) - 0.5;
    float range = 0.5 - 0.5 / p.prescale;
    float2 t = floor(texel) + (d - clamp(d, -range, range)) * p.prescale;
    int2 i = int2(floor(t));
    float2 w = t - floor(t);
    float4 sum = 0.0;
    for (int y = 0; y < 2; y++) {
        for (int x = 0; x < 2; x++) {
            uint2 at = uint2(clamp(i + int2(x, y), int2(0), int2(int(last), 479)));
            float4 v = panel.read(at);
            float k = (x == 0 ? 1.0 - w.x : w.x) * (y == 0 ? 1.0 - w.y : w.y) * v.a;
            sum += float4(v.rgb * k, k);
        }
    }
    return float4(sum.rgb / max(sum.a, 1e-4), 1.0);
}

// A video picture (display.rs, `VideoPicture`): MetalFX's upscale, already the rectangle's size
// (shown 1:1), or without MetalFX the 640 x 180 picture itself, bilinear.
// Film grain over the upscaled video (`--video-grain`, p.grain levels, 0 = none): the denoise
// leaves dark areas flat ("painted"); fine grain at screen resolution, added after MetalFX so
// nothing sharpens it into zigzags, gives the eye texture back. Blue noise (as even as a
// Poisson-disc pattern, no clumps): white noise per cell of p.cell screen pixels minus the mean
// of its four neighbours'. A new pattern for each new video picture (p.seed); full strength in
// the dark, none in the bright.
struct VideoParams { float grain; float seed; float cell; float pad; };
static float grain_hash(uint2 q, uint seed) {
    uint v = q.x * 1973u + q.y * 9277u + seed * 26699u;
    v = v * 747796405u + 2891336453u;
    v = ((v >> ((v >> 28u) + 4u)) ^ v) * 277803737u;
    return float((v >> 22u) ^ v) / 4294967295.0;
}
fragment float4 fragment_video(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                               constant VideoParams &p [[buffer(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float3 rgb = picture.sample(smooth, c.uv).rgb;
    if (p.grain > 0.0) {
        uint2 q = uint2(c.position.xy / p.cell);
        uint seed = uint(p.seed);
        float n = grain_hash(q, seed) - 0.25 * (grain_hash(q + uint2(1, 0), seed) + grain_hash(q - uint2(1, 0), seed)
                                               + grain_hash(q + uint2(0, 1), seed) + grain_hash(q - uint2(0, 1), seed));
        float l = dot(rgb, float3(0.299, 0.587, 0.114));
        rgb += n * 2.0 * p.grain / 255.0 * (1.0 - smoothstep(0.2, 0.7, l));
    }
    return float4(rgb, 1.0);
}

// The frame around a video picture, over the whole target: the frame at the video's scale
// (p.scale screen pixels per game pixel), placed so the video's first column and row (p.left,
// p.top) fall on the video's rectangle's corner (p.origin). The video's own rows (p.rows x p.cols
// from there) are left to the video; so are black pixels (the screen's own black shows). Rows
// below the video that don't fit on the screen are lifted by p.lift screen pixels, over the
// video's bottom (the opening's caption on a 16:9 screen). Sharp bilinear as in fragment_main.
struct VideoFrameParams { float2 origin; float scale; float left; float top; float cols; float rows;
                          float used; float lift; float bottom; float prescale; float pad; };
fragment float4 fragment_video_frame(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                                     constant VideoFrameParams &p [[buffer(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float2 s = c.position.xy;
    bool lifted = p.lift > 0.0 && s.y >= p.bottom - p.lift;
    if (lifted) s.y += p.lift;
    float2 texel = (s - p.origin) / p.scale + float2(p.left, p.top);
    bool video = texel.x >= p.left && texel.x < p.left + p.cols && texel.y >= p.top && texel.y < p.top + p.rows;
    if (video) discard_fragment();
    float2 full = float2(picture.get_width(), picture.get_height());
    float2 size = float2(full.x * p.used, full.y);
    if (texel.x < 0.0 || texel.y < 0.0 || texel.x >= size.x || texel.y >= size.y) discard_fragment();
    float2 d = fract(texel) - 0.5;
    float range = 0.5 - 0.5 / p.prescale;
    float2 f = (d - clamp(d, -range, range)) * p.prescale + 0.5;
    float2 at = min(floor(texel) + f, size - 0.5);
    float4 v = picture.sample(smooth, at / full);
    if (max(v.r, max(v.g, v.b)) < 0.02) discard_fragment();
    return float4(v.rgb, 1.0);
}

// The Direct3D path's finished picture: already the rectangle's size (shown 1:1), bilinear only
// for a frame or two after the window changes size.
fragment float4 fragment_smooth(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                                constant Params &p [[buffer(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float last = p.used - 0.5 / picture.get_width();
    return float4(picture.sample(smooth, float2(min(c.uv.x * p.used, last), c.uv.y)).rgb, 1.0);
}

// The Direct3D path's picture when it is smaller than the rectangle (render_scale.rs): bicubic
// (Mitchell-Netravali with B = 0 and C = p.c: 0.5 is Catmull-Rom, more is sharper) in nine
// bilinear fetches, every tap kept inside the frame's first columns (p.used).
struct UpscaleParams { float used; float c; };
float2 cubic_near(float2 d, float c) { return ((2.0 - c) * d - (3.0 - c)) * d * d + 1.0; }
float2 cubic_far(float2 d, float c) { return c * (((5.0 - d) * d - 8.0) * d + 4.0); }
fragment float4 fragment_upscale(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                                 constant UpscaleParams &p [[buffer(0)]]) {
    constexpr sampler linear_edge(filter::linear, address::clamp_to_edge);
    float2 full = float2(picture.get_width(), picture.get_height());
    float2 size = float2(full.x * p.used, full.y);
    float2 pos = c.uv * size;
    float2 base = floor(pos - 0.5) + 0.5;
    float2 f = pos - base;
    float2 w0 = cubic_far(1.0 + f, p.c);
    float2 w1 = cubic_near(f, p.c);
    float2 w2 = cubic_near(1.0 - f, p.c);
    float2 w3 = cubic_far(2.0 - f, p.c);
    float2 w12 = w1 + w2;
    float2 lo = float2(0.5);
    float2 hi = size - 0.5;
    float2 a = clamp(base - 1.0, lo, hi);
    float2 b = clamp(base + w2 / w12, lo, hi);
    float2 d = clamp(base + 2.0, lo, hi);
    float2 inv = 1.0 / full;
    float3 rgb = picture.sample(linear_edge, float2(a.x, a.y) * inv).rgb * (w0.x * w0.y)
               + picture.sample(linear_edge, float2(b.x, a.y) * inv).rgb * (w12.x * w0.y)
               + picture.sample(linear_edge, float2(d.x, a.y) * inv).rgb * (w3.x * w0.y)
               + picture.sample(linear_edge, float2(a.x, b.y) * inv).rgb * (w0.x * w12.y)
               + picture.sample(linear_edge, float2(b.x, b.y) * inv).rgb * (w12.x * w12.y)
               + picture.sample(linear_edge, float2(d.x, b.y) * inv).rgb * (w3.x * w12.y)
               + picture.sample(linear_edge, float2(a.x, d.y) * inv).rgb * (w0.x * w3.y)
               + picture.sample(linear_edge, float2(b.x, d.y) * inv).rgb * (w12.x * w3.y)
               + picture.sample(linear_edge, float2(d.x, d.y) * inv).rgb * (w3.x * w3.y);
    return float4(clamp(rgb, 0.0, 1.0), 1.0);
}
"#;

/// Called on the game thread by `Flip`: copies the front buffer (guest memory at `pixels`,
/// `pitch` bytes per row) and has the presenter thread show it.
pub fn submit(pixels: u32, pitch: u32) {
    submit_with_video(pixels, pitch, None);
}

/// The same with the video picture the frame shows (`find_video_picture`), which
/// the window draws as its own layer.
pub fn submit_with_video(pixels: u32, pitch: u32, video: Option<VideoPicture>) {
    let width = picture_width(pitch);
    submit_frame(read_picture_sized(pixels, pitch, width), width, video);
}

/// The frame's own width (widescreen.rs: 640, or wider on the location in full screen).
pub fn picture_width(pitch: u32) -> usize {
    (crate::widescreen::active() as usize).min(pitch as usize / 2).clamp(1, crate::widescreen::WIDEST as usize)
}

/// `--original-video-lines`: videos as the game draws them in the 4:3 screen (the cinematics
/// on every other line); no video layer.
pub static ORIGINAL_VIDEO_LINES: AtomicBool = AtomicBool::new(false);

/// How the video layer is scaled (`--video-filter`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VideoFilter {
    /// FFmpeg's bicubic scaler doubles the picture's height (the rows it fills line-doubled),
    /// then MetalFX scales that evenly both ways to the screen: the default.
    MetalFx,
    /// MetalFX straight from the picture's own rows (twice the scale down as across).
    MetalFxDirect,
    /// No MetalFX: the picture bilinear.
    Bilinear,
}

static VIDEO_FILTER: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// `--video-filter metalfx|metalfx-direct|bilinear`; false for another name.
pub fn set_video_filter(name: &str) -> bool {
    let f = match name {
        "metalfx" => VideoFilter::MetalFx,
        "metalfx-direct" => VideoFilter::MetalFxDirect,
        "bilinear" => VideoFilter::Bilinear,
        _ => return false,
    };
    VIDEO_FILTER.store(f as u8, Ordering::Relaxed);
    true
}

pub fn video_filter() -> VideoFilter {
    match VIDEO_FILTER.load(Ordering::Relaxed) {
        1 => VideoFilter::MetalFxDirect,
        2 => VideoFilter::Bilinear,
        _ => VideoFilter::MetalFx,
    }
}

/// `denoise_window`: a neighbour's pixel counts only while it differs from the centre's by up to
/// this × the noise level (`noise_level`), within `CHANGE_LIMITS` levels: bigger is motion or a
/// cut, not grain.
const CHANGE_FACTOR: f32 = 3.0;
const CHANGE_LIMITS: (f32, f32) = (2.0, 24.0);

/// The noise level of a picture (`width` × `height`, 0xAARRGGBB), in levels of 255: the median
/// size of its luma's high-pass part (each pixel minus its 3×3 mean), every 3rd pixel, scaled to
/// a standard deviation (/ 0.6745). The cinematics' dark scenes are about 3 times as noisy as
/// their bright ones (VideoNoiseByLevel.py), so one fixed threshold is too weak for one or too
/// strong for the other.
pub fn noise_level(pixels: &[u32], width: usize, height: usize) -> f32 {
    let luma = |v: u32| 0.299 * ((v >> 16) & 0xff) as f32 + 0.587 * ((v >> 8) & 0xff) as f32 + 0.114 * (v & 0xff) as f32;
    let mut sizes = Vec::new();
    for y in (1..height.saturating_sub(1)).step_by(3) {
        for x in (1..width.saturating_sub(1)).step_by(3) {
            let mut sum = 0.0;
            for dy in 0..3 {
                for dx in 0..3 {
                    sum += luma(pixels[(y + dy - 1) * width + x + dx - 1]);
                }
            }
            sizes.push((luma(pixels[y * width + x]) - sum / 9.0).abs());
        }
    }
    if sizes.is_empty() {
        return 0.0;
    }
    let mid = sizes.len() / 2;
    let (_, median, _) = sizes.select_nth_unstable_by(mid, |a, b| a.total_cmp(b));
    *median / 0.6745
}

/// `--video-nlmeans F`: the video layer's spatial denoise (`nlmeans`), its strength F × the
/// noise level (f32 bits; 0 = off). 0.7 by default (`NLMEANS_DEFAULT`).
pub static VIDEO_NLMEANS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(NLMEANS_DEFAULT);
const NLMEANS_DEFAULT: u32 = 0x3f33_3333; // 0.7f32.to_bits()

pub fn video_nlmeans() -> f32 {
    f32::from_bits(VIDEO_NLMEANS.load(Ordering::Relaxed))
}

/// `nlmeans`' patch radius (5×5 patches: the grain's blotches are bigger than a pixel, so the
/// patches must be bigger still to tell them from texture) and search radius (pixels each way).
const PATCH: usize = 2;
const REACH: i32 = 6;

/// Non-local means (Buades, Coll and Morel 2005) on a video picture (`width` × `height`,
/// 0xAARRGGBB), in place: each pixel becomes the weighted mean of the pixels within `REACH`
/// whose surroundings (the 5×5 patch around each) look alike: weight exp(-max(d² - 2σ², 0) /
/// h²), d² the mean squared difference of the two patches per channel, σ the picture's noise
/// level as decoded (`noise`, `noise_level`), h = `factor` × σ; the pixel itself weighs as much
/// as its best match. Unlike a sigma filter, which averages a pixel
/// only with neighbours of a similar level and so flattens dark areas into patches ("painted"), texture
/// is averaged with texture that matches it and survives, while the grain, which matches
/// nothing in particular, is averaged away. The work is split by rows over the CPU's cores;
/// each offset's patch distances come from running sums (the cost doesn't grow with the patch).
pub fn nlmeans(pixels: &mut [u32], width: usize, height: usize, noise: f32, factor: f32) {
    let n = width * height;
    if factor <= 0.0 || noise <= 0.0 || pixels.len() < n || width <= 2 * PATCH || height <= 2 * PATCH {
        return;
    }
    // The channels as separate planes, padded by the reach and the patch on every side with
    // the edge pixels repeated: no clamping in the loops below (the same values as clamping).
    let pad = REACH as usize + PATCH;
    let (pw, ph) = (width + 2 * pad, height + 2 * pad);
    let mut planes = [vec![0.0f32; pw * ph], vec![0.0f32; pw * ph], vec![0.0f32; pw * ph]];
    for py in 0..ph {
        let y = py.saturating_sub(pad).min(height - 1);
        for px in 0..pw {
            let v = pixels[y * width + px.saturating_sub(pad).min(width - 1)];
            planes[0][py * pw + px] = ((v >> 16) & 0xff) as f32;
            planes[1][py * pw + px] = ((v >> 8) & 0xff) as f32;
            planes[2][py * pw + px] = (v & 0xff) as f32;
        }
    }
    let h2 = (factor * noise).powi(2);
    let s2 = 2.0 * noise * noise;
    let area = ((2 * PATCH + 1) * (2 * PATCH + 1)) as f32;
    let threads = std::thread::available_parallelism().map_or(4, |c| c.get()).min(16);
    let band = height.div_ceil(threads);
    let mut out = vec![0u32; n];
    let exp_table = &*EXP_TABLE;
    std::thread::scope(|scope| {
        for (b, chunk) in out.chunks_mut(band * width).enumerate() {
            let [p0, p1, p2] = &planes;
            scope.spawn(move || {
                let (y0, y1) = (b * band, (b * band + chunk.len() / width).min(height));
                let rows = y1 - y0;
                let cw = width + 2 * PATCH;
                let mut sum = [vec![0.0f32; rows * width], vec![0.0f32; rows * width], vec![0.0f32; rows * width]];
                let mut total = vec![0.0f32; rows * width];
                let mut best = vec![0.0f32; rows * width];
                // Per offset: each pixel's squared difference (summed over channels) for the rows
                // the band's patches reach, summed down each column over the patch's height, then
                // along each row over its width.
                let reach_rows = rows + 2 * PATCH;
                let mut diff = vec![0.0f32; reach_rows * width];
                let mut column = vec![0.0f32; rows * cw];
                let mut run = vec![0.0f32; width];
                let mut window = vec![0.0f32; width];
                for dy in -REACH..=REACH {
                    for dx in -REACH..=REACH {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let shift = (dy * pw as i32 + dx) as isize;
                        for r in 0..reach_rows {
                            // Padded row of picture row y0 + r − PATCH.
                            let a = (y0 + r + pad - PATCH) * pw + pad;
                            let c = (a as isize + shift) as usize;
                            let d = &mut diff[r * width..(r + 1) * width];
                            let (a0, a1, a2) = (&p0[a..a + width], &p1[a..a + width], &p2[a..a + width]);
                            let (c0, c1, c2) = (&p0[c..c + width], &p1[c..c + width], &p2[c..c + width]);
                            for x in 0..width {
                                d[x] = (a0[x] - c0[x]).powi(2) + (a1[x] - c1[x]).powi(2) + (a2[x] - c2[x]).powi(2);
                            }
                        }
                        run.copy_from_slice(&diff[..width]);
                        for r in 1..2 * PATCH + 1 {
                            for (s, d) in run.iter_mut().zip(&diff[r * width..(r + 1) * width]) {
                                *s += d;
                            }
                        }
                        for r in 0..rows {
                            let row = &mut column[r * cw..(r + 1) * cw];
                            row[PATCH..PATCH + width].copy_from_slice(&run);
                            row[..PATCH].fill(run[0]);
                            row[PATCH + width..].fill(run[width - 1]);
                            if r + 1 < rows {
                                let (add, sub) = (&diff[(r + 2 * PATCH + 1) * width..][..width], &diff[r * width..][..width]);
                                for x in 0..width {
                                    run[x] += add[x] - sub[x];
                                }
                            }
                        }
                        for r in 0..rows {
                            let row = &column[r * cw..(r + 1) * cw];
                            let mut s: f32 = row[..2 * PATCH + 1].iter().sum();
                            for x in 0..width {
                                window[x] = s;
                                if x + 1 < width {
                                    s += row[x + 2 * PATCH + 1] - row[x];
                                }
                            }
                            let c = ((y0 + r + pad) * pw + pad) as isize + shift;
                            let c = c as usize;
                            let (c0, c1, c2) = (&p0[c..c + width], &p1[c..c + width], &p2[c..c + width]);
                            let i = r * width;
                            let [s0, s1, s2_] = &mut sum;
                            let (s0, s1, s2_) = (&mut s0[i..i + width], &mut s1[i..i + width], &mut s2_[i..i + width]);
                            let (t, bst) = (&mut total[i..i + width], &mut best[i..i + width]);
                            for x in 0..width {
                                let d2 = window[x] / (3.0 * area);
                                let e = (d2 - s2).max(0.0) / h2;
                                let w = exp_table.weight(e);
                                if w > 1e-4 {
                                    s0[x] += w * c0[x];
                                    s1[x] += w * c1[x];
                                    s2_[x] += w * c2[x];
                                    t[x] += w;
                                    bst[x] = bst[x].max(w);
                                }
                            }
                        }
                    }
                }
                for r in 0..rows {
                    let a = (y0 + r + pad) * pw + pad;
                    for x in 0..width {
                        let i = r * width + x;
                        let own = [p0[a + x], p1[a + x], p2[a + x]];
                        let w = best[i].max(1e-3);
                        let t = total[i] + w;
                        let v = |k: usize, shift: u32| (((sum[k][i] + w * own[k]) / t).round().clamp(0.0, 255.0) as u32) << shift;
                        chunk[i] = 0xff00_0000 | v(0, 16) | v(1, 8) | v(2, 0);
                    }
                }
            });
        }
    });
    pixels[..n].copy_from_slice(&out);
}

/// exp(−e) for `nlmeans`' weights from a table, linearly interpolated (off by under 2·10⁻⁶, far
/// below a level; the exp itself was most of the filter's time), 0 from e = 9.3 (under the
/// 1e-4 the filter leaves out anyway).
struct ExpTable(Vec<f32>);

const EXP_STEPS: f32 = 256.0;
const EXP_END: f32 = 9.3;

static EXP_TABLE: std::sync::LazyLock<ExpTable> =
    std::sync::LazyLock::new(|| ExpTable((0..=(EXP_END * EXP_STEPS) as usize + 1).map(|i| (-(i as f32) / EXP_STEPS).exp()).collect()));

impl ExpTable {
    #[inline]
    fn weight(&self, e: f32) -> f32 {
        if e >= EXP_END {
            return 0.0;
        }
        let f = e * EXP_STEPS;
        let i = f as usize;
        let t = f - i as f32;
        self.0[i] + t * (self.0[i + 1] - self.0[i])
    }
}

/// `--video-lookahead N`: the look-ahead denoise (`denoise_window`) over N pictures before and
/// N after each one (ffmpeg.rs decodes that far ahead); 0 = off. 3 by default.
pub static VIDEO_LOOKAHEAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(3);

pub fn video_lookahead() -> usize {
    VIDEO_LOOKAHEAD.load(Ordering::Relaxed).min(6) as usize
}

/// The look-ahead denoise: picture `center` of `pictures` (consecutive video pictures, `width` ×
/// `height`, 0xAARRGGBB, the ones before and after it as far as there are any) into `out`, each
/// pixel the mean of its own value and the same pixel in the others, where nothing moved there:
/// a neighbour counts fully while the 3×3 means around the pixel (in which the grain mostly
/// cancels out) differ from the centre's by up to `WINDOW_MOTION_FACTOR` × the noise level
/// (within `WINDOW_MOTION_LIMITS`) and the pixel itself by up to `CHANGE_FACTOR` × the noise
/// level; not at all from twice that. With pictures from both sides, nothing lags behind (a
/// recursive filter can only look back, so it must choose between smear and
/// flicker), and
/// the grain's blotches, which change from picture to picture, average out. A moving pixel keeps
/// only the pictures where it didn't move. (Motion compensation, 8×8 block matching, makes the
/// blotches worse, 0.56 against 0.44 levels: in grainy areas it
/// matches blocks on the grain.) The grain itself mostly stays from picture to
/// picture (the compression copies unchanged blocks), so this calms its changes, the
/// blotches, but removes little of it: that is the spatial filter's work.
/// (The decoder computes each picture's means once and calls `denoise_window_with`.)
#[cfg(test)]
pub fn denoise_window(pictures: &[&[u32]], center: usize, out: &mut [u32], width: usize, height: usize) {
    let means: Vec<Vec<[f32; 3]>> = pictures.iter().map(|p| window_means(p, width, height)).collect();
    let refs: Vec<&[[f32; 3]]> = means.iter().map(|m| m.as_slice()).collect();
    denoise_window_with(pictures, &refs, center, out, width, height);
}

/// A picture's 3×3 means per channel (R, G, B), edges clamped: what `denoise_window_with` checks
/// for motion. The decoder computes them once per picture (each is in 2N + 1 windows).
pub fn window_means(p: &[u32], width: usize, height: usize) -> Vec<[f32; 3]> {
    let ch = |v: u32, k: usize| ((v >> (16 - 8 * k)) & 0xff) as f32;
    let mut m = vec![[0.0f32; 3]; width * height];
    if width < 3 || height < 3 || p.len() < width * height {
        return m;
    }
    for y in 0..height {
        let (y0, y1) = (y.saturating_sub(1), (y + 1).min(height - 1));
        for x in 0..width {
            let (x0, x1) = (x.saturating_sub(1), (x + 1).min(width - 1));
            let mut s = [0.0f32; 3];
            for yy in y0..=y1 {
                for &v in &p[yy * width + x0..=yy * width + x1] {
                    for (k, sk) in s.iter_mut().enumerate() {
                        *sk += ch(v, k);
                    }
                }
            }
            let count = ((y1 - y0 + 1) * (x1 - x0 + 1)) as f32;
            m[y * width + x] = s.map(|v| v / count);
        }
    }
    m
}

/// `denoise_window` with each picture's `window_means` given; the rows are split over the CPU's
/// cores.
pub fn denoise_window_with(pictures: &[&[u32]], means: &[&[[f32; 3]]], center: usize, out: &mut [u32], width: usize, height: usize) {
    let n = width * height;
    let c = pictures[center];
    if pictures.len() < 2 || means.len() != pictures.len() || means.iter().any(|m| m.len() < n) || out.len() < n || width < 3 || height < 3 {
        out[..n].copy_from_slice(&c[..n]);
        return;
    }
    let noise = noise_level(c, width, height);
    let t = (CHANGE_FACTOR * noise).clamp(CHANGE_LIMITS.0, CHANGE_LIMITS.1);
    let tm = (WINDOW_MOTION_FACTOR * noise).clamp(WINDOW_MOTION_LIMITS.0, WINDOW_MOTION_LIMITS.1);
    let ch = |v: u32, k: usize| ((v >> (16 - 8 * k)) & 0xff) as f32;
    let threads = std::thread::available_parallelism().map_or(4, |c| c.get()).min(16);
    let band = height.div_ceil(threads) * width;
    std::thread::scope(|scope| {
        for (b, chunk) in out[..n].chunks_mut(band).enumerate() {
            scope.spawn(move || {
                for (o, slot) in chunk.iter_mut().enumerate() {
                    let i = b * band + o;
                    let mut sum = [ch(c[i], 0), ch(c[i], 1), ch(c[i], 2)];
                    let mut weight = 1.0;
                    for (j, p) in pictures.iter().enumerate() {
                        if j == center {
                            continue;
                        }
                        let moved = (0..3).map(|k| (means[j][i][k] - means[center][i][k]).abs()).fold(0.0, f32::max);
                        let changed = (0..3).map(|k| (ch(p[i], k) - ch(c[i], k)).abs()).fold(0.0, f32::max);
                        let w = (1.0 - (moved / tm - 1.0).clamp(0.0, 1.0)) * (1.0 - (changed / t - 1.0).clamp(0.0, 1.0));
                        if w > 0.0 {
                            for (k, sk) in sum.iter_mut().enumerate() {
                                *sk += w * ch(p[i], k);
                            }
                            weight += w;
                        }
                    }
                    let v = |k: usize| ((sum[k] / weight).round().clamp(0.0, 255.0) as u32) << (16 - 8 * k);
                    *slot = 0xff00_0000 | v(0) | v(1) | v(2);
                }
            });
        }
    });
}

/// `--video-deblock N`: the video layer's deblocking (`deblock`), smoothing steps of up to N
/// levels at the compression's 8×8 block edges; 0 = off. 8 by default.
pub static VIDEO_DEBLOCK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(8);

/// How far a side of a block edge may vary (levels, per channel, over its 4 pixels) and still
/// count as flat for `deblock`: VideoBlocks.py's limit.
const DEBLOCK_FLAT: i32 = 6;

/// Deblocking: the cinematics are MS-MPEG-4 (8×8 DCT blocks, no deblocking filter of their
/// own), and at their low bitrate a block's edge is often a small step in a flat area (1.3 to
/// 1.5 times the steps inside the blocks, VideoBlocks.py), which non-local means
/// keeps as structure and MetalFX sharpens into a grid. Across each block edge (columns 7|8,
/// rows 7|8 and so on) the 4 pixels on each side are taken; where both sides are flat (each
/// varies by at most `DEBLOCK_FLAT` per channel) and the step between them is at most `limit`
/// levels (a real edge is bigger), the step is spread into a ramp over the 8 pixels. Columns
/// first, then rows. `pixels` is `width` × `height`, 0xAARRGGBB.
pub fn deblock(pixels: &mut [u32], width: usize, height: usize, limit: u32) {
    if limit == 0 || width < 16 || height < 16 || pixels.len() < width * height {
        return;
    }
    let limit = limit as i32;
    let ch = |v: u32, k: usize| ((v >> (16 - 8 * k)) & 0xff) as i32;
    // One edge: the 8 pixels at `at(0..8)`, the edge between 3 and 4.
    let edge = |pixels: &mut [u32], at: &dyn Fn(usize) -> usize| {
        let line: [u32; 8] = std::array::from_fn(|i| pixels[at(i)]);
        let mut steps = [0i32; 3];
        for (k, step) in steps.iter_mut().enumerate() {
            let side = |r: std::ops::Range<usize>| {
                let v = r.map(|i| ch(line[i], k));
                v.clone().max().unwrap() - v.min().unwrap()
            };
            if side(0..4) > DEBLOCK_FLAT || side(4..8) > DEBLOCK_FLAT {
                return;
            }
            // The step between the two sides' means.
            let (a, b): (i32, i32) = ((0..4).map(|i| ch(line[i], k)).sum(), (4..8).map(|i| ch(line[i], k)).sum());
            *step = b - a; // × 4
            if step.abs() > 4 * limit {
                return;
            }
        }
        for i in 0..8 {
            // A ramp in place of the step: −3.5/8 … +3.5/8 of it, pixel 3 and 4 the middle.
            let w = 2 * i as i32 - 7;
            let mut v = 0xff00_0000u32;
            for (k, step) in steps.iter().enumerate() {
                let side = if i < 4 { 1 } else { -1 };
                // On the low side the ramp rises from −step/2 towards 0 at the edge; the
                // correction is the ramp minus the flat side's offset (−step/2 or +step/2).
                let correction = (*step * (w + 8 * side)) as f32 / 64.0;
                let c = (ch(line[i], k) as f32 + correction).round().clamp(0.0, 255.0) as u32;
                v |= c << (16 - 8 * k);
            }
            pixels[at(i)] = v;
        }
    };
    for y in 0..height {
        for x in (8..width - 4).step_by(8) {
            edge(pixels, &|i| y * width + x - 4 + i);
        }
    }
    for y in (8..height - 4).step_by(8) {
        for x in 0..width {
            edge(pixels, &|i| (y - 4 + i) * width + x);
        }
    }
}

/// `denoise_window`'s motion limit: this × the noise level, within the limits (levels). Both
/// pictures' means carry grain, so a change of the noise level itself is still grain.
const WINDOW_MOTION_FACTOR: f32 = 1.0;
const WINDOW_MOTION_LIMITS: (f32, f32) = (1.5, 4.0);

/// `--video-grain N`: film grain over the upscaled video, N levels at most, in the dark
/// (`fragment_video`); 0 = none. 6 by default.
pub static VIDEO_GRAIN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(6);

/// `--video-prescale N`: FFmpeg's bicubic scaler makes the video layer's picture N times larger
/// still (both ways) before MetalFX, so MetalFX scales less and sees leftover grain as soft
/// shading, not as edges to sharpen into zigzags. 1 (the default): only the doubled height.
pub static VIDEO_PRESCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// The size of the full-precision picture FFmpeg makes for the video layer from a picture
/// `width` × `height` (ffmpeg.rs): twice the height, the rows it fills line-doubled (unless
/// MetalFX takes the picture's own rows, `--video-filter metalfx-direct`), and then
/// `--video-prescale` times larger.
pub fn video_full_size(width: u32, height: u32) -> (u32, u32) {
    let k = VIDEO_PRESCALE.load(Ordering::Relaxed).clamp(1, 4);
    let h = if video_filter() == VideoFilter::MetalFxDirect { height } else { 2 * height };
    (k * width, k * h)
}

/// A video picture the game drew on the screen (`play_video`, `f_00436ae0`): line-doubled (its
/// fourth argument: each row of the 640×180 cinematics on every other screen row, rows 60, 62,
/// ... 418, the lines between left black) or 1:1 (the start-up videos topware 640×320 and logo
/// 480×256, centred in the 4:3 screen). The window shows it as its own layer instead, at its
/// shape (the picture's width : the frame rows it covers; 16:9 for the cinematics), as large as
/// the screen allows, upscaled by MetalFX (`Gpu::draw`), and the rest of the frame (the
/// opening's caption below the video) at the same scale around it.
pub struct VideoPicture {
    /// The decoder's picture at full precision, `full_width` × `full_height` (0xAARRGGBB;
    /// `ffmpeg::Video::full`).
    pub pixels: Vec<u32>,
    pub full_width: usize,
    pub full_height: usize,
    pub width: usize,
    /// The picture's own rows.
    pub height: usize,
    /// Frame rows per picture row: 2 line-doubled, 1 drawn 1:1.
    pub rows: usize,
    /// Where the game put it in the frame: its first column, and the frame row of its first row
    /// (it covers `rows × height` frame rows from there).
    pub left: usize,
    pub top: usize,
}

impl VideoPicture {
    /// The frame rows it covers.
    pub fn frame_rows(&self) -> usize {
        self.rows * self.height
    }
}

/// The video picture (`video`, `video_width` × `video_height` RGB 565, as the game got it; `full`
/// the same at full precision, with its height) if the frame (`frame`, `width` × 480) shows it
/// where `play_video` puts it, centred across (or at column 0): line-doubled, its rows at rows
/// `top`, `top + 2`, ... with `top` = 2 × ((480 − 2 × height) / 4) and the rows between black;
/// or 1:1 from row (480 − height) / 2. Checked on its first, middle and last rows (and the gaps
/// after them); None for any other picture. The layer's picture: `full` for a line-doubled one
/// (its height doubled for MetalFX, `video_full_size`); for a 1:1 one `source`, the same picture
/// before the doubling (`video_width` × `video_height`), so MetalFX scales it evenly both ways.
pub fn find_video_picture(frame: &[u16], width: usize, video: &[u16], (full, full_width, full_height): (&[u32], usize, usize), source: &[u32], video_width: usize, video_height: usize) -> Option<VideoPicture> {
    let size = video_width * video_height;
    if video_height == 0 || video_width > width || video_height > HEIGHT || video.len() < size || full.len() < full_width * full_height || source.len() < size {
        return None;
    }
    let checked = [0, video_height / 2, video_height - 1];
    let shows = |rows: usize, top: usize, left: usize| {
        checked.iter().all(|&r| {
            let y = top + rows * r;
            let screen = &frame[y * width + left..][..video_width];
            let gap_black = rows == 1 || frame[(y + 1) * width + left..][..video_width].iter().all(|&p| p == 0);
            screen == &video[r * video_width..][..video_width] && gap_black
        })
    };
    let ways = [(2, 2 * ((HEIGHT.saturating_sub(2 * video_height)) / 4)), (1, (HEIGHT - video_height) / 2)];
    let (rows, top, left) = ways
        .into_iter()
        .filter(|&(rows, _)| rows * video_height <= HEIGHT)
        .flat_map(|(rows, top)| [(width - video_width) / 2, 0].map(|left| (rows, top, left)))
        .find(|&(rows, top, left)| shows(rows, top, left))?;
    // A picture that is all black matches anywhere: no layer (the frame shows the same).
    if video.iter().all(|&p| p == 0) {
        return None;
    }
    let (pixels, full_width, full_height) = if rows == 1 { (source[..size].to_vec(), video_width, video_height) } else { (full[..full_width * full_height].to_vec(), full_width, full_height) };
    Some(VideoPicture { pixels, full_width, full_height, width: video_width, height: video_height, rows, left, top })
}

/// A `width`×480 picture at `pixels` in guest memory, `pitch` bytes per row (widescreen).
pub fn read_picture_sized(pixels: u32, pitch: u32, width: usize) -> Vec<u16> {
    read_picture_sized_rows(pixels, pitch, width, HEIGHT)
}

/// The same for a picture `height` rows high (a video's picture).
pub fn read_picture_sized_rows(pixels: u32, pitch: u32, width: usize, height: usize) -> Vec<u16> {
    let mut frame = Vec::new();
    read_picture_rows_into(pixels, pitch, width, height, &mut frame);
    frame
}

/// The same into `out` (cleared and resized), for a caller that keeps the vector from frame to
/// frame.
pub fn read_picture_rows_into(pixels: u32, pitch: u32, width: usize, height: usize, out: &mut Vec<u16>) {
    out.clear();
    out.resize(width * height, 0);
    for (y, row) in out.chunks_exact_mut(width).enumerate() {
        // SAFETY: the surface's rows are inside guest memory (made by ddraw.rs, pitch >= 2 × width).
        let src = unsafe { std::slice::from_raw_parts(crate::cpu::base().add((pixels + y as u32 * pitch) as usize) as *const u8, width * 2) };
        for (x, p) in row.iter_mut().enumerate() {
            *p = u16::from_le_bytes([src[2 * x], src[2 * x + 1]]);
        }
    }
}

/// Where the frame shown now (`shown_width()` × 480) goes in a target of `width` × `height`
/// pixels (`fit_picture`).
pub fn fit(width: u32, height: u32) -> (u32, u32, u32, u32) {
    fit_picture(shown_width(), width, height)
}

/// Where a picture `picture` game pixels wide (480 high) goes in a target of `width` × `height`
/// pixels: the largest rectangle of its shape that fits, centred, in whole pixels: (x, y, w, h).
/// Also used for the mouse.
/// A gap of up to `SNAP` pixels on an axis is closed (the picture is stretched that little):
/// the Mac's 4:3 window lock works in whole points, so a window such as 1029×771 points is a
/// pixel or two off 4:3, and an exact fit would leave a black line along its edge.
pub fn fit_picture(picture: u32, width: u32, height: u32) -> (u32, u32, u32, u32) {
    const SNAP: u32 = 2;
    let scale = (width as f64 / picture.max(1) as f64).min(height as f64 / HEIGHT as f64);
    let mut w = ((picture as f64 * scale).round() as u32).clamp(1, width.max(1));
    let mut h = ((HEIGHT as f64 * scale).round() as u32).clamp(1, height.max(1));
    if width.abs_diff(w) <= SNAP {
        w = width.max(1);
    }
    if height.abs_diff(h) <= SNAP {
        h = height.max(1);
    }
    ((width.saturating_sub(w)) / 2, (height.saturating_sub(h)) / 2, w, h)
}

/// A test picture for checking the display (`--test-picture`): eight vertical color bars
/// (white, yellow, cyan, green, magenta, red, blue, black) in the top half, a gray ramp from
/// black to white in the bottom half, and a 16×16 red square in the top-left corner (which way
/// is up and left). Built from RGB 565 values, the same way the game's pixels are.
pub fn test_picture() -> Vec<u16> {
    const BARS: [u16; 8] = [0xffff, 0xffe0, 0x07ff, 0x07e0, 0xf81f, 0xf800, 0x001f, 0x0000];
    let mut picture = vec![0u16; WIDTH * HEIGHT];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            picture[y * WIDTH + x] = if x < 16 && y < 16 {
                0xf800
            } else if y < HEIGHT / 2 {
                BARS[x * 8 / WIDTH]
            } else {
                let v = (x * 32 / WIDTH) as u16; // 0..31; green has 6 bits: 0..63
                v << 11 | (v << 1 | v >> 4) << 5 | v
            };
        }
    }
    picture
}

/// Shows `picture` (640×480 RGB 565) as the next frame, from any thread. A picture equal to
/// the last one is dropped: the video player redraws the same video frame hundreds of times a
/// second (21,126 screen updates, 905 different pictures in the start-up videos), and showing
/// each one kept the window's thread too busy for the window's own events (keys, full screen)
/// until the video ended.
pub fn submit_picture(picture: Vec<u16>) {
    submit_picture_sized(picture, WIDTH);
}

/// The same for a picture `width` × 480 (widescreen).
pub fn submit_picture_sized(picture: Vec<u16>, width: usize) {
    submit_frame(picture, width, None);
}

/// A frame already read (`read_picture_sized`), with its video picture (ddraw.rs).
pub fn submit_frame_with_video(picture: Vec<u16>, width: usize, video: Option<VideoPicture>) {
    submit_frame(picture, width, video);
}

fn submit_frame(picture: Vec<u16>, width: usize, video: Option<VideoPicture>) {
    {
        let mut last = LAST.lock().unwrap();
        // With the fps overlay a repeated picture is shown again when the overlay's text has
        // changed since (twice a second), so it updates; not every repeat: the start-up videos'
        // player hands over the same picture about 3000 times a second, and presenting each
        // kept the window's thread too busy for the keys that skip the video.
        let generation = crate::fps_overlay::generation();
        let new_text = crate::fps_overlay::enabled() && OVERLAY_SUBMITTED.swap(generation, Ordering::Relaxed) != generation;
        if last.as_deref() == Some(&picture[..]) && !new_text {
            // The frame's panel layer goes with it (the one shown is the same panel).
            NEXT_LAYER.lock().unwrap().take();
            return;
        }
        *last = Some(picture.clone());
    }
    let layer = NEXT_LAYER.lock().unwrap().take();
    *FRAME.lock().unwrap() = Some(Frame::Picture(picture, width, layer, video));
    wake_presenter();
}

/// Shows a finished texture from the Direct3D path as the next frame (game thread, at Flip).
/// The game's queue signals `ready` with `frame` once the texture holds it (`Metal`).
/// `columns`: the game pixels it covers across, and the frame's share of them.
pub fn submit_texture(texture: Retained<ProtocolObject<dyn MTLTexture>>, frame: u64, columns: Columns, interface: Option<Vec<u32>>) {
    *LAST.lock().unwrap() = None;
    let layer = NEXT_LAYER.lock().unwrap().take();
    *FRAME.lock().unwrap() = Some(Frame::Texture(SharedTexture(texture), frame, columns, layer, interface));
    wake_presenter();
}

/// The size of the window `--save-screens` draws a video layer into (`save_video_window`):
/// full screen on a 14-inch MacBook Pro below its camera notch, in pixels (1512 × 949 points).
pub const VIDEO_WINDOW: (usize, usize) = (3024, 1898);

/// `--save-screens`: the frame with its video layer as the window would show it in a
/// `VIDEO_WINDOW` screen (MetalFX and all), as a 24-bit BMP at `path`, and MetalFX's input
/// picture beside it (`video_N.bmp` for `window_N.bmp`). Drawn on the calling
/// thread with a GPU side of its own.
pub fn save_video_window(path: &std::path::Path, frame: &[u16], width: usize, video: &VideoPicture) {
    thread_local! {
        static GPU: Option<Gpu> = Gpu::new().map_err(|e| eprintln!("gorky17: warning: no video window pictures: {e}")).ok();
    }
    GPU.with(|gpu| {
        let Some(gpu) = gpu else { return };
        gpu.upload_sized(frame, width);
        let (w, h) = VIDEO_WINDOW;
        let result = gpu.render_video_offscreen(w, h, width, video).and_then(|bgra| save_bmp_bgra(path, &bgra, w, h).map_err(|e| e.to_string()));
        if let Err(e) = result {
            eprintln!("gorky17: warning: can't save {}: {e}", path.display());
        }
        // MetalFX's input next to it (video_N.bmp): the full-precision picture.
        let input = path.with_file_name(path.file_name().map_or("video.bmp".into(), |n| n.to_string_lossy().replacen("window_", "video_", 1)));
        let bytes: Vec<u8> = video.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        if let Err(e) = save_bmp_bgra(&input, &bytes, video.full_width, video.full_height) {
            eprintln!("gorky17: warning: can't save {}: {e}", input.display());
        }
    });
}

/// `--save-screens` of Direct3D's twins: `texture` (the twin, shared storage) drawn as the window
/// would show it in a `width` × `height` picture (the final upscale, render_scale.rs), as a
/// 24-bit BMP at `path`. `columns`: the frame's. `interface`: the frame's interface layer, if it
/// has one. Drawn with a GPU side of its own on the calling thread.
pub fn save_shown(path: &std::path::Path, texture: &ProtocolObject<dyn MTLTexture>, columns: Columns, interface: Option<&[u32]>, width: usize, height: usize) {
    thread_local! {
        static GPU: Option<Gpu> = Gpu::new().map_err(|e| eprintln!("gorky17: warning: no shown pictures: {e}")).ok();
    }
    GPU.with(|gpu| {
        let Some(gpu) = gpu else { return };
        let result = gpu.render_offscreen_overlay(width, height, columns.width, None, None, Some((texture, columns.of)), interface, false).and_then(|bgra| save_bmp_bgra(path, &bgra, width, height).map_err(|e| e.to_string()));
        if let Err(e) = result {
            eprintln!("gorky17: warning: can't save {}: {e}", path.display());
        }
    });
}

/// Saves a `width` × `height` BGRA 8 picture (4 bytes per pixel: B, G, R, A) as a 24-bit BMP.
pub fn save_bmp_bgra(path: &std::path::Path, bgra: &[u8], width: usize, height: usize) -> std::io::Result<()> {
    let row = (width * 3 + 3) & !3;
    let size = 54 + row * height;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for y in (0..height).rev() {
        let start = out.len();
        for x in 0..width {
            let i = (y * width + x) * 4;
            out.extend_from_slice(&bgra[i..i + 3]);
        }
        out.resize(start + row, 0);
    }
    std::fs::write(path, out)
}

/// Saves a `width`×480 RGB 565 picture as a 24-bit BMP file (`--save-screens`, for looking at
/// what the game shows without a screen; `sips -s format png` turns it into PNG).
pub fn save_bmp_sized(path: &std::path::Path, picture: &[u16], width: usize) -> std::io::Result<()> {
    let (w, h) = (width as u32, HEIGHT as u32);
    let row = (w * 3 + 3) & !3; // rows padded to 4 bytes
    let mut out = Vec::with_capacity(54 + (row * h) as usize);
    out.extend_from_slice(b"BM");
    for v in [54 + row * h, 0, 54, 40, w, h] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&24u16.to_le_bytes()); // bits per pixel
    for v in [0u32, row * h, 2835, 2835, 0, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for y in (0..HEIGHT).rev() {
        // BMP rows go bottom to top, pixels as B, G, R.
        for &p in &picture[y * width..(y + 1) * width] {
            let (r, g, b) = ((p >> 11) & 31, (p >> 5) & 63, p & 31);
            out.extend_from_slice(&[(b << 3 | b >> 2) as u8, (g << 2 | g >> 4) as u8, (r << 3 | r >> 2) as u8]);
        }
        out.resize(out.len() + (row - w * 3) as usize, 0);
    }
    std::fs::write(path, out)
}

/// The GPU side: the device, the shader, and the RGB 565 texture the frames go into (as wide as
/// the widest frame, widescreen.rs's WIDEST; a frame uses its first columns).
/// Kept apart from the window so a test can draw into an off-screen picture with the same code.
pub struct Gpu {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pipeline: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    /// For the Direct3D path's finished textures (`fragment_smooth`).
    smooth: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    /// The same, upscaled by a bicubic filter (`fragment_upscale`), when the texture is smaller
    /// than the picture's rectangle (render_scale.rs).
    upscale_filter: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    texture: Retained<ProtocolObject<dyn MTLTexture>>,
    /// The panel layer (`fragment_layer`) and its 640 × 480 BGRA textures.
    layer: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    layer_textures: std::cell::RefCell<LayerTextures>,
    /// The interface layer of a render-scaled frame (`fragment_layer` again): its WIDEST × 480
    /// BGRA textures.
    interface_textures: std::cell::RefCell<LayerTextures>,
    /// The video layer (`VideoPicture`): the picture itself (`fragment_video`) and the frame
    /// around it (`fragment_video_frame`).
    video: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    video_frame: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    upscale: std::cell::RefCell<VideoUpscale>,
    /// The fps overlay (`draw_overlay`): its pipeline (blended), and its texture with the
    /// picture's size and generation (fps_overlay.rs, `picture_since`), made anew when it changes.
    overlay: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    overlay_texture: std::cell::RefCell<(u64, Option<(Retained<ProtocolObject<dyn MTLTexture>>, usize, usize)>)>,
}

/// MetalFX for the video layer: the scaler for the picture's and the rectangle's sizes, and its
/// output texture (reused: the window's queue runs its command buffers in order). `failed`:
/// MetalFX can't (said once); the picture is then drawn bilinear.
#[derive(Default)]
struct VideoUpscale {
    scaler: Option<crate::direct3d::Upscaler>,
    output: Option<Retained<ProtocolObject<dyn MTLTexture>>>,
    failed: bool,
}

/// The textures of one window layer (the panel's, the interface's). The CPU writes a layer at
/// once (`replaceRegion`), but the command buffer that draws the last frame may not have run
/// yet: a Direct3D frame's waits on the game's queue (`ready`), which can be more than a frame
/// behind. Into the same texture, that frame showed the next frame's layer over its own picture,
/// whose copy of the interface (painted into the twin) sat where it was a frame before: a
/// carried item and its text left a faint trail behind them, at fast mouse moves, only in full
/// screen (the interface layer needs a render scale). So each upload goes into a texture no
/// recorded command buffer still reads (`current`, then `used_by` the one that draws it).
struct LayerTextures {
    /// Each texture with the last command buffer that reads it.
    textures: Vec<(Retained<ProtocolObject<dyn MTLTexture>>, Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>>)>,
    current: usize,
}

impl LayerTextures {
    /// More are made while all are in use; past this many the oldest is dropped (Metal keeps
    /// it alive for its command buffer).
    const KEPT: usize = 4;

    fn new(device: &ProtocolObject<dyn MTLDevice>) -> Result<LayerTextures, String> {
        Ok(LayerTextures { textures: vec![(Gpu::texture(device, MTLPixelFormat::BGRA8Unorm, MTLTextureUsage::ShaderRead)?, None)], current: 0 })
    }

    /// `width` × 480 values (0xAARRGGBB) into the first columns of a texture no command buffer
    /// still reads, which becomes `current`.
    fn upload(&mut self, device: &ProtocolObject<dyn MTLDevice>, pixels: &[u32], width: usize) {
        assert!(width <= crate::widescreen::WIDEST as usize && pixels.len() == width * HEIGHT);
        let free = |c: &Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>>| c.as_ref().is_none_or(|c| matches!(c.status(), MTLCommandBufferStatus::Completed | MTLCommandBufferStatus::Error));
        self.current = match self.textures.iter().position(|(_, c)| free(c)) {
            Some(i) => i,
            None => {
                if self.textures.len() >= Self::KEPT {
                    self.textures.remove(0);
                }
                self.textures.push((Gpu::texture(device, MTLPixelFormat::BGRA8Unorm, MTLTextureUsage::ShaderRead).expect("Metal: no layer texture"), None));
                self.textures.len() - 1
            }
        };
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width, height: HEIGHT, depth: 1 } };
        // SAFETY: the texture is WIDEST x 480 BGRA (4 bytes, the value's byte order), the layer
        // 480 rows of width * 4 bytes; no recorded command buffer reads it.
        unsafe {
            self.textures[self.current].0.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, std::ptr::NonNull::new(pixels.as_ptr() as *mut _).unwrap(), width * 4);
        }
    }

    /// The texture of the last upload.
    fn current(&self) -> Retained<ProtocolObject<dyn MTLTexture>> {
        self.textures[self.current].0.clone()
    }

    /// `commands` draws the current texture: it is not written again before they are done.
    fn used_by(&mut self, commands: &Retained<ProtocolObject<dyn MTLCommandBuffer>>) {
        self.textures[self.current].1 = Some(commands.clone());
    }
}

/// Where a video picture `width` wide covering `frame_rows` frame rows (`VideoPicture::frame_rows`;
/// 640 × 360, 16:9, for the line-doubled cinematics) goes in a target of `target_width` ×
/// `target_height` pixels: the largest rectangle of that shape that fits, centred, in whole
/// pixels (x, y, w, h).
pub fn fit_video(width: usize, frame_rows: usize, target_width: u32, target_height: u32) -> (u32, u32, u32, u32) {
    let (vw, vh) = (width.max(1) as f64, frame_rows.max(1) as f64);
    let scale = (target_width as f64 / vw).min(target_height as f64 / vh);
    let w = ((vw * scale).round() as u32).clamp(1, target_width.max(1));
    let h = ((vh * scale).round() as u32).clamp(1, target_height.max(1));
    ((target_width - w) / 2, (target_height - h) / 2, w, h)
}

/// Frame rows below a video picture that the window keeps on screen, lifting them over the
/// video's bottom if the screen has no room for them (the opening's caption: rows 420-440,
/// the 20 under the video; VideoBands.py).
const VIDEO_ROWS_BELOW: f32 = 20.0;

impl Gpu {
    pub fn new() -> Result<Gpu, String> {
        let shared = metal()?;
        let (device, queue) = (shared.device.clone(), shared.window_queue.clone());
        let library = device
            .newLibraryWithSource_options_error(&NSString::from_str(SHADER), None)
            .map_err(|e| format!("the shader doesn't compile: {e}"))?;
        let vertex = library.newFunctionWithName(&NSString::from_str("vertex_main")).ok_or("no vertex_main")?;
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_main")).ok_or("no fragment_main")?;
        let descriptor = MTLRenderPipelineDescriptor::new();
        descriptor.setVertexFunction(Some(&vertex));
        descriptor.setFragmentFunction(Some(&fragment));
        // SAFETY: index 0 always exists.
        unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        let pipeline = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_smooth")).ok_or("no fragment_smooth")?;
        descriptor.setFragmentFunction(Some(&fragment));
        let smooth = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_upscale")).ok_or("no fragment_upscale")?;
        descriptor.setFragmentFunction(Some(&fragment));
        let upscale_filter = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_layer")).ok_or("no fragment_layer")?;
        descriptor.setFragmentFunction(Some(&fragment));
        let layer = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_video")).ok_or("no fragment_video")?;
        descriptor.setFragmentFunction(Some(&fragment));
        let video = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_video_frame")).ok_or("no fragment_video_frame")?;
        descriptor.setFragmentFunction(Some(&fragment));
        let video_frame = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_overlay")).ok_or("no fragment_overlay")?;
        descriptor.setFragmentFunction(Some(&fragment));
        // SAFETY: index 0 always exists; plain blend setters (the text box over the frame).
        unsafe {
            let a = descriptor.colorAttachments().objectAtIndexedSubscript(0);
            a.setBlendingEnabled(true);
            a.setSourceRGBBlendFactor(MTLBlendFactor::SourceAlpha);
            a.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            a.setSourceAlphaBlendFactor(MTLBlendFactor::One);
            a.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        }
        let overlay = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let texture = Self::texture(&device, MTLPixelFormat::B5G6R5Unorm, MTLTextureUsage::ShaderRead)?;
        let layer_textures = std::cell::RefCell::new(LayerTextures::new(&device)?);
        let interface_textures = std::cell::RefCell::new(LayerTextures::new(&device)?);
        Ok(Gpu { device, queue, pipeline, smooth, upscale_filter, texture, layer, layer_textures, interface_textures, video, video_frame, upscale: Default::default(), overlay, overlay_texture: Default::default() })
    }

    /// A WIDEST × 480 texture in memory the CPU can also read and write (Apple GPUs share it).
    fn texture(
        device: &ProtocolObject<dyn MTLDevice>,
        format: MTLPixelFormat,
        usage: MTLTextureUsage,
    ) -> Result<Retained<ProtocolObject<dyn MTLTexture>>, String> {
        // SAFETY: plain descriptor setters.
        unsafe {
            let t = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, crate::widescreen::WIDEST as usize, HEIGHT, false);
            t.setUsage(usage);
            t.setStorageMode(MTLStorageMode::Shared);
            device.newTextureWithDescriptor(&t).ok_or_else(|| "no texture".to_string())
        }
    }

    /// Puts a frame (640×480 RGB 565) into the texture.
    #[cfg(test)]
    pub fn upload(&self, frame: &[u16]) {
        self.upload_sized(frame, WIDTH);
    }

    /// Puts a frame `width` × 480 (RGB 565) into the texture's first columns.
    pub fn upload_sized(&self, frame: &[u16], width: usize) {
        assert!(width <= crate::widescreen::WIDEST as usize && frame.len() == width * HEIGHT);
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width, height: HEIGHT, depth: 1 } };
        // SAFETY: the texture is WIDEST x 480 RGB 565, the frame 480 rows of width * 2 bytes.
        unsafe {
            self.texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(
                region,
                0,
                std::ptr::NonNull::new(frame.as_ptr() as *mut _).unwrap(),
                width * 2,
            );
        }
    }

    /// Puts a panel layer (`width` × 480, 0xAARRGGBB) into a layer texture's first columns.
    pub fn upload_layer(&self, pixels: &[u32], width: usize) {
        self.layer_textures.borrow_mut().upload(&self.device, pixels, width);
    }

    /// Puts an interface layer (`columns.of` × 480, 0xAARRGGBB) into an interface texture.
    pub fn upload_interface(&self, pixels: &[u32]) {
        self.interface_textures.borrow_mut().upload(&self.device, pixels, pixels.len() / HEIGHT);
    }

    /// Records drawing the texture into `target` (BGRA, any size; the picture where `fit` puts
    /// it, black around it) into a new command buffer, not yet committed. With `finished`: that
    /// texture (the Direct3D path's, frame n) instead, smoothly scaled, once the game's queue
    /// has signalled `ready` with n.
    /// `columns`: the frame's width in game pixels, of the texture's. `layer`: the panel layer
    /// (`upload_layer`, that wide) goes over it. `interface`: the interface layer
    /// (`upload_interface`) goes over the picture, under the panel layer.
    /// `video`: a video picture the frame shows line-doubled, drawn as the video layer instead
    /// (`draw_video`; not with `--original-video-lines`).
    fn draw(&self, target: &ProtocolObject<dyn MTLTexture>, finished: Option<(&ProtocolObject<dyn MTLTexture>, u64)>, columns: Columns, layer: Option<usize>, interface: bool, video: Option<&VideoPicture>) -> Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>> {
        if let (Some(video), None) = (video.filter(|_| !ORIGINAL_VIDEO_LINES.load(Ordering::Relaxed)), finished) {
            return self.draw_video(target, columns, video);
        }
        let (x, y, w, h) = fit_picture(columns.width as u32, target.width() as u32, target.height() as u32);
        // The whole number each game pixel is blown up by before the edges are smoothed, and the
        // share of the texture's width the frame uses (the shaders' `Params`).
        let prescale = ((w as f32 / columns.width as f32).min(h as f32 / HEIGHT as f32)).floor().max(1.0);
        let params = [prescale, columns.width as f32 / columns.of as f32];
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: index 0 always exists; the target is a live texture.
        unsafe {
            let color = pass.colorAttachments().objectAtIndexedSubscript(0);
            color.setTexture(Some(target));
            color.setLoadAction(MTLLoadAction::Clear);
            color.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 1.0 });
            color.setStoreAction(MTLStoreAction::Store);
        }
        let commands = self.queue.commandBuffer()?;
        if let (Some((_, frame)), Ok(metal)) = (finished, metal()) {
            commands.encodeWaitForEvent_value(ProtocolObject::from_ref(&*metal.ready), frame);
        }
        let finished = finished.map(|(t, _)| t);
        // A twin smaller than the rectangle (render scale): bicubic, with its own parameters
        // (`UpscaleParams`: the share of the width used, the filter's C).
        let upscaled = crate::render_scale::bicubic() && finished.is_some_and(|t| (t.height() as u32) < h);
        let params = if upscaled { [params[1], crate::render_scale::filter_c()] } else { params };
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass)?;
        encoder.setRenderPipelineState(match finished {
            Some(_) if upscaled => &self.upscale_filter,
            Some(_) => &self.smooth,
            None => &self.pipeline,
        });
        encoder.setViewport(MTLViewport { originX: x as f64, originY: y as f64, width: w as f64, height: h as f64, znear: 0.0, zfar: 1.0 });
        // SAFETY: texture index 0 is the shader's `picture`, buffer 0 its `Params` (8 bytes);
        // 3 vertices make the triangle.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(finished.unwrap_or(&self.texture)), 0);
            encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&params).cast(), 8, 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        if interface {
            // The game's interface pixels at the screen's resolution: sharp bilinear from the
            // whole number of screen pixels a game pixel covers, from the written pixels only.
            let params = [prescale, 1.0, columns.width as f32, 0.0];
            encoder.setRenderPipelineState(&self.layer);
            let mut textures = self.interface_textures.borrow_mut();
            textures.used_by(&commands);
            // SAFETY: as below, with the interface texture.
            unsafe {
                encoder.setFragmentTexture_atIndex(Some(&textures.current()), 0);
                encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&params).cast(), 16, 0);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            }
        }
        if let Some(width) = layer {
            // The panel's pixels on the screen: w / width each way, sharp bilinear from the
            // whole number below it; `used`: width / the frame's width.
            let params = [(w as f32 / width as f32).floor().max(1.0), width as f32 / columns.width as f32, width as f32, 0.0];
            encoder.setRenderPipelineState(&self.layer);
            let mut textures = self.layer_textures.borrow_mut();
            textures.used_by(&commands);
            // SAFETY: as above, with the layer's texture.
            unsafe {
                encoder.setFragmentTexture_atIndex(Some(&textures.current()), 0);
                encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&params).cast(), 16, 0);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            }
        }
        encoder.endEncoding();
        Some(commands)
    }

    /// The fps overlay (fps_overlay.rs) into `target`'s top right corner, in a render pass of
    /// its own after the frame's in `commands`; nothing while it is off. Its pixels are blown up
    /// by a whole number that grows with the drawable's height.
    fn draw_overlay(&self, commands: &ProtocolObject<dyn MTLCommandBuffer>, target: &ProtocolObject<dyn MTLTexture>) {
        if !crate::fps_overlay::enabled() {
            return;
        }
        let generation = self.overlay_texture.borrow().0;
        if let Some((generation, pixels, w, h)) = crate::fps_overlay::picture_since(generation) {
            self.set_overlay(generation, &pixels, w, h);
        }
        self.draw_overlay_picture(commands, target);
    }

    /// The overlay's texture made from its picture (`w` × `h`, 0xAARRGGBB; none if empty).
    fn set_overlay(&self, generation: u64, pixels: &[u32], w: usize, h: usize) {
        let texture = (w > 0).then(|| {
            // SAFETY: plain descriptor setters; the region matches the picture.
            unsafe {
                let t = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::BGRA8Unorm, w, h, false);
                t.setUsage(MTLTextureUsage::ShaderRead);
                t.setStorageMode(MTLStorageMode::Shared);
                let texture = self.device.newTextureWithDescriptor(&t)?;
                let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
                texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, std::ptr::NonNull::new(pixels.as_ptr() as *mut _).unwrap(), w * 4);
                Some((texture, w, h))
            }
        });
        *self.overlay_texture.borrow_mut() = (generation, texture.flatten());
    }

    /// Draws the overlay's texture (`set_overlay`), if any (`draw_overlay`).
    fn draw_overlay_picture(&self, commands: &ProtocolObject<dyn MTLCommandBuffer>, target: &ProtocolObject<dyn MTLTexture>) {
        let cached = self.overlay_texture.borrow();
        let Some((texture, w, h)) = cached.1.as_ref() else { return };
        let (tw, th) = (target.width(), target.height());
        let scale = (th / 400).max(1);
        let margin = 4 * scale;
        let (vw, vh) = (w * scale, h * scale);
        if vw + margin > tw || vh + margin > th {
            return;
        }
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: index 0 always exists; the target is a live texture, its frame already drawn.
        unsafe {
            let color = pass.colorAttachments().objectAtIndexedSubscript(0);
            color.setTexture(Some(target));
            color.setLoadAction(MTLLoadAction::Load);
            color.setStoreAction(MTLStoreAction::Store);
        }
        let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
        encoder.setRenderPipelineState(&self.overlay);
        encoder.setViewport(MTLViewport { originX: (tw - vw - margin) as f64, originY: margin as f64, width: vw as f64, height: vh as f64, znear: 0.0, zfar: 1.0 });
        let params = [*w as f32, *h as f32];
        // SAFETY: texture 0 is the shader's `text`, buffer 0 its `OverlayParams` (8 bytes).
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(texture), 0);
            encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&params).cast(), 8, 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.endEncoding();
    }

    /// The video layer (`VideoPicture`): the picture, as large as fits at its shape (`fit_video`),
    /// upscaled by MetalFX to that rectangle (bilinear if MetalFX can't), and the frame (already
    /// in the texture) around it at the same scale (`fragment_video_frame`).
    fn draw_video(&self, target: &ProtocolObject<dyn MTLTexture>, columns: Columns, video: &VideoPicture) -> Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>> {
        let (tw, th) = (target.width() as u32, target.height() as u32);
        let (x, y, w, h) = fit_video(video.width, video.frame_rows(), tw, th);
        let commands = self.queue.commandBuffer()?;
        // The picture (BGRA 8, MetalFX's input format) in a new texture each time (the GPU may
        // still be reading the last one), opaque.
        let bgra: Vec<u32> = video.pixels.iter().map(|&p| p | 0xff00_0000).collect();
        let mut upscale = self.upscale.borrow_mut();
        let size = (w, h);
        let input_size = (video.full_width as u32, video.full_height as u32);
        if video_filter() == VideoFilter::Bilinear {
            upscale.scaler = None;
            upscale.output = None;
        } else if !upscale.failed && upscale.scaler.as_ref().is_none_or(|u| u.size != size || u.input != input_size) {
            upscale.output = None;
            match crate::direct3d::Upscaler::new(&self.device, input_size, size) {
                Ok(u) => upscale.scaler = Some(u),
                Err(e) => {
                    eprintln!("gorky17: warning: {e}; videos drawn bilinear");
                    upscale.failed = true;
                    upscale.scaler = None;
                }
            }
        }
        let input_usage = upscale.scaler.as_ref().map_or(MTLTextureUsage::ShaderRead, |u| u.input_usage | MTLTextureUsage::ShaderRead);
        let input = new_texture(&self.device, MTLPixelFormat::BGRA8Unorm, video.full_width, video.full_height, input_usage, MTLStorageMode::Shared)?;
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: video.full_width, height: video.full_height, depth: 1 } };
        // SAFETY: the texture is full_width x full_height BGRA 8 (the value's byte order), `bgra` that many values.
        unsafe {
            input.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, std::ptr::NonNull::new(bgra.as_ptr() as *mut _).unwrap(), video.full_width * 4);
        }
        let mut shown = input.clone();
        let upscale = &mut *upscale;
        if let Some(u) = upscale.scaler.as_ref() {
            if upscale.output.is_none() {
                upscale.output = new_texture(&self.device, MTLPixelFormat::BGRA8Unorm, w as usize, h as usize, u.output_usage | MTLTextureUsage::ShaderRead, MTLStorageMode::Private);
            }
            if let Some(output) = upscale.output.as_ref() {
                u.encode_into(&commands, &input, output);
                shown = output.clone();
            }
        }
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: index 0 always exists; the target is a live texture.
        unsafe {
            let color = pass.colorAttachments().objectAtIndexedSubscript(0);
            color.setTexture(Some(target));
            color.setLoadAction(MTLLoadAction::Clear);
            color.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 1.0 });
            color.setStoreAction(MTLStoreAction::Store);
        }
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass)?;
        encoder.setRenderPipelineState(&self.video);
        encoder.setViewport(MTLViewport { originX: x as f64, originY: y as f64, width: w as f64, height: h as f64, znear: 0.0, zfar: 1.0 });
        // The grain (`fragment_video`): in cells of half a video pixel, a pattern per picture
        // (seeded from a few of its pixels, so redrawing the same picture keeps its grain).
        let scale = w as f32 / video.width as f32;
        let seed = video.pixels.iter().step_by(997).fold(0u32, |a, &v| a.wrapping_mul(31).wrapping_add(v)) & 0xffff;
        let grain: [f32; 4] = [VIDEO_GRAIN.load(Ordering::Relaxed) as f32, seed as f32, (scale / 2.0).max(1.0), 0.0];
        // SAFETY: texture index 0 is the shader's `picture`, buffer 0 its `VideoParams` (16
        // bytes); 3 vertices make the triangle.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&shown), 0);
            encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&grain).cast(), 16, 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        // The frame around it, over the whole target.
        let bottom = (y + h) as f32;
        let lift = (bottom + VIDEO_ROWS_BELOW * scale - th as f32).max(0.0);
        let params: [f32; 12] = [
            x as f32,
            y as f32,
            scale,
            video.left as f32,
            video.top as f32,
            video.width as f32,
            video.frame_rows() as f32,
            columns.width as f32 / columns.of as f32,
            lift,
            bottom,
            scale.floor().max(1.0),
            0.0,
        ];
        encoder.setRenderPipelineState(&self.video_frame);
        encoder.setViewport(MTLViewport { originX: 0.0, originY: 0.0, width: tw as f64, height: th as f64, znear: 0.0, zfar: 1.0 });
        // SAFETY: as above, with the frame's texture and the shader's `VideoFrameParams` (48 bytes).
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&self.texture), 0);
            encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&params).cast(), 48, 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.endEncoding();
        Some(commands)
    }

    /// Draws the texture into an off-screen 640×480 BGRA picture and reads it back: what the
    /// window would show, 4 bytes (B, G, R, A) per pixel. For tests.
    #[cfg(test)]
    pub fn render_offscreen(&self) -> Result<Vec<u8>, String> {
        self.render_offscreen_sized(WIDTH, HEIGHT)
    }

    /// The same into a `width` × `height` picture (a resized window).
    #[cfg(test)]
    pub fn render_offscreen_sized(&self, width: usize, height: usize) -> Result<Vec<u8>, String> {
        self.render_offscreen_with(width, height, WIDTH, None)
    }

    /// The frame (already uploaded, `frame_width` wide) with a video layer, drawn into a
    /// `width` × `height` picture and read back (BGRA): `save_video_window`, tests.
    pub fn render_video_offscreen(&self, width: usize, height: usize, frame_width: usize, video: &VideoPicture) -> Result<Vec<u8>, String> {
        self.render_offscreen_full(width, height, frame_width, None, Some(video))
    }

    /// The same for a frame `frame_width` wide, with the panel layer or not.
    #[cfg(test)]
    pub fn render_offscreen_with(&self, width: usize, height: usize, frame_width: usize, layer: Option<usize>) -> Result<Vec<u8>, String> {
        self.render_offscreen_full(width, height, frame_width, layer, None)
    }

    fn render_offscreen_full(&self, width: usize, height: usize, frame_width: usize, layer: Option<usize>, video: Option<&VideoPicture>) -> Result<Vec<u8>, String> {
        self.render_offscreen_overlay(width, height, frame_width, layer, video, None, None, false)
    }

    /// The same, with the fps overlay's picture (`set_overlay`) over it if `overlay`; `twin`: a
    /// Direct3D twin (its texture and the game pixels it covers across) shown as the window
    /// would, and `interface` the frame's interface layer over it (`save_shown`).
    #[allow(clippy::too_many_arguments)]
    fn render_offscreen_overlay(&self, width: usize, height: usize, frame_width: usize, layer: Option<usize>, video: Option<&VideoPicture>, twin: Option<(&ProtocolObject<dyn MTLTexture>, usize)>, interface: Option<&[u32]>, overlay: bool) -> Result<Vec<u8>, String> {
        // SAFETY: plain descriptor setters.
        let target = unsafe {
            let t = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::BGRA8Unorm, width, height, false);
            t.setUsage(MTLTextureUsage::RenderTarget);
            t.setStorageMode(MTLStorageMode::Shared);
            self.device.newTextureWithDescriptor(&t).ok_or("no texture")?
        };
        let columns = Columns { width: frame_width, of: twin.map_or(crate::widescreen::WIDEST as usize, |(_, of)| of) };
        if let Some(pixels) = interface {
            self.upload_interface(pixels);
        }
        let commands = self.draw(&target, twin.map(|(t, _)| (t, 0)), columns, layer, interface.is_some(), video).ok_or("cannot record the drawing")?;
        if overlay {
            self.draw_overlay_picture(&commands, &target);
        }
        commands.commit();
        let mut pixels = vec![0u8; width * height * 4];
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width, height, depth: 1 } };
        // SAFETY: waits for the GPU, then copies the BGRA picture (rows of width * 4 bytes).
        unsafe {
            commands.waitUntilCompleted();
            target.getBytes_bytesPerRow_fromRegion_mipmapLevel(
                std::ptr::NonNull::new(pixels.as_mut_ptr() as *mut _).unwrap(),
                width * 4,
                region,
                0,
            );
        }
        Ok(pixels)
    }
}

/// A `width` × `height` texture, or None.
fn new_texture(device: &ProtocolObject<dyn MTLDevice>, format: MTLPixelFormat, width: usize, height: usize, usage: MTLTextureUsage, storage: MTLStorageMode) -> Option<Retained<ProtocolObject<dyn MTLTexture>>> {
    // SAFETY: plain descriptor setters.
    unsafe {
        let t = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, width, height, false);
        t.setUsage(usage);
        t.setStorageMode(storage);
        device.newTextureWithDescriptor(&t)
    }
}

/// Metal in one window: the layer (main thread: made and sized here), the display link, and the
/// presenter thread that draws the frames into the layer (the module's comment).
pub struct Display {
    layer: Retained<CAMetalLayer>,
    /// The display link that paces the game's `Flip` (vsync.rs), started when the window is
    /// first shown (`start_refreshes`); None before, and where there is none.
    refreshes: Option<crate::vsync::Link>,
    presenter: Option<std::thread::JoinHandle<()>>,
}

/// The presenter thread's side: the GPU side, the layer it takes drawables from, and the fps
/// overlay's window command buffers not yet counted (`count_gpu`).
struct Presenter {
    gpu: Gpu,
    layer: Retained<CAMetalLayer>,
    timing: Vec<Retained<ProtocolObject<dyn MTLCommandBuffer>>>,
}

impl Display {
    /// Sets up Metal in `window`: a CAMetalLayer as the view's layer, and the presenter thread.
    /// None (with a message) if anything is missing.
    pub fn new(window: &Window) -> Option<Display> {
        let fail = |what: &str| {
            eprintln!("gorky17: Metal: {what}; frames won't be shown");
            None
        };
        let device = match metal() {
            Ok(m) => m.device.clone(),
            Err(e) => return fail(&e),
        };
        let Ok(handle) = window.window_handle() else { return fail("no window handle") };
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else { return fail("not an AppKit window") };
        let view = appkit.ns_view.as_ptr() as *mut objc2::runtime::AnyObject;
        let layer = unsafe { CAMetalLayer::new() };
        // SAFETY: the view is the window's live NSView, on the main thread; setLayer/setWantsLayer
        // make it a layer-hosting view with our Metal layer.
        unsafe {
            layer.setDevice(Some(&device));
            layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            layer.setFramebufferOnly(true);
            let _: () = msg_send![view, setLayer: &*layer];
            let _: () = msg_send![view, setWantsLayer: true];
        }
        // The presenter makes its GPU side itself (Gpu's objects stay on its thread) and says
        // whether that worked.
        let (wake, woken) = std::sync::mpsc::channel::<()>();
        let (started, start) = std::sync::mpsc::channel::<Result<(), String>>();
        let sendable = SendLayer(layer.clone());
        let thread = std::thread::Builder::new().name("present".into()).spawn(move || {
            let sendable = sendable;
            let gpu = match Gpu::new() {
                Ok(g) => g,
                Err(e) => {
                    started.send(Err(e)).ok();
                    return;
                }
            };
            started.send(Ok(())).ok();
            let mut presenter = Presenter { gpu, layer: sendable.0, timing: Vec::new() };
            // Until the window goes (`Display`'s drop ends the channel).
            while woken.recv().is_ok() {
                let began = std::time::Instant::now();
                let changed = presenter.present();
                crate::pacing::present(began.elapsed());
                if changed {
                    // A frame of another width (widescreen.rs: the location in full screen) sits
                    // elsewhere in the window, at another scale: the cursor follows.
                    crate::window::request(crate::window::Request::FrameWidthChanged);
                }
            }
        });
        let Ok(thread) = thread else { return fail("no presenter thread") };
        match start.recv() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return fail(&e),
            Err(_) => return fail("the presenter thread ended"),
        }
        *PRESENTER.lock().unwrap() = Some(wake);
        let display = Display { layer, refreshes: None, presenter: Some(thread) };
        display.resize(window);
        Some(display)
    }

    /// Starts the display link that paces `Flip` (vsync.rs), once the window is on screen (a
    /// hidden window's view gets no refreshes). Once only.
    pub fn start_refreshes(&mut self, window: &Window) {
        if self.refreshes.is_some() {
            return;
        }
        let Ok(handle) = window.window_handle() else { return };
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else { return };
        self.refreshes = crate::vsync::Link::start(appkit.ns_view.as_ptr() as *mut objc2::runtime::AnyObject);
    }

    /// Matches the drawable to the window's size in pixels (Retina: twice the points).
    pub fn resize(&self, window: &Window) {
        let size = window.inner_size();
        let (_, _, w, h) = fit(size.width, size.height);
        PICTURE_WIDTH.store(w, Ordering::Relaxed);
        PICTURE_HEIGHT.store(h, Ordering::Relaxed);
        DRAWABLE.store(((size.width as u64) << 32 | size.height as u64) as _, Ordering::Relaxed);
        // SAFETY: plain layer setters on the main thread (the presenter takes drawables of the
        // size set last).
        unsafe {
            self.layer.setContentsScale(window.scale_factor());
            self.layer.setDrawableSize(CGSize::new(size.width as f64, size.height as f64));
        }
    }
}

impl Drop for Display {
    /// The window goes: the presenter ends after the frame it may be drawing.
    fn drop(&mut self) {
        PRESENTER.lock().unwrap().take();
        if let Some(t) = self.presenter.take() {
            t.join().ok();
        }
    }
}

impl Presenter {
    /// Shows the newest frame, if one is waiting (when woken, `wake_presenter`). Returns
    /// whether the frame's width differs from the last one's (the cursor's scale and the mouse's
    /// mapping change with it: window.rs).
    fn present(&mut self) -> bool {
        PENDING.store(false, Ordering::Release);
        let Some(frame) = FRAME.lock().unwrap().take() else { return false };
        let (finished, columns, layer, interface, video) = match frame {
            Frame::Picture(picture, width, layer, video) => {
                self.gpu.upload_sized(&picture, width);
                (None, Columns { width, of: crate::widescreen::WIDEST as usize }, layer, None, video)
            }
            Frame::Texture(t, n, columns, layer, interface) => (Some((t.0, n)), columns, layer, interface, None),
        };
        let interface = interface.map(|pixels| self.gpu.upload_interface(&pixels)).is_some();
        let layer = layer.filter(|l| l.frame_width == columns.width).map(|l| {
            self.gpu.upload_layer(&l.pixels, l.width);
            l.width
        });
        let changed = SHOWN_WIDTH.swap(columns.width as u32, Ordering::Relaxed) != columns.width as u32;
        if changed {
            // The picture's rectangle in the window changes shape (the Direct3D path sizes its
            // drawing from it).
            let d = DRAWABLE.load(Ordering::Relaxed);
            let (_, _, w, h) = fit((d >> 32) as u32, d as u32);
            PICTURE_WIDTH.store(w, Ordering::Relaxed);
            PICTURE_HEIGHT.store(h, Ordering::Relaxed);
        }
        let number = finished.as_ref().map(|(_, n)| *n);
        // SAFETY: nextDrawable may return None (window hidden or busy): skip the frame then.
        let commands = unsafe { self.layer.nextDrawable() }.and_then(|drawable| {
            // SAFETY: the drawable's texture is valid for this frame.
            let target = unsafe { drawable.texture() };
            let commands = self.gpu.draw(&target, finished.as_ref().map(|(t, n)| (&**t, *n)), columns, layer, interface, video.as_ref())?;
            self.gpu.draw_overlay(&commands, &target);
            commands.presentDrawable(ProtocolObject::from_ref(&*drawable));
            Some(commands)
        });
        // The game may reuse this frame's texture (and every earlier one's) once the window's
        // queue gets here, drawn or skipped.
        let presented = commands.is_some();
        let commands = match (commands, number) {
            (Some(c), _) => Some(c),
            (None, Some(_)) => self.gpu.queue.commandBuffer(),
            (None, None) => None,
        };
        if let Some(commands) = commands {
            if let (Some(n), Ok(metal)) = (number, metal()) {
                commands.encodeSignalEvent_value(ProtocolObject::from_ref(&*metal.done), n);
            }
            commands.commit();
            if presented && crate::fps_overlay::enabled() {
                self.timing.push(commands);
            }
        }
        self.count_gpu();
        changed
    }

    /// The fps overlay: the GPU time of the window's command buffers finished so far
    /// (fps_overlay.rs, `window_gpu`).
    fn count_gpu(&mut self) {
        let timing = &mut self.timing;
        if !crate::fps_overlay::enabled() {
            timing.clear();
            return;
        }
        let mut spans = Vec::new();
        timing.retain(|c| {
            if c.status() != MTLCommandBufferStatus::Completed {
                return c.status() != MTLCommandBufferStatus::Error;
            }
            // SAFETY: GPU times of a completed command buffer (seconds).
            spans.push(unsafe { (c.GPUStartTime(), c.GPUEndTime()) });
            false
        });
        crate::fps_overlay::window_gpu(&spans);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test picture through the real shader and texture, read back: right colors (RGB 565
    /// widened to 8 bits), right way up, right way round.
    #[test]
    fn metal_draws_the_test_picture() {
        let gpu = Gpu::new().expect("Metal");
        gpu.upload(&test_picture());
        let p = gpu.render_offscreen().expect("render");
        let rgb = |x: usize, y: usize| {
            let i = (y * WIDTH + x) * 4;
            (p[i + 2], p[i + 1], p[i]) // stored as B, G, R, A
        };
        assert_eq!(rgb(4, 4), (255, 0, 0), "red square at the top left");
        assert_eq!(rgb(40, 100), (255, 255, 255), "first bar white");
        assert_eq!(rgb(120, 100), (255, 255, 0), "second bar yellow");
        assert_eq!(rgb(200, 100), (0, 255, 255), "third bar cyan");
        assert_eq!(rgb(440, 100), (255, 0, 0), "sixth bar red");
        assert_eq!(rgb(520, 100), (0, 0, 255), "seventh bar blue");
        assert_eq!(rgb(600, 100), (0, 0, 0), "last bar black");
        assert_eq!(rgb(2, 470), (0, 0, 0), "gray ramp starts black at the bottom left");
        assert_eq!(rgb(637, 470), (255, 255, 255), "and ends white at the bottom right");
    }

    /// Where the picture goes: whole window at 4:3, bars on the sides of a wide window, above
    /// and below in a tall one.
    #[test]
    fn picture_fits_at_four_to_three() {
        assert_eq!(fit(640, 480), (0, 0, 640, 480));
        assert_eq!(fit(1280, 960), (0, 0, 1280, 960));
        assert_eq!(fit(2880, 1800), (240, 0, 2400, 1800)); // a 16:10 Retina display, full screen
        assert_eq!(fit(3456, 2234), (238, 0, 2979, 2234)); // a 16" MacBook Pro
        assert_eq!(fit(800, 1000), (0, 200, 800, 600));
    }

    /// A window a pixel or two off 4:3 (1029×771 points at 2x: the Mac's aspect lock works in
    /// whole points) is filled to the edge, no black line; a real letterbox stays.
    #[test]
    fn picture_fills_a_window_a_pixel_off_four_to_three() {
        assert_eq!(fit(2058, 1542), (0, 0, 2058, 1542)); // was 2056 wide, a line at each side
        assert_eq!(fit(1280, 961), (0, 0, 1280, 961));
        assert_eq!(fit(1282, 960), (0, 0, 1282, 960)); // 2 px gap: closed
        assert_eq!(fit(1283, 960), (1, 0, 1280, 960)); // 3 px gap: bars
        assert_eq!(fit(1290, 960), (5, 0, 1280, 960));
    }

    /// The test picture in a wide window, twice the size: black bars on both sides, every game
    /// pixel an exact 2x2 block (scale 2), the colours unchanged.
    #[test]
    fn the_panel_layer_is_scaled_once_and_sharp() {
        // A wide frame (854, all green) on a 2560 x 1440 screen (3 screen pixels per frame
        // pixel), the panel's pixels 0 and 1 of its last row drawn (red, blue): the window
        // scales the panel straight to the screen, 2560 / 640 = 4 screen pixels per panel pixel,
        // flat blocks; the undrawn rest shows the frame.
        let gpu = Gpu::new().expect("Metal");
        gpu.upload_sized(&vec![0x07e0u16; 854 * HEIGHT], 854);
        let mut panel = vec![0u32; WIDTH * HEIGHT];
        panel[479 * WIDTH] = 0xffff_0000;
        panel[479 * WIDTH + 1] = 0xff00_00ff;
        gpu.upload_layer(&panel, WIDTH);
        let (w, h) = (2560usize, 1440usize);
        let p = gpu.render_offscreen_with(w, h, 854, Some(WIDTH)).expect("render");
        let rgb = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            (p[i + 2], p[i + 1], p[i])
        };
        for (x, y) in [(0, 1439), (3, 1439), (0, 1436), (3, 1436)] {
            assert_eq!(rgb(x, y), (255, 0, 0), "panel pixel 0 is a 4 x 4 block at {x},{y}");
        }
        assert_eq!(rgb(4, 1439), (0, 0, 255), "panel pixel 1 starts right after, no blending");
        assert_eq!(rgb(7, 1436), (0, 0, 255));
        assert_eq!(rgb(8, 1439), (0, 255, 0), "undrawn: the frame shows");
        assert_eq!(rgb(0, 1435), (0, 255, 0), "above the panel's last row: the frame");
        // Without the layer the frame alone.
        let p = gpu.render_offscreen_with(w, h, 854, None).expect("render");
        assert_eq!((p[1439 * w * 4 + 2], p[1439 * w * 4 + 1]), (0, 255));
    }

    /// The fps overlay's box in the top right corner of a 1280 × 960 window, each of its
    /// pixels a 2 × 2 block (960 / 400), 8 pixels from the edges; its text opaque, its
    /// background a darkened frame; the rest of the frame untouched.
    #[test]
    fn the_fps_overlay_sits_in_the_top_right_corner() {
        let gpu = Gpu::new().expect("Metal");
        gpu.upload(&vec![0xffffu16; WIDTH * HEIGHT]);
        let (pixels, ow, oh) = crate::fps_overlay::rasterize(&["FPS 60".to_string()]);
        gpu.set_overlay(1, &pixels, ow, oh);
        let (w, h) = (1280usize, 960usize);
        let p = gpu.render_offscreen_overlay(w, h, WIDTH, None, None, None, None, true).expect("render");
        let rgb = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            (p[i + 2], p[i + 1], p[i])
        };
        let (left, top) = (w - 8 - 2 * ow, 8);
        assert_eq!(rgb(w - 1, 0), (255, 255, 255), "outside the box: the frame");
        assert_eq!(rgb(left - 1, top), (255, 255, 255));
        let dark = rgb(left, top);
        assert!(dark.0 < 100 && dark.0 == dark.1 && dark.1 == dark.2, "the box darkens the frame: {dark:?}");
        // The F's top left pixel (3, 3), the first line's colour, as a 2 x 2 block.
        for (x, y) in [(6, 6), (7, 7)] {
            assert_eq!(rgb(left + x, top + y), (0xff, 0xe0, 0x70), "at {x},{y}");
        }
        assert_eq!(rgb(left + 2 * ow - 1, top + 2 * oh - 1), dark, "the box's last pixel");
        assert_eq!(rgb(left + 2 * ow, top + 2 * oh), (255, 255, 255));
    }

    /// The cinematics (640 × 180, line-doubled: 16:9) fill the width of a 16:10 screen and of
    /// a 4:3 window, with bars above and below; a narrow tall window keeps the shape.
    #[test]
    fn video_fits_at_sixteen_to_nine() {
        assert_eq!(fit_video(640, 360, 3024, 1898), (0, 98, 3024, 1701)); // below a camera notch
        assert_eq!(fit_video(640, 360, 2880, 1800), (0, 90, 2880, 1620)); // 16:10
        assert_eq!(fit_video(640, 360, 1280, 960), (0, 120, 1280, 720)); // a 4:3 window: as the game
        assert_eq!(fit_video(640, 360, 1920, 1080), (0, 0, 1920, 1080)); // 16:9: no bars
        assert_eq!(fit_video(640, 360, 3000, 1000), (611, 0, 1778, 1000)); // wider: bars beside
    }

    /// A grey picture with noise (a fixed pseudo-random sequence, ±`amp` levels) and, from
    /// column `edge` on, `step` levels brighter: for the video denoise tests.
    fn noisy_picture(width: usize, height: usize, seed: u32, amp: i32, edge: usize, step: i32) -> Vec<u32> {
        let mut r = seed.wrapping_mul(2654435761).wrapping_add(1);
        (0..width * height)
            .map(|i| {
                r ^= r << 13;
                r ^= r >> 17;
                r ^= r << 5;
                let v = (60 + if i % width >= edge { step } else { 0 } + (r % (2 * amp as u32 + 1)) as i32 - amp) as u32;
                0xff00_0000 | v << 16 | v << 8 | v
            })
            .collect()
    }

    /// Mean and standard deviation of the green channel over columns `x0..x1`.
    fn columns_stats(p: &[u32], width: usize, x0: usize, x1: usize) -> (f32, f32) {
        let v: Vec<f32> = p.iter().enumerate().filter(|(i, _)| (x0..x1).contains(&(i % width))).map(|(_, &c)| ((c >> 8) & 0xff) as f32).collect();
        let m = v.iter().sum::<f32>() / v.len() as f32;
        (m, (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt())
    }

    /// Non-local means removes most of the noise from flat areas and keeps an edge sharp: the
    /// columns next to it stay at their own levels.
    #[test]
    fn nlmeans_removes_noise_and_keeps_edges() {
        let (w, h) = (64, 32);
        let mut p = noisy_picture(w, h, 1, 6, 32, 40);
        let before = columns_stats(&p, w, 4, 28).1;
        let noise = noise_level(&p, w, h);
        nlmeans(&mut p, w, h, noise, 0.7);
        let (left, after) = columns_stats(&p, w, 4, 28);
        assert!(after < 0.5 * before, "noise {before} -> {after}");
        let (near_left, _) = columns_stats(&p, w, 31, 32);
        let (near_right, _) = columns_stats(&p, w, 32, 33);
        assert!((near_left - left).abs() < 3.0 && near_right - near_left > 34.0, "edge {near_left} | {near_right}");
    }

    /// Deblocking turns a small step at a block edge into a ramp and leaves a real edge (and
    /// steps away from the block grid) alone.
    #[test]
    fn deblock_smooths_block_edges_and_keeps_real_ones() {
        let (w, h) = (32, 16);
        let grey = |v: u32| 0xff00_0000 | v << 16 | v << 8 | v;
        // Columns 0-7: 40, 8-15: 44 (a block step), 16-23: 44, 24-31: 120 (a real edge).
        let mut p: Vec<u32> = (0..w * h).map(|i| grey(match i % w { 0..=7 => 40, 8..=23 => 44, _ => 120 })).collect();
        super::deblock(&mut p, w, h, 8);
        let row: Vec<u32> = p[3 * w..4 * w].iter().map(|v| v & 0xff).collect();
        assert_eq!(&row[4..12], &[40, 41, 41, 42, 42, 43, 43, 44], "the block step becomes a ramp: {row:?}");
        assert_eq!(&row[20..28], &[44, 44, 44, 44, 120, 120, 120, 120], "the real edge stays");
        let mut q: Vec<u32> = (0..w * h).map(|i| grey(if i % w < 5 { 40 } else { 50 })).collect();
        let before = q.clone();
        super::deblock(&mut q, w, h, 8);
        assert_eq!(q, before, "a step off the grid stays");
    }

    /// The look-ahead denoise averages noise that changes from picture to picture where nothing
    /// moved, and leaves a pixel alone where its neighbours show something else there (no ghost of
    /// an edge that moved).
    #[test]
    fn lookahead_averages_still_pixels_and_not_moving_ones() {
        let (w, h) = (64, 32);
        let pictures: Vec<Vec<u32>> = (0..7).map(|k| noisy_picture(w, h, k + 10, 4, if k == 3 { 32 } else { 40 }, 50)).collect();
        let refs: Vec<&[u32]> = pictures.iter().map(|p| p.as_slice()).collect();
        let mut out = vec![0; w * h];
        denoise_window(&refs, 3, &mut out, w, h);
        let before = columns_stats(&pictures[3], w, 4, 28).1;
        let after = columns_stats(&out, w, 4, 28).1;
        assert!(after < 0.6 * before, "noise {before} -> {after}");
        // Columns 32..40 are bright only in the centre picture: they stay bright.
        let (bright, _) = columns_stats(&out, w, 33, 39);
        assert!(bright > 105.0, "the moved edge was averaged away: {bright}");
    }

    /// A frame with a video's rows on every other line where `play_video` puts them is found
    /// (centred, gaps black); one with a gap row drawn, or the rows elsewhere, is not.
    #[test]
    fn line_doubled_video_is_found() {
        let (vw, vh) = (640usize, 180usize);
        let video: Vec<u16> = (0..vw * vh).map(|i| (i % 997) as u16 + 1).collect();
        let full: Vec<u32> = (0..vw * 2 * vh).map(|i| i as u32).collect();
        let source: Vec<u32> = (0..vw * vh).map(|i| 7 * i as u32).collect();
        let draw = |width: usize, left: usize, top: usize| {
            let mut frame = vec![0u16; width * HEIGHT];
            for r in 0..vh {
                frame[(top + 2 * r) * width + left..][..vw].copy_from_slice(&video[r * vw..][..vw]);
            }
            frame
        };
        let found = find_video_picture(&draw(640, 0, 60), 640, &video, (&full, vw, 2 * vh), &source, vw, vh).expect("found");
        assert_eq!((found.left, found.top, found.width, found.height, found.full_width, found.full_height), (0, 60, 640, 180, 640, 360));
        assert_eq!(found.pixels, full, "the full-precision picture goes with it");
        let wide = find_video_picture(&draw(854, 107, 60), 854, &video, (&full, vw, 2 * vh), &source, vw, vh).expect("centred in a wide frame");
        assert_eq!(wide.left, 107);
        let mut gap = draw(640, 0, 60);
        gap[61 * 640 + 5] = 0xffff;
        assert!(find_video_picture(&gap, 640, &video, (&full, vw, 2 * vh), &source, vw, vh).is_none(), "a gap row drawn: not line-doubled");
        assert!(find_video_picture(&draw(640, 0, 62), 640, &video, (&full, vw, 2 * vh), &source, vw, vh).is_none(), "elsewhere: not the game's place");
        assert_eq!(found.rows, 2);
    }

    /// A start-up video drawn 1:1, centred in the 4:3 screen (logo.asf, 480 × 256: column 80 of
    /// 640, 187 of 854, row 112) is found too, covering its own height in frame rows, with the
    /// decoder's picture before the doubling.
    #[test]
    fn video_drawn_one_to_one_is_found() {
        let (vw, vh) = (480usize, 256usize);
        let video: Vec<u16> = (0..vw * vh).map(|i| (i % 991) as u16 + 1).collect();
        let full: Vec<u32> = (0..vw * 2 * vh).map(|i| i as u32).collect();
        let source: Vec<u32> = (0..vw * vh).map(|i| 7 * i as u32).collect();
        let draw = |width: usize, left: usize, top: usize| {
            let mut frame = vec![0u16; width * HEIGHT];
            for r in 0..vh {
                frame[(top + r) * width + left..][..vw].copy_from_slice(&video[r * vw..][..vw]);
            }
            frame
        };
        let found = find_video_picture(&draw(640, 80, 112), 640, &video, (&full, vw, 2 * vh), &source, vw, vh).expect("found");
        assert_eq!((found.left, found.top, found.rows, found.frame_rows()), (80, 112, 1, 256));
        assert_eq!((found.full_width, found.full_height), (480, 256), "the picture before the doubling");
        assert_eq!(found.pixels, source, "goes with it");
        assert_eq!(find_video_picture(&draw(854, 187, 112), 854, &video, (&full, vw, 2 * vh), &source, vw, vh).expect("wide").left, 187);
        assert!(find_video_picture(&draw(640, 80, 113), 640, &video, (&full, vw, 2 * vh), &source, vw, vh).is_none(), "elsewhere: not the game's place");
        assert_eq!(fit_video(480, 256, 3024, 1898), (0, 142, 3024, 1613), "as wide as the screen");
    }

    /// The video layer drawn (bilinear, so exact colours): the picture fills the rectangle, the
    /// frame's caption row under the video shows in the bottom bar of a 16:10 screen, and is
    /// lifted over the video's bottom on a 16:9 screen, its black left out; no line gaps.
    #[test]
    fn video_layer_shows_the_picture_and_the_caption() {
        let filter = video_filter();
        set_video_filter("bilinear");
        // Exact colours: no film grain (`--video-grain`, on by default) in this test.
        let grain = VIDEO_GRAIN.swap(0, Ordering::Relaxed);
        let gpu = Gpu::new().expect("Metal");
        let (vw, vh) = (640usize, 180usize);
        let mut frame = vec![0u16; WIDTH * HEIGHT];
        for r in 0..vh {
            frame[(60 + 2 * r) * WIDTH..][..vw].fill(0x07e0); // what the game drew: green rows
        }
        frame[425 * WIDTH..][..40].fill(0xf800); // the caption: red, under the video
        gpu.upload(&frame);
        let video = VideoPicture { pixels: vec![0xff00_00ff; vw * 2 * vh], full_width: vw, full_height: 2 * vh, width: vw, height: vh, rows: 2, left: 0, top: 60 };
        let rgb = |p: &[u8], w: usize, x: usize, y: usize| {
            let i = (y * w + x) * 4;
            (p[i + 2], p[i + 1], p[i])
        };
        // 16:10, 1280 x 800: the video 1280 x 720 at y 40 (2 screen pixels per game pixel),
        // blue (the layer's picture) on every row; the caption at frame row 425 = 40 + 365 x 2.
        let p = gpu.render_video_offscreen(1280, 800, WIDTH, &video).expect("render");
        assert_eq!(rgb(&p, 1280, 600, 39), (0, 0, 0), "bar above");
        for y in [40, 41, 400, 759] {
            assert_eq!(rgb(&p, 1280, 600, y), (0, 0, 255), "the picture on row {y}, no gaps");
        }
        assert_eq!(rgb(&p, 1280, 20, 771), (255, 0, 0), "the caption in the bottom bar");
        assert_eq!(rgb(&p, 1280, 200, 771), (0, 0, 0), "and black beside it");
        // 16:9, 1280 x 720: no bars; the 20 rows under the video lifted over its bottom 40
        // pixels: the caption (5 rows into them) at y 680 + 10, the video around it.
        let p = gpu.render_video_offscreen(1280, 720, WIDTH, &video).expect("render");
        assert_eq!(rgb(&p, 1280, 20, 691), (255, 0, 0), "the caption over the video");
        assert_eq!(rgb(&p, 1280, 200, 691), (0, 0, 255), "the video where the band is black");
        assert_eq!(rgb(&p, 1280, 20, 670), (0, 0, 255));
        // With grain (`fragment_video`): a dark grey picture varies a little around its level.
        VIDEO_GRAIN.store(3, Ordering::Relaxed);
        let dark = VideoPicture { pixels: vec![0xff30_3030; vw * 2 * vh], ..video };
        let p = gpu.render_video_offscreen(1280, 720, WIDTH, &dark).expect("render");
        let row: Vec<i32> = (0..1280).map(|x| rgb(&p, 1280, x, 300).1 as i32).collect();
        assert!(row.iter().all(|&v| (v - 0x30).abs() <= 7), "grain within 3 levels x 2");
        assert!(row.iter().filter(|&&v| v != 0x30).count() > 300, "grain on most pixels");
        VIDEO_GRAIN.store(grain, Ordering::Relaxed);
        set_video_filter(match filter {
            VideoFilter::MetalFx => "metalfx",
            VideoFilter::MetalFxDirect => "metalfx-direct",
            VideoFilter::Bilinear => "bilinear",
        });
    }

    #[test]
    fn metal_draws_into_a_resized_window() {
        let gpu = Gpu::new().expect("Metal");
        gpu.upload(&test_picture());
        let (w, h) = (1600usize, 960usize); // picture 1280x960 at x 160
        let p = gpu.render_offscreen_sized(w, h).expect("render");
        let rgb = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            (p[i + 2], p[i + 1], p[i])
        };
        assert_eq!(rgb(10, 400), (0, 0, 0), "left bar black");
        assert_eq!(rgb(1590, 400), (0, 0, 0), "right bar black");
        assert_eq!(rgb(160, 0), (255, 0, 0), "red square starts right after the bar");
        assert_eq!(rgb(160 + 31, 31), (255, 0, 0), "and is 32 screen pixels wide (16 game pixels x 2)");
        assert_eq!(rgb(160 + 32, 31), (255, 255, 255), "then the white bar, no blending at scale 2");
        assert_eq!(rgb(160 + 160, 200), (255, 255, 0), "second bar yellow");
        assert_eq!(rgb(160 + 1270, 940), (255, 255, 255), "ramp ends white");
    }
}
