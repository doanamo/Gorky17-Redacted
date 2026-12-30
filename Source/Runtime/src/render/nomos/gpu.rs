//! The model on the GPU, through Metal (nomos.metal). Another system's GPU needs this file and the
//! shaders again in its own language; the weights' forms (weights.rs) stay.

use super::tiles::LARGEST;
use super::fourier::SIDE;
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
/// The milliseconds in one command buffer at most: the GPU can show the game's window between two.
pub const SLICE: f64 = 3.0;
/// What the large convolution's squares move on by, and the channel pairs.
const PART: usize = SIDE - (LARGE_SIDE - 1);
const PAIRS: usize = LARGE / 2;

struct Winograd {
    from: usize,
    to: usize,
    weights: Buffer,
    bias: Buffer,
}

struct Block {
    widen: Winograd,
    narrow: Winograd,
    large: Buffer,
    large_bias: Buffer,
    attention: Winograd,
    refine: Buffer,
    refine_bias: Buffer,
    norm_weight: Vec<f32>,
    norm_bias: Vec<f32>,
}

struct Pipelines {
    squares_in: Pipeline,
    multiply: Pipeline,
    /// By what follows the convolution: nothing, mish, the attention.
    squares_out: [Pipeline; 3],
    large_in: Pipeline,
    large_multiply: Pipeline,
    large_out: Pipeline,
    refine: Pipeline,
    sum_pixels: Pipeline,
    sum_sums: Pipeline,
    norm_values: Pipeline,
    normalize_onto: Pipeline,
    picture_in: Pipeline,
    picture_out: Pipeline,
}

/// A step of the work, short enough to fit into what a frame of the game leaves of the GPU.
#[derive(Clone, Copy)]
enum Step {
    PictureIn,
    /// A band of a 3×3 convolution's rows, from this one.
    First(usize),
    Widen(usize, usize),
    Narrow(usize, usize),
    Attention(usize, usize),
    Last(usize),
    /// A row of the large convolution's squares: into frequencies (all rows before the first comes back,
    /// as the result takes the input's place), multiplied and back.
    LargeIn(usize, usize),
    LargeOut(usize, usize),
    /// One of `PARTS`.
    Refine(usize, usize),
    Sums(usize),
    Normalize(usize),
    PictureOut,
}

impl Step {
    /// How long it takes for a side of `n`: `cost` by its pixels, and a little to begin at all.
    fn cost(self, n: usize) -> f64 {
        self.largest_cost() * (n * n) as f64 / (LARGEST * LARGEST) as f64 + 0.01
    }

    /// How long it takes against the others: milliseconds for a side of 512 on an M6's GPU (12 cores) at its full
    /// clock. `Gpu::pace` is what this GPU makes of them.
    fn largest_cost(self) -> f64 {
        match self {
            Step::PictureIn | Step::First(_) => 0.15,
            Step::Widen(..) | Step::Narrow(..) => 0.29,
            Step::Attention(..) | Step::Last(_) => 0.18,
            Step::LargeIn(..) => 0.07,
            Step::LargeOut(..) => 0.16,
            Step::Refine(..) => 0.26,
            Step::Sums(_) => 0.31,
            Step::Normalize(..) => 0.37,
            Step::PictureOut => 0.4,
        }
    }

    /// All of them for a picture of side `n`, in order.
    fn all(n: usize, blocks: usize) -> Vec<Step> {
        let bands = || (0..n / STEP).step_by(band(n));
        let squares = 0..n.div_ceil(PART);
        let mut steps = vec![Step::PictureIn];
        steps.extend(bands().map(Step::First));
        for b in 0..blocks {
            steps.extend(bands().map(|r| Step::Widen(b, r)));
            steps.extend(bands().map(|r| Step::Narrow(b, r)));
            steps.extend(squares.clone().map(|r| Step::LargeIn(b, r)));
            steps.extend(squares.clone().map(|r| Step::LargeOut(b, r)));
            steps.extend(bands().map(|r| Step::Attention(b, r)));
            steps.extend((0..PARTS).map(|p| Step::Refine(b, p)));
            steps.push(Step::Sums(b));
            steps.extend((0..PARTS).map(Step::Normalize));
        }
        steps.extend(bands().map(Step::Last));
        steps.push(Step::PictureOut);
        steps
    }
}

/// The rows of Winograd's squares made in one pass, for a side of `n`.
fn band(n: usize) -> usize {
    (SQUARES / (n / STEP)).min(n / STEP)
}

