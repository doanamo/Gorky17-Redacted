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
//! frames a second fell to 80 (`Performance.md`, "Frame pacing"). The main thread only sizes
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
//! **The Direct3D path (unless `--no-metal`)** draws its frames on the GPU itself
//! (render/renderer.rs) and hands over a finished texture instead (`submit_texture`), larger than
//! 640×480: it is drawn smoothly scaled into the same 4:3 rectangle.
//!
//! **Two command queues** on one Metal device (`metal`): the game's (render/renderer.rs) and the
//! window's (here). With one shared queue the GPU runs the window's present in between the game's
//! work, the present waits for the display, and the game's next read-back (`shrink`) waits
//! behind it: every frame is paced by the screen, the CPU waiting up to 6 ms (`Runtime/FramePacing.md`,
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
    MTLSharedEvent, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCreateSystemDefaultDevice, MTLDevice, MTLDrawable,
    MTLBlendFactor, MTLCommandBufferStatus, MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat, MTLPrimitiveType, MTLRegion,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLViewport, MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLSize,
    MTLStorageMode, MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use crate::render::fonts::Shown;
use crate::render::upscale_model::finer::{self, Finer};
use crate::render::upscale_model::tiles::Source;
use std::sync::{Arc, Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use winit::window::Window;

/// The game's screen: 640×480, 16 bits per pixel.
pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 480;

/// A frame for the window: a picture from guest memory (`width` × 480), or a finished texture
/// from the Direct3D path (render/renderer.rs).
enum Frame {
    /// With the panel layer, the video picture and what the window draws again over it (the
    /// loading spinner, loading.rs).
    Picture(Vec<u16>, usize, Option<Layer>, Option<VideoPicture>, Option<Arc<Shown>>),
    /// The texture, its frame number (`ready` and `done` in `Metal`) and the game pixels it
    /// covers across, of which the frame shows the first `width` (widescreen.rs); the panel
    /// layer; and the interface pass's pixels (`columns.of` × 480, 0xAARRGGBB, alpha where the
    /// game wrote) drawn at the window's resolution over it (render scale, render/renderer.rs).
    /// And the letters the window draws again over it all (render/fonts.rs), and the frame behind it.
    Texture(SharedTexture, u64, Columns, Option<Layer>, Option<Vec<u32>>, Arc<Shown>, Option<Behind>),
    /// The original hardware look's frame (render/original_look.rs): the texture, its frame number
    /// and columns, its pixels enlarged as the `Picture`'s are, not smoothed.
    Original(SharedTexture, u64, Columns),
}

/// The location's panel as its own layer over a wide frame (widescreen.rs, `draw_scaled`): the
/// panel's own picture, `width` × 480 (0xAARRGGBB, alpha 0 where the panel didn't draw; the
/// panel and a closed button each side), which the window scales by the frame's width / `width`
/// onto the frame, bottom edges together, in one step
/// from the panel's pixels to the screen's (the frame holds a copy scaled to its own pixels,
/// which a second scaling to the screen would blur).
#[derive(Clone)]
pub struct Layer {
    /// Its pixels (0xAARRGGBB, `width` × 480); none when it keeps none (with the interface's
    /// sprites on the GPU all of the panel is pictures and letters): nothing to upload or draw
    /// but `letters`.
    pub pixels: Vec<u32>,
    /// The picture's width (at most WIDEST).
    pub width: usize,
    /// The frame's width in game pixels the panel is scaled to.
    pub frame_width: usize,
    /// The pixel fonts' letters taken out of the panel's picture (render/fonts.rs), in its
    /// pixels, drawn again over the layer.
    pub letters: Arc<Shown>,
    /// Its place in the game's drawing order (`pictures::next_order`): the frame's letters and
    /// pictures drawn before it go under it, those after over it.
    pub order: u64,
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
    NEXT_LAYER.lock().unwrap().clone()
}

/// `picture` (`width` × 480, RGB 565) with the panel layer drawn over it as the window does, but
/// with the nearest layer pixel (no smoothing): what the screen shows, for saved pictures.
pub fn with_layer(picture: &[u16], width: usize, layer: &Layer) -> Vec<u16> {
    let mut out = picture.to_vec();
    if layer.pixels.is_empty() {
        return out;
    }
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
                out[fy * width + fx] = crate::render::renderer::narrow565(v);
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
#[derive(Clone)]
pub struct SharedTexture(pub Retained<ProtocolObject<dyn MTLTexture>>);
unsafe impl Send for SharedTexture {}
unsafe impl Sync for SharedTexture {}

/// An earlier, wider frame of the Direct3D path the window draws behind a narrower one, where
/// black bars would be: the location's behind the inventory
/// (render/renderer/behind.rs). Its texture, frame number and columns, as `Frame::Texture`'s.
#[derive(Clone)]
pub struct Behind {
    pub texture: SharedTexture,
    pub frame: u64,
    pub columns: Columns,
}

/// The frame behind the last one `submit_texture` handed over, for `save_shown`.
static SHOWN_BEHIND: Mutex<Option<Behind>> = Mutex::new(None);

/// The frame the window draws behind the last one handed over, if any.
pub fn shown_behind() -> Option<Behind> {
    SHOWN_BEHIND.lock().unwrap().clone()
}

/// The window's layer handed to the presenter thread. A CAMetalLayer's drawables may be taken
/// and presented from any thread (Apple's documentation); the main thread only sets its size.
struct SendLayer(Retained<CAMetalLayer>);
unsafe impl Send for SendLayer {}

/// The newest frame from the game thread, waiting for the presenter thread.
/// With the original's picture to fade over it (`set_fade`), taken when the frame is: a frame
/// shows the fade set for it, never one set for a later or earlier frame. Then how dark it
/// is shown (`set_dark`), and whether it came during a hold (`hold`): such a frame is never shown.
static FRAME: Mutex<Option<(Frame, Option<(FadePicture, f32)>, f32, bool)>> = Mutex::new(None);
/// The width in pixels of the picture's rectangle in the window (`fit`), for the Direct3D
/// path's choice of resolution (render/renderer.rs).
pub static PICTURE_WIDTH: AtomicU32 = AtomicU32::new(WIDTH as u32);
pub static PICTURE_HEIGHT: AtomicU32 = AtomicU32::new(HEIGHT as u32);
/// The frame width in game pixels `PICTURE_WIDTH` and `PICTURE_HEIGHT` are for: the last
/// Direct3D frame's shown (`Presenter::present`), or the frame's shown when the window was sized.
static PICTURE_FOR: AtomicU32 = AtomicU32::new(WIDTH as u32);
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
/// The fps overlay's text generation last handed over with a picture (`submit_screen`).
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

const SHADER: &str = include_str!("display.metal");

/// Called on the game thread by `Flip`: copies the front buffer (guest memory at `pixels`,
/// `pitch` bytes per row) and has the presenter thread show it.
pub fn submit(pixels: u32, pitch: u32) {
    submit_with_video(pixels, pitch, None);
}

/// The same with the video picture the frame shows (`find_video_picture`), which
/// the window draws as its own layer.
pub fn submit_with_video(pixels: u32, pitch: u32, video: Option<VideoPicture>) {
    let width = picture_width(pitch);
    submit_screen(read_picture_sized(pixels, pitch, width), width, video, None);
}

/// The frame's own width (widescreen.rs: 640, or wider on the location in full screen).
pub fn picture_width(pitch: u32) -> usize {
    (crate::game::widescreen::active() as usize).min(pitch as usize / 2).clamp(1, crate::game::widescreen::WIDEST as usize)
}

/// `--no-enhanced-videos`: videos as the game draws them in the 4:3 screen (the cinematics
/// on every other line); no video layer.
pub static ORIGINAL_VIDEO_LINES: AtomicBool = AtomicBool::new(false);

/// How the video layer is scaled (`--video-filter`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VideoFilter {
    /// The picture's height is doubled (`double_rows`: the rows it fills line-doubled),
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
/// cut, not grain. Tight (as `WINDOW_MOTION_FACTOR`): faint detail that moves is averaged away
/// long before the eye sees a ghost of it.
const CHANGE_FACTOR: f32 = 2.0;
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
/// noise level (f32 bits; 0 = off), from the settings (main.rs).
pub static VIDEO_NLMEANS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn video_nlmeans() -> f32 {
    f32::from_bits(VIDEO_NLMEANS.load(Ordering::Relaxed))
}

/// `--video-detail F`: how much of the luma that `nlmeans` takes away is given back
/// (`restore_detail`; f32 bits, 0-1), from the settings (main.rs).
pub static VIDEO_DETAIL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn video_detail() -> f32 {
    f32::from_bits(VIDEO_DETAIL.load(Ordering::Relaxed))
}

/// Gives `share` of the luma difference between a picture before its spatial denoise (`before`)
/// and after it (`pixels`) back to the denoised one, the same on all three channels. At the
/// cinematics' 640×180, faint texture (walls, far windows, ridges) is no stronger than the
/// noise, and the denoise takes both; the noise left beside it is fine and grey, while the
/// coloured speckle stays removed.
pub fn restore_detail(pixels: &mut [u32], before: &[u32], share: f32) {
    let luma = |v: u32| 0.299 * ((v >> 16) & 0xff) as f32 + 0.587 * ((v >> 8) & 0xff) as f32 + 0.114 * (v & 0xff) as f32;
    for (v, &b) in pixels.iter_mut().zip(before) {
        let d = share * (luma(b) - luma(*v));
        let c = |k: u32| (((*v >> k) & 0xff) as f32 + d).round().clamp(0.0, 255.0) as u32;
        *v = 0xff00_0000 | c(16) << 16 | c(8) << 8 | c(0);
    }
}

/// `nlmeans`' patch radius (5×5 patches: the grain's blotches are bigger than a pixel, so the
/// patches must be bigger still to tell them from texture), as `NLMEANS_SHADER` has it; its
/// search radius there is 6 pixels each way.
const PATCH: usize = 2;

/// Non-local means (Buades, Coll and Morel 2005) on a video picture (`width` × `height`,
/// 0xAARRGGBB), in place: each pixel becomes the weighted mean of the pixels within 6 each way
/// whose surroundings (the 5×5 patch around each) look alike: weight exp(-max(d² - 2σ², 0) /
/// h²), d² the mean squared difference of the two patches per channel, σ the picture's noise
/// level as decoded (`noise`, `noise_level`), h = `factor` × σ; the pixel itself weighs as much
/// as its best match. Unlike a sigma filter, which averages a pixel
/// only with neighbours of a similar level and so flattens dark areas into patches ("painted"), texture
/// is averaged with texture that matches it and survives, while the grain, which matches
/// nothing in particular, is averaged away. Runs on the GPU (`NLMEANS_SHADER`, its own queue)
/// and waits for it: on the CPU it took about two cores at the videos' 15 pictures a second.
/// Without Metal the picture stays as it is (a warning, once).
pub fn nlmeans(pixels: &mut [u32], width: usize, height: usize, noise: f32, factor: f32) {
    let n = width * height;
    if factor <= 0.0 || noise <= 0.0 || pixels.len() < n || width <= 2 * PATCH || height <= 2 * PATCH {
        return;
    }
    static GPU: Mutex<Option<Result<NlmeansGpu, ()>>> = Mutex::new(None);
    let mut gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let gpu = gpu.get_or_insert_with(|| NlmeansGpu::new().map_err(|e| eprintln!("gorky17: warning: no video denoise (non-local means): {e}")));
    if let Ok(gpu) = gpu {
        // On the video's decoder thread, which has no pool of its own (autorelease.rs).
        objc2::rc::autoreleasepool(|_| gpu.run(&mut pixels[..n], width, height, (factor * noise).powi(2), 2.0 * noise * noise));
    }
}

/// `nlmeans` on the GPU: one thread a pixel; each 16×16 group first loads its pixels and the 8
/// around them (search plus patch radius), edges repeated, into threadgroup memory. A patch's
/// columns are clamped to the picture before the offset is added, as the CPU filter's running
/// sums had it (the same pictures up to rounding).
const NLMEANS_SHADER: &str = include_str!("nlmeans.metal");

/// `NLMEANS_SHADER`'s kernel, its own command queue (the game's and the window's queues never
/// wait for it), and shared buffers for the last picture size.
struct NlmeansGpu {
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pipeline: Retained<ProtocolObject<dyn objc2_metal::MTLComputePipelineState>>,
    buffers: Option<(usize, [Retained<ProtocolObject<dyn objc2_metal::MTLBuffer>>; 2])>,
}

// SAFETY: Metal command queues, pipelines and buffers are thread-safe (Apple's documentation);
// the buffers' contents are touched only under `nlmeans`' lock.
unsafe impl Send for NlmeansGpu {}

impl NlmeansGpu {
    fn new() -> Result<NlmeansGpu, String> {
        let device = &metal()?.device;
        let library = device.newLibraryWithSource_options_error(&NSString::from_str(NLMEANS_SHADER), None).map_err(|e| format!("the shader doesn't compile: {e}"))?;
        let function = library.newFunctionWithName(&NSString::from_str("nlmeans")).ok_or("no nlmeans")?;
        let pipeline = device.newComputePipelineStateWithFunction_error(&function).map_err(|e| format!("no pipeline: {e}"))?;
        let queue = device.newCommandQueue().ok_or("no command queue")?;
        Ok(NlmeansGpu { queue, pipeline, buffers: None })
    }

    fn run(&mut self, pixels: &mut [u32], width: usize, height: usize, h2: f32, s2: f32) {
        use objc2_metal::{MTLBuffer, MTLComputeCommandEncoder, MTLResourceOptions};
        let bytes = std::mem::size_of_val(pixels);
        if self.buffers.as_ref().is_none_or(|(size, _)| *size != bytes) {
            let device = self.queue.device();
            let make = || device.newBufferWithLength_options(bytes, MTLResourceOptions::MTLResourceStorageModeShared);
            let (Some(input), Some(output)) = (make(), make()) else {
                eprintln!("gorky17: warning: no buffers for the video denoise");
                return;
            };
            self.buffers = Some((bytes, [input, output]));
        }
        let Some((_, [input, output])) = &self.buffers else { return };
        let Some(commands) = self.queue.commandBuffer() else { return };
        let Some(encoder) = commands.computeCommandEncoder() else { return };
        #[repr(C)]
        struct Params {
            width: u32,
            height: u32,
            h2: f32,
            s2: f32,
        }
        let params = Params { width: width as u32, height: height as u32, h2, s2 };
        // SAFETY: both buffers hold `bytes` bytes; the kernel reads width × height pixels from
        // the first and writes as many to the second, which is read only once the GPU is done.
        unsafe {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), input.contents().as_ptr() as *mut u32, pixels.len());
            encoder.setComputePipelineState(&self.pipeline);
            encoder.setBuffer_offset_atIndex(Some(input), 0, 0);
            encoder.setBuffer_offset_atIndex(Some(output), 0, 1);
            encoder.setBytes_length_atIndex(std::ptr::NonNull::from(&params).cast(), std::mem::size_of::<Params>(), 2);
            encoder.dispatchThreadgroups_threadsPerThreadgroup(
                MTLSize { width: width.div_ceil(16), height: height.div_ceil(16), depth: 1 },
                MTLSize { width: 16, height: 16, depth: 1 },
            );
            encoder.endEncoding();
            commands.commit();
            commands.waitUntilCompleted();
            std::ptr::copy_nonoverlapping(output.contents().as_ptr() as *const u32, pixels.as_mut_ptr(), pixels.len());
        }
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

/// `--video-remove-dither`: the video layer's dither removal (`remove_dither`). From the settings
/// (main.rs).
pub static VIDEO_REMOVE_DITHER: AtomicBool = AtomicBool::new(false);

/// `remove_dither`: how far its window reaches each way (pixels), and the strength (levels) up
/// to which a wave at the dither's frequencies is taken for dither: a stronger one is the
/// picture's own (a grid of windows, an edge) and stays, wholly from twice that.
const DITHER_REACH: usize = 8;
const DITHER_LIMIT: f32 = 4.0;

/// Removes the ordered dither the cinematics' dark scenes were rendered with (16-bit colour, a
/// 4×4 pattern: VideoSpectrum.py), a weave the denoise would take for strong noise and blur the
/// picture's detail away with. The pattern is made of three waves, 1/4 cycle a pixel across and
/// down (both diagonals) and 1/2 across with 1/4 down: around each pixel (a Gaussian window)
/// each wave's strength and phase in the luma are measured and that wave is taken out of all
/// three channels. Everything at other frequencies stays as it is. `pixels` is `width` ×
/// `height`, 0xAARRGGBB, in place.
pub fn remove_dither(pixels: &mut [u32], width: usize, height: usize) {
    if width <= 2 * DITHER_REACH || height <= 2 * DITHER_REACH || pixels.len() < width * height {
        return;
    }
    const TAPS: usize = 2 * DITHER_REACH + 1;
    let mut window: [f32; TAPS] = std::array::from_fn(|i| (-0.5 * ((i as f32 - DITHER_REACH as f32) / 3.0).powi(2)).exp());
    let total: f32 = window.iter().sum();
    window.iter_mut().for_each(|v| *v /= total);
    let n = width * height;
    let luma: Vec<f32> = pixels[..n].iter().map(|&v| 0.299 * ((v >> 16) & 0xff) as f32 + 0.587 * ((v >> 8) & 0xff) as f32 + 0.114 * (v & 0xff) as f32).collect();
    // The waves' phases in quarter turns: at column x and row y, `across` * x + `down` * y. The
    // third is its own mirror image across (1/2 cycle a pixel), so all three count twice (the
    // wave and its conjugate).
    const COS: [f32; 4] = [1.0, 0.0, -1.0, 0.0];
    const SIN: [f32; 4] = [0.0, 1.0, 0.0, -1.0];
    let mut dither = vec![0.0f32; n];
    let (mut re, mut im) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut padded = vec![0.0f32; width + 2 * DITHER_REACH];
    // Past an edge the blurs repeat the picture's last (or first) 4 pixels, one period of the
    // pattern, so the waves go on there in phase.
    let inside = |at: usize, size: usize| {
        if at < DITHER_REACH {
            at % 4
        } else if at < DITHER_REACH + size {
            at - DITHER_REACH
        } else {
            size - 4 + (at - DITHER_REACH - size) % 4
        }
    };
    for (across, down) in [(1, 1), (1, 3), (2, 1)] {
        for y in 0..height {
            for x in 0..width {
                let phase = (across * x + down * y) % 4;
                re[y * width + x] = luma[y * width + x] * COS[phase];
                im[y * width + x] = -luma[y * width + x] * SIN[phase];
            }
        }
        for part in [&mut re, &mut im] {
            // Across, then down.
            for row in part.chunks_exact_mut(width) {
                padded.iter_mut().enumerate().for_each(|(i, v)| *v = row[inside(i, width)]);
                row.fill(0.0);
                for (t, &weight) in window.iter().enumerate() {
                    for (o, &v) in row.iter_mut().zip(&padded[t..]) {
                        *o += weight * v;
                    }
                }
            }
            let across = part.clone();
            part.fill(0.0);
            for (y, row) in part.chunks_exact_mut(width).enumerate() {
                for (t, &weight) in window.iter().enumerate() {
                    let from = inside(y + t, height);
                    for (o, &v) in row.iter_mut().zip(&across[from * width..]) {
                        *o += weight * v;
                    }
                }
            }
        }
        for y in 0..height {
            for x in 0..width {
                let i = y * width + x;
                let phase = (across * x + down * y) % 4;
                let strength = 2.0 * (re[i] * re[i] + im[i] * im[i]).sqrt();
                let share = 1.0 - (strength / DITHER_LIMIT - 1.0).clamp(0.0, 1.0);
                dither[i] += 2.0 * share * (re[i] * COS[phase] - im[i] * SIN[phase]);
            }
        }
    }
    for (v, d) in pixels.iter_mut().zip(&dither) {
        let c = |k: u32| (((*v >> k) & 0xff) as f32 - d).round().clamp(0.0, 255.0) as u32;
        *v = 0xff00_0000 | c(16) << 16 | c(8) << 8 | c(0);
    }
}

/// Doubles a video picture's height (`width` pixels a row, 0xAARRGGBB) the way the game puts it on
/// the screen: every row of `source` stays as it is, on the even rows of `out`, and the odd ones,
/// which the game leaves black, are interpolated from the 6 rows around them (half-way between
/// two rows, the usual 6-tap weights). A scaler that centres the picture instead makes every row
/// of the result a blend of source rows, which costs detail.
pub fn double_rows(source: &[u32], out: &mut [u32], width: usize) {
    const WEIGHTS: [i32; 6] = [3, -25, 150, 150, -25, 3]; // of 256
    let height = source.len() / width.max(1);
    for (y, pair) in out.chunks_exact_mut(2 * width).take(height).enumerate() {
        let (kept, between) = pair.split_at_mut(width);
        kept.copy_from_slice(&source[y * width..][..width]);
        let rows: [&[u32]; 6] = std::array::from_fn(|i| &source[(y + i).saturating_sub(2).min(height - 1) * width..][..width]);
        for (x, v) in between.iter_mut().enumerate() {
            let c = |k: u32| {
                let sum: i32 = rows.iter().zip(WEIGHTS).map(|(row, weight)| weight * ((row[x] >> k) & 0xff) as i32).sum();
                (((sum + 128) >> 8).clamp(0, 255) as u32) << k
            };
            *v = 0xff00_0000 | c(16) | c(8) | c(0);
        }
    }
}

/// `--video-deblock N`: the video layer's deblocking (`deblock`), smoothing steps of up to N
/// levels at the compression's 8×8 block edges; 0 = off. From the settings (main.rs).
pub static VIDEO_DEBLOCK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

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
const WINDOW_MOTION_FACTOR: f32 = 0.5;
const WINDOW_MOTION_LIMITS: (f32, f32) = (0.7, 4.0);

/// `--video-grain N`: film grain over the upscaled video, N levels at most, in the dark
/// (`fragment_video`); 0 = none. From the settings (main.rs).
pub static VIDEO_GRAIN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// `--video-prescale N`: FFmpeg's bicubic scaler makes the video layer's picture N times larger
/// still (both ways) before MetalFX, so MetalFX scales less and sees leftover grain as soft
/// shading, not as edges to sharpen into zigzags. 1 (the default): only the doubled height.
pub static VIDEO_PRESCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// The size of the full-precision picture made for the video layer from a picture
/// `width` × `height` (ffmpeg.rs): twice the height, the rows it fills line-doubled (unless
/// MetalFX takes the picture's own rows, `--video-filter metalfx-direct`), and then
/// `--video-prescale` times larger.
pub fn video_full_size(width: u32, height: u32) -> (u32, u32) {
    let k = VIDEO_PRESCALE.load(Ordering::Relaxed).clamp(1, 4);
    let h = if video_filter() == VideoFilter::MetalFxDirect { height } else { 2 * height };
    (k * width, k * h)
}

/// The rows of a video `height` rows high that are whole 8-row blocks of its compression. The
/// cinematics' 180 end half-way through a block, whose 4 rows their encoder filled with streaks (much the
/// same row over and over), in key pictures too: the layer leaves them out.
pub fn whole_rows(height: usize) -> usize {
    if height < 8 { height } else { height - height % 8 }
}

/// Fills the rows below `whole_rows` with the last whole one, so that nothing of them gets into the
/// picture through the denoise and the doubling.
pub fn cover_part_block(pixels: &mut [u32], width: usize, height: usize) {
    let whole = whole_rows(height);
    if whole > 0 && pixels.len() >= width * height {
        for y in whole..height {
            pixels.copy_within((whole - 1) * width..whole * width, y * width);
        }
    }
}

/// A video picture the game drew on the screen (`play_video`, `f_00436ae0`): line-doubled (its
/// fourth argument: each row of the 640×180 cinematics on every other screen row, rows 60, 62,
/// ... 418, the lines between left black) or 1:1 (the start-up videos topware 640×320 and logo
/// 480×256, centred in the 4:3 screen). The window shows it as its own layer instead, at its
/// shape (the picture's width : the frame rows of `whole_rows`; 640:352 for the cinematics), as large as
/// the screen allows, upscaled by MetalFX (`Gpu::draw`), and the rest of the frame (the
/// opening's caption below the video) at the same scale around it.
pub struct VideoPicture {
    /// The decoder's picture at full precision, `full_width` × `full_height` (0xAARRGGBB;
    /// `ffmpeg::Video::full`).
    pub pixels: Vec<u32>,
    pub full_width: usize,
    pub full_height: usize,
    pub width: usize,
    /// The picture's own rows, and how many of them the layer shows (`whole_rows`; `pixels` holds
    /// only those).
    pub height: usize,
    pub shown: usize,
    /// Frame rows per picture row: 2 line-doubled, 1 drawn 1:1.
    pub rows: usize,
    /// Where the game put it in the frame: its first column, and the frame row of its first row
    /// (it covers `rows × height` frame rows from there).
    pub left: usize,
    pub top: usize,
    /// The letters the window draws over the frame around it, in the frame's pixels: the
    /// opening cinematic's caption (render/caption.rs).
    pub caption: Option<Arc<Shown>>,
}

impl VideoPicture {
    /// The frame rows it covers.
    pub fn frame_rows(&self) -> usize {
        self.rows * self.height
    }

    /// The frame rows the layer shows.
    pub fn shown_rows(&self) -> usize {
        self.rows * self.shown
    }
}

/// The video picture (`video`, `video_width` × `video_height` RGB 565, as the game got it; `full`
/// the same at full precision, with its height) if the frame (`frame`, `width` × 480) shows it
/// where `play_video` puts it, centred across (or at column 0): line-doubled, its rows at rows
/// `top`, `top + 2`, ... with `top` = 2 × ((480 − 2 × height) / 4) and the rows between black
/// (the game leaves them as they were: black, or black as the Direct3D bridge left it in memory,
/// `direct3d::MARK`);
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
            let gap_black = rows == 1 || frame[(y + 1) * width + left..][..video_width].iter().all(|&p| p == 0 || p == crate::render::renderer::MARK);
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
    let shown = whole_rows(video_height);
    let (picture, full_width, full_height) = if rows == 1 { (source, video_width, shown) } else { (full, full_width, full_height * shown / video_height) };
    let pixels = picture[..full_width * full_height].to_vec();
    Some(VideoPicture { pixels, full_width, full_height, width: video_width, height: video_height, shown, rows, left, top, caption: None })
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
        // The surface's rows (made by ddraw.rs, pitch >= 2 × width).
        let Some(src) = bridge::windows::Buffer::at(pixels + y as u32 * pitch, 2 * width as u32) else { break };
        // Zipped, not indexed: without bounds checks the compiler makes it a plain vector copy
        // (a location frame reads up to seven pictures).
        src.with(|src| {
            for (p, b) in row.iter_mut().zip(src.as_chunks::<2>().0) {
                *p = u16::from_le_bytes(*b);
            }
        });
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
    submit_screen(picture, width, None, None);
}

/// A frame already read (`read_picture_sized`), with its video picture and what the window draws
/// again over it (`shown`: the pixels it stands for are in `picture` too, so an equal picture has
/// an equal `shown`) (ddraw.rs).
pub fn submit_screen(picture: Vec<u16>, width: usize, video: Option<VideoPicture>, shown: Option<Arc<Shown>>) {
    let held = holding();
    if !held {
        let mut last = LAST.lock().unwrap();
        // With the fps overlay a repeated picture is shown again when the overlay's text has
        // changed since (twice a second), so it updates; not every repeat: in deterministic runs
        // the videos' player hands over the same picture about 3000 times a second (real time
        // waits for the next picture, amstream.rs), and presenting each kept the window's thread
        // too busy for the keys that skip the video.
        let generation = crate::testing::fps_overlay::generation();
        let new_text = crate::testing::fps_overlay::enabled() && OVERLAY_SUBMITTED.swap(generation, Ordering::Relaxed) != generation;
        // A picture that stands still is shown again while it brightens (`set_dark`).
        let new_dark = DARK_SUBMITTED.swap(DARK.load(Ordering::Relaxed), Ordering::Relaxed) != DARK.load(Ordering::Relaxed);
        if last.as_deref() == Some(&picture[..]) && !new_text && !new_dark {
            // The frame's panel layer goes with it (the one shown is the same panel).
            NEXT_LAYER.lock().unwrap().take();
            return;
        }
        *last = Some(picture.clone());
    }
    let layer = NEXT_LAYER.lock().unwrap().take();
    let fade = FADE.lock().unwrap().take();
    *FRAME.lock().unwrap() = Some((Frame::Picture(picture, width, layer, video, shown), fade, dark(), held));
    wake_presenter();
}

/// A picture shown during a hold: 640 × 480 RGB 565, and what the window draws again over it.
pub struct HeldPicture {
    pub picture: Vec<u16>,
    pub shown: Option<Arc<Shown>>,
}

/// The pictures the presenter shows by itself, over and over, instead of the game's frames.
struct Hold {
    pictures: Vec<HeldPicture>,
    /// The first one shown, from when on, and how long each stays.
    first: usize,
    since: Instant,
    step: Duration,
    /// How many were shown, when the last was, and the longest time between two.
    count: u32,
    last: Instant,
    longest: Duration,
}

static HOLD: Mutex<Option<Hold>> = Mutex::new(None);
/// A hold never lasts longer than this: nothing that forgets to end it can hide the game.
const LONGEST_HOLD: Duration = Duration::from_secs(10);

/// Shows `pictures` in turn, `step` each, from the one numbered `first`, however busy the game's
/// thread is, and none of the game's frames until `release` (game/menus/loading.rs). Game thread.
pub fn hold(pictures: Vec<HeldPicture>, first: usize, step: Duration) {
    if pictures.is_empty() {
        return;
    }
    let now = Instant::now();
    *HOLD.lock().unwrap() = Some(Hold { pictures, first, since: now, step, count: 0, last: now, longest: Duration::ZERO });
    wake_presenter();
}

/// Ends the hold: the game's next frame is shown, the last held picture until then. How many were
/// shown and the longest time between two; None without a hold.
pub fn release() -> Option<(u32, Duration)> {
    let hold = HOLD.lock().unwrap().take()?;
    *LAST.lock().unwrap() = None;
    Some((hold.count, hold.longest))
}

/// Whether a hold is on.
fn holding() -> bool {
    HOLD.lock().unwrap().as_ref().is_some_and(|h| h.since.elapsed() < LONGEST_HOLD)
}

/// The last picture handed over (`submit_screen`), if no Direct3D frame came after it.
pub fn last_picture() -> Option<Vec<u16>> {
    LAST.lock().unwrap().clone()
}

/// How dark the window shows the frames handed over now (the bits of 0 to 1), and the last
/// picture's (`submit_screen`).
static DARK: AtomicU32 = AtomicU32::new(0);
static DARK_SUBMITTED: AtomicU32 = AtomicU32::new(0);

/// Shows the frames handed over from now on darkened by `dark` (0 as they are, 1 black), with
/// everything the window draws over them (game/menus/loading_fade.rs). Game thread.
pub fn set_dark(dark: f32) {
    DARK.store(dark.to_bits(), Ordering::Relaxed);
}

/// How dark the frame handed over now is shown.
pub fn dark() -> f32 {
    f32::from_bits(DARK.load(Ordering::Relaxed))
}

/// A picture to fade over a frame: of one of the original's looks, 640 game pixels wide, or `Frame`.
pub enum FadePicture {
    /// The Software Renderer's: 640 × 480 RGB 565.
    Memory(Vec<u16>),
    /// Direct3D's (render/renderer.rs, `frame_drawn`): the texture, its frame number, the game
    /// pixels it covers across.
    Texture(SharedTexture, u64, usize),
    /// A whole frame of the port's, as wide as the one it fades over (game/menus/battle_return.rs);
    /// finished before it is handed over.
    Frame(SharedTexture),
}

/// What `Gpu::draw` fades over the frame: how opaque, and the texture with its frame number and
/// the game pixels it covers across, of which 640 show (None: a whole frame) (without a texture:
/// the picture in `fade_texture`).
type Fade<'a> = (f32, Option<(&'a ProtocolObject<dyn MTLTexture>, u64, Option<usize>)>);

