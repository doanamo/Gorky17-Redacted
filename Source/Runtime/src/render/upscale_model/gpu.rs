//! A model's network on the GPU, through Metal (layers.metal). Another system's GPU needs this file and the
//! shaders again in its own language; the weights' forms (weights.rs) stay.

use super::tiles::LARGEST;
use super::fourier::SIDE;
use super::network::{Base, CUBIC, Finish, Layer, Network, SHIFTS};
use super::weights::*;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::*;
use std::ffi::c_void;
use std::ptr::NonNull;

type Device = ProtocolObject<dyn MTLDevice>;
type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;
type Pipeline = Retained<ProtocolObject<dyn MTLComputePipelineState>>;
type Encoder = ProtocolObject<dyn MTLComputeCommandEncoder>;

/// Winograd's squares made in one pass, at most: eight rows of the largest tile's.
const SQUARES: usize = 8 * LARGEST / STEP;
/// The parts of a picture the steps over whole pixels are cut into.
const PARTS: usize = 2;
/// What the large convolution's squares move on by, and the channel pairs.
const PART: usize = SIDE - (LARGE_SIDE - 1);
const PAIRS: usize = LARGE / 2;

struct Winograd {
    /// The channels in fours.
    from: usize,
    to: usize,
    weights: Buffer,
    bias: Buffer,
}

/// A layer (network.rs) with its weights on the GPU.
enum Ready {
    Convolve { conv: Winograd, from: usize, to: usize, finish: Finish },
    Large { weights: Buffer, bias: Buffer, on: usize },
    Mix { weights: Buffer, bias: Buffer, from: usize, to: usize, channels: usize, pipeline: Pipeline },
    Normalize { weight: Vec<f32>, bias: Vec<f32>, from: usize, onto: usize },
}

struct Pipelines {
    squares_in: Pipeline,
    multiply: Pipeline,
    /// By `Finish`.
    squares_out: Vec<Pipeline>,
    large_in: Pipeline,
    large_multiply: Pipeline,
    large_out: Pipeline,
    sum_pixels: Pipeline,
    sum_sums: Pipeline,
    norm_values: Pipeline,
    normalize_onto: Pipeline,
    picture_in: Pipeline,
    picture_out: Pipeline,
}

/// The shader's number of a finish, and the other picture it takes.
fn number(finish: Finish) -> (u32, Option<usize>) {
    match finish {
        Finish::Nothing => (0, None),
        Finish::Mish => (1, None),
        Finish::Relu => (2, None),
        Finish::Silu => (3, None),
        Finish::Attention(with) => (4, Some(with)),
        Finish::Add(with) => (5, Some(with)),
        Finish::Gate(with) => (6, Some(with)),
    }
}

/// A step of the work, short enough to fit into what a frame of the game leaves of the GPU. The first number is the layer's.
#[derive(Clone, Copy)]
enum Step {
    PictureIn,
    /// A band of a 3×3 convolution's rows, from this one.
    Convolve(usize, usize),
    /// A row of the large convolution's squares: into frequencies (all rows before the first comes back,
    /// as the result takes the input's place), multiplied and back.
    LargeIn(usize, usize),
    LargeOut(usize, usize),
    /// One of `PARTS`.
    Mix(usize, usize),
    Sums(usize),
    Normalize(usize, usize),
    PictureOut,
}

/// All steps for a picture of side `n`, in order, and how long each takes against the others: milliseconds on an M6's GPU (12
/// cores) at its full clock. `Gpu::pace` is what this GPU makes of them.
fn steps(layers: &[Ready], n: usize) -> Vec<(Step, f64)> {
    let squares = 0..n.div_ceil(PART);
    let mut steps = vec![(Step::PictureIn, 0.15)];
    for (i, layer) in layers.iter().enumerate() {
        match layer {
            Ready::Convolve { conv, .. } => {
                // Its transforms go by the channels, its multiplications by both.
                let (from, to) = (4.0 * conv.from as f64, 4.0 * conv.to as f64);
                let cost = 0.02 + 5.9e-4 * (from + to) + 1.9e-5 * from * to;
                steps.extend((0..n / STEP).step_by(band(n)).map(|row| (Step::Convolve(i, row), cost)));
            }
            Ready::Large { .. } => {
                steps.extend(squares.clone().map(|row| (Step::LargeIn(i, row), 0.07)));
                steps.extend(squares.clone().map(|row| (Step::LargeOut(i, row), 0.16)));
            }
            Ready::Mix { .. } => steps.extend((0..PARTS).map(|p| (Step::Mix(i, p), 0.26))),
            Ready::Normalize { .. } => {
                steps.push((Step::Sums(i), 0.31));
                steps.extend((0..PARTS).map(|p| (Step::Normalize(i, p), 0.37)));
            }
        }
    }
    steps.push((Step::PictureOut, 0.4));
    // By the pixels, and a little to begin at all.
    steps.iter_mut().for_each(|(_, cost)| *cost = *cost * (n * n) as f64 / (LARGEST * LARGEST) as f64 + 0.01);
    steps
}

