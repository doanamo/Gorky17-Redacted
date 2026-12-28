//! blood.rs: the blood of a hit as a liquid (Direct3D on Metal only, in battles only).
//!
//! **How** (`Runtime/Blood.md`): a hit throws a spray of particles that hold together as a liquid
//! does (spray.rs). What reaches the ground becomes part of a thin film of blood there, which
//! spreads, runs together and dries (film.rs) and stays for the rest of the battle. The film is
//! drawn over the painted scenery before anything stands on it, as the scorch marks (scorch.rs);
//! what still flies is drawn after the bodies, as one surface.
//!
//! The game's own particles go on unseen (game/motion/blood.rs), and nothing here uses its `rand`.

use std::cell::{Cell, RefCell};

use bridge::battle::{BATTLE_RUNNING, GRID_ORIGIN, GRID_X_AXIS, GRID_Y_AXIS};
use bridge::characters::Character;
use bridge::models::{PERSPECTIVE, WORLD_TRANSFORM};
use bridge::world::Point;

use crate::game::battle::unit_cards::grid_on_map;
use crate::render::background_plane::map_part;
use crate::render::fire::{self, METRES_TALL, Vector, Ways, times};
use crate::render::fire_burst::{tall, world};
use crate::render::ground;
use crate::render::renderer::{Mem, Renderer};
use crate::render::scorch::painted_ground;
use crate::render::shadows::map::{point_values, transform_values};
use crate::render::zoom::View;

pub mod bodies;
pub mod film;
pub mod spray;

use film::{CELL, CELLS, Film, PATCH, TILES};
use spray::{Landed, Spray};

/// A step of both liquids, in seconds, and the most of them in a frame.
pub const STEP: f32 = 1.0 / 120.0;
const MOST_STEPS: u32 = 8;
/// A tile's side in metres: a man is two tiles tall (fire_burst.rs).
pub const TILE: f32 = METRES_TALL / 2.0;
/// The most hits whose blood is in flight at once: the oldest lands at once.
const MOST: usize = 12;
/// How high the ground's painted relief is taken to be, from its dark cracks to its bright tops (mm).
const RELIEF: f32 = 1.7;
/// How far around a map pixel its brightness is compared with the ground's, in map pixels.
const AROUND: usize = 4;
/// How long a speck in flight is drawn along its way, in seconds, as a picture is exposed for a moment.
const EXPOSED: f32 = 0.007;

/// The corners of the battle's tiles, for the ground's painted height over the battle's floor.
pub const CORNERS: usize = TILES + 1;

/// The painted ground's height at the corners of the tiles, found where it is first asked for.
struct Heights {
    found: Vec<Cell<Option<f32>>>,
    changed: Cell<bool>,
    /// What a tile is long in the units of the location's ground (ground.rs), once one is known.
    tile: Cell<f32>,
}

impl Heights {
    fn new() -> Heights {
        Heights { found: vec![Cell::new(None); CORNERS * CORNERS], changed: Cell::new(true), tile: Cell::new(0.0) }
    }

    /// The height at a corner, in metres; 0 where it can't be told.
    fn corner(&self, x: usize, y: usize) -> f32 {
        let (x, y) = (x.min(TILES), y.min(TILES));
        let cell = &self.found[y * CORNERS + x];
        cell.get().unwrap_or_else(|| {
            let up = painted_ground((x as f64, y as f64)).map_or(0.0, |g| {
                self.tile.set(g.tile);
                g.up / g.tile * TILE
            });
            cell.set(Some(up));
            self.changed.set(true);
            up
        })
    }

    /// The height at a place (metres from the grid's corner).
    fn at(&self, place: [f32; 2]) -> f32 {
        let [x, y] = place.map(|v| (v / TILE).clamp(0.0, TILES as f32 - 1e-3));
        let (i, j, s, t) = (x as usize, y as usize, x.fract(), y.fract());
        let row = |j| self.corner(i, j) * (1.0 - s) + self.corner(i + 1, j) * s;
        row(j) * (1.0 - t) + row(j + 1) * t
    }
}

