//! air.rs: the air of a small room, stirred by those who walk through it: what carries the
//! floating dust (dust.rs).
//!
//! **How** (`Runtime/Dust.md`, "The air"): the flow over the room's floor, seen from above, on a
//! grid of cells around whoever walks. A walking body takes the air at its place along; the flow
//! keeps its volume (what flows into a cell flows out of it), so the air ahead gives way to both
//! sides and closes in behind. With each step a whirl comes off the walker's side, left and right
//! by turns; they carry each other along, drift and die down. The air goes around the scenery. Air at rest costs nothing: only the cells around what moves are stepped.
//!
//! Lengths are in cells and speeds in cells a second; `CELL` says how large a cell is.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// A cell's side in body heights (some 12 cm), and the grid's cells a side.
pub const CELL: f32 = 0.07;
const N: usize = 112;
/// The step (seconds) and the most steps in a frame: a slower frame's air falls behind. The specks
/// are carried every frame, so they move smoothly between the steps.
const STEP: f32 = 1.0 / 30.0;
const STEPS: u32 = 3;
/// A body's radius, how much of its pace the air at its place takes (it slips past the sides and
/// over the shoulders too) and how fast (a second).
const BODY: f32 = 1.9;
const TAKEN: f32 = 0.5;
const TAKES: f32 = 18.0;
/// How far one step takes a walker, and how much of the pace the shoulders and arms swing to the
/// side with it, left and right by turns: without that the wake was a jet as straight as a rule.
const STRIDE: f32 = 8.0;
const SWINGS: f32 = 0.45;
/// How fast a body's own pace is followed (seconds): the game's walkers start and stop at once.
const SETS_OFF: f32 = 0.12;
/// A body faster than this was put elsewhere, and does not walk.
const JUMP: f32 = 90.0;
/// How long the flow lasts (seconds, to a third).
const CALMS: f32 = 4.0;
/// The whirl each step lets go from the walker's side: how fast it turns at its fastest (a share of
/// the pace), how far from its middle that is, how far beside the walker's way it is let go, and
/// how long it takes to grow (seconds).
const WHIRLS: f32 = 1.5;
const WIDE: f32 = 3.0;
const BESIDE: f32 = 3.0;
const GROWS: f32 = 0.3;
/// Slower air than this is at rest.
const STILL: f32 = 0.3;
/// How far around what moves the air is stepped, and how far off the grid's middle the walkers
/// may come before it follows them.
const AROUND: usize = 5;
const OFF: i32 = 20;
/// The rounds of making the flow keep its volume, and their overstep.
const ROUNDS: usize = 10;
const OVERSTEP: f32 = 1.6;

/// Cells from x0, y0 to x1, y1, those included.
type Cells = [usize; 4];

#[derive(Clone, Copy)]
struct Body {
    at: [f32; 2],
    speed: [f32; 2],
    /// How far it has walked.
    walked: f32,
}

/// A whirl being let go: where, how fast it is to turn (left or right by its sign) and for how much
/// longer it grows.
struct Shed {
    at: [f32; 2],
    turns: f32,
    left: f32,
}

pub struct Air<Who> {
    /// The room's cell the grid's first one is.
    origin: [i32; 2],
    /// The flow across at each cell's left side, and along at its upper side.
    u: Vec<f32>,
    v: Vec<f32>,
    /// What evens the flow out; kept, as the next step's is much the same.
    pressure: Vec<f32>,
    solid: Vec<bool>,
    spare: [Vec<f32>; 2],
    /// The room's cells the scenery stands in.
    walls: HashSet<[i32; 2]>,
    moving: Option<Cells>,
    bodies: HashMap<Who, Body>,
    shed: Vec<Shed>,
    /// When the last frame was, and the time not stepped yet.
    last: Option<f64>,
    left: f32,
}

impl<Who: Copy + Eq + Hash> Air<Who> {
    pub fn new() -> Air<Who> {
        let field = || vec![0.0; N * N];
        Air {
            origin: [0; 2],
            u: field(),
            v: field(),
            pressure: field(),
            solid: vec![false; N * N],
            spare: [field(), field()],
            walls: HashSet::new(),
            moving: None,
            bodies: HashMap::new(),
            shed: Vec::new(),
            last: None,
            left: 0.0,
        }
    }