/// The rows of Winograd's squares made in one pass, for a side of `n`.
fn band(n: usize) -> usize {
    (SQUARES / (n / STEP)).min(n / STEP)
}

/// What the work is done in, as large as the largest tile needs it.
struct Room {
    picture: Buffer,
    /// The pictures between the layers.
    between: Vec<Buffer>,
    points: Buffer,
    products: Buffer,
    /// With a large convolution only.
    spectra: Option<[Buffer; 2]>,
    sums: [Buffer; 2],
    norm: Buffer,
    fine: Buffer,
}

/// A model, ready to run on the GPU.
pub struct Gpu {
    device: Retained<Device>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pipelines: Pipelines,
    roots: Vec<f32>,
    channels: Vec<usize>,
    layers: Vec<Ready>,
    ends: Ends,
    room: Option<Room>,
    /// The bytes of a number in the pictures and the weights.
    real: usize,
    /// The picture's side, its steps with their costs, and how many are done.
    side: usize,
    steps: Vec<(Step, f64)>,
    done: usize,
    /// The milliseconds a step takes here for each of its cost, as measured last.
    pace: f64,
}

/// layers.metal, `Layer`.
#[repr(C)]
struct Pass {
    side: u32,
    from: u32,
    to: u32,
    across: u32,
    first: u32,
    rows: u32,
}

/// layers.metal, `Ends`: `mean` is as long as four.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Ends {
    mean: [f32; 4],
    side: u32,
    shifts: u32,
    base: u32,
}

