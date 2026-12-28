//! flow.rs: the ground mist's fluid: how those who walk through it, blasts and the scenery move it.
//!
//! **How** (`Runtime/Mist.md`, "The fluid"): a grid of cells over the map's ground around the view,
//! fixed to the ground. Each cell holds the mist's flow over the ground, how much mist lies there,
//! how far the mist there has been carried (the shader looks its pattern up that far back, so the
//! wisps go with the flow) and how much of it is churned up. The flow keeps its volume (what
//! flows into a cell flows out of it), goes around the scenery that stands in it, and its whirls
//! are kept turning; all of it is carried along by the flow itself. A walker shoves the mist from
//! under its feet into banks beside its way, each footfall throws a puff aside that rolls up into
//! a pair of whirls, and the mist creeps back into a trodden path from its banks as a heavy gas
//! does. A boat shoves the mist off its bow into banks to either side and leaves a lane behind it.
//! The steps are of one length whatever the frame rate, and the picture shows the fluid
//! between its last two, by the time left over: shown as the last step left it, it would go on by
//! one step in one frame and by none or two in the next. Only the cells where anything moves are
//! stepped, and a grid at rest costs nothing.

use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range;

use super::Flow;

/// Map pixels a side of a cell, and the grid's cells across and down: the widest view and a
/// margin, as a wake reaches no further.
pub const CELL: f32 = 6.0;
const ACROSS: usize = 176;
const DOWN: usize = 112;
/// The fluid's step, seconds, and the most steps in a frame (a slower frame's wake falls behind).
const STEP: f32 = 1.0 / 60.0;
const STEPS: u32 = 8;
/// How far around a character's feet the mist takes its speed (map pixels across; a ground's
/// circle is flatter on the picture, by `flat`), how much of its speed (legs are no wall), how
/// fast (a second, at walking pace and above), and the pace that counts as walking (map pixels a
/// second).
const FEET: f32 = 8.0;
const TAKEN: f32 = 0.55;
const DRAG: f32 = 22.0;
const WALKING: f32 = 45.0;
/// How far around its feet a walker shoves the mist away (all of it within some half of this),
/// and how fast (a second, at walking pace and above).
const TRODDEN: f32 = 25.0;
const SHOVE: f32 = 16.0;
/// A stride (map pixels over the ground, two footfalls), how far beside the walker's way a foot
/// comes down, how far a footfall's puff reaches and how fast it throws the mist aside (map
/// pixels a second).
const STRIDE: f32 = 26.0;
const ASIDE: f32 = 6.0;
const PUFF_REACH: f32 = 11.0;
const PUFF: f32 = 130.0;
/// How much a walker churns the mist up under its feet (a second) and a footfall at once.
const CHURN: f32 = 2.2;
const PUFF_CHURN: f32 = 0.55;
/// How long a walk takes to set in (seconds, for a man): the mist is moved by its square.
const SETS_OFF: f32 = 0.7;
/// A character moving faster than this was put elsewhere, not walking (map pixels a second).
const JUMP: f32 = 500.0;
/// The pace from which a boat is under way (map pixels a second; a moored one bobs, by less) and that
/// at which it moves the mist in full, and how fast the mist at its hull takes its pace (a second): a
/// hull is a wall, unlike legs.
const SAILING: (f32, f32) = (12.0, 28.0);
const HULL_DRAG: f32 = 30.0;
/// How far around its hull the mist goes along with it, and how much farther at its bow. How far it clears
/// the mist: before the bow, and to its sides, where its trail is as wide; how much farther
/// toward the viewer, where the mist left standing hides the clearing's edge behind it; and how wide the
/// bank is beyond that (all in map pixels over the ground).
const HULL_TAKES: f32 = 12.0;
const BOW_CLEARS: f32 = 30.0;
const SIDE_CLEARS: f32 = 65.0;
const NEAR_CLEARS: f32 = 50.0;
const BOW_BANK: f32 = 22.0;
/// How fast its bow blows the mist there away (a second), how much of that goes into the bank (the rest is
/// gone), how fast the bank is churned up (a second), and the gust off the bow: how much faster than the
/// boat it goes ahead, and how fast aside, as shares of the boat's speed.
const BOW_SHOVE: f32 = 16.0;
const BOW_KEEPS: f32 = 0.35;
const BOW_CHURN: f32 = 3.0;
const BOW_GUST: (f32, f32) = (0.3, 2.4);
/// The curls it leaves along both sides of its trail, by turns: how far apart (map pixels over the
/// ground), how wide (as a man's footfall's) and how strong.
const TRAIL_CURLS: f32 = 22.0;
const TRAIL_WIDE: f32 = 1.7;
const TRAIL_TURNS: f32 = 1.3;
/// A boat already under way when it is first seen (within so many seconds: the scene still fades in) has
/// come from somewhere: the trail of so many seconds of its way is laid behind it.
const ARRIVES: f64 = 0.5;
const CAME: f32 = 12.0;
/// Where in its trail the mist takes some of the light it takes at the bow (map pixels behind the
/// stern), and how much of it.
const TRAIL_LIT: f32 = 80.0;
const TRAIL_SHARE: f32 = 1.6;
/// How far a full blast throws the mist around it at once (map pixels), how fast its whirls turn
/// (map pixels a second), how far it reaches, and how many whirls it leaves around it.
const BLAST: f32 = 26.0;
const BLAST_WHIRL: f32 = 150.0;
const BLAST_REACH: f32 = 44.0;
const BLAST_LOBES: f32 = 3.0;
/// How long what a gust blew away for a moment stays away (seconds, to a third).
const BLOWN: f32 = 3.0;
/// How strongly the whirls are kept turning against the grid's own smearing.
const WHIRLS: f32 = 1.6;
/// How fast the mist creeps from where there is more of it to where there is less (map pixels
/// squared a second for each unit of it): a trodden path closes from its banks.
const CREEPS: f32 = 32.0;
/// The least and the most mist a place can hold, against 1 at rest.
const LEAST: f32 = 0.04;
const MOST: f32 = 2.4;
/// How long the flow, what it carried, the churning and a path's emptiness last (seconds, to a third).
const CALMS: f32 = 2.4;
const RETURNS: f32 = 5.0;
const SETTLES: f32 = 1.6;
const FILLS: f32 = 10.0;
/// How long the banks and puffs the flow carries last (seconds, to a third).
const THINS: f32 = 7.0;
/// How much of how far the flow has carried the mist a path's edge goes with it.
const WOBBLES: f32 = 0.6;
/// The rounds that keep the flow's volume, each step: an even number, as each writes from one of two
/// pictures of the pressure into the other.
const ROUNDS: usize = 10;
const _: () = assert!(ROUNDS.is_multiple_of(2));
/// The farthest the mist counts as carried (map pixels): the picture's range.
pub const REACH: f32 = 48.0;
/// The most churning the picture holds.
pub const CHURNED: f32 = 2.0;
/// Below these everywhere (map pixels a second, map pixels, a share, a share), the fluid is at rest.
const STILL: [f32; 4] = [1.5, 0.25, 0.006, 0.02];
/// Cells around what moves that are stepped with it, and every how many steps they are found anew.
const AROUND: usize = 7;
const SLOW: u64 = 4;

/// Something that moves the mist at once: a shot's blast at the muzzle, a blow, an explosion.
/// Lengths in map pixels over the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gust {
    /// Where, on the map.
    pub at: [f32; 2],
    /// Its way over the ground (a length of 1: across, and down the picture), for `jet`.
    pub toward: [f32; 2],
    /// How far around it reaches (it fades out to twice that).
    pub reach: f32,
    /// How much of the mist at its middle it takes away, 0 to 1, into a ring around it.
    pub clears: f32,
    /// How much of that stays away as long as a trodden path (1) or is back within seconds (0).
    pub lasts: f32,
    /// How far it throws the wisps outward at once.
    pub throws: f32,
    /// How fast the whirls it leaves turn (map pixels a second).
    pub whirls: f32,
    /// How much it churns the mist up.
    pub churns: f32,
    /// How fast it blows the mist along `toward` (map pixels a second).
    pub jet: f32,
    /// How much mist it adds (cold, gas).
    pub adds: f32,
}

impl Gust {
    /// A blast of a strength from 0 to 1 (a light that comes up strong: lights.rs).
    pub fn blast(at: [f32; 2], strength: f32) -> Gust {
        let strength = strength.min(1.0);
        Gust { at, reach: BLAST_REACH, clears: 0.85 * strength, lasts: 1.0, throws: BLAST * strength, whirls: BLAST_WHIRL * strength, churns: 1.3 * strength, ..Gust::default() }
    }
}

/// A boat's outline on the water, as an ellipse. Lengths in map pixels over the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hull {
    /// Its middle, on the map.
    pub at: [f32; 2],
    /// The way it lies along (a length of 1), and half its length and its width.
    pub along: [f32; 2],
    pub half: [f32; 2],
}

impl Hull {
    /// How far outside the hull a place `off` its middle is (over the ground; under 0 inside), and the
    /// way straight out from the hull there.
    fn outside(&self, off: [f32; 2]) -> (f32, [f32; 2]) {
        let [a, b] = [off[0] * self.along[0] + off[1] * self.along[1], off[1] * self.along[0] - off[0] * self.along[1]];
        let [long, wide] = self.half.map(|h| h.max(1.0));
        let out = [a / (long * long), b / (wide * wide)];
        let (round, steep) = ((a / long).hypot(b / wide), out[0].hypot(out[1]).max(1e-6));
        let out = out.map(|v| v / steep);
        (round * (round - 1.0) / steep, [out[0] * self.along[0] - out[1] * self.along[1], out[0] * self.along[1] + out[1] * self.along[0]])
    }

    /// Whether a place on the map is within it: who stands there is aboard.
    pub fn holds(&self, at: [f32; 2], flat: f32) -> bool {
        self.outside([at[0] - self.at[0], (at[1] - self.at[1]) / flat]).0 < 0.0
    }
}

/// Where the scenery stands in the mist, over a whole map: a cell of `CELL` map pixels is solid
/// where something rises out of the mist there.
#[derive(Clone, Default)]
pub struct Scenery {
    pub cols: usize,
    pub rows: usize,
    pub solid: Vec<bool>,
}

/// The most the drift is counted as held up or sped on by the scenery (`Scenery::drift`), in cells.
pub const HELD: f32 = 40.0;
/// The rounds that settle the drift around the scenery, and how much each oversteps (they settle faster).
const DRIFT_ROUNDS: usize = 90;
const OVERSTEP: f32 = 1.7;

