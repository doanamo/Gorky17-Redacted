//! film.rs: the blood on the ground, as a thin film of liquid (`Runtime/Blood.md`, "On the ground").
//!
//! A sheet of cells over the battle's grid holds how deep the blood is. What is wet flows by the
//! slope of its surface, slowed by the ground the more the thinner it is, so a puddle spreads,
//! runs together with the next one and into the ground's low places, and stops at a thin rim. It
//! dries where it stands. Only the patches of the sheet that have blood exist, and only those
//! that move are stepped. Depths are millimetres, ways metres a second, times seconds.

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

/// The deepest the picture of the sheet can say (`Patch::picture`), and its steps of time.
pub const DEEPEST: f32 = 12.0;
pub const TIME_STEP: f32 = 0.25;

/// How much blood slows on the ground (three times its viscosity, in mm² / s), and how soon it clots: after
/// that many seconds without fresh blood it is twice as thick, and thicker and thicker from then on.
const VISCOUS: f32 = 22.0;
const CLOTS: f32 = 2.0;
/// Blood that would flow no faster than this (m/s) stands still. Without it a puddle on uneven ground
/// creeps on for minutes, and is never at rest.
const CREEPS: f32 = 0.0016;
/// How deep it must stand before it wets dry ground beside it.
const WETS: f32 = 0.75;
/// The most of a cell's blood that goes through each of its sides in a step.
const SHARE: f32 = 0.22;
/// How deep a drop lies where it has just landed, and how much a slanted one is drawn out at most.
const LANDS: f32 = 1.3;
const LONGEST: f32 = 4.5;
/// How many ways a landing drop's rim runs out in.
const RAYS: usize = 11;
/// How much of a drop's own way it keeps, and how fast it bursts outward for each m/s of its fall.
const SLIDES: f32 = 0.30;
const BURSTS: f32 = 0.10;
/// A patch rests after this long without anything moving in it.
const RESTS: f32 = 0.4;
/// Blood older than this has set: fresh blood over it no longer carries it along.
const SETS: f32 = 18.0;

/// A square part of the sheet.
struct Patch {
    /// The patch's column and row.
    place: [usize; 2],
    /// Blood that can still flow, and blood that has set.
    liquid: Vec<f32>,
    set: Vec<f32>,
    /// How high the ground is (mm, around 0).
    bed: Vec<f32>,
    /// When each cell last got blood.
    wetted: Vec<f32>,
    /// The cells with blood that can flow: a bit for each, a number for each row.
    wet: [u64; PATCH],
    /// The way through each cell's right side and its lower one; empty at rest.
    ways: [Vec<f32>; 2],
    /// How much goes through these sides in this step (mm), where any does.
    flows: [Vec<(u16, f32)>; 2],
    /// When fresh blood last fell here or beside it.
    fed: f32,
    /// How long nothing has moved in it; None at rest.
    calm: Option<f32>,
    /// Changed since its picture was last taken.
    changed: bool,
}

pub struct Film {
    /// Where each of the sheet's patches is in `patches`, plus one; 0: it has no blood.
    index: Vec<u16>,
    patches: Vec<Patch>,
}

/// How the ground lies in the patch of a column and row: AREA heights (mm).
pub type Bed<'a> = &'a dyn Fn([usize; 2]) -> Vec<f32>;

/// A number from 0 to 1 for a cell, always the same.
fn speckle(x: usize, y: usize) -> f32 {
    let h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca6b);
    let h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    ((h ^ h >> 13) & 0xffff) as f32 / 65535.0
}

/// How well dry ground holds blood back at a cell, around 1: in patches of some ten cells and of three, so
/// that a puddle's rim runs out in tongues.
fn holds_back(x: usize, y: usize) -> f32 {
    let patches = |side: usize, from: usize| {
        let (i, j) = (x / side, y / side);
        let (s, t) = ((x % side) as f32 / side as f32, (y % side) as f32 / side as f32);
        let row = |j| speckle(i + from, j) * (1.0 - s) + speckle(i + 1 + from, j) * s;
        row(j) * (1.0 - t) + row(j + 1) * t
    };
    0.25 + 1.0 * patches(11, 5000) + 0.5 * patches(3, 9000)
}

impl Film {
    pub fn new() -> Film {
        Film { index: vec![0; PATCHES * PATCHES], patches: Vec::new() }
    }

    fn at(&self, [x, y]: [usize; 2]) -> Option<usize> {
        (x < PATCHES && y < PATCHES).then(|| self.index[y * PATCHES + x] as usize).filter(|&i| i > 0).map(|i| i - 1)
    }

