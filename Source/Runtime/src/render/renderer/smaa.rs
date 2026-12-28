//! The 3D models' edges smoothed on the finished picture (`smaa`, smaa.metal), instead of multisampling.
//!
//! Done once the light, the mist and the effects are laid over the scene, so the edges against those
//! are smooth too, and before the interface, the labels and a body fading out are drawn. Only at the
//! outlines of what the 3D models show (`Renderer::outlines`): the painted backgrounds stay sharp.

use super::*;

pub(super) struct Smaa {
    /// The edges, the shares and the picture. None: they can't be made.
    pipelines: Option<Option<[Pipeline; 3]>>,
    /// The edges, the shares and the picture's other texture, the twin's size.
    pictures: Option<[Texture; 3]>,
    /// The rectangle (game pixels) around the models drawn this frame.
    area: Option<[f32; 4]>,
    /// This frame's picture is smoothed: what is drawn from now on lies over it.
    done: bool,
}

impl Smaa {
    pub(super) fn new() -> Smaa {
        Smaa { pipelines: None, pictures: None, area: None, done: false }
    }

    pub(super) fn resized(&mut self) {
        self.pictures = None;
    }

    pub(super) fn new_frame(&mut self) {
        (self.area, self.done) = (None, false);
    }

    /// A model's draw, by its vertices.
    pub(super) fn drawn(&mut self, vertices: &[Vertex]) {
        if !self.done {
            self.area = vertices.iter().fold(self.area, |a, v| {
                let [l, t, r, b] = a.unwrap_or([f32::MAX, f32::MAX, f32::MIN, f32::MIN]);
                Some([l.min(v.x), t.min(v.y), r.max(v.x), b.max(v.y)])
            });
        }
    }
}

/// The scene is finished (shadows/penumbra.rs, `upload`): its models' edges are smoothed.
pub fn pass() {
    let state = &mut crate::state().ddraw;
    if let (Some((target, _)), Some(m)) = (state.target_and_depth(), state.metal.as_mut()) {
        m.smooth_edges(target);
    }
}

impl Renderer {
    /// Whether this frame's edges are smoothed on the picture, and it is not done yet. Not in Low
    /// Power Mode, as there is no multisampling either.
    pub(super) fn smaa_ahead(&self) -> bool {
        crate::state().smaa && !self.plain && !self.smaa.done && !crate::platform::mac::vsync::low_power_active()
    }

    fn smaa_pipelines(&mut self) -> Option<[Pipeline; 3]> {
        if self.smaa.pipelines.is_none() {
            let make = |fragment: &str, format| -> Result<Pipeline, String> {
                let d = MTLRenderPipelineDescriptor::new();
                d.setVertexFunction(Some(&*function(&self.library, "vertex_full")?));
                d.setFragmentFunction(Some(&*function(&self.library, fragment)?));
                // SAFETY: attachment 0 exists.
                unsafe { d.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(format);
                self.device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
            };
            let made = (|| {
                Ok::<_, String>([
                    make("fragment_edges", MTLPixelFormat::RG8Unorm)?,
                    make("fragment_edge_shares", MTLPixelFormat::RGBA8Unorm)?,
                    make("fragment_edges_smoothed", MTLPixelFormat::BGRA8Unorm)?,
                ])
            })();
            self.smaa.pipelines = Some(made.map_err(|e| eprintln!("gorky17: warning: SMAA: {e}")).ok());
        }
        self.smaa.pipelines.clone().flatten()
    }

    fn smooth_edges(&mut self, target: Mem) {
        let Some(index) = self.target_index(target.surface) else { return };
        if !self.smaa_ahead() || !self.depth_ready {
            return;
        }
        let Some([x0, y0, x1, y1]) = self.smaa.area.take() else { return };
        let Some([find, share, smooth]) = self.smaa_pipelines() else { return };
        self.settle_light();
        self.end_pass();
        self.smaa.done = true;
        let Some(outlines) = self.outlines.clone() else { return };
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        if self.smaa.pictures.is_none() {
            let make = |format| texture(&self.device, format, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private);
            let (Ok(edges), Ok(shares), Ok(other)) = (make(MTLPixelFormat::RG8Unorm), make(MTLPixelFormat::RGBA8Unorm), make(MTLPixelFormat::BGRA8Unorm)) else { return };
            self.smaa.pictures = Some([edges, shares, other]);
        }
        let Some(commands) = command_buffer(&self.queue) else { return };
        let Some([edges, shares, other]) = self.smaa.pictures.as_mut() else { return };
        let picture = &mut self.targets[index].color;
        // The models' rectangle, a pixel larger each way: an edge's pixels lie on both its sides.
        let (sx, sy) = (w as f32 / cols() as f32, h as f32 / H as f32);
        let (left, top) = (((x0 - 1.0) * sx).clamp(0.0, w as f32 - 1.0) as usize, ((y0 - 1.0) * sy).clamp(0.0, h as f32 - 1.0) as usize);
        let (right, bottom) = (((x1 + 2.0) * sx).clamp(1.0, w as f32) as usize, ((y1 + 2.0) * sy).clamp(1.0, h as f32) as usize);
        let part = MTLScissorRect { x: left, y: top, width: right.saturating_sub(left).max(1), height: bottom.saturating_sub(top).max(1) };
        let passes: [(&Texture, &Pipeline, &[&Texture], Option<MTLScissorRect>); 3] = [
            (edges, &find, &[picture, &outlines, &self.depth], Some(part)),
            (shares, &share, &[edges], Some(part)),
            (other, &smooth, &[picture, shares], None),
        ];
        for (to, pipeline, from, part) in passes {
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            // SAFETY: attachment 0 exists; textures as the shaders declare them, the twin's size.
            unsafe {
                let c = pass.colorAttachments().objectAtIndexedSubscript(0);
                c.setTexture(Some(to));
                // Outside the rectangle: no edges.
                c.setLoadAction(if part.is_some() { MTLLoadAction::Clear } else { MTLLoadAction::DontCare });
                c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
                c.setStoreAction(MTLStoreAction::Store);
                let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
                if let Some(part) = part {
                    encoder.setScissorRect(part);
                }
                encoder.setRenderPipelineState(pipeline);
                for (i, t) in from.iter().enumerate() {
                    encoder.setFragmentTexture_atIndex(Some(t), i);
                }
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
                encoder.endEncoding();
            }
        }
        std::mem::swap(picture, other);
        commands.commit();
        self.committed("smaa", &commands);
    }
}
