//! flow.rs: the wake of those who walk through the mist, and of blasts: a small fluid on the
//! ground around the view.
//!
//! **How** (`Runtime/Mist.md`, "The wake"): a grid of cells over the map's ground around the view
//! holds how the mist moves there beside its drift (a velocity), how far it has been carried from
//! where it would lie (which the shader bends its wisps by) and how much of it there is. A walking
//! character drags the mist at its feet along and pushes it out from under them; a blast throws it
//! outward. Each step the fluid carries itself and those along, and the mist goes where the flow
//! takes it: less where the flow parts, more where it meets, so a walker leaves a trench with
//! banks beside it. Most of that parting is taken out of the flow again (so what is pushed aside
//! also flows around and curls in behind), and all eases back to rest: the wake closes. The steps are of
//! one length whatever the frame rate, and a fluid at rest costs nothing.

use std::collections::HashMap;
use std::hash::Hash;

use super::Flow;

/// Map pixels a side of a cell, and the grid's cells across and down: the widest view and a
/// margin, as a wake reaches no further.
const CELL: f32 = 8.0;
const ACROSS: usize = 128;
const DOWN: usize = 80;
/// The fluid's step, seconds, and the most steps in a frame (a slower frame's wake falls behind).
const STEP: f32 = 1.0 / 60.0;
const STEPS: u32 = 4;
/// How far around a character's feet it moves the mist (map pixels across; a ground's circle is
/// flatter on the picture, by `flat`), how fast the mist there takes its speed (a second, at
/// walking pace and above), how fast it is pushed out from under the feet (map pixels a second),
/// and the pace that counts as walking (map pixels a second).
const FEET: f32 = 15.0;
const DRAG: f32 = 18.0;
const PUSH: f32 = 70.0;
/// How fast a walker shoves the mist out from under its feet into a ring around them (a second,
/// at walking pace and above).
const SHOVE: f32 = 20.0;
/// How much of how far the fluid moves is taken as the wisps' being carried: all of it bent the
/// mist's pattern so far that the wake read as a picture being distorted.
const CARRIED: f32 = 0.22;
const WALKING: f32 = 45.0;
/// A character moving faster than this was put elsewhere, not walking (map pixels a second).
const JUMP: f32 = 500.0;
/// How far a full blast throws the mist around it at once (map pixels), how fast it pushes it
/// outward after (map pixels a second), and how far it reaches.
const BLAST: f32 = 24.0;
const BLAST_PUSH: f32 = 320.0;
const BLAST_REACH: f32 = 46.0;
/// How much of the flow's parting and meeting is taken out of it each step: all would let no mist
/// be pushed aside, none would let it pile up without flowing around.
const LEVELS: f32 = 0.6;
/// How much of the flow's parting and meeting moves the mist's amount, and how much of a cell's
/// difference from those around it seeps away each step: in full, the flow closing in behind a
/// walker and the seeping filled its trail within two seconds, before anybody saw it.
const PARTS: f32 = 0.3;
const FOLLOWS: f32 = 0.15;
const SEEPS: f32 = 0.004;
/// The least and the most mist a place can hold, against 1 at rest.
const LEAST: f32 = 0.05;
const MOST: f32 = 2.4;
/// How long the fluid's own motion, what it carried and a trail's emptiness last (seconds, to a third).
const CALMS: f32 = 1.1;
const RETURNS: f32 = 2.2;
const FILLS: f32 = 7.0;
/// The rounds that keep the fluid from piling up, each step.
const ROUNDS: usize = 6;
/// The farthest the mist counts as carried (map pixels): the picture's range.
pub const REACH: f32 = 48.0;
/// Below these everywhere (map pixels a second, map pixels, a share), the fluid is at rest.
const STILL: [f32; 3] = [0.4, 0.15, 0.004];

#[derive(Clone, Copy)]
struct Body {
    at: [f32; 2],
    speed: [f32; 2],
    seen: u64,
}

