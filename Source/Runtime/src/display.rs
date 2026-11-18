//! Shows the game's frames in the Mac window through Metal (DECISIONS.md 2026-11-14:
//! Metal from the start, so the software picture and the later Direct3D path share this code).
//!
//! **How a frame gets on screen.** When the game flips (ddraw.rs, `Flip`), the game thread copies
//! the front buffer, 640×480 pixels of RGB 565, into `FRAME` and asks the main thread to show it
//! (`Request::Present`). The main thread (window.rs) uploads the pixels into a Metal texture of
//! the same format (`B5G6R5Unorm`, which Apple GPUs read directly: no conversion on the CPU) and
//! draws one triangle, sampling that texture, into the window's `CAMetalLayer`.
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
//! between are skipped (one request at a time, `PENDING`).
//!
//! The shader is compiled from source when the window opens (Metal's own compiler, part of
//! macOS), so building needs no Xcode tools.
//!
//! **The Direct3D path (Phase 4b, `--direct3d`)** draws its frames on the GPU itself
//! (direct3d.rs) and hands over a finished texture instead (`submit_texture`), larger than
//! 640×480: it is drawn smoothly scaled into the same 4:3 rectangle.
//!
//! **Two command queues** on one Metal device (`metal`): the game's (direct3d.rs) and the
//! window's (here). With one shared queue the GPU ran the window's present in between the game's
//! work, the present waited for the display, and the game's next read-back (`shrink`) waited
//! behind it: every frame was paced by the screen, the CPU waiting up to 6 ms (profile
//! 2026-11-17, `Source/Runtime/RESULTS.md`, "What a frame costs"). Two shared events keep the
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
    MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat, MTLPrimitiveType, MTLRegion,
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
    Picture(Vec<u16>, usize, Option<Layer>),
    /// The texture, its frame number (`ready` and `done` in `Metal`) and the game pixels it
    /// covers across, of which the frame shows the first `width` (widescreen.rs).
    Texture(SharedTexture, u64, Columns, Option<Layer>),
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

/// The newest frame from the game thread, waiting for the main thread.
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
/// window's (main thread), and the events that keep them in step (the module's comment).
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
/// The last picture handed to the main thread (`submit_picture` drops repeats).
static LAST: Mutex<Option<Vec<u16>>> = Mutex::new(None);
/// Whether a `Request::Present` is on its way (so only one is queued).
static PENDING: AtomicBool = AtomicBool::new(false);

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