    /// The patch at a column and row, made if need be, awake.
    fn wake(&mut self, place: [usize; 2], fed: f32, bed: Bed) -> Option<usize> {
        let i = match self.at(place) {
            Some(i) => i,
            None => {
                if place[0] >= PATCHES || place[1] >= PATCHES || self.patches.len() >= MOST {
                    return None;
                }
                let bed = bed(place);
                assert_eq!(bed.len(), AREA);
                self.patches.push(Patch {
                    place, liquid: vec![0.0; AREA], set: vec![0.0; AREA], bed, wetted: vec![0.0; AREA], wet: [0; PATCH], fed,
                    ways: Default::default(), flows: Default::default(), calm: None, changed: true,
                });
                self.index[place[1] * PATCHES + place[0]] = self.patches.len() as u16;
                self.patches.len() - 1
            }
        };
        let p = &mut self.patches[i];
        if p.calm.is_none() {
            p.ways = [vec![0.0; AREA], vec![0.0; AREA]];
        }
        p.fed = p.fed.max(fed);
        p.calm = Some(0.0);
        Some(i)
    }

    /// A drop of `volume` cm³ lands at `at` (metres from the grid's corner), flying `way`, at the time `now`.
    pub fn land(&mut self, at: [f32; 2], way: [f32; 3], volume: f32, now: f32, bed: Bed) {
        let middle = at.map(|v| v / CELL);
        if !middle.iter().all(|m| *m > 0.0 && *m < ACROSS as f32) || !(volume > 0.0) {
            return;
        }
        // As wide as its volume gives; a slanted drop leaves a long mark, as long over its width
        // as the slant tells (1 / sin of its angle to the ground).
        let along = way[0].hypot(way[1]);
        let falls = (-way[2]).max(0.05);
        let long = (along.hypot(falls) / falls).min(LONGEST).sqrt();
        let wide = ((volume * 1000.0 / (LANDS * std::f32::consts::PI)).sqrt() / 1000.0 / CELL).max(0.62);
        let (cos, sin) = if along > 1e-3 { (way[0] / along, way[1] / along) } else { (1.0, 0.0) };
        // (The weights fall to nothing at 1.45 of its radius.)
        let reach = [1.45 * wide * long, 1.45 * wide / long];
        // No mark is a round disc: its rim runs out further some ways than others, the more the
        // harder it fell.
        let ragged = (0.10 + 0.10 * falls).min(0.42);
        let [seed_x, seed_y] = middle.map(|m| (m * 16.0) as usize);
        let rim = |turn: f32| {
            let n = (turn / std::f32::consts::TAU + 0.5) * RAYS as f32;
            let ray = |i: usize| speckle(seed_x + 7 * (i % RAYS), seed_y);
            let (i, t) = (n as usize, n.fract());
            1.0 + ragged * (2.0 * (ray(i) * (1.0 - t) + ray(i + 1) * t) - 1.0)
        };
        let around = (1.42 * reach[0].max(reach[1])).ceil() as i32 + 1;
        let (cx, cy) = (middle[0] as i32, middle[1] as i32);
        let mut cells: Vec<([usize; 2], [f32; 2], f32)> = Vec::new();
        for y in (cy - around).max(0)..=(cy + around).min(ACROSS as i32 - 1) {
            for x in (cx - around).max(0)..=(cx + around).min(ACROSS as i32 - 1) {
                let off = [x as f32 + 0.5 - middle[0], y as f32 + 0.5 - middle[1]];
                let (a, b) = (off[0] * cos + off[1] * sin, off[1] * cos - off[0] * sin);
                let r = ((a / reach[0]).powi(2) + (b / reach[1]).powi(2)) / rim(b.atan2(a)).powi(2);
                if r < 1.0 {
                    cells.push(([x as usize, y as usize], off, (1.0 - r).powf(0.7)));
                }
            }
        }
        if cells.is_empty() {
            cells.push(([cx as usize, cy as usize], [0.0; 2], 1.0));
        }
        let all: f32 = cells.iter().map(|c| c.2).sum();
        // Millimetres in one cell for the whole drop.
        let deep = volume / (CELL * CELL * 1e4) * 10.0;
        for (cell, off, weight) in cells {
            let Some(i) = self.wake([cell[0] / PATCH, cell[1] / PATCH], now, bed) else { continue };
            let p = &mut self.patches[i];
            let n = cell[1] % PATCH * PATCH + cell[0] % PATCH;
            if p.liquid[n] > 0.0 && now - p.wetted[n] > SETS {
                p.set[n] += std::mem::take(&mut p.liquid[n]);
            }
            let more = deep * weight / all;
            let share = more / (more + p.liquid[n]);
            let far = off[0].hypot(off[1]).max(0.5);
            for k in 0..2 {
                let sent = SLIDES * way[k] + BURSTS * falls * off[k] / far;
                p.ways[k][n] += (sent - p.ways[k][n]) * share;
            }
            p.take(n, more, now);
        }
    }