/// The picture to fade and how opaque, drawn over the next frame the game hands over (`set_fade`).
static FADE: Mutex<Option<(FadePicture, f32)>> = Mutex::new(None);

/// Draws `picture` over the next frame shown, `alpha` opaque: one of the original's looks in the
/// middle 640 of a wide frame with black beside it, as the switch between the port's look and the
/// original's fades (render/original_look.rs), over the wider frame behind a narrow one too
/// (`Behind`), or a whole frame over it all.
pub fn set_fade(picture: FadePicture, alpha: f32) {
    *FADE.lock().unwrap() = Some((picture, alpha));
}

/// The texture faded over the last one `submit_texture` handed over, for `save_shown`, with its frame
/// number and columns as in `Fade` (not the Software Renderer's picture, which has no texture).
static SHOWN_FADE: Mutex<Option<(SharedTexture, u64, Option<usize>, f32)>> = Mutex::new(None);

/// Whether the last frame shown has a texture fading over it (`SHOWN_FADE`).
pub fn shown_fade_waiting() -> bool {
    SHOWN_FADE.lock().unwrap().is_some()
}

/// Shows a finished texture from the Direct3D path as the next frame (game thread, at Flip).
/// The game's queue signals `ready` with `frame` once the texture holds it (`Metal`).
/// `columns`: the game pixels it covers across, and the frame's share of them.
/// The panel layer of the last frame `submit_texture` handed over, for `--save-screens`, F2 and F3
/// (`save_shown`, which runs after the Flip).
static SHOWN_LAYER: Mutex<Option<Layer>> = Mutex::new(None);

