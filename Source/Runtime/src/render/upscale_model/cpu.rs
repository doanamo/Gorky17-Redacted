//! A model's network on the CPU, on the cores the game leaves free (headroom.rs). Pictures are rows of pixels, a pixel's channels together, so
//! that the loops over channels become vector instructions; the hot loops work on arrays of a fixed
//! length for that.

use super::headroom;
use super::fourier::{Complex, LANES, SIDE, transform_square};
use super::lanes::{COUNT as LANES4, Lanes};
use super::network::{Base, CUBIC, Finish, Layer, Network, SHIFTS};
use super::weights::*;
use std::sync::Mutex;

/// The channels a loop takes at once.
const WIDE: usize = 16;
/// Winograd's squares transformed together, few enough to stay in the core's cache.
const SQUARES: usize = 24;
/// The rows of a product made together: with `WIDE` columns, as many as the vector registers hold.
const ROWS: usize = 6;

/// A matrix from input to output channels, a panel per `WIDE` outputs: by input, then output.
type Panels = Vec<[f32; WIDE]>;

struct Winograd {
    from: usize,
    to: usize,
    /// By point.
    points: Vec<Panels>,
    bias: Vec<f32>,
}

/// A layer (network.rs) with its weights as they are multiplied by.
enum Ready {
    Convolve { conv: Winograd, from: usize, to: usize, finish: Finish },
    Large { spectrum: Spectrum, bias: Vec<f32>, on: usize },
    Mix { weights: Panels, bias: Vec<f32>, from: usize, to: usize, add: bool },
    Normalize { weight: Vec<f32>, bias: Vec<f32>, from: usize, onto: usize },
}

/// A model, ready to run on the CPU.
pub struct Engine {
    channels: Vec<usize>,
    mean: [f32; 3],
    shifted: bool,
    layers: Vec<Ready>,
    base: Base,
}

fn panels(from: usize, to: usize, weight: impl Fn(usize, usize) -> f32) -> Panels {
    (0..to / WIDE).flat_map(|p| (0..from).map(move |i| (p, i))).map(|(p, i)| std::array::from_fn(|o| weight(p * WIDE + o, i))).collect()
}

impl Winograd {
    fn new(conv: &Conv) -> Winograd {
        let kernels: Vec<_> = (0..conv.to * conv.from).map(|i| winograd(conv, i / conv.from, i % conv.from)).collect();
        // As the source's channels are.
        let from = conv.from.next_multiple_of(WIDE);
        let points = (0..POINTS * POINTS).map(|p| panels(from, conv.to, |o, i| if i < conv.from { kernels[o * conv.from + i][p] } else { 0.0 })).collect();
        Winograd { from, to: conv.to, points, bias: conv.bias.clone() }
    }
}

impl Engine {
    pub fn new(network: &Network) -> Engine {
        let mut layers: Vec<Option<Ready>> = network.layers.iter().map(|_| None).collect();
        parallel(&mut layers, 1, |i, out| {
            out[0] = Some(match &network.layers[i] {
                Layer::Convolve { conv, from, to, finish } => Ready::Convolve { conv: Winograd::new(conv), from: *from, to: *to, finish: *finish },
                Layer::Large { conv, on } => Ready::Large { spectrum: spectrum(conv), bias: conv.bias.clone(), on: *on },
                Layer::Mix { conv, from, to, add } => Ready::Mix {
                    weights: panels(conv.from, conv.to, |o, i| conv.weight[o * conv.from + i]),
                    bias: conv.bias.clone(),
                    from: *from,
                    to: *to,
                    add: *add,
                },
                Layer::Normalize { weight, bias, from, onto } => Ready::Normalize { weight: weight.clone(), bias: bias.clone(), from: *from, onto: *onto },
            });
        });
        // The source's few channels are filled up to `WIDE` with nothing.
        let channels = network.channels.iter().map(|c| c.next_multiple_of(WIDE)).collect();
        Engine { channels, mean: network.mean, shifted: network.shifted, layers: layers.into_iter().flatten().collect(), base: network.base }
    }