impl Scenery {
    fn solid(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as usize) < self.cols && (y as usize) < self.rows && self.solid[y as usize * self.cols + x as usize]
    }

    /// How the mist's drift goes around the scenery: per cell, how much further along (or less far,
    /// negative) the drifting mist is there than it would be over open ground, in cells across.
    /// The drift (`way`: its way over the ground, a length of 1: across, and down the picture)
    /// keeps its volume and goes into nothing solid, so it slows before a wall, runs along it and
    /// is faster past its corners; wisps looked up this much further along follow it. `flat`: how
    /// much shorter a length away from the camera is on the picture.
    pub fn drift(&self, way: [f32; 2], flat: f32) -> Vec<f32> {
        let (cols, rows) = (self.cols, self.rows);
        let mut ahead = vec![0.0f32; cols * rows];
        if cols < 3 || rows < 3 || !self.solid.contains(&true) {
            return ahead;
        }
        // Cells are 1 across and 1 / flat down the picture, over the ground.
        let (hx, hy) = (1.0, 1.0 / flat);
        let (ax, ay) = (1.0 / (hx * hx), 1.0 / (hy * hy));
        // The four ways out of a cell: the step to the neighbour, how much it counts, and what a
        // wall there asks of the cell (the drift's share into it, which it must not have).
        let ways = [(-1isize, ax, way[0] / hx), (1, ax, -way[0] / hx), (-(cols as isize), ay, way[1] / hy), (cols as isize, ay, -way[1] / hy)];
        for _ in 0..DRIFT_ROUNDS {
            for y in 1..rows - 1 {
                for x in 1..cols - 1 {
                    let i = y * cols + x;
                    if self.solid[i] {
                        continue;
                    }
                    let (mut sum, mut all) = (0.0, 0.0);
                    for (step, counts, wall) in ways {
                        let j = (i as isize + step) as usize;
                        if self.solid[j] {
                            sum += wall;
                        } else {
                            sum += counts * ahead[j];
                            all += counts;
                        }
                    }
                    if all > 0.0 {
                        ahead[i] += OVERSTEP * (sum / all - ahead[i]);
                    }
                }
            }
        }
        // Into the scenery from its sides, so that a look-up between cells finds no edge there.
        for _ in 0..3 {
            let from = ahead.clone();
            for y in 1..rows - 1 {
                for x in 1..cols - 1 {
                    let i = y * cols + x;
                    if self.solid[i] {
                        let around = [i - 1, i + 1, i - cols, i + cols];
                        let open = around.iter().filter(|&&j| !self.solid[j] || from[j] != 0.0).count();
                        if open > 0 {
                            ahead[i] = around.iter().map(|&j| from[j]).sum::<f32>() / open as f32;
                        }
                    }
                }
            }
        }
        ahead.iter_mut().for_each(|v| *v = v.clamp(-HELD, HELD));
        ahead
    }
}

#[derive(Clone, Copy)]
struct Body {
    at: [f32; 2],
    speed: [f32; 2],
    seen: u64,
    /// How far it walked since its last footfall (map pixels over the ground), and which foot is next.
    walked: f32,
    side: f32,
    /// How far into its walk it is, 0 standing to 1 well under way: it moves the mist by so much.
    going: f32,
}

/// The fluid; `Who` names those who walk through it.
pub struct Wake<Who> {
    /// The map's key the fluid is of, and the grid's corner on it, in cells.
    key: u64,
    corner: [i32; 2],
    scenery: Scenery,
    /// Per cell: the flow (map pixels a second over the ground: across, and down the picture),
    /// how far the mist was carried (the same way), how much more of it there is than at rest
    /// (the banks and puffs, which the flow carries), and how much it is churned up.
    fields: [Vec<f32>; 6],
    /// Per cell how much of the mist is trodden or blown away there (1 all): fixed to the ground,
    /// so a path stays where it was trodden while the flow goes over it.
    cleared: Vec<f32>,
    /// The same of what a gust has blown away for a moment: it is back within seconds.
    blown: Vec<f32>,
    solid: Vec<bool>,
    /// Per cell, whether the way to the cell left, right, above and below is open (1) or into the
    /// scenery (0).
    ways: [Vec<f32>; 4],
    /// What the flow carries, a cell's six values side by side, then how fast it flows (squared; 0 in
    /// the scenery) and nothing: a step looks up four cells for each, all their values at once.
    carried: Vec<[f32; 8]>,
    whole: Vec<f32>,
    /// Per cell stepped, the fastest (squared) of the flows its own was mixed from at the last
    /// step: how fast it was before the grid smeared it.
    unsmeared: Vec<f32>,
    spare: Vec<f32>,
    pressure: Vec<f32>,
    piling: Vec<f32>,
    bodies: HashMap<Who, Body>,
    /// When each boat was first seen, until its trail so far is laid or it proves to be moored.
    new_boats: HashMap<Who, f64>,
    known_boats: Vec<Who>,
    /// Where each boat under way stirs the mist, on the map: at its bow and in its trail, and how much (0 to 1).
    stirred: Vec<([f32; 2], f32)>,
    frames: u64,
    steps: u64,
    last: Option<f64>,
    owed: f32,
    /// The cells not at rest: left, top, right, bottom, all inside the grid's rim. None at rest.
    moving: Option<[usize; 4]>,
    /// Those among them where the mist still flows: only these take the fluid's whole step.
    flowing: Option<[usize; 4]>,
    /// What the picture shows, as the step before the last left it and as the last did: per cell
    /// how far the mist was carried (across, down the picture), how much more of it there is than
    /// at rest, and how much it is churned up.
    shown: [[Vec<f32>; 4]; 2],
    /// The cells where those two may differ, and those whose picture is not painted yet.
    between: Option<[usize; 4]>,
    unpainted: Option<[usize; 4]>,
    /// The cells where `shown` is not as at rest, and whether those that only settle have
    /// changed since they were noted there.
    noted: Option<[usize; 4]>,
    settled: bool,
    picture: Flow,
}

const U: usize = 0;
const V: usize = 1;
const X: usize = 2;
const Y: usize = 3;
const EXTRA: usize = 4;
const LIFT: usize = 5;

impl<Who: Copy + Eq + Hash> Wake<Who> {
    pub fn new(key: u64, scenery: Scenery) -> Wake<Who> {
        let cells = ACROSS * DOWN;
        let mut wake = Wake {
            key,
            corner: [0; 2],
            scenery,
            fields: std::array::from_fn(|_| vec![0.0; cells]),
            cleared: vec![0.0; cells],
            blown: vec![0.0; cells],
            solid: vec![false; cells],
            ways: std::array::from_fn(|_| vec![0.0; cells]),
            carried: vec![[0.0; 8]; cells],
            whole: vec![0.0; cells],
            unsmeared: vec![0.0; cells],
            spare: vec![0.0; cells],
            pressure: vec![0.0; cells],
            piling: vec![0.0; cells],
            bodies: HashMap::new(),
            new_boats: HashMap::new(),
            known_boats: Vec::new(),
            stirred: Vec::new(),
            frames: 0,
            steps: 0,
            last: None,
            owed: 0.0,
            moving: None,
            flowing: None,
            shown: std::array::from_fn(|_| std::array::from_fn(|_| vec![0.0; cells])),
            between: None,
            unpainted: None,
            noted: None,
            settled: false,
            picture: Flow { version: 0, width: ACROSS, height: DOWN, bytes: Vec::new() },
        };
        wake.stand();
        wake
    }

    pub fn key(&self) -> u64 {
        self.key
    }

    /// The grid's corner on the map and 1 / its size there (map pixels), for the shader.
    pub fn place(&self) -> [f32; 4] {
        [self.corner[0] as f32 * CELL, self.corner[1] as f32 * CELL, 1.0 / (ACROSS as f32 * CELL), 1.0 / (DOWN as f32 * CELL)]
    }

    /// A frame: the grid follows the view's `middle` (a map point), the fluid takes what moves
    /// (`feet`: who stands where on the map, and how many times as wide as a man it is; `hulls`: the
    /// boats; `gusts`: shots, blows and blasts) and goes on
    /// by the time since the last frame. `flat`: how much shorter a length away from the camera is
    /// on the picture. True while anything moves in it: its `picture` is then to be drawn with.
    pub fn frame(&mut self, middle: [f32; 2], seconds: f64, feet: &[(Who, [f32; 2], f32)], hulls: &[(Who, Hull)], gusts: &[Gust], flat: f32) -> bool {
        let passed = self.last.map_or(0.0, |last| (seconds - last).clamp(0.0, 0.25)) as f32;
        self.last = Some(seconds);
        self.frames += 1;
        self.follow(middle);
        // Who walks, and how fast: by where each stood a frame before.
        let mut walkers = Vec::new();
        let mut footfalls = Vec::new();
        for &(object, at, wide) in feet {
            let (mut body, ground, pace) = self.moved(object, at, passed, wide, 2.0, flat);
            if pace > 2.0 {
                walkers.push((at, ground, wide, body.going * body.going));
                body.walked += pace * passed;
                // A wider walker's stride is longer.
                if body.walked >= 0.5 * STRIDE * wide {
                    body.walked = (body.walked - 0.5 * STRIDE * wide).min(0.5 * STRIDE * wide);
                    body.side = -body.side;
                    footfalls.push((at, [ground[0] / pace, ground[1] / pace], body.side, (pace / WALKING).min(1.0) * body.going * body.going, wide));
                }
            }
            self.bodies.insert(object, body);
        }
        let mut sailing = Vec::new();
        self.stirred.clear();
        for &(object, hull) in hulls {
            let (mut body, mut ground, mut pace) = self.moved(object, hull.at, passed, 1.0, SAILING.0, flat);
            if !self.known_boats.contains(&object) {
                let first = *self.new_boats.entry(object).or_insert(seconds);
                let under_way = pace > SAILING.0;
                if under_way {
                    ground = self.arrive(&hull, ground, flat);
                    (body.speed, body.going) = ([ground[0], ground[1] * flat], 1.0);
                    pace = ground[0].hypot(ground[1]);
                }
                if under_way || seconds - first > ARRIVES {
                    self.new_boats.remove(&object);
                    self.known_boats.push(object);
                }
            }
            if body.going > 0.0 {
                // Off the end that goes first: the hull lies steadier than its way, which bobs.
                let first = 1f32.copysign(ground[0] * hull.along[0] + ground[1] * hull.along[1]);
                let off = |ahead: f32| [hull.at[0] + hull.along[0] * ahead * first, hull.at[1] + hull.along[1] * ahead * first * flat];
                let set_in = body.going * body.going;
                self.stirred.push((off(hull.half[0]), set_in));
                self.stirred.push((off(-hull.half[0] - TRAIL_LIT), TRAIL_SHARE * set_in));
            }
            if pace > SAILING.0 {
                sailing.push((hull, ground, body.going * body.going));
                body.walked += pace * passed;
                footfalls.extend(curl(&hull, ground, &mut body, flat));
            }
            self.bodies.insert(object, body);
        }
        if self.frames % 256 == 0 {
            let frames = self.frames;
            self.bodies.retain(|_, b| b.seen + 2 > frames);
        }
        for gust in gusts {
            self.gust(gust, flat);
        }
        for (at, heading, side, pace, wide) in footfalls {
            self.footfall(at, heading, side, pace, wide, flat);
        }
        for &(at, _, wide, _) in &walkers {
            self.wake_up(at, TRODDEN * wide * 2.0, flat);
        }
        for (hull, ..) in &sailing {
            self.wake_up(hull.at, hull.half[0] + SIDE_CLEARS + NEAR_CLEARS + BOW_BANK, flat);
        }
        if self.moving.is_none() {
            if self.noted.is_some() {
                self.rest();
            }
            self.owed = 0.0;
            return false;
        }
        self.owed += passed;
        let mut steps = 0;
        while self.owed >= STEP && steps < STEPS {
            self.owed -= STEP;
            steps += 1;
            self.step(&walkers, &sailing, flat);
            self.note(flat);
        }
        self.owed = self.owed.min(STEP);
        if steps > 0 && walkers.is_empty() && sailing.is_empty() && self.moving.is_none() {
            self.rest();
            return false;
        }
        self.paint(self.owed / STEP);
        true
    }

    /// The trail of a boat that has just come into sight at `speed` over the ground: it sails the last
    /// of its way here, straight along its hull, through the mist as it lies, so what lies farther
    /// back has closed the more. Gives its speed as it sailed.
    fn arrive(&mut self, hull: &Hull, speed: [f32; 2], flat: f32) -> [f32; 2] {
        // Its first moments tell the way well but the pace too low.
        let pace = speed[0].hypot(speed[1]).max(SAILING.1);
        let first = pace.copysign(speed[0] * hull.along[0] + speed[1] * hull.along[1]);
        let speed = hull.along.map(|v| v * first);
        let mut body = Body { at: hull.at, speed: [0.0; 2], seen: 0, walked: 0.0, side: 1.0, going: 1.0 };
        for k in (1..=(CAME / STEP) as u32).rev() {
            let ago = k as f32 * STEP;
            let then = Hull { at: [hull.at[0] - speed[0] * ago, hull.at[1] - speed[1] * ago * flat], ..*hull };
            self.wake_up(then.at, hull.half[0] + SIDE_CLEARS + NEAR_CLEARS + BOW_BANK, flat);
            body.walked += pace * STEP;
            if let Some((at, heading, side, turns, wide)) = curl(&then, speed, &mut body, flat) {
                self.footfall(at, heading, side, turns, wide, flat);
            }
            self.step(&[], &[(then, speed, 1.0)], flat);
        }
        // Both of the steps shown are the last.
        self.note(flat);
        self.note(flat);
        speed
    }