    /// Whether anything still flows.
    pub fn flows(&self) -> bool {
        self.patches.iter().any(|p| p.calm.is_some())
    }

    /// `step` seconds further on.
    pub fn step(&mut self, step: f32, now: f32, bed: Bed) {
        // Blood about to cross a patch's side finds the next patch there.
        for i in 0..self.patches.len() {
            if self.patches[i].calm.is_none_or(|c| c > 0.0) {
                continue;
            }
            let p = &self.patches[i];
            let fed = p.fed;
            let deep = |from: usize, by: usize| (0..PATCH).any(|k| p.liquid[from + k * by] > 0.5 * WETS);
            let ([x, y], sides) = (p.place, [deep(0, PATCH), deep(PATCH - 1, PATCH), deep(0, 1), deep(AREA - PATCH, 1)]);
            let next = [[x.wrapping_sub(1), y], [x + 1, y], [x, y.wrapping_sub(1)], [x, y + 1]];
            for (place, _) in next.into_iter().zip(sides).filter(|s| s.1) {
                if self.at(place).is_none_or(|j| self.patches[j].calm.is_none()) {
                    self.wake(place, fed, bed);
                }
            }
        }
        let awake: Vec<usize> = (0..self.patches.len()).filter(|&i| self.patches[i].calm.is_some()).collect();
        for &i in &awake {
            let [x, y] = self.patches[i].place;
            // The first cells beyond the right side and the lower one: how high the ground is with
            // what has set on it, and the blood there. No patch there, or one at rest: a wall.
            let beyond = [[x + 1, y], [x, y + 1]].map(|place| {
                let p = &self.patches[self.at(place).filter(|&j| self.patches[j].calm.is_some())?];
                let by = if place[0] > x { PATCH } else { 1 };
                Some((0..PATCH).map(|k| (p.bed[k * by] + p.set[k * by], p.liquid[k * by])).collect::<Vec<_>>())
            });
            self.patches[i].press(step, now, &beyond);
        }
        // Each side's flow leaves one cell and enters the next, so no blood is lost.
        for &i in &awake {
            let [x, y] = self.patches[i].place;
            let mut out = [Vec::new(), Vec::new()];
            let most = self.patches[i].flow(now, &mut out);
            for (place, out) in [[x + 1, y], [x, y + 1]].into_iter().zip(&out) {
                if out.iter().all(|f| *f == 0.0) {
                    continue;
                }
                let by = if place[0] > x { PATCH } else { 1 };
                if let Some(j) = self.at(place) {
                    let p = &mut self.patches[j];
                    for (k, f) in out.iter().enumerate() {
                        p.take(k * by, *f, now);
                    }
                }
            }
            let p = &mut self.patches[i];
            p.calm = p.calm.map(|c| if most > 2e-4 { 0.0 } else { c + step });
            if p.calm.is_some_and(|c| c > RESTS) {
                p.calm = None;
                p.ways = Default::default();
            }
        }
    }

    /// The patches whose picture has changed: their columns and rows, and their cells as the renderer
    /// takes them, how deep (all of `DEEPEST`) and when last wetted (`TIME_STEP`), 16 bits each.
    pub fn pictures(&mut self) -> Vec<([usize; 2], Vec<[u16; 2]>)> {
        self.patches.iter_mut().filter_map(|p| std::mem::take(&mut p.changed).then(|| (p.place, p.picture()))).collect()
    }

    /// The columns and rows of the patches with blood: the first and the one past the last.
    pub fn bounds(&self) -> Option<[usize; 4]> {
        self.patches.iter().map(|p| p.place).map(|[x, y]| [x, y, x + 1, y + 1]).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
    }

    /// All the blood on the ground, in cm³.
    #[cfg(test)]
    fn volume(&self) -> f32 {
        self.patches.iter().flat_map(|p| p.liquid.iter().chain(&p.set)).sum::<f32>() / 10.0 * CELL * CELL * 1e4
    }
}