/// Whether a panel layer `frame_width` wide waits for `save_shown`: the window shows it over
/// the frame, so the frame as shown differs from the twin.
pub fn shown_layer() -> Option<Layer> {
    SHOWN_LAYER.lock().unwrap().clone()
}

/// Whether the panel layer of the last frame shown (`shown_layer`) is `frame_width` wide.
pub fn shown_layer_waiting(frame_width: usize) -> bool {
    SHOWN_LAYER.lock().unwrap().as_ref().is_some_and(|l| l.frame_width == frame_width)
}

/// `letters`: the pixel fonts' letters the window draws again (render/fonts.rs). `behind`: the
/// frame drawn behind this one.
pub fn submit_texture(texture: Retained<ProtocolObject<dyn MTLTexture>>, frame: u64, columns: Columns, interface: Option<Vec<u32>>, letters: Arc<Shown>, behind: Option<Behind>) {
    *LAST.lock().unwrap() = None;
    *SHOWN_BEHIND.lock().unwrap() = behind.clone();
    let layer = NEXT_LAYER.lock().unwrap().take();
    // Its pixels only for a picture of the frame: --save-screens, F2, F3 (with the interface on
    // the GPU it has none).
    *SHOWN_LAYER.lock().unwrap() = layer.as_ref().map(|l| Layer { pixels: if crate::game::menus::comparison_shots::keep_shown_layers() { l.pixels.clone() } else { Vec::new() }, letters: l.letters.clone(), ..*l });
    let fade = FADE.lock().unwrap().take();
    *SHOWN_FADE.lock().unwrap() = match &fade {
        Some((FadePicture::Frame(t), alpha)) => Some((SharedTexture(t.0.clone()), 0, None, *alpha)),
        Some((FadePicture::Texture(t, n, of), alpha)) => Some((SharedTexture(t.0.clone()), *n, Some(*of), *alpha)),
        _ => None,
    };
    *FRAME.lock().unwrap() = Some((Frame::Texture(SharedTexture(texture), frame, columns, layer, interface, letters, behind), fade, dark(), holding()));
    wake_presenter();
}

/// Shows a frame of the original hardware look (render/renderer.rs, `frame_drawn`), as
/// `submit_texture`.
pub fn submit_original(texture: Retained<ProtocolObject<dyn MTLTexture>>, frame: u64, columns: Columns) {
    *LAST.lock().unwrap() = None;
    NEXT_LAYER.lock().unwrap().take();
    let fade = FADE.lock().unwrap().take();
    *FRAME.lock().unwrap() = Some((Frame::Original(SharedTexture(texture), frame, columns), fade, dark(), holding()));
    wake_presenter();
}

/// The size of the window `--save-screens` draws a video layer into (`save_video_window`):
/// full screen on a 14-inch MacBook Pro below its camera notch, in pixels (1512 × 949 points).
pub const VIDEO_WINDOW: (usize, usize) = (3024, 1898);

/// `--save-screens`: the frame with its video layer as the window would show it in a
/// `VIDEO_WINDOW` screen (MetalFX and all), as a PNG at `path`, and MetalFX's input
/// picture beside it (`video_N.png` for `window_N.png`). Drawn on the calling
/// thread with a GPU side of its own.
pub fn save_video_window(path: &std::path::Path, frame: &[u16], width: usize, video: &VideoPicture) {
    thread_local! {
        static GPU: Option<Gpu> = Gpu::new().map_err(|e| eprintln!("gorky17: warning: no video window pictures: {e}")).ok();
    }
    GPU.with(|gpu| {
        let Some(gpu) = gpu else { return };
        gpu.upload_sized(frame, width);
        let (w, h) = VIDEO_WINDOW;
        let result = gpu.render_video_offscreen(w, h, width, video).and_then(|bgra| save_png_bgra(path, &bgra, w, h).map_err(|e| e.to_string()));
        if let Err(e) = result {
            eprintln!("gorky17: warning: can't save {}: {e}", path.display());
        }
        // MetalFX's input next to it (video_N.png): the full-precision picture.
        let input = path.with_file_name(path.file_name().map_or("video.png".into(), |n| n.to_string_lossy().replacen("window_", "video_", 1)));
        let bytes: Vec<u8> = video.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        if let Err(e) = save_png_bgra(&input, &bytes, video.full_width, video.full_height) {
            eprintln!("gorky17: warning: can't save {}: {e}", input.display());
        }
    });
}

/// `--save-screens`: the screen's picture with `shown` drawn again over it (the loading spinner),
/// as the window would show it in a `VIDEO_WINDOW` screen, as a PNG at `path`.
pub fn save_picture_window(path: &std::path::Path, picture: &[u16], width: usize, shown: &Shown) {
    thread_local! {
        static GPU: Option<Gpu> = Gpu::new().map_err(|e| eprintln!("gorky17: warning: no window pictures: {e}")).ok();
    }
    GPU.with(|gpu| {
        let Some(gpu) = gpu else { return };
        gpu.upload_sized(picture, width);
        let (w, h) = VIDEO_WINDOW;
        let result = gpu.render_offscreen_overlay(w, h, width, None, None, None, None, Some(shown), false, None, 0.0).and_then(|bgra| save_png_bgra(path, &bgra, w, h).map_err(|e| e.to_string()));
        if let Err(e) = result {
            eprintln!("gorky17: warning: can't save {}: {e}", path.display());
        }
    });
}

/// `--save-screens` of Direct3D's twins: `texture` (the twin, shared storage) drawn as the window
/// would show it in a `width` × `height` picture (the final upscale, render/scale.rs), as a
/// PNG at `path`. `columns`: the frame's. `interface`: the frame's interface layer, if it
/// has one. Drawn with a GPU side of its own on the calling thread.
/// `letters`: the frame's letters drawn again (render/fonts.rs). The frame's panel layer, if it
/// had one (`SHOWN_LAYER`), goes over it as in the window, with the picture fading over it
/// (`SHOWN_FADE`), and it is as dark (`set_dark`).
pub fn save_shown(path: &std::path::Path, texture: &ProtocolObject<dyn MTLTexture>, columns: Columns, interface: Option<&[u32]>, letters: Option<&Shown>, width: usize, height: usize) {
    let fade = SHOWN_FADE.lock().unwrap();
    let fade = fade.as_ref().map(|(t, n, of, alpha)| (*alpha, Some((&*t.0, *n, *of))));
    if let Err(e) = render_shown_with(texture, columns, interface, letters, shown_layer(), fade, dark(), width, height).and_then(|bgra| save_png_bgra(path, &bgra, width, height).map_err(|e| e.to_string())) {
        eprintln!("gorky17: warning: can't save {}: {e}", path.display());
    }
}

/// `save_shown`'s picture, BGRA 8.
pub fn render_shown(texture: &ProtocolObject<dyn MTLTexture>, columns: Columns, interface: Option<&[u32]>, letters: Option<&Shown>, width: usize, height: usize) -> Result<Vec<u8>, String> {
    render_shown_with(texture, columns, interface, letters, shown_layer(), None, 0.0, width, height)
}

