//! The volumetric fire's passes (render/fire.rs, render/ground_fire.rs, render/flame_jet.rs, render/fire_burst.rs, render/rocket_trail.rs, render/smoke_cloud.rs, fire.metal): the fluids of
//! the burning bodies, the burning ground, the flame throwers' flames, the Molotovs' bursts and the rockets' trails stepped by compute kernels, all of them together, then their fires and the light they throw drawn small into
//! one texture from the depth twin and scaled up into a picture each, after the 3D scene's bodies;
//! and the pictures laid over the twin where the game draws the flame.

use super::*;
use crate::render::fire::{Burn, Fuel, Grid, LIGHTS, NOISE, PUFFS, Puff, Quality, Shape, Ways};
use crate::render::ground_fire;

pub(super) type Kernel = Retained<ProtocolObject<dyn MTLComputePipelineState>>;

/// What one kind of fire needs, made for its grid: the kernels in the order of `KERNELS`, then its
/// picture's pipelines.
struct Kind {
    kernels: [Kernel; KERNELS.len()],
    picture: Pipeline,
    upscale: Pipeline,
    /// The same, added to the other fires' on one body (`own_fire`).
    upscale_added: Pipeline,
}

pub(super) struct Pipelines {
    body: Kind,
    ground: Kind,
    jet: Kind,
    plasma: Kind,
    burst: Kind,
    blast: Kind,
    remains: Kind,
    trail: Kind,
    cloud: Kind,
    /// A picture over the twin.
    over: Sampled,
}

impl Pipelines {
    fn of(&self, grid: Grid) -> &Kind {
        match grid.shape {
            Shape::Body => &self.body,
            Shape::Ground => &self.ground,
            Shape::Jet => &self.jet,
            Shape::Plasma => &self.plasma,
            Shape::Burst => &self.burst,
            Shape::Blast => &self.blast,
            Shape::Remains => &self.remains,
            Shape::Trail => &self.trail,
            Shape::Cloud => &self.cloud,
        }
    }
}
// SAFETY: Metal's pipeline states may be used from any thread (Apple's documentation).
unsafe impl Send for Pipelines {}