impl Gpu {
    /// `full`: calculated in full precision (32 bits) instead of half.
    pub fn new(device: &Retained<Device>, network: &Network, full: bool) -> Result<Gpu, String> {
        let real = if full { "float" } else { "half" };
        let names = ["", "2", "3", "4", "4x4"].map(|n| format!("typedef {real}{n} real{n};\n")).concat();
        let shaders = format!("#include <metal_stdlib>\nusing namespace metal;\n{names}{}", include_str!("layers.metal"));
        let library = device.newLibraryWithSource_options_error(&NSString::from_str(&shaders), None).map_err(|e| format!("the shader doesn't compile: {e}"))?;
        // The shader's function constants: FINISH, FOURS, ONTO.
        let pipeline_for = |name: &str, finish: u32, fours: usize, onto: bool| -> Result<Pipeline, String> {
            let constants = MTLFunctionConstantValues::new();
            let fours = fours as u32;
            // SAFETY: function constants 0 and 1 are uints, 2 a bool; the values are copied.
            unsafe {
                constants.setConstantValue_type_atIndex(NonNull::from(&finish).cast(), MTLDataType::UInt, 0);
                constants.setConstantValue_type_atIndex(NonNull::from(&fours).cast(), MTLDataType::UInt, 1);
                constants.setConstantValue_type_atIndex(NonNull::from(&onto).cast(), MTLDataType::Bool, 2);
            }
            let function = library.newFunctionWithName_constantValues_error(&NSString::from_str(name), &constants).map_err(|e| format!("no {name}: {e}"))?;
            device.newComputePipelineStateWithFunction_error(&function).map_err(|e| format!("no pipeline {name}: {e}"))
        };
        let pipeline = |name: &str| pipeline_for(name, 0, 1, false);
        let pipelines = Pipelines {
            squares_in: pipeline("squares_in")?,
            multiply: pipeline("multiply")?,
            squares_out: (0..7).map(|finish| pipeline_for("squares_out", finish, 1, false)).collect::<Result<_, _>>()?,
            large_in: pipeline("large_in")?,
            large_multiply: pipeline("large_multiply")?,
            large_out: pipeline("large_out")?,
            sum_pixels: pipeline("sum_pixels")?,
            sum_sums: pipeline("sum_sums")?,
            norm_values: pipeline("norm_values")?,
            normalize_onto: pipeline("normalize_onto")?,
            picture_in: pipeline("picture_in")?,
            picture_out: pipeline("picture_out")?,
        };
        let bytes = |values: &[u8]| {
            // SAFETY: the bytes are `values`, copied into the buffer.
            unsafe { device.newBufferWithBytes_length_options(NonNull::from(values).cast(), values.len(), MTLResourceOptions::MTLResourceStorageModeShared) }
                .ok_or_else(|| "no memory on the GPU".to_string())
        };
        let bias = |conv: &Conv| bytes(&reals(conv.bias.iter().copied(), full));
        let roots = (0..SIDE).flat_map(|k| {
            let angle = -std::f64::consts::TAU * k as f64 / SIDE as f64;
            [angle.cos() as f32, angle.sin() as f32]
        });
        // Working out the weights takes a while: several layers at once.
        let prepared: Vec<Vec<u8>> = std::thread::scope(|s| {
            let threads: Vec<_> = network.layers.chunks(network.layers.len().div_ceil(24)).map(|layers| s.spawn(|| {
                crate::render::text_edges::utility_priority();
                layers.iter().map(|layer| match layer {
                    Layer::Convolve { conv, .. } => reals(winograd_points(conv), full),
                    Layer::Large { conv, .. } => reals(large_weights(&spectrum(conv)), full),
                    Layer::Mix { conv, .. } => reals(mix_weights(conv), full),
                    Layer::Normalize { .. } => Vec::new(),
                }).collect::<Vec<_>>()
            })).collect();
            threads.into_iter().map(|t| t.join().map_err(|_| "preparing the weights failed".to_string())).collect::<Result<Vec<_>, _>>()
        })?.into_iter().flatten().collect();
        let layers = network.layers.iter().zip(&prepared).map(|(layer, weights)| Ok(match layer {
            Layer::Convolve { conv, from, to, finish } => Ready::Convolve {
                conv: Winograd { from: conv.from.div_ceil(4), to: conv.to / 4, weights: bytes(weights)?, bias: bias(conv)? },
                from: *from,
                to: *to,
                finish: *finish,
            },
            Layer::Large { conv, on } => Ready::Large { weights: bytes(weights)?, bias: bias(conv)?, on: *on },
            Layer::Mix { conv, from, to, add } => Ready::Mix {
                weights: bytes(weights)?,
                bias: bias(conv)?,
                from: *from,
                to: *to,
                channels: conv.to,
                pipeline: pipeline_for("mix_channels", 0, conv.from / 4, *add)?,
            },
            Layer::Normalize { weight, bias, from, onto } => Ready::Normalize { weight: weight.clone(), bias: bias.clone(), from: *from, onto: *onto },
        })).collect::<Result<_, String>>()?;
        let [r, g, b] = network.mean;
        Ok(Gpu {
            queue: device.newCommandQueue().ok_or("no command queue")?,
            pipelines,
            roots: roots.collect(),
            channels: network.channels.clone(),
            layers,
            ends: Ends {
                mean: [r, g, b, 0.0],
                side: 0,
                shifts: if network.shifted { SHIFTS.len() as u32 } else { 0 },
                base: match network.base {
                    Base::Nothing => 0,
                    Base::Nearest => 1,
                    Base::Bicubic => 2,
                },
            },
            room: None,
            real: if full { 4 } else { 2 },
            side: 0,
            steps: Vec::new(),
            done: 0,
            pace: 1.5,
            device: device.clone(),
        })
    }

    /// Starts on `picture` (`n` × `n`, 0xRRGGBB, `n` a multiple of 64 up to `LARGEST`), to make it `SCALE` times as large each
    /// way: `advance` until `finished`, then `result`.
    pub fn begin(&mut self, picture: &[u32], n: usize) -> Result<(), String> {
        assert!(picture.len() == n * n && n.is_multiple_of(64) && n <= LARGEST);
        if self.room.is_none() {
            self.room = Some(Room::new(&self.device, &self.channels, &self.layers, self.real)?);
        }
        if self.side != n {
            self.side = n;
            self.ends.side = n as u32;
            self.steps = steps(&self.layers, n);
        }
        self.done = 0;
        let room = self.room.as_ref().expect("made above");
        // SAFETY: the buffer is shared and holds n × n values of 4 bytes; every command of the picture before is done.
        unsafe { std::ptr::copy_nonoverlapping(picture.as_ptr(), room.picture.contents().as_ptr().cast(), n * n) };
        Ok(())
    }