/// The fluid; `Who` names those who walk through it.
pub struct Wake<Who> {
    /// The map's key the fluid is of, and the grid's corner on it, in cells.
    key: u64,
    corner: [i32; 2],
    /// How far the grid has gone with the mist's drift (map pixels): the cells go with the mist,
    /// so what they hold stays in them. Carried through the cells instead, a fraction of a cell a
    /// step, a trail was blurred away within two seconds.
    slip: [f32; 2],
    /// Per cell: the velocity (map pixels a second), how far the mist was carried (map pixels),
    /// and how much more of it there is than at rest (−1 none, 0 as at rest).
    fields: [Vec<f32>; 5],
    spare: Vec<f32>,
    pressure: Vec<f32>,
    piling: Vec<f32>,
    bodies: HashMap<Who, Body>,
    frames: u64,
    last: Option<f64>,
    owed: f32,
    moving: bool,
    picture: Flow,
}

const U: usize = 0;
const V: usize = 1;
const X: usize = 2;
const Y: usize = 3;
const EXTRA: usize = 4;

impl<Who: Copy + Eq + Hash> Wake<Who> {
    pub fn new(key: u64) -> Wake<Who> {
        let cells = ACROSS * DOWN;
        Wake {
            key,
            corner: [0; 2],
            slip: [0.0; 2],
            fields: std::array::from_fn(|_| vec![0.0; cells]),
            spare: vec![0.0; cells],
            pressure: vec![0.0; cells],
            piling: vec![0.0; cells],
            bodies: HashMap::new(),
            frames: 0,
            last: None,
            owed: 0.0,
            moving: false,
            picture: Flow { version: 0, width: ACROSS, height: DOWN, bytes: Vec::new() },
        }
    }

    pub fn key(&self) -> u64 {
        self.key
    }

    /// The grid's corner on the map and 1 / its size there (map pixels), for the shader.
    pub fn place(&self) -> [f32; 4] {
        [self.corner[0] as f32 * CELL + self.slip[0], self.corner[1] as f32 * CELL + self.slip[1], 1.0 / (ACROSS as f32 * CELL), 1.0 / (DOWN as f32 * CELL)]
    }

    /// A frame: the grid follows the view's `middle` (a map point), the fluid takes what moves
    /// (`feet`: who stands where on the map; `blasts`: where, and how strong, 0 to 1) and goes on
    /// by the time since the last frame, carried along by the mist's own drift (`wind`, map pixels
    /// a second). `flat`: how much shorter a length away from the camera is on the picture. Gives
    /// true while anything moves in it: its `picture` is then to be drawn with.
    pub fn frame(&mut self, middle: [f32; 2], seconds: f64, feet: &[(Who, [f32; 2])], blasts: &[([f32; 2], f32)], wind: [f32; 2], flat: f32) -> bool {
        let passed = self.last.map_or(0.0, |last| (seconds - last).clamp(0.0, 0.25)) as f32;
        self.last = Some(seconds);
        self.frames += 1;
        self.slip = [self.slip[0] + wind[0] * passed, self.slip[1] + wind[1] * passed];
        // Whole cells of it go to the corner: the grid lies as before, and the slip stays small.
        for k in 0..2 {
            let whole = (self.slip[k] / CELL).floor();
            self.slip[k] -= whole * CELL;
            self.corner[k] += whole as i32;
        }
        self.follow([middle[0] - self.slip[0], middle[1] - self.slip[1]]);
        // Who walks, and how fast: by where each stood a frame before.
        let mut walkers = Vec::new();
        for &(object, at) in feet {
            let before = self.bodies.get(&object).filter(|b| b.seen + 1 == self.frames).copied();
            let mut speed = [0.0; 2];
            if let (Some(b), true) = (before, passed > 0.0) {
                let now = [(at[0] - b.at[0]) / passed, (at[1] - b.at[1]) / passed];
                if now[0].hypot(now[1]) < JUMP {
                    // Eased over a tenth of a second: a step's own jerks are not the walk.
                    let k = 1.0 - (-passed / 0.1).exp();
                    speed = [b.speed[0] + (now[0] - b.speed[0]) * k, b.speed[1] + (now[1] - b.speed[1]) * k];
                }
            }
            if before.is_none() || passed > 0.0 {
                self.bodies.insert(object, Body { at, speed, seen: self.frames });
            } else if let Some(b) = self.bodies.get_mut(&object) {
                b.seen = self.frames;
            }
            if speed[0].hypot(speed[1]) > 2.0 {
                walkers.push((at, speed));
            }
        }
        if self.frames % 256 == 0 {
            let frames = self.frames;
            self.bodies.retain(|_, b| b.seen + 2 > frames);
        }
        for &(at, strength) in blasts {
            self.blast(at, strength, flat);
            self.moving = true;
        }
        if !self.moving && walkers.is_empty() {
            self.owed = 0.0;
            return false;
        }
        self.moving = true;
        self.owed += passed;
        let mut steps = 0;
        while self.owed >= STEP && steps < STEPS {
            self.owed -= STEP;
            steps += 1;
            self.step(&walkers, flat);
        }
        self.owed = self.owed.min(STEP);
        if steps > 0 {
            if walkers.is_empty() && self.still() {
                self.fields.iter_mut().for_each(|f| f.fill(0.0));
                self.pressure.fill(0.0);
                self.moving = false;
                return false;
            }
            self.paint();
        }
        !self.picture.bytes.is_empty()
    }