/// Liquid in flight for the renderer (blood.metal, `BloodDrop`): where it is on screen (game
/// pixels) and its depth there, its radius, how far it is drawn out to either side, and how thick it is (cm).
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Drawn {
    pub at: [f32; 2],
    pub depth: f32,
    pub radius: f32,
    pub along: [f32; 2],
    pub thick: f32,
    pub unused: f32,
}

/// What the film's draw needs (`Renderer::blood_film`).
pub struct Sheet {
    /// The camera as seen from the grid (`Ways::through`), and the projection's size.
    pub camera: [Vector; 4],
    pub screen: [f32; 2],
    pub flat: bool,
    pub ground: ground::Ground,
    /// A metre in the units of `ground`, and how far over or under its ground the film still lies there: whole up to
    /// the first, gone from the second.
    pub metre: f32,
    pub lies: [f32; 2],
    /// The clock the film's cells were wetted by.
    pub now: f32,
    /// The map points the blood lies within: left, top, right, bottom.
    pub bounds: [f32; 4],
    /// The patches that changed (`Film::pictures`), and the heights, if they did.
    pub changed: Vec<([usize; 2], Vec<[u16; 2]>)>,
    pub heights: Option<Vec<f32>>,
    /// Nothing of an earlier sheet is left in it.
    pub new: bool,
}

struct State {
    sprays: Vec<Spray>,
    film: Film,
    heights: Heights,
    /// The map (`ground::Found::key`) all of this is on.
    key: u64,
    /// The clock (it stands still while the location isn't drawn), and what is left of the last frame's time for a step.
    now: f32,
    left: f32,
    last: Option<f64>,
    hits: u32,
    /// How bright the ground is where blood last flew (linear, 0 to 1).
    light: f32,
    new: bool,
}

impl State {
    fn new() -> State {
        State { sprays: Vec::new(), film: Film::new(), heights: Heights::new(), key: 0, now: 1.0, left: 0.0, last: None, hits: 0, light: 0.2, new: true }
    }
}