// The Direct3D path's finished picture: already the rectangle's size (shown 1:1), bilinear only
// for a frame or two after the window changes size.
fragment float4 fragment_smooth(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                                constant Params &p [[buffer(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float last = p.used - 0.5 / picture.get_width();
    return float4(picture.sample(smooth, float2(min(c.uv.x * p.used, last), c.uv.y)).rgb, 1.0);
}
"#;

/// Called on the game thread by `Flip`: copies the front buffer (guest memory at `pixels`,
/// `pitch` bytes per row) and asks the main thread to show it.
pub fn submit(pixels: u32, pitch: u32) {
    // The frame's own width (widescreen.rs: 640, or wider on the location in full screen).
    let width = (crate::widescreen::active() as usize).min(pitch as usize / 2).clamp(1, crate::widescreen::WIDEST as usize);
    submit_picture_sized(read_picture_sized(pixels, pitch, width), width);
}

/// A `width`×480 picture at `pixels` in guest memory, `pitch` bytes per row (widescreen).
pub fn read_picture_sized(pixels: u32, pitch: u32, width: usize) -> Vec<u16> {
    let mut frame = vec![0u16; width * HEIGHT];
    for (y, row) in frame.chunks_exact_mut(width).enumerate() {
        // SAFETY: the surface's rows are inside guest memory (made by ddraw.rs, pitch >= 2 × width).
        let src = unsafe { std::slice::from_raw_parts(crate::cpu::base().add((pixels + y as u32 * pitch) as usize) as *const u8, width * 2) };
        for (x, p) in row.iter_mut().enumerate() {
            *p = u16::from_le_bytes([src[2 * x], src[2 * x + 1]]);
        }
    }
    frame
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
/// second (21,126 screen updates, 905 different pictures in the start-up videos), and asking the
/// main thread to show each one kept it too busy for the window's own events (keys, full
/// screen) until the video ended.
pub fn submit_picture(picture: Vec<u16>) {
    submit_picture_sized(picture, WIDTH);
}

/// The same for a picture `width` × 480 (widescreen).
pub fn submit_picture_sized(picture: Vec<u16>, width: usize) {
    {
        let mut last = LAST.lock().unwrap();
        if last.as_deref() == Some(&picture[..]) {
            // The frame's panel layer goes with it (the one shown is the same panel).
            NEXT_LAYER.lock().unwrap().take();
            return;
        }
        *last = Some(picture.clone());
    }
    let layer = NEXT_LAYER.lock().unwrap().take();
    *FRAME.lock().unwrap() = Some(Frame::Picture(picture, width, layer));
    if !PENDING.swap(true, Ordering::AcqRel) {
        crate::window::request(crate::window::Request::Present);
    }
}

/// Shows a finished texture from the Direct3D path as the next frame (game thread, at Flip).
/// The game's queue signals `ready` with `frame` once the texture holds it (`Metal`).
/// `columns`: the game pixels it covers across, and the frame's share of them.
pub fn submit_texture(texture: Retained<ProtocolObject<dyn MTLTexture>>, frame: u64, columns: Columns) {
    *LAST.lock().unwrap() = None;
    let layer = NEXT_LAYER.lock().unwrap().take();
    *FRAME.lock().unwrap() = Some(Frame::Texture(SharedTexture(texture), frame, columns, layer));
    if !PENDING.swap(true, Ordering::AcqRel) {
        crate::window::request(crate::window::Request::Present);
    }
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
    texture: Retained<ProtocolObject<dyn MTLTexture>>,
    /// The panel layer (`fragment_layer`) and its 640 × 480 BGRA texture.
    layer: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    layer_texture: Retained<ProtocolObject<dyn MTLTexture>>,
}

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
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_layer")).ok_or("no fragment_layer")?;
        descriptor.setFragmentFunction(Some(&fragment));
        let layer = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let texture = Self::texture(&device, MTLPixelFormat::B5G6R5Unorm, MTLTextureUsage::ShaderRead)?;
        let layer_texture = Self::texture(&device, MTLPixelFormat::BGRA8Unorm, MTLTextureUsage::ShaderRead)?;
        Ok(Gpu { device, queue, pipeline, smooth, texture, layer, layer_texture })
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

    /// Puts a panel layer (`width` × 480, 0xAARRGGBB) into the layer texture's first columns.
    pub fn upload_layer(&self, pixels: &[u32], width: usize) {
        assert!(width <= crate::widescreen::WIDEST as usize && pixels.len() == width * HEIGHT);
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width, height: HEIGHT, depth: 1 } };
        // SAFETY: the texture is WIDEST x 480 BGRA (4 bytes, the value's byte order), the layer 480 rows of width * 4 bytes.
        unsafe {
            self.layer_texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(
                region,
                0,
                std::ptr::NonNull::new(pixels.as_ptr() as *mut _).unwrap(),
                width * 4,
            );
        }
    }

    /// Records drawing the texture into `target` (BGRA, any size; the picture where `fit` puts
    /// it, black around it) into a new command buffer, not yet committed. With `finished`: that
    /// texture (the Direct3D path's, frame n) instead, smoothly scaled, once the game's queue
    /// has signalled `ready` with n.
    /// `columns`: the frame's width in game pixels, of the texture's. `layer`: the panel layer
    /// (`upload_layer`, that wide) goes over it.
    fn draw(&self, target: &ProtocolObject<dyn MTLTexture>, finished: Option<(&ProtocolObject<dyn MTLTexture>, u64)>, columns: Columns, layer: Option<usize>) -> Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>> {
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
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass)?;
        encoder.setRenderPipelineState(if finished.is_some() { &self.smooth } else { &self.pipeline });
        encoder.setViewport(MTLViewport { originX: x as f64, originY: y as f64, width: w as f64, height: h as f64, znear: 0.0, zfar: 1.0 });
        // SAFETY: texture index 0 is the shader's `picture`, buffer 0 its `Params` (8 bytes);
        // 3 vertices make the triangle.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(finished.unwrap_or(&self.texture)), 0);
            encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&params).cast(), 8, 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        if let Some(width) = layer {
            // The panel's pixels on the screen: w / width each way, sharp bilinear from the
            // whole number below it; `used`: width / the frame's width.
            let params = [(w as f32 / width as f32).floor().max(1.0), width as f32 / columns.width as f32, width as f32, 0.0];
            encoder.setRenderPipelineState(&self.layer);
            // SAFETY: as above, with the layer's texture.
            unsafe {
                encoder.setFragmentTexture_atIndex(Some(&self.layer_texture), 0);
                encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&params).cast(), 16, 0);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            }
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

    /// The same for a frame `frame_width` wide, with the panel layer or not.
    #[cfg(test)]
    pub fn render_offscreen_with(&self, width: usize, height: usize, frame_width: usize, layer: Option<usize>) -> Result<Vec<u8>, String> {
        // SAFETY: plain descriptor setters.
        let target = unsafe {
            let t = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::BGRA8Unorm, width, height, false);
            t.setUsage(MTLTextureUsage::RenderTarget);
            t.setStorageMode(MTLStorageMode::Shared);
            self.device.newTextureWithDescriptor(&t).ok_or("no texture")?
        };
        let columns = Columns { width: frame_width, of: crate::widescreen::WIDEST as usize };
        let commands = self.draw(&target, None, columns, layer).ok_or("cannot record the drawing")?;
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