    /// `picture` (`n` × `n`, 0xRRGGBB, `n` a multiple of `STEP`) `SCALE` times as large each way. None if `stop`, asked before
    /// each layer, says so.
    pub fn run(&self, picture: &[u32], n: usize, stop: impl Fn() -> bool) -> Option<Vec<u32>> {
        let mut between: Vec<Vec<f32>> = self.channels.iter().map(|c| vec![0.0f32; n * n * c]).collect();
        self.picture_in(picture, n, &mut between[0]);
        // Takes the place of a picture whose old values are still needed while the new ones are made.
        let mut spare = Vec::new();
        for layer in &self.layers {
            if stop() {
                return None;
            }
            match layer {
                Ready::Convolve { conv, from, to, finish } => {
                    let in_place = matches!(finish, Finish::Attention(with) | Finish::Add(with) | Finish::Gate(with) if with == to);
                    let mut out = std::mem::take(if in_place { &mut spare } else { &mut between[*to] });
                    out.resize(n * n * conv.to, 0.0);
                    convolve_and_finish(conv, &between, *from, n, &mut out, *finish);
                    let before = std::mem::replace(&mut between[*to], out);
                    if in_place {
                        spare = before;
                    }
                }
                Ready::Large { spectrum, bias, on } => {
                    let mut large = vec![0.0f32; n * n * LARGE];
                    convolve_large(spectrum, bias, &between[*on], n, &mut large);
                    parallel(&mut between[*on], n * FEATURES, |row, out| {
                        let from = large[row * n * LARGE..].as_chunks::<LARGE>().0;
                        out.as_chunks_mut::<FEATURES>().0.iter_mut().zip(from).for_each(|(o, f)| o[..LARGE].copy_from_slice(f));
                    });
                }
                Ready::Mix { weights, bias, from, to, add } => {
                    let mut out = std::mem::take(&mut between[*to]);
                    mix(weights, bias, &between[*from], n, &mut out, *add);
                    between[*to] = out;
                }
                Ready::Normalize { weight, bias, from, onto } => {
                    let mut out = std::mem::take(&mut between[*onto]);
                    normalize_onto(weight, bias, &between[*from], n, &mut out);
                    between[*onto] = out;
                }
            }
        }
        let last = between.last().map_or(&[][..], |l| l);
        let mut fine = vec![0u32; n * n * SCALE * SCALE];
        parallel(&mut fine, n * SCALE, |row, out| {
            for (i, o) in out.iter_mut().enumerate() {
                let (at, within) = (row / SCALE * n + i / SCALE, row % SCALE * SCALE + i % SCALE);
                let base = match self.base {
                    Base::Nothing => [0.0; 3],
                    Base::Nearest => rgb(picture[at]),
                    Base::Bicubic => bicubic(picture, n, [i, row]),
                };
                let value = |c: usize| ((last[at * OUTPUTS + c * SCALE * SCALE + within] + base[c]).clamp(0.0, 1.0) * 255.0).round() as u32;
                *o = value(0) << 16 | value(1) << 8 | value(2);
            }
        });
        Some(fine)
    }

    /// The source as the first layer takes it.
    fn picture_in(&self, picture: &[u32], n: usize, input: &mut [f32]) {
        let colour = |at: usize| {
            let c = rgb(picture[at]);
            std::array::from_fn::<f32, 3, _>(|i| c[i] - self.mean[i])
        };
        for (at, out) in input.chunks_exact_mut(self.channels[0]).enumerate() {
            if !self.shifted {
                out[..3].copy_from_slice(&colour(at));
                continue;
            }
            for ([x, y], out) in SHIFTS.iter().zip(out.as_chunks_mut::<3>().0) {
                let (x, y) = ((at % n).wrapping_add_signed(*x as isize), (at / n).wrapping_add_signed(*y as isize));
                if x < n && y < n {
                    *out = colour(y * n + x);
                }
            }
        }
    }
}

fn rgb(v: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| (v >> s & 0xff) as f32 / 255.0)
}

/// The colour of a fine pixel in `picture` enlarged by `CUBIC`; the sides' pixels go on outside.
fn bicubic(picture: &[u32], n: usize, fine: [usize; 2]) -> [f32; 3] {
    let [x, y] = fine.map(|v| {
        let first = (v / SCALE + 2) as isize - if v % SCALE < 2 { 4 } else { 3 };
        std::array::from_fn::<_, 4, _>(|i| ((first + i as isize).clamp(0, n as isize - 1) as usize, CUBIC[v % SCALE][i]))
    });
    let mut sum = [0.0; 3];
    for (y, down) in y {
        for (x, across) in x {
            let c = rgb(picture[y * n + x]);
            sum.iter_mut().zip(c).for_each(|(s, c)| *s += c * down * across);
        }
    }
    sum
}