    /// The scenery stands in these cells of the room too.
    pub fn stand(&mut self, cells: impl IntoIterator<Item = [i32; 2]>) {
        self.walls.extend(cells);
        self.set_solid();
    }

    /// Nothing stands in the room any more.
    pub fn clear(&mut self) {
        self.walls.clear();
        self.set_solid();
    }

    fn set_solid(&mut self) {
        self.solid.fill(false);
        for wall in &self.walls {
            let [x, y]: [i32; 2] = std::array::from_fn(|k| wall[k] - self.origin[k]);
            if (0..N as i32).contains(&x) && (0..N as i32).contains(&y) {
                self.solid[y as usize * N + x as usize] = true;
            }
        }
    }

    /// The air at `seconds`, with these bodies in the room (their places in cells).
    pub fn frame(&mut self, seconds: f64, here: &[(Who, [f32; 2])]) {
        let passed = (seconds - self.last.unwrap_or(seconds)) as f32;
        if self.last.is_some() && passed <= 0.0 {
            return;
        }
        self.last = Some(seconds);
        let before = std::mem::take(&mut self.bodies);
        // From where to where each goes in this frame.
        let mut ways = Vec::new();
        for &(who, at) in here {
            let mut body = before.get(&who).copied().unwrap_or(Body { at, speed: [0.0; 2], walked: 0.0 });
            if passed > 0.0 {
                let pace: [f32; 2] = std::array::from_fn(|k| (at[k] - body.at[k]) / passed);
                // Put elsewhere, or seen again after another screen.
                let jumped = pace[0].hypot(pace[1]) > JUMP || passed > 0.5;
                let follow = 1.0 - (-passed / SETS_OFF).exp();
                body.speed = if jumped { [0.0; 2] } else { std::array::from_fn(|k| body.speed[k] + (pace[k] - body.speed[k]) * follow) };
                let pace = body.speed[0].hypot(body.speed[1]);
                let side = if body.walked < STRIDE { 1.0 } else { -1.0 };
                let walked = body.walked + pace * passed;
                if (walked >= STRIDE && side > 0.0) || walked >= 2.0 * STRIDE {
                    // A step is done: its side lets a whirl go, which turns so that the air between
                    // the two sides' whirls follows the walker.
                    let way = body.speed.map(|v| v / pace.max(1e-3));
                    let at = [at[0] - side * BESIDE * way[1], at[1] + side * BESIDE * way[0]];
                    self.shed.push(Shed { at, turns: side * WHIRLS * pace, left: GROWS });
                }
                body.walked = walked % (2.0 * STRIDE);
                let swing = SWINGS * (body.walked / STRIDE * std::f32::consts::PI).sin();
                let speed = [body.speed[0] - swing * body.speed[1], body.speed[1] + swing * body.speed[0]];
                ways.push((if jumped { at } else { body.at }, at, speed));
            }
            body.at = at;
            self.bodies.insert(who, body);
        }
        ways.retain(|w| w.2[0].hypot(w.2[1]) > 0.5);
        if ways.is_empty() && self.moving.is_none() && self.shed.is_empty() {
            self.left = 0.0;
            return;
        }
        self.follow(&ways);
        self.left = (self.left + passed).min(STEPS as f32 * STEP);
        let steps = (self.left / STEP) as u32;
        for step in 0..steps {
            let share = (step + 1) as f32 / steps as f32;
            let now: Vec<_> = ways.iter().map(|w| (std::array::from_fn(|k| w.0[k] + (w.1[k] - w.0[k]) * share), w.2)).collect();
            self.step(&now);
        }
        self.left -= steps as f32 * STEP;
    }