    pub fn finished(&self) -> bool {
        self.done == self.steps.len()
    }

    /// The milliseconds the next step should take.
    pub fn next(&self) -> f64 {
        self.steps.get(self.done).map_or(0.0, |(_, cost)| cost * self.pace)
    }

    /// Does the next steps, as many as should fit into `room` milliseconds but at least one, and waits for them.
    /// The milliseconds they took the GPU.
    pub fn advance(&mut self, room: f64) -> Result<f64, String> {
        let commands = self.queue.commandBuffer().ok_or("no command buffer")?;
        let encoder = commands.computeCommandEncoder().ok_or("no encoder")?;
        let mut cost = 0.0;
        while let Some((step, one)) = self.steps.get(self.done) {
            if cost > 0.0 && (cost + one) * self.pace > room {
                break;
            }
            self.step(&encoder, *step);
            cost += one;
            self.done += 1;
        }
        encoder.endEncoding();
        commands.commit();
        // SAFETY: committed above.
        unsafe { commands.waitUntilCompleted() };
        if let Some(e) = unsafe { commands.error() } {
            return Err(e.to_string());
        }
        // SAFETY: GPU times of a completed command buffer (seconds).
        let took = unsafe { commands.GPUEndTime() - commands.GPUStartTime() } * 1e3;
        // Slower at once, faster by and by: the clock follows the load, and the game's own work may run beside it.
        let pace = took / cost;
        self.pace = if pace > self.pace { pace.min(self.pace * 2.0) } else { self.pace + (pace - self.pace) * 0.1 };
        Ok(took)
    }

    /// The finished picture.
    pub fn result(&self) -> Vec<u32> {
        let room = self.room.as_ref().expect("begun");
        // SAFETY: the buffer is shared and holds as many values, written by commands now done.
        unsafe { std::slice::from_raw_parts(room.fine.contents().as_ptr().cast::<u32>(), self.side * self.side * SCALE * SCALE) }.to_vec()
    }

    fn step(&self, e: &Encoder, step: Step) {
        let room = self.room.as_ref().expect("begun");
        let n = self.side;
        let p = &self.pipelines;
        // Where a part of a picture of so many channels starts.
        let part = |i: usize, channels: usize| i * (n * n / PARTS) * channels * self.real;
        match step {
            Step::PictureIn => {
                set(e, 3, &[self.ends]);
                set(e, 4, &SHIFTS);
                self.dispatch(e, &p.picture_in, &[&room.picture, &room.between[0]], None, [n, n, 1]);
            }
            Step::Convolve(i, row) => self.convolve(e, room, &self.layers[i], row),
            Step::LargeIn(i, row) => self.large(e, room, &self.layers[i], row, false),
            Step::LargeOut(i, row) => self.large(e, room, &self.layers[i], row, true),
            Step::Mix(i, number) => {
                let Ready::Mix { weights, bias, from, to, channels, pipeline } = &self.layers[i] else { return };
                let at = part(number, *channels);
                self.dispatch_at(e, pipeline, &[(&room.between[*from], at), (&room.between[*to], at), (weights, 0), (bias, 0)], None, [channels / 8, n * n / 4 / PARTS, 1]);
            }
            Step::Sums(i) => {
                let Ready::Normalize { weight, bias, from, .. } = &self.layers[i] else { return };
                self.dispatch(e, &p.sum_pixels, &[&room.between[*from], &room.sums[0]], None, [n * n / 64, 1, 1]);
                self.dispatch(e, &p.sum_sums, &[&room.sums[0], &room.sums[1]], None, [n * n / 4096, 1, 1]);
                set(e, 4, weight);
                set(e, 5, bias);
                self.dispatch(e, &p.norm_values, &[&room.sums[1], &room.norm], Some((3, &[n as u32])), [FEATURES / 4, 1, 1]);
            }
            Step::Normalize(i, number) => {
                let Ready::Normalize { from, onto, .. } = &self.layers[i] else { return };
                let at = part(number, FEATURES);
                self.dispatch_at(e, &p.normalize_onto, &[(&room.between[*from], at), (&room.between[*onto], at), (&room.norm, 0)], None, [FEATURES / 4, n * n / PARTS, 1]);
            }
            Step::PictureOut => {
                set(e, 3, &[self.ends]);
                set(e, 4, &CUBIC);
                self.dispatch(e, &p.picture_out, &[&room.picture, &room.between[self.channels.len() - 1], &room.fine], None, [n * SCALE, n * SCALE, 1]);
            }
        }
    }