    /// What moves as it is this frame, `at` on the map, by where it was a frame before: how fast it goes
    /// over the ground and its pace. `wide`: how many times as wide as a man it is;
    /// `still`: the pace up to which it counts as standing.
    fn moved(&self, who: Who, at: [f32; 2], passed: f32, wide: f32, still: f32, flat: f32) -> (Body, [f32; 2], f32) {
        let before = self.bodies.get(&who).filter(|b| b.seen + 1 == self.frames).copied();
        let mut body = Body { at, speed: [0.0; 2], seen: self.frames, walked: 0.0, side: 1.0, going: 0.0 };
        if let (Some(b), true) = (before, passed > 0.0) {
            let now = [(at[0] - b.at[0]) / passed, (at[1] - b.at[1]) / passed];
            if now[0].hypot(now[1]) < JUMP {
                // Eased over a tenth of a second: a step's own jerks are not the walk.
                let k = 1.0 - (-passed / 0.1).exp();
                body.speed = [b.speed[0] + (now[0] - b.speed[0]) * k, b.speed[1] + (now[1] - b.speed[1]) * k];
                (body.walked, body.side, body.going) = (b.walked, b.side, b.going);
            }
        } else if let Some(b) = before {
            // No time has passed (the game is paused): as it was.
            body = Body { seen: self.frames, ..b };
        }
        // Over the ground: a way down the picture is longer there.
        let ground = [body.speed[0], body.speed[1] / flat];
        let pace = ground[0].hypot(ground[1]);
        // A walk sets in over a moment, a wider walker's over a longer one: its path opens as
        // it goes, not all at once under where it stood.
        body.going = if pace > still { (body.going + passed / (SETS_OFF * wide)).min(1.0) } else { (body.going - passed / SETS_OFF).max(0.0) };
        (body, ground, pace)
    }

    /// All of it at rest, and no picture.
    fn rest(&mut self) {
        for field in self.fields.iter_mut().chain([&mut self.cleared, &mut self.blown, &mut self.pressure, &mut self.unsmeared]).chain(self.shown.iter_mut().flatten()) {
            field.fill(0.0);
        }
        (self.between, self.unpainted, self.noted, self.settled) = (None, None, None, false);
        self.picture.bytes.clear();
    }

    /// For the log: the fastest flow (map pixels a second), the farthest the mist is carried (map
    /// pixels), the most of it away at one place, and how many cells are not at rest and still flow.
    pub fn state(&self) -> (f32, f32, f32, usize, usize) {
        let most = |f: &[f32]| f.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let cells = |r: Option<[usize; 4]>| r.map_or(0, |r| (r[2] + 1 - r[0]) * (r[3] + 1 - r[1]));
        (most(&self.fields[U]).max(most(&self.fields[V])), most(&self.fields[X]).max(most(&self.fields[Y])), most(&self.cleared).max(most(&self.blown)), cells(self.moving), cells(self.flowing))
    }

    /// Where the boats under way stir the mist this frame, and how much (0 to 1).
    pub fn stirred(&self) -> &[([f32; 2], f32)] {
        &self.stirred
    }

    /// The fluid's picture as last painted.
    pub fn picture(&self) -> &Flow {
        &self.picture
    }

