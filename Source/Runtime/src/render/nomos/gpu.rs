//! The model on the GPU, through Metal (nomos.metal). Another system's GPU needs this file and the
//! shaders again in its own language; the weights' forms (weights.rs) stay.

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

/// The rows of Winograd's squares made in one pass.
const BAND: usize = 8;
/// The blocks in one command buffer: the GPU can show the game's window between two.
const BLOCKS_AT_ONCE: usize = 4;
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

/// The pictures between the layers, for one picture's side.
struct Room {
    side: usize,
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
            let threads: Vec<_> = weights.blocks.iter().map(|b| s.spawn(|| [winograd_points(&b.widen), winograd_points(&b.narrow), large_weights(&b.large), winograd_points(&b.attention), refine_weights(&b.refine)])).collect();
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
            device: device.clone(),
        })
    }

    /// `picture` (`n` × `n`, 0xRRGGBB, `n` a multiple of 64) `SCALE` times as large each way.
    pub fn run(&mut self, picture: &[u32], n: usize) -> Result<Vec<u32>, String> {
        assert!(picture.len() == n * n && n.is_multiple_of(64));
        if self.room.as_ref().is_none_or(|r| r.side != n) {
            self.room = Some(Room::new(&self.device, n)?);
        }
        let room = self.room.as_ref().expect("made above");
        // SAFETY: the buffer is shared and holds n × n values of 4 bytes; no command reads it yet.
        unsafe { std::ptr::copy_nonoverlapping(picture.as_ptr(), room.picture.contents().as_ptr().cast(), n * n) };
        let mut waiting = Vec::new();
        let mut pass = |work: &dyn Fn(&Encoder)| -> Result<(), String> {
            let commands = self.queue.commandBuffer().ok_or("no command buffer")?;
            let encoder = commands.computeCommandEncoder().ok_or("no encoder")?;
            work(&encoder);
            encoder.endEncoding();
            commands.commit();
            waiting.push(commands);
            Ok(())
        };
        pass(&|e| {
            self.dispatch(e, &self.pipelines.picture_in, &[&room.picture, &room.input], None, [n * n, 1, 1]);
            self.convolve(e, room, &self.first, &room.input, &room.x, 0);
        })?;
        for blocks in self.blocks.chunks(BLOCKS_AT_ONCE) {
            pass(&|e| blocks.iter().for_each(|b| self.block(e, room, b)))?;
        }
        pass(&|e| {
            self.convolve(e, room, &self.last, &room.x, &room.last, 0);
            self.dispatch(e, &self.pipelines.picture_out, &[&room.picture, &room.last, &room.fine], Some((3, &[n as u32])), [n * SCALE, n * SCALE, 1]);
        })?;
        for commands in &waiting {
            // SAFETY: committed above.
            unsafe { commands.waitUntilCompleted() };
            if let Some(e) = unsafe { commands.error() } {
                return Err(e.to_string());
            }
        }
        let count = n * n * SCALE * SCALE;
        // SAFETY: the buffer is shared and holds `count` values, written by commands now done.
        Ok(unsafe { std::slice::from_raw_parts(room.fine.contents().as_ptr().cast::<u32>(), count) }.to_vec())
    }

    fn block(&self, e: &Encoder, room: &Room, b: &Block) {
        let n = room.side;
        let p = &self.pipelines;
        self.convolve(e, room, &b.widen, &room.x, &room.wide, 1);
        self.convolve(e, room, &b.narrow, &room.wide, &room.y, 0);
        self.large(e, room, b);
        self.convolve(e, room, &b.attention, &room.y, &room.z, 2);
        self.dispatch(e, &p.refine, &[&room.z, &room.y, &b.refine, &b.refine_bias], None, [FEATURES / 8, n * n / 4, 1]);
        self.dispatch(e, &p.sum_pixels, &[&room.y, &room.sums[0]], None, [n * n / 64, 1, 1]);
        self.dispatch(e, &p.sum_sums, &[&room.sums[0], &room.sums[1]], None, [n * n / 4096, 1, 1]);
        set(e, 4, &b.norm_weight);
        set(e, 5, &b.norm_bias);
        self.dispatch(e, &p.norm_values, &[&room.sums[1], &room.norm], Some((3, &[n as u32])), [FEATURES / 4, 1, 1]);
        self.dispatch(e, &p.normalize_onto, &[&room.y, &room.x, &room.norm], None, [FEATURES / 4, n * n, 1]);
    }

    /// A 3×3 convolution, then what `finish` says (nomos.metal, `FINISH`).
    fn convolve(&self, e: &Encoder, room: &Room, conv: &Winograd, input: &Buffer, output: &Buffer, finish: usize) {
        let across = room.side / STEP;
        for first in (0..across).step_by(BAND) {
            let rows = BAND.min(across - first);
            let layer = [Layer { side: room.side as u32, from: conv.from as u32, to: conv.to as u32, across: across as u32, first: first as u32, rows: rows as u32 }];
            set(e, 2, &layer);
            self.dispatch(e, &self.pipelines.squares_in, &[input, &room.points], None, [4 * conv.from, across * rows / 4, 1]);
            buffer(e, 3, &conv.weights);
            self.dispatch(e, &self.pipelines.multiply, &[&room.points, &room.products], None, [conv.to / 2, across * rows / 4, POINTS * POINTS]);
            buffer(e, 3, &conv.bias);
            buffer(e, 4, input);
            self.dispatch(e, &self.pipelines.squares_out[finish], &[&room.products, output], None, [4 * conv.to, across * rows / 4, 1]);
        }
    }

    /// The 17×17 convolution of `y`'s first `LARGE` channels, in their place.
    fn large(&self, e: &Encoder, room: &Room, b: &Block) {
        let across = room.side.div_ceil(PART);
        let groups = MTLSize { width: across, height: across, depth: PAIRS };
        // A thread for every eight of the square's values.
        let threads = MTLSize { width: SIDE * SIDE / 8, height: 1, depth: 1 };
        // SAFETY: the shaders' threadgroup memory 0 is a square of complex numbers.
        unsafe { e.setThreadgroupMemoryLength_atIndex(SIDE * SIDE * 8, 0) };
        let square = |pipeline: &Pipeline, from: &Buffer, to: &Buffer| {
            e.setComputePipelineState(pipeline);
            buffer(e, 0, from);
            buffer(e, 1, to);
            set(e, 2, &[room.side as u32, across as u32]);
            set(e, 3, &self.roots);
            buffer(e, 4, &b.large_bias);
            e.dispatchThreadgroups_threadsPerThreadgroup(groups, threads);
        };
        square(&self.pipelines.large_in, &room.y, &room.spectra[0]);
        self.dispatch(e, &self.pipelines.large_multiply, &[&room.spectra[0], &room.spectra[1], &b.large], None, [SIDE * SIDE, across * across, 1]);
        square(&self.pipelines.large_out, &room.spectra[1], &room.y);
    }

    /// Runs `pipeline` once per point of `grid`, `buffers` from index 0, `values` at theirs.
    fn dispatch(&self, e: &Encoder, pipeline: &Pipeline, buffers: &[&Buffer], values: Option<(usize, &[u32])>, grid: [usize; 3]) {
        e.setComputePipelineState(pipeline);
        buffers.iter().enumerate().for_each(|(i, b)| buffer(e, i, b));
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
    fn new(device: &Device, n: usize) -> Result<Room, String> {
        let make = |bytes: usize, options| device.newBufferWithLength_options(bytes, options).ok_or_else(|| "no memory on the GPU".to_string());
        let private = |bytes: usize| make(bytes, MTLResourceOptions::MTLResourceStorageModePrivate);
        let shared = |bytes: usize| make(bytes, MTLResourceOptions::MTLResourceStorageModeShared);
        let picture = |channels: usize| private(n * n * channels * 2);
        let points = |channels: usize| private(POINTS * POINTS * (n / STEP) * BAND * channels * 2);
        let squares = n.div_ceil(PART);
        let spectrum = || private(squares * squares * SIDE * SIDE * PAIRS * 8);
        Ok(Room {
            side: n,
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

fn buffer(e: &Encoder, index: usize, buffer: &Buffer) {
    // SAFETY: the callers give each shader the buffers it declares, as large as it reads and writes.
    unsafe { e.setBuffer_offset_atIndex(Some(buffer), 0, index) };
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
    let rounded = (bits + 0xfff + (bits >> 13 & 1)) >> 13;
    sign | (rounded.saturating_sub(112 << 10)).min(0x7bff) as u16
}
