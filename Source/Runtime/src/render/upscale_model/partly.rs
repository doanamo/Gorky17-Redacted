//! A map shown while it is made: what its finished tiles make whole is put into its texture at once, and its depths are cut along those
//! colours (scenery_depths.rs). A square of it is shown once both are there: its colours fade in, and half way its depths take the
//! place of those that follow the first pass's colours. The rest is still the usual picture; `weights` tells the renderer which is where.

use super::finer::{FADE, FADE_KEPT, Texture, Uploader, ramp};
use super::headroom;
use super::weights::SCALE;
use crate::render::scenery_depths::{Cut, GameDepths};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The side of the squares the weights are given for, in the map's pixels. Every tile begins and ends on one (tiles.rs).
pub const SQUARE: usize = 16;
const SIDE: usize = SQUARE * SCALE;
/// At most this many squares each way are cut in one command buffer, for which the game's frame may have to wait.
const PART: usize = 4;

pub struct Partly {
    pub texture: Texture,
    depths: Option<Arc<GameDepths>>,
    /// The map's size, and its squares across and down.
    size: (usize, usize),
    squares: (usize, usize),
    now: Mutex<Now>,
    whole: AtomicBool,
    fade: Duration,
}
// SAFETY: Metal textures may be used from any thread; a part is written before the renderer is told of it.
unsafe impl Send for Partly {}
unsafe impl Sync for Partly {}

struct Now {
    /// The fine pixels of each square whose colours are there, and since when it is shown.
    covered: Vec<usize>,
    shown: Vec<Option<Instant>>,
    /// The depths cut, in the order they were.
    parts: Vec<Part>,
}

/// The depths of a rectangle of squares.
#[derive(Clone)]
pub struct Part {
    /// Left, top, width and height in the texture.
    pub rect: [usize; 4],
    pub cut: Cut,
    since: Instant,
}