thread_local! {
    /// None until blood flows in the location.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Whether a hit's blood is this one now, and not the game's.
pub fn wanted() -> bool {
    let s = crate::state();
    !s.original_blood && s.direct3d && BATTLE_RUNNING.get() != 0
        && s.ddraw.metal.as_ref().is_some_and(|m| m.plane_wanted()) && ground::now().is_some()
}

/// A location was loaded (depth_calibration.rs).
pub fn new_location() {
    bodies::new_location();
    STATE.set(None);
}

/// The battle's grid as the world has it: its corner, and the ways of a metre along it, down it and up.
fn grid() -> Option<fire::Frame> {
    let (matrix, _) = transform_values(WORLD_TRANSFORM);
    let along = |axis: Point| times(&matrix, point_values(axis)).map(|v| v / TILE);
    let sides = [along(GRID_X_AXIS), along(GRID_Y_AXIS)];
    let up = if PERSPECTIVE.get() {
        [0.0, tall() / METRES_TALL, 0.0]
    } else {
        // The flattened world: the floor is upright in it, as the picture shows it, and height is
        // nearness alone. Up the picture a metre is as long as the floor's slant leaves of it.
        let [across, down] = sides.map(fire::length);
        [0.0, (across * across - down * down).max(0.0).sqrt(), times(&matrix, [0.0, 0.0, metre()])[2]]
    };
    let frame = fire::Frame { corner: world(GRID_ORIGIN), sides: [sides[0], sides[1], up] };
    let there = frame.cells([1.0, 1.0, 1.0]).iter().chain(frame.sides.iter().flatten()).chain(&frame.corner).all(|v| v.is_finite());
    there.then_some(frame)
}

/// A metre in the game's own units.
fn metre() -> f32 {
    fire::length(point_values(GRID_X_AXIS)) / TILE
}

/// A character is hit: blood from a wound `high` (in the game's own units) over the point `at`, away from
/// the point `toward` on the attacker's side, `much` of it (1: the usual). False if it can't be shown.
pub fn hit(at: Vector, high: f32, toward: Vector, much: f32) -> bool {
    let Some(grid) = grid() else { return false };
    let place = |p: Vector| grid.cells(fire::sub(p, grid.corner));
    let (from, side) = (place(at), place(toward));
    spill([from[0], from[1], from[2] + high / metre()], [from[0] - side[0], from[1] - side[1]], much)
}

/// Blood from a wound at `from` (metres from the grid's corner), the way `away`.
fn spill(from: Vector, away: [f32; 2], much: f32) -> bool {
    let Some(found) = ground::now().filter(|_| wanted()) else { return false };
    let far = away[0].hypot(away[1]);
    if !from.iter().chain(&away).all(|v| v.is_finite()) {
        return false;
    }
    let away = if far > 1e-4 { away.map(|v| v / far) } else { [1.0, 0.0] };
    STATE.with_borrow_mut(|s| {
        if s.as_ref().is_none_or(|s| s.key != found.key) {
            *s = Some(State { key: found.key, ..State::new() });
        }
        let s = s.as_mut().expect("just made");
        s.hits += 1;
        if crate::state().log_fire {
            eprintln!("gorky17: blood: hit {} at {from:.2?} m of the grid, away {away:.2?}, {much:.2} of the usual, the ground {:.3} m up", s.hits, s.heights.at([from[0], from[1]]));
        }
        s.light = brightness([from[0], from[1]]).unwrap_or(s.light);
        if s.sprays.len() >= MOST {
            s.sprays.remove(0);
        }
        s.sprays.push(Spray::new(s.hits, from, away, much));
    });
    true
}

/// Blood spilt on the battle's tile `x`, `y` as by a hit from its left (testing/save_repair.rs, `bleed`); false if it can't be.
pub fn test_hit(x: i32, y: i32) -> bool {
    spill([(x as f32 + 0.5) * TILE, (y as f32 + 0.5) * TILE, 0.9], [1.0, 0.0], 1.0)
}

/// Blood from a character as by a hit from its left (testing/save_repair.rs, `bleed`); false if it can't be.
pub fn test_wound(who: Character) -> bool {
    let (Some(grid), Some([x, y, z, _])) = (grid(), who.placement()) else { return false };
    let (matrix, translation) = transform_values(WORLD_TRANSFORM);
    let p = times(&matrix, [x.get(), y.get(), z.get()]);
    let from = grid.cells(fire::sub(std::array::from_fn(|k| p[k] + translation[k]), grid.corner));
    spill([from[0], from[1], from[2] + 0.9], [1.0, 0.0], bodies::much(who))
}

/// The mean brightness (linear) of the map within a tile of a place (metres from the grid's corner).
fn brightness(place: [f32; 2]) -> Option<f32> {
    let [x, y] = grid_on_map((place[0] / TILE) as f64, (place[1] / TILE) as f64)?;
    let size = ground::now()?.size;
    let within = |v: f32, most: f32| v.clamp(0.0, most) as usize;
    let rect = [within(x - 50.0, size[0]), within(y - 30.0, size[1]), within(x + 50.0, size[0]), within(y + 30.0, size[1])];
    if rect[0] >= rect[2] || rect[1] >= rect[3] {
        return None;
    }
    let (colours, _) = map_part(rect);
    Some(colours.iter().map(|&c| shade(c).powf(2.2)).sum::<f32>() / colours.len() as f32)
}

/// How bright a map pixel (565) is, 0 to 1, as shown.
fn shade(c: u16) -> f32 {
    0.21 * (c >> 11) as f32 / 31.0 + 0.72 * (c >> 5 & 63) as f32 / 63.0 + 0.07 * (c & 31) as f32 / 31.0
}

/// How the ground lies in a patch of the film (mm): the painted ground's dark places are its cracks.
fn bed([column, row]: [usize; 2]) -> Vec<f32> {
    let flat = || vec![0.0; PATCH * PATCH];
    // The patch's corners on the map; within it the picture is even enough.
    let corner = |i: usize, j: usize| grid_on_map(((column + i) * PATCH) as f64 / CELLS as f64, ((row + j) * PATCH) as f64 / CELLS as f64);
    let (Some(a), Some(b), Some(c), Some(d), Some(found)) = (corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1), ground::now()) else { return flat() };
    let edge = |k: usize, pick: fn(f32, f32) -> f32| pick(pick(a[k], b[k]), pick(c[k], d[k]));
    let room = AROUND as f32 + 2.0;
    let within = |v: f32, k: usize| v.clamp(0.0, found.size[k]) as usize;
    let rect = [within(edge(0, f32::min) - room, 0), within(edge(1, f32::min) - room, 1), within(edge(0, f32::max) + room, 0), within(edge(1, f32::max) + room, 1)];
    let (wide, high) = (rect[2].saturating_sub(rect[0]), rect[3].saturating_sub(rect[1]));
    if wide < 4 || high < 4 || wide * high > 1 << 20 {
        return flat();
    }
    let shades: Vec<f32> = map_part(rect).0.iter().map(|&c| shade(c)).collect();
    // Sums over everything up and left, for the mean around each pixel.
    let mut sums = vec![0.0f32; (wide + 1) * (high + 1)];
    for y in 0..high {
        let mut line = 0.0;
        for x in 0..wide {
            line += shades[y * wide + x];
            sums[(y + 1) * (wide + 1) + x + 1] = sums[y * (wide + 1) + x + 1] + line;
        }
    }
    let over: Vec<f32> = (0..wide * high).map(|n| {
        let (x, y) = (n % wide, n / wide);
        let (x0, x1, y0, y1) = (x.saturating_sub(AROUND), (x + AROUND + 1).min(wide), y.saturating_sub(AROUND), (y + AROUND + 1).min(high));
        let sum = sums[y1 * (wide + 1) + x1] - sums[y0 * (wide + 1) + x1] - sums[y1 * (wide + 1) + x0] + sums[y0 * (wide + 1) + x0];
        let mean = sum / ((x1 - x0) * (y1 - y0)) as f32;
        // By how much darker or brighter it is than what is around it.
        ((shades[n] - mean) / (mean + 0.06)).clamp(-0.5, 0.5) * RELIEF
    }).collect();
    (0..PATCH * PATCH).map(|n| {
        let (s, t) = ((n % PATCH) as f32 / PATCH as f32, (n / PATCH) as f32 / PATCH as f32);
        let on = |k: usize| (a[k] * (1.0 - s) + b[k] * s) * (1.0 - t) + (c[k] * (1.0 - s) + d[k] * s) * t - rect[k] as f32 - 0.5;
        let (x, y) = (on(0).clamp(0.0, wide as f32 - 1.001), on(1).clamp(0.0, high as f32 - 1.001));
        let (i, j, s, t) = (x as usize, y as usize, x.fract(), y.fract());
        let line = |j: usize| over[j * wide + i] * (1.0 - s) + over[j * wide + i + 1] * s;
        line(j) * (1.0 - t) + line(j + 1) * t
    }).collect()
}

