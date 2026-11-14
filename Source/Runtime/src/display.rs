//! Shows the game's frames in the Mac window through Metal (PROJECT.md, decision log 2026-11-14:
//! Metal from the start, so the software picture and the later Direct3D path share this code).
//!
//! **How a frame gets on screen.** When the game flips (ddraw.rs, `Flip`), the game thread copies
//! the front buffer, 640×480 pixels of RGB 565, into `FRAME` and asks the main thread to show it
//! (`Request::Present`). The main thread (window.rs) uploads the pixels into a Metal texture of
//! the same format (`B5G6R5Unorm`, which Apple GPUs read directly: no conversion on the CPU) and
//! draws one triangle covering the window, sampling that texture, into the window's
//! `CAMetalLayer`. Sampling is "nearest", so on a Retina screen each game pixel becomes a crisp
//! 2×2 block.
//!
//! Only the newest frame matters: if the game flips faster than the screen shows, frames in
//! between are skipped (one request at a time, `PENDING`).
//!
//! The shader is compiled from source when the window opens (Metal's own compiler, part of
//! macOS), so building needs no Xcode tools.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::msg_send;
use objc2_foundation::{CGSize, NSString};
use objc2_metal::{
    MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCreateSystemDefaultDevice, MTLDevice,
    MTLDrawable, MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat, MTLPrimitiveType, MTLRegion,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLSize,
    MTLStorageMode, MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use winit::window::Window;

/// The game's screen: 640×480, 16 bits per pixel.
pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 480;

/// The newest frame from the game thread, waiting for the main thread.
static FRAME: Mutex<Option<Vec<u16>>> = Mutex::new(None);
/// Whether a `Request::Present` is on its way (so only one is queued).
static PENDING: AtomicBool = AtomicBool::new(false);

const SHADER: &str = r#"
#include <metal_stdlib>
using namespace metal;

struct Corner { float4 position [[position]]; float2 uv; };

// One triangle that covers the whole window: corners (0,0), (2,0), (0,2) in texture terms.
vertex Corner vertex_main(uint id [[vertex_id]]) {
    float2 uv = float2((id << 1) & 2, id & 2);
    Corner c;
    c.position = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    c.uv = uv;
    return c;
}

fragment float4 fragment_main(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]]) {
    constexpr sampler nearest(filter::nearest, address::clamp_to_edge);
    return picture.sample(nearest, c.uv);
}
"#;

/// Called on the game thread by `Flip`: copies the front buffer (guest memory at `pixels`,
/// `pitch` bytes per row) and asks the main thread to show it.
pub fn submit(pixels: u32, pitch: u32) {
    submit_picture(read_picture(pixels, pitch));
}

/// The 640×480 picture at `pixels` in guest memory, `pitch` bytes per row.
pub fn read_picture(pixels: u32, pitch: u32) -> Vec<u16> {
    let mut frame = vec![0u16; WIDTH * HEIGHT];
    for (y, row) in frame.chunks_exact_mut(WIDTH).enumerate() {
        // SAFETY: the surface's rows are inside guest memory (made by ddraw.rs, pitch >= 1280).
        let src = unsafe { std::slice::from_raw_parts(crate::cpu::base().add((pixels + y as u32 * pitch) as usize) as *const u8, WIDTH * 2) };
        for (x, p) in row.iter_mut().enumerate() {
            *p = u16::from_le_bytes([src[2 * x], src[2 * x + 1]]);
        }
    }
    frame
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

/// Shows `picture` (640×480 RGB 565) as the next frame, from any thread.
pub fn submit_picture(picture: Vec<u16>) {
    *FRAME.lock().unwrap() = Some(picture);
    if !PENDING.swap(true, Ordering::AcqRel) {
        crate::window::request(crate::window::Request::Present);
    }
}

/// Saves a 640×480 RGB 565 picture as a 24-bit BMP file (`--save-screens`, for looking at
/// what the game shows without a screen; `sips -s format png` turns it into PNG).
pub fn save_bmp(path: &std::path::Path, picture: &[u16]) -> std::io::Result<()> {
    let (w, h) = (WIDTH as u32, HEIGHT as u32);
    let row = w * 3; // 1920: already a multiple of 4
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
        for &p in &picture[y * WIDTH..(y + 1) * WIDTH] {
            let (r, g, b) = ((p >> 11) & 31, (p >> 5) & 63, p & 31);
            out.extend_from_slice(&[(b << 3 | b >> 2) as u8, (g << 2 | g >> 4) as u8, (r << 3 | r >> 2) as u8]);
        }
    }
    std::fs::write(path, out)
}

