//! The volumetric fire's passes (render/fire.rs, fire.metal): the burning bodies' fluids stepped by
//! compute kernels, all of them together, then their fires and the light they throw drawn small into
//! one texture from the depth twin and scaled up into a picture each, after the 3D scene's bodies;
//! and the pictures laid over the twin where the game draws the flame.

use super::*;
use crate::render::fire::{Burn, Grid, LIGHTS, NOISE, Quality, Ways};

type Kernel = Retained<ProtocolObject<dyn MTLComputePipelineState>>;

/// The kernels in the order of `KERNELS`, then the picture's pipeline and the one over the twin.
pub(super) struct Pipelines {
    kernels: [Kernel; KERNELS.len()],
    picture: Pipeline,
    upscale: Pipeline,
    over: Pipeline,
}
// SAFETY: Metal's pipeline states may be used from any thread (Apple's documentation).
unsafe impl Send for Pipelines {}

const KERNELS: [&str; 20] = [
    "fire_new", "fire_fuel", "fire_curl", "fire_move", "fire_spread", "fire_press", "fire_settle", "fire_carry", "fire_burn", "fire_light", "fire_where", "fire_find", "fire_reset",
    "fire_tiles", "fire_half", "fire_lift", "fire_glow_layers", "fire_air", "fire_finish", "fire_halfway",
];
const NEW: usize = 0;
const FUEL: usize = 1;
const CURL: usize = 2;
const MOVE: usize = 3;
const SPREAD: usize = 4;
const PRESS: usize = 5;
const SETTLE: usize = 6;
const CARRY: usize = 7;
const BURN: usize = 8;
const LIGHT: usize = 9;
const WHERE: usize = 10;
const FIND: usize = 11;
const RESET: usize = 12;
const TILES: usize = 13;
const HALF: usize = 14;
const LIFT: usize = 15;
const LAYERS: usize = 16;
const AIR: usize = 17;
const FINISH: usize = 18;
const HALFWAY: usize = 19;

/// The fine grid's tiles (fire.metal, `FIRE_TILES`), and a tile's cells.
const TILE: [usize; 3] = [8, 8, 4];
fn tile_count(grid: Grid) -> usize {
    let fine = grid.fine();
    (0..3).map(|k| fine[k] / TILE[k]).product()
}

/// The flow's grid's groups, of as many cells as a tile (fire.metal, `FIRE_GROUPS`).
fn group_count(grid: Grid) -> usize {
    (0..3).map(|k| grid.low[k] / TILE[k]).product()
}

/// The layers each light is summed up in, for all lights (fire.metal, `FIRE_LAYERS`).
const LIGHT_LAYERS: usize = 12 * LIGHTS;

/// The rounds of pressure a step takes on the grid half as fine, then on the flow's (even: they end
/// in the texture they started in).
fn rounds(quality: Quality) -> [usize; 2] {
    match quality {
        Quality::High => [10, 4],
        Quality::Medium | Quality::Low => [6, 2],
    }
}

/// What makes the pipelines, for a thread of its own: made at the first fire, they would hold the
/// battle up for a moment.
struct Ahead {
    library: Retained<ProtocolObject<dyn MTLLibrary>>,
    samples: usize,
}
// SAFETY: a Metal library may be used from any thread (Apple's documentation).
unsafe impl Send for Ahead {}

