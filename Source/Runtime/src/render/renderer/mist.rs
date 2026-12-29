//! The ground mist's passes (render/mist.rs, mist.metal): the mist worked out at a share of the
//! twin's resolution from the depth twin, scaled up by depth, and laid over the twin as the first
//! draw of its next pass, after the shadow pass's light (the twin is loaded and stored there
//! anyway).

use super::*;
use crate::render::mist::{Frame, Params};
use crate::render::shadows::map::ForMist;

/// The mist is worked out at every Nth twin pixel each way: it has no fine detail, and its edges
/// at what stands in it come from the depths when it is scaled up. At every second where the twin
/// is small.
const SCALE: usize = 3;
const SMALL: usize = 1200;

/// The grid of the light in the mist (`mist_light`): game pixels a side of a column, and its
/// levels by height.
const COLUMN: usize = 4;
const LEVELS: usize = 16;

pub(super) struct Mist {
    /// `mist_fill` and `mist_light`, and the grids they fill: how much mist each cell has, and its
    /// light; None once the kernels failed.
    lighting: Option<Option<[fire::Kernel; 2]>>,
    dense: Option<Texture>,
    lights: Option<Texture>,
    /// `fragment_mist_low`, `fragment_mist_even`, `fragment_mist_upscale` and `fragment_apply_mist`;
    /// None once they failed.
    pipelines: Option<Option<[Pipeline; 4]>>,
    /// The low mist, its depths, the low mist evened out and where an edge is near, and the mist at
    /// the twin's size.
    low: Option<(Texture, Texture, Texture, Texture)>,
    pub(super) full: Option<Texture>,
    /// The painted light of the map it is of, and the patterns: the clouds', and the wisps' own.
    glow: Option<(u64, Texture)>,
    /// How the drift goes around the scenery of the map it is of.
    around: Option<(u64, Texture)>,
    /// The floors of the walking map it is of.
    floors: Option<(u64, Texture)>,
    pattern: Option<Texture>,
    wisps: Option<Texture>,
    /// The lumps' pattern, in space, and a stand-in for the shadow map where there is none.
    detail: Option<Texture>,
    no_shadows: Option<Texture>,
    no_owners: Option<Texture>,
    /// The wake's pictures, each rewritten once the GPU is done with it, and the one that holds
    /// the latest (by its number).
    flows: Reuse<Texture>,
    flow: Option<(u64, Texture)>,
    /// The twin whose next pass is to have the mist laid over it first (`apply_mist`).
    pub(super) pending: Option<Mem>,
    /// Whether `Renderer::light` holds the clouds' rays of that mist's frame.
    rays: bool,
    /// Whether this frame's mist is worked out: what is drawn from then on can take it.
    fresh: bool,
    /// What it was worked out from.
    sources: Option<Sources>,
    /// The frame's draws that must show through the mist (`Layer::Through`), drawn once more
    /// over it; and whether that is being done now.
    through: Vec<Through>,
    pub(super) again: bool,
}

/// What the frame's mist is worked out from, for a body fading out to get its own (`own_mist`).
#[derive(Clone)]
struct Sources {
    params: Params,
    fit: [f32; 6],
    grid: [f32; 8],
    volume: [f32; 8],
    plane: PlaneParams,
    scenery: Buffer,
    wisps: Texture,
    glow: Texture,
    flow: Texture,
    detail: Texture,
    lights: Texture,
    around: Texture,
    floors: Texture,
    fine_depths: Texture,
    fine_edges: Texture,
    map_depths: Texture,
    facing: Texture,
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
    model: Option<std::rc::Rc<crate::render::models::SmoothModel>>,
}

/// How much of what must show through the mist is drawn over it again, where the mist hides all.
/// The shader's `fragment_3d` takes the layers' numbers: 1 over the mist again with a blend by alpha,
/// 2 with another.
const BLEND_BY_ALPHA: (u32, u32) = (5, 6);

impl Mist {
    pub(super) fn new() -> Mist {
        Mist { lighting: None, dense: None, lights: None, pipelines: None, low: None, full: None, glow: None, around: None, floors: None, pattern: None, wisps: None, detail: None, no_shadows: None, no_owners: None, flows: Reuse::new(), flow: None, pending: None, rays: false, fresh: false, sources: None, through: Vec::new(), again: false }
    }