const KERNELS: [&str; 21] = [
    "fire_new", "fire_fuel", "fire_curl", "fire_move", "fire_spread", "fire_press", "fire_settle", "fire_carry", "fire_burn", "fire_light", "fire_where", "fire_find", "fire_reset",
    "fire_tiles", "fire_half", "fire_lift", "fire_glow_layers", "fire_air", "fire_finish", "fire_map", "fire_spill",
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
const MAP: usize = 19;
const SPILL: usize = 20;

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

/// The layers each light is summed up in (fire.metal, `FIRE_LAYERS`).
const LIGHT_LAYERS: usize = 12;

/// The ground's lights, one for each tile of its box, and as many of a flame thrower's (fire.metal, `FIRE_PARTS`).
const GROUND_LIGHTS: usize = ground_fire::ACROSS * ground_fire::ACROSS;
fn light_count(grid: Grid) -> usize {
    match grid.shape {
        Shape::Body | Shape::Burst | Shape::Blast | Shape::Remains | Shape::Trail | Shape::Cloud => LIGHTS,
        Shape::Ground | Shape::Jet | Shape::Plasma => GROUND_LIGHTS,
    }
}

/// The pixels a side of the ground's map (`fire_map`), and the size of the light over it
/// (`fire_spill`): SPILL_CELLS a tile, two tiles high.
const MAP_SIDE: usize = 16 * ground_fire::SIDE;
const SPILL_CELLS: usize = 3;
const SPILL_SIZE: [usize; 3] = [SPILL_CELLS * ground_fire::SIDE, 2 * SPILL_CELLS, SPILL_CELLS * ground_fire::SIDE];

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
        // The shader's functions for one kind of fire: its grid is worked into them.
        let of = |grid: Grid, name: &str| {
            let low: [i32; 4] = std::array::from_fn(|k| grid.low.get(k).map_or(0, |n| *n as i32));
            let (detail, looks) = grid.detail();
            let values = MTLFunctionConstantValues::new();
            // SAFETY: each value is of the type named (an int3 is as large as four ints), and copied.
            unsafe {
                values.setConstantValue_type_atIndex(NonNull::from(&low).cast(), MTLDataType::Int3, 0);
                values.setConstantValue_type_atIndex(NonNull::from(&detail).cast(), MTLDataType::Float, 1);
                values.setConstantValue_type_atIndex(NonNull::from(&looks).cast(), MTLDataType::Int, 2);
                values.setConstantValue_type_atIndex(NonNull::from(&(grid.shape == Shape::Ground)).cast(), MTLDataType::Bool, 3);
                values.setConstantValue_type_atIndex(NonNull::from(&matches!(grid.shape, Shape::Jet | Shape::Plasma)).cast(), MTLDataType::Bool, 4);
                values.setConstantValue_type_atIndex(NonNull::from(&matches!(grid.shape, Shape::Burst | Shape::Blast | Shape::Remains | Shape::Trail | Shape::Cloud)).cast(), MTLDataType::Bool, 5);
                values.setConstantValue_type_atIndex(NonNull::from(&matches!(grid.shape, Shape::Blast | Shape::Trail | Shape::Cloud)).cast(), MTLDataType::Bool, 6);
                values.setConstantValue_type_atIndex(NonNull::from(&(grid.shape == Shape::Remains)).cast(), MTLDataType::Bool, 7);
                values.setConstantValue_type_atIndex(NonNull::from(&(grid.shape == Shape::Trail)).cast(), MTLDataType::Bool, 8);
                values.setConstantValue_type_atIndex(NonNull::from(&(grid.shape == Shape::Cloud)).cast(), MTLDataType::Bool, 9);
                values.setConstantValue_type_atIndex(NonNull::from(&(grid.shape == Shape::Plasma)).cast(), MTLDataType::Bool, 10);
            }
            self.library.newFunctionWithName_constantValues_error(&NSString::from_str(name), &values).map_err(|e| format!("no {name}: {e}"))
        };
        let make = |function_made: Retained<ProtocolObject<dyn MTLFunction>>, fragment: &str, formats: &[MTLPixelFormat], twin: Option<usize>, added: bool| -> Result<Pipeline, String> {
            let d = MTLRenderPipelineDescriptor::new();
            d.setVertexFunction(Some(&*function(&self.library, "vertex_fire")?));
            d.setFragmentFunction(Some(&*function_made));
            for (i, f) in formats.iter().enumerate() {
                // SAFETY: indexes below 8 exist.
                let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(i) };
                a.setPixelFormat(*f);
                if added {
                    a.setBlendingEnabled(true);
                    a.setSourceRGBBlendFactor(MTLBlendFactor::One);
                    a.setDestinationRGBBlendFactor(MTLBlendFactor::One);
                }
            }
            if let Some(samples) = twin {
                d.setRasterSampleCount(samples);
                d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            }
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline {fragment}: {e}"))
        };
        let kind = |grid: Grid| -> Result<Kind, String> {
            let mut kernels = Vec::with_capacity(KERNELS.len());
            for name in KERNELS {
                kernels.push(device.newComputePipelineStateWithFunction_error(&*of(grid, name)?).map_err(|e| format!("no pipeline {name}: {e}"))?);
            }
            Ok(Kind {
                kernels: kernels.try_into().map_err(|_| "kernels missing")?,
                picture: make(of(grid, "fragment_fire")?, "fragment_fire", &[MTLPixelFormat::RG11B10Float, MTLPixelFormat::RG16Float, MTLPixelFormat::R32Float], None, false)?,
                upscale: make(of(grid, "fragment_fire_upscale")?, "fragment_fire_upscale", &[MTLPixelFormat::RG11B10Float, MTLPixelFormat::RG16Float], None, false)?,
                upscale_added: make(of(grid, "fragment_fire_upscale")?, "fragment_fire_upscale", &[MTLPixelFormat::RG11B10Float, MTLPixelFormat::RG16Float], None, true)?,
            })
        };
        let quality = crate::state().fire_quality;
        Ok(Pipelines {
            body: kind(quality.grid())?,
            ground: kind(quality.ground())?,
            jet: kind(quality.jet())?,
            plasma: kind(quality.plasma())?,
            burst: kind(quality.burst())?,
            blast: kind(quality.blast())?,
            remains: kind(quality.remains())?,
            trail: kind(quality.trail())?,
            cloud: kind(quality.cloud())?,
            over: Sampled::new(self.samples, |n| make(function(&self.library, "fragment_fire_over")?, "fragment_fire_over", &[MTLPixelFormat::BGRA8Unorm], Some(n), false))?,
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
    /// The burning ground's.
    field: Option<Field>,
    grid: Grid,
    /// Which of `heat` holds the latest.
    latest: usize,
    /// Its picture of this frame (its colour; what shows through it and its light), and their first pixel in the twin.
    picture: Option<(Texture, Texture, [usize; 2])>,
    /// Its box's corners on the twin.
    corners: [[f32; 2]; 8],
    shown: bool,
    /// Its picture is over this frame's twin (`fire_over`), and how it was drawn.
    laid: bool,
    look: Option<Look>,
    /// What its picture was drawn for.
    drawn: Option<Drawn>,
    /// What its grids hold is another fire's or nothing yet.
    unused: bool,
}

/// Which ground burns: its map and the light over it, and the tiles they were last made for.
struct Field {
    map: Texture,
    spill: Texture,
    tiles: Option<Box<[u8; ground_fire::TILES]>>,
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
    view: [[f32; 4]; 7],
    fit: [f32; 6],
    strength: f32,
}

/// How a picture was drawn, for the same fire on a body drawn after it (`own_fire`): the view, the
/// twin's, the shader's `Fire`, and the twin's pixels a small one is wide.
#[derive(Clone, Copy)]
struct Look {
    view: [[f32; 4]; 7],
    fit: [f32; 6],
    params: Params,
    per: usize,
}

/// The shader's `FireJet`.
#[repr(C)]
struct Jet {
    /// How many; how long each of a flame thrower's flies in seconds, or a burst's pool (`Fuel::Burst`).
    count: [f32; 4],
    puffs: [Puff; PUFFS],
}

/// The shader's `Fire`.
type Params = [[f32; 4]; 5];

pub(super) fn volume_texture(device: &ProtocolObject<dyn MTLDevice>, format: MTLPixelFormat, [w, h, d]: [usize; 3], storage: MTLStorageMode) -> Option<Texture> {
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
        // Both lie between 0 and 1: a byte each does, and most of the time goes into fetching them.
        // (An explosion's, a rocket's trail's and a cloud's holds the smoke too.)
        let gas = if matches!(grid.shape, Shape::Blast | Shape::Trail | Shape::Cloud) { MTLPixelFormat::RGBA8Unorm } else { MTLPixelFormat::RG8Unorm };
        let fine = || volume_texture(device, gas, grid.fine(), MTLStorageMode::Private);
        let field = || {
            let map = texture(device, MTLPixelFormat::RG8Unorm, MAP_SIDE, MAP_SIDE, MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite, MTLStorageMode::Private).ok()?;
            Some(Field { map, spill: volume_texture(device, MTLPixelFormat::RGBA16Float, SPILL_SIZE, MTLStorageMode::Private)?, tiles: None })
        };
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
            // (The ground burns all over, and puffs tell by themselves: they need none.)
            fuel: private(if grid.shape == Shape::Body { 4 * grid.fine().iter().product::<usize>() } else { 4 })?,
            lights: private(16 * LIGHTS * (1 + LIGHT_LAYERS))?,
            field: if grid.shape == Shape::Ground { Some(field()?) } else { None },
            grid,
            latest: 0,
            picture: None,
            corners: [[0.0; 2]; 8],
            shown: false,
            laid: false,
            look: None,
            drawn: None,
            unused: true,
        })
    }
}