/// Metal in one window (main thread only): the GPU side and the window's layer.
pub struct Display {
    gpu: Gpu,
    layer: Retained<CAMetalLayer>,
    /// The display link that paces the game's `Flip` (vsync.rs), started when the window is
    /// first shown (`start_refreshes`); None before, and where there is none.
    refreshes: Option<crate::vsync::Link>,
}

impl Display {
    /// Sets up Metal in `window`: a CAMetalLayer as the view's layer. None (with a message) if
    /// anything is missing.
    pub fn new(window: &Window) -> Option<Display> {
        let fail = |what: &str| {
            eprintln!("gorky17: Metal: {what}; frames won't be shown");
            None
        };
        let gpu = match Gpu::new() {
            Ok(g) => g,
            Err(e) => return fail(&e),
        };
        let Ok(handle) = window.window_handle() else { return fail("no window handle") };
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else { return fail("not an AppKit window") };
        let view = appkit.ns_view.as_ptr() as *mut objc2::runtime::AnyObject;
        let layer = unsafe { CAMetalLayer::new() };
        // SAFETY: the view is the window's live NSView, on the main thread; setLayer/setWantsLayer
        // make it a layer-hosting view with our Metal layer.
        unsafe {
            layer.setDevice(Some(&gpu.device));
            layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            layer.setFramebufferOnly(true);
            let _: () = msg_send![view, setLayer: &*layer];
            let _: () = msg_send![view, setWantsLayer: true];
        }
        let display = Display { gpu, layer, refreshes: None };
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
        // SAFETY: plain layer setters on the main thread.
        unsafe {
            self.layer.setContentsScale(window.scale_factor());
            self.layer.setDrawableSize(CGSize::new(size.width as f64, size.height as f64));
        }
    }

    /// Shows the newest frame, if one is waiting (main thread, on `Request::Present`). Returns
    /// whether the frame's width differs from the last one's (the cursor's scale and the mouse's
    /// mapping change with it: window.rs).
    pub fn present(&self) -> bool {
        PENDING.store(false, Ordering::Release);
        let Some(frame) = FRAME.lock().unwrap().take() else { return false };
        let (finished, columns, layer) = match frame {
            Frame::Picture(picture, width, layer) => {
                self.gpu.upload_sized(&picture, width);
                (None, Columns { width, of: crate::widescreen::WIDEST as usize }, layer)
            }
            Frame::Texture(t, n, columns, layer) => (Some((t.0, n)), columns, layer),
        };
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
            let commands = self.gpu.draw(&target, finished.as_ref().map(|(t, n)| (&**t, *n)), columns, layer)?;
            commands.presentDrawable(ProtocolObject::from_ref(&*drawable));
            Some(commands)
        });
        // The game may reuse this frame's texture (and every earlier one's) once the window's
        // queue gets here, drawn or skipped.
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
        }
        changed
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