    /// The flow at a place of the room, cells a second.
    pub fn at(&self, at: [f32; 2]) -> [f32; 2] {
        let Some([x0, y0, x1, y1]) = self.moving else { return [0.0; 2] };
        let (x, y) = (at[0] - self.origin[0] as f32, at[1] - self.origin[1] as f32);
        if x < x0 as f32 || y < y0 as f32 || x > (x1 + 1) as f32 || y > (y1 + 1) as f32 {
            return [0.0; 2];
        }
        [linear(&self.u, x, y - 0.5), linear(&self.v, x - 0.5, y)]
    }

    /// The grid moves on with the walkers, by whole cells.
    fn follow(&mut self, ways: &[([f32; 2], [f32; 2], [f32; 2])]) {
        if ways.is_empty() {
            return;
        }
        let middle: [f32; 2] = std::array::from_fn(|k| ways.iter().map(|w| w.1[k]).sum::<f32>() / ways.len() as f32);
        let by: [i32; 2] = std::array::from_fn(|k| middle[k].floor() as i32 - N as i32 / 2 - self.origin[k]);
        if by[0].abs() <= OFF && by[1].abs() <= OFF {
            return;
        }
        for field in [&mut self.u, &mut self.v, &mut self.pressure] {
            let from = std::mem::replace(field, vec![0.0; N * N]);
            for y in 1..N as i32 - 1 {
                for x in 1..N as i32 - 1 {
                    let (fx, fy) = (x + by[0], y + by[1]);
                    if (1..N as i32 - 1).contains(&fx) && (1..N as i32 - 1).contains(&fy) {
                        field[(y * N as i32 + x) as usize] = from[(fy * N as i32 + fx) as usize];
                    }
                }
            }
        }
        (0..2).for_each(|k| self.origin[k] += by[k]);
        self.set_solid();
        self.find_moving(whole());
    }

    fn step(&mut self, bodies: &[([f32; 2], [f32; 2])]) {
        let takes = 1.0 - (-STEP * TAKES).exp();
        let mut cells = self.moving;
        for &(at, speed) in bodies {
            let (x, y) = (at[0] - self.origin[0] as f32, at[1] - self.origin[1] as f32);
            let reach = BODY + 1.0;
            if x < reach + 2.0 || y < reach + 2.0 || x > N as f32 - reach - 3.0 || y > N as f32 - reach - 3.0 {
                continue; // beyond the grid: far from the others
            }
            let around = [(x - reach) as usize, (y - reach) as usize, (x + reach) as usize + 1, (y + reach) as usize + 1];
            for cy in around[1]..=around[3] {
                for cx in around[0]..=around[2] {
                    let i = cy * N + cx;
                    let (fx, fy) = (cx as f32, cy as f32);
                    if self.solid[i] && (fx + 0.5 - x).hypot(fy + 0.5 - y) < BODY {
                        // Who stands here shows that nothing else does.
                        self.solid[i] = false;
                        self.walls.remove(&[self.origin[0] + cx as i32, self.origin[1] + cy as i32]);
                    }
                    let share = |dx: f32, dy: f32| (BODY + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0) * takes;
                    self.u[i] += (TAKEN * speed[0] - self.u[i]) * share(fx - x, fy + 0.5 - y);
                    self.v[i] += (TAKEN * speed[1] - self.v[i]) * share(fx + 0.5 - x, fy - y);
                }
            }
            cells = Some(cells.map_or(around, |c| join(c, around)));
        }
        let mut shed = std::mem::take(&mut self.shed);
        for whirl in &mut shed {
            let around = self.grow(whirl);
            cells = Some(cells.map_or(around, |c| join(c, around)));
            whirl.left -= STEP;
        }
        shed.retain(|w| w.left > 1e-3);
        self.shed = shed;
        let Some(cells) = cells else { return };
        let cells = grown(cells, AROUND);
        self.level(cells);
        self.carry(cells);
        self.find_moving(cells);
    }

    /// Whether nothing stands on the straight way between two places of the grid.
    fn open_way(&self, from: [f32; 2], to: [f32; 2]) -> bool {
        let steps = ((to[0] - from[0]).abs().max((to[1] - from[1]).abs()) * 1.5).ceil().max(1.0);
        (0..=steps as usize).all(|i| {
            let [x, y]: [f32; 2] = std::array::from_fn(|k| from[k] + (to[k] - from[k]) * i as f32 / steps);
            x < 0.0 || y < 0.0 || x >= N as f32 || y >= N as f32 || !self.solid[y as usize * N + x as usize]
        })
    }