    /// The fluid's picture as last painted.
    pub fn picture(&self) -> &Flow {
        &self.picture
    }

    /// The grid's middle kept near the view's: moved by whole cells, what leaves it forgotten and
    /// what enters it at rest.
    fn follow(&mut self, middle: [f32; 2]) {
        let wanted = [(middle[0] / CELL).round() as i32 - ACROSS as i32 / 2, (middle[1] / CELL).round() as i32 - DOWN as i32 / 2];
        let by = [wanted[0] - self.corner[0], wanted[1] - self.corner[1]];
        if by == [0, 0] {
            return;
        }
        self.corner = wanted;
        if !self.moving {
            return;
        }
        for field in self.fields.iter_mut().chain([&mut self.pressure]) {
            self.spare.fill(0.0);
            for y in 0..DOWN as i32 {
                let from_y = y + by[1];
                if !(0..DOWN as i32).contains(&from_y) {
                    continue;
                }
                for x in 0..ACROSS as i32 {
                    let from_x = x + by[0];
                    if (0..ACROSS as i32).contains(&from_x) {
                        self.spare[y as usize * ACROSS + x as usize] = field[from_y as usize * ACROSS + from_x as usize];
                    }
                }
            }
            std::mem::swap(field, &mut self.spare);
        }
    }