impl State {
    /// Both liquids go on by the time since the last frame.
    fn go_on(&mut self) {
        let clock = crate::state().frame_time().as_secs_f64();
        let gone = self.last.map_or(0.0, |last| (clock - last).clamp(0.0, 0.25) as f32);
        self.last = Some(clock);
        self.left = (self.left + gone).min(MOST_STEPS as f32 * STEP);
        let mut landed: Vec<Landed> = Vec::new();
        while self.left >= STEP {
            self.left -= STEP;
            self.now += STEP;
            for spray in &mut self.sprays {
                spray.step(STEP, |place| self.heights.at(place), &mut landed);
            }
            for l in landed.drain(..) {
                self.film.land(l.at, l.way, l.volume, self.now, &bed);
            }
            if self.film.flows() {
                self.film.step(STEP, self.now, &bed);
            }
        }
        self.now += if self.sprays.is_empty() && !self.film.flows() { std::mem::take(&mut self.left) } else { 0.0 };
        self.sprays.retain(|s| !s.over());
    }
}

/// The film over the scenery just drawn (background_plane.rs), once a frame; both liquids go on before it.
pub fn draw(renderer: &mut Renderer, target: Mem, depth: Mem, view: View, clip: [i32; 4]) {
    STATE.with_borrow_mut(|state| {
        let Some(s) = state.as_mut() else { return };
        let Some(found) = ground::now().filter(|f| f.key == s.key && BATTLE_RUNNING.get() != 0) else { return };
        s.go_on();
        let Some([left, top, right, bottom]) = s.film.bounds() else { return };
        let (Some(ways), Some(grid)) = (Ways::now().filter(|_| !crate::state().original_blood), grid()) else { return };
        // The corners of the rectangle around it, on the ground.
        let tiles = |v: usize| (v * PATCH) as f32 / CELLS as f32 * TILE;
        let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for [x, y] in [[left, top], [right, top], [left, bottom], [right, bottom]] {
            // Behind the camera: all of the map.
            let Some([x, y, _]) = ways.screen(grid.world([tiles(x), tiles(y), 0.0])) else {
                bounds = [0.0, 0.0, found.size[0], found.size[1]];
                break;
            };
            let [x, y] = view.map_point([x, y]);
            bounds = [bounds[0].min(x), bounds[1].min(y), bounds[2].max(x), bounds[3].max(y)];
        }
        // (The ground may stand a little over the grid or under it.)
        let room = 40.0;
        let bounds = [bounds[0] - room, bounds[1] - room, bounds[2] + room, bounds[3] + room];
        let metre = s.heights.tile.get() / TILE;
        let step = found.ground.step_up(found.step);
        let sheet = Sheet {
            camera: ways.through(&grid),
            screen: ways.size(),
            flat: ways.flat(),
            ground: found.ground,
            metre,
            lies: [(0.18 * metre).max(1.5 * step), (0.40 * metre).max(3.0 * step)],
            now: s.now / film::TIME_STEP,
            bounds,
            changed: s.film.pictures(),
            heights: s.heights.changed.take().then(|| s.heights.found.iter().map(|h| h.get().unwrap_or(0.0)).collect()),
            new: std::mem::take(&mut s.new),
        };
        renderer.blood_film(target, depth, &sheet, view, clip);
    });
}