impl Ahead {
    fn compile(self) -> Result<Pipelines, String> {
        let device = &crate::platform::mac::display::metal()?.device;
        let mut kernels = Vec::with_capacity(KERNELS.len());
        for name in KERNELS {
            kernels.push(device.newComputePipelineStateWithFunction_error(&*function(&self.library, name)?).map_err(|e| format!("no pipeline {name}: {e}"))?);
        }
        let make = |fragment: &str, formats: &[MTLPixelFormat], twin: bool| -> Result<Pipeline, String> {
            let d = MTLRenderPipelineDescriptor::new();
            d.setVertexFunction(Some(&*function(&self.library, "vertex_full")?));
            d.setFragmentFunction(Some(&*function(&self.library, fragment)?));
            for (i, f) in formats.iter().enumerate() {
                // SAFETY: indexes below 8 exist.
                unsafe { d.colorAttachments().objectAtIndexedSubscript(i) }.setPixelFormat(*f);
            }
            if twin {
                d.setRasterSampleCount(self.samples);
                d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            }
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
        };
        Ok(Pipelines {
            kernels: kernels.try_into().map_err(|_| "kernels missing")?,
            picture: make("fragment_fire", &[MTLPixelFormat::RG11B10Float, MTLPixelFormat::RG16Float, MTLPixelFormat::R32Float], false)?,
            upscale: make("fragment_fire_upscale", &[MTLPixelFormat::RG11B10Float, MTLPixelFormat::RG16Float], false)?,
            over: make("fragment_fire_over", &[MTLPixelFormat::BGRA8Unorm], true)?,
        })
    }
}

/// One fire's grids on the GPU.
struct Volume {
    flow: [Texture; 2],
    pressure: [Texture; 2],
    spread: Texture,
    /// The pressure and what flows out on a grid half as fine each way.
    half_pressure: [Texture; 2],
    half_spread: Texture,
    curl: Texture,
    heat: [Texture; 2],
    carried: Texture,
    /// Where there is hot gas (`fire_where`).
    places: Texture,
    /// The same without the blocks around (`fire_find`).
    found: Texture,
    fuel: Buffer,
    /// What each tile of the fine grid holds, and those a step works out (`fire_tiles`).
    tiles: Buffer,
    work: Buffer,
    /// The same for the groups of the flow's (`fire_air`).
    air: Buffer,
    air_work: Buffer,
    lights: Buffer,
    /// Which of `heat` holds the latest.
    latest: usize,
    /// Its picture of this frame (its colour; what shows through it and its light), and their first pixel in the twin.
    picture: Option<(Texture, Texture, [usize; 2])>,
    shown: bool,
    /// What its picture was drawn for.
    drawn: Option<Drawn>,
    /// What its grids hold is another fire's or nothing yet.
    unused: bool,
}

#[derive(Default)]
pub(super) struct Fire {
    ahead: Option<std::sync::mpsc::Receiver<Result<Pipelines, String>>>,
    pipelines: Option<Pipelines>,
    noise: Option<Texture>,
    /// By the fires' numbers (`Burn::number`), and grids of fires gone out, for the next.
    volumes: HashMap<u64, Volume>,
    spare: Vec<Volume>,
    /// The small pictures of all of them, one below the other: the same two, and the depths seen.
    small: Option<[Texture; 3]>,
}

/// What a picture depends on besides the fluid and what stands before the fire: where on the twin it
/// is, the view (without the time) and the twin's, and how strong the fire is.
#[derive(Clone, Copy, PartialEq)]
struct Drawn {
    place: [usize; 4],
    view: [[f32; 4]; 5],
    fit: [f32; 6],
    strength: f32,
}

/// The shader's `Fire`.
type Params = [[f32; 4]; 4];

fn volume_texture(device: &ProtocolObject<dyn MTLDevice>, format: MTLPixelFormat, [w, h, d]: [usize; 3], storage: MTLStorageMode) -> Option<Texture> {
    // SAFETY: plain descriptor setters.
    unsafe {
        let t = MTLTextureDescriptor::new();
        t.setTextureType(MTLTextureType::MTLTextureType3D);
        t.setPixelFormat(format);
        t.setWidth(w);
        t.setHeight(h);
        t.setDepth(d);
        t.setUsage(if storage == MTLStorageMode::Private { MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite } else { MTLTextureUsage::ShaderRead });
        t.setStorageMode(storage);
        device.newTextureWithDescriptor(&t)
    }
}

