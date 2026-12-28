//! film.rs: the blood on the ground, as a thin film (`Runtime/Blood.md`, "On the ground").
//!
//! A sheet of cells over the battle's grid holds how deep the blood is and when it was last
//! wetted. A drop spreads once, as it lands: over dry ground and thin blood, further out where
//! deep blood already stands, so drops falling on each other join into a puddle. Then it lies
//! still and dries (blood.metal). Only the patches of the sheet that have blood exist. Depths
//! are millimetres, ways metres a second, times seconds.

use std::sync::LazyLock;

use crate::render::blood::TILE;

/// The sheet: `TILES` of the battle's grid each way, `CELLS` cells in each, in patches of `PATCH`.
pub const TILES: usize = 32;
pub const CELLS: usize = 96;
pub const PATCH: usize = 64;
pub const ACROSS: usize = TILES * CELLS;
pub const PATCHES: usize = ACROSS / PATCH;
const AREA: usize = PATCH * PATCH;
/// A cell's side in metres.
pub const CELL: f32 = TILE / CELLS as f32;
/// The most patches with blood; past it new ground takes none.
const MOST: usize = 700;

/// The deepest a cell can say, its steps of depth and its steps of time.
pub const DEEPEST: f32 = 12.0;
const DEPTH_STEP: f32 = DEEPEST / 65535.0;
pub const TIME_STEP: f32 = 0.25;

/// How deep blood stands in the middle of a drop's mark, and how much a slanted one is drawn out at most.
const STANDS: f32 = 0.85;
const LONGEST: f32 = 4.5;
/// How many ways a landing drop's rim runs out in.
const RAYS: usize = 11;
/// How much further than the rest a rim runs out at most.
const RAGGED: f32 = 0.42;
/// After how many cells the ground's hold on the rims repeats: a multiple of its patches' sides.
const GRAIN: usize = 192;
/// What finds no room in its mark goes further out: each time over a mark this much wider, in which it may
/// stand this much deeper (of `STANDS`), so many times at most.
const WIDER: f32 = 1.22;
const DEEPER: f32 = 0.16;
const SPREADS: usize = 12;
/// Blood older than this has set: fresh blood lies over it.
const SETS: f32 = 18.0;

/// A square part of the sheet.
struct Patch {
    /// The patch's column and row.
    place: [usize; 2],
    /// How deep the blood is (`DEPTH_STEP`) and when it was last wetted (`TIME_STEP`), as the renderer takes them.
    cells: Vec<[u16; 2]>,
    /// Changed since the renderer last took it.
    changed: bool,
}

pub struct Film {
    /// Where each of the sheet's patches is in `patches`, plus one; 0: it has no blood.
    index: Vec<u16>,
    patches: Vec<Patch>,
}

/// A number from 0 to 1 for a cell, always the same.
fn speckle(x: usize, y: usize) -> f32 {
    let h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca6b);
    let h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    ((h ^ h >> 13) & 0xffff) as f32 / 65535.0
}

/// How far a mark's rim runs out at a cell, around 1: in patches of some ten cells and of three, so that a puddle
/// has tongues. The same again every `GRAIN` cells.
fn runs_out(x: usize, y: usize) -> f32 {
    static OVER: LazyLock<Vec<f32>> = LazyLock::new(|| {
        let patches = |x: usize, y: usize, side: usize, from: usize| {
            let (i, j) = (x / side, y / side);
            let (s, t) = ((x % side) as f32 / side as f32, (y % side) as f32 / side as f32);
            let at = |i, j| speckle(i % (GRAIN / side) + from, j % (GRAIN / side));
            let row = |j| at(i, j) * (1.0 - s) + at(i + 1, j) * s;
            row(j) * (1.0 - t) + row(j + 1) * t
        };
        (0..GRAIN * GRAIN).map(|n| 0.55 + 0.6 * patches(n % GRAIN, n / GRAIN, 12, 5000) + 0.3 * patches(n % GRAIN, n / GRAIN, 3, 9000)).collect()
    });
    OVER[y % GRAIN * GRAIN + x % GRAIN]
}

impl Film {
    pub fn new() -> Film {
        Film { index: vec![0; PATCHES * PATCHES], patches: Vec::new() }
    }

    /// The patch a cell of the sheet is in, if it has blood, and the cell's place in it.
    fn find(&self, [x, y]: [usize; 2]) -> (Option<usize>, usize) {
        let i = self.index[y / PATCH * PATCHES + x / PATCH] as usize;
        (i.checked_sub(1), y % PATCH * PATCH + x % PATCH)
    }