/// The pictures between the layers, as large as the largest tile's.
struct Room {
    picture: Buffer,
    input: Buffer,
    x: Buffer,
    wide: Buffer,
    y: Buffer,
    z: Buffer,
    last: Buffer,
    points: Buffer,
    products: Buffer,
    spectra: [Buffer; 2],
    sums: [Buffer; 2],
    norm: Buffer,
    fine: Buffer,
}

/// The model, ready to run on the GPU.
pub struct Gpu {
    device: Retained<Device>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pipelines: Pipelines,
    roots: Vec<f32>,
    first: Winograd,
    blocks: Vec<Block>,
    last: Winograd,
    room: Option<Room>,
    /// The picture's side, its steps, and how many are done.
    side: usize,
    steps: Vec<Step>,
    done: usize,
    /// The milliseconds a step takes here for each of its `cost`, as measured last.
    pace: f64,
}

/// nomos.metal, `Layer`.
#[repr(C)]
struct Layer {
    side: u32,
    from: u32,
    to: u32,
    across: u32,
    first: u32,
    rows: u32,
}

impl Gpu {
    pub fn new(device: &Retained<Device>, weights: &Weights) -> Result<Gpu, String> {
        let library = device.newLibraryWithSource_options_error(&NSString::from_str(include_str!("nomos.metal")), None).map_err(|e| format!("the shader doesn't compile: {e}"))?;
        let pipeline = |name: &str, finish: u32| -> Result<Pipeline, String> {
            let constants = MTLFunctionConstantValues::new();
            // SAFETY: function constant 0 is the shader's FINISH, a uint; the value is copied.
            unsafe { constants.setConstantValue_type_atIndex(NonNull::from(&finish).cast(), MTLDataType::UInt, 0) };
            let function = library.newFunctionWithName_constantValues_error(&NSString::from_str(name), &constants).map_err(|e| format!("no {name}: {e}"))?;
            device.newComputePipelineStateWithFunction_error(&function).map_err(|e| format!("no pipeline {name}: {e}"))
        };
        let pipelines = Pipelines {
            squares_in: pipeline("squares_in", 0)?,
            multiply: pipeline("multiply", 0)?,
            squares_out: [pipeline("squares_out", 0)?, pipeline("squares_out", 1)?, pipeline("squares_out", 2)?],
            large_in: pipeline("large_in", 0)?,
            large_multiply: pipeline("large_multiply", 0)?,
            large_out: pipeline("large_out", 0)?,
            refine: pipeline("refine", 0)?,
            sum_pixels: pipeline("sum_pixels", 0)?,
            sum_sums: pipeline("sum_sums", 0)?,
            norm_values: pipeline("norm_values", 0)?,
            normalize_onto: pipeline("normalize_onto", 0)?,
            picture_in: pipeline("picture_in", 0)?,
            picture_out: pipeline("picture_out", 0)?,
        };
        let halves = |values: &[u16]| {
            // SAFETY: the bytes are `values`, copied into the buffer.
            unsafe { device.newBufferWithBytes_length_options(NonNull::from(values).cast(), size_of_val(values), MTLResourceOptions::MTLResourceStorageModeShared) }
                .ok_or_else(|| "no memory on the GPU".to_string())
        };
        let bias = |conv: &Conv| halves(&conv.bias.iter().copied().map(half).collect::<Vec<_>>());
        let winograd = |conv: &Conv, points: &[u16]| -> Result<Winograd, String> {
            Ok(Winograd { from: conv.from.div_ceil(4), to: conv.to / 4, weights: halves(points)?, bias: bias(conv)? })
        };
        let roots = (0..SIDE).flat_map(|k| {
            let angle = -std::f64::consts::TAU * k as f64 / SIDE as f64;
            [angle.cos() as f32, angle.sin() as f32]
        });
        // Working out the weights takes a while: all blocks at once.
        let prepared: Vec<[Vec<u16>; 5]> = std::thread::scope(|s| {
            let threads: Vec<_> = weights.blocks.iter().map(|b| s.spawn(|| {
                crate::render::text_edges::utility_priority();
                [winograd_points(&b.widen), winograd_points(&b.narrow), large_weights(&b.large), winograd_points(&b.attention), refine_weights(&b.refine)]
            })).collect();
            threads.into_iter().map(|t| t.join().map_err(|_| "preparing the weights failed".to_string())).collect::<Result<_, _>>()
        })?;
        let block = |(b, [widen, narrow, large, attention, refine]): (&super::weights::Block, &[Vec<u16>; 5])| -> Result<Block, String> {
            Ok(Block {
                widen: winograd(&b.widen, widen)?,
                narrow: winograd(&b.narrow, narrow)?,
                large: halves(large)?,
                large_bias: bias(&b.large)?,
                attention: winograd(&b.attention, attention)?,
                refine: halves(refine)?,
                refine_bias: bias(&b.refine)?,
                norm_weight: b.norm_weight.clone(),
                norm_bias: b.norm_bias.clone(),
            })
        };
        Ok(Gpu {
            queue: device.newCommandQueue().ok_or("no command queue")?,
            pipelines,
            roots: roots.collect(),
            first: winograd(&weights.first, &winograd_points(&weights.first))?,
            blocks: weights.blocks.iter().zip(&prepared).map(block).collect::<Result<_, _>>()?,
            last: winograd(&weights.last, &winograd_points(&weights.last))?,
            room: None,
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
            self.room = Some(Room::new(&self.device)?);
        }
        if self.side != n {
            self.side = n;
            self.steps = Step::all(n, self.blocks.len());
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
        self.steps.get(self.done).map_or(0.0, |s| s.cost(self.side) * self.pace)
    }

    /// Does the next steps, as many as should fit into `room` milliseconds but at least one, and waits for them.
    /// The milliseconds they took the GPU.
    pub fn advance(&mut self, room: f64) -> Result<f64, String> {
        let commands = self.queue.commandBuffer().ok_or("no command buffer")?;
        let encoder = commands.computeCommandEncoder().ok_or("no encoder")?;
        let mut cost = 0.0;
        while let Some(step) = self.steps.get(self.done) {
            if cost > 0.0 && (cost + step.cost(self.side)) * self.pace > room {
                break;
            }
            self.step(&encoder, *step);
            cost += step.cost(self.side);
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
        // Where a part of a picture of 64 half-precision channels starts.
        let part = |i: usize| i * (n * n / PARTS) * FEATURES * 2;
        match step {
            Step::PictureIn => self.dispatch(e, &p.picture_in, &[&room.picture, &room.input], None, [n * n, 1, 1]),
            Step::First(row) => self.convolve(e, room, &self.first, (&room.input, &room.x), row, 0),
            Step::Widen(b, row) => self.convolve(e, room, &self.blocks[b].widen, (&room.x, &room.wide), row, 1),
            Step::Narrow(b, row) => self.convolve(e, room, &self.blocks[b].narrow, (&room.wide, &room.y), row, 0),
            Step::LargeIn(b, row) => self.large(e, room, &self.blocks[b], row, false),
            Step::LargeOut(b, row) => self.large(e, room, &self.blocks[b], row, true),
            Step::Attention(b, row) => self.convolve(e, room, &self.blocks[b].attention, (&room.y, &room.z), row, 2),
            Step::Refine(b, i) => {
                let b = &self.blocks[b];
                self.dispatch_at(e, &p.refine, &[(&room.z, part(i)), (&room.y, part(i)), (&b.refine, 0), (&b.refine_bias, 0)], None, [FEATURES / 8, n * n / 4 / PARTS, 1]);
            }
            Step::Sums(b) => {
                self.dispatch(e, &p.sum_pixels, &[&room.y, &room.sums[0]], None, [n * n / 64, 1, 1]);
                self.dispatch(e, &p.sum_sums, &[&room.sums[0], &room.sums[1]], None, [n * n / 4096, 1, 1]);
                set(e, 4, &self.blocks[b].norm_weight);
                set(e, 5, &self.blocks[b].norm_bias);
                self.dispatch(e, &p.norm_values, &[&room.sums[1], &room.norm], Some((3, &[n as u32])), [FEATURES / 4, 1, 1]);
            }
            Step::Normalize(i) => self.dispatch_at(e, &p.normalize_onto, &[(&room.y, part(i)), (&room.x, part(i)), (&room.norm, 0)], None, [FEATURES / 4, n * n / PARTS, 1]),
            Step::Last(row) => self.convolve(e, room, &self.last, (&room.x, &room.last), row, 0),
            Step::PictureOut => self.dispatch(e, &p.picture_out, &[&room.picture, &room.last, &room.fine], Some((3, &[n as u32])), [n * SCALE, n * SCALE, 1]),
        }
    }

    /// A band of a 3×3 convolution's rows of squares from `first`, then what `finish` says (nomos.metal, `FINISH`).
    fn convolve(&self, e: &Encoder, room: &Room, conv: &Winograd, (input, output): (&Buffer, &Buffer), first: usize, finish: usize) {
        let across = self.side / STEP;
        let rows = band(self.side).min(across - first);
        let layer = [Layer { side: self.side as u32, from: conv.from as u32, to: conv.to as u32, across: across as u32, first: first as u32, rows: rows as u32 }];
        set(e, 2, &layer);
        self.dispatch(e, &self.pipelines.squares_in, &[input, &room.points], None, [4 * conv.from, across * rows / 4, 1]);
        buffer(e, 3, &conv.weights, 0);
        self.dispatch(e, &self.pipelines.multiply, &[&room.points, &room.products], None, [conv.to / 2, across * rows / 4, POINTS * POINTS]);
        buffer(e, 3, &conv.bias, 0);
        buffer(e, 4, input, 0);
        self.dispatch(e, &self.pipelines.squares_out[finish], &[&room.products, output], None, [4 * conv.to, across * rows / 4, 1]);
    }

    /// A row of squares of the 17×17 convolution of `y`'s first `LARGE` channels: into frequencies, or multiplied and
    /// `back` in the channels' place.
    fn large(&self, e: &Encoder, room: &Room, b: &Block, row: usize, back: bool) {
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
            buffer(e, 4, &b.large_bias, 0);
            e.dispatchThreadgroups_threadsPerThreadgroup(groups, threads);
        };
        if back {
            self.dispatch(e, &self.pipelines.large_multiply, &[&room.spectra[0], &room.spectra[1], &b.large], Some((3, &[(row * across) as u32])), [SIDE * SIDE, across, 1]);
            square(&self.pipelines.large_out, &room.spectra[1], &room.y);
        } else {
            square(&self.pipelines.large_in, &room.y, &room.spectra[0]);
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
    fn new(device: &Device) -> Result<Room, String> {
        let n = LARGEST;
        let make = |bytes: usize, options| device.newBufferWithLength_options(bytes, options).ok_or_else(|| "no memory on the GPU".to_string());
        let private = |bytes: usize| make(bytes, MTLResourceOptions::MTLResourceStorageModePrivate);
        let shared = |bytes: usize| make(bytes, MTLResourceOptions::MTLResourceStorageModeShared);
        let picture = |channels: usize| private(n * n * channels * 2);
        let points = |channels: usize| private(POINTS * POINTS * SQUARES * channels * 2);
        let squares = n.div_ceil(PART);
        let spectrum = || private(squares * squares * SIDE * SIDE * PAIRS * 8);
        Ok(Room {
            picture: shared(n * n * 4)?,
            input: picture(4)?,
            x: picture(FEATURES)?,
            wide: picture(2 * FEATURES)?,
            y: picture(FEATURES)?,
            z: picture(FEATURES)?,
            last: picture(OUTPUTS)?,
            points: points(2 * FEATURES)?,
            products: points(2 * FEATURES)?,
            spectra: [spectrum()?, spectrum()?],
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

/// A 3×3 convolution's weights in nomos.metal's order: by point, four outputs, four inputs, a matrix whose
/// columns are the inputs.
fn winograd_points(conv: &Conv) -> Vec<u16> {
    let kernels: Vec<_> = (0..conv.to * conv.from).map(|i| winograd(conv, i / conv.from, i % conv.from)).collect();
    let from = conv.from.div_ceil(4);
    let one = 4 * from * conv.to;
    (0..POINTS * POINTS * one)
        .map(|i| {
            let (o, c) = matrix_place(i % one, from);
            half(if c < conv.from { kernels[o * conv.from + c][i / one] } else { 0.0 })
        })
        .collect()
}

/// The output and the input channel of number `i` of matrices of four by four, `from` in a row.
fn matrix_place(i: usize, from: usize) -> (usize, usize) {
    (i / 16 / from * 4 + i % 4, i / 16 % from * 4 + i % 16 / 4)
}

/// The large convolution's: by frequency, input pair, output pair, the straight weight and the mirrored one.
fn large_weights(conv: &Conv) -> Vec<u16> {
    let s = spectrum(conv);
    s.straight.iter().zip(&s.mirrored).flat_map(|(s, m)| (0..PAIRS).flat_map(move |q| [s.re[q], s.im[q], m.re[q], m.im[q]])).map(half).collect()
}

/// The 1×1 convolution's, as `winograd_points` for one point.
fn refine_weights(conv: &Conv) -> Vec<u16> {
    (0..conv.from * conv.to).map(|i| matrix_place(i, conv.from / 4)).map(|(o, c)| half(conv.weight[o * conv.from + c])).collect()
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