impl Volume {
    fn new(device: &ProtocolObject<dyn MTLDevice>, grid: Grid) -> Option<Volume> {
        let blocks = grid.low.map(|n| n / 2);
        let low = |format| volume_texture(device, format, grid.low, MTLStorageMode::Private);
        let half = || volume_texture(device, MTLPixelFormat::R16Float, blocks, MTLStorageMode::Private);
        let fine = || volume_texture(device, MTLPixelFormat::RG16Float, grid.fine(), MTLStorageMode::Private);
        let private = |bytes| device.newBufferWithLength_options(bytes, MTLResourceOptions::MTLResourceStorageModePrivate);
        Some(Volume {
            flow: [low(MTLPixelFormat::RGBA16Float)?, low(MTLPixelFormat::RGBA16Float)?],
            pressure: [low(MTLPixelFormat::R16Float)?, low(MTLPixelFormat::R16Float)?],
            spread: low(MTLPixelFormat::R16Float)?,
            half_pressure: [half()?, half()?],
            half_spread: half()?,
            curl: low(MTLPixelFormat::RGBA16Float)?,
            heat: [fine()?, fine()?],
            carried: fine()?,
            places: volume_texture(device, MTLPixelFormat::R8Unorm, blocks, MTLStorageMode::Private)?,
            found: volume_texture(device, MTLPixelFormat::R8Unorm, blocks, MTLStorageMode::Private)?,
            tiles: private(4 * 2 * tile_count(grid))?,
            work: private(4 * (3 + tile_count(grid)))?,
            air: private(4 * group_count(grid))?,
            air_work: private(4 * (3 + group_count(grid)))?,
            fuel: private(4 * grid.fine().iter().product::<usize>())?,
            lights: private(16 * (2 * LIGHTS + LIGHT_LAYERS))?,
            latest: 0,
            picture: None,
            shown: false,
            drawn: None,
            unused: true,
        })
    }
}

/// A compute encoder with its dispatches written short.
struct Steps<'a> {
    encoder: Retained<ProtocolObject<dyn MTLComputeCommandEncoder>>,
    kernels: &'a [Kernel; KERNELS.len()],
}

fn extent([width, height, depth]: [usize; 3]) -> MTLSize {
    MTLSize { width, height, depth }
}

impl Steps<'_> {
    fn set(&self, kernel: usize, textures: &[&Texture]) {
        self.encoder.setComputePipelineState(&self.kernels[kernel]);
        for (i, t) in textures.iter().enumerate() {
            // SAFETY: as the kernel declares them (fire.metal), live until the commands are done.
            unsafe { self.encoder.setTexture_atIndex(Some(t), i) };
        }
    }
    /// The kernel over `size` threads, with its textures from 0 on and its buffers and values as set.
    fn run(&self, kernel: usize, textures: &[&Texture], size: [usize; 3]) {
        self.set(kernel, textures);
        let group = if size[2] > 1 { [8, 8, 4] } else { [size[0].min(64), 1, 1] };
        self.encoder.dispatchThreads_threadsPerThreadgroup(extent(size), extent(group));
    }
    /// The kernel over the tiles listed in `work`, a threadgroup each.
    fn run_tiles(&self, kernel: usize, textures: &[&Texture], work: &Buffer) {
        self.set(kernel, textures);
        self.buffer(work, 2);
        // SAFETY: `work` begins with the three counts of threadgroups (`fire_tiles`).
        unsafe { self.encoder.dispatchThreadgroupsWithIndirectBuffer_indirectBufferOffset_threadsPerThreadgroup(work, 0, extent(TILE)) };
    }
    /// What comes after sees what was written before: the dispatches between two of these run at once.
    fn barrier(&self) {
        // SAFETY: a plain call.
        unsafe { self.encoder.memoryBarrierWithScope(MTLBarrierScope::Textures | MTLBarrierScope::Buffers) };
    }
    fn buffer(&self, b: &Buffer, index: usize) {
        // SAFETY: as the kernels declare it.
        unsafe { self.encoder.setBuffer_offset_atIndex(Some(b), 0, index) };
    }
    fn values<T>(&self, v: &T, index: usize) {
        // SAFETY: plain values of the kernels' parameters, copied here.
        unsafe { self.encoder.setBytes_length_atIndex(NonNull::from(v).cast(), std::mem::size_of::<T>(), index) };
    }
}