    /// A whirl let go from a walker's side grows where it was let go, but not through the scenery.
    fn grow(&mut self, shed: &Shed) -> Cells {
        let (x, y) = (shed.at[0] - self.origin[0] as f32, shed.at[1] - self.origin[1] as f32);
        let reach = 2.5 * WIDE;
        let w = whole();
        let cell = |v: f32, k: usize| (v.max(0.0) as usize).clamp(w[k], w[k + 2]);
        let around = [cell(x - reach, 0), cell(y - reach, 1), cell(x + reach, 0), cell(y + reach, 1)];
        // It turns as a wheel in its middle, the fastest at `WIDE` from it, and dies away beyond.
        let by = |dx: f32, dy: f32| shed.turns * STEP / GROWS / WIDE * (0.5 - 0.5 * (dx * dx + dy * dy) / (WIDE * WIDE)).exp();
        for cy in around[1]..=around[3] {
            for cx in around[0]..=around[2] {
                let i = cy * N + cx;
                if !self.open_way([x, y], [cx as f32 + 0.5, cy as f32 + 0.5]) {
                    continue;
                }
                let (dx, dy) = (cx as f32 - x, cy as f32 - y);
                self.u[i] -= (dy + 0.5) * by(dx, dy + 0.5);
                self.v[i] += (dx + 0.5) * by(dx + 0.5, dy);
            }
        }
        around
    }