    /// The cells within `reach` map pixels of the map point `at` (across; `flat` times that down
    /// the picture), each with its share (1 at the middle, falling to 0) and the way to it from
    /// the middle, as a length of 1 on the ground.
    fn around(&self, at: [f32; 2], reach: f32, flat: f32, mut each: impl FnMut(usize, f32, [f32; 2])) {
        let middle = [(at[0] - self.slip[0]) / CELL - self.corner[0] as f32 - 0.5, (at[1] - self.slip[1]) / CELL - self.corner[1] as f32 - 0.5];
        let (rx, ry) = (reach / CELL, reach * flat / CELL);
        let (x0, x1) = (((middle[0] - 2.0 * rx).floor() as i32).max(1), ((middle[0] + 2.0 * rx).ceil() as i32).min(ACROSS as i32 - 2));
        let (y0, y1) = (((middle[1] - 2.0 * ry).floor() as i32).max(1), ((middle[1] + 2.0 * ry).ceil() as i32).min(DOWN as i32 - 2));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let away = [(x as f32 - middle[0]) / rx, (y as f32 - middle[1]) / ry];
                let far = away[0] * away[0] + away[1] * away[1];
                if far < 4.0 {
                    let length = far.sqrt().max(1e-3);
                    each(y as usize * ACROSS + x as usize, (-far).exp(), [away[0] / length, away[1] / length]);
                }
            }
        }
    }

    fn blast(&mut self, at: [f32; 2], strength: f32, flat: f32) {
        let mut pushes = Vec::new();
        self.around(at, BLAST_REACH, flat, |i, share, way| pushes.push((i, share, way)));
        for (i, share, way) in pushes {
            // Farthest a little out from the middle, where it has a way to go.
            let thrown = BLAST * strength * share * (1.0 - share) * 4.0;
            self.fields[X][i] = (self.fields[X][i] + way[0] * thrown).clamp(-REACH, REACH);
            self.fields[Y][i] = (self.fields[Y][i] + way[1] * thrown * flat).clamp(-REACH, REACH);
            let push = BLAST_PUSH * strength * share * (1.0 - share) * 4.0;
            self.fields[U][i] += way[0] * push;
            self.fields[V][i] += way[1] * push * flat;
        }
    }

    fn step(&mut self, walkers: &[([f32; 2], [f32; 2])], flat: f32) {
        // Those who walk take the mist at their feet along and push it out from under them.
        for &(at, speed) in walkers {
            let pace = (speed[0].hypot(speed[1] / flat) / WALKING).min(1.0);
            let drag = 1.0 - (-STEP * DRAG * pace).exp();
            let mut cells = Vec::new();
            self.around(at, FEET, flat, |i, share, way| cells.push((i, share, way)));
            // The mist under the feet is shoved aside: what is taken from there is laid in a ring
            // around, so none is lost, and the walker leaves a trench with banks.
            let shove = 1.0 - (-STEP * SHOVE * pace).exp();
            let (mut taken, mut ring) = (0.0, 0.0);
            // Beside the walker's way and ahead, hardly behind: there the trench would fill at once.
            let pace_on_ground = speed[0].hypot(speed[1] / flat).max(1e-3);
            let heading = [speed[0] / pace_on_ground, speed[1] / flat / pace_on_ground];
            let bank = |share: f32, way: [f32; 2]| {
                let behind = (-(way[0] * heading[0] + way[1] * heading[1])).max(0.0);
                bank(share) * (1.0 - 0.92 * behind * behind)
            };
            for &(i, share, way) in &cells {
                // Along with the walker, and out from under its feet: fastest a little out from them.
                let out = PUSH * pace * share * (1.0 - share) * 4.0;
                self.fields[U][i] += (speed[0] + way[0] * out - self.fields[U][i]) * drag * share;
                self.fields[V][i] += (speed[1] + way[1] * out * flat - self.fields[V][i]) * drag * share;
                let take = (1.0 + self.fields[EXTRA][i] - LEAST).max(0.0) * shove * share;
                self.fields[EXTRA][i] -= take;
                taken += take;
                ring += bank(share, way);
            }
            for &(i, share, way) in &cells {
                self.fields[EXTRA][i] = (self.fields[EXTRA][i] + taken * bank(share, way) / ring.max(1e-6)).min(MOST - 1.0);
            }
        }
        self.part();
        self.level();
        // Everything goes where the fluid takes it: each cell's values come from where its mist was
        // a step ago. (The drift moves the grid itself, `slip`.)
        let (u, v) = (self.fields[U].clone(), self.fields[V].clone());
        for field in 0..5 {
            for y in 1..DOWN - 1 {
                for x in 1..ACROSS - 1 {
                    let i = y * ACROSS + x;
                    // The mist's amount goes with the flow only a little: dragged along in full, the
                    // mist behind a walker followed it into its trail and filled it within a second.
                    let with = if field == EXTRA { FOLLOWS } else { 1.0 };
                    let from = [x as f32 - with * u[i] * STEP / CELL, y as f32 - with * v[i] * STEP / CELL];
                    self.spare[i] = sample(&self.fields[field], from);
                }
            }
            std::mem::swap(&mut self.fields[field], &mut self.spare);
        }
        // What moves carries the mist with it, and all eases back.
        let (calm, back, fill) = ((-STEP / CALMS).exp(), (-STEP / RETURNS).exp(), (-STEP / FILLS).exp());
        for i in 0..ACROSS * DOWN {
            let (x, y) = (i % ACROSS, i / ACROSS);
            // At rest along the grid's edge, so the mist beyond it is as without a wake.
            let edge = (x.min(ACROSS - 1 - x).min(y).min(DOWN - 1 - y) as f32 / 6.0).min(1.0);
            self.fields[X][i] = ((self.fields[X][i] + CARRIED * self.fields[U][i] * STEP) * back * edge).clamp(-REACH, REACH);
            self.fields[Y][i] = ((self.fields[Y][i] + CARRIED * self.fields[V][i] * STEP) * back * edge).clamp(-REACH, REACH);
            self.fields[U][i] *= calm * edge;
            self.fields[V][i] *= calm * edge;
            self.fields[EXTRA][i] = (self.fields[EXTRA][i] * fill * edge).clamp(LEAST - 1.0, MOST - 1.0);
        }
    }

    /// The mist goes where the flow takes it: less of it where the flow parts, more where it meets
    /// (as much as flows in and out of each cell in a step), and evened out a little with the cells
    /// around, so no cell stands out.
    fn part(&mut self) {
        let [u, v, _, _, extra] = &mut self.fields;
        for y in 1..DOWN - 1 {
            for x in 1..ACROSS - 1 {
                let i = y * ACROSS + x;
                let parting = (u[i + 1] - u[i - 1] + v[i + ACROSS] - v[i - ACROSS]) / (2.0 * CELL);
                let around = 0.25 * (extra[i - 1] + extra[i + 1] + extra[i - ACROSS] + extra[i + ACROSS]);
                self.spare[i] = (extra[i] + SEEPS * (around - extra[i]) - (1.0 + extra[i]) * (PARTS * parting * STEP).clamp(-0.5, 0.5)).clamp(LEAST - 1.0, MOST - 1.0);
            }
        }
        for y in 1..DOWN - 1 {
            let row = y * ACROSS + 1..(y + 1) * ACROSS - 1;
            extra[row.clone()].copy_from_slice(&self.spare[row]);
        }
    }

    /// Most of the flow's parting and meeting taken out of it (`LEVELS`): what flows into a cell
    /// flows out of it, so mist pushed aside goes around and closes in behind. The pressure of the
    /// step before is where the rounds start.
    fn level(&mut self) {
        let [u, v, ..] = &mut self.fields;
        for y in 1..DOWN - 1 {
            for x in 1..ACROSS - 1 {
                let i = y * ACROSS + x;
                self.piling[i] = 0.5 * (u[i + 1] - u[i - 1] + v[i + ACROSS] - v[i - ACROSS]);
            }
        }
        for _ in 0..ROUNDS {
            for y in 1..DOWN - 1 {
                for x in 1..ACROSS - 1 {
                    let i = y * ACROSS + x;
                    let p = &self.pressure;
                    self.spare[i] = 0.25 * (p[i - 1] + p[i + 1] + p[i - ACROSS] + p[i + ACROSS] - self.piling[i]);
                }
            }
            std::mem::swap(&mut self.pressure, &mut self.spare);
        }
        let p = &self.pressure;
        for y in 1..DOWN - 1 {
            for x in 1..ACROSS - 1 {
                let i = y * ACROSS + x;
                u[i] -= LEVELS * 0.5 * (p[i + 1] - p[i - 1]);
                v[i] -= LEVELS * 0.5 * (p[i + ACROSS] - p[i - ACROSS]);
            }
        }
    }

    fn still(&self) -> bool {
        let most = |f: &[f32]| f.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        most(&self.fields[U]).max(most(&self.fields[V])) < STILL[0] && most(&self.fields[X]).max(most(&self.fields[Y])) < STILL[1] && most(&self.fields[EXTRA]) < STILL[2]
    }

    /// The picture for the GPU: per cell how far the mist was carried (each way 0.5 for none, 0 and
    /// 1 for `REACH` either way), two fifths of how much of it there is (0.4 at rest), and 0, 16 bits each.
    fn paint(&mut self) {
        let bytes = &mut self.picture.bytes;
        bytes.resize(ACROSS * DOWN * 8, 0);
        let short = |v: f32| ((v.clamp(0.0, 1.0) * 65535.0) as u16).to_le_bytes();
        let [_, _, x, y, extra] = &self.fields;
        for (i, texel) in bytes.chunks_exact_mut(8).enumerate() {
            texel[0..2].copy_from_slice(&short(0.5 + 0.5 * x[i] / REACH));
            texel[2..4].copy_from_slice(&short(0.5 + 0.5 * y[i] / REACH));
            texel[4..6].copy_from_slice(&short(0.4 * (1.0 + extra[i])));
        }
        self.picture.version += 1;
    }
}