    /// A band of a 3×3 convolution's rows of squares from `first`, then its finish.
    fn convolve(&self, e: &Encoder, room: &Room, layer: &Ready, first: usize) {
        let Ready::Convolve { conv, from, to, finish } = layer else { return };
        let (finish, with) = number(*finish);
        let (input, output) = (&room.between[*from], &room.between[*to]);
        let across = self.side / STEP;
        let rows = band(self.side).min(across - first);
        set(e, 2, &[Pass { side: self.side as u32, from: conv.from as u32, to: conv.to as u32, across: across as u32, first: first as u32, rows: rows as u32 }]);
        self.dispatch(e, &self.pipelines.squares_in, &[input, &room.points], None, [4 * conv.from, across * rows / 4, 1]);
        buffer(e, 3, &conv.weights, 0);
        self.dispatch(e, &self.pipelines.multiply, &[&room.points, &room.products], None, [conv.to / 2, across * rows / 4, POINTS * POINTS]);
        buffer(e, 3, &conv.bias, 0);
        buffer(e, 4, with.map_or(input, |with| &room.between[with]), 0);
        self.dispatch(e, &self.pipelines.squares_out[finish as usize], &[&room.products, output], None, [4 * conv.to, across * rows / 4, 1]);
    }

    /// A row of squares of the 17×17 convolution of a picture's first `LARGE` channels: into frequencies, or multiplied and
    /// `back` in the channels' place.
    fn large(&self, e: &Encoder, room: &Room, layer: &Ready, row: usize, back: bool) {
        let (Ready::Large { weights, bias, on }, Some(spectra)) = (layer, &room.spectra) else { return };
        let picture = &room.between[*on];
        let across = self.side.div_ceil(PART);
        let groups = MTLSize { width: across, height: 1, depth: PAIRS };
        // A thread for every eight of the square's values.
        let threads = MTLSize { width: SIDE * SIDE / 8, height: 1, depth: 1 };
        let square = |pipeline: &Pipeline, from: &Buffer, to: &Buffer| {
            // SAFETY: the shaders' threadgroup memory 0 is a square of complex numbers.
            unsafe { e.setThreadgroupMemoryLength_atIndex(SIDE * SIDE * 8, 0) };
            e.setComputePipelineState(pipeline);
            buffer(e, 0, from, 0);
            buffer(e, 1, to, 0);
            set(e, 2, &[self.side as u32, across as u32, row as u32]);
            set(e, 3, &self.roots);
            buffer(e, 4, bias, 0);
            e.dispatchThreadgroups_threadsPerThreadgroup(groups, threads);
        };
        if back {
            self.dispatch(e, &self.pipelines.large_multiply, &[&spectra[0], &spectra[1], weights], Some((3, &[(row * across) as u32])), [SIDE * SIDE, across, 1]);
            square(&self.pipelines.large_out, &spectra[1], picture);
        } else {
            square(&self.pipelines.large_in, picture, &spectra[0]);
        }
    }

    /// Runs `pipeline` once per point of `grid`, `buffers` from index 0, `values` at theirs.
    fn dispatch(&self, e: &Encoder, pipeline: &Pipeline, buffers: &[&Buffer], values: Option<(usize, &[u32])>, grid: [usize; 3]) {
        buffers.iter().enumerate().for_each(|(i, b)| buffer(e, i, b, 0));
        self.dispatch_at(e, pipeline, &[], values, grid);
    }

    /// `dispatch`, each buffer from the byte given.
    fn dispatch_at(&self, e: &Encoder, pipeline: &Pipeline, buffers: &[(&Buffer, usize)], values: Option<(usize, &[u32])>, grid: [usize; 3]) {
        e.setComputePipelineState(pipeline);
        buffers.iter().enumerate().for_each(|(i, (b, at))| buffer(e, i, b, *at));
        if let Some((i, v)) = values {
            set(e, i, v);
        }
        let width = pipeline.threadExecutionWidth();
        let height = if grid[1] > 1 { pipeline.maxTotalThreadsPerThreadgroup() / width } else { 1 };
        let group = MTLSize { width: width.min(grid[0]), height: height.min(grid[1]).min(8), depth: 1 };
        e.dispatchThreads_threadsPerThreadgroup(MTLSize { width: grid[0], height: grid[1], depth: grid[2] }, group);
    }
}

