//! The model's weights: read from the author's safetensors file, and brought into the forms the
//! engines multiply by (Winograd's for the 3×3 convolutions, the Fourier transform's for the 17×17).

use super::fourier::{Complex, LANES, SIDE, transform_square};

/// The channels the features have, and those the large convolution takes of them.
pub const FEATURES: usize = 64;
pub const LARGE: usize = 16;
/// The large convolution's side.
pub const LARGE_SIDE: usize = 17;
/// The groups the normalization works on, of `FEATURES / GROUPS` channels each.
pub const GROUPS: usize = 4;
/// Source pixels a side of a pixel becomes.
pub const SCALE: usize = 4;
/// The last convolution's channels: every fine pixel's red, then green, then blue.
pub const OUTPUTS: usize = 3 * SCALE * SCALE;
const BLOCKS: usize = 28;

/// A convolution: `weight` by output, then input channel, then the kernel's rows.
pub struct Conv {
    pub from: usize,
    pub to: usize,
    pub weight: Vec<f32>,
    pub bias: Vec<f32>,
}

/// One of the network's blocks: its layers in their order.
pub struct Block {
    pub widen: Conv,
    pub narrow: Conv,
    pub large: Conv,
    pub attention: Conv,
    pub refine: Conv,
    pub norm_weight: Vec<f32>,
    pub norm_bias: Vec<f32>,
}

pub struct Weights {
    pub first: Conv,
    pub blocks: Vec<Block>,
    pub last: Conv,
}

impl Weights {
    /// From the file's bytes: the header's length, the header (JSON: each name's type, shape and place),
    /// the numbers. None if it is not this model's.
    pub fn read(file: &[u8]) -> Option<Weights> {
        let length = usize::try_from(u64::from_le_bytes(file.get(..8)?.try_into().ok()?)).ok()?;
        let header = std::str::from_utf8(file.get(8..length.checked_add(8)?)?).ok()?;
        let data = &file[8 + length..];
        let values = |name: String, shape: &[usize]| -> Option<Vec<f32>> {
            let entry = header.split_once(&format!("\"{name}\":{{"))?.1.split_once('}')?.0;
            let numbers = |key: &str| -> Option<Vec<usize>> {
                entry.split_once(&format!("\"{key}\":["))?.1.split_once(']')?.0.split(',').map(|v| v.trim().parse().ok()).collect()
            };
            let place = numbers("data_offsets")?;
            if !entry.contains("\"dtype\":\"F32\"") || numbers("shape")? != shape || place.len() != 2 {
                return None;
            }
            let bytes = data.get(place[0]..place[1])?;
            (bytes.len() == shape.iter().product::<usize>() * 4).then(|| bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect())
        };
        let conv = |name: String, from: usize, to: usize, side: usize| {
            Some(Conv { from, to, weight: values(format!("{name}.weight"), &[to, from, side, side])?, bias: values(format!("{name}.bias"), &[to])? })
        };
        let block = |i: usize| {
            Some(Block {
                widen: conv(format!("feats.{i}.channel_mixer.0"), FEATURES, 2 * FEATURES, 3)?,
                narrow: conv(format!("feats.{i}.channel_mixer.2"), 2 * FEATURES, FEATURES, 3)?,
                large: conv(format!("feats.{i}.lk.conv"), LARGE, LARGE, LARGE_SIDE)?,
                attention: conv(format!("feats.{i}.attn.f.0"), FEATURES, FEATURES, 3)?,
                refine: conv(format!("feats.{i}.refine"), FEATURES, FEATURES, 1)?,
                norm_weight: values(format!("feats.{i}.norm.weight"), &[FEATURES])?,
                norm_bias: values(format!("feats.{i}.norm.bias"), &[FEATURES])?,
            })
        };
        Some(Weights {
            first: conv("feats.0".into(), 3, FEATURES, 3)?,
            blocks: (1..=BLOCKS).map(block).collect::<Option<_>>()?,
            last: conv("feats.30".into(), FEATURES, OUTPUTS, 3)?,
        })
    }
}

/// Winograd's convolution F(4×4, 3×3): a square of `POINTS`×`POINTS` pixels gives `STEP`×`STEP` of the
/// result with one multiplication a point where the plain way needs nine a pixel, 2.25 instead of 9.
/// The transforms (of the picture's squares and of the products) are in the engines.
pub const STEP: usize = 4;
pub const POINTS: usize = STEP + 2;

/// A 3×3 convolution's kernel for each point, from input channel to output channel.
pub fn winograd(conv: &Conv, to: usize, from: usize) -> [f32; POINTS * POINTS] {
    const G: [[f32; 3]; POINTS] = [
        [1.0 / 4.0, 0.0, 0.0],
        [-1.0 / 6.0, -1.0 / 6.0, -1.0 / 6.0],
        [-1.0 / 6.0, 1.0 / 6.0, -1.0 / 6.0],
        [1.0 / 24.0, 1.0 / 12.0, 1.0 / 6.0],
        [1.0 / 24.0, -1.0 / 12.0, 1.0 / 6.0],
        [0.0, 0.0, 1.0],
    ];
    let k = &conv.weight[(to * conv.from + from) * 9..][..9];
    std::array::from_fn(|p| {
        let (row, column) = (G[p / POINTS], G[p % POINTS]);
        (0..9).map(|i| row[i / 3] * column[i % 3] * k[i]).sum()
    })
}

/// The large convolution for the Fourier transform's `SIDE`² frequencies. Two channels go through one
/// complex transform, as its real and its imaginary part: `Z` for channels 2p and 2p + 1. The
/// result's pair q at frequency f is the sum over p of `straight` · Z(f) + `mirrored` · conj(Z(−f)).
/// Each is by frequency, then p, its lanes the q.
pub struct Spectrum {
    pub straight: Vec<Complex>,
    pub mirrored: Vec<Complex>,
}

pub fn spectrum(conv: &Conv) -> Spectrum {
    const PAIRS: usize = LARGE / 2;
    let mut straight = vec![Complex::ZERO; SIDE * SIDE * PAIRS];
    let mut mirrored = straight.clone();
    let mut kernels = [0, 1].map(|_| vec![Complex::ZERO; SIDE * SIDE]);
    for p in 0..PAIRS {
        for (half, square) in kernels.iter_mut().enumerate() {
            square.fill(Complex::ZERO);
            for i in 0..LARGE_SIDE * LARGE_SIDE {
                let at = |to: usize| conv.weight[(to * LARGE + 2 * p + half) * LARGE_SIDE * LARGE_SIDE + i];
                square[i / LARGE_SIDE * SIDE + i % LARGE_SIDE] =
                    Complex { re: std::array::from_fn(|q| at(2 * q)), im: std::array::from_fn(|q| at(2 * q + 1)) };
            }
            // The other way round than the picture's: the layer slides its kernel unmirrored.
            transform_square::<true>(square);
        }
        for f in 0..SIDE * SIDE {
            let (even, odd) = (&kernels[0][f], &kernels[1][f]);
            let (s, m) = (&mut straight[f * PAIRS + p], &mut mirrored[f * PAIRS + p]);
            for q in 0..LANES {
                (s.re[q], s.im[q]) = (0.5 * (even.re[q] + odd.im[q]), 0.5 * (even.im[q] - odd.re[q]));
                (m.re[q], m.im[q]) = (0.5 * (even.re[q] - odd.im[q]), 0.5 * (even.im[q] + odd.re[q]));
            }
        }
    }
    Spectrum { straight, mirrored }
}