/// A compute encoder with its dispatches written short.
struct Steps {
    encoder: Retained<ProtocolObject<dyn MTLComputeCommandEncoder>>,
}

fn extent([width, height, depth]: [usize; 3]) -> MTLSize {
    MTLSize { width, height, depth }
}

impl Steps {
    fn set(&self, kernel: &Kernel, textures: &[&Texture]) {
        self.encoder.setComputePipelineState(kernel);
        for (i, t) in textures.iter().enumerate() {
            // SAFETY: as the kernel declares them (fire.metal), live until the commands are done.
            unsafe { self.encoder.setTexture_atIndex(Some(t), i) };
        }
    }
    /// The kernel over `size` threads, with its textures from 0 on and its buffers and values as set.
    fn run(&self, kernel: &Kernel, textures: &[&Texture], size: [usize; 3]) {
        self.set(kernel, textures);
        let group = if size[2] > 1 { [8, 8, 4] } else if size[1] > 1 { [8, 8, 1] } else { [size[0].min(64), 1, 1] };
        self.encoder.dispatchThreads_threadsPerThreadgroup(extent(size), extent(group));
    }
    /// The kernel over the tiles listed in `work`, a threadgroup each.
    fn run_tiles(&self, kernel: &Kernel, textures: &[&Texture], work: &Buffer) {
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
    kernels: &'a [Kernel; KERNELS.len()],
    /// A body's points, or where puffs are, and how many.
    points: Option<(Buffer, usize)>,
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
            b.fuel.place(),
            b.fuel.colour(),
        ]
    }
    /// A flame thrower's, a burst's or a rocket's puffs (fire.metal, `FireJet`) as buffer `index`.
    fn puffs(&self, steps: &Steps, index: usize) {
        let (puffs, [a, b]) = match &self.burn.fuel {
            Fuel::Jet { puffs, life, .. } | Fuel::Plasma { puffs, life, .. } => (puffs, [*life, 0.0]),
            Fuel::Burst { puffs, pool, .. } => (puffs, *pool),
            Fuel::Trail { puffs, .. } | Fuel::Cloud { puffs, .. } => (puffs, [0.0; 2]),
            Fuel::Body { .. } | Fuel::Ground(_) => return,
        };
        let mut jet = Jet { count: [puffs.len().min(PUFFS) as f32, a, b, 0.0], puffs: [Puff { at: [0.0; 4], way: [0.0; 4] }; PUFFS] };
        jet.puffs.iter_mut().zip(puffs).for_each(|(to, p)| *to = *p);
        steps.values(&jet, index);
    }
    /// The box's move for step `n`, and `last`.
    fn shift(&self, n: u32, last: bool) -> [i32; 4] {
        let [x, y, z] = if n == 0 { self.burn.shift } else { [0; 3] };
        [x, y, z, last as i32]
    }
}

