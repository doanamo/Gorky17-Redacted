//! The ground mist's passes (render/mist.rs, mist.metal): the mist worked out at a share of the
//! twin's resolution from the depth twin, scaled up by depth, and laid over the twin as the first
//! draw of its next pass, after the shadow pass's light (the multisampled twin is loaded and
//! stored there anyway).

use super::*;
use crate::render::mist::Frame;

/// The mist is worked out at every Nth twin pixel each way: it has no fine detail, and its edges
/// at what stands in it come from the depths when it is scaled up. At every second where the twin
/// is small.
const SCALE: usize = 3;
const SMALL: usize = 1200;

pub(super) struct Mist {
    /// `fragment_mist_low`, `fragment_mist_even`, `fragment_mist_upscale`, `fragment_apply_mist` and
    /// `fragment_mist_other`; None once they failed.
    pipelines: Option<Option<[Pipeline; 5]>>,
    /// The low mist, its depths, the low mist evened out, where an edge is near, and what lies
    /// across it with its depth; and the mist at the twin's size.
    low: Option<[Texture; 6]>,
    pub(super) full: Option<Texture>,
    /// The painted light of the map it is of, and the pattern (the clouds').
    glow: Option<(u64, Texture)>,
    /// How the drift goes around the scenery of the map it is of.
    around: Option<(u64, Texture)>,
    pattern: Option<Texture>,
    /// The lumps' pattern, in space, and a stand-in for the shadow map where there is none.
    detail: Option<Texture>,
    no_shadows: Option<Texture>,
    /// The wake's pictures, each rewritten once the GPU is done with it, and the one that holds
    /// the latest (by its number).
    flows: Reuse<Texture>,
    flow: Option<(u64, Texture)>,
    /// The twin whose next pass is to have the mist laid over it first (`apply_mist`).
    pub(super) pending: Option<Mem>,
    /// Whether this frame's mist is worked out: what is drawn from then on can take it.
    fresh: bool,
    /// The frame's draws that must show through the mist (`Layer::Through`), drawn once more
    /// over it; and whether that is being done now.
    through: Vec<Through>,
    pub(super) again: bool,
}

/// A draw kept to be drawn once more over the mist: as `Renderer::draw` took it.
struct Through {
    target: Mem,
    depth: Option<Mem>,
    kind: u32,
    vertices: Vec<Vertex>,
    indices: Option<Vec<u16>>,
    states: BTreeMap<u32, u32>,
    texture: Option<TextureSource>,
}

/// How much of what must show through the mist is drawn over it again, where the mist hides all.
/// The shader's `fragment_3d` takes the layers' numbers: 1 under the mist with a blend by alpha,
/// 2 over it again with such a blend, 3 over it again with another.
const BLEND_BY_ALPHA: (u32, u32) = (5, 6);

impl Mist {
    pub(super) fn new() -> Mist {
        Mist { pipelines: None, low: None, full: None, glow: None, around: None, pattern: None, detail: None, no_shadows: None, flows: Reuse::new(), flow: None, pending: None, fresh: false, through: Vec::new(), again: false }
    }

    /// The twins have another size: the mist's pictures are made anew.
    pub(super) fn resized(&mut self) {
        self.low = None;
        self.full = None;
        self.pending = None;
    }
}

fn filled(device: &ProtocolObject<dyn MTLDevice>, format: MTLPixelFormat, w: usize, h: usize, bytes: &[u8]) -> Option<Texture> {
    let t = texture(device, format, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).ok()?;
    fill(&t, w, h, bytes);
    Some(t)
}

fn fill(t: &Texture, w: usize, h: usize, bytes: &[u8]) {
    assert!(w * h > 0 && bytes.len() % (w * h) == 0);
    let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
    // SAFETY: `bytes` holds h rows of w texels, and no command buffer still reads the texture (new, or
    // given back by `Reuse`).
    unsafe { t.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, NonNull::new(bytes.as_ptr() as *mut std::ffi::c_void).unwrap(), bytes.len() / h) };
}

