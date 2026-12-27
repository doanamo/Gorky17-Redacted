//! The volumetric fire's passes (render/fire.rs, fire.metal): each burning body's fluid stepped by
//! compute kernels, then its fire and the light it throws drawn into pictures of their own from
//! the depth twin, both in one command buffer after the 3D scene's bodies; and the pictures laid
//! over the twin where the game draws the flame.

use super::*;
use crate::render::fire::{Burn, FINE, LIGHTS, LOW, NOISE, Ways};

type Kernel = Retained<ProtocolObject<dyn MTLComputePipelineState>>;

/// The kernels in the order of `KERNELS`, then the picture's pipeline and the one over the twin.
pub(super) struct Pipelines {
    kernels: [Kernel; 11],
    picture: Pipeline,
    over: Pipeline,
}
// SAFETY: Metal's pipeline states may be used from any thread (Apple's documentation).
unsafe impl Send for Pipelines {}

const KERNELS: [&str; 11] = ["fire_clear", "fire_fuel", "fire_curl", "fire_move", "fire_spread", "fire_press", "fire_settle", "fire_carry", "fire_burn", "fire_light", "fire_where"];
const CLEAR: usize = 0;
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

/// The rounds of pressure a step takes (even: they end in the texture they started in).
const ROUNDS: usize = 18;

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
            picture: make("fragment_fire", &[MTLPixelFormat::RGBA16Float, MTLPixelFormat::RG11B10Float], false)?,
            over: make("fragment_fire_over", &[MTLPixelFormat::BGRA8Unorm], true)?,
        })
    }
}

/// One fire's grids on the GPU.
struct Volume {
    flow: [Texture; 2],
    pressure: [Texture; 2],
    spread: Texture,
    curl: Texture,
    heat: [Texture; 2],
    carried: Texture,
    /// Where there is hot gas (`fire_where`).
    places: Texture,
    fuel: Buffer,
    lights: Buffer,
    /// Which of `flow` and of `heat` holds the latest.
    latest: [usize; 2],
    /// Its picture and its light of this frame, and their first pixel in the twin.
    picture: Option<(Texture, Texture, [usize; 2])>,
    shown: bool,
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
    fn new(device: &ProtocolObject<dyn MTLDevice>) -> Option<Volume> {
        let low = |format| volume_texture(device, format, LOW, MTLStorageMode::Private);
        let fine = || volume_texture(device, MTLPixelFormat::RG16Float, FINE, MTLStorageMode::Private);
        let private = |bytes| device.newBufferWithLength_options(bytes, MTLResourceOptions::MTLResourceStorageModePrivate);
        Some(Volume {
            flow: [low(MTLPixelFormat::RGBA16Float)?, low(MTLPixelFormat::RGBA16Float)?],
            pressure: [low(MTLPixelFormat::R16Float)?, low(MTLPixelFormat::R16Float)?],
            spread: low(MTLPixelFormat::R16Float)?,
            curl: low(MTLPixelFormat::RGBA16Float)?,
            heat: [fine()?, fine()?],
            carried: fine()?,
            places: volume_texture(device, MTLPixelFormat::R8Unorm, LOW.map(|n| n / 2), MTLStorageMode::Private)?,
            fuel: private(4 * FINE.iter().product::<usize>())?,
            lights: private(16 * LIGHTS)?,
            latest: [0, 0],
            picture: None,
            shown: false,
            unused: true,
        })
    }
}

/// A compute encoder with its dispatches written short.
struct Steps<'a> {
    encoder: Retained<ProtocolObject<dyn MTLComputeCommandEncoder>>,
    kernels: &'a [Kernel; 11],
}

