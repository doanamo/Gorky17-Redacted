//! The depth of field's passes (render/depth_of_field.rs, depth_of_field.metal): the twin at half its
//! size with how far out of focus each pixel is, that blurred in two layers, and those at the twin's size,
//! laid over the twin as the last of its next pass's first draws. Without SMAA, which
//! has them laid over the twin first, the light, the mist and the motion blur may still wait for that
//! pass: the shader adds them to what it reads, which spares the twin one.

use super::*;
use crate::render::depth_of_field::Params;

/// A tile of the half-sized picture (the shader's `DOF_TILE`).
const TILE: usize = 8;

pub(super) struct DepthOfField {
    /// `fragment_focus_half`, `_tiles`, `_reach`, `_blur`, `_layer` and `fragment_apply_focus`; None once they failed.
    pipelines: Option<Option<[Pipeline; 6]>>,
    pictures: Option<Pictures>,
    /// The twin whose next pass is to have the layer laid over it first (`apply_depth_of_field`).
    pub(super) pending: Option<Mem>,
}

#[derive(Clone)]
struct Pictures {
    half: Texture,
    tiles: Texture,
    reach: Texture,
    far: Texture,
    near: Texture,
    layer: Texture,
}

/// The shader's `DepthOfField`.
#[repr(C)]
struct Lens {
    way: [f32; 4],
    line: [f32; 4],
    floor: [f32; 4],
    frame: [f32; 4],
    rise: [f32; 4],
    edges: [f32; 4],
    size: [f32; 2],
    game: [f32; 2],
    span: [f32; 2],
    gain: f32,
    most: f32,
    light: u32,
    mist: u32,
    motion: u32,
    debug: u32,
}

impl DepthOfField {
    pub(super) fn new() -> DepthOfField {
        DepthOfField { pipelines: None, pictures: None, pending: None }
    }

    /// The twins have another size.
    pub(super) fn resized(&mut self) {
        self.pictures = None;
        self.pending = None;
    }
}