/// A 3×3 convolution of picture `from` into `out`, each strip finished on the core that made it.
fn convolve_and_finish(conv: &Winograd, between: &[Vec<f32>], from: usize, n: usize, out: &mut [f32], finish: Finish) {
    let input = &between[from];
    let sigmoid = |v: [f32; WIDE]| exp(v.map(|v| -v)).map(|e| 1.0 / (1.0 + e));
    match finish {
        Finish::Nothing => convolve(conv, input, n, out, |_, _| {}),
        Finish::Mish => convolve(conv, input, n, out, |_, out| each(out, mish)),
        Finish::Relu => convolve(conv, input, n, out, |_, out| each(out, |v| v.map(|v| v.max(0.0)))),
        Finish::Silu => convolve(conv, input, n, out, |_, out| each(out, |v| {
            let s = sigmoid(v);
            std::array::from_fn(|i| v[i] * s[i])
        })),
        Finish::Attention(with) => convolve(conv, input, n, out, |at, out| each_with(out, &between[with][at..], |v, w| {
            let e = exp(v.map(|v| -v));
            std::array::from_fn(|i| w[i] / (1.0 + e[i]))
        })),
        Finish::Add(with) => convolve(conv, input, n, out, |at, out| each_with(out, &between[with][at..], |v, w| std::array::from_fn(|i| w[i] + v[i]))),
        Finish::Gate(with) => convolve(conv, input, n, out, |at, out| each_with(out, &between[with][at..], |v, w| {
            let s = sigmoid(v);
            std::array::from_fn(|i| (w[i] + v[i]) * (s[i] - 0.5))
        })),
    }
}

/// Runs `f` on each `chunk` of `data`, with its number, on the cores the game leaves free.
fn parallel<T: Send>(data: &mut [T], chunk: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    parallel_with(data, chunk, || (), |(), i, part| f(i, part));
}

/// `parallel`, with what `room` makes for each core to work in.
fn parallel_with<T: Send, R>(data: &mut [T], chunk: usize, room: impl Fn() -> R + Sync, f: impl Fn(&mut R, usize, &mut [T]) + Sync) {
    let work = Mutex::new(data.chunks_mut(chunk).enumerate());
    let next = || work.lock().unwrap_or_else(|e| e.into_inner()).next();
    std::thread::scope(|s| {
        for thread in 0..headroom::wait_for_cores() {
            let (room, f, next) = (&room, &f, &next);
            s.spawn(move || {
                crate::render::text_edges::utility_priority();
                let mut room = room();
                while thread == 0 || thread < headroom::cores() {
                    let Some((i, part)) = next() else { break };
                    f(&mut room, i, part);
                }
            });
        }
    });
}

/// a × b + c: one instruction where every processor of the kind has it, else two.
#[inline(always)]
fn add_product(a: f32, b: f32, c: f32) -> f32 {
    if cfg!(any(target_arch = "aarch64", target_feature = "fma")) { a.mul_add(b, c) } else { a * b + c }
}

/// e to the power of each value, to about 7 digits.
#[inline(always)]
fn exp(x: [f32; WIDE]) -> [f32; WIDE] {
    std::array::from_fn(|i| {
        let x = x[i].clamp(-87.0, 88.0);
        let n = (x * std::f32::consts::LOG2_E + 0.5).floor();
        let r = add_product(n, 2.121_944_4e-4, add_product(n, -0.693_359_4, x));
        let p = [1.0 / 120.0, 1.0 / 24.0, 1.0 / 6.0, 0.5, 1.0, 1.0].iter().fold(1.0 / 720.0, |p, c| add_product(p, r, *c));
        p * f32::from_bits(((n as i32 + 127) as u32) << 23)
    })
}

/// x · tanh(ln(1 + eˣ)).
#[inline(always)]
fn mish(x: [f32; WIDE]) -> [f32; WIDE] {
    let e = exp(x.map(|v| v.min(20.0)));
    std::array::from_fn(|i| {
        let t = e[i] * (e[i] + 2.0);
        x[i] * (t / (t + 2.0))
    })
}

