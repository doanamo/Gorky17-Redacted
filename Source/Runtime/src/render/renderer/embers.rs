//! The embers' draw (render/embers.rs, embers.metal): small squares added to the twin.

use super::*;
use crate::render::embers::Corner;

impl Renderer {
    fn embers_pipeline(&mut self) -> Option<Sampled> {
        if self.embers.is_none() {
            let made = self.adding_pipeline("vertex_ember", "fragment_ember");
            self.embers = Some(made.map_err(|e| eprintln!("gorky17: warning: the embers: {e}")).ok());
        }
        self.embers.clone().flatten()
    }

    /// The embers' squares, three `corners` a triangle, over `target`'s twin as it is now, behind what is nearer.
    pub fn embers_pass(&mut self, target: Mem, depth: Option<Mem>, corners: &[Corner]) {
        if self.plain {
            return;
        }
        let Some(pipeline) = self.embers_pipeline() else { return };
        let fit = self.shifted_fit(self.world_shift.unwrap_or([0.0; 2]));
        let encoder = self.encoder(target, depth);
        encoder.setRenderPipelineState(pipeline.of(&self.pass));
        encoder.setDepthStencilState(Some(&self.depth_state(4, false)));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        let (buffer, offset) = self.arena_slice(corners);
        // SAFETY: the buffers as the shader declares them (`Corner` is its `Ember`).
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&buffer), offset, 0);
            encoder.setVertexBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 1);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, corners.len());
        }
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols() as f32, H as f32]);
    }
}