    /// The scenery's solid cells under the grid where it lies now, and the open ways between cells.
    fn stand(&mut self) {
        for y in 0..DOWN {
            for x in 0..ACROSS {
                self.solid[y * ACROSS + x] = self.scenery.solid(self.corner[0] + x as i32, self.corner[1] + y as i32);
            }
        }
        for y in 1..DOWN - 1 {
            for x in 1..ACROSS - 1 {
                let i = y * ACROSS + x;
                for (way, j) in [i - 1, i + 1, i - ACROSS, i + ACROSS].into_iter().enumerate() {
                    self.ways[way][i] = (!self.solid[i] && !self.solid[j]) as u8 as f32;
                }
            }
        }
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
        self.stand();
        self.picture.bytes.clear();
        if self.moving.is_none() && self.noted.is_none() {
            return;
        }
        for field in self.fields.iter_mut().chain([&mut self.pressure, &mut self.cleared, &mut self.blown, &mut self.unsmeared]).chain(self.shown.iter_mut().flatten()) {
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
        // The rim is never stepped: at rest, or what came onto it would drive the flow for good.
        for field in self.fields.iter_mut().chain([&mut self.pressure, &mut self.cleared, &mut self.blown]).chain(self.shown.iter_mut().flatten()) {
            for x in 0..ACROSS {
                (field[x], field[(DOWN - 1) * ACROSS + x]) = (0.0, 0.0);
            }
            for y in 0..DOWN {
                (field[y * ACROSS], field[y * ACROSS + ACROSS - 1]) = (0.0, 0.0);
            }
        }
        let moved = |v: usize, by: i32, most: usize| (v as i32 - by).clamp(1, most as i32 - 2) as usize;
        let shifted = |m: [usize; 4]| [moved(m[0], by[0], ACROSS), moved(m[1], by[1], DOWN), moved(m[2], by[0], ACROSS), moved(m[3], by[1], DOWN)];
        for cells in [&mut self.moving, &mut self.flowing, &mut self.between, &mut self.noted] {
            *cells = cells.map(shifted);
        }
    }

    /// The cells within `reach` map pixels of the map point `at` are stepped from now on, with
    /// those around them.
    fn wake_up(&mut self, at: [f32; 2], reach: f32, flat: f32) {
        let middle = [at[0] / CELL - self.corner[0] as f32, at[1] / CELL - self.corner[1] as f32];
        let (rx, ry) = (reach / CELL + AROUND as f32, reach * flat / CELL + AROUND as f32);
        let inside = |v: f32, most: usize| (v as i32).clamp(1, most as i32 - 2) as usize;
        let new = [inside(middle[0] - rx, ACROSS), inside(middle[1] - ry, DOWN), inside(middle[0] + rx, ACROSS), inside(middle[1] + ry, DOWN)];
        for region in [&mut self.moving, &mut self.flowing] {
            *region = Some(region.map_or(new, |m| [m[0].min(new[0]), m[1].min(new[1]), m[2].max(new[2]), m[3].max(new[3])]));
        }
    }

    /// The open cells within `reach` map pixels of the map point `at` (across; `flat` times that
    /// down the picture), each with its share (1 at the middle, falling to 0) and the way to it
    /// from the middle, as a length of 1 on the ground.
    fn around(&self, at: [f32; 2], reach: f32, flat: f32) -> Vec<(usize, f32, [f32; 2])> {
        let middle = [at[0] / CELL - self.corner[0] as f32 - 0.5, at[1] / CELL - self.corner[1] as f32 - 0.5];
        let (rx, ry) = (reach / CELL, reach * flat / CELL);
        let (x0, x1) = (((middle[0] - 2.0 * rx).floor() as i32).max(1), ((middle[0] + 2.0 * rx).ceil() as i32).min(ACROSS as i32 - 2));
        let (y0, y1) = (((middle[1] - 2.0 * ry).floor() as i32).max(1), ((middle[1] + 2.0 * ry).ceil() as i32).min(DOWN as i32 - 2));
        let mut cells = Vec::new();
        for y in y0..=y1 {
            for x in x0..=x1 {
                let away = [(x as f32 - middle[0]) / rx, (y as f32 - middle[1]) / ry];
                let far = away[0] * away[0] + away[1] * away[1];
                let i = y as usize * ACROSS + x as usize;
                if far < 4.0 && !self.solid[i] && self.open_way(middle, [x as f32, y as f32]) {
                    let length = far.sqrt().max(1e-3);
                    cells.push((i, (-far).exp(), [away[0] / length, away[1] / length]));
                }
            }
        }
        cells
    }

    /// Whether nothing of the scenery stands between two places of the grid (in cells).
    fn open_way(&self, from: [f32; 2], to: [f32; 2]) -> bool {
        let steps = ((to[0] - from[0]).abs().max((to[1] - from[1]).abs()) * 1.5).ceil().max(1.0);
        (1..steps as i32).all(|k| {
            let t = k as f32 / steps;
            let (x, y) = ((from[0] + (to[0] - from[0]) * t).round() as i32, (from[1] + (to[1] - from[1]) * t).round() as i32);
            x < 0 || y < 0 || x >= ACROSS as i32 || y >= DOWN as i32 || !self.solid[y as usize * ACROSS + x as usize]
        })
    }

    /// The mist of `cells` shoved out of their middle into a ring around it, `kept` of it (all, and
    /// none is lost): each cell with the share of `rate` taken there, and its share of the ring.
    /// `lasts` of it stays away as a trodden path does, the rest is back within seconds.
    fn shove(&mut self, cells: &[(usize, f32, f32)], rate: f32, lasts: f32, kept: f32) {
        let (mut taken, mut ring) = (0.0, 0.0);
        let extra = &mut self.fields[EXTRA];
        for &(i, from, to) in cells {
            // First what the flow has brought there (a bank shoved up ahead a moment ago, which is
            // then in the way), then the mist that lay there.
            let take = (1.0 - self.cleared[i] - self.blown[i] + extra[i] - LEAST).max(0.0) * rate * from;
            let brought = take.min(extra[i]);
            extra[i] -= brought;
            self.cleared[i] += (take - brought) * lasts;
            self.blown[i] += (take - brought) * (1.0 - lasts);
            taken += take;
            ring += to;
        }
        for &(i, _, to) in cells {
            extra[i] = (extra[i] + kept * taken * to / ring.max(1e-6)).min(MOST - 1.0);
        }
    }

    /// A gust (a shot, a blow, a blast): its middle emptied into a ring around it, the wisps
    /// thrown outward at once, the mist churned up, whirls left turning around it, and a jet along
    /// its way; or mist added, where it makes some.
    fn gust(&mut self, g: &Gust, flat: f32) {
        self.wake_up(g.at, g.reach * 2.0, flat);
        let cells = self.around(g.at, g.reach, flat);
        if g.clears > 0.0 {
            let shares: Vec<_> = cells.iter().map(|&(i, share, _)| (i, middle(share), bank(share))).collect();
            self.shove(&shares, g.clears.min(1.0), g.lasts.clamp(0.0, 1.0), 1.0);
        }
        // Which way its whirls turn: by where it is, so the same gust leaves the same whirls.
        let turn = (g.at[0] * 0.37 + g.at[1] * 0.61).fract() * std::f32::consts::TAU;
        for (i, share, way) in cells {
            // Farthest a little out from the middle, where it has a way to go.
            let ring = share * (1.0 - share) * 4.0;
            let thrown = g.throws * ring;
            self.fields[X][i] = (self.fields[X][i] + way[0] * thrown).clamp(-REACH, REACH);
            self.fields[Y][i] = (self.fields[Y][i] + way[1] * thrown).clamp(-REACH, REACH);
            self.fields[LIFT][i] = (self.fields[LIFT][i] + g.churns * share.sqrt()).min(CHURNED);
            self.fields[EXTRA][i] = (self.fields[EXTRA][i] + g.adds * share).min(MOST - 1.0);
            // Around the middle, one way and the other by turns: each pair throws a curl outward.
            let angle = way[1].atan2(way[0]);
            let whirl = g.whirls * ring * (0.7 * (BLAST_LOBES * angle + turn).sin() + 0.5 * ((BLAST_LOBES + 2.0) * angle + 2.3 * turn).sin());
            // And along its way, which the flow rolls up into a pair of whirls that goes on that way.
            self.fields[U][i] += -way[1] * whirl + way[0] * 0.4 * whirl.abs() + g.toward[0] * g.jet * share;
            self.fields[V][i] += way[0] * whirl + way[1] * 0.4 * whirl.abs() + g.toward[1] * g.jet * share;
        }
    }

    /// A foot comes down beside the walker's way (`heading`, a length of 1 on the ground; `side`
    /// 1 right of it, −1 left): a puff thrown aside and a little back, which the flow rolls up
    /// into a pair of whirls that goes on outward.
    /// `wide`: how many times as wide as a man the walker is: so much further aside and so much wider.
    fn footfall(&mut self, at: [f32; 2], heading: [f32; 2], side: f32, pace: f32, wide: f32, flat: f32) {
        let aside = [-heading[1] * side, heading[0] * side];
        let foot = [at[0] + aside[0] * ASIDE * wide, at[1] + aside[1] * ASIDE * wide * flat];
        let throw = [aside[0] * 0.9 - heading[0] * 0.35, aside[1] * 0.9 - heading[1] * 0.35];
        for (i, share, _) in self.around(foot, PUFF_REACH * wide, flat) {
            self.fields[U][i] += throw[0] * PUFF * pace * share;
            self.fields[V][i] += throw[1] * PUFF * pace * share;
            self.fields[LIFT][i] = (self.fields[LIFT][i] + PUFF_CHURN * pace * share).min(CHURNED);
        }
    }

    /// A boat goes through the mist at `speed` over the ground: its hull takes the mist along, throws it
    /// aside from its bow and shoves it into a bank before and beside the bow, which the flow carries
    /// around it; behind it lies the lane it cut. `going`: how far it is under way (0 to 1).
    fn plough(&mut self, hull: &Hull, speed: [f32; 2], going: f32, flat: f32) {
        let fast = speed[0].hypot(speed[1]).max(1e-3);
        let pace = ((fast - SAILING.0) / (SAILING.1 - SAILING.0)).clamp(0.0, 1.0) * going;
        let heading = speed.map(|v| v / fast);
        let reach = hull.half[0] + SIDE_CLEARS + NEAR_CLEARS + BOW_BANK;
        let middle = [hull.at[0] / CELL - self.corner[0] as f32, hull.at[1] / CELL - self.corner[1] as f32];
        let span = |m: f32, r: f32, most: usize| ((m - r).max(1.0) as usize)..=((m + r).clamp(0.0, (most - 2) as f32) as usize);
        let drag = 1.0 - (-STEP * HULL_DRAG * pace).exp();
        let mut shares = Vec::new();
        for y in span(middle[1], reach * flat / CELL, DOWN) {
            for x in span(middle[0], reach / CELL, ACROSS) {
                let i = y * ACROSS + x;
                if self.solid[i] {
                    continue;
                }
                let (out, way) = hull.outside([(x as f32 + 0.5 - middle[0]) * CELL, (y as f32 + 0.5 - middle[1]) * CELL / flat]);
                let ahead = way[0] * heading[0] + way[1] * heading[1];
                // The mist gives way a little before the bow and far to the sides, hardly behind.
                let along = ahead * ahead;
                let clears = (SIDE_CLEARS + NEAR_CLEARS * way[1].max(0.0)) * (1.0 - along) + if ahead > 0.0 { BOW_CLEARS } else { HULL_TAKES } * along;
                let from = 1.0 - smooth((out / clears).clamp(0.0, 1.0));
                // The bank: around the bow and thinner along the sides, none behind; more off the
                // bow's shoulders than straight ahead, where it would only be shoved again.
                let round = (1.0 - ((out - clears) / BOW_BANK).abs()).max(0.0) * (0.7 + ahead).max(0.0) * (1.0 - 0.75 * ahead * ahead);
                if from > 0.0 {
                    // Along with the hull right at it, and off its bow as a gust: a little ahead, and
                    // aside off the shoulders as far as the mist is cleared.
                    let before = ahead.max(0.0) * smooth((out / HULL_TAKES + 1.0).clamp(0.0, 1.0));
                    let near = 1.0 - smooth((out / (HULL_TAKES + (BOW_CLEARS - HULL_TAKES) * ahead.max(0.0))).clamp(0.0, 1.0));
                    let taken = drag * near.max(from * before);
                    let gust: [f32; 2] = std::array::from_fn(|k| speed[k] * (near + BOW_GUST.0 * before) + (way[k] - heading[k] * ahead) * fast * BOW_GUST.1 * before);
                    self.fields[U][i] += (gust[0] - self.fields[U][i]) * taken;
                    self.fields[V][i] += (gust[1] - self.fields[V][i]) * taken;
                }
                self.fields[LIFT][i] = (self.fields[LIFT][i] + BOW_CHURN * pace * round * STEP).min(CHURNED);
                if from > 0.0 || round > 0.0 {
                    shares.push((i, from, round));
                }
            }
        }
        self.shove(&shares, 1.0 - (-STEP * BOW_SHOVE * pace).exp(), 1.0, BOW_KEEPS);
    }

    fn step(&mut self, walkers: &[([f32; 2], [f32; 2], f32, f32)], sailing: &[(Hull, [f32; 2], f32)], flat: f32) {
        self.steps += 1;
        // Those who walk take the mist at their feet along, churn it up and shove it aside.
        for &(at, speed, wide, going) in walkers {
            let walking = speed[0].hypot(speed[1]).max(1e-3);
            let pace = (walking / WALKING).min(1.0) * going;
            let heading = [speed[0] / walking, speed[1] / walking];
            let drag = 1.0 - (-STEP * DRAG * pace).exp();
            for (i, share, _) in self.around(at, FEET * wide, flat) {
                self.fields[U][i] += (TAKEN * speed[0] - self.fields[U][i]) * drag * share;
                self.fields[V][i] += (TAKEN * speed[1] - self.fields[V][i]) * drag * share;
                self.fields[LIFT][i] = (self.fields[LIFT][i] + CHURN * pace * share * STEP).min(CHURNED);
            }
            // Beside the walker's way, less ahead (what lies there is shoved again at the next step,
            // and a heap would grow before the walker), hardly behind: there the path would fill at once.
            let shares: Vec<_> = self.around(at, TRODDEN * wide, flat).into_iter().map(|(i, share, way)| {
                let along = way[0] * heading[0] + way[1] * heading[1];
                (i, middle(share), bank(share) * (1.0 - if along < 0.0 { 0.92 } else { 0.6 } * along * along))
            }).collect();
            self.shove(&shares, 1.0 - (-STEP * SHOVE * pace).exp(), 1.0, 1.0);
        }
        for (hull, speed, going) in sailing {
            self.plough(hull, *speed, *going, flat);
        }
        let (hx, hy) = (CELL, CELL / flat);
        if self.steps % SLOW == 0 {
            self.settle(hx, hy);
        }
        let Some([x0, y0, x1, y1]) = self.flowing else { return };
        // The fastest flow now (squared), with all that moves the mist in it: nothing below may
        // make any cell faster than that.
        let [u, v, ..] = &self.fields;
        let fastest = rows([x0, y0, x1, y1]).map(|row| most_of(&u[row.clone()], &v[row], |u, v| u * u + v * v)).fold(0.0, f32::max);
        self.whirl([x0, y0, x1, y1], hx, hy);
        self.level([x0, y0, x1, y1], hx, hy);
        // All goes where the flow takes it: each cell's values come from where its mist was a step
        // ago, between four cells; those in the scenery count as the cell itself.
        let [u, v, carried_x, carried_y, extra, lift] = &mut self.fields;
        // As far around the cells stepped as the fastest of them reaches, and the next cell.
        let farthest = rows([x0, y0, x1, y1]).map(|row| most_of(&u[row.clone()], &v[row], |u, v| u.abs().max(v.abs()))).fold(0.0, f32::max);
        let by = (farthest * STEP / hx.min(hy)) as usize + 2;
        for row in rows([x0.saturating_sub(by), y0.saturating_sub(by), (x1 + by).min(ACROSS - 1), (y1 + by).min(DOWN - 1)]) {
            let values = u[row.clone()].iter().zip(&v[row.clone()]).zip(&carried_x[row.clone()]).zip(&carried_y[row.clone()]).zip(&extra[row.clone()]).zip(&lift[row.clone()]);
            for ((cell, solid), (((((u, v), x), y), extra), lift)) in self.carried[row.clone()].iter_mut().zip(&self.solid[row]).zip(values) {
                *cell = [*u, *v, *x, *y, *extra, *lift, if *solid { 0.0 } else { u * u + v * v }, 0.0];
            }
        }
        let (calm, settle) = ((-STEP / CALMS).exp(), (-STEP / SETTLES).exp());
        // The flow carries the mist along, calms and lets what it churned up settle. No cell flows
        // faster than the fastest did before the step: keeping the flow's volume is done roughly
        // (a few rounds, from a pressure a step old, between cells the scenery cuts apart), and
        // among scattered scenery it could otherwise feed a jet that never dies down.
        let most = fastest * (calm * calm);
        let (carried, solid, unsmeared) = (&self.carried[..], &self.solid[..], &mut self.unsmeared[..]);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let i = y * ACROSS + x;
                let own = &carried[i];
                let from_x = (x as f32 - own[U] * STEP / hx).clamp(0.0, (ACROSS - 1) as f32 - 1e-3);
                let from_y = (y as f32 - own[V] * STEP / hy).clamp(0.0, (DOWN - 1) as f32 - 1e-3);
                let (left, top) = (from_x as usize, from_y as usize);
                let (fx, fy) = (from_x - left as f32, from_y - top as f32);
                let j = top * ACROSS + left;
                let ([a, b], [c, d]) = (two(carried, j), two(carried, j + ACROSS));
                let mut shares = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy, 0.0];
                let (above, below) = (two(solid, j), two(solid, j + ACROSS));
                let walls = [above[0], above[1], below[0], below[1]];
                if solid[i] {
                    shares = [0.0, 0.0, 0.0, 0.0, 1.0];
                } else if walls != [false; 4] {
                    for (k, _) in walls.iter().enumerate().filter(|(_, wall)| **wall) {
                        shares[4] += shares[k];
                        shares[k] = 0.0;
                    }
                }
                // The fastest of the flows the cell's own is mixed from: what the whirls may be
                // kept turning up to.
                unsmeared[i] = a[6].max(b[6]).max(c[6]).max(d[6]).max(own[6]);
                let mut now = [0.0f32; 8];
                for k in 0..8 {
                    now[k] = shares[0] * a[k] + shares[1] * b[k] + shares[2] * c[k] + shares[3] * d[k] + shares[4] * own[k];
                }
                carried_x[i] = (now[X] + now[U] * STEP).clamp(-REACH, REACH);
                carried_y[i] = (now[Y] + now[V] * STEP).clamp(-REACH, REACH);
                extra[i] = now[EXTRA];
                let (mut across, mut down) = (now[U] * calm, now[V] * calm);
                let fast = across * across + down * down;
                if fast > most {
                    let less = (most / fast).sqrt();
                    (across, down) = (across * less, down * less);
                }
                (u[i], v[i]) = (across, down);
                lift[i] = (now[LIFT] * settle).clamp(0.0, CHURNED);
            }
        }
    }

    /// What needs no flow, every few steps, over all that is not at rest: the mist creeps back
    /// into the paths, the banks spread and thin, the wisps return to where they were. Then the
    /// cells that still flow and those not at rest are found anew.
    fn settle(&mut self, hx: f32, hy: f32) {
        let Some([x0, y0, x1, y1]) = self.moving else { return };
        self.settled = true;
        let passed = STEP * SLOW as f32;
        self.creep([x0, y0, x1, y1], hx, hy, passed);
        let (back, fill, thin, settle) = ((-passed / RETURNS).exp(), (-passed / FILLS).exp(), (-passed / THINS).exp(), (-passed / SETTLES).exp());
        let back_in = (-passed / BLOWN).exp();
        let flowing = self.flowing.unwrap_or([1, 1, 0, 0]);
        let [u, v, carried_x, carried_y, extra, lift] = &mut self.fields;
        let (mut all, mut flows): (Option<[usize; 4]>, Option<[usize; 4]>) = (None, None);
        let with = |found: Option<[usize; 4]>, x: usize, y: usize| Some(found.map_or([x, y, x, y], |f| [f[0].min(x), f[1].min(y), f[2].max(x), f[3].max(y)]));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let i = y * ACROSS + x;
                if self.solid[i] {
                    (u[i], v[i], carried_x[i], carried_y[i], extra[i], lift[i], self.cleared[i], self.blown[i]) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
                    continue;
                }
                // At rest along the grid's edge, so the mist beyond it is as without a wake.
                let edge = (x.min(ACROSS - 1 - x).min(y).min(DOWN - 1 - y) as f32 / 6.0).min(1.0);
                carried_x[i] *= back * edge;
                carried_y[i] *= back * edge;
                extra[i] = (extra[i] * thin * edge).clamp(0.0, MOST - 1.0);
                self.cleared[i] = (self.cleared[i] * fill * edge).clamp(0.0, 1.0 - LEAST);
                self.blown[i] = (self.blown[i] * back_in * edge).clamp(0.0, 1.0 - LEAST);
                if x < flowing[0] || x > flowing[2] || y < flowing[1] || y > flowing[3] {
                    // No longer among the cells that flow.
                    (u[i], v[i], self.unsmeared[i]) = (0.0, 0.0, 0.0);
                    lift[i] *= settle;
                } else if edge < 1.0 {
                    (u[i], v[i], lift[i]) = (u[i] * edge, v[i] * edge, lift[i] * edge);
                }
                if u[i].abs().max(v[i].abs()) > STILL[0] || lift[i] > STILL[3] {
                    flows = with(flows, x, y);
                    all = with(all, x, y);
                } else if carried_x[i].abs().max(carried_y[i].abs()) > STILL[1] || extra[i].max(self.cleared[i]).max(self.blown[i]) > STILL[2] {
                    all = with(all, x, y);
                }
            }
        }
        let grown = |f: [usize; 4], by: usize| [f[0].saturating_sub(by).max(1), f[1].saturating_sub(by).max(1), (f[2] + by).min(ACROSS - 2), (f[3] + by).min(DOWN - 2)];
        self.flowing = flows.map(|f| grown(f, AROUND));
        self.moving = all.map(|f| grown(f, AROUND));
    }

    /// The whirls kept turning: the grid smears them out as it carries them, so each is pushed
    /// around its own middle a little, the more the faster it turns, up to what the smearing took.
    fn whirl(&mut self, [x0, y0, x1, y1]: [usize; 4], hx: f32, hy: f32) {
        let calmed = (-2.0 * STEP / CALMS).exp();
        let [u, v, ..] = &mut self.fields;
        let turning = &mut self.piling;
        let (xa, ya, xb, yb) = (x0.saturating_sub(1).max(1), y0.saturating_sub(1).max(1), (x1 + 1).min(ACROSS - 2), (y1 + 1).min(DOWN - 2));
        for row in rows([xa, ya, xb, yb]) {
            let (sides, above, below) = around_row(v, &row).with(u, &row);
            for (k, turning) in turning[row].iter_mut().enumerate() {
                *turning = (sides[k + 2] - sides[k]) / (2.0 * hx) - (below[k] - above[k]) / (2.0 * hy);
            }
        }
        for y in (ya + 1)..yb {
            for x in (xa + 1)..xb {
                let i = y * ACROSS + x;
                // Only what turns for good: the faintest whirls are left to die down.
                let turns = ((turning[i].abs() - 0.6) / 2.4).clamp(0.0, 1.0);
                if turns <= 0.0 || self.solid[i] {
                    continue;
                }
                let toward = [(turning[i + 1].abs() - turning[i - 1].abs()) / (2.0 * hx), (turning[i + ACROSS].abs() - turning[i - ACROSS].abs()) / (2.0 * hy)];
                let length = (toward[0] * toward[0] + toward[1] * toward[1]).sqrt();
                if length > 1e-5 {
                    let push = WHIRLS * turns * hx * turning[i] * STEP / length;
                    let before = u[i] * u[i] + v[i] * v[i];
                    u[i] += toward[1] * push;
                    v[i] -= toward[0] * push;
                    // It gives back what the smearing took and no more: a cell is turned, but
                    // made no faster than the fastest of the flows its own was mixed from. Where
                    // nothing is smeared (a jet along a wall or through a gap, the same all along
                    // its way) the push would else outrun the calming and feed the jet for good.
                    let (now, most) = (u[i] * u[i] + v[i] * v[i], before.max(self.unsmeared[i] * calmed));
                    if now > most {
                        let less = (most / now).sqrt();
                        u[i] *= less;
                        v[i] *= less;
                    }
                }
            }
        }
    }

    /// The flow keeps its volume: what flows into a cell flows out of it, so mist pushed aside
    /// goes around and curls in behind, and nothing flows into the scenery. The pressure of the
    /// step before is where the rounds start.
    fn level(&mut self, [x0, y0, x1, y1]: [usize; 4], hx: f32, hy: f32) {
        let [u, v, ..] = &mut self.fields;
        let [left, right, above, below] = &self.ways;
        let (ax, ay) = (1.0 / (hx * hx), 1.0 / (hy * hy));
        // The open ways of a row's cells: to the left, right, above and below.
        let ways = |row: &Range<usize>| [&left[row.clone()], &right[row.clone()], &above[row.clone()], &below[row.clone()]];
        for row in rows([x0, y0, x1, y1]) {
            let [left, right, above, below] = ways(&row);
            let (u, v, whole, solid) = (&mut u[row.clone()], &mut v[row.clone()], &mut self.whole[row.clone()], &self.solid[row]);
            for k in 0..whole.len() {
                if solid[k] {
                    (u[k], v[k]) = (0.0, 0.0);
                }
                // A way into the scenery counts as a way to the cell itself: nothing is pushed into it.
                let ways = ax * (left[k] + right[k]) + ay * (above[k] + below[k]);
                whole[k] = if ways > 0.0 { 1.0 / ways } else { 0.0 };
            }
        }
        for row in rows([x0, y0, x1, y1]) {
            let (sides, above, below) = around_row(u, &row).with(v, &row);
            for (k, piling) in self.piling[row].iter_mut().enumerate() {
                *piling = (sides[k + 2] - sides[k]) / (2.0 * hx) + (below[k] - above[k]) / (2.0 * hy);
            }
        }
        // Each round reads the one picture of the pressure and writes the other, so both have the
        // cells around those stepped.
        for row in rows([x0 - 1, y0 - 1, x1 + 1, y1 + 1]) {
            self.spare[row.clone()].copy_from_slice(&self.pressure[row]);
        }
        for _ in 0..ROUNDS {
            for row in rows([x0, y0, x1, y1]) {
                let [left, right, above, below] = ways(&row);
                let (sides, over, under) = around_row(&self.pressure, &row).all();
                let (piling, whole) = (&self.piling[row.clone()], &self.whole[row.clone()]);
                for (k, next) in self.spare[row].iter_mut().enumerate() {
                    *next = (ax * (left[k] * sides[k] + right[k] * sides[k + 2]) + ay * (above[k] * over[k] + below[k] * under[k]) - piling[k]) * whole[k];
                }
            }
            std::mem::swap(&mut self.pressure, &mut self.spare);
        }
        for row in rows([x0, y0, x1, y1]) {
            let [left, right, above, below] = ways(&row);
            let (sides, over, under) = around_row(&self.pressure, &row).all();
            for (k, (u, v)) in u[row.clone()].iter_mut().zip(&mut v[row]).enumerate() {
                let p = sides[k + 1];
                *u -= (right[k] * (sides[k + 2] - p) + left[k] * (p - sides[k])) / (2.0 * hx);
                *v -= (below[k] * (under[k] - p) + above[k] * (p - over[k])) / (2.0 * hy);
            }
        }
    }

    /// The mist creeps back into a trodden path from its sides, the faster the more of it there is
    /// beside, as a heavy gas spreads over the ground: the path closes from its banks, with an
    /// edge, where it was trodden. The banks spread out the same way.
    fn creep(&mut self, [x0, y0, x1, y1]: [usize; 4], hx: f32, hy: f32, passed: f32) {
        let [left, right, above, below] = &self.ways;
        let (kx, ky) = (CREEPS * passed / (hx * hx), CREEPS * passed / (hy * hy));
        for (field, banks) in [(&mut self.cleared, false), (&mut self.blown, false), (&mut self.fields[EXTRA], true)] {
            // How readily the mist goes between two cells: by how much of it the two have.
            let (rest, by) = if banks { (0.35, 0.5) } else { (1.0, -0.5) };
            for row in rows([x0, y0, x1, y1]) {
                let [left, right, above, below] = [&left[row.clone()], &right[row.clone()], &above[row.clone()], &below[row.clone()]];
                let (sides, over, under) = around_row(field, &row).all();
                for (k, next) in self.spare[row].iter_mut().enumerate() {
                    let f = sides[k + 1];
                    let from = |other: f32, much: f32| much * (rest + by * (f + other)) * (other - f);
                    *next = f + left[k] * from(sides[k], kx) + right[k] * from(sides[k + 2], kx) + above[k] * from(over[k], ky) + below[k] * from(under[k], ky);
                }
            }
            for row in rows([x0, y0, x1, y1]) {
                field[row.clone()].copy_from_slice(&self.spare[row]);
            }
        }
    }

    /// What the step just taken shows, next to what the one before it did (`shown`).
    fn note(&mut self, flat: f32) {
        let [before, now] = &mut self.shown;
        if let Some([x0, y0, x1, y1]) = self.between {
            for (before, now) in before.iter_mut().zip(now.iter()) {
                for row in rows([x0, y0, x1, y1]) {
                    before[row.clone()].copy_from_slice(&now[row]);
                }
            }
        }
        // The cells that flow; when the others were stepped, those too, and the ones noted last
        // that are at rest again.
        let whole = std::mem::take(&mut self.settled) || self.noted.is_none();
        let cells = if whole { both(self.moving, self.noted) } else { self.flowing };
        self.noted = if whole { self.moving } else { both(self.noted, cells) };
        // What the last step changed is painted once more, as that step left it.
        self.unpainted = both(self.unpainted, both(self.between, cells));
        self.between = cells;
        let Some([x0, y0, x1, y1]) = cells else { return };
        let [_, _, x, y, extra, lift] = &self.fields;
        for row in rows([x0, y0, x1, y1]) {
            now[0][row.clone()].copy_from_slice(&x[row.clone()]);
            now[1][row.clone()].copy_from_slice(&y[row.clone()]);
            now[3][row.clone()].copy_from_slice(&lift[row.clone()]);
            for i in row {
                now[2][i] = amount(&self.cleared, &self.blown, &self.solid, extra, x, y, i, flat) - 1.0;
            }
        }
    }

    /// The picture for the GPU, of the fluid `share` of the way from the step before the last to
    /// the last: per cell how far the mist was carried (each way 0.5 for none, 0 and 1 for `REACH`
    /// either way), two fifths of how much of it there is (0.4 at rest), and how much it is
    /// churned up (1 for `CHURNED`), 16 bits each.
    fn paint(&mut self, share: f32) {
        let short = |v: f32| ((v.clamp(0.0, 1.0) * 65535.0) as u16).to_le_bytes();
        let bytes = &mut self.picture.bytes;
        let fresh = bytes.is_empty();
        if fresh {
            // At rest everywhere but where anything is noted.
            *bytes = [short(0.5), short(0.5), short(0.4), short(0.0)].concat().repeat(ACROSS * DOWN);
            self.unpainted = self.noted;
        }
        let Some([x0, y0, x1, y1]) = both(self.unpainted.take(), self.between) else {
            self.picture.version += fresh as u64;
            return;
        };
        let [before, now] = &self.shown;
        for row in rows([x0, y0, x1, y1]) {
            // A field's row, as shown now.
            let shown = |k: usize| before[k][row.clone()].iter().zip(&now[k][row.clone()]).map(|(before, now)| before + (now - before) * share);
            let values = shown(0).zip(shown(1)).zip(shown(2)).zip(shown(3));
            for (texel, (((x, y), more), lift)) in bytes[row.start * 8..row.end * 8].as_chunks_mut::<8>().0.iter_mut().zip(values) {
                let [x, y, more, lift] = [0.5 + 0.5 * x / REACH, 0.5 + 0.5 * y / REACH, 0.4 * (1.0 + more), lift / CHURNED].map(short);
                *texel = [x[0], x[1], y[0], y[1], more[0], more[1], lift[0], lift[1]];
            }
        }
        self.picture.version += 1;
    }
}

