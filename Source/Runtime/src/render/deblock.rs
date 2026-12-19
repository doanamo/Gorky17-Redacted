//! deblock.rs: a JPEG picture's block edges and ringing smoothed within what its file allows
//! (the scenery stored as JPEG: background_plane.rs).
//!
//! **The original** shows the battle backgrounds and some rooms as decoded: 8×8 blocks whose
//! fine detail the compression rounded away, flat patches and a faint grid in dark and flat
//! areas, and colour in 16×16 blocks (4:2:0). 47 of the 59 backgrounds are so (about IJG quality
//! 90), 12 nearly lossless (JpegBackgrounds.py). MetalFX's sharpening makes the grid stand out.
//!
//! **Here** (projection onto the quantization constraint): the picture in YCbCr is smoothed
//! where it is smooth (a 5×5 filter that leaves out neighbours unlike the pixel, so edges stay),
//! then each 8×8 block's DCT coefficients are pulled back within half a quantizer step of the
//! decoded ones (the file's own steps, `JpegTables`): what the file says is kept, and only what
//! its rounding left open is filled in. Chroma works on the 8×8 blocks of its own samples (2×2
//! pixels each at 4:2:0), the correction spread over the pixels of each sample. Blocks the
//! picture's edge cuts are left as decoded.

use crate::render::full_colour::JpegTables;

/// The DCT's basis: `BASIS[u][x]` = C(u) / 2 · cos((2x + 1) u π / 16), C(0) = 1/√2, so a block's
/// coefficients are BASIS · f · BASISᵀ (JPEG's FDCT) and back BASISᵀ · F · BASIS.
fn basis() -> [[f32; 8]; 8] {
    std::array::from_fn(|u| {
        std::array::from_fn(|x| {
            let c = if u == 0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
            c / 2.0 * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos()
        })
    })
}

type Block = [[f32; 8]; 8];

fn transform(m: &Block, f: &Block, forward: bool) -> Block {
    // forward: m f mᵀ; back: mᵀ f m.
    let mut t = [[0.0; 8]; 8];
    for a in 0..8 {
        for b in 0..8 {
            t[a][b] = (0..8).map(|k| if forward { m[a][k] * f[k][b] } else { m[k][a] * f[k][b] }).sum();
        }
    }
    let mut out = [[0.0; 8]; 8];
    for a in 0..8 {
        for b in 0..8 {
            out[a][b] = (0..8).map(|k| if forward { t[a][k] * m[b][k] } else { t[a][k] * m[k][b] }).sum();
        }
    }
    out
}

/// `smooth` with each of its coefficients brought within half a step of `decoded`'s
/// (`steps` in natural order: row by row, vertical frequency first).
fn project(m: &Block, smooth: &Block, decoded: &Block, steps: &[u16; 64]) -> Block {
    let (s, d) = (transform(m, smooth, true), transform(m, decoded, true));
    let mut c = [[0.0; 8]; 8];
    for v in 0..8 {
        for u in 0..8 {
            let half = steps[v * 8 + u] as f32 / 2.0;
            c[v][u] = s[v][u].clamp(d[v][u] - half, d[v][u] + half);
        }
    }
    transform(m, &c, false)
}

/// 0xAARRGGBB to JPEG's YCbCr (full range, 0..255).
fn ycc(v: u32) -> [f32; 3] {
    let (r, g, b) = ((v >> 16 & 0xff) as f32, (v >> 8 & 0xff) as f32, (v & 0xff) as f32);
    [0.299 * r + 0.587 * g + 0.114 * b, -0.168_736 * r - 0.331_264 * g + 0.5 * b + 128.0, 0.5 * r - 0.418_688 * g - 0.081_312 * b + 128.0]
}

fn rgb([y, cb, cr]: [f32; 3]) -> u32 {
    let q = |v: f32| v.round().clamp(0.0, 255.0) as u32;
    let (cb, cr) = (cb - 128.0, cr - 128.0);
    0xff00_0000 | q(y + 1.402 * cr) << 16 | q(y - 0.344_136 * cb - 0.714_136 * cr) << 8 | q(y + 1.772 * cb)
}