fn each(values: &mut [f32], f: impl Fn([f32; WIDE]) -> [f32; WIDE]) {
    values.as_chunks_mut::<WIDE>().0.iter_mut().for_each(|v| *v = f(*v));
}

/// `each`, with what another picture holds there.
fn each_with(values: &mut [f32], other: &[f32], f: impl Fn([f32; WIDE], [f32; WIDE]) -> [f32; WIDE]) {
    values.as_chunks_mut::<WIDE>().0.iter_mut().zip(other.as_chunks::<WIDE>().0).for_each(|(v, w)| *v = f(*v, *w));
}

/// `ROWS` rows of input channels, a channel's six values together, times a panel: `ROWS` rows of `WIDE` outputs,
/// `to` apart.
#[inline(always)]
fn product_rows(packed: &[[f32; ROWS]], panel: &[[f32; WIDE]], out: &mut [f32], to: usize) {
    let mut sums = [[Lanes::all(0.0); WIDE / LANES4]; ROWS];
    for (w, v) in panel.iter().zip(packed) {
        let (w, _) = w.as_chunks::<LANES4>();
        let w = [Lanes::of(&w[0]), Lanes::of(&w[1]), Lanes::of(&w[2]), Lanes::of(&w[3])];
        for r in 0..ROWS {
            let v = Lanes::all(v[r]);
            for l in 0..WIDE / LANES4 {
                sums[r][l] = sums[r][l].plus_product(v, w[l]);
            }
        }
    }
    for (sums, out) in sums.iter().zip(out.chunks_mut(to)) {
        let (out, _) = out[..WIDE].as_chunks_mut::<LANES4>();
        for l in 0..WIDE / LANES4 {
            sums[l].put(&mut out[l]);
        }
    }
}

/// `rows` rows of `from` input channels times the matrix: as many rows of `to` outputs.
fn product(input: &[f32], matrix: &Panels, (from, to): (usize, usize), rows: usize, out: &mut [f32]) {
    let mut packed = [[0.0f32; ROWS]; 2 * FEATURES];
    let packed = &mut packed[..from];
    for (input, out) in input[..rows * from].chunks(ROWS * from).zip(out[..rows * to].chunks_mut(ROWS * to)) {
        for (r, row) in input.chunks_exact(from).enumerate() {
            packed.iter_mut().zip(row).for_each(|(p, v)| p[r] = *v);
        }
        for (p, panel) in matrix.chunks_exact(from).enumerate() {
            product_rows(packed, panel, &mut out[p * WIDE..], to);
        }
    }
}

/// A 3×3 convolution of `input` (`n` × `n`), nothing outside it, into `out`. `finish` then gets each
/// strip of the result and where it starts, on the core that made it.
fn convolve(conv: &Winograd, input: &[f32], n: usize, out: &mut [f32], finish: impl Fn(usize, &mut [f32]) + Sync) {
    let (from, to) = (conv.from, conv.to);
    let across = n / STEP;
    let strip = STEP * n * to;
    let nothing = vec![0.0f32; from];
    let room = || (vec![0.0f32; POINTS * POINTS * SQUARES * from], vec![0.0f32; POINTS * POINTS * SQUARES * to]);
    parallel_with(out, strip, room, |(squares, products), row, out| {
        for start in (0..across).step_by(SQUARES) {
            let count = SQUARES.min(across - start);
            for s in 0..count {
                let mut at = [&nothing[..]; POINTS * POINTS];
                for (p, at) in at.iter_mut().enumerate() {
                    let (y, x) = (row * STEP + p / POINTS, (start + s) * STEP + p % POINTS);
                    if y > 0 && x > 0 && y <= n && x <= n {
                        *at = &input[((y - 1) * n + x - 1) * from..][..from];
                    }
                }
                for c in (0..from).step_by(LANES4) {
                    let mut t = [Lanes::all(0.0); POINTS * POINTS];
                    for p in 0..POINTS * POINTS {
                        t[p] = lanes(at[p], c);
                    }
                    for x in 0..POINTS {
                        into_points(&mut t, x, POINTS);
                    }
                    for y in 0..POINTS {
                        into_points(&mut t, y * POINTS, 1);
                    }
                    for p in 0..POINTS * POINTS {
                        put(t[p], squares, (p * SQUARES + s) * from + c);
                    }
                }
            }
            for (p, matrix) in conv.points.iter().enumerate() {
                product(&squares[p * SQUARES * from..], matrix, (from, to), count, &mut products[p * SQUARES * to..]);
            }
            for s in 0..count {
                for c in (0..to).step_by(LANES4) {
                    let bias = lanes(&conv.bias, c);
                    let mut t = [Lanes::all(0.0); POINTS * POINTS];
                    for p in 0..POINTS * POINTS {
                        t[p] = lanes(products, (p * SQUARES + s) * to + c);
                    }
                    for x in 0..POINTS {
                        from_points(&mut t, x, POINTS);
                    }
                    for y in 0..STEP {
                        from_points(&mut t, y * POINTS, 1);
                        for x in 0..STEP {
                            put(t[y * POINTS + x].plus(bias), out, (y * n + (start + s) * STEP + x) * to + c);
                        }
                    }
                }
            }
        }
        finish(row * strip, out);
    });
}