/// The GPU side: the device, the shader, and the 640×480 RGB 565 texture the frames go into.
/// Kept apart from the window so a test can draw into an off-screen picture with the same code.
pub struct Gpu {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pipeline: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    texture: Retained<ProtocolObject<dyn MTLTexture>>,
}

impl Gpu {
    pub fn new() -> Result<Gpu, String> {
        // SAFETY: the system's default GPU; null if there is none.
        let device = unsafe { Retained::from_raw(MTLCreateSystemDefaultDevice()) }.ok_or("no Metal GPU")?;
        let queue = device.newCommandQueue().ok_or("no command queue")?;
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
        let texture = Self::texture(&device, MTLPixelFormat::B5G6R5Unorm, MTLTextureUsage::ShaderRead)?;
        Ok(Gpu { device, queue, pipeline, texture })
    }

    /// A 640×480 texture in memory the CPU can also read and write (Apple GPUs share it).
    fn texture(
        device: &ProtocolObject<dyn MTLDevice>,
        format: MTLPixelFormat,
        usage: MTLTextureUsage,
    ) -> Result<Retained<ProtocolObject<dyn MTLTexture>>, String> {
        // SAFETY: plain descriptor setters.
        unsafe {
            let t = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, WIDTH, HEIGHT, false);
            t.setUsage(usage);
            t.setStorageMode(MTLStorageMode::Shared);
            device.newTextureWithDescriptor(&t).ok_or_else(|| "no texture".to_string())
        }
    }

    fn region() -> MTLRegion {
        MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: WIDTH, height: HEIGHT, depth: 1 } }
    }

    /// Puts a frame (640×480 RGB 565) into the texture.
    pub fn upload(&self, frame: &[u16]) {
        assert_eq!(frame.len(), WIDTH * HEIGHT);
        // SAFETY: the texture is 640x480 RGB 565, the frame 480 rows of 1280 bytes.
        unsafe {
            self.texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(
                Self::region(),
                0,
                std::ptr::NonNull::new(frame.as_ptr() as *mut _).unwrap(),
                WIDTH * 2,
            );
        }
    }

    /// Records drawing the texture over all of `target` (BGRA, any size) into a new command
    /// buffer, not yet committed.
    fn draw(&self, target: &ProtocolObject<dyn MTLTexture>) -> Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>> {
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
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass)?;
        encoder.setRenderPipelineState(&self.pipeline);
        // SAFETY: texture index 0 is the shader's `picture`; 3 vertices make the triangle.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&self.texture), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.endEncoding();
        Some(commands)
    }

    /// Draws the texture into an off-screen 640×480 BGRA picture and reads it back: what the
    /// window would show, 4 bytes (B, G, R, A) per pixel. For tests.
    #[cfg(test)]
    pub fn render_offscreen(&self) -> Result<Vec<u8>, String> {
        let target = Self::texture(&self.device, MTLPixelFormat::BGRA8Unorm, MTLTextureUsage::RenderTarget)?;
        let commands = self.draw(&target).ok_or("cannot record the drawing")?;
        commands.commit();
        let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
        // SAFETY: waits for the GPU, then copies the 640x480 BGRA picture (rows of 2560 bytes).
        unsafe {
            commands.waitUntilCompleted();
            target.getBytes_bytesPerRow_fromRegion_mipmapLevel(
                std::ptr::NonNull::new(pixels.as_mut_ptr() as *mut _).unwrap(),
                WIDTH * 4,
                Self::region(),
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
        let display = Display { gpu, layer };
        display.resize(window);
        Some(display)
    }

    /// Matches the drawable to the window's size in pixels (Retina: twice the points).
    pub fn resize(&self, window: &Window) {
        let size = window.inner_size();
        // SAFETY: plain layer setters on the main thread.
        unsafe {
            self.layer.setContentsScale(window.scale_factor());
            self.layer.setDrawableSize(CGSize::new(size.width as f64, size.height as f64));
        }
    }

    /// Shows the newest frame, if one is waiting (main thread, on `Request::Present`).
    pub fn present(&self) {
        PENDING.store(false, Ordering::Release);
        let Some(frame) = FRAME.lock().unwrap().take() else { return };
        self.gpu.upload(&frame);
        // SAFETY: nextDrawable may return None (window hidden or busy): skip the frame then.
        let Some(drawable) = (unsafe { self.layer.nextDrawable() }) else { return };
        // SAFETY: the drawable's texture is valid for this frame.
        let target = unsafe { drawable.texture() };
        let Some(commands) = self.gpu.draw(&target) else { return };
        let drawable: &ProtocolObject<dyn MTLDrawable> = ProtocolObject::from_ref(&*drawable);
        commands.presentDrawable(drawable);
        commands.commit();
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
}
