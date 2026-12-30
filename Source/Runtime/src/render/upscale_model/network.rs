//! The networks the models are, as lists of layers both engines run (gpu.rs, cpu.rs). Each makes a picture
//! `SCALE` times as large each way. All are by Philip Hofmann, from the safetensors files he published, which hold only
//! names and numbers; Source/Build.sh downloads them.
//!
//! - **Nomos** (4xNomosWebPhoto_RealPLKSR, CC-BY-4.0): the most detail, by far the most work. The only one with
//!   large convolutions and a normalization over the whole tile.
//! - **NERVE** (4x_NERVE_OTF_gan, Apache-2.0): near it for about a quarter of the time.
//! - **SPAN** (4xNomosUni_span_multijpg, CC-BY-4.0): clean and softer, for about a tenth. Where black and white alternate from
//!   pixel to pixel it gives nonsense, in any precision; the game has no such pictures.

use super::weights::{Conv, FEATURES, File, LARGE, LARGE_SIDE, OUTPUTS};

/// A model to choose with `--upscale-model`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Model {
    Nomos,
    Nerve,
    Span,
}

impl Model {
    pub const ALL: [Model; 3] = [Model::Nomos, Model::Nerve, Model::Span];

    /// Its name on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Model::Nomos => "nomos",
            Model::Nerve => "nerve",
            Model::Span => "span",
        }
    }

    pub fn by_name(name: &str) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.name() == name)
    }

    /// Its file's name (Source/Build.sh, `UPSCALE_MODELS`).
    pub fn file(self) -> &'static str {
        match self {
            Model::Nomos => "4xNomosWebPhoto_RealPLKSR.safetensors",
            Model::Nerve => "4x_NERVE_OTF_gan.safetensors",
            Model::Span => "4xNomosUni_span_multijpg.safetensors",
        }
    }

    /// Its network, from its file's bytes. None if they are not this model's.
    pub fn read(self, bytes: &[u8]) -> Option<Network> {
        let file = File::open(bytes)?;
        match self {
            Model::Nomos => nomos(&file),
            Model::Nerve => nerve(&file),
            Model::Span => span(&file),
        }
    }
}

/// What a 3×3 convolution's result `v` becomes at once. With the picture of the number given, `w` there:
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    Nothing,
    /// v · tanh(ln(1 + eᵛ))
    Mish,
    /// v, or 0 below it
    Relu,
    /// v · sigmoid(v)
    Silu,
    /// w · sigmoid(v)
    Attention(usize),
    /// w + v
    Add(usize),
    /// (w + v) · (sigmoid(v) − ½)
    Gate(usize),
}

/// A layer: `from`, `to`, `on` and `onto` are numbers of the pictures between the layers.
pub enum Layer {
    /// A 3×3 convolution.
    Convolve { conv: Conv, from: usize, to: usize, finish: Finish },
    /// The 17×17 convolution of a picture's first `LARGE` channels, in their place.
    Large { conv: Conv, on: usize },
    /// A 1×1 convolution, in the place of what `to` holds or added to it.
    Mix { conv: Conv, from: usize, to: usize, add: bool },
    /// Each group of channels brought to mean 0 and variance 1 over the whole picture, scaled and moved per
    /// channel, and added to `onto`.
    Normalize { weight: Vec<f32>, bias: Vec<f32>, from: usize, onto: usize },
}

/// What the network's result is added to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Nothing,
    /// The pixel's colour.
    Nearest,
    /// The picture enlarged by `CUBIC`.
    Bicubic,
}

pub struct Network {
    /// The channels of the pictures between the layers. The first holds the source, the last the result.
    pub channels: Vec<usize>,
    /// Taken from the source's colours.
    pub mean: [f32; 3],
    /// The source four times, moved by `SHIFTS`.
    pub shifted: bool,
    pub layers: Vec<Layer>,
    pub base: Base,
}

/// A 5×5 convolution of a picture is a 3×3 one of the picture moved by one pixel toward each corner (x, y).
pub const SHIFTS: [[i32; 2]; 4] = [[-1, -1], [1, -1], [-1, 1], [1, 1]];

/// The weights of four neighbouring pixels for each of the fine pixels within one: cubic, as PyTorch's (a = −¾). The
/// first two begin two pixels before it, the others one.
pub const CUBIC: [[f32; 4]; 4] = [
    [-0.065_917_97, 0.426_269_53, 0.749_511_7, -0.109_863_28],
    [-0.010_253_906, 0.114_746_09, 0.967_285_16, -0.071_777_344],
    [-0.071_777_344, 0.967_285_16, 0.114_746_09, -0.010_253_906],
    [-0.109_863_28, 0.749_511_7, 0.426_269_53, -0.065_917_97],
];

