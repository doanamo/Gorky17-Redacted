//! scenery_detail.rs: fine detail added to the upscaled scenery (`scenery-detail`).
//!
//! **The original** paints its locations at 640×480: enlarged three times and more, MetalFX keeps
//! their edges sharp but has no texture finer than the painting's pixels to show, so gravel and
//! brick look soft.
//!
//! **Here** a fixed noise finer than the game's pixels, laid out in map pixels, is multiplied into
//! the upscaled map once, when it is made (renderer.rs, `make_background_map`), and into the
//! animated scenery's frames at their place on the map (`plane_sprite_textures`), so both have the
//! same detail and drawing a frame costs nothing more. Its strength follows the texture the
//! painting has there (`scenery_texture` in the shader), so flat and near-black areas stay as they
//! are; being about zero and the same in the three channels, it changes neither brightness nor hue.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::*;
use std::ptr::NonNull;

use crate::render::renderer::private_texture;

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
type Kernel = Retained<ProtocolObject<dyn MTLComputePipelineState>>;

const SHADER: &str = include_str!("scenery_detail.metal");

/// The shader's two passes.
pub struct SceneryDetail {
    texture: Kernel,
    detail: Kernel,
}

/// The shader's `Detail`: the picture's corner on the map (map pixels), the fine pixels to a map
/// pixel, the strength.
#[repr(C)]
struct Params([f32; 2], f32, f32);

impl SceneryDetail {
    pub fn new(device: &ProtocolObject<dyn MTLDevice>) -> Result<SceneryDetail, String> {
        let library = device
            .newLibraryWithSource_options_error(&NSString::from_str(SHADER), None)
            .map_err(|e| format!("the scenery detail's shader doesn't compile: {e}"))?;
        let kernel = |name: &str| {
            let f = library.newFunctionWithName(&NSString::from_str(name)).ok_or_else(|| format!("no shader {name}"))?;
            device.newComputePipelineStateWithFunction_error(&f).map_err(|e| format!("no pipeline {name}: {e}"))
        };
        Ok(SceneryDetail { texture: kernel("scenery_texture")?, detail: kernel("scenery_detail")? })
    }

    /// Records in `commands` the passes that add the detail to `fine`, the picture `low` upscaled
    /// `scale` times, whose corner lies at map point `at`: a new texture, or None (no detail) if
    /// there is none for it or the upscale holds nothing finer than the picture's pixels.
    pub fn add(&self, device: &ProtocolObject<dyn MTLDevice>, commands: &ProtocolObject<dyn MTLCommandBuffer>, low: &Texture, fine: &Texture, at: [i32; 2], scale: usize, strength: f32) -> Option<Texture> {
        if scale < 2 || strength <= 0.0 {
            return None;
        }
        let (w, h) = (low.width(), low.height());
        // SAFETY: plain descriptor setters.
        let amount = unsafe {
            let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::RG16Float, w, h, false);
            d.setUsage(MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite);
            d.setStorageMode(MTLStorageMode::Private);
            device.newTextureWithDescriptor(&d)?
        };
        let out = private_texture(device, fine.width(), fine.height(), MTLTextureUsage::ShaderWrite, false).ok()?;
        let params = Params(at.map(|v| v as f32), scale as f32, strength);
        let threads = MTLSize { width: 16, height: 16, depth: 1 };
        let encoder = commands.computeCommandEncoder()?;
        // SAFETY: each kernel's textures and buffer 0, as its signature has them.
        unsafe {
            encoder.setComputePipelineState(&self.texture);
            encoder.setTexture_atIndex(Some(low), 0);
            encoder.setTexture_atIndex(Some(&amount), 1);
            encoder.dispatchThreads_threadsPerThreadgroup(MTLSize { width: w, height: h, depth: 1 }, threads);
            encoder.setComputePipelineState(&self.detail);
            encoder.setTexture_atIndex(Some(fine), 0);
            encoder.setTexture_atIndex(Some(&amount), 1);
            encoder.setTexture_atIndex(Some(&out), 2);
            encoder.setBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of::<Params>(), 0);
            encoder.dispatchThreads_threadsPerThreadgroup(MTLSize { width: fine.width(), height: fine.height(), depth: 1 }, threads);
        }
        encoder.endEncoding();
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::renderer::shared_texture;

    /// `values` (0xAARRGGBB, `w` across) as a texture.
    fn upload(device: &ProtocolObject<dyn MTLDevice>, w: usize, values: &[u32]) -> Texture {
        let h = values.len() / w;
        let t = shared_texture(device, w, h, MTLTextureUsage::ShaderRead).unwrap();
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
        // SAFETY: the region is the whole texture, `values` its rows.
        unsafe { t.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, NonNull::new(values.as_ptr() as *mut _).unwrap(), w * 4) };
        t
    }

    #[test]
    fn rough_areas_gain_detail_and_flat_ones_and_the_brightness_stay() {
        const W: usize = 96;
        const SCALE: usize = 4;
        let metal = crate::platform::mac::display::metal().unwrap();
        // The left half flat, the right half rough, both about mid grey.
        let grey = |x: usize, y: usize| if x < W / 2 { 0x80 } else { 0x60 + (((x * 1000 + y) as u32).wrapping_mul(0x9e37_79b9).rotate_left(15).wrapping_mul(0x85eb_ca6b) >> 26) };
        let picture = |scale: usize| -> Vec<u32> { (0..W * W * scale * scale).map(|i| 0xff00_0000 | grey(i % (W * scale) / scale, i / (W * scale) / scale) * 0x01_0101).collect() };
        let (low, fine) = (upload(&metal.device, W, &picture(1)), upload(&metal.device, W * SCALE, &picture(SCALE)));
        let commands = metal.queue.commandBuffer().unwrap();
        let detail = SceneryDetail::new(&metal.device).unwrap();
        let out = detail.add(&metal.device, &commands, &low, &fine, [0, 0], SCALE, 1.0).unwrap();
        let read = shared_texture(&metal.device, W * SCALE, W * SCALE, MTLTextureUsage::ShaderRead).unwrap();
        let blit = commands.blitCommandEncoder().unwrap();
        // SAFETY: same sizes and format.
        unsafe { blit.copyFromTexture_toTexture(&out, &read) };
        blit.endEncoding();
        commands.commit();
        // SAFETY: committed just now.
        unsafe { commands.waitUntilCompleted() };
        let mut after = vec![0u32; W * W * SCALE * SCALE];
        let size = MTLSize { width: W * SCALE, height: W * SCALE, depth: 1 };
        // SAFETY: `after` holds the whole texture's rows, which the GPU has finished.
        unsafe { read.getBytes_bytesPerRow_fromRegion_mipmapLevel(NonNull::new(after.as_mut_ptr().cast()).unwrap(), W * SCALE * 4, MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size }, 0) };
        let before = picture(SCALE);
        let (mut change, mut sum, mut n) = (0.0f64, 0.0f64, 0.0f64);
        for (i, (&a, &b)) in after.iter().zip(&before).enumerate() {
            let x = i % (W * SCALE) / SCALE;
            let d = (a & 0xff) as f64 - (b & 0xff) as f64;
            if x < W / 2 - 4 {
                assert_eq!(a, b, "the flat half changed at {x}");
            } else if x > W / 2 + 8 && x < W - 8 {
                change += d.abs();
                sum += d;
                n += 1.0;
            }
        }
        assert!(change / n > 1.0, "the rough half changed by {}", change / n);
        assert!((sum / n).abs() < 0.25, "the rough half's brightness moved by {}", sum / n);
    }
}