/// The curl a boat's side leaves now, where the hull narrows to the stern, if it has sailed far enough
/// since the last: by turns one side and the other. As a footfall's place, heading, side, strength and width.
fn curl(hull: &Hull, speed: [f32; 2], body: &mut Body, flat: f32) -> Option<([f32; 2], [f32; 2], f32, f32, f32)> {
    if body.walked < TRAIL_CURLS {
        return None;
    }
    body.walked = (body.walked - TRAIL_CURLS).min(TRAIL_CURLS);
    body.side = -body.side;
    let pace = speed[0].hypot(speed[1]).max(1e-3);
    let heading = speed.map(|v| v / pace);
    let (back, aside) = (-0.75 * hull.half[0], (0.7 * hull.half[1] + 0.8 * SIDE_CLEARS) * body.side);
    let at = [hull.at[0] + heading[0] * back - heading[1] * aside, hull.at[1] + (heading[1] * back + heading[0] * aside) * flat];
    Some((at, heading, body.side, TRAIL_TURNS * body.going * body.going, TRAIL_WIDE))
}

/// The cells of a range of them (left, top, right, bottom), a row at a time.
fn rows([x0, y0, x1, y1]: [usize; 4]) -> impl Iterator<Item = Range<usize>> {
    (y0..=y1).map(move |y| y * ACROSS + x0..y * ACROSS + x1 + 1)
}