fn nomos(file: &File) -> Option<Network> {
    const BLOCKS: usize = 28;
    let [source, x, wide, y, z, result] = [0, 1, 2, 3, 4, 5];
    let mut layers = vec![Layer::Convolve { conv: file.conv("feats.0", 3, FEATURES, 3)?, from: source, to: x, finish: Finish::Nothing }];
    for i in 1..=BLOCKS {
        let conv = |name: &str, from: usize, to: usize, side: usize| file.conv(&format!("feats.{i}.{name}"), from, to, side);
        layers.extend([
            Layer::Convolve { conv: conv("channel_mixer.0", FEATURES, 2 * FEATURES, 3)?, from: x, to: wide, finish: Finish::Mish },
            Layer::Convolve { conv: conv("channel_mixer.2", 2 * FEATURES, FEATURES, 3)?, from: wide, to: y, finish: Finish::Nothing },
            Layer::Large { conv: conv("lk.conv", LARGE, LARGE, LARGE_SIDE)?, on: y },
            Layer::Convolve { conv: conv("attn.f.0", FEATURES, FEATURES, 3)?, from: y, to: z, finish: Finish::Attention(y) },
            Layer::Mix { conv: conv("refine", FEATURES, FEATURES, 1)?, from: z, to: y, add: false },
            Layer::Normalize {
                weight: file.values(&format!("feats.{i}.norm.weight"), &[FEATURES])?,
                bias: file.values(&format!("feats.{i}.norm.bias"), &[FEATURES])?,
                from: y,
                onto: x,
            },
        ]);
    }
    layers.push(Layer::Convolve { conv: file.conv("feats.30", FEATURES, OUTPUTS, 3)?, from: x, to: result, finish: Finish::Nothing });
    Some(Network { channels: vec![4, FEATURES, 2 * FEATURES, FEATURES, FEATURES, OUTPUTS], mean: [0.0; 3], shifted: false, layers, base: Base::Nearest })
}

fn nerve(file: &File) -> Option<Network> {
    const BLOCKS: usize = 24;
    const CHANNELS: usize = 64;
    let [source, x, y, result] = [0, 1, 2, 3];
    let last = file.conv("upsampler.0", CHANNELS, OUTPUTS, 3)?;
    // The last convolution is of the first one's result and the blocks' together: one after the other.
    let mut layers = vec![
        Layer::Convolve { conv: by_shifts(&file.conv("stem", 3, CHANNELS, 5)?), from: source, to: x, finish: Finish::Nothing },
        Layer::Convolve { conv: last.clone(), from: x, to: result, finish: Finish::Nothing },
    ];
    for i in 0..BLOCKS {
        let conv = |name: &str| file.conv(&format!("blocks.{i}.{name}"), CHANNELS, CHANNELS, 3);
        layers.extend([
            Layer::Convolve { conv: conv("conv1")?, from: x, to: y, finish: Finish::Relu },
            Layer::Convolve { conv: conv("conv2")?, from: y, to: x, finish: Finish::Add(x) },
        ]);
    }
    layers.push(Layer::Convolve { conv: Conv { bias: vec![0.0; OUTPUTS], ..last }, from: x, to: result, finish: Finish::Add(result) });
    Some(Network { channels: vec![3 * SHIFTS.len(), CHANNELS, CHANNELS, OUTPUTS], mean: [0.0; 3], shifted: true, layers, base: Base::Bicubic })
}

/// The 5×5 convolution as a 3×3 one of the source moved by `SHIFTS`: each of the kernel's places by the one that
/// reaches it, the middle ones by the first that does.
fn by_shifts(conv: &Conv) -> Conv {
    let from = conv.from * SHIFTS.len();
    let mut weight = vec![0.0; conv.to * from * 9];
    for (i, w) in conv.weight.iter().enumerate() {
        let (channel, at) = (i / 25, i % 25);
        // Along a side: which way moved, and the place in the 3×3 kernel.
        let half = |v: usize| if v < 3 { (0, v) } else { (1, v - 2) };
        let ((right, x), (down, y)) = (half(at % 5), half(at / 5));
        let shift = down * 2 + right;
        weight[((channel / conv.from * SHIFTS.len() + shift) * conv.from + channel % conv.from) * 9 + y * 3 + x] = *w;
    }
    Conv { from, to: conv.to, weight, bias: conv.bias.clone() }
}