#[inline(always)]
fn lanes(values: &[f32], at: usize) -> Lanes {
    Lanes::of(values[at..at + LANES4].first_chunk().unwrap())
}

#[inline(always)]
fn put(lanes: Lanes, values: &mut [f32], at: usize) {
    lanes.put(values[at..at + LANES4].first_chunk_mut().unwrap());
}

/// Winograd's transform of a line of the picture (`winograd`'s points: 0, ±1, ±2 and infinity): `POINTS`
/// values of `t` from `at`, `apart` apart, in their place.
#[inline(always)]
fn into_points(t: &mut [Lanes; POINTS * POINTS], at: usize, apart: usize) {
    let [a, b, c, d, e, f] = [t[at], t[at + apart], t[at + 2 * apart], t[at + 3 * apart], t[at + 4 * apart], t[at + 5 * apart]];
    let (four, minus_four) = (Lanes::all(4.0), Lanes::all(-4.0));
    let (ec, db) = (e.minus(c), d.minus(b));
    let (even, odd) = (e.plus_product(c, minus_four), d.plus_product(b, minus_four));
    let odd2 = db.plus(db);
    t[at] = ec.plus_product(a.minus(c), four);
    t[at + apart] = even.plus(odd);
    t[at + 2 * apart] = even.minus(odd);
    t[at + 3 * apart] = ec.plus(odd2);
    t[at + 4 * apart] = ec.minus(odd2);
    t[at + 5 * apart] = f.minus(d).plus_product(db, minus_four);
}

/// And of the products back into a line of the result, its first `STEP` values.
#[inline(always)]
fn from_points(t: &mut [Lanes; POINTS * POINTS], at: usize, apart: usize) {
    let [a, b, c, d, e, f] = [t[at], t[at + apart], t[at + 2 * apart], t[at + 3 * apart], t[at + 4 * apart], t[at + 5 * apart]];
    let (even, odd) = (b.plus(c), b.minus(c));
    let (even2, odd2) = (d.plus(e), d.minus(e));
    t[at] = a.plus(even).plus(even2);
    t[at + apart] = odd.plus_product(odd2, Lanes::all(2.0));
    t[at + 2 * apart] = even.plus_product(even2, Lanes::all(4.0));
    t[at + 3 * apart] = odd.plus(f).plus_product(odd2, Lanes::all(8.0));
}