/// How much of the mist shoved from under a walker's feet a cell takes, by its share of the feet's
/// reach: most a little outside them.
fn bank(share: f32) -> f32 {
    // `share` is exp(−far²) of the cell's distance in reaches: the ring lies at 1.3 of them.
    let far = (-share.max(1e-6).ln()).sqrt();
    (-(far - 1.3) * (far - 1.3) / 0.12).exp()
}

/// A field's value at a place between cells.
fn sample(field: &[f32], at: [f32; 2]) -> f32 {
    let x = at[0].clamp(0.0, (ACROSS - 1) as f32 - 1e-3);
    let y = at[1].clamp(0.0, (DOWN - 1) as f32 - 1e-3);
    let (x0, y0) = (x as usize, y as usize);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let i = y0 * ACROSS + x0;
    let (top, bottom) = (field[i] + (field[i + 1] - field[i]) * fx, field[i + ACROSS] + (field[i + ACROSS + 1] - field[i + ACROSS]) * fx);
    top + (bottom - top) * fy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_leaves_a_wake_that_closes() {
        let mut wake = Wake::new(1);
        let middle = [512.0, 320.0];
        let who = 1u32;
        assert!(!wake.frame(middle, 0.0, &[(who, [400.0, 320.0])], &[], [0.0; 2], 0.5));
        // Walking to the right at 60 map pixels a second, for two seconds.
        let mut time = 0.0;
        for i in 1..=120 {
            time = i as f64 / 60.0;
            wake.frame(middle, time, &[(who, [400.0 + time as f32 * 60.0, 320.0])], &[], [0.0; 2], 0.5);
        }
        let cell = |at: [f32; 2]| ((at[1] / CELL) as usize - wake.corner[1] as usize) * ACROSS + (at[0] / CELL) as usize - wake.corner[0] as usize;
        let behind = cell([500.0, 320.0]);
        // Behind the walker the mist was carried along its way and there is less of it, beside its
        // way more: a trench with banks. Far off nothing.
        assert!(wake.fields[X][behind] > 1.0 && wake.fields[EXTRA][behind] < -0.3, "{} {}", wake.fields[X][behind], wake.fields[EXTRA][behind]);
        let beside = (-6..=6).map(|k| wake.fields[EXTRA][(behind as i32 + k * ACROSS as i32) as usize]).fold(f32::MIN, f32::max);
        assert!(beside > 0.1, "{beside}");
        let far = cell([500.0, 120.0]);
        assert!(wake.fields[X][far].abs() < 1.5 && wake.fields[EXTRA][far].abs() < 0.01, "{}", wake.fields[X][far]);
        // Standing still, it all comes to rest and the picture goes.
        let mut rests = false;
        for i in 1..=3600 {
            rests = !wake.frame(middle, time + i as f64 / 60.0, &[(who, [520.0, 320.0])], &[], [0.0; 2], 0.5);
            if rests {
                break;
            }
        }
        assert!(rests && wake.fields[X].iter().all(|v| *v == 0.0));
    }

    #[test]
    fn the_same_wake_at_any_frame_rate() {
        let run = |rate: f64| {
            let mut wake = Wake::new(1);
            let who = 1u32;
            let frames = (2.0 * rate) as usize;
            for i in 0..=frames {
                let time = i as f64 / rate;
                wake.frame([512.0, 320.0], time, &[(who, [400.0 + time as f32 * 60.0, 320.0])], &[], [0.0; 2], 0.5);
            }
            let i = (40 * ACROSS) + 64;
            (wake.fields[X][i - 3], wake.fields[EXTRA][i - 3])
        };
        let (slow, fast) = (run(30.0), run(120.0));
        assert!((slow.0 - fast.0).abs() < 0.25 * fast.0.abs().max(1.0) && (slow.1 - fast.1).abs() < 0.1, "{slow:?} {fast:?}");
    }

    #[test]
    fn a_blast_throws_the_mist_outward() {
        let mut wake = Wake::<u32>::new(1);
        wake.frame([512.0, 320.0], 0.0, &[], &[], [0.0; 2], 1.0);
        for i in 1..=12 {
            let blasts = if i == 1 { vec![([512.0, 320.0], 1.0)] } else { Vec::new() };
            wake.frame([512.0, 320.0], i as f64 / 60.0, &[], &blasts, [0.0; 2], 1.0);
        }
        let i = 40 * ACROSS + 64;
        assert!(wake.fields[X][i + 4] > 0.5 && wake.fields[X][i - 4] < -0.5 && wake.fields[Y][i + 4 * ACROSS] > 0.5, "{} {}", wake.fields[X][i + 4], wake.fields[X][i - 4]);
        assert!(wake.fields[EXTRA][i] < -0.04, "{}", wake.fields[EXTRA][i]);
    }
}