/// Moves the fires' fluids on by their steps. All of them go through each stage together, so the
/// GPU works on them at once, not on one small grid after another.
fn step_all(steps: &Steps, fires: &mut [Going], noise: &Texture) {
    let blocks = |g: &Going| g.burn.grid.low.map(|n| n / 2);
    let [half_rounds, last_rounds] = rounds(crate::state().fire_quality);
    for g in fires.iter().filter(|g| g.new) {
        let v = &g.volume;
        steps.buffer(&v.fuel, 0);
        steps.buffer(&v.tiles, 1);
        steps.buffer(&v.air, 2);
        steps.run(&g.kernels[NEW], &[&v.heat[0], &v.heat[1], &v.carried], g.burn.grid.fine());
    }
    steps.barrier();
    for g in fires.iter() {
        let Some((points, count)) = &g.points else { continue };
        steps.buffer(points, 0);
        steps.buffer(&g.volume.fuel, 1);
        steps.buffer(&g.volume.tiles, 2);
        steps.run(&g.kernels[FUEL], &[], [*count, 1, 1]);
    }
    for n in 0..fires.iter().map(|g| g.burn.steps).max().unwrap_or(0) {
        let going = || fires.iter().filter(move |g| n < g.burn.steps);
        for g in going() {
            steps.buffer(&g.volume.work, 0);
            steps.buffer(&g.volume.air_work, 1);
            steps.run(&g.kernels[RESET], &[], [1, 1, 1]);
        }
        steps.barrier();
        for g in going() {
            steps.buffer(&g.volume.air, 0);
            steps.buffer(&g.volume.air_work, 1);
            steps.values(&g.shift(n, false), 2);
            steps.run(&g.kernels[AIR], &[&g.volume.places], [group_count(g.burn.grid), 1, 1]);
        }
        steps.barrier();
        for g in going() {
            steps.run_tiles(&g.kernels[CURL], &[&g.volume.flow[0], &g.volume.curl], &g.volume.air_work);
        }
        steps.barrier();
        for g in going() {
            let v = &g.volume;
            steps.values(&g.params(n), 0);
            g.puffs(steps, 3);
            steps.run_tiles(&g.kernels[MOVE], &[&v.flow[0], &v.heat[v.latest], &v.curl, noise, &v.flow[1]], &v.air_work);
            steps.buffer(&v.tiles, 0);
            steps.buffer(&v.work, 1);
            steps.values(&g.shift(n, n + 1 == g.burn.steps), 2);
            steps.run(&g.kernels[TILES], &[&v.places], [tile_count(g.burn.grid), 1, 1]);
        }
        steps.barrier();
        for g in going() {
            let v = &g.volume;
            steps.values(&g.params(n), 0);
            steps.run_tiles(&g.kernels[SPREAD], &[&v.flow[1], &v.heat[v.latest], &v.spread], &v.air_work);
        }
        steps.barrier();
        for g in going() {
            steps.run(&g.kernels[HALF], &[&g.volume.spread, &g.volume.half_spread], blocks(g));
        }
        for round in 0..half_rounds {
            steps.barrier();
            for g in going() {
                let v = &g.volume;
                let [x, y, z, new] = if round == 0 { g.shift(n, g.new && n == 0).map(|v| v as f32) } else { [0.0; 4] };
                steps.values(&[0.5 * x, 0.5 * y, 0.5 * z, new], 0);
                steps.run(&g.kernels[PRESS], &[&v.half_pressure[round % 2], &v.half_spread, &v.half_pressure[1 - round % 2]], blocks(g));
            }
        }
        steps.barrier();
        for g in going() {
            steps.run(&g.kernels[LIFT], &[&g.volume.half_pressure[0], &g.volume.pressure[0], &g.volume.pressure[1]], g.burn.grid.low);
        }
        for round in 0..last_rounds {
            steps.barrier();
            for g in going() {
                let v = &g.volume;
                steps.run_tiles(&g.kernels[FINISH], &[&v.pressure[round % 2], &v.spread, &v.pressure[1 - round % 2]], &v.air_work);
            }
        }
        steps.barrier();
        for g in going() {
            let v = &g.volume;
            steps.run_tiles(&g.kernels[SETTLE], &[&v.flow[1], &v.pressure[0], &v.flow[0]], &v.air_work);
        }
        steps.barrier();
        for g in going() {
            let v = &g.volume;
            steps.values(&g.params(n), 0);
            steps.run_tiles(&g.kernels[CARRY], &[&v.flow[0], &v.heat[v.latest], noise, &v.carried], &v.work);
        }
        steps.barrier();
        for g in going() {
            let v = &g.volume;
            steps.values(&g.params(n), 0);
            steps.buffer(&v.fuel, 1);
            steps.values(&g.shift(n, n + 1 == g.burn.steps), 3);
            g.puffs(steps, 4);
            steps.run_tiles(&g.kernels[BURN], &[&v.flow[0], &v.heat[v.latest], noise, &v.carried, &v.heat[1 - v.latest]], &v.work);
        }
        steps.barrier();
        for g in fires.iter_mut().filter(|g| n < g.burn.steps) {
            g.volume.latest = 1 - g.volume.latest;
            steps.run(&g.kernels[FIND], &[&g.volume.heat[g.volume.latest], &g.volume.found], blocks(g));
        }
        steps.barrier();
        for g in fires.iter().filter(|g| n < g.burn.steps) {
            steps.run(&g.kernels[WHERE], &[&g.volume.found, &g.volume.places], blocks(g));
        }
        steps.barrier();
    }
    // The light of the last step, eased over all of them.
    let lit = || fires.iter().filter(|g| g.burn.steps > 0);
    for g in lit() {
        let v = &g.volume;
        steps.buffer(&v.lights, 0);
        steps.run(&g.kernels[LAYERS], &[&v.heat[v.latest], &v.places], [LIGHT_LAYERS * light_count(g.burn.grid), 1, 1]);
    }
    steps.barrier();
    for g in lit() {
        let mut params = g.params(0);
        params[0][0] *= g.burn.steps as f32;
        steps.buffer(&g.volume.lights, 0);
        steps.values(&params, 1);
        steps.run(&g.kernels[LIGHT], &[], [light_count(g.burn.grid), 1, 1]);
    }
    steps.barrier();
    // Where the ground burns, as its tiles catch and go out, and the light over it.
    for g in fires.iter_mut().filter(|g| g.burn.steps > 0) {
        let params = g.params(0);
        let (Fuel::Ground(tiles), Some(field)) = (&g.burn.fuel, &mut g.volume.field) else { continue };
        steps.values(&**tiles, 0);
        let changed = field.tiles.as_ref() != Some(tiles);
        if changed {
            steps.run(&g.kernels[MAP], &[&field.map, noise], [MAP_SIDE, MAP_SIDE, 1]);
            field.tiles = Some(tiles.clone());
        }
        // All of it when that changed, or else where the light reaches: two tiles around.
        let ([x0, z0], [x1, z1]) = if changed { ([0; 2], [ground_fire::SIDE; 2]) } else { reached(tiles) };
        steps.buffer(&g.volume.lights, 1);
        steps.values(&[(SPILL_CELLS * x0) as i32, 0, (SPILL_CELLS * z0) as i32, 0], 2);
        steps.values(&params, 3);
        steps.run(&g.kernels[SPILL], &[&field.spill], [SPILL_CELLS * (x1 - x0), SPILL_SIZE[1], SPILL_CELLS * (z1 - z0)]);
    }
}