/// The large convolution of the first `LARGE` channels of `input` (`n` × `n` of `FEATURES`) into `out`, in
/// overlapping squares of the Fourier transform: each gives the part no wrapping around reaches.
fn convolve_large(spectrum: &Spectrum, bias: &[f32], input: &[f32], n: usize, out: &mut [f32]) {
    const MARGIN: usize = LARGE_SIDE / 2;
    const PART: usize = SIDE - 2 * MARGIN;
    const PAIRS: usize = LARGE / 2;
    let (straight, mirrored) = (spectrum.straight.as_chunks::<PAIRS>().0, spectrum.mirrored.as_chunks::<PAIRS>().0);
    let room = || [0, 1].map(|_| vec![Complex::ZERO; SIDE * SIDE]);
    parallel_with(out, PART * n * LARGE, room, |[square, result], row, out| {
        for left in (0..n).step_by(PART) {
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let (py, px) = (row * PART + y, left + x);
                    let inside = py >= MARGIN && px >= MARGIN && py < n + MARGIN && px < n + MARGIN;
                    square[y * SIDE + x] = if inside {
                        let pixel: &[f32; LARGE] = input[((py - MARGIN) * n + px - MARGIN) * FEATURES..].first_chunk().unwrap();
                        Complex { re: std::array::from_fn(|p| pixel[2 * p]), im: std::array::from_fn(|p| pixel[2 * p + 1]) }
                    } else {
                        Complex::ZERO
                    };
                }
            }
            transform_square::<false>(square);
            for f in 0..SIDE * SIDE {
                let opposite = (SIDE - f / SIDE) % SIDE * SIDE + (SIDE - f % SIDE) % SIDE;
                let (z, m) = (&square[f], &square[opposite]);
                let mut sum = Complex::ZERO;
                for p in 0..PAIRS {
                    let (s, w) = (&straight[f][p], &mirrored[f][p]);
                    let (zr, zi, mr, mi) = (z.re[p], z.im[p], m.re[p], -m.im[p]);
                    for q in 0..LANES {
                        sum.re[q] = add_product(w.im[q], -mi, add_product(w.re[q], mr, add_product(s.im[q], -zi, add_product(s.re[q], zr, sum.re[q]))));
                        sum.im[q] = add_product(w.im[q], mr, add_product(w.re[q], mi, add_product(s.im[q], zr, add_product(s.re[q], zi, sum.im[q]))));
                    }
                }
                result[f] = sum;
            }
            transform_square::<true>(result);
            for y in 0..out.len() / (n * LARGE) {
                for x in 0..PART.min(n - left) {
                    let v = &result[y * SIDE + x];
                    let o: &mut [f32; LARGE] = out[(y * n + left + x) * LARGE..].first_chunk_mut().unwrap();
                    let part = 1.0 / (SIDE * SIDE) as f32;
                    *o = std::array::from_fn(|c| if c % 2 == 0 { v.re[c / 2] } else { v.im[c / 2] } * part + bias[c]);
                }
            }
        }
    });
}

/// The 1×1 convolution, in the place of what `out` holds or added to it.
fn mix(weights: &Panels, bias: &[f32], input: &[f32], n: usize, out: &mut [f32], add: bool) {
    let (from, to) = (input.len() / (n * n), bias.len());
    parallel_with(out, n * to, || vec![0.0f32; n * to], |made, row, out| {
        product(&input[row * n * from..], weights, (from, to), n, made);
        for (out, made) in out.chunks_exact_mut(to).zip(made.chunks_exact(to)) {
            out.iter_mut().zip(made).zip(bias).for_each(|((o, m), b)| *o = m + b + if add { *o } else { 0.0 });
        }
    });
}

/// Adds `input`, each group of channels brought to mean 0 and variance 1 over the whole picture, then
/// scaled and moved per channel, to `out`.
fn normalize_onto(weight: &[f32], bias: &[f32], input: &[f32], n: usize, out: &mut [f32]) {
    const CHANNELS: usize = FEATURES / GROUPS;
    let mut rows = vec![[[0.0f32; FEATURES]; 2]; n];
    parallel(&mut rows, 1, |row, sums| {
        for pixel in input[row * n * FEATURES..][..n * FEATURES].as_chunks::<FEATURES>().0 {
            for c in 0..FEATURES {
                sums[0][0][c] += pixel[c];
                sums[0][1][c] = add_product(pixel[c], pixel[c], sums[0][1][c]);
            }
        }
    });
    let count = (n * n * CHANNELS) as f64;
    let mean = |which: usize, g: usize| rows.iter().flat_map(|r| &r[which][g * CHANNELS..][..CHANNELS]).map(|v| *v as f64).sum::<f64>() / count;
    let mut scale = [0.0f32; FEATURES];
    let mut offset = [0.0f32; FEATURES];
    for c in 0..FEATURES {
        let (m, squares) = (mean(0, c / CHANNELS), mean(1, c / CHANNELS));
        let part = weight[c] as f64 / (squares - m * m + 1e-5).sqrt();
        (scale[c], offset[c]) = (part as f32, (bias[c] as f64 - m * part) as f32);
    }
    parallel(out, n * FEATURES, |row, out| {
        let from = input[row * n * FEATURES..].as_chunks::<FEATURES>().0;
        for (o, i) in out.as_chunks_mut::<FEATURES>().0.iter_mut().zip(from) {
            for c in 0..FEATURES {
                o[c] += add_product(i[c], scale[c], offset[c]);
            }
        }
    });
}