impl Renderer {
    /// A frame is over (a Flip): its mist and what was kept for it are no longer of use.
    pub fn mist_frame_over(&mut self) {
        self.mist.fresh = false;
        self.mist.through.clear();
    }

    /// A draw the game makes under the mist that must show through it (render/mist.rs, `Layer::Through`:
    /// the battle's squares) is kept, to be drawn once more over the mist.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn note_for_mist(&mut self, target: Mem, depth: Option<Mem>, kind: u32, vertices: &[Vertex], indices: Option<&[u16]>, states: &BTreeMap<u32, u32>, texture: Option<TextureSource>) {
        if crate::render::mist::layer() == crate::render::mist::Layer::Through && !self.mist.again && !self.mist.fresh && self.mist.through.len() < 4096 {
            self.mist.through.push(Through { target, depth, kind, vertices: vertices.to_vec(), indices: indices.map(<[u16]>::to_vec), states: states.clone(), texture });
        }
    }

    /// Where a draw with `blend` lies in the mist, for `fragment_3d`: 0 as drawn; 1 a draw that
    /// lies on the ground but is drawn after the mist (blood): it takes the mist over it; 2 and 3
    /// one drawn once more over the mist: as much of it as the mist hid.
    pub(super) fn mist_layer(&self, blend: BlendKey) -> u32 {
        let by_alpha = blend.enabled && (blend.source, blend.destination) == BLEND_BY_ALPHA;
        if self.mist.again {
            return if by_alpha { 2 } else { 3 };
        }
        (self.mist.fresh && by_alpha && crate::render::mist::layer() == crate::render::mist::Layer::Under) as u32
    }

    fn mist_pipelines(&mut self) -> Option<[Pipeline; 5]> {
        if self.mist.pipelines.is_none() {
            let make = |fragment: &str, formats: &[MTLPixelFormat], over_twin: bool| -> Result<Pipeline, String> {
                let d = MTLRenderPipelineDescriptor::new();
                d.setVertexFunction(Some(&*function(&self.library, "vertex_full")?));
                d.setFragmentFunction(Some(&*function(&self.library, fragment)?));
                for (i, f) in formats.iter().enumerate() {
                    // SAFETY: indexes below 8 exist.
                    let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(i) };
                    a.setPixelFormat(*f);
                    if over_twin {
                        // Premultiplied: the mist's colour plus what it leaves of the twin's.
                        a.setBlendingEnabled(true);
                        a.setSourceRGBBlendFactor(MTLBlendFactor::One);
                        a.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
                        a.setSourceAlphaBlendFactor(MTLBlendFactor::Zero);
                        a.setDestinationAlphaBlendFactor(MTLBlendFactor::One);
                    }
                }
                if over_twin {
                    d.setRasterSampleCount(self.samples);
                    d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
                }
                self.device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
            };
            let made = (|| {
                Ok::<_, String>([
                    make("fragment_mist_low", &[MTLPixelFormat::RGBA16Float, MTLPixelFormat::R32Float], false)?,
                    make("fragment_mist_even", &[MTLPixelFormat::RGBA16Float, MTLPixelFormat::R8Unorm], false)?,
                    make("fragment_mist_upscale", &[MTLPixelFormat::RGBA8Unorm], false)?,
                    make("fragment_apply_mist", &[MTLPixelFormat::BGRA8Unorm], true)?,
                    make("fragment_mist_other", &[MTLPixelFormat::RGBA16Float, MTLPixelFormat::R32Float], false)?,
                ])
            })();
            self.mist.pipelines = Some(made.map_err(|e| eprintln!("gorky17: warning: the ground mist: {e}")).ok());
        }
        self.mist.pipelines.clone().flatten()
    }

    /// The mist over `target`'s twin as it is now (render/mist.rs, after the 3D scene's bodies): worked
    /// out from the depth twin in a command buffer of its own, and laid over the twin when its
    /// next pass opens (`apply_mist`).
    pub fn mist_pass(&mut self, target: Mem, frame: &Frame) {
        let Some(index) = self.target_index(target.surface) else { return };
        if !self.depth_ready || self.plain {
            return;
        }
        let Some([low_pipeline, even_pipeline, upscale_pipeline, _, other_pipeline]) = self.mist_pipelines() else { return };
        let device = self.device.clone();
        if self.mist.glow.as_ref().is_none_or(|g| g.0 != frame.glow.key) {
            let g = &frame.glow;
            self.mist.glow = filled(&device, MTLPixelFormat::RGBA8Unorm, g.width, g.height, &g.values).map(|t| (g.key, t));
        }
        if self.mist.around.as_ref().is_none_or(|a| a.0 != frame.around.key) {
            let a = &frame.around;
            self.mist.around = filled(&device, MTLPixelFormat::R16Snorm, a.width, a.height, &a.values).map(|t| (a.key, t));
        }
        if self.mist.pattern.is_none() {
            use crate::render::clouds::{PATTERN, pattern};
            self.mist.pattern = filled(&device, MTLPixelFormat::R16Unorm, PATTERN, PATTERN, &pattern().iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        }
        if let Some(f) = frame.flow.as_ref().filter(|f| self.mist.flow.as_ref().is_none_or(|have| have.0 != f.version)) {
            let fits = |t: &Texture| (t.width(), t.height()) == (f.width, f.height);
            let made = match self.mist.flows.take_fitting(fits) {
                Some(t) => {
                    fill(&t, f.width, f.height, &f.bytes);
                    Some(t)
                }
                None => filled(&device, MTLPixelFormat::RGBA16Unorm, f.width, f.height, &f.bytes),
            };
            self.mist.flow = made.map(|t| (f.version, t));
        }
        if self.mist.detail.is_none() {
            let [dw, dh, dd] = crate::render::mist::DETAIL;
            let bytes = crate::render::mist::detail();
            // SAFETY: plain descriptor setters; `bytes` holds dd levels of dh rows of dw texels, and the
            // texture is new, so nothing reads it yet.
            self.mist.detail = unsafe {
                let d = MTLTextureDescriptor::new();
                d.setTextureType(MTLTextureType::MTLTextureType3D);
                d.setPixelFormat(MTLPixelFormat::R8Unorm);
                d.setWidth(dw);
                d.setHeight(dh);
                d.setDepth(dd);
                d.setUsage(MTLTextureUsage::ShaderRead);
                d.setStorageMode(MTLStorageMode::Shared);
                device.newTextureWithDescriptor(&d).inspect(|t| {
                    let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: dw, height: dh, depth: dd } };
                    t.replaceRegion_mipmapLevel_slice_withBytes_bytesPerRow_bytesPerImage(region, 0, 0, NonNull::new(bytes.as_ptr() as *mut std::ffi::c_void).unwrap(), dw, dw * dh);
                })
            };
        }
        if self.mist.no_shadows.is_none() {
            self.mist.no_shadows = texture(&device, MTLPixelFormat::Depth32Float, 1, 1, MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
        }
        let (Some((_, glow)), Some((_, around)), Some(pattern), Some(detail), Some(no_shadows)) = (self.mist.glow.clone(), self.mist.around.clone(), self.mist.pattern.clone(), self.mist.detail.clone(), self.mist.no_shadows.clone()) else { return };
        // The shadow pass's map and parameters; without it stand-ins the shader doesn't read.
        let (shadow_map, shadow_params) = match &frame.shadows {
            Some((map, params)) => (map.clone(), params.clone()),
            None => (no_shadows, vec![0u8; 256]),
        };
        // Without a wake a stand-in the shader doesn't read.
        let flow = self.mist.flow.as_ref().filter(|_| frame.flow.is_some()).map_or_else(|| pattern.clone(), |f| f.1.clone());
        let (scenery, _) = self.scenery_values(frame.depths);
        // The pass ends: the shader reads the depth twin. A light waiting for the twin's next pass
        // goes on waiting, and the mist joins it.
        self.end_pass();
        let (w, h) = (self.targets[index].color.width(), self.targets[index].color.height());
        let scale = if h < SMALL { 2 } else { SCALE };
        // One more each way: the low pixels lie fixed on the map (below), up to a pixel off the screen's.
        let (lw, lh) = (w.div_ceil(scale) + 1, h.div_ceil(scale) + 1);
        let target_of = |format, w, h| texture(&device, format, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
        if self.mist.low.as_ref().is_none_or(|l| (l[0].width(), l[0].height()) != (lw, lh)) {
            self.mist.low = (|| Some([target_of(MTLPixelFormat::RGBA16Float, lw, lh)?, target_of(MTLPixelFormat::R32Float, lw, lh)?, target_of(MTLPixelFormat::RGBA16Float, lw, lh)?, target_of(MTLPixelFormat::R8Unorm, lw, lh)?, target_of(MTLPixelFormat::RGBA16Float, lw, lh)?, target_of(MTLPixelFormat::R32Float, lw, lh)?]))();
        }
        if self.mist.full.as_ref().is_none_or(|t| (t.width(), t.height()) != (w, h)) {
            self.mist.full = target_of(MTLPixelFormat::RGBA8Unorm, w, h);
        }
        let (Some([low, low_depth, even, edges, other, other_depth]), Some(full)) = (self.mist.low.clone(), self.mist.full.clone()) else { return };
        let Some(commands) = command_buffer(&self.queue) else { return };
        let fit = self.shifted_fit(self.world_shift.unwrap_or([0.0; 2]));
        // The shader's `MistGrid`: where the twin's first pixel lies on the map, in twin pixels (the
        // camera, less the world's shift), as whole low pixels and the rest.
        let shift = self.world_shift.unwrap_or([0.0; 2]);
        let first = [((frame.params[0] - shift[0]) * w as f32 / cols() as f32).round() as i64, ((frame.params[1] - shift[1]) * h as f32 / H as f32).round() as i64];
        let (off, cell) = (first.map(|v| v.rem_euclid(scale as i64) as f32), first.map(|v| v.div_euclid(scale as i64).rem_euclid(4) as f32));
        // The background's upscaled depths, their edges, the map's own depths and where the plane drew
        // them, as the shadow pass takes them; else stand-ins the shader doesn't read.
        let fine = self.plane_depth_state.as_ref().zip(self.background_map.as_ref()).and_then(|(p, m)| Some((m.fine_depths.clone()?, m.fine_edges.clone()?, m.depths.as_ref()?.0.clone(), p.params)));
        let has_fine = fine.is_some();
        let (fine_depths, fine_edges, map_depths, plane) = fine.unwrap_or_else(|| (pattern.clone(), pattern.clone(), pattern.clone(), [0.0; 18]));
        let grid = [scale as f32, has_fine as u8 as f32, off[0], off[1], cell[0], cell[1], 0.0, 0.0];
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachments 0 and 1 exist; textures and buffers as the shaders declare them, and
        // every pixel of the targets is written (one triangle over all).
        unsafe {
            for (i, t) in [&low, &low_depth].into_iter().enumerate() {
                let c = pass.colorAttachments().objectAtIndexedSubscript(i);
                c.setTexture(Some(t));
                c.setLoadAction(MTLLoadAction::DontCare);
                c.setStoreAction(MTLStoreAction::Store);
            }
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
            encoder.setRenderPipelineState(&low_pipeline);
            encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
            encoder.setFragmentTexture_atIndex(Some(&pattern), 1);
            encoder.setFragmentTexture_atIndex(Some(&glow), 2);
            encoder.setFragmentTexture_atIndex(Some(&flow), 3);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&frame.params).cast(), std::mem::size_of_val(&frame.params), 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&grid).cast(), std::mem::size_of_val(&grid), 2);
            encoder.setFragmentBuffer_offset_atIndex(Some(&scenery), 0, 3);
            encoder.setFragmentTexture_atIndex(Some(&detail), 4);
            encoder.setFragmentTexture_atIndex(Some(&shadow_map), 5);
            encoder.setFragmentTexture_atIndex(Some(&around), 6);
            encoder.setFragmentBytes_length_atIndex(NonNull::new(shadow_params.as_ptr() as *mut std::ffi::c_void).unwrap(), shadow_params.len(), 4);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            encoder.endEncoding();
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            for (i, t) in [&even, &edges].into_iter().enumerate() {
                let c = pass.colorAttachments().objectAtIndexedSubscript(i);
                c.setTexture(Some(t));
                c.setLoadAction(MTLLoadAction::DontCare);
                c.setStoreAction(MTLStoreAction::Store);
            }
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
            encoder.setRenderPipelineState(&even_pipeline);
            encoder.setFragmentTexture_atIndex(Some(&low), 0);
            encoder.setFragmentTexture_atIndex(Some(&low_depth), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&frame.params).cast(), std::mem::size_of_val(&frame.params), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            encoder.endEncoding();
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            for (i, t) in [&other, &other_depth].into_iter().enumerate() {
                let c = pass.colorAttachments().objectAtIndexedSubscript(i);
                c.setTexture(Some(t));
                c.setLoadAction(MTLLoadAction::DontCare);
                c.setStoreAction(MTLStoreAction::Store);
            }
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
            encoder.setRenderPipelineState(&other_pipeline);
            encoder.setFragmentTexture_atIndex(Some(&even), 0);
            encoder.setFragmentTexture_atIndex(Some(&low_depth), 1);
            encoder.setFragmentTexture_atIndex(Some(&edges), 2);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&frame.params).cast(), std::mem::size_of_val(&frame.params), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            encoder.endEncoding();
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            c.setTexture(Some(&full));
            c.setLoadAction(MTLLoadAction::DontCare);
            c.setStoreAction(MTLStoreAction::Store);
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
            encoder.setRenderPipelineState(&upscale_pipeline);
            encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
            encoder.setFragmentTexture_atIndex(Some(&even), 1);
            encoder.setFragmentTexture_atIndex(Some(&low_depth), 2);
            encoder.setFragmentTexture_atIndex(Some(&edges), 3);
            encoder.setFragmentTexture_atIndex(Some(&fine_depths), 4);
            encoder.setFragmentTexture_atIndex(Some(&fine_edges), 5);
            encoder.setFragmentTexture_atIndex(Some(&map_depths), 6);
            encoder.setFragmentTexture_atIndex(Some(&other), 7);
            encoder.setFragmentTexture_atIndex(Some(&other_depth), 8);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&plane).cast(), std::mem::size_of_val(&plane), 4);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&grid).cast(), std::mem::size_of_val(&grid), 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&frame.params).cast(), std::mem::size_of_val(&frame.params), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 2);
            encoder.setFragmentBuffer_offset_atIndex(Some(&scenery), 0, 3);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            encoder.endEncoding();
        }
        commands.commit();
        if let Some((_, t)) = self.mist.flow.take_if(|_| frame.flow.is_some()) {
            // Kept in use until this command buffer is done; the latest stays at hand.
            self.mist.flows.keep(t.clone(), commands.clone());
            self.mist.flow = frame.flow.as_ref().map(|f| (f.version, t));
        }
        self.committed("mist", &commands);
        self.mist.pending = Some(target);
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols() as f32, H as f32]);
        self.mist.fresh = true;
        // What must show through the mist, once more over it: the twin's next pass opens with the
        // mist, and these follow, behind the bodies drawn since.
        let through = std::mem::take(&mut self.mist.through);
        self.mist.again = true;
        for t in &through {
            self.draw(t.target, t.depth, t.kind, &t.vertices, t.indices.as_deref(), &t.states, t.texture, None, None);
        }
        self.mist.again = false;
    }

    /// The mist over the open pass's twin (its pass's first draw after the light, `Mist::pending`).
    pub(super) fn apply_mist(&mut self, encoder: &Encoder) {
        let (Some([_, _, _, apply, _]), Some(full)) = (self.mist_pipelines(), self.mist.full.clone()) else { return };
        encoder.setRenderPipelineState(&apply);
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        // SAFETY: texture 0 as the shader declares it, the twin's size.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&full), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
    }
}