/// What still flies, after the 3D scene's bodies (render/shadows/penumbra.rs, `upload`).
pub fn pass() {
    let state = crate::state();
    if state.original_blood || crate::render::original_look::drawing() {
        return;
    }
    let (drops, light) = STATE.with_borrow(|s| {
        let Some(s) = s.as_ref().filter(|s| !s.sprays.is_empty()) else { return (Vec::new(), 0.0) };
        let (Some(ways), Some(grid)) = (Ways::now(), grid()) else { return (Vec::new(), 0.0) };
        // (Each a little further than its last step, by the time left for the next.)
        let drawn = s.sprays.iter().flat_map(|spray| &spray.drops).filter_map(|d| {
            let at: Vector = std::array::from_fn(|k| d.at[k] + d.way[k] * s.left);
            let [x, y, depth] = ways.screen(grid.world(at))?;
            let [x2, y2, _] = ways.screen(grid.world(std::array::from_fn(|k| at[k] - d.way[k] * EXPOSED)))?;
            // A ball of its volume (cm).
            let radius = (d.volume * 0.75 / std::f32::consts::PI).cbrt();
            let (pixels, _) = ways.length(grid.world(at), 0.01 * fire::length(grid.sides[0]));
            Some(Drawn { at: [x, y], depth, radius: radius * pixels, along: [0.5 * (x2 - x), 0.5 * (y2 - y)], thick: radius, unused: 0.0 })
        });
        (drawn.collect::<Vec<_>>(), s.light)
    });
    if drops.is_empty() {
        return;
    }
    let Some((target, depth)) = state.ddraw.target_and_depth() else { return };
    if let Some(m) = state.ddraw.metal.as_mut() {
        m.blood_spray(target, depth, &drops, light);
    }
}

/// The film's side in metres, for the shader.
pub const SIDE: f32 = film::ACROSS as f32 * CELL;