impl Partly {
    /// `kept`: it only has to be read.
    pub fn new(uploader: &Uploader, size: (usize, usize), depths: Option<Arc<GameDepths>>, kept: bool) -> Option<Partly> {
        let texture = uploader.begin(super::fine(size), false)?.texture();
        let squares = (size.0.div_ceil(SQUARE), size.1.div_ceil(SQUARE));
        let count = squares.0 * squares.1;
        let now = Mutex::new(Now { covered: vec![0; count], shown: vec![None; count], parts: Vec::new() });
        Some(Partly { texture, depths, size, squares, now, whole: AtomicBool::new(false), fade: if kept { FADE_KEPT } else { FADE } })
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The colours of a part are whole. It shows after `cut`.
    pub fn add(&self, uploader: &Uploader, rect: [usize; 4], colours: &[u32]) {
        if uploader.put(&self.texture, rect, colours).is_some() {
            cover(&mut self.now().covered, self.squares.0, rect);
        }
    }

    /// Cuts the depths of all squares that have their colours and their neighbours', which the cut looks at, and shows them.
    pub fn cut(&self, uploader: &Uploader) {
        let ready = {
            let now = self.now();
            ready(self.size, &now.covered, |i| now.shown[i].is_some())
        };
        // As the model's tiles, only in the time the game leaves free: what is left of the GPU's turn, and what a part takes, in milliseconds.
        let (mut frame, mut room, mut until, mut takes) = (0, 0f64, Instant::now(), 0f64);
        let (started, mut all) = (Instant::now(), 0.0);
        let mut parts = Vec::new();
        if let Some(depths) = &self.depths {
            let edges: Vec<bool> = ready.iter().enumerate().map(|(i, ready)| *ready && depths.has_edge(i)).collect();
            for [x, y, w, h] in rectangles(&edges, self.squares.0) {
                while !headroom::is_free() && (room < takes || Instant::now() >= until) {
                    let (turn, end) = headroom::gpu_turn(&mut frame);
                    // Too short a turn for a part adds up over the frames.
                    (room, until) = (turn + room.clamp(-turn, takes), end);
                }
                let (left, top) = (x * SIDE, y * SIDE);
                let rect = [left, top, (w * SIDE).min(self.size.0 * SCALE - left), (h * SIDE).min(self.size.1 * SCALE - top)];
                // Without room for it the depths stay as they are.
                if let Some((cut, took)) = uploader.run(|device, commands| depths.part(device, commands, &self.texture, SCALE, rect)) {
                    parts.push((rect, cut));
                    (room, takes) = (room - took, took);
                    all += took;
                }
            }
        }
        if !parts.is_empty() {
            super::log(|| format!("{} rectangles of depths cut, {all:.1} ms of the GPU, in {:.2} s", parts.len(), started.elapsed().as_secs_f64()));
        }
        // All at once: what a tile makes whole fades in as one.
        let since = Instant::now();
        let mut now = self.now();
        now.parts.extend(parts.into_iter().map(|(rect, cut)| Part { rect, cut, since }));
        now.shown.iter_mut().zip(ready).filter(|(_, ready)| *ready).for_each(|(shown, _)| *shown = Some(since));
    }

    /// All of it is there.
    pub fn done(&self) {
        self.whole.store(true, Ordering::Release);
    }

    /// Whether all of it is there and faded in.
    pub fn is_settled(&self) -> bool {
        self.whole.load(Ordering::Acquire) && self.now().shown.iter().flatten().all(|since| since.elapsed() > self.fade)
    }

    /// How much of the texture shows in each square, 0 to 255, by rows. The weights are drawn smoothed, so at the side of a square not shown
    /// they are a half.
    pub fn weights(&self) -> (usize, Vec<u8>) {
        let weight = |since: &Option<Instant>| since.map_or(0, |since| (ramp(since, self.fade) * 255.0) as u8);
        (self.squares.0, self.now().shown.iter().map(weight).collect())
    }

    /// The depths that take their place now, from the `taken`th on: those whose colours show more than the first pass's.
    pub fn parts(&self, taken: usize) -> Vec<Part> {
        self.now().parts[taken..].iter().take_while(|p| ramp(p.since, self.fade) >= 0.5).cloned().collect()
    }
}

/// Adds the rectangle `rect` of the texture to the fine pixels there are of each square.
fn cover(covered: &mut [usize], columns: usize, [left, top, width, height]: [usize; 4]) {
    let along = |at: usize, from: usize, length: usize| (from + length).min((at + 1) * SIDE) - from.max(at * SIDE);
    for y in top / SIDE..(top + height).div_ceil(SIDE) {
        for x in left / SIDE..(left + width).div_ceil(SIDE) {
            covered[y * columns + x] += along(x, left, width) * along(y, top, height);
        }
    }
}

/// The squares of a map of `size` whose own and whose neighbours' fine pixels are all there, but for those `taken`.
fn ready((w, h): (usize, usize), covered: &[usize], taken: impl Fn(usize) -> bool) -> Vec<bool> {
    let (columns, rows) = (w.div_ceil(SQUARE), h.div_ceil(SQUARE));
    let is_whole = |x: usize, y: usize| covered[y * columns + x] >= SIDE.min(w * SCALE - x * SIDE) * SIDE.min(h * SCALE - y * SIDE);
    let around = |at: usize, count: usize| at.saturating_sub(1)..(at + 2).min(count);
    (0..columns * rows).map(|i| !taken(i) && around(i / columns, rows).all(|y| around(i % columns, columns).all(|x| is_whole(x, y)))).collect()
}

/// The squares `wanted`, in rows of `columns`, as rectangles (left, top, width, height) of at most `PART` each way.
fn rectangles(wanted: &[bool], columns: usize) -> Vec<[usize; 4]> {
    let mut left = wanted.to_vec();
    let mut all = Vec::new();
    for i in 0..left.len() {
        if !left[i] {
            continue;
        }
        let (x, y) = (i % columns, i / columns);
        let width = (x..columns.min(x + PART)).take_while(|x| left[y * columns + x]).count();
        let height = (y..(left.len() / columns).min(y + PART)).take_while(|y| left[y * columns + x..][..width].iter().all(|l| *l)).count();
        (y..y + height).for_each(|y| left[y * columns + x..][..width].fill(false));
        all.push([x, y, width, height]);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_metal::MTLTexture;

    #[test]
    fn a_square_is_ready_where_all_around_it_is_there() {
        // 5 × 2 squares, the last column half as wide; the first 3 columns are there, in two pieces.
        let size = (72, 32);
        let mut covered = vec![0; 10];
        cover(&mut covered, 5, [0, 0, 192, 40]);
        cover(&mut covered, 5, [0, 40, 192, 88]);
        assert_eq!(ready(size, &covered, |i| i == 0), [false, true, false, false, false, true, true, false, false, false]);
        cover(&mut covered, 5, [192, 0, 96, 128]);
        assert!(ready(size, &covered, |_| false).iter().all(|r| *r));
    }

    #[test]
    fn rectangles_take_each_square_once() {
        let wanted: Vec<bool> = "xxxxxx..x xxxx.x..x xxxx.xxxx".chars().filter(|c| *c != ' ').map(|c| c == 'x').collect();
        assert_eq!(rectangles(&wanted, 9), [[0, 0, 4, 3], [4, 0, 2, 1], [8, 0, 1, 3], [5, 1, 1, 2], [6, 2, 2, 1]]);
    }

    /// A map that grew in pieces, in any order, has the depths of one cut whole.
    #[test]
    fn depths_cut_in_parts_are_those_cut_whole() {
        let Some(uploader) = Uploader::new() else {
            return eprintln!("not checked: no GPU");
        };
        // Three surfaces at different depths, their colours' edges beside the depths' and at the fine pixels', with noise.
        let size = (150, 90);
        let (w, h) = super::super::fine(size);
        let layer = |x: f32, y: f32| if (x - 60.0).hypot(y - 40.0) < 25.0 { 2 } else if x + 0.5 * y > 110.0 { 1 } else { 0 };
        let depths: Vec<u16> = (0..size.0 * size.1).map(|i| {
            let (x, y) = ((i % size.0) as f32, (i / size.0) as f32);
            [40000, 30000, 12000][layer(x + 2.0, y)] + 20 * y as u16
        }).collect();
        let colours: Vec<u32> = (0..w * h).map(|i| {
            let (x, y) = (i % w, i / w);
            let noise = ((x * 7919 + y * 104_729) % 17) as u32;
            [0xff20_3010u32, 0xff60_5040, 0xffa0_9080][layer(x as f32 / 4.0, y as f32 / 4.0)] + noise * 0x01_0101
        }).collect();
        let kernels = crate::render::renderer::depth_cutter().expect("the shaders compile");
        let game = Arc::new(uploader.run(|device, _| GameDepths::new(device, &kernels, size, &depths)).expect("textures").0);
        headroom::set_free(true);
        let whole = Partly::new(&uploader, size, None, false).expect("a texture");
        whole.add(&uploader, [0, 0, w, h], &colours);
        let (expected, _) = uploader.run(|device, commands| game.whole(device, commands, &whole.texture, SCALE)).expect("a cut");
        let grown = Partly::new(&uploader, size, Some(game.clone()), false).expect("a texture");
        // Tiles of 2 x 3 squares, every fifth of them first.
        let tiles: Vec<[usize; 4]> = (0..h).step_by(3 * SIDE).flat_map(|y| (0..w).step_by(2 * SIDE).map(move |x| [x, y, (2 * SIDE).min(w - x), (3 * SIDE).min(h - y)])).collect();
        let mut shown = 0;
        for [x, y, width, height] in (0..5).flat_map(|first| tiles.iter().skip(first).step_by(5)).copied() {
            let part: Vec<u32> = (y..y + height).flat_map(|y| colours[y * w + x..][..width].to_vec()).collect();
            grown.add(&uploader, [x, y, width, height], &part);
            grown.cut(&uploader);
            let now = grown.now().shown.iter().flatten().count();
            assert!(now >= shown);
            shown = now;
        }
        headroom::set_free(false);
        assert_eq!(shown, 60);
        let read = |t: &Texture, bytes| crate::testing::depth_study::read(uploader.queue(), t, [0, 0], (t.width(), t.height()), bytes).expect("read");
        let parts = grown.now().parts.clone();
        assert!(!parts.is_empty());
        let mut cut = 0;
        for (texture, bytes, pick) in [(&expected.depths, 2, (|c: &Cut| c.depths.clone()) as fn(&Cut) -> Texture), (&expected.edges, 4, |c: &Cut| c.edges.clone())] {
            let all = read(texture, bytes);
            for part in &parts {
                let ([x, y, width, height], own) = (part.rect, read(&pick(&part.cut), bytes));
                for row in 0..height {
                    let from = ((y + row) * w + x) * bytes;
                    assert!(own[row * width * bytes..][..width * bytes] == all[from..][..width * bytes], "{:?}, row {row}, {bytes} bytes a pixel", part.rect);
                }
                cut += width * height;
            }
        }
        eprintln!("{} parts, {} of {} pixels", parts.len(), cut / 2, w * h);
    }
}