    /// The cell for more blood, its patch made if need be.
    fn cell(&mut self, at: [usize; 2]) -> Option<&mut [u16; 2]> {
        let (mut i, n) = self.find(at);
        if i.is_none() && self.patches.len() < MOST {
            let place = at.map(|v| v / PATCH);
            i = Some(self.patches.len());
            self.patches.push(Patch { place, cells: vec![[0; 2]; AREA], changed: true });
            self.index[place[1] * PATCHES + place[0]] = self.patches.len() as u16;
        }
        let p = &mut self.patches[i?];
        p.changed = true;
        Some(&mut p.cells[n])
    }

    /// A drop of `volume` cm³ lands at `at` (metres from the grid's corner), flying `way`, at the time `now`.
    pub fn land(&mut self, at: [f32; 2], way: [f32; 3], volume: f32, now: f32) {
        let middle = at.map(|v| v / CELL);
        if !middle.iter().all(|m| *m > 0.0 && *m < ACROSS as f32) || !(volume > 0.0) {
            return;
        }
        // As wide as its volume gives; a slanted drop leaves a long mark, as long over its width
        // as the slant tells (1 / sin of its angle to the ground).
        let along = way[0].hypot(way[1]);
        let falls = (-way[2]).max(0.05);
        let long = (along.hypot(falls) / falls).min(LONGEST).sqrt();
        let wide = ((volume * 1000.0 / (STANDS * std::f32::consts::PI)).sqrt() / 1000.0 / CELL).max(0.62);
        let (cos, sin) = if along > 1e-3 { (way[0] / along, way[1] / along) } else { (1.0, 0.0) };
        // No mark is a round disc: its rim runs out further some ways than others, the more the
        // harder it fell.
        let ragged = (0.10 + 0.10 * falls).min(RAGGED);
        let [seed_x, seed_y] = middle.map(|m| (m * 16.0) as usize);
        let rim = |turn: f32| {
            let n = (turn / std::f32::consts::TAU + 0.5) * RAYS as f32;
            let ray = |i: usize| speckle(seed_x + 7 * (i % RAYS), seed_y);
            let (i, t) = (n as usize, n.fract());
            1.0 + ragged * (2.0 * (ray(i) * (1.0 - t) + ray(i + 1) * t) - 1.0)
        };
        let time = (now / TIME_STEP).min(65535.0) as u16;
        let sets = (SETS / TIME_STEP) as u16;
        // Millimetres in one cell for the whole drop.
        let deep = volume / (CELL * CELL * 1e4) * 10.0;
        // The cells it wets, and how much more blood each has room for.
        let mut cells: Vec<([usize; 2], f32)> = Vec::new();
        let mut room = 0.0;
        for i in 0..SPREADS {
            // (The mark thins to nothing at 1.45 of its radius. Wider, it is less long.)
            let (size, stands) = (1.45 * wide * WIDER.powi(i as i32), STANDS * (1.0 + DEEPER * i as f32));
            let long = 1.0 + (long - 1.0) / (1.0 + 0.5 * i as f32);
            let reach = [size * long, size / long];
            let around = ((1.0 + RAGGED) * 1.45 * reach[0]).ceil() as i32 + 1;
            let span = |m: f32| (m as i32 - around).max(0) as usize..=(m as i32 + around).min(ACROSS as i32 - 1) as usize;
            cells.clear();
            room = 0.0;
            for y in span(middle[1]) {
                for x in span(middle[0]) {
                    let off = [x as f32 + 0.5 - middle[0], y as f32 + 0.5 - middle[1]];
                    let (a, b) = (off[0] * cos + off[1] * sin, off[1] * cos - off[0] * sin);
                    let r = ((a / reach[0]).powi(2) + (b / reach[1]).powi(2)) / runs_out(x, y).powi(2);
                    // (No rim reaches further than the first.)
                    let r = if r < (1.0 + RAGGED).powi(2) { r / rim(b.atan2(a)).powi(2) } else { r };
                    if r < 1.0 {
                        let here = match self.find([x, y]) {
                            (Some(p), n) => self.patches[p].cells[n],
                            _ => [0; 2],
                        };
                        let there = if time.saturating_sub(here[1]) > sets { 0.0 } else { here[0] as f32 * DEPTH_STEP };
                        let more = stands * (1.0 - r).powf(0.7) - there;
                        if more > 0.0 {
                            cells.push(([x, y], more));
                            room += more;
                        }
                    }
                }
            }
            if room >= deep {
                break;
            }
        }
        if cells.is_empty() {
            (cells, room) = (vec![(middle.map(|m| m as usize), 1.0)], 1.0);
        }
        for (at, more) in cells {
            let Some(cell) = self.cell(at) else { continue };
            *cell = [(cell[0] as f32 + deep * more / room / DEPTH_STEP).round().min(65535.0) as u16, time];
            // The cells around it without blood take its time: blended with none, a fresh puddle had a dry rim.
            for k in 0..9 {
                let beside = [(at[0] + k % 3).saturating_sub(1).min(ACROSS - 1), (at[1] + k / 3).saturating_sub(1).min(ACROSS - 1)];
                if let (Some(p), n) = self.find(beside) && self.patches[p].cells[n][0] == 0 {
                    self.patches[p].cells[n][1] = time;
                    self.patches[p].changed = true;
                }
            }
        }
    }