    /// The flow keeps its volume, and nothing flows into the scenery.
    fn level(&mut self, [x0, y0, x1, y1]: Cells) {
        let (u, v, p, solid) = (&mut self.u, &mut self.v, &mut self.pressure, &self.solid);
        for y in y0..=y1 + 1 {
            for x in x0..=x1 + 1 {
                let i = y * N + x;
                if solid[i] || solid[i - 1] {
                    u[i] = 0.0;
                }
                if solid[i] || solid[i - N] {
                    v[i] = 0.0;
                }
            }
        }
        // Beyond these cells the air gives way freely.
        for x in x0 - 1..=x1 + 1 {
            (p[(y0 - 1) * N + x], p[(y1 + 1) * N + x]) = (0.0, 0.0);
        }
        for y in y0 - 1..=y1 + 1 {
            (p[y * N + x0 - 1], p[y * N + x1 + 1]) = (0.0, 0.0);
        }
        // What piles up in each cell, and its share of what the cells around it have: a quarter in
        // the open, more beside the scenery, none in it.
        let [piling, share] = &mut self.spare;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let i = y * N + x;
                let open = [i - 1, i + 1, i - N, i + N].iter().filter(|&&n| !solid[n]).count();
                share[i] = if solid[i] || open == 0 { 0.0 } else { 1.0 / open as f32 };
                piling[i] = u[i + 1] - u[i] + v[i + N] - v[i];
            }
        }
        for _ in 0..ROUNDS {
            for y in y0..=y1 {
                // Whole rows at a time, which spares the bounds checks.
                let (before, rest) = p.split_at_mut(y * N);
                let (row, after) = rest.split_at_mut(N);
                let (above, below) = (&before[(y - 1) * N..][..N], &after[..N]);
                let (piling, share, solid) = (&piling[y * N..][..N], &share[y * N..][..N], &solid[(y - 1) * N..][..3 * N]);
                let mut left = row[x0 - 1];
                for x in x0..=x1 {
                    if share[x] == 0.25 {
                        left = row[x] + OVERSTEP * (0.25 * (left + row[x + 1] + above[x] + below[x] - piling[x]) - row[x]);
                        row[x] = left;
                    } else {
                        if share[x] > 0.0 {
                            let from = |at: usize, value: f32| if solid[at] { 0.0 } else { value };
                            let sum = from(N + x - 1, left) + from(N + x + 1, row[x + 1]) + from(x, above[x]) + from(2 * N + x, below[x]);
                            row[x] += OVERSTEP * (share[x] * (sum - piling[x]) - row[x]);
                        }
                        left = row[x];
                    }
                }
            }
        }
        for y in y0..=y1 + 1 {
            for x in x0..=x1 + 1 {
                let i = y * N + x;
                if y <= y1 && !solid[i] && !solid[i - 1] {
                    u[i] -= p[i] - p[i - 1];
                }
                if x <= x1 && !solid[i] && !solid[i - N] {
                    v[i] -= p[i] - p[i - N];
                }
            }
        }
    }

    /// The flow carries itself along and calms.
    fn carry(&mut self, [x0, y0, x1, y1]: Cells) {
        let calm = (-STEP / CALMS).exp();
        let (u, v) = (&self.u, &self.v);
        let [new_u, new_v] = &mut self.spare;
        for y in y0..=y1 + 1 {
            for x in x0..=x1 + 1 {
                let i = y * N + x;
                let across = 0.25 * (v[i] + v[i - 1] + v[i + N] + v[i + N - 1]);
                new_u[i] = calm * cubic(u, x as f32 - u[i] * STEP, y as f32 - across * STEP);
                let along = 0.25 * (u[i] + u[i + 1] + u[i - N] + u[i - N + 1]);
                new_v[i] = calm * cubic(v, x as f32 - along * STEP, y as f32 - v[i] * STEP);
            }
        }
        for y in y0..=y1 + 1 {
            let row = y * N + x0..=y * N + x1 + 1;
            self.u[row.clone()].copy_from_slice(&self.spare[0][row.clone()]);
            self.v[row.clone()].copy_from_slice(&self.spare[1][row]);
        }
    }

    /// Of these cells the ones that move; the others come to rest.
    fn find_moving(&mut self, [x0, y0, x1, y1]: Cells) {
        let mut found: Option<Cells> = None;
        for y in y0..=y1 + 1 {
            for x in x0..=x1 + 1 {
                let i = y * N + x;
                if self.u[i].abs().max(self.v[i].abs()) > STILL {
                    found = Some(found.map_or([x, y, x, y], |f| join(f, [x, y, x, y])));
                }
            }
        }
        let kept = found.map(|f| grown(f, 1));
        for y in y0..=y1 + 1 {
            for x in x0..=x1 + 1 {
                if kept.is_none_or(|k| x < k[0] || y < k[1] || x > k[2] + 1 || y > k[3] + 1) {
                    let i = y * N + x;
                    (self.u[i], self.v[i], self.pressure[i]) = (0.0, 0.0, 0.0);
                }
            }
        }
        self.moving = kept;
    }
}

