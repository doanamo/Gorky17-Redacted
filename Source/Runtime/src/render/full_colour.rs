//! full_colour.rs: the 8-bit colours the game's pictures had before it narrowed them to RGB 565,
//! for the Direct3D path's background map and textures.
//!
//! **The original** draws in 16 bits (RGB 565: 32 steps of red and blue, 64 of green), which
//! shows as bands in dark gradients. Its background JPEGs and its textures' palettes hold 8 bits
//! a channel: the JPEG loader (`load_jpeg_to_surface`) and the texture upload both narrow them
//! row by row through a pixel converter the game generates at run time, dropping the low bits.
//!
//! **Here** the Windows layer hands each such row's 8-bit colours to `wide_row` before the
//! converter writes it, and they are kept by the row's guest address. Whoever turns those
//! pixels into BGRA 8 (the background map, `Renderer::upload`) takes them through `refine`:
//! a pixel gets its 8-bit colour only while memory still holds exactly the 565 value it
//! narrows to, so a rewritten or reused picture never shows stale colours (at worst one that
//! narrows the same). The Software Renderer and the original look keep 16 bits.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{LazyLock, Mutex};

/// At most this many pixels are kept (4 bytes each): the oldest rows go first. A battle's
/// background and textures are a few million.
const LIMIT: usize = 24 << 20;

#[derive(Default)]
struct Rows {
    /// Each row by its first pixel's address: when it came, and its colours (0x00RRGGBB).
    rows: BTreeMap<u32, (u64, Vec<u32>)>,
    /// The rows in the order they came (address, when), for dropping the oldest.
    order: VecDeque<(u32, u64)>,
    count: u64,
    pixels: usize,
}

impl Rows {
    /// Keeps `wide` for the pixels from `at`, dropping the rows it overlaps.
    fn insert(&mut self, at: u32, wide: &[u32]) {
        let end = at as u64 + 2 * wide.len() as u64;
        let overlapping: Vec<u32> = self.rows.range(..end.min(u32::MAX as u64 + 1) as u32).rev()
            .take_while(|&(&a, (_, w))| a as u64 + 2 * w.len() as u64 > at as u64)
            .map(|(&a, _)| a)
            .collect();
        for a in overlapping {
            if let Some((_, w)) = self.rows.remove(&a) {
                self.pixels -= w.len();
            }
        }
        self.count += 1;
        self.rows.insert(at, (self.count, wide.to_vec()));
        self.order.push_back((at, self.count));
        self.pixels += wide.len();
        while self.pixels > LIMIT {
            let Some((a, when)) = self.order.pop_front() else { break };
            if self.rows.get(&a).is_some_and(|(w, _)| *w == when) {
                let (_, w) = self.rows.remove(&a).expect("row");
                self.pixels -= w.len();
            }
        }
        if self.order.len() > 4 * self.rows.len() + 1024 {
            let rows = &self.rows;
            self.order.retain(|(a, when)| rows.get(a).is_some_and(|(w, _)| w == when));
        }
    }

    /// See `refine`.
    fn refine(&self, at: u32, pixels: &[u16], out: &mut [u32]) -> usize {
        let end = at as u64 + 2 * pixels.len() as u64;
        let mut refined = 0;
        // Rows starting before `at` may reach into it: start from the last one before it.
        let from = self.rows.range(..=at).next_back().map_or(at, |(&a, _)| a);
        for (&a, (_, wide)) in self.rows.range(from..) {
            if a as u64 >= end {
                break;
            }
            let (a, at, row_end) = (a as u64, at as u64, a as u64 + 2 * wide.len() as u64);
            if (a ^ at) & 1 != 0 {
                continue;
            }
            let (first, last) = (a.max(at), row_end.min(end));
            let (k0, i0) = (((first - a) / 2) as usize, ((first - at) / 2) as usize);
            for n in 0..(last.saturating_sub(first) / 2) as usize {
                let w = wide[k0 + n];
                if narrow(w) == pixels[i0 + n] {
                    out[i0 + n] = 0xff00_0000 | w;
                    refined += 1;
                }
            }
        }
        refined
    }
}

static ROWS: LazyLock<Mutex<Rows>> = LazyLock::new(Default::default);

/// How a JPEG was compressed: its quantizer steps (natural order, luma and chroma) and whether
/// its chroma has half the resolution both ways (4:2:0), for the scenery's deblocking
/// (`Renderer::make_background_map`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct JpegTables {
    pub luma: [u16; 64],
    pub chroma: [u16; 64],
    pub half_chroma: bool,
}

#[derive(Default)]
struct Jpegs {
    /// The tables of the picture being decoded, until its first row arrives.
    pending: Option<JpegTables>,
    /// The last pictures' tables by their first pixel's address, each with its decode's number.
    known: VecDeque<(u32, u64, JpegTables)>,
    decoded: u64,
}

static JPEGS: LazyLock<Mutex<Jpegs>> = LazyLock::new(Default::default);

