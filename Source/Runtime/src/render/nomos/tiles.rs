//! A map cut into the tiles the network is given, and their results put together.
//!
//! The network's group normalization works on the whole picture it gets, so a tile overlaps its
//! neighbours by twice `EDGE`, faded over the middle half.

use super::weights::SCALE;

/// A tile's side and its margin to each side, in map pixels.
pub const TILE: usize = 512;
const EDGE: usize = 32;
/// The rows of the result put together, and kept (cache.rs), as one.
pub const ROWS: usize = 64;

/// A map's tiles.
pub struct Tiles {
    size: (usize, usize),
    /// Where their columns and rows start.
    x: Vec<isize>,
    y: Vec<isize>,
}

impl Tiles {
    /// For a map of `w` × `h`.
    pub fn new((w, h): (usize, usize)) -> Tiles {
        let along = |length: usize| (-(EDGE as isize)..length as isize - EDGE as isize).step_by(TILE - 2 * EDGE).collect();
        Tiles { size: (w, h), x: along(w), y: along(h) }
    }

    pub fn count(&self) -> usize {
        self.x.len() * self.y.len()
    }

    /// Tile `i` of the map's colours `values`, mirrored at its sides.
    pub fn cut(&self, values: &[u32], i: usize) -> Vec<u32> {
        let (w, h) = self.size;
        let (x0, y0) = (self.x[i % self.x.len()], self.y[i / self.x.len()]);
        (0..TILE * TILE).map(|p| values[mirror(y0 + (p / TILE) as isize, h) * w + mirror(x0 + (p % TILE) as isize, w)]).collect()
    }

    /// The fine rows tile row `iy` counts in.
    fn rows(&self, iy: usize) -> std::ops::Range<usize> {
        let from = |iy: usize| (self.y[iy] + EDGE as isize / 2) as usize * SCALE;
        let start = if iy > 0 { from(iy) } else { 0 };
        let all = self.size.1 * SCALE;
        start..if iy + 1 < self.y.len() { all.min(from(iy + 1) + EDGE * SCALE) } else { all }
    }
}

/// The pixel `i` of a side of `length`, mirrored at its ends.
fn mirror(mut i: isize, length: usize) -> usize {
    let n = length as isize;
    while i < 0 || i >= n {
        i = if i < 0 { -i - 1 } else { 2 * n - 1 - i };
    }
    i as usize
}

/// How much tile `i` of `count` along a side counts at each of its fine pixels: faded to nothing toward
/// a neighbour, whose weight there makes it up to 1.
fn weights_along(i: usize, count: usize) -> Vec<f32> {
    let side = TILE * SCALE;
    let fade = (EDGE * SCALE) as f32;
    let ramp = |d: usize| ((d as f32 + 0.5 - fade / 2.0) / fade).clamp(0.0, 1.0);
    (0..side).map(|f| (if i > 0 { ramp(f) } else { 1.0 }) * (if i + 1 < count { ramp(side - 1 - f) } else { 1.0 })).collect()
}

/// `ROWS` rows of the result while tiles are missing from it.
struct Strip {
    /// The tiles' weighted sum, in 256ths, by channel. Empty before the first.
    sum: Vec<[u16; 3]>,
    missing: usize,
}

/// The tiles' results put together, in any order.
pub struct Assembly {
    strips: Vec<Strip>,
}

impl Assembly {
    pub fn new(tiles: &Tiles) -> Assembly {
        let strips = (0..(tiles.size.1 * SCALE).div_ceil(ROWS)).map(|s| {
            let rows = (0..tiles.y.len()).map(|iy| tiles.rows(iy)).filter(|r| r.start < (s + 1) * ROWS && r.end > s * ROWS).count();
            Strip { sum: Vec::new(), missing: rows * tiles.x.len() }
        });
        Assembly { strips: strips.collect() }
    }

    /// Adds tile `i`'s result. The strips it completes, 0xAARRGGBB, go to `done` with their number.
    pub fn add(&mut self, tiles: &Tiles, i: usize, fine: &[u32], mut done: impl FnMut(usize, Vec<u32>)) {
        let (ix, iy) = (i % tiles.x.len(), i / tiles.x.len());
        let (w, h) = (tiles.size.0 * SCALE, tiles.size.1 * SCALE);
        let (x0, y0) = (tiles.x[ix] * SCALE as isize, tiles.y[iy] * SCALE as isize);
        let (across, down) = (weights_along(ix, tiles.x.len()), weights_along(iy, tiles.y.len()));
        // The tile's columns that lie on the map and count.
        let columns: Vec<usize> = (0..TILE * SCALE).filter(|c| across[*c] > 0.0 && (0..w as isize).contains(&(x0 + *c as isize))).collect();
        let (Some(first), Some(last)) = (columns.first(), columns.last()) else { return };
        let rows = tiles.rows(iy);
        for number in rows.start / ROWS..rows.end.div_ceil(ROWS) {
            let strip = &mut self.strips[number];
            let height = ROWS.min(h - number * ROWS);
            if strip.sum.is_empty() {
                strip.sum = vec![[0; 3]; w * height];
            }
            for (y, out) in (number * ROWS..).zip(strip.sum.chunks_exact_mut(w)) {
                let row = y as isize - y0;
                if !(0..(TILE * SCALE) as isize).contains(&row) || down[row as usize] == 0.0 {
                    continue;
                }
                let from = &fine[row as usize * TILE * SCALE..][*first..=*last];
                let out = &mut out[(x0 + *first as isize) as usize..];
                for ((o, v), wx) in out.iter_mut().zip(from).zip(&across[*first..]) {
                    let weight = wx * down[row as usize] * 256.0;
                    for (o, shift) in o.iter_mut().zip([16, 8, 0]) {
                        *o = o.saturating_add(((v >> shift & 0xff) as f32 * weight).round() as u16);
                    }
                }
            }
            strip.missing -= 1;
            if strip.missing == 0 {
                let eight = |v: u16| (v as u32 + 128 >> 8).min(255);
                done(number, std::mem::take(&mut strip.sum).into_iter().map(|[r, g, b]| 0xff00_0000 | eight(r) << 16 | eight(g) << 8 | eight(b)).collect());
            }
        }
    }
}
