//! A map shown while it is made: what its finished tiles make whole is put into its texture at once, and fades in there. The
//! rest is still the usual picture; `weights` tells the renderer which is where.

use super::finer::{FADE, Texture, Uploader, ramp};
use super::weights::SCALE;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// The side of the squares the weights are given for, in the map's pixels. Every tile begins and ends on one (tiles.rs).
pub const SQUARE: usize = 16;

pub struct Partly {
    pub texture: Texture,
    /// The map's size.
    size: (usize, usize),
    /// What is there (left, top, width, height in the texture) since when.
    parts: Mutex<Vec<([usize; 4], Instant)>>,
    whole: AtomicBool,
}
// SAFETY: Metal textures may be used from any thread; a part is written before the renderer is told of it.
unsafe impl Send for Partly {}
unsafe impl Sync for Partly {}

impl Partly {
    pub fn new(uploader: &Uploader, size: (usize, usize)) -> Option<Partly> {
        let texture = uploader.begin(super::fine(size), false)?.texture();
        Some(Partly { texture, size, parts: Mutex::default(), whole: AtomicBool::new(false) })
    }

    /// A part is whole.
    pub fn add(&self, uploader: &Uploader, rect: [usize; 4], colours: &[u32]) {
        if uploader.put(&self.texture, rect, colours).is_some() {
            self.parts.lock().unwrap_or_else(|e| e.into_inner()).push((rect, Instant::now()));
        }
    }

    /// All of it is.
    pub fn done(&self) {
        self.whole.store(true, Ordering::Release);
    }

    /// Whether all of it is there and faded in.
    pub fn is_settled(&self) -> bool {
        self.whole.load(Ordering::Acquire) && self.parts.lock().unwrap_or_else(|e| e.into_inner()).iter().all(|p| p.1.elapsed() > FADE)
    }

    /// How much of the texture shows in each square, 0 to 255, by rows; where a neighbour isn't there not at all, as the weights are drawn smoothed.
    pub fn weights(&self) -> (usize, Vec<u8>) {
        weights(self.size, &self.parts.lock().unwrap_or_else(|e| e.into_inner()), |since| ramp(since, FADE))
    }
}

fn weights<T: Copy>((w, h): (usize, usize), parts: &[([usize; 4], T)], ramp: impl Fn(T) -> f32) -> (usize, Vec<u8>) {
    let (columns, rows) = (w.div_ceil(SQUARE), h.div_ceil(SQUARE));
    // The least of those that share a square: a part may come in pieces of a few rows.
    let mut there = vec![(0usize, 1f32); columns * rows];
    let side = SQUARE * SCALE;
    for ([left, top, width, height], since) in parts {
        let weight = ramp(*since);
        for y in top / side..(top + height).div_ceil(side) {
            for x in left / side..(left + width).div_ceil(side) {
                let covered = |at: usize, from: usize, length: usize| (from + length).min((at + 1) * side) - from.max(at * side);
                let square = &mut there[y * columns + x];
                *square = (square.0 + covered(x, *left, *width) * covered(y, *top, *height), square.1.min(weight));
            }
        }
    }
    let own = |x: usize, y: usize| {
        let all = side.min(w * SCALE - x * side) * side.min(h * SCALE - y * side);
        let (covered, weight) = there[y * columns + x];
        if covered >= all { weight } else { 0.0 }
    };
    let least = |x: usize, y: usize| {
        let around = (y.saturating_sub(1)..=(y + 1).min(rows - 1)).flat_map(|y| (x.saturating_sub(1)..=(x + 1).min(columns - 1)).map(move |x| (x, y)));
        around.map(|(x, y)| own(x, y)).fold(1.0, f32::min)
    };
    (columns, (0..columns * rows).map(|i| (least(i % columns, i / columns) * 255.0) as u8).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_shows_where_all_around_it_is_there() {
        // 5 × 2 squares, the last column half as wide; the first 3 columns are there, in two pieces.
        let size = (72, 32);
        let parts = [([0, 0, 192, 40], 1.0), ([0, 40, 192, 88], 0.5)];
        assert_eq!(weights(size, &parts, |w| w), (5, vec![127, 127, 0, 0, 0, 127, 127, 0, 0, 0]));
        let whole = [([0, 0, 288, 128], 1.0)];
        assert!(weights(size, &whole, |w| w).1.iter().all(|w| *w == 255));
    }
}