fn join(a: Cells, b: Cells) -> Cells {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// The cells that can be stepped: two from the grid's rim, which the steps read across.
fn whole() -> Cells {
    [2, 2, N - 4, N - 4]
}

fn grown(c: Cells, by: usize) -> Cells {
    let w = whole();
    [c[0].saturating_sub(by).clamp(w[0], w[2]), c[1].saturating_sub(by).clamp(w[1], w[3]), (c[2] + by).clamp(w[0], w[2]), (c[3] + by).clamp(w[1], w[3])]
}

/// A field between its four values around (x, y).
fn linear(field: &[f32], x: f32, y: f32) -> f32 {
    let (x, y) = (x.clamp(0.0, N as f32 - 1.001), y.clamp(0.0, N as f32 - 1.001));
    let (i, fx, fy) = (y as usize * N + x as usize, x.fract(), y.fract());
    let row = |i: usize| field[i] + (field[i + 1] - field[i]) * fx;
    row(i) + (row(i + N) - row(i)) * fy
}

/// The same by a curve through sixteen values, which smears the whirls far less, and never beyond
/// the four around it, so that carrying the flow along makes it no faster.
fn cubic(field: &[f32], x: f32, y: f32) -> f32 {
    let (x, y) = (x.clamp(1.0, N as f32 - 2.001), y.clamp(1.0, N as f32 - 2.001));
    let (i, fx, fy) = (y as usize * N + x as usize, x.fract(), y.fract());
    let shares = |f: f32| [((-0.5 * f + 1.0) * f - 0.5) * f, (1.5 * f - 2.5) * f * f + 1.0, ((-1.5 * f + 2.0) * f + 0.5) * f, (0.5 * f - 0.5) * f * f];
    let (sx, sy) = (shares(fx), shares(fy));
    let near = &field[i - N - 1..i + 2 * N + 3];
    let row = |from: usize| sx[0] * near[from] + sx[1] * near[from + 1] + sx[2] * near[from + 2] + sx[3] * near[from + 3];
    let sum = sy[0] * row(0) + sy[1] * row(N) + sy[2] * row(2 * N) + sy[3] * row(3 * N);
    let (a, b, c, d) = (field[i], field[i + 1], field[i + N], field[i + N + 1]);
    sum.max(a.min(b).min(c.min(d))).min(a.max(b).max(c.max(d)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Someone walks from (0, 0) across at `pace` cells a second for `seconds`, seen at `rate`
    /// frames a second.
    fn walked(air: &mut Air<u32>, pace: f32, seconds: f32, rate: f32) -> f64 {
        let frames = (seconds * rate) as u32;
        for i in 0..=frames {
            let t = i as f32 / rate;
            air.frame(t as f64, &[(1, [pace * t, 0.0])]);
        }
        frames as f64 / rate as f64
    }

    #[test]
    fn the_air_goes_along_with_a_walker_and_gives_way_beside() {
        let mut air = Air::new();
        walked(&mut air, 11.0, 2.0, 60.0);
        // At the walker's place with it, less further behind; to both sides alike, away from it ahead.
        let [with, _] = air.at([22.0, 0.0]);
        let behind = (2..14).map(|x| air.at([x as f32, 0.0])[0]).sum::<f32>() / 12.0;
        let ([_, left], [_, right]) = (air.at([24.0, -3.0]), air.at([24.0, 3.0]));
        assert!(with > 3.0 && with < 8.0 && behind > 0.3 && behind < 8.0, "{with} {behind}");
        assert!(right - left > 0.6, "{left} {right}");
        // Beside the wake it flows back: the air keeps its volume.
        let back = air.at([18.0, 8.0])[0] + air.at([18.0, -8.0])[0];
        assert!(back < 0.0, "{back}");
        // Far off nothing stirs.
        assert!(air.at([22.0, 40.0])[0].abs() < 0.05);
    }

    #[test]
    fn what_flows_into_a_cell_flows_out() {
        let mut air = Air::new();
        air.stand((-4..4).map(|y| [30, y]));
        walked(&mut air, 11.0, 2.0, 60.0);
        air.level(grown(air.moving.unwrap(), 4));
        let [x0, y0, x1, y1] = air.moving.unwrap();
        let mut worst = 0.0f32;
        for i in (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| y * N + x)) {
            worst = worst.max((air.u[i + 1] - air.u[i] + air.v[i + N] - air.v[i]).abs());
        }
        assert!(worst < 0.25, "{worst}");
    }

    #[test]
    fn it_comes_to_rest() {
        let mut air = Air::new();
        let end = walked(&mut air, 11.0, 2.0, 60.0);
        let fastest = |air: &Air<u32>| air.u.iter().chain(&air.v).fold(0.0f32, |m, v| m.max(v.abs()));
        let mut last = fastest(&air);
        for i in 1..=1500 {
            air.frame(end + i as f64 / 60.0, &[(1, [22.0, 0.0])]);
            if i % 60 == 0 {
                assert!(fastest(&air) <= last + 0.2, "faster after {i}");
                last = fastest(&air);
            }
        }
        assert!(air.moving.is_none() && last == 0.0, "{last}");
    }

    #[test]
    fn nothing_flows_through_the_scenery() {
        let mut air = Air::new();
        // A wall beside the way.
        air.stand((-20..60).flat_map(|x| [[x, 4], [x, 5]]));
        walked(&mut air, 11.0, 2.0, 60.0);
        for x in 0..30 {
            assert!(air.at([x as f32 + 0.5, 5.0])[1].abs() < 1e-3);
            let beyond = air.at([x as f32 + 0.5, 8.0]);
            assert!(beyond[0].hypot(beyond[1]) < 0.4, "{beyond:?} at {x}");
        }
    }

    #[test]
    fn much_the_same_at_any_frame_rate() {
        let at = |rate: f32| {
            let mut air = Air::new();
            walked(&mut air, 11.0, 2.0, rate);
            [air.at([22.0, 0.0])[0], air.at([15.0, 0.0])[0]]
        };
        let (a, b) = (at(30.0), at(120.0));
        assert!((a[0] - b[0]).abs() < 1.0 && (a[1] - b[1]).abs() < 1.0, "{a:?} {b:?}");
    }

    /// What the air costs, and a picture of a walk past a pillar as numbers:
    /// `cargo test --release --offline --manifest-path Source/Runtime/Cargo.toml dust::air -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn preview() {
        let mut air = Air::new();
        air.stand((-1..2).flat_map(|x| (4..7).map(move |y| [20 + x, y])));
        let (mut spent, mut worst) = (0.0f32, 0.0f32);
        for i in 0..480 {
            let t = i as f32 / 60.0;
            let started = std::time::Instant::now();
            air.frame(t as f64, &[(1, [11.0 * t.min(4.0), 0.0])]);
            let ms = started.elapsed().as_secs_f32() * 1000.0;
            (spent, worst) = (spent + ms, worst.max(ms));
            if [120, 240, 330].contains(&i) {
                println!("at {t:.1} s, stepped {:?}: the flow across, then its turning (cells a second)", air.moving);
                for turning in [false, true] {
                    for y in (-12..13).step_by(2) {
                        let row: Vec<String> = (0..60).step_by(3).map(|x| {
                            let at = [x as f32, y as f32];
                            let v = if turning { air.at([at[0] + 1.0, at[1]])[1] - air.at([at[0] - 1.0, at[1]])[1] - air.at([at[0], at[1] + 1.0])[0] + air.at([at[0], at[1] - 1.0])[0] } else { air.at(at)[0] };
                            format!("{v:5.1}")
                        }).collect();
                        println!("{}", row.join(""));
                    }
                    println!();
                }
            }
        }
        println!("{:.3} ms a frame, {worst:.3} at most", spent / 480.0);
    }

    /// The share of the specks along a walk's way that turn all the way around, and how far they are
    /// carried (cells, the mean).
    fn turned() -> [f32; 2] {
        let mut air = Air::new();
        let mut specks: Vec<([f32; 2], [f32; 2], f32, f32)> = (0..600).map(|i| ([2.0 + (i % 40) as f32, ((i / 40) as f32 - 7.0) * 1.0], [0.0; 2], 0.0, 0.0)).collect();
        for i in 0..420 {
            let t = i as f32 / 60.0;
            air.frame(t as f64, &[(1, [11.0 * t.min(4.0), 0.0])]);
            for (at, was, turn, way) in &mut specks {
                let v = air.at(*at);
                let fast = v[0].hypot(v[1]);
                if fast > 0.3 && was[0].hypot(was[1]) > 0.3 {
                    *turn += (was[0] * v[1] - was[1] * v[0]).atan2(was[0] * v[0] + was[1] * v[1]);
                }
                *was = v;
                *way += fast / 60.0;
                (at[0], at[1]) = (at[0] + v[0] / 60.0, at[1] + v[1] / 60.0);
            }
        }
        let count = specks.len() as f32;
        [specks.iter().filter(|s| s.2.abs() > std::f32::consts::TAU).count() as f32 / count, specks.iter().map(|s| s.3).sum::<f32>() / count]
    }

    #[test]
    fn the_wake_whirls() {
        let [around, carried] = turned();
        assert!(around > 0.1 && carried < 30.0, "{around} {carried}");
    }

    #[test]
    fn a_jump_stirs_nothing() {
        let mut air = Air::new();
        air.frame(0.0, &[(1, [0.0, 0.0])]);
        air.frame(0.016, &[(1, [30.0, 0.0])]);
        air.frame(0.032, &[(1, [30.0, 0.0])]);
        assert!(air.moving.is_none());
    }
}
