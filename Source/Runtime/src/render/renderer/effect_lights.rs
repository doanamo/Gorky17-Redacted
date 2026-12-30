//! The passes of the light of attacks and fire (render/effect_lights.rs, effect_lights.metal): the casters around the
//! two strongest lights into cubes of depths, which way the smooth models face, the light on what is seen at every
//! other pixel, that scaled up by depth, and laid over the twin.

use super::*;
use crate::render::effect_lights::{CUBES, Frame};
use crate::render::models::SmoothModel;
use std::rc::Rc;

/// A cube's side, in texels.
const SIDE: usize = 512;
/// The light is worked out for one pixel in this many each way.
const EVERY: usize = 2;

pub(super) struct EffectLights {
    /// None once they failed.
    pipelines: Option<Option<Pipelines>>,
    cubes: Option<Texture>,
    /// The light at every `EVERY`th pixel with its depths, and at each.
    pictures: Option<[Texture; 2]>,
    /// The smooth models' normals at every `EVERY`th pixel, with their depths.
    normals: Option<[Texture; 2]>,
    /// The frame's smooth models with normals, each with its shift on the screen.
    pub(super) models: Vec<(Rc<SmoothModel>, [f32; 2])>,
}

#[derive(Clone)]
struct Pipelines {
    cube: Pipeline,
    normals: Pipeline,
    light: Pipeline,
    upscale: Pipeline,
    apply: Sampled,
}

impl EffectLights {
    pub(super) fn new() -> EffectLights {
        EffectLights { pipelines: None, cubes: None, pictures: None, normals: None, models: Vec::new() }
    }

    /// The twins have another size.
    pub(super) fn resized(&mut self) {
        self.pictures = None;
        self.normals = None;
    }
}

