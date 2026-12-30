//! A network's weights: read from the author's safetensors file, and brought into the forms the
//! engines multiply by (Winograd's for the 3×3 convolutions, the Fourier transform's for the 17×17).

use super::fourier::{Complex, LANES, SIDE, transform_square};

/// The channels Nomos's features have, and those its large convolution takes of them.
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

/// A convolution: `weight` by output, then input channel, then the kernel's rows.
#[derive(Clone)]
pub struct Conv {
    pub from: usize,
    pub to: usize,
    pub weight: Vec<f32>,
    pub bias: Vec<f32>,
}

/// A safetensors file: the header's length, the header (JSON: each name's type, shape and place), the numbers.
pub struct File<'a> {
    header: &'a str,
    data: &'a [u8],
}

impl File<'_> {
    pub fn open(bytes: &[u8]) -> Option<File<'_>> {
        let length = usize::try_from(u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?)).ok()?;
        let end = length.checked_add(8)?;
        Some(File { header: std::str::from_utf8(bytes.get(8..end)?).ok()?, data: bytes.get(end..)? })
    }

    fn entry(&self, name: &str) -> Option<&str> {
        Some(self.header.split_once(&format!("\"{name}\":{{"))?.1.split_once('}')?.0)
    }

    /// The numbers called `name`, in single or half precision. None if they aren't there in this shape.
    pub fn values(&self, name: &str, shape: &[usize]) -> Option<Vec<f32>> {
        let entry = self.entry(name)?;
        let numbers = |key: &str| -> Option<Vec<usize>> {
            entry.split_once(&format!("\"{key}\":["))?.1.split_once(']')?.0.split(',').map(|v| v.trim().parse().ok()).collect()
        };
        let &[from, to] = numbers("data_offsets")?.as_slice() else { return None };
        let bytes = self.data.get(from..to)?;
        let values: Vec<f32> = if entry.contains("\"dtype\":\"F32\"") {
            bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
        } else if entry.contains("\"dtype\":\"F16\"") {
            bytes.as_chunks::<2>().0.iter().map(|b| from_half(u16::from_le_bytes(*b))).collect()
        } else {
            return None;
        };
        (numbers("shape")? == shape && values.len() == shape.iter().product::<usize>()).then_some(values)
    }

    /// A convolution; without a bias in the file it is nothing.
    pub fn conv(&self, name: &str, from: usize, to: usize, side: usize) -> Option<Conv> {
        let bias = format!("{name}.bias");
        let bias = if self.entry(&bias).is_some() { self.values(&bias, &[to])? } else { vec![0.0; to] };
        Some(Conv { from, to, weight: self.values(&format!("{name}.weight"), &[to, from, side, side])?, bias })
    }
}

/// A half-precision number.
fn from_half(v: u16) -> f32 {
    let size = (v & 0x7fff) as u32;
    // The exponent's zero moved from 15 to 127; below the smallest normal number, steps of 2⁻²⁴.
    let size = if size < 0x400 { size as f32 / 16_777_216.0 } else { f32::from_bits((size << 13) + (112 << 23)) };
    if v & 0x8000 != 0 { -size } else { size }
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