impl Renderer {
    fn depth_of_field_pipelines(&mut self) -> Option<[Pipeline; 6]> {
        if self.depth_of_field.pipelines.is_none() {
            let make = |fragment: &str, formats: &[MTLPixelFormat], over_twin: bool| -> Result<Pipeline, String> {
                let d = MTLRenderPipelineDescriptor::new();
                d.setVertexFunction(Some(&*function(&self.library, "vertex_full")?));
                d.setFragmentFunction(Some(&*function(&self.library, fragment)?));
                for (i, format) in formats.iter().enumerate() {
                    // SAFETY: attachments 0 and 1 exist.
                    let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(i) };
                    a.setPixelFormat(*format);
                    if over_twin {
                        a.setBlendingEnabled(true);
                        a.setSourceRGBBlendFactor(MTLBlendFactor::One);
                        a.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
                        a.setSourceAlphaBlendFactor(MTLBlendFactor::Zero);
                        a.setDestinationAlphaBlendFactor(MTLBlendFactor::One);
                    }
                }
                if over_twin {
                    d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
                }
                self.device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
            };
            let made = (|| {
                Ok::<_, String>([
                    make("fragment_focus_half", &[MTLPixelFormat::RGBA16Float], false)?,
                    make("fragment_focus_tiles", &[MTLPixelFormat::RG16Float], false)?,
                    make("fragment_focus_reach", &[MTLPixelFormat::RG16Float], false)?,
                    make("fragment_focus_blur", &[MTLPixelFormat::RG11B10Float, MTLPixelFormat::RGBA16Float], false)?,
                    make("fragment_focus_layer", &[MTLPixelFormat::BGRA8Unorm], false)?,
                    make("fragment_apply_focus", &[MTLPixelFormat::BGRA8Unorm], true)?,
                ])
            })();
            self.depth_of_field.pipelines = Some(made.map_err(|e| eprintln!("gorky17: warning: the depth of field: {e}")).ok());
        }
        self.depth_of_field.pipelines.clone().flatten()
    }

    fn depth_of_field_pictures(&mut self, w: usize, h: usize) -> Option<Pictures> {
        if self.depth_of_field.pictures.is_none() {
            let made = |format, w: usize, h: usize| {
                texture(&self.device, format, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok()
            };
            let (half_w, half_h) = (w.div_ceil(2), h.div_ceil(2));
            self.depth_of_field.pictures = (|| {
                Some(Pictures {
                    half: made(MTLPixelFormat::RGBA16Float, half_w, half_h)?,
                    tiles: made(MTLPixelFormat::RG16Float, half_w.div_ceil(TILE), half_h.div_ceil(TILE))?,
                    reach: made(MTLPixelFormat::RG16Float, half_w.div_ceil(TILE), half_h.div_ceil(TILE))?,
                    far: made(MTLPixelFormat::RG11B10Float, half_w, half_h)?,
                    near: made(MTLPixelFormat::RGBA16Float, half_w, half_h)?,
                    layer: made(MTLPixelFormat::BGRA8Unorm, w, h)?,
                })
            })();
        }
        self.depth_of_field.pictures.clone()
    }

    /// What of `target`'s twin as it is now is out of focus, in a command buffer of its own, and laid over the
    /// twin when its next pass opens (`apply_depth_of_field`).
    pub fn depth_of_field_pass(&mut self, target: Mem, depths: Option<Mem>, params: &Params) {
        let Some(index) = self.target_index(target.surface) else { return };
        if !self.depth_ready || self.plain {
            return;
        }
        let Some([half, tiles, reach, blur, layer, _]) = self.depth_of_field_pipelines() else { return };
        // The pass ends: the shaders read the twins. What waits for the twin's next pass goes on waiting.
        self.end_pass();
        let here = |m: &Mem| m.surface == target.surface;
        let light = self.pending_light.filter(here).and(self.light.clone());
        let mist = self.mist.pending.filter(here).and(self.mist.full.clone());
        let motion = self.motion_blur.waiting(target.surface);
        let colour = self.targets[index].color.clone();
        let (w, h) = (colour.width(), colour.height());
        let Some(pictures) = self.depth_of_field_pictures(w, h) else { return };
        // The scenery's depths, which tell it from what stands before it, and the same upscaled, as in `shadow_pass`.
        let scenery = params.line.zip(depths).map(|(line, z)| (line, self.scenery_values(z).0));
        let fine = self.plane_depth_state.as_ref().zip(self.background_map.as_ref()).and_then(|(p, m)| Some((m.fine_depths.clone()?, m.depths.as_ref()?.0.clone(), p.params)));
        let lens = Lens {
            way: [params.way[0], params.way[1], params.way[2], 0.0],
            line: scenery.as_ref().map_or([0.0; 4], |(line, _)| [line[0], line[1], 1.0, fine.is_some() as u32 as f32]),
            floor: params.floor,
            frame: params.frame,
            rise: params.rise,
            edges: [params.edges[0], params.edges[1], params.edges[2], 0.0],
            size: [w as f32, h as f32],
            game: [w as f32 / cols() as f32, h as f32 / H as f32],
            span: params.span,
            gain: params.gain,
            most: params.most,
            light: light.is_some() as u32,
            mist: mist.is_some() as u32,
            motion: motion.is_some() as u32,
            debug: crate::state().depth_of_field_debug & 1,
        };
        let white = self.white.clone();
        // Stand-ins the shader doesn't read.
        let scenery = scenery.map_or_else(|| new_buffer(&self.device, 16), |(_, b)| b);
        let (fine_depths, low_depths, plane) = fine.unwrap_or_else(|| (white.clone(), white.clone(), [0.0; 18]));
        let fit = self.shifted_fit(self.world_shift.unwrap_or([0.0; 2]));
        let [light, mist, motion] = [light, mist, motion].map(|t| t.unwrap_or_else(|| white.clone()));
        let Some(commands) = command_buffer(&self.queue) else { return };
        let steps: [(&Pipeline, &[&Texture], &[&Texture]); 5] = [
            (&half, &[&pictures.half], &[&colour, &light, &mist, &motion, &self.depth]),
            (&tiles, &[&pictures.tiles], &[&pictures.half]),
            (&reach, &[&pictures.reach], &[&pictures.tiles]),
            (&blur, &[&pictures.far, &pictures.near], &[&pictures.half, &pictures.reach]),
            (&layer, &[&pictures.layer], &[&pictures.far, &pictures.near, &pictures.reach, &self.depth, &pictures.half]),
        ];
        for (pipeline, into, from) in steps {
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            // SAFETY: attachments 0 and 1 exist; textures and the buffer as the shaders declare them.
            unsafe {
                for (i, t) in into.iter().enumerate() {
                    let c = pass.colorAttachments().objectAtIndexedSubscript(i);
                    c.setTexture(Some(t));
                    // The layer is left clear where the twin is sharp.
                    c.setLoadAction(MTLLoadAction::Clear);
                    c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
                    c.setStoreAction(MTLStoreAction::Store);
                }
                let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
                encoder.setRenderPipelineState(pipeline);
                for (i, t) in from.iter().enumerate() {
                    encoder.setFragmentTexture_atIndex(Some(t), i);
                }
                encoder.setFragmentTexture_atIndex(Some(&fine_depths), 5);
                encoder.setFragmentTexture_atIndex(Some(&low_depths), 6);
                encoder.setFragmentBuffer_offset_atIndex(Some(&scenery), 0, 1);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&plane).cast(), std::mem::size_of_val(&plane), 2);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 3);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&lens).cast(), std::mem::size_of::<Lens>(), 0);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
                encoder.endEncoding();
            }
        }
        commands.commit();
        self.committed("depth of field", &commands);
        self.depth_of_field.pending = Some(target);
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols() as f32, H as f32]);
    }

    /// The layer over the open pass's twin (its pass's first draw after the light, the mist and the
    /// motion blur, `DepthOfField::pending`).
    pub(super) fn apply_depth_of_field(&mut self, encoder: &Encoder) {
        let (Some([.., apply]), Some(pictures)) = (self.depth_of_field_pipelines(), self.depth_of_field.pictures.clone()) else { return };
        encoder.setRenderPipelineState(&apply);
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        // SAFETY: texture 0 as the shader declares it, the twin's size.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&pictures.layer), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
    }
}