/// A field beside a row's cells: the row with a cell more at either end, the row above and the one
/// below. As slices of one length, so that the compiler works several cells at once.
struct Beside<'a>(&'a [f32], &'a [f32], &'a [f32]);

fn around_row<'a>(field: &'a [f32], row: &Range<usize>) -> Beside<'a> {
    Beside(&field[row.start - 1..row.end + 1], &field[row.start - ACROSS..row.end - ACROSS], &field[row.start + ACROSS..row.end + ACROSS])
}

impl<'a> Beside<'a> {
    fn all(self) -> (&'a [f32], &'a [f32], &'a [f32]) {
        (self.0, self.1, self.2)
    }

    /// The cells at the sides from this field, those above and below from another.
    fn with(self, other: &'a [f32], row: &Range<usize>) -> (&'a [f32], &'a [f32], &'a [f32]) {
        let other = around_row(other, row);
        (self.0, other.1, other.2)
    }
}

/// Two cells side by side.
fn two<T>(cells: &[T], i: usize) -> &[T; 2] {
    cells[i..i + 2].try_into().expect("two of them")
}

/// The most `of` two fields' values over some cells (none below 0), eight cells at once.
fn most_of(a: &[f32], b: &[f32], of: impl Fn(f32, f32) -> f32) -> f32 {
    let mut most = [0.0f32; 8];
    let (a8, b8) = (a.chunks_exact(8), b.chunks_exact(8));
    let rest = a8.remainder().iter().zip(b8.remainder()).fold(0.0f32, |m, (&a, &b)| m.max(of(a, b)));
    for (a, b) in a8.zip(b8) {
        for k in 0..8 {
            most[k] = most[k].max(of(a[k], b[k]));
        }
    }
    most.into_iter().fold(rest, f32::max)
}

/// The cells of either: the least range with both in it.
fn both(a: Option<[usize; 4]>, b: Option<[usize; 4]>) -> Option<[usize; 4]> {
    match (a, b) {
        (Some(a), Some(b)) => Some([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]),
        (a, b) => a.or(b),
    }
}

/// How much mist cell `i` has, against 1 at rest: less by what is trodden away, more by the banks
/// the flow carries. The path's edge goes a little with the flow that passes over it (`WOBBLES`
/// of how far that has carried the mist), and comes back as the flow calms.
fn amount(cleared: &[f32], blown: &[f32], solid: &[bool], extra: &[f32], carried_x: &[f32], carried_y: &[f32], i: usize, flat: f32) -> f32 {
    let (x, y) = ((i % ACROSS) as f32, (i / ACROSS) as f32);
    let from = Between::new([x - WOBBLES * carried_x[i] / CELL, y - WOBBLES * carried_y[i] * flat / CELL]);
    (1.0 - from.sample(cleared, solid, cleared[i]) - from.sample(blown, solid, blown[i]) + extra[i]).clamp(LEAST, MOST)
}

/// How much of the mist goes from where `around` gives a cell this share: all of it within half the
/// reach, less toward its rim.
fn middle(share: f32) -> f32 {
    (share * 1.6).min(1.0)
}

/// 0 to 1, starting and ending softly.
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// How much of the mist shoved from a middle a cell takes, by its share of the reach: most a
/// little outside it.
fn bank(share: f32) -> f32 {
    // `share` is exp(−far²) of the cell's distance in reaches: the ring lies at 1.3 of them.
    let far = (-share.max(1e-6).ln()).sqrt();
    (-(far - 1.3) * (far - 1.3) / 0.12).exp()
}

/// A place between four cells: the one at its upper left, and how far it is from that to the next.
struct Between {
    cell: usize,
    share: [f32; 2],
}

impl Between {
    fn new(at: [f32; 2]) -> Between {
        let x = at[0].clamp(0.0, (ACROSS - 1) as f32 - 1e-3);
        let y = at[1].clamp(0.0, (DOWN - 1) as f32 - 1e-3);
        let (x0, y0) = (x as usize, y as usize);
        Between { cell: y0 * ACROSS + x0, share: [x - x0 as f32, y - y0 as f32] }
    }