/// A fire's fluid to be moved on this frame.
struct Going<'a> {
    volume: &'a mut Volume,
    burn: &'a Burn,
    points: Buffer,
    new: bool,
}

impl Going<'_> {
    /// The parameters of its step `n`.
    fn params(&self, n: u32) -> Params {
        let b = self.burn;
        // The box's move counts once, with the first step.
        let shift = if n == 0 { b.shift.map(|v| v as f32) } else { [0.0; 3] };
        [
            [b.step, b.metre, b.time + n as f32 * b.step, b.strength],
            [shift[0], shift[1], shift[2], b.seed],
            [b.origin[0], b.origin[1], b.origin[2], (self.new && n == 0) as u8 as f32],
            b.head,
        ]
    }
    /// The box's move for step `n`, and `last`.
    fn shift(&self, n: u32, last: bool) -> [i32; 4] {
        let [x, y, z] = if n == 0 { self.burn.shift } else { [0; 3] };
        [x, y, z, last as i32]
    }
}

/// Moves the fires' fluids on by their steps. All of them go through each stage together, so the
/// GPU works on them at once, not on one small grid after another.
fn step_all(steps: &Steps, grid: Grid, fires: &mut [Going], noise: &Texture) {
    let (low, blocks) = (grid.low, grid.low.map(|n| n / 2));
    let [half_rounds, last_rounds] = rounds(crate::state().fire_quality);
    for g in fires.iter().filter(|g| g.new) {
        let v = &g.volume;
        steps.buffer(&v.fuel, 0);
        steps.buffer(&v.tiles, 1);
        steps.buffer(&v.air, 2);
        steps.run(NEW, &[&v.heat[0], &v.heat[1], &v.carried], grid.fine());
    }
    steps.barrier();
    for g in fires.iter().filter(|g| !g.burn.points.is_empty()) {
        steps.buffer(&g.points, 0);
        steps.buffer(&g.volume.fuel, 1);
        steps.buffer(&g.volume.tiles, 2);
        steps.run(FUEL, &[], [g.burn.points.len(), 1, 1]);
    }
    for n in 0..fires.iter().map(|g| g.burn.steps).max().unwrap_or(0) {
        let going = || fires.iter().filter(move |g| n < g.burn.steps);
        for g in going() {
            steps.buffer(&g.volume.work, 0);
            steps.buffer(&g.volume.air_work, 1);
            steps.run(RESET, &[], [1, 1, 1]);
        }
        steps.barrier();
        for g in going() {
            steps.buffer(&g.volume.air, 0);
            steps.buffer(&g.volume.air_work, 1);
            steps.values(&g.shift(n, false), 2);
            steps.run(AIR, &[&g.volume.places], [group_count(grid), 1, 1]);
        }
        steps.barrier();
        for g in going() {
            steps.run_tiles(CURL, &[&g.volume.flow[0], &g.volume.curl], &g.volume.air_work);
        }
        steps.barrier();
        for g in going() {
            let v = &g.volume;
            steps.values(&g.params(n), 0);
            steps.run_tiles(MOVE, &[&v.flow[0], &v.heat[v.latest], &v.curl, noise, &v.flow[1]], &v.air_work);
            steps.buffer(&v.tiles, 0);
            steps.buffer(&v.work, 1);
            steps.values(&g.shift(n, n + 1 == g.burn.steps), 2);
            steps.run(TILES, &[&v.places], [tile_count(grid), 1, 1]);
        }
        steps.barrier();
        for g in going() {
            let v = &g.volume;
            steps.values(&g.params(n), 0);
            steps.run_tiles(SPREAD, &[&v.flow[1], &v.heat[v.latest], &v.spread], &v.air_work);
        }
        steps.barrier();
        for g in going() {
            steps.run(HALF, &[&g.volume.spread, &g.volume.half_spread], blocks);
        }
        for round in 0..half_rounds {
            steps.barrier();
            for g in going() {
                let v = &g.volume;
                let [x, y, z, new] = if round == 0 { g.shift(n, g.new && n == 0).map(|v| v as f32) } else { [0.0; 4] };
                steps.values(&[0.5 * x, 0.5 * y, 0.5 * z, new], 0);
                steps.run(PRESS, &[&v.half_pressure[round % 2], &v.half_spread, &v.half_pressure[1 - round % 2]], blocks);
            }
        }
        steps.barrier();
        for g in going() {
            steps.run(LIFT, &[&g.volume.half_pressure[0], &g.volume.pressure[0], &g.volume.pressure[1]], low);
        }
        for round in 0..last_rounds {
            steps.barrier();
            for g in going() {
                let v = &g.volume;
                steps.run_tiles(FINISH, &[&v.pressure[round % 2], &v.spread, &v.pressure[1 - round % 2]], &v.air_work);
            }
        }
        steps.barrier();
        for g in going() {
            let v = &g.volume;
            steps.run_tiles(SETTLE, &[&v.flow[1], &v.pressure[0], &v.flow[0]], &v.air_work);
        }
        steps.barrier();
        for g in going() {
            let v = &g.volume;
            steps.values(&g.params(n), 0);
            steps.run_tiles(CARRY, &[&v.flow[0], &v.heat[v.latest], noise, &v.carried], &v.work);
        }
        steps.barrier();
        for g in going() {
            let v = &g.volume;
            steps.values(&g.params(n), 0);
            steps.buffer(&v.fuel, 1);
            steps.values(&g.shift(n, n + 1 == g.burn.steps), 3);
            steps.run_tiles(BURN, &[&v.flow[0], &v.heat[v.latest], noise, &v.carried, &v.heat[1 - v.latest]], &v.work);
        }
        steps.barrier();
        for g in fires.iter_mut().filter(|g| n < g.burn.steps) {
            let [x, y, z, _] = g.shift(n, false);
            g.volume.latest = 1 - g.volume.latest;
            let v = &*g.volume;
            // Pictures between two states need the places of both.
            steps.values(&[x as f32, y as f32, z as f32, (grid.every > 1) as u8 as f32], 0);
            steps.run(FIND, &[&v.heat[v.latest], &v.found, &v.heat[1 - v.latest]], blocks);
            if g.burn.toward < 1.0 && n + 1 == g.burn.steps {
                steps.values(&g.params(n), 0);
                steps.run_tiles(HALFWAY, &[&v.flow[0], &v.heat[1 - v.latest], &v.heat[v.latest], &v.carried], &v.work);
            }
        }
        steps.barrier();
        for g in fires.iter().filter(|g| n < g.burn.steps) {
            steps.run(WHERE, &[&g.volume.found, &g.volume.places], blocks);
        }
        steps.barrier();
    }
    // The light of the last step, eased over all of them.
    let lit = || fires.iter().filter(|g| g.burn.steps > 0);
    for g in lit() {
        let v = &g.volume;
        steps.buffer(&v.lights, 0);
        steps.run(LAYERS, &[&v.heat[v.latest], &v.places], [LIGHT_LAYERS, 1, 1]);
    }
    steps.barrier();
    for g in lit() {
        let mut params = g.params(0);
        params[0][0] *= g.burn.steps as f32;
        steps.buffer(&g.volume.lights, 0);
        steps.values(&params, 1);
        steps.run(LIGHT, &[], [LIGHTS, 1, 1]);
    }
}

