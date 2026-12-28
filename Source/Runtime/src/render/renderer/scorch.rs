//! The scorch marks' draw (render/scorch.rs, scorch.metal): each over the painted scenery, in the
//! rectangle around it.

use super::*;
use crate::render::scorch::Mark;

impl Renderer {
    /// The `marks` over the plane just drawn into `target` (`plane_colours`), in `view`, inside
    /// `clip` (inclusive), by the map's own depths.
    pub fn scorch_marks(&mut self, target: Mem, depth: Mem, marks: &[Mark], view: View, clip: [i32; 4]) {
        if marks.is_empty() {
            return;
        }
        let Some(depths) = self.background_map.as_ref().and_then(|m| m.fine_depths.clone().or_else(|| m.depths.as_ref().map(|d| d.0.clone()))) else { return };
        let Some(plane) = self.plane_params(view, clip) else { return };
        let depth_state = self.depth_state(8, false);
        let encoder = self.encoder(target, Some(depth));
        encoder.setRenderPipelineState(self.scorch.of(&self.pass));
        encoder.setDepthStencilState(Some(&depth_state));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        // SAFETY: texture 0 is the shader's depths.
        unsafe { encoder.setFragmentTexture_atIndex(Some(&depths), 0) };
        for m in marks {
            let [left, top, right, bottom] = m.bounds();
            let Some(scissor) = self.plane_scissor(&plane, view, [left, top], [right, bottom]) else { continue };
            // `Scorch`: the plane's parameters, then the mark's.
            let g = &m.ground;
            let mut params = [0.0f32; 32];
            params[..18].copy_from_slice(&plane);
            params[18..].copy_from_slice(&[
                m.middle[0], m.middle[1], if g.walk() { 2.0 } else { 1.0 }, g.z0, g.height, g.focal, g.pitch.sin(), g.pitch.cos(), g.rise,
                m.reach, m.lies[0], m.lies[1], m.strength(), m.seed,
            ]);
            encoder.setScissorRect(scissor);
            // SAFETY: buffer 1 is the shader's `Scorch` (32 floats).
            unsafe {
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of_val(&params), 1);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            }
        }
        encoder.setScissorRect(MTLScissorRect { x: 0, y: 0, width: self.size.0 as usize, height: self.size.1 as usize });
    }
}