/// How unlike a neighbour may be, per channel (Y, Cb, Cr, in 0..255), to count fully: the
/// filter's weight falls off as a Gaussian of the difference.
const RANGE: [f32; 3] = [5.0, 4.0, 4.0];
/// The filter's spatial spread (pixels).
const SPREAD: f32 = 1.5;

/// Rows `rows` of the picture smoothed where it is smooth: per channel, the 5×5 mean weighted
/// by distance and by how alike each neighbour is.
fn smooth(p: &[[f32; 3]], w: usize, h: usize, rows: std::ops::Range<usize>) -> Vec<[f32; 3]> {
    let spatial: [[f32; 5]; 5] = std::array::from_fn(|j| std::array::from_fn(|i| {
        let (dx, dy) = (i as f32 - 2.0, j as f32 - 2.0);
        (-(dx * dx + dy * dy) / (2.0 * SPREAD * SPREAD)).exp()
    }));
    let mut out = Vec::with_capacity(rows.len() * w);
    for y in rows {
        for x in 0..w {
            let c = p[y * w + x];
            let (mut sum, mut weight) = ([0.0f32; 3], [0.0f32; 3]);
            for j in 0..5 {
                let yy = (y + j).saturating_sub(2).min(h - 1);
                for i in 0..5 {
                    let xx = (x + i).saturating_sub(2).min(w - 1);
                    let n = p[yy * w + xx];
                    for k in 0..3 {
                        let d = (n[k] - c[k]) / RANGE[k];
                        let wt = spatial[j][i] * (-0.5 * d * d).exp();
                        sum[k] += wt * n[k];
                        weight[k] += wt;
                    }
                }
            }
            out.push(std::array::from_fn(|k| sum[k] / weight[k]));
        }
    }
    out
}

/// Bands of rows deblocked side by side (a band is whole chroma blocks high, so no block
/// spans two).
const THREADS: usize = 4;

/// Deblocks the picture `values` (`w` × `h`, 0xAARRGGBB, as the JPEG with `tables` decoded it)
/// in place, opaque.
pub fn deblock(values: &mut [u32], w: usize, h: usize, tables: &JpegTables) {
    if w == 0 || h == 0 || values.len() != w * h {
        return;
    }
    let decoded: Vec<[f32; 3]> = values.iter().map(|&v| ycc(v)).collect();
    let side = if tables.half_chroma { 16 } else { 8 };
    let band = h.div_ceil(side).div_ceil(THREADS) * side;
    std::thread::scope(|scope| {
        for (i, chunk) in values.chunks_mut(band * w).enumerate() {
            let decoded = &decoded;
            scope.spawn(move || {
                let rows = i * band..(i * band + chunk.len() / w);
                for (v, p) in chunk.iter_mut().zip(deblock_rows(decoded, w, h, rows, tables)) {
                    *v = rgb(p);
                }
            });
        }
    });
}