/// Hook on `jpeg_start_decompress`: notes the picture's tables (a YCbCr picture sampled 1×1 or
/// 4:2:0, the only kinds the game's JPEGs are: JpegBackgrounds.py); its rows follow.
pub fn jpeg_started(cinfo: bridge::sprites::JpegDecompress) -> bridge::Flow<u32> {
    let mut jpegs = JPEGS.lock().unwrap_or_else(|e| e.into_inner());
    jpegs.pending = None;
    if !crate::state().full_colour || cinfo.component_count().get() != 3 {
        return bridge::Flow::RunOriginal;
    }
    let Some(components) = cinfo.components().get() else { return bridge::Flow::RunOriginal };
    let sampling = |i: u32| (components.component(i).h_samp_factor().get(), components.component(i).v_samp_factor().get());
    let half_chroma = match (sampling(0), sampling(1), sampling(2)) {
        ((1, 1), (1, 1), (1, 1)) => false,
        ((2, 2), (1, 1), (1, 1)) => true,
        _ => return bridge::Flow::RunOriginal,
    };
    let table = |i: u32| -> Option<[u16; 64]> {
        let number = components.component(i).quant_tbl_no().get();
        let t = cinfo.quant_table(u32::try_from(number).ok().filter(|&n| n < 4)?).get()?;
        Some(std::array::from_fn(|k| t.step(k as u32).get()))
    };
    if let (Some(luma), Some(chroma)) = (table(0), table(1)) {
        if table(2) == Some(chroma) && luma.iter().chain(&chroma).all(|&q| q > 0) {
            jpegs.pending = Some(JpegTables { luma, chroma, half_chroma });
        }
    }
    bridge::Flow::RunOriginal
}

/// The tables of the JPEG last decoded into the picture starting at `at`, if it was one, with
/// that decode's number (a new decode, a new number).
pub fn jpeg_tables(at: u32) -> Option<(u64, JpegTables)> {
    JPEGS.lock().unwrap_or_else(|e| e.into_inner()).known.iter().rev().find(|(a, _, _)| *a == at).map(|(_, n, t)| (*n, *t))
}

/// RGB 565 as the game's converters make it from 8 bits a channel: the high bits.
pub fn narrow(w: u32) -> u16 {
    ((w >> 19 & 31) << 11 | (w >> 10 & 63) << 5 | (w >> 3 & 31)) as u16
}

/// The Windows layer's handler: a row of 8-bit colours (0x00RRGGBB) a pixel converter is about
/// to narrow into the 565 pixels from `destination`.
pub fn wide_row(destination: u32, wide: &[u32]) {
    if crate::state().full_colour {
        ROWS.lock().unwrap_or_else(|e| e.into_inner()).insert(destination, wide);
        // A JPEG's first row: where its picture starts.
        let mut jpegs = JPEGS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = jpegs.pending.take() {
            jpegs.decoded += 1;
            let n = jpegs.decoded;
            jpegs.known.retain(|(a, _, _)| *a != destination);
            jpegs.known.push_back((destination, n, t));
            if jpegs.known.len() > 8 {
                jpegs.known.pop_front();
            }
        }
    }
}

/// For the 565 `pixels` at guest address `at` (one row, 2 bytes a pixel) and their BGRA 8
/// values `out` (0xAARRGGBB, widened from them): puts in each pixel's 8-bit colour, opaque,
/// where one is known and still narrows to the pixel. Returns how many it put in.
pub fn refine(at: u32, pixels: &[u16], out: &mut [u32]) -> usize {
    if !crate::state().full_colour {
        return 0;
    }
    ROWS.lock().unwrap_or_else(|e| e.into_inner()).refine(at, pixels, out)
}

#[cfg(test)]
mod tests {
    use super::{narrow, Rows};

    #[test]
    fn only_pixels_that_still_narrow_the_same_take_the_wide_colour() {
        let mut rows = Rows::default();
        let wide = [0x0012_3456, 0x0033_0000, 0x0000_0807];
        rows.insert(0x1000, &wide);
        let mut pixels: Vec<u16> = wide.iter().map(|&w| narrow(w)).collect();
        pixels[1] ^= 0x0800; // the game drew over this one
        let mut out = vec![0xff00_0000; 3];
        assert_eq!(rows.refine(0x1000, &pixels, &mut out), 2);
        assert_eq!(out, [0xff12_3456, 0xff00_0000, 0xff00_0807]);
        // A part of the row, from its second pixel.
        let mut out = vec![0xfe00_0000; 1];
        assert_eq!(rows.refine(0x1004, &pixels[2..], &mut out), 1);
        assert_eq!(out, [0xff00_0807]);
    }

    #[test]
    fn a_new_row_replaces_the_rows_it_overlaps() {
        let mut rows = Rows::default();
        rows.insert(0x1000, &[0x0010_1010; 4]);
        rows.insert(0x1004, &[0x0020_2020; 1]);
        let pixels = [narrow(0x0010_1010); 4];
        let mut out = [0; 4];
        assert_eq!(rows.refine(0x1000, &pixels, &mut out), 0);
        assert_eq!(rows.pixels, 1);
    }
}