impl Room {
    fn new(device: &Device, channels: &[usize], layers: &[Ready], real: usize) -> Result<Room, String> {
        let n = LARGEST;
        let make = |bytes: usize, options| device.newBufferWithLength_options(bytes, options).ok_or_else(|| "no memory on the GPU".to_string());
        let private = |bytes: usize| make(bytes, MTLResourceOptions::MTLResourceStorageModePrivate);
        let shared = |bytes: usize| make(bytes, MTLResourceOptions::MTLResourceStorageModeShared);
        let most = channels.iter().max().copied().unwrap_or(0);
        let points = || private(POINTS * POINTS * SQUARES * most * real);
        let squares = n.div_ceil(PART);
        let spectrum = || private(squares * squares * SIDE * SIDE * PAIRS * 8);
        Ok(Room {
            picture: shared(n * n * 4)?,
            between: channels.iter().map(|c| private(n * n * c * real)).collect::<Result<_, _>>()?,
            points: points()?,
            products: points()?,
            spectra: if layers.iter().any(|l| matches!(l, Ready::Large { .. })) { Some([spectrum()?, spectrum()?]) } else { None },
            sums: [private(n * n / 64 * 32)?, private(n * n / 4096 * 32)?],
            norm: private(FEATURES * 2 * 4)?,
            fine: shared(n * n * SCALE * SCALE * 4)?,
        })
    }
}

fn buffer(e: &Encoder, index: usize, buffer: &Buffer, at: usize) {
    // SAFETY: the callers give each shader the buffers it declares, as large as it reads and writes.
    unsafe { e.setBuffer_offset_atIndex(Some(buffer), at, index) };
}

fn set<T>(e: &Encoder, index: usize, values: &[T]) {
    // SAFETY: the bytes are `values`, copied into the command.
    unsafe { e.setBytes_length_atIndex(NonNull::from(values).cast::<c_void>(), std::mem::size_of_val(values), index) };
}

/// A 3×3 convolution's weights in layers.metal's order: by point, four outputs, four inputs, a matrix whose
/// columns are the inputs.
fn winograd_points(conv: &Conv) -> impl Iterator<Item = f32> {
    let kernels: Vec<_> = (0..conv.to * conv.from).map(|i| winograd(conv, i / conv.from, i % conv.from)).collect();
    let from = conv.from.div_ceil(4);
    let (one, channels) = (4 * from * conv.to, conv.from);
    (0..POINTS * POINTS * one)
        .map(move |i| {
            let (o, c) = matrix_place(i % one, from);
            if c < channels { kernels[o * channels + c][i / one] } else { 0.0 }
        })
}

/// The output and the input channel of number `i` of matrices of four by four, `from` in a row.
fn matrix_place(i: usize, from: usize) -> (usize, usize) {
    (i / 16 / from * 4 + i % 4, i / 16 % from * 4 + i % 16 / 4)
}

/// The large convolution's: by frequency, input pair, output pair, the straight weight and the mirrored one.
fn large_weights(s: &Spectrum) -> impl Iterator<Item = f32> {
    s.straight.iter().zip(&s.mirrored).flat_map(|(s, m)| (0..PAIRS).flat_map(move |q| [s.re[q], s.im[q], m.re[q], m.im[q]]))
}

/// The 1×1 convolution's, as `winograd_points` for one point.
fn mix_weights(conv: &Conv) -> impl Iterator<Item = f32> {
    (0..conv.from * conv.to).map(|i| matrix_place(i, conv.from / 4)).map(|(o, c)| conv.weight[o * conv.from + c])
}

/// The bytes of numbers in full or half precision.
fn reals(values: impl IntoIterator<Item = f32>, full: bool) -> Vec<u8> {
    let values = values.into_iter();
    if full { values.flat_map(f32::to_le_bytes).collect() } else { values.flat_map(|v| half(v).to_le_bytes()).collect() }
}

/// The nearest half-precision number.
fn half(v: f32) -> u16 {
    let sign = (v.to_bits() >> 16 & 0x8000) as u16;
    let v = v.abs();
    if v < 6.103_515_6e-5 {
        // Below the smallest normal number: steps of 2⁻²⁴.
        return sign | (v * 16_777_216.0).round_ties_even() as u16;
    }
    // 13 bits fewer, rounded, and the exponent's zero moved from 127 to 15.
    let bits = v.to_bits();
    let rounded = (0xfff + bits + (bits >> 13 & 1)) >> 13;
    sign | (rounded.saturating_sub(112 << 10)).min(0x7bff) as u16
}
