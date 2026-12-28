//! The colour grade's draw (render/colour_grade.rs, colour_grade.metal): the twin's own colours, changed in place.

use super::*;

impl Renderer {
    fn colour_grade_pipeline(&mut self) -> Option<Sampled> {
        if self.colour_grade.is_none() {
            let made = Sampled::new(self.samples, |samples| {
                let d = MTLRenderPipelineDescriptor::new();
                d.setVertexFunction(Some(&*function(&self.library, "vertex_full")?));
                d.setFragmentFunction(Some(&*function(&self.library, "fragment_colour_grade")?));
                // SAFETY: attachment 0 exists.
                unsafe { d.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
                d.setRasterSampleCount(samples);
                d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
                self.device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline fragment_colour_grade: {e}"))
            });
            self.colour_grade = Some(made.map_err(|e| eprintln!("gorky17: warning: the colour grade: {e}")).ok());
        }
        self.colour_grade.clone().flatten()
    }

    /// `target`'s twin as it is now, with all that waits for it, graded.
    pub fn colour_grade_pass(&mut self, target: Mem, depth: Option<Mem>, strength: f32) {
        if self.plain || !self.depth_ready {
            return;
        }
        let Some(pipeline) = self.colour_grade_pipeline() else { return };
        let encoder = self.encoder(target, depth);
        encoder.setRenderPipelineState(pipeline.of(&self.pass));
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        // SAFETY: buffer 0 as the shader declares it.
        unsafe {
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&strength).cast(), std::mem::size_of_val(&strength), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols() as f32, H as f32]);
    }
}