impl Renderer {
    fn effect_lights_pipelines(&mut self) -> Option<Pipelines> {
        if self.effect_lights.pipelines.is_none() {
            let make = |vertex: &str, fragment: Option<&str>, format: MTLPixelFormat, twin: Option<usize>| -> Result<Pipeline, String> {
                let d = MTLRenderPipelineDescriptor::new();
                d.setVertexFunction(Some(&*function(&self.library, vertex)?));
                if let Some(fragment) = fragment {
                    d.setFragmentFunction(Some(&*function(&self.library, fragment)?));
                    // SAFETY: attachment 0 exists.
                    unsafe { d.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(format);
                } else {
                    // Its vertices choose the cube's side they are drawn into.
                    // SAFETY: a plain setter; triangles are what is drawn with it.
                    unsafe { d.setInputPrimitiveTopology(MTLPrimitiveTopologyClass::Triangle) };
                }
                if fragment.is_none() || twin.is_some() || vertex == "vertex_3d_smooth" {
                    d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
                }
                d.setRasterSampleCount(twin.unwrap_or(1));
                self.device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {}: {e}", fragment.unwrap_or(vertex)))
            };
            let made = (|| {
                Ok::<_, String>(Pipelines {
                    cube: make("vertex_effect_cube", None, MTLPixelFormat::Invalid, None)?,
                    normals: make("vertex_3d_smooth", Some("fragment_effect_normals"), MTLPixelFormat::RGBA16Float, None)?,
                    light: make("vertex_full", Some("fragment_effect_lights"), MTLPixelFormat::RGBA32Float, None)?,
                    upscale: make("vertex_full", Some("fragment_effect_upscale"), MTLPixelFormat::RG11B10Float, None)?,
                    apply: Sampled::new(self.samples, |n| make("vertex_full", Some("fragment_apply_effect_lights"), MTLPixelFormat::BGRA8Unorm, Some(n)))?,
                })
            })();
            self.effect_lights.pipelines = Some(made.map_err(|e| eprintln!("gorky17: warning: the light of attacks: {e}")).ok());
        }
        self.effect_lights.pipelines.clone().flatten()
    }

    fn effect_lights_textures(&mut self, w: usize, h: usize) -> Option<(Texture, [Texture; 2], [Texture; 2])> {
        let device = &self.device;
        let kept = &mut self.effect_lights;
        if kept.cubes.is_none() {
            // SAFETY: plain descriptor setters.
            kept.cubes = unsafe {
                let d = MTLTextureDescriptor::textureCubeDescriptorWithPixelFormat_size_mipmapped(MTLPixelFormat::Depth32Float, SIDE, false);
                d.setTextureType(MTLTextureType::CubeArray);
                d.setArrayLength(CUBES);
                d.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
                d.setStorageMode(MTLStorageMode::Private);
                device.newTextureWithDescriptor(&d)
            };
        }
        if kept.pictures.as_ref().is_none_or(|p| (p[1].width(), p[1].height()) != (w, h)) {
            let make = |format, w, h| texture(device, format, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
            kept.pictures = make(MTLPixelFormat::RGBA32Float, w.div_ceil(EVERY), h.div_ceil(EVERY)).zip(make(MTLPixelFormat::RG11B10Float, w, h)).map(|(low, full)| [low, full]);
        }
        if kept.normals.is_none() {
            let make = |format| texture(device, format, w.div_ceil(EVERY), h.div_ceil(EVERY), MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
            kept.normals = make(MTLPixelFormat::RGBA16Float).zip(make(MTLPixelFormat::Depth32Float)).map(|(n, d)| [n, d]);
        }
        Some((kept.cubes.clone()?, kept.pictures.clone()?, kept.normals.clone()?))
    }

    /// The frame's lights over `target`'s twin as it is now, with the light or the mist still waiting for it.
    pub fn effect_lights_pass(&mut self, target: Mem, depth: Option<Mem>, frame: &Frame) {
        let models = std::mem::take(&mut self.effect_lights.models);
        let Some(index) = self.target_index(target.surface) else { return };
        if !self.depth_ready || self.plain {
            return;
        }
        let (w, h) = (self.targets[index].color.width(), self.targets[index].color.height());
        let (Some(pipelines), Some((cubes, [low, full], [normals, normal_depths]))) = (self.effect_lights_pipelines(), self.effect_lights_textures(w, h)) else { return };
        // The pass ends: the shader reads the depth twin.
        self.settle_light();
        self.end_pass();
        let Some(commands) = command_buffer(&self.queue) else { return };
        // (The pass has ended: the models' values go into buffers of their own.)
        let models: Vec<_> = models.iter().map(|(m, shift)| {
            let mut draw = self.model_draw(m);
            draw.shift = *shift;
            draw
        }).collect();
        let casters = buffer(&self.device, &frame.casters);
        let cube_state = self.cached_depth_state(D3DCMP_LESSEQUAL, true);
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: the attachments exist; the buffers as the shader declares them, `casters` holding as many points as are drawn.
        unsafe {
            let d = pass.depthAttachment();
            d.setTexture(Some(&cubes));
            d.setLoadAction(MTLLoadAction::Clear);
            d.setClearDepth(1.0);
            d.setStoreAction(MTLStoreAction::Store);
            pass.setRenderTargetArrayLength(6 * CUBES);
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
            if !frame.casters.is_empty() {
                encoder.setRenderPipelineState(&pipelines.cube);
                encoder.setDepthStencilState(Some(&cube_state));
                encoder.setCullMode(MTLCullMode::None);
                encoder.setVertexBuffer_offset_atIndex(Some(&casters), 0, 0);
                encoder.setVertexBytes_length_atIndex(NonNull::from(&frame.params).cast(), std::mem::size_of_val(&frame.params), 1);
                encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(MTLPrimitiveType::Triangle, 0, frame.casters.len(), 6 * CUBES);
            }
            encoder.endEncoding();
        }
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachment 0 exists; the models' buffers as `draw_model` sets them.
        unsafe {
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            c.setTexture(Some(&normals));
            c.setLoadAction(MTLLoadAction::Clear);
            c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
            c.setStoreAction(MTLStoreAction::Store);
            let d = pass.depthAttachment();
            d.setTexture(Some(&normal_depths));
            d.setLoadAction(MTLLoadAction::Clear);
            d.setClearDepth(1.0);
            d.setStoreAction(MTLStoreAction::Store);
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
            encoder.setRenderPipelineState(&pipelines.normals);
            encoder.setDepthStencilState(Some(&cube_state));
            encoder.setDepthClipMode(MTLDepthClipMode::Clamp);
            // Each of its pixels on the middle of the one the light is worked out at (`fragment_effect_lights`).
            let every = EVERY as f64;
            let off = 0.5 - ((every * 0.5).floor() + 0.5) / every;
            encoder.setViewport(MTLViewport { originX: off, originY: off, width: w as f64 / every, height: h as f64 / every, znear: 0.0, zfar: 1.0 });
            let point_size = 1.0f32;
            encoder.setVertexBytes_length_atIndex(NonNull::from(&point_size).cast(), 4, 1);
            models.iter().for_each(|m| self.draw_model(&encoder, m));
            encoder.endEncoding();
        }
        let into = |t: &Texture| {
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            // SAFETY: attachment 0 exists. Every pixel is written.
            let c = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
            c.setTexture(Some(t));
            c.setLoadAction(MTLLoadAction::DontCare);
            c.setStoreAction(MTLStoreAction::Store);
            commands.renderCommandEncoderWithDescriptor(&pass)
        };
        let fit = self.shifted_fit(self.world_shift.unwrap_or([0.0; 2]));
        let scale = EVERY as f32;
        let r = frame.receivers;
        let feet = buffer(&self.device, if r.feet.is_empty() { &[[0.0f32; 4]][..] } else { &r.feet });
        // As the shadow pass has them: stand-ins the shader doesn't read without the upscaled depths.
        let fine = self.plane_depth_state.as_ref().zip(self.background_map.as_ref()).and_then(|(p, m)| Some((m.fine_depths.clone()?, m.depths.as_ref()?.0.clone(), p.params)));
        let (fine_depths, low_depths, plane) = fine.unwrap_or_else(|| (self.shrunk_color.clone(), self.shrunk_color.clone(), [0.0; 18]));
        // SAFETY: textures and buffers as the shaders declare them (`params` are the shadow pass's own bytes).
        unsafe {
            let Some(encoder) = into(&low) else { return };
            encoder.setRenderPipelineState(&pipelines.light);
            encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
            encoder.setFragmentTexture_atIndex(Some(&cubes), 1);
            encoder.setFragmentTexture_atIndex(Some(&normals), 2);
            encoder.setFragmentTexture_atIndex(Some(&normal_depths), 3);
            encoder.setFragmentTexture_atIndex(Some(&fine_depths), 5);
            encoder.setFragmentTexture_atIndex(Some(&low_depths), 6);
            encoder.setFragmentBuffer_offset_atIndex(Some(&r.scenery), 0, 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::new(r.params.as_ptr() as *mut std::ffi::c_void).unwrap(), r.params.len(), 1);
            encoder.setFragmentBuffer_offset_atIndex(Some(&feet), 0, 2);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 3);
            encoder.setFragmentBuffer_offset_atIndex(Some(&r.smooth), 0, 4);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&scale).cast(), 4, 5);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&plane).cast(), std::mem::size_of_val(&plane), 6);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&frame.params).cast(), std::mem::size_of_val(&frame.params), 7);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            encoder.endEncoding();
            let Some(encoder) = into(&full) else { return };
            encoder.setRenderPipelineState(&pipelines.upscale);
            encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
            encoder.setFragmentTexture_atIndex(Some(&low), 1);
            encoder.setFragmentTexture_atIndex(Some(&fine_depths), 5);
            encoder.setFragmentTexture_atIndex(Some(&low_depths), 6);
            encoder.setFragmentBuffer_offset_atIndex(Some(&r.scenery), 0, 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::new(r.params.as_ptr() as *mut std::ffi::c_void).unwrap(), r.params.len(), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 3);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&scale).cast(), 4, 5);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&plane).cast(), std::mem::size_of_val(&plane), 6);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            encoder.endEncoding();
        }
        commands.commit();
        self.committed("effect lights", &commands);
        let encoder = self.encoder(target, depth);
        encoder.setRenderPipelineState(pipelines.apply.of(&self.pass));
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        // SAFETY: texture 0 as the shader declares it.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&full), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols() as f32, H as f32]);
    }
}