/// `render_shown` with the panel layer `layer` instead of the last frame's, `fade` over it and
/// darkened by `dark`.
#[allow(clippy::too_many_arguments)]
pub fn render_shown_with(texture: &ProtocolObject<dyn MTLTexture>, columns: Columns, interface: Option<&[u32]>, letters: Option<&Shown>, layer: Option<Layer>, fade: Option<Fade>, dark: f32, width: usize, height: usize) -> Result<Vec<u8>, String> {
    thread_local! {
        static GPU: Option<Gpu> = Gpu::new().map_err(|e| eprintln!("gorky17: warning: no shown pictures: {e}")).ok();
    }
    GPU.with(|gpu| {
        let Some(gpu) = gpu else { return Err("no GPU side for shown pictures".to_string()) };
        // The panel layer as the window draws it, its letters with it.
        let layer = layer.filter(|l| l.frame_width == columns.width).map(|l| {
            if !l.pixels.is_empty() {
                gpu.upload_layer(&l.pixels, l.width);
            }
            gpu.layer_empty.set(l.pixels.is_empty());
            *gpu.layer_letters.borrow_mut() = Some((l.letters.clone(), l.order));
            l.width
        });
        *gpu.behind.borrow_mut() = shown_behind();
        gpu.render_offscreen_overlay(width, height, columns.width, layer, None, Some((texture, columns.of)), interface, letters, false, fade, dark)
    })
}

/// Saves a `width` × `height` BGRA 8 picture (4 bytes per pixel: B, G, R, A) as an 8-bit RGB PNG.
pub fn save_png_bgra(path: &std::path::Path, bgra: &[u8], width: usize, height: usize) -> std::io::Result<()> {
    std::fs::write(path, png_bgra(bgra, width, height))
}

/// Encodes a `width` × `height` BGRA 8 picture (top-down rows) as an 8-bit RGB PNG.
pub fn png_bgra(bgra: &[u8], width: usize, height: usize) -> Vec<u8> {
    let stride = width * 3;
    let mut raw = Vec::with_capacity((stride + 1) * height);
    let mut row = Vec::with_capacity(stride);
    for line in bgra.chunks_exact(width * 4).take(height) {
        row.clear();
        for p in line.chunks_exact(4) {
            row.extend_from_slice(&[p[2], p[1], p[0]]);
        }
        push_png_sub_row(&mut raw, &row);
    }
    encode_png(width, height, &raw)
}

/// Saves a `width`×480 RGB 565 picture as an 8-bit RGB PNG (`--save-screens`, F2/F3).
pub fn save_png_sized(path: &std::path::Path, picture: &[u16], width: usize) -> std::io::Result<()> {
    std::fs::write(path, png_sized(picture, width))
}

/// Encodes a `width`×480 RGB 565 picture (top-down rows) as an 8-bit RGB PNG.
pub fn png_sized(picture: &[u16], width: usize) -> Vec<u8> {
    let stride = width * 3;
    let mut raw = Vec::with_capacity((stride + 1) * HEIGHT);
    let mut row = Vec::with_capacity(stride);
    for line in picture.chunks_exact(width).take(HEIGHT) {
        row.clear();
        for &p in line {
            let (r, g, b) = ((p >> 11) & 31, (p >> 5) & 63, p & 31);
            row.extend_from_slice(&[(r << 3 | r >> 2) as u8, (g << 2 | g >> 4) as u8, (b << 3 | b >> 2) as u8]);
        }
        push_png_sub_row(&mut raw, &row);
    }
    encode_png(width, HEIGHT, &raw)
}

/// Appends one RGB scanline with PNG filter 1 (Sub): each byte minus the same channel one pixel left.
fn push_png_sub_row(out: &mut Vec<u8>, row: &[u8]) {
    out.push(1);
    for (i, &byte) in row.iter().enumerate() {
        let left = if i >= 3 { row[i - 3] } else { 0 };
        out.push(byte.wrapping_sub(left));
    }
}

/// Wraps filtered 8-bit RGB scanlines in a PNG file (IHDR, zlib-compressed IDAT, IEND).
fn encode_png(width: usize, height: usize, filtered: &[u8]) -> Vec<u8> {
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(filtered, 1);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = Vec::with_capacity(8 + 25 + 12 + compressed.len() + 12);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    push_png_chunk(&mut out, *b"IHDR", &ihdr);
    push_png_chunk(&mut out, *b"IDAT", &compressed);
    push_png_chunk(&mut out, *b"IEND", &[]);
    out
}

fn push_png_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32(&out[start..]).to_be_bytes());
}

fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            table[i] = c;
            i += 1;
        }
        table
    };
    let mut crc = !0u32;
    for &b in bytes {
        crc = TABLE[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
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

/// Saves a `width`×480 RGB 565 picture as a 24-bit BMP file (save-slot and replay thumbnails).
pub fn save_bmp_sized(path: &std::path::Path, picture: &[u16], width: usize) -> std::io::Result<()> {
    std::fs::write(path, bmp_sized(picture, width))
}

/// A `width`×480 RGB 565 picture as the bytes of a 24-bit BMP file.
pub fn bmp_sized(picture: &[u16], width: usize) -> Vec<u8> {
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
    out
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
    /// For a layer of light over the frame (render/fonts.rs, `Light`), added and blended as a
    /// screen: each as `smooth` and as `upscale_filter` draw the frame.
    light: [[Retained<ProtocolObject<dyn MTLRenderPipelineState>>; 2]; 2],
    /// The same, upscaled by a bicubic filter (`fragment_upscale`), when the texture is smaller
    /// than the picture's rectangle (render/scale.rs).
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
    /// The switch between the looks (`set_fade`): its pipeline (blended, as the overlay's) and
    /// the original's picture (RGB 565, the texture's first 640 columns).
    fade: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    fade_texture: Retained<ProtocolObject<dyn MTLTexture>>,
    /// The whole frame darkened (`draw_dark`): its pipeline, blended as the fade's.
    dark: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    /// The pixel fonts' letters drawn again (`draw_letters`): the pipeline (blended) and the
    /// atlas of their bitmaps.
    text: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    atlas: std::cell::RefCell<Atlas>,
    /// The letters of the panel layer uploaded last (`upload_layer`), drawn over it.
    /// and its place in the drawing order (`Layer::order`).
    layer_letters: std::cell::RefCell<Option<(Arc<Shown>, u64)>>,
    /// The frame `draw` puts behind the next one it draws, which takes it.
    behind: std::cell::RefCell<Option<Behind>>,
    /// The frame's panel layer has no pixels (`Layer::pixels`): only its letters are drawn.
    layer_empty: std::cell::Cell<bool>,
    /// The pictures drawn again (`picture_quads`): the pipeline (blended) and their textures.
    picture: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    portraits: std::cell::RefCell<Portraits>,
}

/// The pictures' textures (render/pictures.rs) by their look's key and the size drawn: its
/// colours and its shape, upscaled by MetalFX to that size (as they are where it can't), made
/// at a look's first drawing at that size; None for one that can't be made. MetalFX's scalers
/// by input and output size (None: it made none). The fills' white texel.
#[derive(Default)]
struct Portraits {
    textures: std::collections::HashMap<(u64, usize, usize), Option<(Retained<ProtocolObject<dyn MTLTexture>>, Retained<ProtocolObject<dyn MTLTexture>>)>>,
    scalers: std::collections::HashMap<((usize, usize), (usize, usize)), Option<crate::render::renderer::Upscaler>>,
    white: Option<Retained<ProtocolObject<dyn MTLTexture>>>,
}

/// The model's pictures of the portraits and items' icons, asked for, by their look's key and what they are made of: the
/// window's and those of the pictures saved (`save_picture_window`).
static FINER: Mutex<std::collections::BTreeMap<(u64, (usize, usize)), Option<Finer>>> = Mutex::new(std::collections::BTreeMap::new());

/// The picture shader's `PictureParams`.
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct PictureParams {
    cut: [f32; 4],
    fade: [f32; 2],
    grey: [f32; 2],
    finer_weight: f32,
    pad: f32,
}

impl PictureParams {
    /// A picture's whole textures, as they are.
    const PLAIN: PictureParams = PictureParams { cut: [0.0, 0.0, 1.0, 1.0], fade: [0.0; 2], grey: [0.0; 2], finer_weight: 0.0, pad: 0.0 };
}

/// Pictures drawn in one draw (`picture_quads`): the first one's place in the drawing order,
/// their textures (colours and shape) and their vertices.
struct PictureRun {
    order: u64,
    textures: (Retained<ProtocolObject<dyn MTLTexture>>, Retained<ProtocolObject<dyn MTLTexture>>),
    /// The model's colours; their weight is in `params`.
    finer: Option<Retained<ProtocolObject<dyn MTLTexture>>>,
    params: PictureParams,
    vertices: std::ops::Range<usize>,
}

/// At most this many pictures' textures, and scalers, are kept (all dropped past it): a
/// location's interface has a few hundred sprite frames at most.
const PORTRAITS_KEPT: usize = 512;

/// Letters ready to draw (`letter_vertices`): their vertices (6 a letter drawn), where each
/// letter's start in them (and the end, last), and the atlas they sample.
struct LetterVertices {
    buffer: Retained<ProtocolObject<dyn objc2_metal::MTLBuffer>>,
    starts: Vec<usize>,
    texture: Retained<ProtocolObject<dyn MTLTexture>>,
}

/// The replacement fonts' letters (render/fonts.rs) rasterized at the sizes drawn (window
/// pixels a game pixel: the frame's, the scaled panel's), packed in rows into a BGRA texture. Made anew when the pixel fonts are measured otherwise or when full (a new
/// texture: frames still on the GPU keep the old one; a window resized often fills it).
#[derive(Default)]
struct Atlas {
    texture: Option<Retained<ProtocolObject<dyn MTLTexture>>>,
    metrics: Vec<Option<crate::render::fonts::Metrics>>,
    /// Each letter's bitmap by font, code, size and narrowing (`fonts::pens`; their bits): its place in the texture (x, y)
    /// and the bitmap's measures (its pixels dropped); None for a letter with nothing to draw.
    letters: std::collections::HashMap<(u8, u8, u32, u32), Option<(usize, usize, crate::render::fonts::Bitmap)>>,
    /// The row being filled: its top, height and the next free column.
    row: (usize, usize, usize),
}

/// The atlas texture's size, each way.
const ATLAS_SIZE: usize = 2048;

/// MetalFX for the video layer: the scaler for the picture's and the rectangle's sizes, and its
/// output texture (reused: the window's queue runs its command buffers in order). `failed`:
/// MetalFX can't (said once); the picture is then drawn bilinear.
#[derive(Default)]
struct VideoUpscale {
    scaler: Option<crate::render::renderer::Upscaler>,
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
        assert!(width <= crate::game::widescreen::WIDEST as usize && pixels.len() == width * HEIGHT);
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

/// Where a video picture `width` wide showing `frame_rows` frame rows (`VideoPicture::shown_rows`;
/// 640 × 352 for the line-doubled cinematics) goes in a target of `target_width` ×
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
        // The same two for a layer of light, added or blended as a screen.
        let light = |factor: MTLBlendFactor, name: &str| {
            let descriptor = MTLRenderPipelineDescriptor::new();
            descriptor.setVertexFunction(Some(&vertex));
            descriptor.setFragmentFunction(Some(&*library.newFunctionWithName(&NSString::from_str(name)).ok_or(format!("no {name}"))?));
            // SAFETY: index 0 always exists; plain blend setters.
            unsafe {
                let a = descriptor.colorAttachments().objectAtIndexedSubscript(0);
                a.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
                a.setBlendingEnabled(true);
                a.setSourceRGBBlendFactor(MTLBlendFactor::One);
                a.setDestinationRGBBlendFactor(factor);
                a.setSourceAlphaBlendFactor(MTLBlendFactor::Zero);
                a.setDestinationAlphaBlendFactor(MTLBlendFactor::One);
            }
            device.newRenderPipelineStateWithDescriptor_error(&descriptor).map_err(|e| format!("no render pipeline: {e}"))
        };
        let both = |factor| Ok::<_, String>([light(factor, "fragment_smooth")?, light(factor, "fragment_upscale")?]);
        let light = [both(MTLBlendFactor::One)?, both(MTLBlendFactor::OneMinusSourceColor)?];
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
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_fade")).ok_or("no fragment_fade")?;
        descriptor.setFragmentFunction(Some(&fragment));
        let fade = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_dark")).ok_or("no fragment_dark")?;
        descriptor.setFragmentFunction(Some(&fragment));
        let dark = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let vertex = library.newFunctionWithName(&NSString::from_str("vertex_text")).ok_or("no vertex_text")?;
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_text")).ok_or("no fragment_text")?;
        descriptor.setVertexFunction(Some(&vertex));
        descriptor.setFragmentFunction(Some(&fragment));
        let text = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let fragment = library.newFunctionWithName(&NSString::from_str("fragment_picture")).ok_or("no fragment_picture")?;
        descriptor.setFragmentFunction(Some(&fragment));
        let picture = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| format!("no render pipeline: {e}"))?;
        let fade_texture = Self::texture(&device, MTLPixelFormat::B5G6R5Unorm, MTLTextureUsage::ShaderRead)?;
        let texture = Self::texture(&device, MTLPixelFormat::B5G6R5Unorm, MTLTextureUsage::ShaderRead)?;
        let layer_textures = std::cell::RefCell::new(LayerTextures::new(&device)?);
        let interface_textures = std::cell::RefCell::new(LayerTextures::new(&device)?);
        Ok(Gpu { device, queue, pipeline, smooth, upscale_filter, light, texture, layer, layer_textures, interface_textures, video, video_frame, upscale: Default::default(), overlay, overlay_texture: Default::default(), fade, fade_texture, dark, text, atlas: Default::default(), layer_letters: Default::default(), behind: Default::default(), layer_empty: Default::default(), picture, portraits: Default::default() })
    }

    /// A WIDEST × 480 texture in memory the CPU can also read and write (Apple GPUs share it).
    fn texture(
        device: &ProtocolObject<dyn MTLDevice>,
        format: MTLPixelFormat,
        usage: MTLTextureUsage,
    ) -> Result<Retained<ProtocolObject<dyn MTLTexture>>, String> {
        // SAFETY: plain descriptor setters.
        unsafe {
            let t = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, crate::game::widescreen::WIDEST as usize, HEIGHT, false);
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
        assert!(width <= crate::game::widescreen::WIDEST as usize && frame.len() == width * HEIGHT);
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

    /// Puts the original's picture (640 × 480 RGB 565) into the fade's texture (`set_fade`).
    fn upload_fade(&self, picture: &[u16]) {
        let width = crate::game::widescreen::NARROW as usize;
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width, height: HEIGHT, depth: 1 } };
        // SAFETY: the texture is WIDEST x 480 RGB 565, the picture 480 rows of 640 * 2 bytes.
        unsafe {
            self.fade_texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, std::ptr::NonNull::new(picture.as_ptr() as *mut _).unwrap(), width * 2);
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
    /// (`draw_video`; not with `--no-enhanced-videos`).
    /// `original`: `finished` is a frame of the original hardware look (`Frame::Original`).
    /// `letters`: the pixel fonts' letters drawn again over it all but the fade (`draw_letters`).
    #[allow(clippy::too_many_arguments)]
    fn draw(&self, target: &ProtocolObject<dyn MTLTexture>, finished: Option<(&ProtocolObject<dyn MTLTexture>, u64)>, original: bool, columns: Columns, layer: Option<usize>, interface: bool, letters: Option<&Shown>, video: Option<&VideoPicture>, fade: Option<Fade>) -> Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>> {
        if let (Some(video), None) = (video.filter(|_| !ORIGINAL_VIDEO_LINES.load(Ordering::Relaxed)), finished) {
            return self.draw_video(target, columns, video);
        }
        let (x, y, w, h) = fit_picture(columns.width as u32, target.width() as u32, target.height() as u32);
        // The wider frame behind it, where it reaches past this one at the same height (not in a
        // target of this one's own shape, such as a window or a save's picture).
        let behind = self.behind.borrow_mut().take().filter(|b| finished.is_some() && !original && b.columns.width > columns.width).and_then(|b| {
            let place = fit_picture(b.columns.width as u32, target.width() as u32, target.height() as u32);
            (place.1 == y && place.3 == h && place.2 > w).then_some((b, place))
        });
        // The whole number each game pixel is blown up by before the edges are smoothed, and the
        // share of the texture's width the frame uses (the shaders' `Params`).
        // The original hardware look's pixels are smaller than the game's at a raised resolution.
        let lines = finished.filter(|_| original).map_or(HEIGHT, |(t, _)| t.height());
        let prescale = ((w as f32 / columns.width as f32).min(h as f32 / HEIGHT as f32) * HEIGHT as f32 / lines as f32).floor().max(1.0);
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
        // The newest of the textures read: the game's queue signals them in order.
        let newest = finished.map(|(_, n)| n).max(fade.and_then(|(_, t)| t).map(|(_, n, _)| n)).max(behind.as_ref().map(|(b, _)| b.frame));
        if let (Some(frame), Ok(metal)) = (newest, metal()) {
            commands.encodeWaitForEvent_value(ProtocolObject::from_ref(&*metal.ready), frame);
        }
        let finished = finished.map(|(t, _)| t);
        // A twin smaller than the rectangle (render scale): bicubic, with its own parameters
        // (`UpscaleParams`: the share of the width used, the filter's C).
        let upscaled = !original && crate::render::scale::bicubic() && finished.is_some_and(|t| (t.height() as u32) < h);
        let params = if upscaled { [params[1], crate::render::scale::filter_c()] } else { params };
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass)?;
        encoder.setRenderPipelineState(match finished {
            Some(_) if upscaled => &self.upscale_filter,
            Some(_) if !original => &self.smooth,
            _ => &self.pipeline,
        });
        if let Some((b, (x, y, w, h))) = &behind {
            // Drawn as the frame itself is: made by the same path at the same height.
            let share = b.columns.width as f32 / b.columns.of as f32;
            let smaller = crate::render::scale::bicubic() && (b.texture.0.height() as u32) < *h;
            let params = if smaller { [share, crate::render::scale::filter_c()] } else { [prescale, share] };
            encoder.setRenderPipelineState(if smaller { &self.upscale_filter } else { &self.smooth });
            encoder.setViewport(MTLViewport { originX: *x as f64, originY: *y as f64, width: *w as f64, height: *h as f64, znear: 0.0, zfar: 1.0 });
            // SAFETY: as below, with the texture of the frame behind.
            unsafe {
                encoder.setFragmentTexture_atIndex(Some(&*b.texture.0), 0);
                encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&params).cast(), 8, 0);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            }
            encoder.setRenderPipelineState(match finished {
                Some(_) if upscaled => &self.upscale_filter,
                _ => &self.smooth,
            });
        }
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
        // The frame's letters and pictures, the panel layer at its place among them.
        let frame_place = (x as f32, y as f32, h as f32 / HEIGHT as f32);
        let panel_order = layer.and_then(|_| self.layer_letters.borrow().as_ref().map(|(_, order)| *order)).unwrap_or(u64::MAX);
        // The light drawn over them (`Light`) at its place too, scaled as the frame is.
        let share = columns.width as f32 / columns.of as f32;
        let draw_letters = |letters: &Shown, orders: std::ops::Range<u64>| {
            let mut from = orders.start;
            for light in letters.lights.iter().filter(|l| orders.contains(&l.order)) {
                self.draw_shown(&encoder, target, letters, frame_place, from..light.order);
                from = light.order;
                let params = if upscaled { [share, crate::render::scale::filter_c()] } else { [prescale, share] };
                encoder.setViewport(MTLViewport { originX: x as f64, originY: y as f64, width: w as f64, height: h as f64, znear: 0.0, zfar: 1.0 });
                encoder.setRenderPipelineState(&self.light[light.screen as usize][upscaled as usize]);
                // SAFETY: as the frame's own picture.
                unsafe {
                    encoder.setFragmentTexture_atIndex(Some(&*light.texture.0), 0);
                    encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&params).cast(), 8, 0);
                    encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
                }
            }
            self.draw_shown(&encoder, target, letters, frame_place, from..orders.end);
            encoder.setViewport(MTLViewport { originX: x as f64, originY: y as f64, width: w as f64, height: h as f64, znear: 0.0, zfar: 1.0 });
        };
        if let Some(letters) = letters.filter(|l| !l.is_empty()) {
            draw_letters(letters, 0..panel_order);
        }
        if let Some(width) = layer.filter(|_| !self.layer_empty.get()) {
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
        if let Some(width) = layer {
            // The panel's letters, scaled with it (frame width / width), bottom edges together.
            if let Some((panel, _)) = self.layer_letters.borrow().as_ref().filter(|(l, _)| !l.is_empty()) {
                let scale = h as f32 / HEIGHT as f32 * columns.width as f32 / width as f32;
                self.draw_shown(&encoder, target, panel, (x as f32, (y + h) as f32 - HEIGHT as f32 * scale, scale), 0..u64::MAX);
            }
            if let Some(letters) = letters.filter(|l| !l.is_empty()) {
                draw_letters(letters, panel_order..u64::MAX);
            }
        }
        if let Some((alpha, texture)) = fade {
            // The picture over it all (`set_fade`): the original's in the middle 640 / the frame's
            // width, black beside it, or a whole frame. In the picture's rectangle again: the letters are drawn
            // over the whole target, and after them the fade stretched the original's picture
            // across a full screen wider than 4:3. The original's covers the wider frame behind too:
            // over the inventory's 640 alone, the location beside it went black in one frame at the end.
            let (picture, of) = texture.map_or((&*self.fade_texture, Some(crate::game::widescreen::WIDEST as usize)), |(t, _, of)| (t, of));
            let narrow = crate::game::widescreen::NARROW as f32;
            let ((x, y, w, h), across) = match &behind {
                Some((b, place)) if of.is_some() => (*place, b.columns.width),
                _ => ((x, y, w, h), columns.width),
            };
            let (share, used) = of.map_or((1.0, 1.0), |of| (narrow / across as f32, narrow / of as f32));
            let params = [alpha, share, (h as f32 / picture.height() as f32).floor().max(1.0), used];
            encoder.setViewport(MTLViewport { originX: x as f64, originY: y as f64, width: w as f64, height: h as f64, znear: 0.0, zfar: 1.0 });
            encoder.setRenderPipelineState(&self.fade);
            // SAFETY: as above, with the fade's texture and its 16-byte `FadeParams`.
            unsafe {
                encoder.setFragmentTexture_atIndex(Some(picture), 0);
                encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&params).cast(), 16, 0);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            }
        }
        encoder.endEncoding();
        Some(commands)
    }

    /// Records darkening all of `target` by `dark` (`set_dark`) after what `draw` recorded.
    fn draw_dark(&self, commands: &ProtocolObject<dyn MTLCommandBuffer>, target: &ProtocolObject<dyn MTLTexture>, dark: f32) {
        if dark <= 0.0 {
            return;
        }
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: index 0 always exists; the target is a live texture.
        unsafe {
            let color = pass.colorAttachments().objectAtIndexedSubscript(0);
            color.setTexture(Some(target));
            color.setLoadAction(MTLLoadAction::Load);
            color.setStoreAction(MTLStoreAction::Store);
        }
        let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
        encoder.setRenderPipelineState(&self.dark);
        // SAFETY: buffer 0 is the shader's `dark` (4 bytes); 3 vertices make the triangle.
        unsafe {
            encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&dark).cast(), 4, 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.endEncoding();
    }

    /// What a picture shows drawn again (fonts.rs, `Shown`): its pictures and letters whose place
    /// in the game's drawing order (`pictures::next_order`) lies in `orders`, in that order. The
    /// pictures' vertices are in one buffer, each run of pictures with the same textures and no
    /// letter between them in one draw, and so each run of letters between two pictures.
    fn draw_shown(&self, encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>, target: &ProtocolObject<dyn MTLTexture>, shown: &Shown, place: (f32, f32, f32), orders: std::ops::Range<u64>) {
        let pictures: Vec<_> = shown.drawn().into_iter().filter(|p| orders.contains(&p.order)).collect();
        let chosen: Vec<usize> = (0..shown.letters.len()).filter(|&k| orders.contains(&shown.letter_order(k))).collect();
        if pictures.is_empty() && chosen.is_empty() {
            return;
        }
        let letters = if chosen.is_empty() { None } else { self.letter_vertices(shown, place) };
        // How many of the chosen letters come before `order`.
        let mut sorted: Vec<u64> = chosen.iter().map(|&k| shown.letter_order(k)).collect();
        sorted.sort_unstable();
        let before = |order: u64| sorted.partition_point(|&o| o < order);
        let quads = self.picture_quads(&pictures, place, before);
        // The chosen letters drawn before `order`, from `next` on, in runs of neighbours.
        let mut next = 0;
        let letters_before = |order: u64, next: &mut usize| {
            let Some(l) = &letters else { return };
            while *next < chosen.len() && shown.letter_order(chosen[*next]) < order {
                let start = chosen[*next];
                let mut end = start + 1;
                *next += 1;
                while *next < chosen.len() && chosen[*next] == end && shown.letter_order(end) < order {
                    end += 1;
                    *next += 1;
                }
                self.draw_letter_run(encoder, target, l, start..end);
            }
        };
        if let Some((buffer, runs)) = &quads {
            let size = [target.width() as f32, target.height() as f32];
            for run in runs {
                letters_before(run.order, &mut next);
                encoder.setRenderPipelineState(&self.picture);
                encoder.setViewport(MTLViewport { originX: 0.0, originY: 0.0, width: size[0] as f64, height: size[1] as f64, znear: 0.0, zfar: 1.0 });
                // SAFETY: buffer 0 is the shader's `TextVertex` array (8 floats each), buffer 1
                // its `size` (8 bytes), textures 0 to 2 the colours, the shape and the model's
                // colours, the fragments' buffer 0 the shader's `PictureParams`; 6 vertices a
                // rectangle.
                unsafe {
                    encoder.setVertexBuffer_offset_atIndex(Some(buffer), 0, 0);
                    encoder.setVertexBytes_length_atIndex(std::ptr::NonNull::from(&size).cast(), 8, 1);
                    encoder.setFragmentTexture_atIndex(Some(&run.textures.0), 0);
                    encoder.setFragmentTexture_atIndex(Some(&run.textures.1), 1);
                    encoder.setFragmentTexture_atIndex(Some(run.finer.as_ref().unwrap_or(&run.textures.0)), 2);
                    encoder.setFragmentBytes_length_atIndex(std::ptr::NonNull::from(&run.params).cast(), std::mem::size_of::<PictureParams>(), 0);
                    encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, run.vertices.start, run.vertices.len());
                }
            }
        }
        letters_before(u64::MAX, &mut next);
    }

    /// `pictures` (render/pictures.rs, in the drawing order) as the window draws them: their
    /// picture's corner at `x`, `y` and `scale` window pixels a pixel of it; each look upscaled to
    /// the whole pixels its frame covers and drawn onto them one to one, the part within the clip
    /// by texture coordinates; a fill in its colour from a white texel. One buffer of vertices (6
    /// a picture) and the runs to draw from it: pictures with the same textures and as many
    /// letters before them (`letters_before`) in one. None with nothing to draw.
    fn picture_quads(&self, pictures: &[crate::render::pictures::Picture], (x, y, scale): (f32, f32, f32), letters_before: impl Fn(u64) -> usize) -> Option<(Retained<ProtocolObject<dyn objc2_metal::MTLBuffer>>, Vec<PictureRun>)> {
        let mut vertices: Vec<[f32; 8]> = Vec::with_capacity(pictures.len() * 6);
        let mut runs: Vec<(PictureRun, usize)> = Vec::new();
        for p in pictures {
            let Some(r) = p.rect() else { continue };
            let t = p.tint;
            let (mut finer, mut params) = (None, PictureParams::PLAIN);
            let (textures, quad) = match &p.look {
                None => {
                    let at = |gx: i32, gy: i32| ((x + gx as f32 * scale).round(), (y + gy as f32 * scale).round());
                    let ((x0, y0), (x1, y1)) = (at(r[0], r[1]), at(r[2], r[3]));
                    (self.white()?, [[x0, y0, 0.5, 0.5], [x1, y0, 0.5, 0.5], [x0, y1, 0.5, 0.5], [x1, y1, 0.5, 0.5]])
                }
                Some(look) => {
                    let (w, h) = (look.frame.width, look.frame.height);
                    let out = (((w as f32 * scale).round() as usize).max(1), ((h as f32 * scale).round() as usize).max(1));
                    // Its textures are the whole picture's it is a part of, upscaled so that the part covers `out`.
                    let cut = look.cut_at(out);
                    let (drawn, size, from) = cut.map_or((look, out, (0, 0)), |c| {
                        let (size, from) = c.placed(out);
                        (&c.whole, size, from)
                    });
                    let Some(textures) = self.textures(drawn, size) else { continue };
                    let share = |px: f32, py: f32| [(from.0 as f32 + px) / size.0 as f32, (from.1 as f32 + py) / size.1 as f32];
                    if let Some(c) = cut {
                        let ([u, v], fade) = (share(0.0, 0.0), if c.fade { crate::render::pictures::FADE } else { 0.0 });
                        params.cut = [u, v, out.0 as f32 / size.0 as f32, out.1 as f32 / size.1 as f32];
                        params.fade = [fade, fade * w as f32 / h as f32];
                        params.grey = c.grey.unwrap_or_default();
                    }
                    if let Some((texture, weight)) = Self::finer(drawn, size) {
                        (finer, params.finer_weight) = (Some(texture), weight);
                    }
                    // The frame's corner on whole pixels, a frame column or row's edge there.
                    let (fx, fy) = (p.x - p.part[0], p.y - p.part[1]);
                    let (left, top) = ((x + fx as f32 * scale).round(), (y + fy as f32 * scale).round());
                    let edge = |c: i32, n: usize, of: usize| ((c.clamp(0, n as i32) as usize * of + n / 2) / n) as f32;
                    let corner = |gx: i32, gy: i32| {
                        let (px, py) = (edge(gx - fx, w, out.0), edge(gy - fy, h, out.1));
                        let [u, v] = share(px, py);
                        [left + px, top + py, u, v]
                    };
                    (textures, [corner(r[0], r[1]), corner(r[2], r[1]), corner(r[0], r[3]), corner(r[2], r[3])])
                }
            };
            let [a, b, c, d] = quad.map(|[vx, vy, u, v]| [vx, vy, u, v, t[0], t[1], t[2], t[3]]);
            let start = vertices.len();
            vertices.extend_from_slice(&[a, b, c, b, d, c]);
            let letters = letters_before(p.order);
            match runs.last_mut() {
                Some((run, l)) if *l == letters && Retained::as_ptr(&run.textures.0) == Retained::as_ptr(&textures.0) && Retained::as_ptr(&run.textures.1) == Retained::as_ptr(&textures.1) && run.finer.is_some() == finer.is_some() && run.params == params => run.vertices.end = vertices.len(),
                _ => runs.push((PictureRun { order: p.order, textures, finer, params, vertices: start..vertices.len() }, letters)),
            }
        }
        if vertices.is_empty() {
            return None;
        }
        let bytes = vertices.len() * std::mem::size_of::<[f32; 8]>();
        // SAFETY: the buffer is made from the vertices' bytes (shared storage, copied now).
        let buffer = unsafe { self.device.newBufferWithBytes_length_options(std::ptr::NonNull::new(vertices.as_ptr() as *mut _).unwrap(), bytes, objc2_metal::MTLResourceOptions::MTLResourceStorageModeShared) }?;
        Some((buffer, runs.into_iter().map(|(run, _)| run).collect()))
    }

    /// A 1 × 1 white texture as a fill's colours and shape (`picture_quads`), made once.
    fn white(&self) -> Option<(Retained<ProtocolObject<dyn MTLTexture>>, Retained<ProtocolObject<dyn MTLTexture>>)> {
        let mut cache = self.portraits.borrow_mut();
        if cache.white.is_none() {
            let t = crate::render::renderer::shared_texture(&self.device, 1, 1, MTLTextureUsage::ShaderRead).ok()?;
            let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: 1, height: 1, depth: 1 } };
            // SAFETY: one BGRA pixel into the whole 1 × 1 texture; no command buffer reads it yet.
            unsafe { t.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, std::ptr::NonNull::new([255u8; 4].as_ptr() as *mut _).unwrap(), 4) };
            cache.white = Some(t);
        }
        cache.white.clone().map(|t| (t.clone(), t))
    }

    /// A look's textures at `out` pixels (`Portraits`) from its frame or its finer one (`source`,
    /// averaged down first where it has more pixels: MetalFX only enlarges), made at its first drawing at that size: its colours and its shape,
    /// upscaled by MetalFX on the window's queue before the frame's command buffer (with
    /// `--log-bridge` or `--log-frame-timing`, a line each); with its first pass off as crisp blocks (`Look::sharp`).
    fn textures(&self, look: &crate::render::pictures::Look, out: (usize, usize)) -> Option<(Retained<ProtocolObject<dyn MTLTexture>>, Retained<ProtocolObject<dyn MTLTexture>>)> {
        let mut cache = self.portraits.borrow_mut();
        let key = (look.key ^ look.sharp as u64, out.0, out.1);
        if let Some(made) = cache.textures.get(&key) {
            return made.clone();
        }
        if cache.textures.len() >= PORTRAITS_KEPT {
            cache.textures.clear();
        }
        if cache.scalers.len() >= PORTRAITS_KEPT {
            cache.scalers.clear();
        }
        let ((mut w, mut h), (mut colour, mut shape)) = look.source(out);
        if out.0 < w || out.1 < h {
            (colour, shape) = crate::render::pictures::resized(&colour, &shape, (w, h), out);
            (w, h) = out;
        }
        let blocks = (look.sharp && out != (w, h)).then(|| crate::render::pictures::resized(&colour, &shape, (w, h), out));
        let upload = |bytes: &[u8], (w, h): (usize, usize), usage| {
            let t = crate::render::renderer::shared_texture(&self.device, w, h, usage).ok()?;
            let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
            // SAFETY: the region is the whole texture, the bytes `h` rows of `w` × 4; no command
            // buffer reads it yet.
            unsafe { t.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, std::ptr::NonNull::new(bytes.as_ptr() as *mut _).unwrap(), w * 4) };
            Some(t)
        };
        let blocks = blocks.and_then(|(colour, shape)| upload(&colour, out, MTLTextureUsage::ShaderRead).zip(upload(&shape, out, MTLTextureUsage::ShaderRead)));
        if blocks.is_some() && look.by_model.is_none() {
            cache.textures.insert(key, blocks.clone());
            return blocks;
        }
        // Drawn at the frame's own size, there is nothing to upscale.
        let scaler = cache.scalers.entry(((w, h), out)).or_insert_with(|| {
            if out == (w, h) {
                return None;
            }
            let made = crate::render::renderer::Upscaler::new(&self.device, (w as u32, h as u32), (out.0 as u32, out.1 as u32));
            made.map_err(|e| eprintln!("gorky17: warning: pictures {w}x{h} drawn at {}x{} without MetalFX: {e}", out.0, out.1)).ok()
        });
        let usage = scaler.as_ref().map_or(MTLTextureUsage::ShaderRead, |s| s.input_usage);
        let made = upload(&colour, (w, h), usage).zip(upload(&shape, (w, h), usage)).map(|(colour, shape)| {
            let upscaled = scaler.as_ref().and_then(|scaler| {
                let output = || crate::render::renderer::private_texture(&self.device, out.0, out.1, scaler.output_usage, false).ok();
                let (colour_out, shape_out) = (output()?, output()?);
                let commands = self.queue.commandBuffer()?;
                scaler.encode_into(&commands, &colour, &colour_out);
                scaler.encode_into(&commands, &shape, &shape_out);
                commands.commit();
                if crate::state().log_bridge || crate::state().log_frame_timing {
                    eprintln!("gorky17: picture upscaled: {w}x{h} to {}x{}", out.0, out.1);
                }
                Some((colour_out, shape_out))
            });
            upscaled.unwrap_or((colour, shape))
        });
        // The model gives no shape: MetalFX's stays.
        let made = match blocks {
            Some((colour, _)) => made.map(|(_, shape)| (colour, shape)),
            None => made,
        };
        cache.textures.insert(key, made.clone());
        made
    }

    /// The model's picture of a look drawn enlarged at `out` pixels, and its weight, once it is there: asked for at its first drawing.
    fn finer(look: &crate::render::pictures::Look, out: (usize, usize)) -> Option<(Retained<ProtocolObject<dyn MTLTexture>>, f32)> {
        let kind = look.by_model.filter(|k| crate::render::upscale_model::on(*k))?;
        let size = look.source_size(out);
        if out.0 <= size.0 || out.1 <= size.1 {
            return None;
        }
        let mut all = FINER.lock().unwrap_or_else(|e| e.into_inner());
        if all.len() >= PORTRAITS_KEPT {
            all.clear();
        }
        let asked = all.entry((look.key, size)).or_insert_with(|| {
            finer::ask(kind, crate::render::upscale_model::every_picture::SMALL_PICTURE.into(), Source { picture: Arc::new(look.model_source(out).1), size, part: None }, 0)
        });
        asked.as_ref()?.now().map(|(t, weight)| (t.clone(), weight))
    }

    /// The pixel fonts' letters drawn again (render/fonts.rs), as the window draws them: their
    /// picture's corner at `x`, `y` and `scale` window pixels a pixel of it; each from the atlas
    /// onto whole pixels, cut to its clip rectangle, in its colour. One buffer of vertices, each
    /// letter's range in it, and the atlas; None with nothing to draw.
    fn letter_vertices(&self, letters: &Shown, (x, y, scale): (f32, f32, f32)) -> Option<LetterVertices> {
        use crate::render::fonts;
        let mut atlas = self.atlas.borrow_mut();
        let metrics: Vec<_> = (0..crate::render::fonts::FONTS).map(fonts::metrics).collect();
        if atlas.texture.is_none() || atlas.metrics != metrics {
            *atlas = Atlas { metrics, ..Atlas::default() };
        }
        let mut vertices: Vec<[f32; 8]> = Vec::with_capacity(letters.letters.len() * 6);
        let mut starts = Vec::with_capacity(letters.letters.len() + 1);
        let pens = fonts::pens(&letters.letters);
        for (l, pen) in letters.letters.iter().zip(pens) {
            starts.push(vertices.len());
            let Some((pen, narrow)) = pen else { continue };
            let Some(Some((ax, ay, bitmap))) = self.atlas_letter(&mut atlas, l, scale, narrow) else { continue };
            let Some(p) = fonts::place(l, pen, x, y, scale, bitmap) else { continue };
            // The bitmap's rectangle in the window, cut to the clip.
            let (x0, y0) = (p.x.max(p.clip[0]), p.y.max(p.clip[1]));
            let (x1, y1) = ((p.x + bitmap.width as i32).min(p.clip[2]), (p.y + bitmap.height as i32).min(p.clip[3]));
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let (u0, v0) = ((*ax as i32 + x0 - p.x) as f32, (*ay as i32 + y0 - p.y) as f32);
            let (u1, v1) = (u0 + (x1 - x0) as f32, v0 + (y1 - y0) as f32);
            // The atlas holds white (or a bevel's shades) for the letter's colour to tint.
            let c = l.colour;
            let colour = [((c >> 11) & 31) as f32 / 31.0, ((c >> 5) & 63) as f32 / 63.0, (c & 31) as f32 / 31.0, 1.0];
            let corner = |px: i32, py: i32, u: f32, v: f32| [px as f32, py as f32, u, v, colour[0], colour[1], colour[2], colour[3]];
            let (a, b, cc, d) = (corner(x0, y0, u0, v0), corner(x1, y0, u1, v0), corner(x0, y1, u0, v1), corner(x1, y1, u1, v1));
            vertices.extend_from_slice(&[a, b, cc, b, d, cc]);
        }
        starts.push(vertices.len());
        let texture = atlas.texture.clone()?;
        if vertices.is_empty() {
            return None;
        }
        let bytes = vertices.len() * std::mem::size_of::<[f32; 8]>();
        // SAFETY: the buffer is made from the vertices' bytes (shared storage, copied now).
        let buffer = unsafe { self.device.newBufferWithBytes_length_options(std::ptr::NonNull::new(vertices.as_ptr() as *mut _).unwrap(), bytes, objc2_metal::MTLResourceOptions::MTLResourceStorageModeShared) }?;
        Some(LetterVertices { buffer, starts, texture })
    }

    /// Letters `range` of `letters` (`letter_vertices`).
    fn draw_letter_run(&self, encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>, target: &ProtocolObject<dyn MTLTexture>, letters: &LetterVertices, range: std::ops::Range<usize>) {
        let (first, end) = (letters.starts[range.start], letters.starts[range.end]);
        if end <= first {
            return;
        }
        let size = [target.width() as f32, target.height() as f32];
        encoder.setRenderPipelineState(&self.text);
        encoder.setViewport(MTLViewport { originX: 0.0, originY: 0.0, width: size[0] as f64, height: size[1] as f64, znear: 0.0, zfar: 1.0 });
        // SAFETY: buffer 0 is the shader's `TextVertex` array (8 floats each), buffer 1 its
        // `size` (8 bytes), texture 0 the atlas; 6 vertices a letter.
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&letters.buffer), 0, 0);
            encoder.setVertexBytes_length_atIndex(std::ptr::NonNull::from(&size).cast(), 8, 1);
            encoder.setFragmentTexture_atIndex(Some(&letters.texture), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, first, end - first);
        }
    }

    /// Letter `l`'s place in the atlas and its bitmap's measures, rasterized and packed at its
    /// first use (None inside: nothing to draw); None when the atlas is full (made anew at the
    /// next frame).
    fn atlas_letter<'a>(&self, atlas: &'a mut Atlas, l: &crate::render::fonts::Letter, scale: f32, narrow: f32) -> Option<&'a Option<(usize, usize, crate::render::fonts::Bitmap)>> {
        let key = (l.font, l.code, scale.to_bits(), narrow.to_bits());
        if !atlas.letters.contains_key(&key) {
            let bitmap = crate::render::fonts::bitmap(l, scale, narrow);
            let placed = match bitmap {
                None => None,
                Some(mut b) => {
                    let (top, height, mut column) = atlas.row;
                    let (mut top, mut height) = (top, height);
                    if column + b.width > ATLAS_SIZE {
                        (top, height, column) = (top + height + 1, 0, 0);
                    }
                    if top + b.height > ATLAS_SIZE || b.width > ATLAS_SIZE {
                        // Full: made anew next frame.
                        atlas.metrics.clear();
                        return None;
                    }
                    let texture = match &atlas.texture {
                        Some(t) => t.clone(),
                        None => {
                            // SAFETY: plain descriptor setters.
                            let t = unsafe {
                                let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::BGRA8Unorm, ATLAS_SIZE, ATLAS_SIZE, false);
                                d.setUsage(MTLTextureUsage::ShaderRead);
                                d.setStorageMode(MTLStorageMode::Shared);
                                self.device.newTextureWithDescriptor(&d)?
                            };
                            atlas.texture = Some(t.clone());
                            t
                        }
                    };
                    let region = MTLRegion { origin: MTLOrigin { x: column, y: top, z: 0 }, size: MTLSize { width: b.width, height: b.height, depth: 1 } };
                    // SAFETY: the region lies in the texture (checked above), the pixels are
                    // `height` rows of `width` × 4 bytes; no frame on the GPU reads this part yet.
                    unsafe { texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, std::ptr::NonNull::new(b.bgra.as_mut_ptr() as *mut _).unwrap(), b.width * 4) };
                    atlas.row = (top, height.max(b.height), column + b.width + 1);
                    b.bgra = Vec::new();
                    Some((column, top, b))
                }
            };
            atlas.letters.insert(key, placed);
        }
        atlas.letters.get(&key)
    }

    /// The fps overlay (fps_overlay.rs) into `target`'s top right corner, in a render pass of
    /// its own after the frame's in `commands`; nothing while it is off. Its pixels are blown up
    /// by a whole number that grows with the drawable's height.
    fn draw_overlay(&self, commands: &ProtocolObject<dyn MTLCommandBuffer>, target: &ProtocolObject<dyn MTLTexture>) {
        if !crate::testing::fps_overlay::enabled() {
            return;
        }
        let generation = self.overlay_texture.borrow().0;
        if let Some((generation, pixels, w, h)) = crate::testing::fps_overlay::picture_since(generation) {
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
        let (x, y, w, h) = fit_video(video.width, video.shown_rows(), tw, th);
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
            match crate::render::renderer::Upscaler::new(&self.device, input_size, size) {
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
        // Where the frame's rows below the video start (past those of it left out).
        let bottom = y as f32 + video.frame_rows() as f32 * scale;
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
        // The caption's letters where the frame's rows under the video are drawn (lifted with
        // them when the screen has no room below the video).
        if let Some(caption) = video.caption.as_ref().filter(|c| !c.is_empty()) {
            let origin = (x as f32 - video.left as f32 * scale, y as f32 - video.top as f32 * scale - lift);
            self.draw_shown(&encoder, target, caption, (origin.0, origin.1, scale), 0..u64::MAX);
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
        self.render_offscreen_overlay(width, height, frame_width, layer, video, None, None, None, false, None, 0.0)
    }

    /// The same, with the fps overlay's picture (`set_overlay`) over it if `overlay`; `twin`: a
    /// Direct3D twin (its texture and the game pixels it covers across) shown as the window
    /// would, and `interface` the frame's interface layer over it (`save_shown`).
    #[allow(clippy::too_many_arguments)]
    fn render_offscreen_overlay(&self, width: usize, height: usize, frame_width: usize, layer: Option<usize>, video: Option<&VideoPicture>, twin: Option<(&ProtocolObject<dyn MTLTexture>, usize)>, interface: Option<&[u32]>, letters: Option<&Shown>, overlay: bool, fade: Option<Fade>, dark: f32) -> Result<Vec<u8>, String> {
        let columns = Columns { width: frame_width, of: twin.map_or(crate::game::widescreen::WIDEST as usize, |(_, of)| of) };
        if let Some(pixels) = interface {
            self.upload_interface(pixels);
        }
        self.render_with(width, height, |target| {
            let commands = self.draw(target, twin.map(|(t, _)| (t, 0)), false, columns, layer, interface.is_some(), letters, video, fade)?;
            self.draw_dark(&commands, target, dark);
            if overlay {
                self.draw_overlay_picture(&commands, target);
            }
            Some(commands)
        })
    }

    /// What `draw` records into a `width` × `height` picture, as BGRA pixels.
    fn render_with(&self, width: usize, height: usize, draw: impl FnOnce(&ProtocolObject<dyn MTLTexture>) -> Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>>) -> Result<Vec<u8>, String> {
        // SAFETY: plain descriptor setters.
        let target = unsafe {
            let t = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::BGRA8Unorm, width, height, false);
            t.setUsage(MTLTextureUsage::RenderTarget);
            t.setStorageMode(MTLStorageMode::Shared);
            self.device.newTextureWithDescriptor(&t).ok_or("no texture")?
        };
        let commands = draw(&target).ok_or("cannot record the drawing")?;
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
    refreshes: Option<crate::platform::mac::vsync::Link>,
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
            // Every pixel we draw is opaque: the window server need not blend the layer with
            // what lies behind it, and in full screen it can show the frames directly.
            layer.setOpaque(true);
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
            crate::testing::light_picture::lower_priority();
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
            // During a hold it wakes by itself for the next picture.
            use std::sync::mpsc::RecvTimeoutError;
            let next = || {
                let step = HOLD.lock().unwrap().as_ref().map(|h| h.step);
                match step {
                    Some(step) => !matches!(woken.recv_timeout(step), Err(RecvTimeoutError::Disconnected)),
                    None => woken.recv().is_ok(),
                }
            };
            while next() {
                let began = std::time::Instant::now();
                // The drawable and the encoders go when the frame is done (autorelease.rs).
                let changed = objc2::rc::autoreleasepool(|_| presenter.present());
                crate::testing::pacing::present(began.elapsed());
                if changed {
                    // A frame of another width (widescreen.rs: the location in full screen) sits
                    // elsewhere in the window, at another scale: the cursor follows.
                    crate::platform::mac::window::request(crate::platform::mac::window::Request::FrameWidthChanged);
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
        self.refreshes = crate::platform::mac::vsync::Link::start(appkit.ns_view.as_ptr() as *mut objc2::runtime::AnyObject);
    }

    /// Matches the drawable to the window's size in pixels (Retina: twice the points).
    pub fn resize(&self, window: &Window) {
        let size = window.inner_size();
        let (_, _, w, h) = fit(size.width, size.height);
        PICTURE_WIDTH.store(w, Ordering::Relaxed);
        PICTURE_HEIGHT.store(h, Ordering::Relaxed);
        PICTURE_FOR.store(shown_width(), Ordering::Relaxed);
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
        let waiting = FRAME.lock().unwrap().take();
        let Some((frame, fade, dark, held)) = waiting else {
            self.present_held();
            return false;
        };
        if held {
            self.skip(frame, fade);
            self.present_held();
            return false;
        }
        let original = matches!(frame, Frame::Original(..));
        *self.gpu.behind.borrow_mut() = match &frame {
            Frame::Texture(.., behind) => behind.clone(),
            _ => None,
        };
        let (finished, columns, layer, interface, video, letters) = match frame {
            Frame::Picture(picture, width, layer, video, shown) => {
                self.gpu.upload_sized(&picture, width);
                (None, Columns { width, of: crate::game::widescreen::WIDEST as usize }, layer, None, video, shown)
            }
            Frame::Texture(t, n, columns, layer, interface, letters, _) => (Some((t.0, n)), columns, layer, interface, None, Some(letters)),
            Frame::Original(t, n, columns) => (Some((t.0, n)), columns, None, None, None, None),
        };
        let interface = interface.map(|pixels| self.gpu.upload_interface(&pixels)).is_some();
        let fade = fade.map(|(picture, alpha)| match picture {
            FadePicture::Memory(picture) => {
                self.gpu.upload_fade(&picture);
                (alpha, None)
            }
            FadePicture::Texture(t, n, of) => (alpha, Some((t.0, n, Some(of)))),
            FadePicture::Frame(t) => (alpha, Some((t.0, 0, None))),
        });
        let layer = layer.filter(|l| l.frame_width == columns.width).map(|l| {
            if !l.pixels.is_empty() {
                self.gpu.upload_layer(&l.pixels, l.width);
            }
            self.gpu.layer_empty.set(l.pixels.is_empty());
            *self.gpu.layer_letters.borrow_mut() = Some((l.letters.clone(), l.order));
            l.width
        });
        let changed = SHOWN_WIDTH.swap(columns.width as u32, Ordering::Relaxed) != columns.width as u32;
        if finished.is_some() && !original {
            Self::size_for(columns);
        }
        let number = finished.as_ref().map(|(_, n)| *n).max(fade.as_ref().and_then(|(_, t)| t.as_ref()).map(|(_, n, _)| *n));
        let asked = std::time::Instant::now();
        // A light background run draws nothing into its hidden window.
        // SAFETY: nextDrawable may return None (window hidden or busy): skip the frame then.
        let drawable = if crate::testing::light_picture::on() { None } else { unsafe { self.layer.nextDrawable() } };
        crate::testing::pacing::drawable(asked.elapsed());
        let commands = drawable.and_then(|drawable| {
            // `--log-pacing`: whether the window server showed it or replaced it unseen.
            if crate::testing::pacing::enabled() {
                let handler = block2::RcBlock::new(|d: std::ptr::NonNull<ProtocolObject<dyn MTLDrawable>>| {
                    // SAFETY: Metal hands the handler the live drawable it presented (or not).
                    crate::testing::pacing::presented(unsafe { d.as_ref().presentedTime() } > 0.0);
                });
                // SAFETY: the block is copied by Metal and runs once, after presentation.
                unsafe { drawable.addPresentedHandler(&*handler as *const _ as *mut _) };
            }
            // SAFETY: the drawable's texture is valid for this frame.
            let target = unsafe { drawable.texture() };
            let commands = self.gpu.draw(&target, finished.as_ref().map(|(t, n)| (&**t, *n)), original, columns, layer, interface, letters.as_deref(), video.as_ref(), fade.as_ref().map(|(alpha, t)| (*alpha, t.as_ref().map(|(t, n, of)| (&**t, *n, *of)))))?;
            self.gpu.draw_dark(&commands, &target, dark);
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
                crate::render::upscale_model::headroom::window_committed(n);
            }
            commands.commit();
            if presented && crate::testing::fps_overlay::enabled() {
                self.timing.push(commands);
            }
        }
        self.count_gpu();
        changed
    }

    /// Sizes the Direct3D path's drawing for frames of `columns`.
    fn size_for(columns: Columns) {
        if PICTURE_FOR.swap(columns.width as u32, Ordering::Relaxed) != columns.width as u32 {
            // The rectangle of the Direct3D path's frames in the window changes shape (it sizes
            // its drawing from it). Only its own frames count: the 640 pictures of the original's
            // look (render/original_look.rs) or a video between wide frames left the rectangle of
            // a 640 frame behind, and the first wide frame after them made the twins anew at
            // that size, the next one again at their own.
            let d = DRAWABLE.load(Ordering::Relaxed);
            let (_, _, w, h) = fit_picture(columns.width as u32, (d >> 32) as u32, d as u32);
            PICTURE_WIDTH.store(w, Ordering::Relaxed);
            PICTURE_HEIGHT.store(h, Ordering::Relaxed);
        }
    }

    /// A frame that came during a hold: not shown, its textures given back to the game, and the
    /// drawing sized for the ones after it, so that happens under the held picture too.
    fn skip(&mut self, frame: Frame, fade: Option<(FadePicture, f32)>) {
        let of_frame = match &frame {
            Frame::Picture(..) => None,
            Frame::Texture(_, n, columns, ..) => {
                Self::size_for(*columns);
                Some(*n)
            }
            Frame::Original(_, n, _) => Some(*n),
        };
        let of_fade = match &fade {
            Some((FadePicture::Texture(_, n, _), _)) => Some(*n),
            _ => None,
        };
        if let (Some(n), Ok(metal), Some(commands)) = (of_frame.max(of_fade), metal(), self.gpu.queue.commandBuffer()) {
            commands.encodeSignalEvent_value(ProtocolObject::from_ref(&*metal.done), n);
            commands.commit();
        }
    }

    /// Shows the picture whose turn it is in a hold (`hold`), if one is on.
    fn present_held(&mut self) {
        let shown = {
            let mut hold = HOLD.lock().unwrap();
            let Some(h) = hold.as_mut().filter(|h| h.since.elapsed() < LONGEST_HOLD) else { return };
            let turn = (h.since.elapsed().as_nanos() / h.step.as_nanos().max(1)) as usize;
            let picture = &h.pictures[(h.first + turn) % h.pictures.len()];
            self.gpu.upload_sized(&picture.picture, WIDTH);
            let now = Instant::now();
            h.count += 1;
            h.longest = h.longest.max(now - h.last);
            h.last = now;
            picture.shown.clone()
        };
        // SAFETY: as in `present`.
        let Some(drawable) = (unsafe { self.layer.nextDrawable() }) else { return };
        // SAFETY: the drawable's texture is valid for this frame.
        let target = unsafe { drawable.texture() };
        let columns = Columns { width: WIDTH, of: crate::game::widescreen::WIDEST as usize };
        let Some(commands) = self.gpu.draw(&target, None, false, columns, None, false, shown.as_deref(), None, None) else { return };
        self.gpu.draw_overlay(&commands, &target);
        commands.presentDrawable(ProtocolObject::from_ref(&*drawable));
        commands.commit();
    }

    /// The fps overlay: the GPU time of the window's command buffers finished so far
    /// (fps_overlay.rs, `window_gpu`).
    fn count_gpu(&mut self) {
        let timing = &mut self.timing;
        if !crate::testing::fps_overlay::enabled() {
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
        crate::testing::fps_overlay::window_gpu(&spans);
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

    /// The switch between the looks (`set_fade`): the original's picture over a wide frame at
    /// half opacity, in the frame's middle 640 columns, the frame darkened by half beside it.
    #[test]
    fn the_looks_fade_over_the_middle_with_black_beside() {
        let gpu = Gpu::new().expect("Metal");
        gpu.upload_sized(&vec![0x07e0u16; 854 * HEIGHT], 854); // green
        gpu.upload_fade(&vec![0xf800u16; WIDTH * HEIGHT]); // red
        let (w, h) = (854usize, 480usize);
        let p = gpu.render_offscreen_overlay(w, h, 854, None, None, None, None, None, false, Some((0.5, None)), 0.0).expect("render");
        let rgb = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            (p[i + 2], p[i + 1], p[i])
        };
        let near = |a: (u8, u8, u8), b: (u8, u8, u8)| [(a.0, b.0), (a.1, b.1), (a.2, b.2)].iter().all(|&(x, y)| x.abs_diff(y) <= 2);
        assert!(near(rgb(427, 240), (128, 128, 0)), "middle: red over green, half each: {:?}", rgb(427, 240));
        assert!(near(rgb(50, 240), (0, 128, 0)), "beside: green half black: {:?}", rgb(50, 240));
        assert!(near(rgb(800, 240), (0, 128, 0)), "and on the right: {:?}", rgb(800, 240));
        assert!(near(rgb(110, 240), (128, 128, 0)), "the middle starts at 107: {:?}", rgb(110, 240));
    }

    /// A frame shown darkened (`set_dark`): every pixel by the same share, black at 1.
    #[test]
    fn a_dark_frame_is_darkened_everywhere() {
        let gpu = Gpu::new().expect("Metal");
        gpu.upload_sized(&vec![0xffffu16; 854 * HEIGHT], 854);
        for (dark, value) in [(0.0, 255u8), (0.25, 191), (1.0, 0)] {
            let p = gpu.render_offscreen_overlay(854, 480, 854, None, None, None, None, None, false, None, dark).expect("render");
            assert!(p.chunks_exact(4).all(|c| c[..3].iter().all(|v| v.abs_diff(value) <= 1)), "dark {dark}: {:?}", &p[..4]);
        }
    }

    /// The original hardware look's texture (1.25 times the game's size, 960 game pixels across,
    /// of which the frame has 640: red, blue beyond, one white pixel), as the frame and faded
    /// over a wide one: its 640 columns fill their place, none beyond show, its pixels are blocks.
    /// Faded as a whole frame, all its columns show.
    #[test]
    fn the_hardware_looks_texture_shows_its_640_columns() {
        let gpu = Gpu::new().expect("Metal");
        let (tw, th) = (1200usize, 600usize);
        let mut texels: Vec<u32> = (0..tw * th).map(|i| if i % tw < 800 { 0xffff_0000 } else { 0xff00_00ff }).collect();
        texels[100 * tw + 200] = 0xffff_ffff;
        let texture = new_texture(&gpu.device, MTLPixelFormat::BGRA8Unorm, tw, th, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).expect("texture");
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: tw, height: th, depth: 1 } };
        // SAFETY: a tw x th BGRA texture and as many texels.
        unsafe { texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, std::ptr::NonNull::new(texels.as_ptr() as *mut _).unwrap(), tw * 4) };
        let pixel = |p: &[u8], w: usize, x: usize, y: usize| (p[(y * w + x) * 4 + 2], p[(y * w + x) * 4 + 1], p[(y * w + x) * 4]);
        // Alone, twice its size: 1600 x 1200.
        let columns = Columns { width: WIDTH, of: 960 };
        let p = gpu.render_with(1600, 1200, |t| gpu.draw(t, Some((&*texture, 0)), true, columns, None, false, None, None, None)).expect("render");
        for (x, y) in [(0, 0), (1599, 0), (1599, 1199), (399, 200), (402, 200)] {
            assert_eq!(pixel(&p, 1600, x, y), (255, 0, 0), "red at {x},{y}");
        }
        for (x, y) in [(400, 200), (401, 201)] {
            assert_eq!(pixel(&p, 1600, x, y), (255, 255, 255), "the white pixel is a 2 x 2 block at {x},{y}");
        }
        // Over a green 854 frame at half opacity.
        gpu.upload_sized(&vec![0x07e0u16; 854 * HEIGHT], 854);
        let wide = Columns { width: 854, of: crate::game::widescreen::WIDEST as usize };
        let p = gpu.render_with(854, 480, |t| gpu.draw(t, None, false, wide, None, false, None, None, Some((0.5, Some((&*texture, 0, Some(960))))))).expect("render");
        for (x, middle) in [(50, false), (110, true), (744, true), (800, false)] {
            let (r, g, b) = pixel(&p, 854, x, 240);
            assert!(r.abs_diff(if middle { 128 } else { 0 }) <= 2 && g.abs_diff(128) <= 2 && b <= 2, "at {x}: {r} {g} {b}");
        }
        // As a whole frame (`FadePicture::Frame`): all of it across the frame, red for two thirds.
        let p = gpu.render_with(854, 480, |t| gpu.draw(t, None, false, wide, None, false, None, None, Some((0.5, Some((&*texture, 0, None)))))).expect("render");
        for (x, red) in [(5, true), (560, true), (580, false), (850, false)] {
            let (r, g, b) = pixel(&p, 854, x, 240);
            let (full, none) = if red { (r, b) } else { (b, r) };
            assert!(full.abs_diff(128) <= 2 && g.abs_diff(128) <= 2 && none <= 2, "whole, at {x}: {r} {g} {b}");
        }
    }

    #[test]
    fn png_encodes_bgra_and_rgb565_rows() {
        let decode = |data: &[u8]| {
            assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n");
            let mut pos = 8;
            let (mut w, mut h, mut idat) = (0usize, 0usize, Vec::new());
            while pos < data.len() {
                let len = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
                let kind = &data[pos + 4..pos + 8];
                let body = &data[pos + 8..pos + 8 + len];
                let stored = u32::from_be_bytes(data[pos + 8 + len..pos + 12 + len].try_into().unwrap());
                assert_eq!(stored, crc32(&data[pos + 4..pos + 8 + len]));
                if kind == b"IHDR" {
                    w = u32::from_be_bytes(body[0..4].try_into().unwrap()) as usize;
                    h = u32::from_be_bytes(body[4..8].try_into().unwrap()) as usize;
                    assert_eq!(&body[8..13], &[8, 2, 0, 0, 0]);
                } else if kind == b"IDAT" {
                    idat.extend_from_slice(body);
                }
                pos += len + 12;
            }
            let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&idat).unwrap();
            let stride = w * 3;
            let mut pixels = Vec::with_capacity(h * stride);
            for row in raw.chunks_exact(stride + 1) {
                assert_eq!(row[0], 1);
                let mut out = Vec::with_capacity(stride);
                for (i, &b) in row[1..].iter().enumerate() {
                    let left = if i >= 3 { out[i - 3] } else { 0 };
                    out.push(b.wrapping_add(left));
                }
                pixels.extend_from_slice(&out);
            }
            (w, h, pixels)
        };
        // BGRA (B, G, R, A) -> RGB top-down.
        let bgra = [
            10, 20, 30, 255, 40, 50, 60, 128,
            70, 80, 90, 0, 255, 0, 1, 255,
        ];
        let (w, h, rgb) = decode(&png_bgra(&bgra, 2, 2));
        assert_eq!((w, h), (2, 2));
        assert_eq!(rgb, [30, 20, 10, 60, 50, 40, 90, 80, 70, 1, 0, 255]);
        // RGB565 -> 8-bit RGB using the same bit expansion as BMP thumbnails.
        let mut pic = vec![0u16; 2 * HEIGHT];
        pic[0] = 0xf800; // red
        pic[1] = 0x07e0; // green
        pic[2] = 0x001f; // blue
        let (w, h, rgb) = decode(&png_sized(&pic, 2));
        assert_eq!((w, h), (2, HEIGHT));
        assert_eq!(&rgb[..12], &[255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0]);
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
        let (pixels, ow, oh) = crate::testing::fps_overlay::rasterize(&["FPS 60".to_string()]);
        gpu.set_overlay(1, &pixels, ow, oh);
        let (w, h) = (1280usize, 960usize);
        let p = gpu.render_offscreen_overlay(w, h, WIDTH, None, None, None, None, None, true, None, 0.0).expect("render");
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

    /// The dither removal takes a 4×4 ordered dither's weave out, up to the picture's edges, and
    /// leaves other texture and strong edges as they are.
    #[test]
    fn dither_is_removed_and_detail_kept() {
        let (w, h) = (96, 64);
        let grey = |v: i32| 0xff00_0000 | (v as u32) << 16 | (v as u32) << 8 | v as u32;
        // A weave of 1/4 cycle down and 1/2 across, 3 levels strong.
        let weave = |x: usize, y: usize| if (x + y / 2) % 2 == 0 { 3 } else { -3 };
        let mut p: Vec<u32> = (0..w * h).map(|i| grey(60 + weave(i % w, i / w))).collect();
        super::remove_dither(&mut p, w, h);
        assert!(p.iter().all(|&v| ((v & 0xff) as i32 - 60).abs() <= 1), "the weave is left");
        // Texture 3 pixels wide and an edge, without a weave.
        let plain: Vec<u32> = (0..w * h).map(|i| grey(60 + if i % w >= 48 { 80 } else { 0 } + if i / w / 3 % 2 == 0 { 4 } else { 0 })).collect();
        let mut q = plain.clone();
        super::remove_dither(&mut q, w, h);
        assert!(q.iter().zip(&plain).all(|(a, b)| ((a & 0xff) as i32 - (b & 0xff) as i32).abs() <= 1), "the picture changed");
    }

    /// The doubled picture has the game's rows as they are and the rows between interpolated.
    #[test]
    fn doubled_rows_keep_the_games_lines() {
        let (w, h) = (8, 12);
        let source: Vec<u32> = (0..w * h).map(|i| { let v = 10 * (i / w) as u32; 0xff00_0000 | v << 16 | v << 8 | v }).collect();
        let mut out = vec![0; 2 * w * h];
        super::double_rows(&source, &mut out, w);
        for y in 0..h {
            assert_eq!(&out[2 * y * w..][..w], &source[y * w..][..w], "row {y}");
        }
        assert_eq!(out[11 * w] & 0xff, 55, "half-way between rows 5 and 6");
    }

    /// The part block at the bottom is left out of the layer and covered before the denoise; a height of
    /// whole blocks stays.
    #[test]
    fn part_block_is_left_out() {
        assert_eq!((whole_rows(180), whole_rows(320), whole_rows(256)), (176, 320, 256));
        let mut p: Vec<u32> = (0..4 * 12).map(|i| i / 4).collect();
        cover_part_block(&mut p, 4, 12);
        assert!(p[..32].iter().enumerate().all(|(i, &v)| v == i as u32 / 4) && p[32..].iter().all(|&v| v == 7));
    }

    /// The restored detail is luma only: the denoised colours stay.
    #[test]
    fn restored_detail_is_grey() {
        let mut p = vec![0xff40_4040u32, 0xff40_4040];
        super::restore_detail(&mut p, &[0xff4a_4a4a, 0xff40_4040], 0.5);
        assert_eq!(p, [0xff45_4545, 0xff40_4040]);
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
    /// (centred, gaps black or marked black); one with a gap row drawn, or the rows elsewhere, is not.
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
        assert_eq!((found.left, found.top, found.width, found.height, found.full_width, found.full_height), (0, 60, 640, 180, 640, 352));
        assert_eq!(found.pixels, full[..640 * 352], "the full-precision picture goes with it");
        let wide = find_video_picture(&draw(854, 107, 60), 854, &video, (&full, vw, 2 * vh), &source, vw, vh).expect("centred in a wide frame");
        assert_eq!(wide.left, 107);
        let mut gap = draw(640, 0, 60);
        gap[61 * 640 + 5] = 0xffff;
        assert!(find_video_picture(&gap, 640, &video, (&full, vw, 2 * vh), &source, vw, vh).is_none(), "a gap row drawn: not line-doubled");
        // Black the Direct3D bridge left in memory, marked: still black.
        let mut marked = draw(640, 0, 60);
        for r in 0..vh {
            marked[(61 + 2 * r) * 640..][..640].fill(crate::render::renderer::MARK);
        }
        assert!(find_video_picture(&marked, 640, &video, (&full, vw, 2 * vh), &source, vw, vh).is_some(), "marked black gaps");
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
        let video = VideoPicture { pixels: vec![0xff00_00ff; vw * 2 * vh], full_width: vw, full_height: 2 * vh, width: vw, height: vh, shown: vh, rows: 2, left: 0, top: 60, caption: None };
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