/// A pass that writes all of `targets`.
fn picture_pass(commands: &ProtocolObject<dyn MTLCommandBuffer>, targets: &[&Texture]) -> Option<Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>> {
    let pass = MTLRenderPassDescriptor::renderPassDescriptor();
    for (i, t) in targets.iter().enumerate() {
        // SAFETY: indexes below 8 exist.
        let c = unsafe { pass.colorAttachments().objectAtIndexedSubscript(i) };
        c.setTexture(Some(t));
        c.setLoadAction(MTLLoadAction::DontCare);
        c.setStoreAction(MTLStoreAction::Store);
    }
    commands.renderCommandEncoderWithDescriptor(&pass)
}

impl Fire {
    fn ready(&mut self) -> bool {
        if self.pipelines.is_none() {
            if let Some(Ok(made)) = self.ahead.take().map(|a| a.recv()) {
                self.pipelines = made.map_err(|e| eprintln!("gorky17: warning: the fire: {e}")).ok();
            }
        }
        self.pipelines.is_some()
    }
}

impl Renderer {
    /// Starts making the fire's pipelines, on a thread of its own.
    pub(super) fn prepare_fire(&mut self) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let ahead = Ahead { library: self.library.clone(), samples: self.samples };
        // Nobody waits for it when the renderer is gone.
        std::thread::spawn(move || _ = sender.send(ahead.compile()));
        self.fire.ahead = Some(receiver);
    }

    /// The frame's fires, after the 3D scene's bodies: each one's fluid moved on, and its picture
    /// drawn as `ways` (the camera) sees it, for `fire_over`. False when there can be none.
    pub fn fire_pass(&mut self, target: Mem, burns: &[Burn], ways: &Ways) -> bool {
        let Some(index) = self.target_index(target.surface) else { return false };
        if !self.depth_ready || self.plain || !self.fire.ready() {
            return false;
        }
        let gone: Vec<u64> = self.fire.volumes.keys().copied().filter(|n| burns.iter().all(|b| b.number != *n)).collect();
        for number in gone {
            let volume = self.fire.volumes.remove(&number);
            if self.fire.spare.len() < 2 {
                self.fire.spare.extend(volume);
            }
        }
        if burns.is_empty() {
            return true;
        }
        let grid = crate::state().fire_quality.grid();
        let device = self.device.clone();
        if self.fire.noise.is_none() {
            let bytes = crate::render::fire::noise();
            self.fire.noise = volume_texture(&device, MTLPixelFormat::RGBA8Snorm, [NOISE; 3], MTLStorageMode::Shared).inspect(|t| {
                let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: NOISE, height: NOISE, depth: NOISE } };
                // SAFETY: `bytes` holds NOISE levels of NOISE rows of NOISE texels of 4 bytes; the texture is new.
                unsafe { t.replaceRegion_mipmapLevel_slice_withBytes_bytesPerRow_bytesPerImage(region, 0, 0, NonNull::new(bytes.as_ptr() as *mut std::ffi::c_void).unwrap(), 4 * NOISE, 4 * NOISE * NOISE) };
            });
        }
        let Some(noise) = self.fire.noise.clone() else { return false };
        // The pass ends: the pictures read the depth twin.
        self.end_pass();
        let Some(commands) = command_buffer(&self.queue) else { return false };
        let shift = self.world_shift.unwrap_or([0.0; 2]);
        let fit = self.shifted_fit(shift);
        let (w, h) = (self.targets[index].color.width(), self.targets[index].color.height());
        let bodies = self.outlines.clone().unwrap_or_else(|| self.white.clone());
        let Some(pipelines) = self.fire.pipelines.as_ref() else { return false };
        let Some(encoder) = commands.computeCommandEncoderWithDispatchType(MTLDispatchType::Concurrent) else { return false };
        let steps = Steps { encoder, kernels: &pipelines.kernels };
        for burn in burns {
            if !self.fire.volumes.contains_key(&burn.number) {
                let Some(volume) = self.fire.spare.pop().or_else(|| Volume::new(&device, grid)) else { continue };
                self.fire.volumes.insert(burn.number, Volume { unused: true, drawn: None, ..volume });
            }
        }
        let mut fires = Vec::with_capacity(burns.len());
        for (number, volume) in &mut self.fire.volumes {
            volume.shown = false;
            let Some(burn) = burns.iter().find(|b| b.number == *number) else { continue };
            volume.unused |= burn.new;
            if burn.steps > 0 {
                let new = std::mem::take(&mut volume.unused);
                fires.push(Going { points: buffer(&device, &burn.points), volume, burn, new });
            }
        }
        step_all(&steps, grid, &mut fires, &noise);
        steps.encoder.endEncoding();
        // Two command buffers, so that `--log-frame-timing` tells the fluid from the pictures.
        commands.commit();
        let fluid = commands;
        let Some(commands) = command_buffer(&self.queue) else { return false };
        // How many of the twin's pixels a small picture's is wide.
        let per = ((w as f32 / cols() as f32 * grid.pixel).round() as usize).clamp(1, 6);
        let mut seen = Vec::with_capacity(burns.len());
        let mut below = [0, 0];
        for burn in burns {
            let Some(volume) = self.fire.volumes.get_mut(&burn.number) else { continue };
            // Where the fire and its light can reach on the twin.
            let Some([x0, y0, x1, y1]) = burn.reach(ways) else { continue };
            let on_twin = |v: f32, shift: f32, game: usize, twin: usize| ((v + shift) * twin as f32 / game as f32).clamp(0.0, twin as f32);
            let (x0, x1) = (on_twin(x0, shift[0], cols(), w).floor() as usize, on_twin(x1, shift[0], cols(), w).ceil() as usize);
            let (y0, y1) = (on_twin(y0, shift[1], H, h).floor() as usize, on_twin(y1, shift[1], H, h).ceil() as usize);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            // In steps, as the reach changes with every sway: not a new picture each frame.
            let size = [(x1 - x0).next_multiple_of(128).min(w), (y1 - y0).next_multiple_of(128).min(h)];
            let first = [x0.min(w - size[0]), y0.min(h - size[1])];
            // A picture stands until the next tick (60 a second, whatever the frame rate) or it is seen from elsewhere: a body moves too little in between to show.
            let mut view = burn.view(ways, first.map(|v| v as f32));
            view[4][3] = 0.0;
            let now = Some(Drawn { place: [first[0], first[1], size[0], size[1]], view, fit, strength: burn.strength });
            if !burn.moved && volume.drawn == now && volume.picture.is_some() {
                volume.shown = true;
                continue;
            }
            volume.drawn = now;
            let kept = volume.picture.take().filter(|p| [p.0.width(), p.0.height()] == size);
            let made = kept.map(|p| (p.0, p.1)).or_else(|| {
                let make = |format| texture(&device, format, size[0], size[1], MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
                Some((make(MTLPixelFormat::RG11B10Float)?, make(MTLPixelFormat::RG16Float)?))
            });
            let Some((fire, light)) = made else { continue };
            volume.picture = Some((fire, light, first));
            let small = size.map(|n| n.div_ceil(per));
            seen.push((burn, small, below[1]));
            below = [below[0].max(small[0]), below[1] + small[1]];
        }
        if seen.is_empty() {
            self.committed("fire fluid", &fluid);
            return true;
        }
        let large = |t: &[Texture; 3]| t[0].width() >= below[0] && t[0].height() >= below[1];
        if !self.fire.small.as_ref().is_some_and(large) {
            let make = |format| texture(&device, format, below[0].next_multiple_of(128), below[1].next_multiple_of(256), MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
            self.fire.small = (|| Some([make(MTLPixelFormat::RG11B10Float)?, make(MTLPixelFormat::RG16Float)?, make(MTLPixelFormat::R32Float)?]))();
        }
        let Some(small) = &self.fire.small else { return false };
        let Some(encoder) = picture_pass(&commands, &[&small[0], &small[1], &small[2]]) else { return false };
        encoder.setRenderPipelineState(&pipelines.picture);
        for (burn, size, top) in &seen {
            let Some(volume) = self.fire.volumes.get(&burn.number) else { continue };
            let Some((_, _, first)) = &volume.picture else { continue };
            let params: Params = [[burn.step, burn.metre, burn.time, burn.strength], [per as f32, *top as f32, burn.toward, burn.seed], [burn.origin[0], burn.origin[1], burn.origin[2], 0.0], burn.head];
            let view = burn.view(ways, first.map(|v| v as f32));
            encoder.setViewport(MTLViewport { originX: 0.0, originY: *top as f64, width: size[0] as f64, height: size[1] as f64, znear: 0.0, zfar: 1.0 });
            encoder.setScissorRect(MTLScissorRect { x: 0, y: *top, width: size[0], height: size[1] });
            // SAFETY: textures and buffers as the shader declares them.
            unsafe {
                let gas = if burn.toward < 1.0 { &volume.carried } else { &volume.heat[volume.latest] };
                for (i, t) in [&self.depth, gas, &noise, &bodies, &volume.places].into_iter().enumerate() {
                    encoder.setFragmentTexture_atIndex(Some(t), i);
                }
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&view).cast(), std::mem::size_of_val(&view), 0);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 1);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of_val(&params), 2);
                encoder.setFragmentBuffer_offset_atIndex(Some(&volume.lights), 0, 3);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            }
        }
        encoder.endEncoding();
        for (burn, size, top) in &seen {
            let Some(volume) = self.fire.volumes.get_mut(&burn.number) else { continue };
            let Some((fire, light, first)) = &volume.picture else { continue };
            let Some(encoder) = picture_pass(&commands, &[fire, light]) else { continue };
            let view = burn.view(ways, first.map(|v| v as f32));
            let from_small = [per as f32, *top as f32, size[0] as f32, size[1] as f32];
            encoder.setRenderPipelineState(&pipelines.upscale);
            // SAFETY: the picture is written whole (one triangle over all); textures and values as
            // the shader declares them.
            unsafe {
                for (i, t) in [&self.depth, &small[0], &small[1], &small[2]].into_iter().enumerate() {
                    encoder.setFragmentTexture_atIndex(Some(t), i);
                }
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&view).cast(), std::mem::size_of_val(&view), 0);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&from_small).cast(), std::mem::size_of_val(&from_small), 1);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            }
            encoder.endEncoding();
            volume.shown = true;
        }
        commands.commit();
        self.committed("fire fluid", &fluid);
        self.committed("fire picture", &commands);
        true
    }

    /// The fire `number`'s picture of this frame over `target`'s twin, as one of its draws.
    pub fn fire_over(&mut self, target: Mem, depth: Option<Mem>, number: u64) {
        let Some((fire, light, first)) = self.fire.volumes.get(&number).filter(|v| v.shown).and_then(|v| v.picture.clone()) else { return };
        self.before_3d(target, depth);
        let encoder = self.encoder(target, depth);
        let Some(pipelines) = self.fire.pipelines.as_ref() else { return };
        let rect = MTLScissorRect { x: first[0], y: first[1], width: fire.width(), height: fire.height() };
        if rect.x + rect.width > self.size.0 as usize || rect.y + rect.height > self.size.1 as usize {
            return; // the twin has another size since
        }
        encoder.setRenderPipelineState(&pipelines.over);
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        encoder.setScissorRect(rect);
        let origin = [first[0] as f32, first[1] as f32, 0.0, 0.0];
        // SAFETY: textures and values as the shader declares them.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&fire), 0);
            encoder.setFragmentTexture_atIndex(Some(&light), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&origin).cast(), std::mem::size_of_val(&origin), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.setScissorRect(MTLScissorRect { x: 0, y: 0, width: self.size.0 as usize, height: self.size.1 as usize });
        self.mark_newer(target.surface);
        let game = |v: usize, twin: u32, game: usize| v as f32 * game as f32 / twin as f32;
        self.drawn_over(target.surface, [
            game(rect.x, self.size.0, cols()) - 1.0,
            game(rect.y, self.size.1, H) - 1.0,
            game(rect.x + rect.width, self.size.0, cols()) + 1.0,
            game(rect.y + rect.height, self.size.1, H) + 1.0,
        ]);
    }
}