fn span(file: &File) -> Option<Network> {
    const BLOCKS: usize = 6;
    const CHANNELS: usize = 48;
    let [source, x, y, z, gathered, result] = [0, 1, 2, 3, 4, 5];
    let mut first = joined(file, "conv_1", 3, CHANNELS)?;
    // It takes the colours from 0 to 255.
    first.weight.iter_mut().for_each(|w| *w *= 255.0);
    // The 1×1 convolution near the end is of four pictures side by side: the first one's, the last one's, the first block's and
    // the last block's beginning. Each is added as soon as it is there.
    let gather = file.conv("conv_cat", 4 * CHANNELS, CHANNELS, 1)?;
    let part = |i: usize, from: usize| Layer::Mix {
        conv: Conv {
            from: CHANNELS,
            to: CHANNELS,
            weight: gather.weight.chunks_exact(4 * CHANNELS).flat_map(|w| &w[i * CHANNELS..][..CHANNELS]).copied().collect(),
            bias: if i == 0 { gather.bias.clone() } else { vec![0.0; CHANNELS] },
        },
        from,
        to: gathered,
        add: i != 0,
    };
    let mut layers = vec![Layer::Convolve { conv: first, from: source, to: x, finish: Finish::Nothing }, part(0, x)];
    for i in 1..=BLOCKS {
        let conv = |name: &str| joined(file, &format!("block_{i}.{name}"), CHANNELS, CHANNELS);
        layers.push(Layer::Convolve { conv: conv("c1_r")?, from: x, to: y, finish: Finish::Silu });
        if i == BLOCKS {
            layers.push(part(3, y));
        }
        layers.push(Layer::Convolve { conv: conv("c2_r")?, from: y, to: z, finish: Finish::Silu });
        layers.push(Layer::Convolve { conv: conv("c3_r")?, from: z, to: x, finish: Finish::Gate(x) });
        if i == 1 {
            layers.push(part(2, x));
        }
    }
    layers.extend([
        Layer::Convolve { conv: joined(file, "conv_2", CHANNELS, CHANNELS)?, from: x, to: y, finish: Finish::Nothing },
        part(1, y),
        Layer::Convolve { conv: file.conv("upsampler.0", CHANNELS, OUTPUTS, 3)?, from: gathered, to: result, finish: Finish::Nothing },
    ]);
    Some(Network { channels: vec![4, CHANNELS, CHANNELS, CHANNELS, CHANNELS, OUTPUTS], mean: [0.4488, 0.4371, 0.4040], shifted: false, layers, base: Base::Nothing })
}

/// SPAN is trained with three convolutions in a row (1×1, 3×3, 1×1) and one past them (1×1) where it is run with
/// the 3×3 one that is the same. The file has that one too (`eval_conv`), but from before the training ended.
fn joined(file: &File, name: &str, from: usize, to: usize) -> Option<Conv> {
    let wide = 2 * to;
    let part = |part: &str, from: usize, to: usize, side: usize| file.conv(&format!("{name}.{part}"), from, to, side);
    let (first, middle) = (part("conv.0", from, 2 * from, 1)?, part("conv.1", 2 * from, wide, 3)?);
    let (last, past) = (part("conv.2", wide, to, 1)?, part("sk", from, to, 1)?);
    // The first two as one.
    let mut two = Conv { from, to: wide, weight: vec![0.0; wide * from * 9], bias: middle.bias.clone() };
    for (i, w) in middle.weight.iter().enumerate() {
        let (o, m, at) = (i / 9 / middle.from, i / 9 % middle.from, i % 9);
        two.bias[o] += w * first.bias[m];
        for c in 0..from {
            two.weight[(o * from + c) * 9 + at] += w * first.weight[m * from + c];
        }
    }
    let mut all = Conv { from, to, weight: vec![0.0; to * from * 9], bias: last.bias.iter().zip(&past.bias).map(|(a, b)| a + b).collect() };
    for (i, w) in last.weight.iter().enumerate() {
        let (o, m) = (i / wide, i % wide);
        all.bias[o] += w * two.bias[m];
        all.weight[o * from * 9..][..from * 9].iter_mut().zip(&two.weight[m * from * 9..]).for_each(|(a, t)| *a += w * t);
    }
    past.weight.iter().enumerate().for_each(|(i, w)| all.weight[i * 9 + 4] += w);
    Some(all)
}