    /// The twins have another size: the mist's pictures are made anew.
    pub(super) fn resized(&mut self) {
        self.low = None;
        self.full = None;
        self.pending = None;
    }
}

pub(super) fn filled(device: &ProtocolObject<dyn MTLDevice>, format: MTLPixelFormat, w: usize, h: usize, bytes: &[u8]) -> Option<Texture> {
    let t = texture(device, format, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).ok()?;
    fill(&t, w, h, bytes);
    Some(t)
}

pub(super) fn fill(t: &Texture, w: usize, h: usize, bytes: &[u8]) {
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
        self.mist.sources = None;
        self.mist.through.clear();
    }

    /// A draw the game makes under the mist that must show through it (render/mist.rs, `Layer::Through`:
    /// the battle's squares) is kept, to be drawn once more over the mist.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn note_for_mist(&mut self, target: Mem, depth: Option<Mem>, kind: u32, vertices: &[Vertex], indices: Option<&[u16]>, states: &BTreeMap<u32, u32>, texture: Option<TextureSource>, model: Option<&std::rc::Rc<crate::render::models::SmoothModel>>) {
        if crate::render::mist::layer() == crate::render::mist::Layer::Through && !self.mist.again && !self.mist.fresh && self.mist.through.len() < 4096 {
            self.mist.through.push(Through { target, depth, kind, vertices: vertices.to_vec(), indices: indices.map(<[u16]>::to_vec), states: states.clone(), texture, model: model.cloned() });
        }
    }

    /// Where a draw with `blend` lies in the mist, for `fragment_3d`: 0 as drawn; 1 and 2
    /// one drawn once more over the mist: as much of it as the mist hid.
    pub(super) fn mist_layer(&self, blend: BlendKey) -> u32 {
        let by_alpha = blend.enabled && (blend.source, blend.destination) == BLEND_BY_ALPHA;
        match self.mist.again {
            true if by_alpha => 1,
            true => 2,
            false => 0,
        }
    }

    fn mist_pipelines(&mut self) -> Option<[Pipeline; 4]> {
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
                ])
            })();
            self.mist.pipelines = Some(made.map_err(|e| eprintln!("gorky17: warning: the ground mist: {e}")).ok());
        }
        self.mist.pipelines.clone().flatten()
    }

    /// The kernels that work out how much mist there is and the light in it, and the grids they fill.
    fn mist_lights(&mut self) -> Option<([fire::Kernel; 2], Texture, Texture)> {
        if self.mist.lighting.is_none() {
            let make = |name: &str| function(&self.library, name).and_then(|f| self.device.newComputePipelineStateWithFunction_error(&f).map_err(|e| format!("no pipeline {name}: {e}")));
            let made = make("mist_fill").and_then(|fill| Ok([fill, make("mist_light")?]));
            self.mist.lighting = Some(made.map_err(|e| eprintln!("gorky17: warning: the light in the mist: {e}")).ok());
        }
        // One column more each way: they lie fixed on the map, up to a column off the screen.
        let size = [cols().div_ceil(COLUMN) + 1, H.div_ceil(COLUMN) + 1, LEVELS];
        if self.mist.lights.as_ref().is_none_or(|t| [t.width(), t.height(), t.depth()] != size) {
            self.mist.dense = fire::volume_texture(&self.device, MTLPixelFormat::R16Float, size, MTLStorageMode::Private);
            self.mist.lights = fire::volume_texture(&self.device, MTLPixelFormat::RGBA16Float, size, MTLStorageMode::Private);
        }
        Some((self.mist.lighting.clone()??, self.mist.dense.clone()?, self.mist.lights.clone()?))
    }

    /// The mist over `target`'s twin as it is now (render/mist.rs, after the 3D scene's bodies): worked
    /// out from the depth twin in a command buffer of its own, and laid over the twin when its
    /// next pass opens (`apply_mist`).
    pub fn mist_pass(&mut self, target: Mem, frame: &Frame) {
        let Some(index) = self.target_index(target.surface) else { return };
        if !self.depth_ready || self.plain {
            return;
        }
        if self.mist_pipelines().is_none() {
            return;
        }
        let Some(([filling, lighting], dense, lights)) = self.mist_lights() else { return };
        let device = self.device.clone();
        if self.mist.glow.as_ref().is_none_or(|g| g.0 != frame.glow.key) {
            let g = &frame.glow;
            self.mist.glow = filled(&device, MTLPixelFormat::RGBA8Unorm, g.width, g.height, &g.values).map(|t| (g.key, t));
        }
        if self.mist.around.as_ref().is_none_or(|a| a.0 != frame.around.key) {
            let a = &frame.around;
            self.mist.around = filled(&device, MTLPixelFormat::R16Snorm, a.width, a.height, &a.values).map(|t| (a.key, t));
        }
        match frame.floors {
            Some(f) if self.mist.floors.as_ref().is_none_or(|have| have.0 != f.key) => {
                self.mist.floors = filled(&device, MTLPixelFormat::R16Unorm, f.width, f.height, &f.depths.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).map(|t| (f.key, t));
            }
            None => self.mist.floors = None,
            _ => {}
        }
        if self.mist.pattern.is_none() {
            use crate::render::clouds::{PATTERN, WISPS, pattern, wisps};
            let bytes = |values: &[u16]| values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
            let values = pattern();
            self.mist.wisps = filled(&device, MTLPixelFormat::R16Unorm, WISPS, WISPS, &bytes(&wisps(&values)));
            self.mist.pattern = filled(&device, MTLPixelFormat::RG16Unorm, PATTERN, PATTERN, &bytes(&values));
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
            self.mist.no_owners = texture(&device, MTLPixelFormat::R16Uint, 1, 1, MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
        }
        let (Some((_, glow)), Some((_, around)), Some(pattern), Some(wisps), Some(detail), Some(no_shadows), Some(no_owners)) = (self.mist.glow.clone(), self.mist.around.clone(), self.mist.pattern.clone(), self.mist.wisps.clone(), self.mist.detail.clone(), self.mist.no_shadows.clone(), self.mist.no_owners.clone()) else { return };
        // What the shadow pass found; without it stand-ins the shader doesn't read.
        let shadows = frame.shadows.clone().unwrap_or_else(|| ForMist { map: no_shadows, owners: no_owners, facing: pattern.clone(), params: vec![0u8; 512], feet: Vec::new() });
        let feet = if shadows.feet.is_empty() { vec![[0.0; 4]] } else { shadows.feet };
        // Metal takes up to 4 KB as they are.
        let feet_buffer = (std::mem::size_of_val(&feet[..]) > 4096).then(|| buffer(&device, &feet));
        // Without a wake a stand-in the shader doesn't read.
        let flow = self.mist.flow.as_ref().filter(|_| frame.flow.is_some()).map_or_else(|| pattern.clone(), |f| f.1.clone());
        let (scenery, _) = self.scenery_values(frame.depths);
        // The clouds over the mist; without them (their `kind` 0) a stand-in the shader doesn't read.
        let sky = frame.clouds.map_or_else(|| pattern.clone(), |(_, share)| self.cloud_maps(share).0);
        let cloud_params = frame.clouds.map_or([0.0; 26], |(p, _)| *p);
        // The pass ends: the shader reads the depth twin. A light waiting for the twin's next pass
        // goes on waiting, and the mist joins it.
        self.end_pass();
        let (w, h) = (self.targets[index].color.width(), self.targets[index].color.height());
        let scale = if h < SMALL { 2 } else { SCALE };
        // One more each way: the low pixels lie fixed on the map (below), up to a pixel off the screen's.
        let (lw, lh) = (w.div_ceil(scale) + 1, h.div_ceil(scale) + 1);
        let target_of = |format, w, h| texture(&device, format, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
        if self.mist.low.as_ref().is_none_or(|l| (l.0.width(), l.0.height()) != (lw, lh)) {
            self.mist.low = (|| Some((target_of(MTLPixelFormat::RGBA16Float, lw, lh)?, target_of(MTLPixelFormat::R32Float, lw, lh)?, target_of(MTLPixelFormat::RGBA16Float, lw, lh)?, target_of(MTLPixelFormat::R8Unorm, lw, lh)?)))();
        }
        if self.mist.full.as_ref().is_none_or(|t| (t.width(), t.height()) != (w, h)) {
            self.mist.full = target_of(MTLPixelFormat::RGBA8Unorm, w, h);
        }
        let Some(full) = self.mist.full.clone() else { return };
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
        // A walking map's floors; else a stand-in the shader doesn't read.
        let floors = self.mist.floors.as_ref().map(|f| f.1.clone());
        let grid = [scale as f32, has_fine as u8 as f32, off[0], off[1], cell[0], cell[1], floors.is_some() as u8 as f32, 0.0];
        let floors = floors.unwrap_or_else(|| pattern.clone());
        // The light in the mist, worked out in its grid first. The columns lie fixed on the map; heights
        // go up to where the steps through the mist start (the shader's `MIST_RISE` times `MIST_TOP`).
        let on_map = [0, 1].map(|i| -frame.params[i].rem_euclid(COLUMN as f32));
        let volume = [on_map[0], on_map[1], COLUMN as f32, 6.0 * frame.params[25], lights.width() as f32, lights.height() as f32, lights.depth() as f32, 0.0];
        let Some(encoder) = commands.computeCommandEncoder() else { return };
        // SAFETY: textures and buffers as the kernels declare them, live until the commands are done.
        unsafe {
            for (i, t) in [&dense, &wisps, &glow, &flow, &detail, &shadows.map, &around, &floors, &sky, &dense, &pattern, &shadows.owners].into_iter().enumerate() {
                encoder.setTexture_atIndex(Some(t), i);
            }
            encoder.setBytes_length_atIndex(NonNull::from(&frame.params).cast(), std::mem::size_of_val(&frame.params), 0);
            encoder.setBytes_length_atIndex(NonNull::from(&volume).cast(), std::mem::size_of_val(&volume), 1);
            encoder.setBytes_length_atIndex(NonNull::from(&grid).cast(), std::mem::size_of_val(&grid), 2);
            match &feet_buffer {
                Some(b) => encoder.setBuffer_offset_atIndex(Some(b), 0, 3),
                None => encoder.setBytes_length_atIndex(NonNull::new(feet.as_ptr() as *mut std::ffi::c_void).unwrap(), std::mem::size_of_val(&feet[..]), 3),
            }
            encoder.setBytes_length_atIndex(NonNull::new(shadows.params.as_ptr() as *mut std::ffi::c_void).unwrap(), shadows.params.len(), 4);
            encoder.setBytes_length_atIndex(NonNull::from(&cloud_params).cast(), std::mem::size_of_val(&cloud_params), 5);
        }
        // A thread a column. The light's go through what the first ones wrote: an encoder's dispatches
        // run one after the other.
        for (kernel, out) in [(&filling, &dense), (&lighting, &lights)] {
            encoder.setComputePipelineState(kernel);
            // SAFETY: as above; the first texture is the one written.
            unsafe { encoder.setTexture_atIndex(Some(out), 0) };
            encoder.dispatchThreads_threadsPerThreadgroup(MTLSize { width: out.width(), height: out.height(), depth: 1 }, MTLSize { width: 8, height: 8, depth: 1 });
        }
        encoder.endEncoding();
        let sources = Sources { params: frame.params, fit, grid, volume, plane, scenery, wisps, glow, flow, detail, lights, around, floors, fine_depths, fine_edges, map_depths, facing: shadows.facing };
        if self.mist_layers(&commands, &sources, &full, false).is_none() {
            return;
        }
        self.mist.sources = Some(sources);
        commands.commit();
        if let Some((_, t)) = self.mist.flow.take_if(|_| frame.flow.is_some()) {
            // Kept in use until this command buffer is done; the latest stays at hand. A picture an
            // earlier frame drew with too is kept once, by its last use: by the earlier it was
            // given back, and overwritten, while the GPU still read it for the later.
            match self.mist.flows.items.iter_mut().find(|(kept, _)| Retained::as_ptr(kept) == Retained::as_ptr(&t)) {
                Some(kept) => kept.1 = commands.clone(),
                None => self.mist.flows.keep(t.clone(), commands.clone()),
            }
            self.mist.flow = frame.flow.as_ref().map(|f| (f.version, t));
        }
        self.committed("mist", &commands);
        self.mist.pending = Some(target);
        // `--shadow-debug` draws into the twin and leaves the light as it was.
        self.mist.rays = frame.clouds.is_some() && crate::state().shadow_debug == 0;
        self.mark_newer(target.surface);
        self.drawn_over(target.surface, [0.0, 0.0, cols() as f32, H as f32]);
        self.mist.fresh = true;
        // What must show through the mist, once more over it: the twin's next pass opens with the
        // mist, and these follow, behind the bodies drawn since.
        let through = std::mem::take(&mut self.mist.through);
        self.mist.again = true;
        for t in &through {
            self.draw(t.target, t.depth, t.kind, &t.vertices, t.indices.as_deref(), &t.states, t.texture, None, None, t.model.as_ref());
        }
        self.mist.again = false;
    }

    /// The mist at every few pixels, evened out, and scaled up into `full` (mist.metal), from the depth twin as
    /// it is now; with `own` only where the body fading out was just drawn.
    fn mist_layers(&mut self, commands: &CommandBuffer, s: &Sources, full: &Texture, own: bool) -> Option<()> {
        let [low_pipeline, even_pipeline, upscale_pipeline, _] = self.mist_pipelines()?;
        let (low, low_depth, even, edges) = self.mist.low.clone()?;
        // Each step reads up to two low pixels around its own, and the low pixels lie up to one off.
        let part = |size, scale, spare| own.then(|| self.own_scissor(size, scale, spare)).flatten();
        let (low_part, full_part) = (part((low.width(), low.height()), s.grid[0] as usize, 6), part((full.width(), full.height()), 1, 2));
        if own && (low_part.is_none() || full_part.is_none()) {
            return None;
        }
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachments 0 and 1 exist; textures and buffers as the shaders declare them, and
        // every pixel of the targets that is read is written (one triangle over all, or over its own part).
        unsafe {
            for (i, t) in [&low, &low_depth].into_iter().enumerate() {
                let c = pass.colorAttachments().objectAtIndexedSubscript(i);
                c.setTexture(Some(t));
                c.setLoadAction(MTLLoadAction::DontCare);
                c.setStoreAction(MTLStoreAction::Store);
            }
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return None };
            if let Some(part) = low_part {
                encoder.setScissorRect(part);
            }
            encoder.setRenderPipelineState(&low_pipeline);
            encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
            encoder.setFragmentTexture_atIndex(Some(&s.wisps), 1);
            encoder.setFragmentTexture_atIndex(Some(&s.glow), 2);
            encoder.setFragmentTexture_atIndex(Some(&s.flow), 3);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&s.params).cast(), std::mem::size_of_val(&s.params), 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&s.fit).cast(), std::mem::size_of_val(&s.fit), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&s.grid).cast(), std::mem::size_of_val(&s.grid), 2);
            encoder.setFragmentBuffer_offset_atIndex(Some(&s.scenery), 0, 3);
            encoder.setFragmentTexture_atIndex(Some(&s.detail), 4);
            encoder.setFragmentTexture_atIndex(Some(&s.lights), 5);
            encoder.setFragmentTexture_atIndex(Some(&s.around), 6);
            encoder.setFragmentTexture_atIndex(Some(&s.floors), 7);
            encoder.setFragmentTexture_atIndex(Some(&s.facing), 8);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&s.volume).cast(), std::mem::size_of_val(&s.volume), 4);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            encoder.endEncoding();
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            for (i, t) in [&even, &edges].into_iter().enumerate() {
                let c = pass.colorAttachments().objectAtIndexedSubscript(i);
                c.setTexture(Some(t));
                c.setLoadAction(MTLLoadAction::DontCare);
                c.setStoreAction(MTLStoreAction::Store);
            }
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return None };
            if let Some(part) = low_part {
                encoder.setScissorRect(part);
            }
            encoder.setRenderPipelineState(&even_pipeline);
            encoder.setFragmentTexture_atIndex(Some(&low), 0);
            encoder.setFragmentTexture_atIndex(Some(&low_depth), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&s.params).cast(), std::mem::size_of_val(&s.params), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            encoder.endEncoding();
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            c.setTexture(Some(full));
            c.setLoadAction(MTLLoadAction::DontCare);
            c.setStoreAction(MTLStoreAction::Store);
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return None };
            if let Some(part) = full_part {
                encoder.setScissorRect(part);
            }
            encoder.setRenderPipelineState(&upscale_pipeline);
            encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
            encoder.setFragmentTexture_atIndex(Some(&even), 1);
            encoder.setFragmentTexture_atIndex(Some(&low_depth), 2);
            encoder.setFragmentTexture_atIndex(Some(&edges), 3);
            encoder.setFragmentTexture_atIndex(Some(&s.fine_depths), 4);
            encoder.setFragmentTexture_atIndex(Some(&s.fine_edges), 5);
            encoder.setFragmentTexture_atIndex(Some(&s.map_depths), 6);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&s.plane).cast(), std::mem::size_of_val(&s.plane), 4);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&s.grid).cast(), std::mem::size_of_val(&s.grid), 0);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&s.params).cast(), std::mem::size_of_val(&s.params), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&s.fit).cast(), std::mem::size_of_val(&s.fit), 2);
            encoder.setFragmentBuffer_offset_atIndex(Some(&s.scenery), 0, 3);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            encoder.endEncoding();
        }
        Some(())
    }

    /// The frame's mist on the body fading out whose depths were just drawn, for its colours (`Own`).
    /// `stands`: its feet as `Params` lists them (render/mist.rs), if known.
    pub fn own_mist(&mut self, stands: Option<[f32; 4]>) {
        let Some(mut s) = self.mist.sources.clone().filter(|_| self.mist.fresh) else { return };
        if let Some(stands) = stands {
            // The only one: it is no caster, and the others' feet are not its.
            s.params[104] = 1.0;
            s.params[108..112].copy_from_slice(&stands);
        }
        self.end_pass();
        let Some(like) = self.mist.full.clone() else { return };
        let (w, h) = (like.width(), like.height());
        if self.own.mist.as_ref().is_none_or(|t| (t.width(), t.height()) != (w, h)) {
            self.own.mist = texture(&self.device, MTLPixelFormat::RGBA8Unorm, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
        }
        let (Some(full), Some(commands)) = (self.own.mist.clone(), command_buffer(&self.queue)) else { return };
        if self.mist_layers(&commands, &s, &full, true).is_none() {
            return;
        }
        commands.commit();
        // The wake's picture is in use until this is done too.
        if let Some(kept) = self.mist.flows.items.iter_mut().find(|(t, _)| Retained::as_ptr(t) == Retained::as_ptr(&s.flow)) {
            kept.1 = commands.clone();
        }
        self.committed("own mist", &commands);
        self.own.misty = true;
    }

    /// Whether the clouds' rays stand before this frame's mist (`fragment_apply_mist`).
    pub(super) fn mist_rays(&self) -> bool {
        self.mist.rays
    }

    /// The mist over the open pass's twin (its pass's first draw after the light, `Mist::pending`).
    pub(super) fn apply_mist(&mut self, encoder: &Encoder) {
        let (Some([_, _, _, apply]), Some(full)) = (self.mist_pipelines(), self.mist.full.clone()) else { return };
        encoder.setRenderPipelineState(&apply);
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        let light = self.light.clone().filter(|l| self.mist.rays && (l.width(), l.height()) == (full.width(), full.height()));
        let rays = light.is_some() as u8 as f32;
        // SAFETY: textures and the buffer as the shader declares them, the twin's size; without rays
        // the light is a stand-in it doesn't read.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&full), 0);
            encoder.setFragmentTexture_atIndex(Some(light.as_ref().unwrap_or(&full)), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&rays).cast(), 4, 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
    }
}
