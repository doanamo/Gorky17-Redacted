//! A model drawn apart from the frame, into a picture of its own with a transparent background
//! (render/enemy_pictures.rs): the game's draws of it, recorded, with the shaders, textures and
//! rim light the frame's own have.

use super::*;

/// One recorded draw of a model: a triangle list in game pixels.
pub struct ApartDraw {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
    pub states: BTreeMap<u32, u32>,
    pub texture: Option<TextureSource>,
}

/// The light on a model drawn apart: a factor on its colours, and the light along its outline
/// (linear), the way it comes from (right, down) and how far it reaches in (the picture's height 1).
pub struct ApartLight {
    pub body: f32,
    pub rim: [f32; 3],
    pub from: [f32; 2],
    pub reach: f32,
}

/// A model's picture, being drawn or ready.
pub struct Apart {
    texture: Texture,
    commands: CommandBuffer,
    size: (usize, usize),
}

impl Apart {
    /// Its pixels, BGRA 8, row by row: the colours times the coverage, and as alpha how much of
    /// the background shows (255 beside the model). Waits for the GPU if it still draws.
    pub fn pixels(&self) -> Vec<[u8; 4]> {
        // SAFETY: the command buffer was committed (`draw_apart`), so the wait ends.
        unsafe { self.commands.waitUntilCompleted() };
        let (w, h) = self.size;
        let mut pixels = vec![[0u8; 4]; w * h];
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
        // SAFETY: `pixels` holds h rows of w × 4 bytes; the GPU is done with the texture.
        unsafe { self.texture.getBytes_bytesPerRow_fromRegion_mipmapLevel(NonNull::new(pixels.as_mut_ptr().cast()).unwrap(), w * 4, region, 0) };
        pixels
    }
}

/// The picture's samples a pixel.
pub(super) const SAMPLES: usize = 4;