/// Rows `rows` (a whole number of chroma blocks from a block's top, or the picture's end) of the
/// picture `decoded` (YCbCr), deblocked.
fn deblock_rows(decoded: &[[f32; 3]], w: usize, h: usize, rows: std::ops::Range<usize>, tables: &JpegTables) -> Vec<[f32; 3]> {
    let m = basis();
    let top = rows.start;
    let smooth = smooth(decoded, w, h, rows.clone());
    let mut out = decoded[top * w..rows.end * w].to_vec();
    // Luma: each whole 8×8 block.
    for by in top / 8..rows.end / 8 {
        for bx in 0..w / 8 {
            let at = |y: usize, x: usize| (by * 8 + y - top) * w + bx * 8 + x;
            let s: Block = std::array::from_fn(|y| std::array::from_fn(|x| smooth[at(y, x)][0] - 128.0));
            let d: Block = std::array::from_fn(|y| std::array::from_fn(|x| out[at(y, x)][0] - 128.0));
            let r = project(&m, &s, &d, &tables.luma);
            for y in 0..8 {
                for x in 0..8 {
                    out[at(y, x)][0] = r[y][x] + 128.0;
                }
            }
        }
    }
    // Chroma: each whole block of 8×8 samples, a sample `f` × `f` pixels.
    let f = if tables.half_chroma { 2 } else { 1 };
    let side = 8 * f;
    for by in top / side..rows.end / side {
        for bx in 0..w / side {
            let at = |sy: usize, sx: usize, j: usize, i: usize| (by * side + sy * f + j - top) * w + bx * side + sx * f + i;
            for k in 1..3 {
                let sample = |p: &[[f32; 3]], sx: usize, sy: usize| -> f32 {
                    let mut s = 0.0;
                    for j in 0..f {
                        for i in 0..f {
                            s += p[at(sy, sx, j, i)][k];
                        }
                    }
                    s / (f * f) as f32 - 128.0
                };
                let s: Block = std::array::from_fn(|y| std::array::from_fn(|x| sample(&smooth, x, y)));
                let d: Block = std::array::from_fn(|y| std::array::from_fn(|x| sample(&decoded[top * w..], x, y)));
                let r = project(&m, &s, &d, &tables.chroma);
                for sy in 0..8 {
                    for sx in 0..8 {
                        let correction = r[sy][sx] - s[sy][sx];
                        for j in 0..f {
                            for i in 0..f {
                                let a = at(sy, sx, j, i);
                                out[a][k] = smooth[a][k] + correction;
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{basis, deblock, project, rgb, transform, ycc, Block};
    use crate::render::full_colour::JpegTables;

    #[test]
    fn the_dct_and_back_give_the_block_again() {
        let m = basis();
        let f: Block = std::array::from_fn(|y| std::array::from_fn(|x| (x * 7 + y * 13) as f32 % 31.0));
        let back = transform(&m, &transform(&m, &f, true), false);
        for y in 0..8 {
            for x in 0..8 {
                assert!((back[y][x] - f[y][x]).abs() < 1e-3);
            }
        }
        // A flat block of 1 has only its DC: 8 (JPEG's scale).
        let one = transform(&m, &[[1.0; 8]; 8], true);
        assert!((one[0][0] - 8.0).abs() < 1e-4 && one[0][1].abs() < 1e-4);
    }

    #[test]
    fn a_projection_stays_within_half_a_step_of_each_coefficient() {
        let m = basis();
        let decoded = [[10.0; 8]; 8];
        let smooth: Block = std::array::from_fn(|y| std::array::from_fn(|x| 10.0 + x as f32 + y as f32));
        let steps = [4u16; 64];
        let r = transform(&m, &project(&m, &smooth, &decoded, &steps), true);
        let d = transform(&m, &decoded, true);
        for v in 0..8 {
            for u in 0..8 {
                assert!((r[v][u] - d[v][u]).abs() <= 2.0 + 1e-3);
            }
        }
    }

    #[test]
    fn colours_survive_the_way_through_ycbcr() {
        for v in [0xff00_0000u32, 0xffff_ffff, 0xff12_3456, 0xff80_4020] {
            assert_eq!(rgb(ycc(v)), v);
        }
    }

    #[test]
    fn a_step_between_two_flat_blocks_is_softened_within_the_steps() {
        // Two 8×8 blocks side by side, 40 and 44 grey: a step the coarse steps allow to soften.
        let (w, h) = (16, 8);
        let mut values: Vec<u32> = (0..w * h).map(|i| if i % w < 8 { 0xff28_2828 } else { 0xff2c_2c2c }).collect();
        let tables = JpegTables { luma: [16; 64], chroma: [16; 64], half_chroma: false };
        deblock(&mut values, w, h, &tables);
        let grey = |x: usize| (values[3 * w + x] >> 8 & 0xff) as i32;
        assert!(grey(8) - grey(7) < 4, "the step at the block edge: {} {}", grey(7), grey(8));
        assert!(grey(0) >= 38 && grey(15) <= 46);
    }
}