impl Steps<'_> {
    /// The kernel over `size` threads, with its textures from 0 on and its buffers and values as set.
    fn run(&self, kernel: usize, textures: &[&Texture], size: [usize; 3]) {
        self.encoder.setComputePipelineState(&self.kernels[kernel]);
        for (i, t) in textures.iter().enumerate() {
            // SAFETY: as the kernel declares them (fire.metal), live until the commands are done.
            unsafe { self.encoder.setTexture_atIndex(Some(t), i) };
        }
        let group = if size[2] > 1 { [8, 8, 4] } else { [size[0].min(64), 1, 1] };
        let all = |[width, height, depth]: [usize; 3]| MTLSize { width, height, depth };
        self.encoder.dispatchThreads_threadsPerThreadgroup(all(size), all(group));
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

impl Volume {
    /// The fluid's `burn.steps` steps.
    fn step(&mut self, steps: &Steps, burn: &Burn, noise: &Texture, points: &Buffer) {
        let cells = [FINE.iter().product::<usize>(), 1, 1];
        let new = burn.new || self.unused;
        for n in 0..burn.steps {
            self.unused = false;
            let first = n == 0;
            // The box's move counts once, with the first step.
            let shift = if first { burn.shift.map(|v| v as f32) } else { [0.0; 3] };
            let time = burn.time + n as f32 * burn.step;
            let params: Params = [
                [burn.step, burn.metre, time, burn.strength],
                [shift[0], shift[1], shift[2], burn.seed],
                [burn.origin[0], burn.origin[1], burn.origin[2], (new && first) as u8 as f32],
                burn.head,
            ];
            if first {
                steps.buffer(&self.fuel, 0);
                steps.run(CLEAR, &[], cells);
                if !burn.points.is_empty() {
                    steps.buffer(points, 0);
                    steps.buffer(&self.fuel, 1);
                    steps.run(FUEL, &[], [burn.points.len(), 1, 1]);
                }
            }
            let [f, h] = self.latest;
            steps.run(CURL, &[&self.flow[f], &self.curl], LOW);
            steps.values(&params, 0);
            steps.run(MOVE, &[&self.flow[f], &self.heat[h], &self.curl, noise, &self.flow[1 - f]], LOW);
            steps.run(SPREAD, &[&self.flow[1 - f], &self.heat[h], &self.spread], LOW);
            for round in 0..ROUNDS {
                let [x, y, z] = if round == 0 && first { burn.shift } else { [0; 3] };
                steps.values(&[x, y, z, (new && first && round == 0) as i32], 0);
                steps.run(PRESS, &[&self.pressure[round % 2], &self.spread, &self.pressure[1 - round % 2]], LOW);
            }
            steps.run(SETTLE, &[&self.flow[1 - f], &self.pressure[0], &self.flow[f]], LOW);
            steps.values(&params, 0);
            steps.run(CARRY, &[&self.flow[f], &self.heat[h], noise, &self.carried], FINE);
            steps.buffer(&self.fuel, 1);
            steps.run(BURN, &[&self.flow[f], &self.heat[h], noise, &self.carried, &self.heat[1 - h]], FINE);
            self.latest[1] = 1 - h;
            steps.buffer(&self.lights, 0);
            steps.values(&params, 1);
            steps.run(LIGHT, &[&self.heat[1 - h]], [LIGHTS, 1, 1]);
            if n + 1 == burn.steps {
                steps.run(WHERE, &[&self.heat[1 - h], &self.places], LOW.map(|n| n / 2));
            }
        }
    }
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
        let Some(encoder) = commands.computeCommandEncoder() else { return false };
        let steps = Steps { encoder, kernels: &pipelines.kernels };
        for burn in burns {
            let volume = match self.fire.volumes.entry(burn.number) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => match self.fire.spare.pop().or_else(|| Volume::new(&device)) {
                    Some(volume) => e.insert(Volume { unused: true, ..volume }),
                    None => continue,
                },
            };
            volume.shown = false;
            let points = buffer(&device, &burn.points);
            volume.step(&steps, burn, &noise, &points);
        }
        steps.encoder.endEncoding();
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
            let fits = |t: &Texture| [t.width(), t.height()] == size;
            let kept = volume.picture.take().filter(|p| fits(&p.0));
            let made = kept.map(|p| (p.0, p.1)).or_else(|| {
                let make = |format| texture(&device, format, size[0], size[1], MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok();
                Some((make(MTLPixelFormat::RGBA16Float)?, make(MTLPixelFormat::RG11B10Float)?))
            });
            let Some((fire, light)) = made else { continue };
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            let params: Params = [[burn.step, burn.metre, burn.time, burn.strength], [0.0, 0.0, 0.0, burn.seed], [burn.origin[0], burn.origin[1], burn.origin[2], 0.0], burn.head];
            let view = burn.view(ways, first.map(|v| v as f32));
            // SAFETY: attachments 0 and 1 exist and are written whole (one triangle over all);
            // textures and buffers as the shader declares them.
            unsafe {
                for (i, t) in [&fire, &light].into_iter().enumerate() {
                    let c = pass.colorAttachments().objectAtIndexedSubscript(i);
                    c.setTexture(Some(t));
                    c.setLoadAction(MTLLoadAction::DontCare);
                    c.setStoreAction(MTLStoreAction::Store);
                }
                let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { continue };
                encoder.setRenderPipelineState(&pipelines.picture);
                encoder.setFragmentTexture_atIndex(Some(&self.depth), 0);
                encoder.setFragmentTexture_atIndex(Some(&volume.heat[volume.latest[1]]), 1);
                encoder.setFragmentTexture_atIndex(Some(&noise), 2);
                encoder.setFragmentTexture_atIndex(Some(&bodies), 3);
                encoder.setFragmentTexture_atIndex(Some(&volume.places), 4);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&view).cast(), std::mem::size_of_val(&view), 0);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&fit).cast(), std::mem::size_of_val(&fit), 1);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of_val(&params), 2);
                encoder.setFragmentBuffer_offset_atIndex(Some(&volume.lights), 0, 3);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
                encoder.endEncoding();
            }
            volume.picture = Some((fire, light, first));
            volume.shown = true;
        }
        commands.commit();
        self.committed("fire", &commands);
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