impl Renderer {
    /// Draws `draws` into a new picture `size` pixels large, lit by `light`. `place` puts a
    /// vertex in it: (x, y, z) times the first three plus the last three, in pixels, z from 0
    /// (near) to 1. In a command buffer of its own, sent at once: the frame's open pass is left alone.
    pub fn draw_apart(&mut self, draws: Vec<ApartDraw>, size: (usize, usize), place: ([f32; 3], [f32; 3]), light: &ApartLight) -> Option<Apart> {
        let (w, h) = size;
        let device = self.device.clone();
        let target = shared_texture(&device, w, h, MTLTextureUsage::RenderTarget).ok()?;
        let pixels = (w as u32, h as u32);
        let samples = multisampled(&device, MTLPixelFormat::BGRA8Unorm, pixels, SAMPLES, MTLStorageMode::Private).ok()?;
        let depth = multisampled(&device, MTLPixelFormat::Depth32Float, pixels, SAMPLES, MTLStorageMode::Private).ok()?;
        let outlines = texture(&device, MTLPixelFormat::R32Uint, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok()?;
        let outlines_depth = depth_texture(&device, pixels).ok()?;

        // The shaders take game pixels of the whole frame: the picture's stand for them.
        let game = [cols() as f32 / w as f32, H as f32 / h as f32];
        let (scale, shift) = place;
        let ready: Vec<_> = draws
            .into_iter()
            .map(|d| {
                let vertices: Vec<Vertex> = d
                    .vertices
                    .iter()
                    .map(|&v| Vertex {
                        x: (v.x * scale[0] + shift[0]) * game[0] - 0.5,
                        y: (v.y * scale[1] + shift[1]) * game[1] - 0.5,
                        z: v.z * scale[2] + shift[2],
                        ..v
                    })
                    .collect();
                let surface = d.texture.as_ref().map(|t| t.surface);
                let texture = d.texture.map(|t| self.texture(t));
                (buffer(&device, &vertices), buffer(&device, &d.indices), d.indices.len(), d.states, surface, texture)
            })
            .collect();

        let commands = command_buffer(&self.queue)?;
        // The outline first, which the rim light follows (`draw_outlines`).
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachment 0 exists; the textures are live.
        unsafe {
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            c.setTexture(Some(&outlines));
            c.setLoadAction(MTLLoadAction::Clear);
            c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
            c.setStoreAction(MTLStoreAction::Store);
            let d = pass.depthAttachment();
            d.setTexture(Some(&outlines_depth));
            d.setLoadAction(MTLLoadAction::Clear);
            d.setClearDepth(1.0);
            d.setStoreAction(MTLStoreAction::DontCare);
        }
        // Its number there: even, a body's (`outline_number`).
        let (point_size, object) = (1.0f32, 2u32);
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass)?;
        encoder.setRenderPipelineState(&self.outline[0]);
        encoder.setDepthStencilState(Some(&self.cached_depth_state(D3DCMP_LESSEQUAL, true)));
        // SAFETY: the vertices and indices as `fragment_outline`'s pipeline reads them.
        unsafe {
            encoder.setVertexBytes_length_atIndex(NonNull::from(&point_size).cast(), 4, 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&object).cast(), 4, 0);
            for (vertices, indices, count, ..) in &ready {
                encoder.setVertexBuffer_offset_atIndex(Some(vertices), 0, 0);
                encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset(MTLPrimitiveType::Triangle, *count, MTLIndexType::UInt16, indices, 0);
            }
        }
        encoder.endEncoding();

        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: as above.
        unsafe {
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            c.setTexture(Some(&samples));
            c.setResolveTexture(Some(&target));
            c.setLoadAction(MTLLoadAction::Clear);
            c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 1.0 });
            c.setStoreAction(MTLStoreAction::MultisampleResolve);
            let d = pass.depthAttachment();
            d.setTexture(Some(&depth));
            d.setLoadAction(MTLLoadAction::Clear);
            d.setClearDepth(1.0);
            d.setStoreAction(MTLStoreAction::DontCare);
        }
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass)?;
        encoder.setCullMode(MTLCullMode::None);
        for (vertices, indices, count, states, surface, texture) in &ready {
            let state = |s: u32, default: u32| states.get(&s).copied().unwrap_or(default);
            let blend = match state(D3DRENDERSTATE_ALPHABLENDENABLE, 0) {
                0 => BlendKey::opaque(true),
                _ => BlendKey { enabled: true, source: state(D3DRENDERSTATE_SRCBLEND, 2), destination: state(D3DRENDERSTATE_DESTBLEND, 1), model: false, colour: true },
            };
            let Some(pipeline) = self.apart_pipeline(blend) else { continue };
            encoder.setRenderPipelineState(&pipeline);
            encoder.setDepthStencilState(Some(&self.cached_depth_state(state(D3DRENDERSTATE_ZFUNC, 4), state(D3DRENDERSTATE_ZWRITEENABLE, 1) != 0)));
            let sampler = self.sampler(state(D3DRENDERSTATE_TEXTUREMAG, 2), state(D3DRENDERSTATE_TEXTUREMIN, 2), state(D3DRENDERSTATE_TEXTUREADDRESSU, 1), state(D3DRENDERSTATE_TEXTUREADDRESSV, 1));
            // Kept from being rewritten until this is drawn; a frame's open pass, which is sent
            // later, already keeps its own.
            if let Some(t) = surface.and_then(|s| self.textures.get_mut(&s)) {
                let copy = &mut t.copies[t.current];
                if copy.used.as_ref().is_none_or(|c| c.status() != MTLCommandBufferStatus::NotEnqueued) {
                    copy.used = Some(commands.clone());
                }
            }
            let texture_alpha = match texture {
                Some((_, true, Some(_))) => 2,
                Some((_, true, None)) => 1,
                _ => 0,
            };
            let through = if blend.enabled && through_colour(blend.source, blend.destination) { 1.0 } else { 0.0 };
            let body = [light.body, light.body, light.body, 0.0];
            let ([r, g, b], [right, down], tall) = (light.rim, light.from, H as f32);
            let shading = Shading(
                texture.is_some() as u32,
                state(D3DRENDERSTATE_TEXTUREMAPBLEND, 2),
                (state(D3DRENDERSTATE_SPECULARENABLE, 0) != 0) as u32,
                texture_alpha,
                [1.0; 4],
                [1.0; 4],
                body,
                [0.0, tall, 1.0, 1.0],
                [game[0], game[1], if blend.enabled { 0.0 } else { object as f32 }, through],
                [body; LEGS],
                [r, g, b, 0.0],
                [right, down, light.reach * tall, tall],
                [[0; 2]; 2],
                [0; 4],
                [[0.0; 4]; 3],
                [0; 4],
                [0.0; 4],
                Look::default(),
            );
            // SAFETY: buffers and textures as the shader declares them.
            unsafe {
                encoder.setVertexBuffer_offset_atIndex(Some(vertices), 0, 0);
                encoder.setVertexBytes_length_atIndex(NonNull::from(&point_size).cast(), 4, 1);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&shading).cast(), std::mem::size_of::<Shading>(), 0);
                encoder.setFragmentTexture_atIndex(Some(texture.as_ref().map_or(&self.white, |t| &t.0)), 0);
                encoder.setFragmentTexture_atIndex(Some(texture.as_ref().and_then(|t| t.2.as_ref()).unwrap_or(&self.white)), 1);
                encoder.setFragmentTexture_atIndex(Some(&outlines), 2);
                encoder.setFragmentSamplerState_atIndex(Some(&sampler), 0);
                encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset(MTLPrimitiveType::Triangle, *count, MTLIndexType::UInt16, indices, 0);
            }
        }
        encoder.endEncoding();
        commands.commit();
        self.committed("model drawn apart", &commands);
        Some(Apart { texture: target, commands, size })
    }

    /// The pipeline of a draw apart: the picture's alpha holds how much of the background still
    /// shows, as the original hardware look's twins do (`blend_pipeline`'s `plain`).
    fn apart_pipeline(&mut self, key: BlendKey) -> Option<Pipeline> {
        // The one without blending is compiled ahead, after the frame's own.
        while key == BlendKey::opaque(true) && !self.apart_pipelines.contains_key(&key) && self.next_compiled() {}
        if !self.apart_pipelines.contains_key(&key) {
            let made = blend_pipeline(&self.device, &self.library, SAMPLES, true, key);
            self.apart_pipelines.insert(key, made.map_err(|e| eprintln!("gorky17: warning: a model drawn apart: {e}")).ok()?);
        }
        self.apart_pipelines.get(&key).cloned()
    }
}
