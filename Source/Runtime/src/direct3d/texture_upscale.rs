//! The Direct3D path's textures upscaled by MetalFX (`--texture-scale 1|2|4`, default 4;
//! `--original-textures` = 1): once a texture has stayed the same for `STABLE_FLIPS` flips, it
//! is upscaled once by MetalFX's spatial scaler into a texture `scale` times as large, with
//! mipmaps, which draws sample from then on (direct3d/renderer.rs, `Renderer::texture`). The game's
//! textures are 8×8 to 256×256 RGB565, all opaque (`RUNTIME.md`, "Textures through
//! MetalFX"). A texture the game rewrites (the shadow, every frame) never
//! stays the same long enough and is drawn as it is. The mipmaps (the game makes none) keep a
//! large texture drawn small from shimmering. MetalFX upscales colour only (its output is
//! opaque), so a texture with alpha (ARGB 4444: the floating text, blood) takes its alpha from
//! the game's own texture, sampled as before (`fragment_3d`, `texture_alpha` 2).
//!
//! The work goes into its own command buffer, committed on the renderer's queue before the
//! draw's pass: the queue runs it first, and nothing waits for it.

use std::collections::HashMap;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::*;

use crate::direct3d::renderer::Upscaler;

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;

/// Flips a texture's content must stay the same before it is upscaled.
pub const STABLE_FLIPS: u64 = 2;

/// `--texture-scale` / `--original-textures`: 1 (as the game), 2 or 4 (the default).
pub fn scale(original: bool, asked: Option<String>) -> u32 {
    const DEFAULT: u32 = 4;
    if original {
        return 1;
    }
    match asked.as_deref().map(str::parse::<u32>) {
        None => DEFAULT,
        Some(Ok(n @ (1 | 2 | 4))) => n,
        Some(_) => {
            eprintln!("gorky17: warning: --texture-scale takes 1, 2 or 4; using {DEFAULT}");
            DEFAULT
        }
    }
}

pub struct TextureUpscaler {
    pub scale: u32,
    /// A scaler per input size (`Err`: MetalFX made none, said once), and its input and output
    /// textures, reused (the queue runs the upscales one after another).
    scalers: HashMap<(usize, usize), Result<Scaler, ()>>,
    pub made: usize,
}

struct Scaler {
    upscaler: Upscaler,
    input: Texture,
    output: Texture,
}

impl TextureUpscaler {
    pub fn new(scale: u32) -> TextureUpscaler {
        TextureUpscaler { scale, scalers: HashMap::new(), made: 0 }
    }

    /// `texture` (BGRA 8) upscaled with mipmaps: the commands are committed, the result is
    /// ready for every command buffer committed after them. None where MetalFX can't.
    pub fn upscale(&mut self, device: &ProtocolObject<dyn MTLDevice>, queue: &ProtocolObject<dyn MTLCommandQueue>, texture: &ProtocolObject<dyn MTLTexture>) -> Option<(Texture, Retained<ProtocolObject<dyn MTLCommandBuffer>>)> {
        let (w, h) = (texture.width(), texture.height());
        let s = self.scale as usize;
        let (ow, oh) = (w * s, h * s);
        let scaler = self.scalers.entry((w, h)).or_insert_with(|| {
            let made = Upscaler::new(device, (w as u32, h as u32), (ow as u32, oh as u32)).and_then(|upscaler| {
                let input = crate::direct3d::renderer::private_texture(device, w, h, upscaler.input_usage, false)?;
                let output = crate::direct3d::renderer::private_texture(device, ow, oh, upscaler.output_usage, false)?;
                Ok(Scaler { upscaler, input, output })
            });
            made.map_err(|e| eprintln!("gorky17: warning: textures {w}x{h} drawn without MetalFX: {e}"))
        });
        let scaler = scaler.as_ref().ok()?;
        let result = crate::direct3d::renderer::private_texture(device, ow, oh, MTLTextureUsage::ShaderRead, true).ok()?;
        let commands = queue.commandBuffer()?;
        let blit = commands.blitCommandEncoder()?;
        // SAFETY: same sizes and format (BGRA 8).
        unsafe { blit.copyFromTexture_toTexture(texture, &scaler.input) };
        blit.endEncoding();
        scaler.upscaler.encode_into(&commands, &scaler.input, &scaler.output);
        let blit = commands.blitCommandEncoder()?;
        // SAFETY: the output is level 0's size and format; then the smaller levels from it.
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_toTexture_destinationSlice_destinationLevel_sliceCount_levelCount(&scaler.output, 0, 0, &result, 0, 0, 1, 1);
        }
        blit.generateMipmapsForTexture(&result);
        blit.endEncoding();
        commands.commit();
        self.made += 1;
        Some((result, commands))
    }
}

