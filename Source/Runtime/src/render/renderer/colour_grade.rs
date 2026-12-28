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

    /// `target`'s twin as it is now, with all that waits for it, graded. `grain`: the film grain's strength
    /// and its picture's number.
    pub fn colour_grade_pass(&mut self, target: Mem, depth: Option<Mem>, strength: f32, vignette: f32, grain: [f32; 2]) {
        if self.plain || !self.depth_ready {
            return;
        }
        let (Some(pipeline), Some([place, bodies])) = (self.colour_grade_pipeline(), self.place_brightness()) else { return };
        let values = [strength, self.size.0 as f32, self.size.1 as f32, vignette];
        // A grain has the same size on the screen however large the twin is.
        let film = [grain[0], grain[1], (self.size.1 as f32 / 800.0).max(1.0), 0.0];
        let encoder = self.encoder(target, depth);
        encoder.setRenderPipelineState(pipeline.of(&self.pass));
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        // SAFETY: textures 0 and 1 and buffers 0 and 1 as the shader declares them.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&place), 0);
            encoder.setFragmentTexture_atIndex(Some(&bodies), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&values).cast(), std::mem::size_of_val(&values), 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&film).cast(), std::mem::size_of_val(&film), 1);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols() as f32, H as f32]);
    }
}