/// Points all through each puff, in the fine cells: `fire_fuel` tells the tiles 5 of them around each.
fn all_through(puffs: &[Puff]) -> Vec<[f32; 4]> {
    puffs.iter().flat_map(|p| {
        let n = (2.0 * p.at[3] / 9.0).ceil() as i32;
        (0..(2 * n + 1).pow(3)).map(move |i| {
            let side = 2 * n + 1;
            let step = [i % side - n, i / side % side - n, i / (side * side) - n];
            std::array::from_fn(|k| if k < 3 { 2.0 * p.at[k] + 9.0 * step[k] as f32 } else { 0.0 })
        })
    }).collect()
}

/// The tiles the light of the burning ones reaches, the first and past the last (fire.metal, `fire_spill`).
fn reached(tiles: &[u8; ground_fire::TILES]) -> ([usize; 2], [usize; 2]) {
    let side = ground_fire::SIDE;
    (0..tiles.len()).filter(|&i| tiles[i] > 0).map(|i| [i % side, i / side]).fold(([side; 2], [0; 2]), |(a, b), t| {
        (std::array::from_fn(|k| a[k].min(t[k].saturating_sub(2))), std::array::from_fn(|k| b[k].max((t[k] + 3).min(side))))
    })
}

/// Draws the outline of a fire's box (its `corners` on the twin) with `room` around it into a target
/// that shows `size` of the twin's pixels from `first` on.
fn draw_outline(encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>, corners: &[[f32; 2]; 8], room: f32, first: [f32; 2], size: [f32; 2]) {
    let strip: Vec<[f32; 2]> = crate::render::fire::outline(corners, room).into_iter().map(|[x, y]| [2.0 * (x - first[0]) / size[0] - 1.0, 1.0 - 2.0 * (y - first[1]) / size[1]]).collect();
    // SAFETY: the shader reads a corner for each vertex drawn; copied here (at most 32 corners).
    unsafe {
        encoder.setVertexBytes_length_atIndex(NonNull::from(&strip[0]).cast(), std::mem::size_of_val(&strip[..]), 0);
        encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, strip.len());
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
        if !burns.is_empty() {
            // The pictures read the depth twin.
            self.end_pass_for_depths();
        }
        let Some(fluid) = self.move_fires(burns) else { return false };
        fluid.is_none_or(|fluid| self.fire_pictures(index, burns, ways, fluid))
    }

    /// The fires' fluids moved on without a picture (render/fire.rs, `go_on`). False when they can't be.
    pub fn fire_steps(&mut self, burns: &[Burn]) -> bool {
        if self.plain || !self.fire.ready() {
            return false;
        }
        let Some(fluid) = self.move_fires(burns) else { return false };
        if let Some(fluid) = fluid {
            self.committed("fire fluid", &fluid);
        }
        // What was drawn before shows an older fluid.
        self.fire.volumes.values_mut().for_each(|v| v.drawn = None);
        true
    }

    /// Moves the fluids of `burns` on by their steps, and lets go of those of fires gone out: the
    /// command buffer (committed), none without a fire; None when it can't be done.
    fn move_fires(&mut self, burns: &[Burn]) -> Option<Option<CommandBuffer>> {
        let gone: Vec<u64> = self.fire.volumes.keys().copied().filter(|n| burns.iter().all(|b| b.number != *n)).collect();
        for number in gone {
            let volume = self.fire.volumes.remove(&number);
            if self.fire.spare.len() < 2 {
                self.fire.spare.extend(volume);
            }
        }
        if burns.is_empty() {
            return Some(None);
        }
        let device = self.device.clone();
        if self.fire.noise.is_none() {
            let bytes = crate::render::fire::noise();
            self.fire.noise = volume_texture(&device, MTLPixelFormat::RGBA8Snorm, [NOISE; 3], MTLStorageMode::Shared).inspect(|t| {
                let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: NOISE, height: NOISE, depth: NOISE } };
                // SAFETY: `bytes` holds NOISE levels of NOISE rows of NOISE texels of 4 bytes; the texture is new.
                unsafe { t.replaceRegion_mipmapLevel_slice_withBytes_bytesPerRow_bytesPerImage(region, 0, 0, NonNull::new(bytes.as_ptr() as *mut std::ffi::c_void).unwrap(), 4 * NOISE, 4 * NOISE * NOISE) };
            });
        }
        let noise = self.fire.noise.clone()?;
        let commands = command_buffer(&self.queue)?;
        let pipelines = self.fire.pipelines.as_ref()?;
        let encoder = commands.computeCommandEncoderWithDispatchType(MTLDispatchType::Concurrent)?;
        let steps = Steps { encoder };
        for burn in burns {
            if !self.fire.volumes.contains_key(&burn.number) {
                let Some(volume) = self.fire.spare.iter().position(|v| v.grid.shape == burn.grid.shape).map(|i| self.fire.spare.swap_remove(i)).or_else(|| Volume::new(&device, burn.grid)) else { continue };
                self.fire.volumes.insert(burn.number, Volume { unused: true, drawn: None, ..volume });
            }
        }
        let mut fires = Vec::with_capacity(burns.len());
        for (number, volume) in &mut self.fire.volumes {
            (volume.shown, volume.laid) = (false, false);
            let Some(burn) = burns.iter().find(|b| b.number == *number) else { continue };
            volume.unused |= burn.new;
            if burn.steps > 0 {
                let new = std::mem::take(&mut volume.unused);
                let points = match &burn.fuel {
                    Fuel::Body { points, .. } if !points.is_empty() => Some((buffer(&device, points), points.len())),
                    Fuel::Jet { puffs, .. } | Fuel::Plasma { puffs, .. } if puffs.len() > 1 => {
                        // In the fine cells, and between them too: they are further apart than a tile.
                        let along: Vec<[f32; 4]> = puffs.windows(2).flat_map(|p| [0.0, 0.5].map(|t| std::array::from_fn(|k| 2.0 * (p[0].at[k] + t * (p[1].at[k] - p[0].at[k]))))).collect();
                        Some((buffer(&device, &along), along.len()))
                    }
                    Fuel::Burst { puffs, middle, pool: [radius, dried], .. } if *dried < 1.0 => {
                        // All through each, and over the pool: `fire_fuel` tells the tiles 5 fine cells around a point.
                        let n = (2.0 * radius / 9.0).ceil() as i32;
                        let pool = (0..(2 * n + 1).pow(2)).map(|i| [i % (2 * n + 1) - n, i / (2 * n + 1) - n].map(|v| 9.0 * v as f32));
                        let mut within = all_through(puffs);
                        within.extend(pool.map(|[x, z]| [2.0 * middle[0] + x, 1.0, 2.0 * middle[2] + z, 0.0]));
                        Some((buffer(&device, &within), within.len()))
                    }
                    Fuel::Trail { puffs, .. } | Fuel::Cloud { puffs, .. } if !puffs.is_empty() => {
                        let within = all_through(puffs);
                        Some((buffer(&device, &within), within.len()))
                    }
                    _ => None,
                };
                fires.push(Going { points, kernels: &pipelines.of(burn.grid).kernels, volume, burn, new });
            }
        }
        step_all(&steps, &mut fires, &noise);
        steps.encoder.endEncoding();
        commands.commit();
        Some(Some(commands))
    }

    /// The pictures of `burns` as `ways` sees them, after their `fluid`'s steps.
    fn fire_pictures(&mut self, index: usize, burns: &[Burn], ways: &Ways, fluid: CommandBuffer) -> bool {
        let device = self.device.clone();
        let shift = self.world_shift.unwrap_or([0.0; 2]);
        let fit = self.shifted_fit(shift);
        let (w, h) = (self.targets[index].color.width(), self.targets[index].color.height());
        let bodies = self.outlines.clone().unwrap_or_else(|| self.white.clone());
        let (Some(noise), Some(pipelines)) = (self.fire.noise.clone(), self.fire.pipelines.as_ref()) else { return false };
        // A command buffer of their own, so that `--log-frame-timing` tells the fluid from the pictures.
        let Some(commands) = command_buffer(&self.queue) else { return false };
        // How many of the twin's pixels a small picture's is wide.
        let per = |grid: Grid| ((w as f32 / cols() as f32 * grid.pixel).round() as usize).clamp(1, 6);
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
            let Some(corners) = burn.corners(ways) else { continue };
            volume.corners = corners.map(|[x, y]| [(x + shift[0]) * w as f32 / cols() as f32, (y + shift[1]) * h as f32 / H as f32]);
            // In steps, as the reach changes with every sway: not a new picture each frame.
            let size = [(x1 - x0).next_multiple_of(128).min(w), (y1 - y0).next_multiple_of(128).min(h)];
            let first = [x0.min(w - size[0]), y0.min(h - size[1])];
            // A picture stands until the fluid moves (60 times a second, whatever the frame rate) or it
            // is seen from elsewhere: a body moves too little in between to show.
            let mut view = burn.view(ways, first.map(|v| v as f32));
            view[4][3] = 0.0;
            let now = Some(Drawn { place: [first[0], first[1], size[0], size[1]], view, fit, strength: burn.strength });
            if burn.steps == 0 && volume.drawn == now && volume.picture.is_some() {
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
            let small = size.map(|n| n.div_ceil(per(burn.grid)));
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
        for (burn, size, top) in &seen {
            encoder.setRenderPipelineState(&pipelines.of(burn.grid).picture);
            let Some(volume) = self.fire.volumes.get_mut(&burn.number) else { continue };
            let Some((_, _, first)) = &volume.picture else { continue };
            let params: Params = [[burn.step, burn.metre, burn.time, burn.strength], [per(burn.grid) as f32, *top as f32, 0.0, burn.seed], [burn.origin[0], burn.origin[1], burn.origin[2], 0.0], burn.fuel.place(), burn.fuel.colour()];
            let view = burn.view(ways, first.map(|v| v as f32));
            volume.look = Some(Look { view, fit, params, per: per(burn.grid) });
            encoder.setViewport(MTLViewport { originX: 0.0, originY: *top as f64, width: size[0] as f64, height: size[1] as f64, znear: 0.0, zfar: 1.0 });
            encoder.setScissorRect(MTLScissorRect { x: 0, y: *top, width: size[0], height: size[1] });
            // SAFETY: textures and buffers as the shader declares them.
            unsafe {
                for (i, t) in [&self.depth, &volume.heat[volume.latest], &noise, &bodies, &volume.places].into_iter().enumerate() {
                    encoder.setFragmentTexture_atIndex(Some(t), i);
                }
                if let Some(field) = &volume.field {
                    encoder.setFragmentTexture_atIndex(Some(&field.map), 5);
                    encoder.setFragmentTexture_atIndex(Some(&field.spill), 6);
                }
                encoder.setFragmentTexture_atIndex(Some(&volume.flow[0]), 7);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&view).cast(), std::mem::size_of_val(&view), 0);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 1);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of_val(&params), 2);
                encoder.setFragmentBuffer_offset_atIndex(Some(&volume.lights), 0, 3);
            }
            // (Room for the pixels around that the scaling mixes.)
            let whole = size.map(|n| (n * per(burn.grid)) as f32);
            draw_outline(&encoder, &volume.corners, 2.0 * per(burn.grid) as f32 + 1.0, first.map(|v| v as f32), whole);
        }
        encoder.endEncoding();
        for (burn, size, top) in &seen {
            let Some(volume) = self.fire.volumes.get_mut(&burn.number) else { continue };
            let Some((fire, light, first)) = &volume.picture else { continue };
            let Some(encoder) = picture_pass(&commands, &[fire, light]) else { continue };
            let view = burn.view(ways, first.map(|v| v as f32));
            let from_small = [per(burn.grid) as f32, *top as f32, size[0] as f32, size[1] as f32];
            encoder.setRenderPipelineState(&pipelines.of(burn.grid).upscale);
            // SAFETY: the picture is written whole (one triangle over all); textures and values as
            // the shader declares them.
            unsafe {
                for (i, t) in [&self.depth, &small[0], &small[1], &small[2]].into_iter().enumerate() {
                    encoder.setFragmentTexture_atIndex(Some(t), i);
                }
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&view).cast(), std::mem::size_of_val(&view), 0);
                encoder.setFragmentTexture_atIndex(Some(&bodies), 4);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&from_small).cast(), std::mem::size_of_val(&from_small), 1);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 2);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&[0.0f32; 4]).cast(), 16, 3);
            }
            draw_outline(&encoder, &volume.corners, 1.0, first.map(|v| v as f32), [fire.width() as f32, fire.height() as f32]);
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
        let Some(((fire, light, first), corners)) = self.fire.volumes.get(&number).filter(|v| v.shown).and_then(|v| Some((v.picture.clone()?, v.corners))) else { return };
        self.before_3d(target, depth);
        let encoder = self.encoder(target, depth);
        let Some(pipelines) = self.fire.pipelines.as_ref() else { return };
        let rect = MTLScissorRect { x: first[0], y: first[1], width: fire.width(), height: fire.height() };
        if rect.x + rect.width > self.size.0 as usize || rect.y + rect.height > self.size.1 as usize {
            return; // the twin has another size since
        }
        if let Some(volume) = self.fire.volumes.get_mut(&number) {
            volume.laid = true;
        }
        encoder.setRenderPipelineState(pipelines.over.of(&self.pass));
        encoder.setDepthStencilState(Some(&self.depth_state(8, false)));
        encoder.setTriangleFillMode(MTLTriangleFillMode::Fill);
        encoder.setScissorRect(rect);
        let origin = [first[0] as f32, first[1] as f32, 0.0, 0.0];
        // SAFETY: textures and values as the shader declares them.
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(&fire), 0);
            encoder.setFragmentTexture_atIndex(Some(&light), 1);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&origin).cast(), std::mem::size_of_val(&origin), 0);
        }
        draw_outline(&encoder, &corners, 0.0, [0.0; 2], [self.size.0 as f32, self.size.1 as f32]);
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

    /// The fires laid over the twin so far, as they are on the body fading out whose depths were just
    /// drawn, for its colours (`Own`): the flames before it and their light on it, all fires in one.
    pub fn own_fire(&mut self) {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let Some(area) = self.own_scissor((w, h), 1, 2) else { return };
        if self.fire.volumes.values().all(|v| !v.laid) {
            return;
        }
        self.end_pass();
        // Each fire's small picture where the body is, one below the other: how far down, and the part.
        let mut fires = Vec::new();
        let mut below = [0, 0];
        for (number, volume) in self.fire.volumes.iter().filter(|(_, v)| v.laid) {
            let (Some((fire, _, first)), Some(look)) = (&volume.picture, volume.look) else { continue };
            let size = [fire.width(), fire.height()];
            let from = [area.x, area.y].map(|v| v as i64);
            let to = [area.x + area.width, area.y + area.height].map(|v| v as i64);
            let small = size.map(|n| n.div_ceil(look.per));
            // The scaling reads a pixel around.
            let low: [usize; 2] = std::array::from_fn(|k| ((from[k] - first[k] as i64).max(0) as usize / look.per).saturating_sub(2));
            let high: [usize; 2] = std::array::from_fn(|k| ((to[k] - first[k] as i64).max(0) as usize).div_ceil(look.per).saturating_add(2).min(small[k]));
            let on = (0..2).all(|k| to[k] > first[k] as i64 && from[k] < (first[k] + size[k]) as i64 && low[k] < high[k]);
            if on {
                fires.push((*number, look, *first, size, small, below[1], low, high));
                below = [below[0].max(small[0]), below[1] + small[1]];
            }
        }
        if fires.is_empty() {
            return;
        }
        let device = self.device.clone();
        let make = |format, w, h| texture(&device, format, w, h, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
        let formats = [MTLPixelFormat::RG11B10Float, MTLPixelFormat::RG16Float];
        if self.own.fire.as_ref().is_none_or(|t| (t[0].width(), t[0].height()) != (w, h)) {
            self.own.fire = (|| Some([make(formats[0], w, h)?, make(formats[1], w, h)?]))();
        }
        if !self.fire.small.as_ref().is_some_and(|t| t[0].width() >= below[0] && t[0].height() >= below[1]) {
            let (w, h) = (below[0].next_multiple_of(128), below[1].next_multiple_of(256));
            self.fire.small = (|| Some([make(formats[0], w, h)?, make(formats[1], w, h)?, make(MTLPixelFormat::R32Float, w, h)?]))();
        }
        let (Some(own), Some(small), Some(noise), Some(pipelines)) = (self.own.fire.clone(), self.fire.small.clone(), self.fire.noise.clone(), self.fire.pipelines.as_ref()) else { return };
        let Some(commands) = command_buffer(&self.queue) else { return };
        let Some(encoder) = picture_pass(&commands, &[&small[0], &small[1], &small[2]]) else { return };
        for (number, look, first, _, size, top, low, high) in &fires {
            let volume = &self.fire.volumes[number];
            let mut params = look.params;
            // Everything seen here is a body (`fragment_fire`).
            (params[1][1], params[1][2]) = (*top as f32, 1.0);
            encoder.setRenderPipelineState(&pipelines.of(volume.grid).picture);
            encoder.setViewport(MTLViewport { originX: 0.0, originY: *top as f64, width: size[0] as f64, height: size[1] as f64, znear: 0.0, zfar: 1.0 });
            encoder.setScissorRect(MTLScissorRect { x: low[0], y: top + low[1], width: high[0] - low[0], height: high[1] - low[1] });
            // SAFETY: textures and buffers as the shader declares them.
            unsafe {
                for (i, t) in [&self.depth, &volume.heat[volume.latest], &noise, &self.white, &volume.places].into_iter().enumerate() {
                    encoder.setFragmentTexture_atIndex(Some(t), i);
                }
                if let Some(field) = &volume.field {
                    encoder.setFragmentTexture_atIndex(Some(&field.map), 5);
                    encoder.setFragmentTexture_atIndex(Some(&field.spill), 6);
                }
                encoder.setFragmentTexture_atIndex(Some(&volume.flow[0]), 7);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&look.view).cast(), std::mem::size_of_val(&look.view), 0);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&look.fit).cast(), std::mem::size_of_val(&look.fit), 1);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of_val(&params), 2);
                encoder.setFragmentBuffer_offset_atIndex(Some(&volume.lights), 0, 3);
            }
            draw_outline(&encoder, &volume.corners, 2.0 * look.per as f32 + 1.0, first.map(|v| v as f32), size.map(|n| (n * look.per) as f32));
        }
        encoder.endEncoding();
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        for (i, t) in own.iter().enumerate() {
            // SAFETY: indexes below 8 exist.
            let c = unsafe { pass.colorAttachments().objectAtIndexedSubscript(i) };
            c.setTexture(Some(t));
            c.setLoadAction(MTLLoadAction::Clear);
            c.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
            c.setStoreAction(MTLStoreAction::Store);
        }
        let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
        for (number, look, first, size, small_size, top, _, _) in &fires {
            let volume = &self.fire.volumes[number];
            // Where the fire's picture and the body meet.
            let (x, y) = (area.x.max(first[0]), area.y.max(first[1]));
            let (x1, y1) = ((area.x + area.width).min(first[0] + size[0]).min(w), (area.y + area.height).min(first[1] + size[1]).min(h));
            if x >= x1 || y >= y1 {
                continue;
            }
            encoder.setScissorRect(MTLScissorRect { x, y, width: x1 - x, height: y1 - y });
            encoder.setRenderPipelineState(&pipelines.of(volume.grid).upscale_added);
            let from_small = [look.per as f32, *top as f32, small_size[0] as f32, small_size[1] as f32];
            let onto = [first[0] as f32, first[1] as f32, 1.0, 0.0];
            // SAFETY: textures and values as the shader declares them.
            unsafe {
                for (i, t) in [&self.depth, &small[0], &small[1], &small[2], &self.white].into_iter().enumerate() {
                    encoder.setFragmentTexture_atIndex(Some(t), i);
                }
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&look.view).cast(), std::mem::size_of_val(&look.view), 0);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&from_small).cast(), std::mem::size_of_val(&from_small), 1);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&look.fit).cast(), std::mem::size_of_val(&look.fit), 2);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&onto).cast(), std::mem::size_of_val(&onto), 3);
            }
            draw_outline(&encoder, &volume.corners, 1.0, [0.0; 2], [w as f32, h as f32]);
        }
        encoder.endEncoding();
        commands.commit();
        self.committed("own fire", &commands);
        self.own.burnt = true;
    }
}