    /// A field's value there; the scenery's cells count as `own`, the asking cell's value, so
    /// nothing comes out of them.
    #[inline(always)]
    fn sample(&self, field: &[f32], solid: &[bool], own: f32) -> f32 {
        let (above, below) = (two(field, self.cell), two(field, self.cell + ACROSS));
        // Mostly there is nothing around to mix.
        if own == 0.0 && *above == [0.0; 2] && *below == [0.0; 2] {
            return 0.0;
        }
        let (walls_above, walls_below) = (two(solid, self.cell), two(solid, self.cell + ACROSS));
        let of = |value: f32, wall: bool| if wall { own } else { value };
        let across = |cells: &[f32; 2], walls: &[bool; 2]| {
            let (left, right) = (of(cells[0], walls[0]), of(cells[1], walls[1]));
            left + (right - left) * self.share[0]
        };
        let (top, bottom) = (across(above, walls_above), across(below, walls_below));
        top + (bottom - top) * self.share[1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> Wake<u32> {
        Wake::new(1, Scenery::default())
    }

    fn cell_of(wake: &Wake<u32>, at: [f32; 2]) -> usize {
        ((at[1] / CELL) as i32 - wake.corner[1]) as usize * ACROSS + ((at[0] / CELL) as i32 - wake.corner[0]) as usize
    }

    #[test]
    fn a_walk_treads_a_path_that_closes() {
        let mut wake = open();
        let middle = [512.0, 320.0];
        let who = 1u32;
        assert!(!wake.frame(middle, 0.0, &[(who, [400.0, 320.0], 1.0)], &[], &[], 0.5));
        // Walking to the right at 60 map pixels a second, for two seconds.
        let mut time = 0.0;
        for i in 1..=120 {
            time = i as f64 / 60.0;
            wake.frame(middle, time, &[(who, [400.0 + time as f32 * 60.0, 320.0], 1.0)], &[], &[], 0.5);
        }
        // Behind the walker there is less mist, beside its way more: a path with banks, and as
        // much mist in all as before. Far off nothing.
        let behind = cell_of(&wake, [480.0, 320.0]);
        assert!(wake.cleared[behind] > 0.5, "{}", wake.cleared[behind]);
        let beside = (-8..=8).map(|k| wake.fields[EXTRA][(behind as i32 + k * ACROSS as i32) as usize]).fold(f32::MIN, f32::max);
        assert!(beside > 0.1, "{beside}");
        let all: f32 = wake.fields[EXTRA].iter().sum::<f32>() - wake.cleared.iter().sum::<f32>();
        assert!(all.abs() < 60.0, "{all}");
        let far = cell_of(&wake, [500.0, 120.0]);
        assert!(wake.fields[X][far].abs() < 1.5 && wake.fields[EXTRA][far].abs() < 0.01, "{}", wake.fields[X][far]);
        // Five seconds on the path is still there, where it was trodden.
        for i in 1..=300 {
            wake.frame(middle, time + i as f64 / 60.0, &[(who, [520.0, 320.0], 1.0)], &[], &[], 0.5);
        }
        assert!(wake.cleared[behind] > 0.3, "{}", wake.cleared[behind]);
        // Standing still, it all comes to rest and the picture goes.
        let mut rests = false;
        for i in 301..=12000 {
            rests = !wake.frame(middle, time + i as f64 / 60.0, &[(who, [520.0, 320.0], 1.0)], &[], &[], 0.5);
            if rests {
                break;
            }
        }
        assert!(rests && wake.fields[X].iter().all(|v| *v == 0.0));
    }

    #[test]
    fn the_same_wake_at_any_frame_rate() {
        let run = |rate: f64| {
            let mut wake = open();
            let who = 1u32;
            let frames = (2.0 * rate) as usize;
            for i in 0..=frames {
                let time = i as f64 / rate;
                wake.frame([512.0, 320.0], time, &[(who, [400.0 + time as f32 * 60.0, 320.0], 1.0)], &[], &[], 0.5);
            }
            wake.cleared[cell_of(&wake, [470.0, 320.0])]
        };
        let (slow, fast) = (run(30.0), run(120.0));
        assert!((slow - fast).abs() < 0.15, "{slow:?} {fast:?}");
    }

    #[test]
    fn the_picture_goes_on_evenly_in_uneven_frames() {
        // A jet of mist over open ground, in frames of uneven lengths, none a whole number of
        // steps: what the picture shows goes on by the time each took, not by whole steps.
        let shown = |lengths: &[f64], frames: usize| {
            let mut wake = open();
            let gust = Gust { at: [512.0, 320.0], toward: [1.0, 0.0], reach: 60.0, jet: 120.0, ..Gust::default() };
            wake.frame([512.0, 320.0], 0.0, &[], &[], &[gust], 0.5);
            let i = cell_of(&wake, [512.0, 320.0]);
            let mut time = 0.0;
            lengths.iter().cycle().take(frames).map(|length| {
                time += length;
                wake.frame([512.0, 320.0], time, &[], &[], &[], 0.5);
                (time, (u16::from_le_bytes([wake.picture.bytes[i * 8], wake.picture.bytes[i * 8 + 1]]) as f32 / 65535.0 - 0.5) * 2.0 * REACH)
            }).collect::<Vec<(f64, f32)>>()
        };
        // The same moments in frames of a tenth of a step.
        let even = shown(&[1.0 / 600.0], 800);
        for lengths in [&[0.021, 0.027, 0.024, 0.031][..], &[0.0333, 0.0501, 0.0332, 0.0668], &[0.0166, 0.0167, 0.0168], &[0.007, 0.0095]] {
            for (time, x) in shown(lengths, 24) {
                let there = even.iter().min_by(|a, b| (a.0 - time).abs().total_cmp(&(b.0 - time).abs())).expect("many").1;
                assert!((x - there).abs() < 0.25, "{lengths:?} at {time:.4}: {x} against {there}");
            }
        }
        assert!(even.last().expect("many").1 > 5.0, "the jet carries the mist: {:?}", even.last());
    }

    #[test]
    fn the_picture_follows_the_view_between_steps() {
        // A path is trodden, then the view moves on by a cell in a frame too short for a step:
        // the picture is still there, and of the grid where it lies now.
        let mut wake = open();
        for i in 0..=60 {
            let time = i as f64 / 60.0;
            wake.frame([512.0, 320.0], time, &[(1, [400.0 + time as f32 * 60.0, 320.0], 1.0)], &[], &[], 0.5);
        }
        let trodden = |wake: &Wake<u32>| wake.picture.bytes.chunks_exact(8).position(|t| u16::from_le_bytes([t[4], t[5]]) < 8000).map(|i| i % ACROSS);
        let before = trodden(&wake).expect("a path");
        assert!(wake.frame([512.0 + CELL, 320.0], 1.0 + 0.001, &[(1, [460.0, 320.0], 1.0)], &[], &[], 0.5));
        assert_eq!(trodden(&wake), Some(before - 1));
    }

    #[test]
    fn a_path_is_trodden_while_the_view_follows() {
        // The view's middle goes along with the walker, as the camera does on a walking map: the
        // path lies behind it on the map all the same, and the picture shows it.
        for rate in [60.0, 144.0] {
            let mut wake = open();
            let mut at = [400.0, 320.0];
            for i in 0..=(3.0 * rate) as usize {
                let time = i as f64 / rate;
                at = [400.0 + time as f32 * 60.0, 320.0 + time as f32 * 20.0];
                wake.frame(at, time, &[(1, at, 1.0)], &[], &[], 0.5);
            }
            let behind = cell_of(&wake, [at[0] - 60.0, at[1] - 20.0]);
            assert!(wake.cleared[behind] > 0.5, "at {rate}: {}", wake.cleared[behind]);
            let texel = &wake.picture.bytes[behind * 8..behind * 8 + 8];
            assert!(u16::from_le_bytes([texel[4], texel[5]]) < 14000, "at {rate}: {}", u16::from_le_bytes([texel[4], texel[5]]));
        }
    }

    #[test]
    fn a_wider_walker_treads_a_wider_path() {
        // A walker three times as wide as a man clears the mist far beside its way, where a man's
        // path has long ended.
        let beside = |wide: f32| {
            let mut wake = open();
            for i in 0..=120 {
                let time = i as f64 / 60.0;
                wake.frame([512.0, 320.0], time, &[(1, [400.0 + time as f32 * 60.0, 320.0], wide)], &[], &[], 0.5);
            }
            wake.cleared[cell_of(&wake, [470.0, 320.0 + 20.0])]
        };
        assert!(beside(1.0) < 0.2 && beside(3.0) > 0.6, "{} {}", beside(1.0), beside(3.0));
    }

    #[test]
    fn a_boat_pushes_the_mist_aside_and_a_moored_one_lets_it_rest() {
        let mut wake = open();
        let along = [0.8, 0.6];
        let at = |time: f64| [430.0 + 30.0 * along[0] * time as f32, 290.0 + 30.0 * along[1] * 0.5 * time as f32];
        let hull = |at: [f32; 2]| Hull { at, along, half: [80.0, 40.0] };
        let much = |wake: &Wake<u32>, at: [f32; 2], ahead: f32, aside: f32| {
            let place = [at[0] + ahead * along[0] - aside * along[1], at[1] + 0.5 * (ahead * along[1] + aside * along[0])];
            wake.shown[1][2][cell_of(wake, place)] + 1.0
        };
        for i in 0..=240 {
            let time = i as f64 / 60.0;
            wake.frame([512.0, 320.0], time, &[], &[(1, hull(at(time)))], &[], 0.5);
        }
        let end = at(4.0);
        assert!(hull(end).holds([end[0] + 70.0 * along[0], end[1] + 35.0 * along[1]], 0.5) && !hull(end).holds([end[0], end[1] + 25.0], 0.5));
        // Hardly any under it, right at its bow, far to its sides (farther toward the viewer) and in its
        // trail; all of it still well before the bow, and banks beyond what it cleared.
        for (ahead, aside) in [(0.0, 0.0), (92.0, 0.0), (0.0, -70.0), (0.0, 90.0), (-110.0, 0.0)] {
            assert!(much(&wake, end, ahead, aside) < 0.4, "{ahead}, {aside}: {}", much(&wake, end, ahead, aside));
        }
        assert!((much(&wake, end, 140.0, 0.0) - 1.0).abs() < 0.1, "{}", much(&wake, end, 140.0, 0.0));
        for side in [-1.0, 1.0] {
            let bank = (8..18).map(|k| much(&wake, end, 0.0, side * 10.0 * k as f32)).fold(0.0, f32::max);
            assert!(bank > 1.1, "{side}: {bank}");
        }
        // It stirs the mist at the end that goes first, and in its trail.
        let &[(bow, set_in), (trail, _)] = wake.stirred() else { panic!("one boat") };
        for (place, ahead) in [(bow, 80.0), (trail, -80.0 - TRAIL_LIT)] {
            assert!((place[0] - end[0] - ahead * along[0]).abs() < 1.0 && (place[1] - end[1] - 0.5 * ahead * along[1]).abs() < 1.0, "{place:?}");
        }
        assert_eq!(set_in, 1.0);
        // Moored it bobs, and the mist comes to rest.
        for i in 1..=60 * 60 {
            let time = i as f64 / 60.0;
            wake.frame([512.0, 320.0], 4.0 + time, &[], &[(1, hull([end[0], end[1] + 1.2 * (time as f32 * 2.0).sin()]))], &[], 0.5);
        }
        assert!(wake.moving.is_none() && wake.stirred().is_empty(), "{:?}", wake.state());
    }

    #[test]
    fn a_boat_seen_under_way_has_a_trail_behind_it_and_a_moored_one_none() {
        let hull = |at: [f32; 2]| Hull { at, along: [1.0, 0.0], half: [80.0, 40.0] };
        let sail = |pace: f32| {
            let mut wake = open();
            for i in 0..12 {
                let time = i as f64 / 60.0;
                let bob = if pace == 0.0 { 1.2 * (time as f32 * 2.0).sin() } else { 0.0 };
                wake.frame([512.0, 320.0], time, &[], &[(1, hull([700.0 + pace * time as f32, 320.0 + bob]))], &[], 0.5);
            }
            wake
        };
        // A fifth of a second in, all of the way it came lies behind it, more closed the farther back.
        for pace in [34.0, -34.0] {
            let wake = sail(pace);
            let behind = |far: f32| wake.shown[1][2][cell_of(&wake, [700.0 - far.copysign(pace), 320.0])] + 1.0;
            let far = if pace > 0.0 { 330.0 } else { 220.0 };
            assert!(behind(110.0) < 0.3 && behind(far) < 0.8 && behind(far) > behind(110.0), "{pace}: {} {}", behind(110.0), behind(far));
        }
        assert!(sail(0.0).moving.is_none());
    }

    #[test]
    fn a_walk_sets_in_over_a_moment() {
        // A quarter of a second into its walk a wide unit has cleared little where it set off;
        // after two seconds its path is open.
        let cleared = |frames: usize| {
            let mut wake = open();
            for i in 0..=frames {
                let time = i as f64 / 60.0;
                wake.frame([512.0, 320.0], time, &[(1, [400.0 + time as f32 * 60.0, 320.0], 2.4)], &[], &[], 0.5);
            }
            wake.cleared.iter().fold(0.0f32, |m, v| m.max(*v))
        };
        assert!(cleared(15) < 0.1 && cleared(120) > 0.8, "{} {}", cleared(15), cleared(120));
    }

    #[test]
    fn a_blast_throws_the_mist_outward() {
        let mut wake = open();
        wake.frame([512.0, 320.0], 0.0, &[], &[], &[], 1.0);
        for i in 1..=12 {
            let blasts = if i == 1 { vec![Gust::blast([512.0, 320.0], 1.0)] } else { Vec::new() };
            wake.frame([512.0, 320.0], i as f64 / 60.0, &[], &[], &blasts, 1.0);
        }
        let i = cell_of(&wake, [512.0, 320.0]);
        assert!(wake.fields[X][i + 4] > 0.5 && wake.fields[X][i - 4] < -0.5 && wake.fields[Y][i + 4 * ACROSS] > 0.5, "{} {}", wake.fields[X][i + 4], wake.fields[X][i - 4]);
        assert!(wake.cleared[i] > 0.04 && wake.fields[LIFT][i] > 0.3, "{}", wake.cleared[i]);
    }

    #[test]
    fn a_gust_blows_the_mist_away_for_as_long_as_it_lasts() {
        // Two gusts of the same strength, one brief and one lasting: both empty their middle, the
        // brief one's is back within seconds, the lasting one's is not.
        let left = |lasts: f32, seconds: usize| {
            let mut wake = open();
            let gust = Gust { at: [512.0, 320.0], reach: 20.0, clears: 0.8, lasts, churns: 0.5, ..Gust::default() };
            wake.frame([512.0, 320.0], 0.0, &[], &[], &[], 0.5);
            for i in 1..=seconds * 60 {
                wake.frame([512.0, 320.0], i as f64 / 60.0, &[], &[], if i == 1 { std::slice::from_ref(&gust) } else { &[] }, 0.5);
            }
            let i = cell_of(&wake, [512.0, 320.0]);
            wake.cleared[i] + wake.blown[i]
        };
        assert!(left(0.0, 1) > 0.4 && left(1.0, 1) > 0.4, "{} {}", left(0.0, 1), left(1.0, 1));
        assert!(left(0.0, 6) < 0.08 && left(1.0, 4) > 0.25, "{} {}", left(0.0, 6), left(1.0, 4));
        // A jet blows the mist along its way.
        let mut wake = open();
        wake.frame([512.0, 320.0], 0.0, &[], &[], &[], 0.5);
        wake.frame([512.0, 320.0], 1.0 / 60.0, &[], &[], &[Gust { at: [512.0, 320.0], toward: [1.0, 0.0], reach: 14.0, jet: 100.0, ..Gust::default() }], 0.5);
        for i in 2..=20 {
            wake.frame([512.0, 320.0], i as f64 / 60.0, &[], &[], &[], 0.5);
        }
        let i = cell_of(&wake, [524.0, 320.0]);
        assert!(wake.fields[X][i] > 2.0, "{}", wake.fields[X][i]);
    }

    #[test]
    fn the_picture_shows_the_fluid_as_it_is_at_any_frame_rate() {
        // After a wide blast, while the mist no longer flows but is on its way back: the picture's
        // cells say what the fluid's do, whatever the frame's length.
        for rate in [24.0, 30.0, 46.0, 60.0, 75.0, 120.0, 144.0] {
            let mut wake = open();
            let gust = Gust { at: [512.0, 320.0], reach: 165.0, clears: 1.0, lasts: 0.9, throws: 52.0, whirls: 300.0, churns: 2.6, ..Gust::default() };
            wake.frame([512.0, 320.0], 0.0, &[], &[], &[], 0.5);
            // One step first, so frames of two steps never end on a fourth one.
            wake.frame([512.0, 320.0], 1.0 / 60.0, &[], &[], std::slice::from_ref(&gust), 0.5);
            for i in 1..=(25.0 * rate) as usize {
                wake.frame([512.0, 320.0], 1.0 / 60.0 + i as f64 / rate, &[], &[], &[], 0.5);
            }
            assert!(wake.flowing.is_none() && wake.moving.is_some(), "at {rate}: {:?} {:?}", wake.flowing, wake.moving);
            let worst = (0..ACROSS * DOWN).map(|i| {
                let shown = (u16::from_le_bytes([wake.picture.bytes[i * 8], wake.picture.bytes[i * 8 + 1]]) as f32 / 65535.0 - 0.5) * 2.0 * REACH;
                (shown - wake.fields[X][i]).abs()
            }).fold(0.0f32, f32::max);
            assert!(worst < 1.0, "at {rate}: the picture is {worst} map pixels off");
        }
    }

    #[test]
    fn the_widest_blast_dies_down_too() {
        // The guided missile's blast: its whirls calm and the fluid comes to rest.
        for flat in [0.5, 0.56] {
            // Among scenery: a wall and two crates.
            let mut scenery = Scenery { cols: 400, rows: 200, solid: vec![false; 400 * 200] };
            for (x0, y0, x1, y1) in [(40, 30, 140, 33), (70, 60, 76, 64), (100, 45, 104, 50)] {
                for y in y0..y1 {
                    for x in x0..x1 {
                        scenery.solid[y * 400 + x] = true;
                    }
                }
            }
            let mut wake = Wake::<u32>::new(1, scenery);
            let gust = Gust { at: [512.0, 320.0], reach: 165.0, clears: 1.0, lasts: 0.9, throws: 52.0, whirls: 300.0, churns: 2.6, ..Gust::default() };
            wake.frame([512.0, 320.0], 0.0, &[], &[], &[], flat);
            let mut rests = None;
            for i in 1..=120 * 60 {
                let moving = wake.frame([512.0, 320.0], i as f64 / 60.0, &[], &[], if i == 1 { std::slice::from_ref(&gust) } else { &[] }, flat);
                if !moving && rests.is_none() && i > 1 {
                    rests = Some(i / 60);
                }
            }
            assert!(rests.is_some_and(|s| s < 100), "flat {flat}: {rests:?}");
        }
    }

    #[test]
    fn nothing_flows_into_the_scenery() {
        // A wall across the walker's way: the mist beyond it stays as it was.
        let mut scenery = Scenery { cols: 400, rows: 200, solid: vec![false; 400 * 200] };
        for y in 0..200 {
            for x in (500.0 / CELL) as usize..(500.0 / CELL) as usize + 3 {
                scenery.solid[y * 400 + x] = true;
            }
        }
        let mut wake = Wake::new(1, scenery);
        let who = 1u32;
        for i in 0..=90 {
            let time = i as f64 / 60.0;
            wake.frame([512.0, 320.0], time, &[(who, [430.0 + time as f32 * 40.0, 320.0], 1.0)], &[], &[], 0.5);
        }
        let near = cell_of(&wake, [480.0, 320.0]);
        let beyond = cell_of(&wake, [520.0, 320.0]);
        assert!(wake.cleared[near] > 0.2, "{}", wake.cleared[near]);
        assert!(wake.fields[EXTRA][beyond].abs() < 0.02 && wake.cleared[beyond] < 0.02 && wake.fields[U][beyond].abs() < 0.5, "{} {}", wake.fields[EXTRA][beyond], wake.fields[U][beyond]);
    }

    #[test]
    fn the_drift_goes_around_the_scenery() {
        // A crate in a drift to the right: the mist is held up before it and sped on behind it,
        // by about the crate's size, and is as over open ground far from it.
        let (cols, rows) = (80, 60);
        let mut scenery = Scenery { cols, rows, solid: vec![false; cols * rows] };
        for y in 26..34 {
            for x in 36..44 {
                scenery.solid[y * cols + x] = true;
            }
        }
        let ahead = scenery.drift([1.0, 0.0], 0.5);
        let (before, behind, beside, far) = (ahead[30 * cols + 34], ahead[30 * cols + 45], ahead[18 * cols + 40], ahead[5 * cols + 5]);
        assert!(before < -1.5 && behind > 1.5 && beside.abs() < 0.5 && far.abs() < 0.3, "{before} {behind} {beside} {far}");
        // The drift itself there (its way less what it is held up by): none into the crate's face.
        let into = 1.0 + (ahead[30 * cols + 35] - ahead[30 * cols + 34]);
        assert!(into.abs() < 0.45, "{into}");
        assert!(Scenery { cols, rows, solid: vec![false; cols * rows] }.drift([1.0, 0.0], 0.5).iter().all(|v| *v == 0.0));
    }

    #[test]
    fn it_comes_to_rest_after_the_view_moved() {
        // Blasts while the view goes to and fro, as it does when the player scrolls a battle: what
        // the grid's move puts on its rim must not keep the fluid flowing once all is quiet.
        for (flat, rate) in [(0.3, 60), (0.4, 20), (0.5, 60), (0.56, 30), (0.65, 60), (0.8, 20), (1.0, 60)] {
            let mut wake = open();
            let mut rests = None;
            for i in 0..=90 * rate {
                let time = i as f32 / rate as f32;
                let middle = if time < 8.0 { [512.0 + 150.0 * (time * 0.9).sin(), 320.0 + 60.0 * (time * 0.7).cos()] } else { [512.0, 320.0] };
                // Wide blasts at the two places the grid's edge passes over.
                let gust = Gust { at: [if i % (4 * rate) == 0 { 80.0 } else { 940.0 }, 320.0], reach: 165.0, clears: 1.0, lasts: 0.9, throws: 52.0, whirls: 300.0, churns: 2.6, ..Gust::default() };
                let moving = wake.frame(middle, time as f64, &[], &[], if time < 8.0 && i % (2 * rate) == 0 { std::slice::from_ref(&gust) } else { &[] }, flat);
                if time > 8.0 && !moving && rests.is_none() {
                    rests = Some(time - 8.0);
                }
            }
            assert!(rests.is_some_and(|s| s < 70.0), "flat {flat} at {rate}: {rests:?}");
        }
    }

    #[test]
    fn it_comes_to_rest_among_scattered_scenery() {
        // Rubble: scattered solid cells with ways one cell wide between them, where a jet along a
        // wall or through a gap is carried on unsmeared. Whoever walks there must leave no flow
        // that feeds itself: none faster than what moved it, and all at rest soon after.
        for seed in [0u32, 4, 7] {
            let (cols, rows) = (ACROSS, DOWN);
            let mut scenery = Scenery { cols, rows, solid: vec![false; cols * rows] };
            for y in 20..70 {
                for x in 40..130 {
                    let hash = (x as u32 * 73856093) ^ (y as u32 * 19349663) ^ (seed * 83492791);
                    scenery.solid[y * cols + x] = (hash >> 7) % 100 < 22 + 3 * seed;
                }
            }
            let mut wake = Wake::<u32>::new(1, scenery);
            let middle = [528.0, 336.0];
            // Four walkers going to and fro through it at 60 map pixels a second, for 20 s.
            let at = |who: u32, time: f32| {
                let a = (seed * 7 + who * 13) as f32;
                let (cx, cy) = (500.0 + 90.0 * (a * 1.3).sin(), 260.0 + 50.0 * (a * 2.1).cos());
                let along = 150.0 - (time * 60.0 % 600.0 - 300.0).abs();
                [cx + (a * 0.9).cos() * along, cy + 0.5 * (a * 0.9).sin() * along]
            };
            let (mut fastest, mut rests) = (0.0f32, None);
            for i in 0..=80 * 60 {
                let time = i as f32 / 60.0;
                let feet: Vec<(u32, [f32; 2], f32)> = (0..4).map(|who| (who, at(who, time.min(20.0)), 1.0)).collect();
                let moving = wake.frame(middle, time as f64, &feet, &[], &[], 0.5);
                fastest = fastest.max(wake.state().0);
                if time > 20.0 && !moving && rests.is_none() {
                    rests = Some(time - 20.0);
                }
            }
            assert!(fastest < 400.0 && rests.is_some_and(|s| s < 60.0), "rubble {seed}: fastest {fastest}, rests {rests:?}");
        }
    }

    /// Not a check: pictures of a walk and a blast seen from above, for looking at the fluid's
    /// motion (`Runtime/Mist.md`, "The fluid"). Run with `MIST_PREVIEW=<folder>` and `--ignored`.
    #[test]
    #[ignore]
    fn preview() {
        let Some(folder) = std::env::var_os("MIST_PREVIEW").map(std::path::PathBuf::from) else { return };
        let mut scenery = Scenery { cols: 400, rows: 200, solid: vec![false; 400 * 200] };
        for y in (345.0 / CELL) as usize..(375.0 / CELL) as usize {
            for x in (600.0 / CELL) as usize..(650.0 / CELL) as usize {
                scenery.solid[y * 400 + x] = true;
            }
        }
        let mut wake = Wake::new(1, scenery);
        let (who, flat) = (1u32, 0.5);
        let (mut longest, mut all) = (0.0f32, 0.0f32);
        for i in 0..=600 {
            let time = i as f64 / 60.0;
            // To the right for three seconds, then down and to the right past the crate, then standing.
            let t = time as f32;
            let at = if t < 3.0 { [330.0 + 60.0 * t, 300.0] } else if t < 5.5 { [510.0 + 42.0 * (t - 3.0), 300.0 + 21.0 * (t - 3.0)] } else { [615.0, 352.5] };
            let blasts = if i == 400 { vec![Gust::blast([450.0, 270.0], 1.0)] } else { Vec::new() };
            let started = std::time::Instant::now();
            wake.frame([512.0, 320.0], time, &[(who, at, 1.0)], &[], &blasts, flat);
            longest = longest.max(started.elapsed().as_secs_f32() * 1000.0);
            all += started.elapsed().as_secs_f32() * 1000.0;
            if i % 30 == 0 {
                // Around the walk, six times as large: how much mist (brightness) with stripes that go
                // with the flow, what is churned up redder, the scenery blue.
                let (x0, y0, w, h, by) = ((256.0 / CELL) as usize, (176.0 / CELL) as usize, (512.0 / CELL) as usize, (256.0 / CELL) as usize, 9);
                let mut bgra = vec![0u8; w * by * h * by * 4];
                let [_, _, x, y, extra, lift] = &wake.fields;
                for (k, pixel) in bgra.chunks_exact_mut(4).enumerate() {
                    let at = [x0 as f32 + (k % (w * by)) as f32 / by as f32, y0 as f32 + (k / (w * by)) as f32 / by as f32];
                    let i = at[1] as usize * ACROSS + at[0] as usize;
                    let much = 0.4 * amount(&wake.cleared, &wake.blown, &wake.solid, extra, x, y, i, flat);
                    let from = Between::new(at);
                    let carried = [from.sample(x, &wake.solid, 0.0), from.sample(y, &wake.solid, 0.0)];
                    let from = [at[0] * CELL - carried[0], at[1] * CELL / flat - carried[1]];
                    let stripes = 0.5 + 0.25 * ((from[0] * 0.35).sin() + (from[1] * 0.35).sin());
                    let grey = 255.0 * (much * (0.55 + 0.9 * stripes)).min(1.0);
                    let churned = Between::new(at).sample(lift, &wake.solid, 0.0) / CHURNED;
                    let colour = if wake.solid[i] { [200.0, 60.0, 30.0] } else { [grey * (1.0 - churned), grey * (1.0 - 0.6 * churned), grey] };
                    pixel.copy_from_slice(&[colour[0] as u8, colour[1] as u8, colour[2] as u8, 255]);
                }
                crate::platform::mac::display::save_bmp_bgra(&folder.join(format!("{:03}.bmp", i / 30)), &bgra, w * by, h * by).expect("the folder exists");
            }
        }
        eprintln!("preview: a frame's fluid took {:.3} ms, the longest {longest:.2} ms", all / 601.0);
    }
}