impl Patch {
    /// The way of the blood through each side, by the slope of its surface, and how much goes.
    fn press(&mut self, step: f32, now: f32, beyond: &[Option<Vec<(f32, f32)>>; 2]) {
        // Metres a second in a second for each mm from a cell to the next, and a step's share of a cell.
        let falls = 9.8 * 1e-3 / CELL;
        let goes = step / CELL;
        let viscous = VISCOUS * (1.0 + ((now - self.fed).max(0.0) / CLOTS).powi(2));
        let corner = self.place.map(|v| v * PATCH);
        for side in 0..2 {
            let by = [1, PATCH][side];
            let mut flows = std::mem::take(&mut self.flows[side]);
            flows.clear();
            for row in 0..PATCH {
                // The sides with blood on either hand; over the patch's own last ones the next patch's counts.
                let here = self.wet[row];
                let mut sides = match (side, row + 1 < PATCH) {
                    (0, _) => here | here >> 1 | 1 << (PATCH - 1),
                    (_, true) => here | self.wet[row + 1],
                    (_, false) => !0,
                };
                while sides != 0 {
                    let column = sides.trailing_zeros() as usize;
                    sides &= sides - 1;
                    let n = row * PATCH + column;
                    let (along, last) = if side == 0 { (row, column == PATCH - 1) } else { (column, row == PATCH - 1) };
                    let (ground, here) = (self.bed[n] + self.set[n], self.liquid[n]);
                    let (next_ground, there) = if last {
                        match &beyond[side] {
                            Some(b) => b[along],
                            None => continue,
                        }
                    } else {
                        (self.bed[n + by] + self.set[n + by], self.liquid[n + by])
                    };
                    if here <= 0.0 && there <= 0.0 {
                        self.ways[side][n] = 0.0;
                        continue;
                    }
                    let slope = (ground + here) - (next_ground + there);
                    let mut way = self.ways[side][n] + falls * step * slope;
                    let (from, to) = if way > 0.0 { (here, there) } else { (there, here) };
                    // The ground holds it, the more the thinner it lies.
                    let held = viscous / (from * from).max(1e-4);
                    way /= 1.0 + step * held;
                    // Dry ground is wetted only by blood that stands deep enough, here more, there less.
                    if to < 0.02 {
                        let (x, y) = (corner[0] + column + (side == 0 && way > 0.0) as usize, corner[1] + row + (side == 1 && way > 0.0) as usize);
                        if from < WETS * holds_back(x, y) {
                            way = 0.0;
                        }
                    }
                    if way.abs() < CREEPS && falls * slope.abs() < CREEPS * held {
                        way = 0.0;
                    }
                    self.ways[side][n] = way;
                    if way != 0.0 && from > 0.0 {
                        flows.push((n as u16, (way * goes).clamp(-SHARE, SHARE) * from));
                    }
                }
            }
            self.flows[side] = flows;
        }
    }

    /// Moves the blood within; what goes out through the right side and the lower one is put in `out`. The most that moved.
    fn flow(&mut self, now: f32, out: &mut [Vec<f32>; 2]) -> f32 {
        let mut most = 0.0f32;
        for side in 0..2 {
            let by = [1, PATCH][side];
            let flows = std::mem::take(&mut self.flows[side]);
            out[side] = vec![0.0; PATCH];
            for &(n, f) in &flows {
                let n = n as usize;
                most = most.max(f.abs());
                self.take(n, -f, now);
                let (column, row) = (n % PATCH, n / PATCH);
                match (side, column, row) {
                    (0, c, _) if c == PATCH - 1 => out[0][row] = f,
                    (1, _, r) if r == PATCH - 1 => out[1][column] = f,
                    _ => self.take(n + by, f, now),
                }
            }
            self.flows[side] = flows;
        }
        most
    }

    fn take(&mut self, n: usize, more: f32, now: f32) {
        self.liquid[n] = (self.liquid[n] + more).max(0.0);
        self.changed = true;
        if more > 0.0 {
            self.wet[n / PATCH] |= 1 << (n % PATCH);
            self.wetted[n] = now;
        }
    }