    /// The patches that have changed since the last call: their columns and rows, and their cells.
    pub fn changed(&mut self) -> Vec<([usize; 2], &[[u16; 2]])> {
        self.patches.iter_mut().filter_map(|p| std::mem::take(&mut p.changed).then_some((p.place, p.cells.as_slice()))).collect()
    }

    /// The columns and rows of the patches with blood: the first and the one past the last.
    pub fn bounds(&self) -> Option<[usize; 4]> {
        self.patches.iter().map(|p| p.place).map(|[x, y]| [x, y, x + 1, y + 1]).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Film {
        /// How deep the blood of every cell with any is, in mm.
        fn depths(&self) -> Vec<f32> {
            self.patches.iter().flat_map(|p| &p.cells).filter(|c| c[0] > 0).map(|c| c[0] as f32 * DEPTH_STEP).collect()
        }

        /// All the blood on the ground, in cm³.
        fn volume(&self) -> f32 {
            self.depths().iter().sum::<f32>() / 10.0 * CELL * CELL * 1e4
        }
    }

    #[test]
    fn drops_on_each_other_join_into_a_puddle_that_keeps_their_blood() {
        // Right on the corner of four patches.
        let at = [40.0, 24.0].map(|n: f32| n * PATCH as f32 * CELL);
        let mut film = Film::new();
        film.land(at, [0.2, 0.0, -3.0], 1.0, 0.0);
        let one = film.depths();
        for i in 1..60 {
            film.land([at[0] + 0.01 * (i % 5) as f32, at[1] + 0.01 * (i / 5 % 4) as f32], [0.2, 0.0, -3.0], 1.0, 0.0);
        }
        let all = film.depths();
        assert!((film.volume() - 60.0).abs() < 0.3, "{}", film.volume());
        // Mostly wider, and somewhat deeper.
        let deepest = |d: &[f32]| d.iter().copied().fold(0.0, f32::max);
        assert!(all.len() > 12 * one.len(), "{} {}", all.len(), one.len());
        assert!((1.2..5.0).contains(&(deepest(&all) / deepest(&one))), "{} {}", deepest(&all), deepest(&one));
        assert_eq!(film.patches.len(), 4);
    }

    #[test]
    fn a_drop_leaves_a_mark_as_long_as_it_was_slanted() {
        let size = |way: [f32; 3]| {
            let mut film = Film::new();
            film.land([10.0 * PATCH as f32 * CELL + 0.3, 5.0 * PATCH as f32 * CELL + 0.3], way, 0.8, 0.0);
            let wet: Vec<usize> = (0..AREA).filter(|&n| film.patches[0].cells[n][0] as f32 * DEPTH_STEP > 0.1).collect();
            let span = |v: &dyn Fn(usize) -> usize| wet.iter().map(|&n| v(n)).max().unwrap() - wet.iter().map(|&n| v(n)).min().unwrap() + 1;
            (span(&|n| n % PATCH), span(&|n| n / PATCH))
        };
        let (x, y) = size([0.0, 0.0, -3.0]);
        // (Its rim is ragged.)
        assert!((3..=8).contains(&x) && x.abs_diff(y) <= 2, "{x} {y}");
        let (x, y) = size([4.0, 0.0, -1.5]);
        assert!(x as f32 > 1.6 * y as f32, "{x} {y}");
    }

    #[test]
    fn fresh_blood_lies_over_blood_that_has_set_and_beside_wet_blood() {
        let cells = |later: f32| {
            let mut film = Film::new();
            for now in [0.0, later] {
                film.land([0.7, 0.7], [0.0, 0.0, -1.0], 3.0, now);
            }
            assert!((film.volume() - 6.0).abs() < 0.05);
            film.depths().len()
        };
        assert!(cells(SETS + 10.0) < cells(1.0));
    }

    #[test]
    fn blood_off_the_grid_is_left_out() {
        let mut film = Film::new();
        film.land([-0.2, 3.0], [0.0, 0.0, -1.0], 1.0, 0.0);
        film.land([TILES as f32 * TILE + 0.1, 3.0], [0.0, 0.0, -1.0], 1.0, 0.0);
        film.land([0.001, 0.001], [0.0, 0.0, -1.0], 1.0, 0.0);
        assert!(film.bounds() == Some([0, 0, 1, 1]) && film.volume() < 1.01);
    }
}
