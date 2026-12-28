//! The floating dust's draw (render/dust.rs, dust.metal): a small square for each speck, added to
//! the twin.

use super::*;
use crate::render::dust::{Drawn, Light, Params};

pub(super) struct Dust {
    /// `fragment_dust`; None once it failed.
    pipeline: Option<Option<Sampled>>,
    /// The light of the map it is of.
    light: Option<(u64, Texture)>,
}

impl Dust {
    pub(super) fn new() -> Dust {
        Dust { pipeline: None, light: None }
    }
}

impl Renderer {
    /// A pipeline that adds its colours to the twin's.
    pub(super) fn adding_pipeline(&self, vertex: &str, fragment: &str) -> Result<Sampled, String> {
        Sampled::new(self.samples, |samples| {
            let d = MTLRenderPipelineDescriptor::new();
            d.setVertexFunction(Some(&*function(&self.library, vertex)?));
            d.setFragmentFunction(Some(&*function(&self.library, fragment)?));
            // SAFETY: index 0 exists.
            let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(0) };
            a.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            a.setBlendingEnabled(true);
            a.setSourceRGBBlendFactor(MTLBlendFactor::One);
            a.setDestinationRGBBlendFactor(MTLBlendFactor::One);
            a.setSourceAlphaBlendFactor(MTLBlendFactor::Zero);
            a.setDestinationAlphaBlendFactor(MTLBlendFactor::One);
            d.setRasterSampleCount(samples);
            d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            self.device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
        })
    }

    fn dust_pipeline(&mut self) -> Option<Sampled> {
        if self.dust.pipeline.is_none() {
            let made = self.adding_pipeline("vertex_dust", "fragment_dust");
            self.dust.pipeline = Some(made.map_err(|e| eprintln!("gorky17: warning: the floating dust: {e}")).ok());
        }
        self.dust.pipeline.clone().flatten()
    }

    /// The `specks` over `target`'s twin as it is now (render/dust.rs, after the 3D scene's bodies):
    /// drawn into its pass, after a light or mist still waiting for it, behind what is nearer.
    pub fn dust_pass(&mut self, target: Mem, depth: Option<Mem>, params: &Params, light: &Light, specks: &[Drawn]) {
        if self.plain || specks.is_empty() {
            return;
        }
        let Some(pipeline) = self.dust_pipeline() else { return };
        if self.dust.light.as_ref().is_none_or(|l| l.0 != light.key) {
            self.dust.light = mist::filled(&self.device, MTLPixelFormat::RGBA8Unorm, light.width, light.height, &light.values).map(|t| (light.key, t));
        }
        let Some((_, lit)) = self.dust.light.clone() else { return };
        let fit = self.shifted_fit(self.world_shift.unwrap_or([0.0; 2]));
        let encoder = self.encoder(target, depth);
        encoder.setRenderPipelineState(pipeline.of(&self.pass));
        encoder.setDepthStencilState(Some(&self.depth_state(4, false)));
        let (buffer, offset) = self.arena_slice(specks);
        // SAFETY: the texture and buffers as the shader declares them (`Drawn` is its `Speck`).
        unsafe {
            encoder.setVertexTexture_atIndex(Some(&lit), 0);
            encoder.setVertexBytes_length_atIndex(NonNull::from(params).cast(), std::mem::size_of_val(params), 0);
            encoder.setVertexBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 1);
            encoder.setVertexBuffer_offset_atIndex(Some(&buffer), offset, 2);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(params).cast(), std::mem::size_of_val(params), 0);
            encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(MTLPrimitiveType::Triangle, 0, 6, specks.len());
        }
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols() as f32, H as f32]);
    }
}