    fn picture(&self) -> Vec<[u16; 2]> {
        // A cell without blood takes its neighbours' time: blended with none, a fresh puddle had a dry rim.
        let time = |n: usize| {
            let (column, row) = (n % PATCH, n / PATCH);
            let around = |x: usize, y: usize| (x < PATCH && y < PATCH).then(|| self.wetted[y * PATCH + x]).unwrap_or(0.0);
            if self.liquid[n] + self.set[n] > 0.0 {
                return self.wetted[n];
            }
            (0..9).map(|k| around((column + k % 3).wrapping_sub(1), (row + k / 3).wrapping_sub(1))).fold(0.0, f32::max)
        };
        (0..AREA).map(|n| {
            let deep = (self.liquid[n] + self.set[n]) / DEEPEST;
            [(deep.min(1.0) * 65535.0).round() as u16, (time(n) / TIME_STEP).min(65535.0) as u16]
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::blood::STEP;

    fn flat(_: [usize; 2]) -> Vec<f32> {
        vec![0.0; AREA]
    }

    /// Steps a film to rest; how long that took.
    fn rest(film: &mut Film) -> f32 {
        let mut time = 0.0;
        while film.flows() {
            film.step(STEP, time, &flat);
            time += STEP;
            assert!(time < 30.0, "it comes to rest");
        }
        time
    }

    #[test]
    fn a_puddle_keeps_its_blood_spreads_and_rests() {
        // Right on the corner of four patches.
        let at = [40.0, 24.0].map(|n: f32| n * PATCH as f32 * CELL);
        let mut film = Film::new();
        for i in 0..60 {
            film.land([at[0] + 0.01 * (i % 5) as f32, at[1] + 0.01 * (i / 5 % 4) as f32], [0.2, 0.0, -3.0], 1.0, 0.0, &flat);
        }
        let deepest = |f: &Film| f.patches.iter().flat_map(|p| p.liquid.iter().copied()).fold(0.0, f32::max);
        let cells = |f: &Film| f.patches.iter().flat_map(|p| &p.liquid).filter(|&&l| l > 0.05).count();
        let before = (deepest(&film), cells(&film));
        assert!((film.volume() - 60.0).abs() < 0.1, "{}", film.volume());
        rest(&mut film);
        assert!((film.volume() - 60.0).abs() < 0.2, "{}", film.volume());
        assert!(deepest(&film) < 0.5 * before.0 && cells(&film) > before.1, "{before:?} {} {}", deepest(&film), cells(&film));
        assert_eq!(film.patches.len(), 4);
    }

    #[test]
    fn blood_on_uneven_ground_comes_to_rest_soon() {
        let uneven = |[column, row]: [usize; 2]| -> Vec<f32> { (0..AREA).map(|n| 1.3 * (speckle((column * PATCH + n % PATCH) / 3, (row * PATCH + n / PATCH) / 3) - 0.5)).collect() };
        let mut film = Film::new();
        for i in 0..200 {
            film.land([3.0 + 0.012 * (i % 17) as f32, 3.0 + 0.012 * (i / 17) as f32], [0.5, 0.0, -3.0], 1.2, 0.0, &uneven);
        }
        let mut time = 0.0;
        while film.flows() {
            film.step(STEP, time, &uneven);
            time += STEP;
            assert!(time < 20.0, "it comes to rest");
        }
        assert!((0.5..10.0).contains(&time), "{time} s");
        assert!((film.volume() - 240.0).abs() < 1.0, "{}", film.volume());
    }

    #[test]
    fn a_small_drop_stays_where_it_fell_as_long_as_it_was_slanted() {
        let size = |way: [f32; 3]| {
            let mut film = Film::new();
            film.land([10.0 * PATCH as f32 * CELL + 0.3, 5.0 * PATCH as f32 * CELL + 0.3], way, 0.8, 0.0, &flat);
            rest(&mut film);
            let wet: Vec<usize> = (0..AREA).filter(|&n| film.patches[0].liquid[n] > 0.1).collect();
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
    fn blood_that_has_set_is_not_carried_along() {
        let mut film = Film::new();
        let at = [0.7, 0.7];
        film.land(at, [0.0, 0.0, -1.0], 3.0, 0.0, &flat);
        rest(&mut film);
        film.land(at, [0.0, 0.0, -1.0], 3.0, SETS + 10.0, &flat);
        assert!(film.patches.iter().flat_map(|p| &p.set).sum::<f32>() > 0.0);
        assert!((film.volume() - 6.0).abs() < 0.05);
    }

    #[test]
    fn blood_off_the_grid_is_left_out() {
        let mut film = Film::new();
        film.land([-0.2, 3.0], [0.0, 0.0, -1.0], 1.0, 0.0, &flat);
        film.land([TILES as f32 * TILE + 0.1, 3.0], [0.0, 0.0, -1.0], 1.0, 0.0, &flat);
        film.land([0.001, 0.001], [0.0, 0.0, -1.0], 1.0, 0.0, &flat);
        rest(&mut film);
        assert!(film.bounds() == Some([0, 0, 1, 1]) && film.volume() < 1.01);
    }
}
