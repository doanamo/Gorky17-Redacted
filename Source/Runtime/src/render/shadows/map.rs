//! render/shadows/map.rs: shadow maps for the Direct3D path (`Runtime/Light.md`, "Shadow maps"). So far: the
//! scenery's depth line.
//!
//! **Why a line is needed:** a character pixel's camera position follows exactly from its screen
//! position and depth (camera z = −screen z). The scenery's depth is the location's depth
//! picture, which the game writes into the Z-buffer as A · value / 65536 + B with A and B from
//! the location's settings (`measure_zbuffer_depths`, `f_0040bba0`); a location without settings
//! (the first battle) gets A = 1, B = 0, and its picture's encoding differs from the characters'
//! depth (scenery Z = 0.9047 · camera depth + 0.0902 there). Nothing in the game's data gives that
//! line, so it is measured while the game runs.
//!
//! **The calibration:** each caster's feet stand on the ground, so the scenery's depth under the
//! feet belongs to the same point as the feet's camera depth. `note_feet` (from
//! render/shadows/penumbra.rs, when a caster is registered) keeps the feet until the caster's first draw;
//! `before_draw` (ddraw.rs, at each Direct3D draw) then reads the Z-buffer in guest memory under
//! them, where the game has written only the scenery's depths this frame. Each distinct pair is a
//! sample (`Calibration`) unless scenery before the feet hides them; the line is fitted to them,
//! leaving out feet over a step in the depth picture, and the shadows follow it (`scenery_line`). A
//! new location (`new_location`, from depth_calibration.rs) starts again. The walk's orthographic
//! camera flattens the world: the ground faces the camera (all feet at about one depth, height toward
//! the camera), so there only the offset is measured (`note_feet`).

use bridge::location::DRAWING_OBJECT;
use super::ramps;
use crate::render::zoom::View;
use crate::render::clouds;
use bridge::models::{MESH_EYE, MESH_EYE_IS_POINT, MESH_TRANSFORM, MeshFaces, PERSPECTIVE, PERSPECTIVE_SCALE, SHADOW_PASS, Transform, VIEW_TRANSFORM};
use bridge::program::CURRENT_SCREEN;
use bridge::renderer::{PROJECTION_HEIGHT, PROJECTION_WIDTH, view_setup_c};
use bridge::shadows::ShadowCasters;
use bridge::software::set_stipple_opacity;
use bridge::world::{Point, WorldObject};
use bridge::{Flow, place};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

/// A caster: the object drawn (None when the game names none).
type Object = Option<WorldObject>;

/// An object for the log, as a hex number.
pub fn object_hex(object: Object) -> String {
    object.map_or("0x0".into(), |o| format!("{:#x}", place(o)))
}

/// The samples kept per location (the oldest go first).
const MAX_SAMPLES: usize = 2048;
/// A sample counts for the line when it lies within this of it (Z units: feet hidden behind
/// scenery lie far off, 0.02–0.3).
const KEEP: f32 = 0.01;
/// A caster's own offset from the line (`feet_offset`) counts up to this (Z units). Wider than
/// `KEEP`: a Garcia of the Trabant battle stands on open ground 0.0101 off the line, and without his
/// offset the ground around him passed for a lower floor, which his shadow does not reach. Feet
/// behind scenery lie 0.02 off or more.
const FEET_KEEP: f32 = 0.015;
/// Feet are hidden where the scenery's Z lies more than this before their own: the Z test hides them
/// there too. The ground under feet in view was never found more than 0.013 before them (in 16
/// locations, walks and battles), what hides feet 0.016 or more.
const HIDDEN: f32 = 0.015;
/// How fast the line the shadows use follows a refit (a second's share is 1 − e^−this): settled in
/// about half a second.
const LINE_FOLLOWS: f64 = 7.0;
/// The fewest samples for a fit, and the depth spread a slope needs; with less, the slope stays 1
/// and only the offset is measured. Three, so that a battle's first frame (three heroes' feet)
/// already gives the slope: with a fourth needed, the shadows moved once a fraction of a second
/// into the battle, when it came.
const MIN_SAMPLES: usize = 3;
const MIN_SPREAD: f32 = 0.03;

/// Scenery Z = `slope` · camera depth + `offset` (camera depth = −camera z, as the characters'
/// screen depth).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub slope: f32,
    pub offset: f32,
}

impl Line {
    /// Until anything is measured: the scenery's Z taken as the camera depth, as the game takes it.
    pub const GAME: Line = Line { slope: 1.0, offset: 0.0 };

    /// The camera depth of a scenery pixel whose Z-buffer value (0..1) is `z` (for the shadow
    /// pass, step 3; the unit tests use it now).
    #[allow(dead_code)]
    pub fn depth(&self, z: f32) -> f32 {
        (z - self.offset) / self.slope
    }

    /// This line moved toward `to` by a `share` of the way: every depth's Z moves by that share.
    fn toward(self, to: Line, share: f32) -> Line {
        Line { slope: self.slope + (to.slope - self.slope) * share, offset: self.offset + (to.offset - self.offset) * share }
    }
}

/// Whether feet at camera depth `depth` are hidden by scenery of Z `z` at their place on screen: `z` is
/// then not that of the ground they stand on.
fn hidden(depth: f32, z: f32) -> bool {
    z < SCREEN_DEPTH * depth - HIDDEN
}

/// The samples of one location: (camera depth of the feet, scenery Z under them).
#[derive(Default)]
pub struct Calibration {
    samples: VecDeque<(f32, f32)>,
    /// Each sample's key: the feet's screen pixel and the scenery Z (to 1e-4).
    keys: VecDeque<(i32, i32, i32)>,
    seen: HashSet<(i32, i32, i32)>,
    /// The line from the last fit and how many samples it kept.
    pub line: Option<(Line, usize)>,
}

impl Calibration {
    /// One pair, with the feet's screen position: feet at a screen pixel already sampled (with
    /// the same scenery Z) add nothing, so standing still counts once and walking counts per
    /// pixel walked, on visible ground as behind scenery. (Keyed by the depths instead, the
    /// walk's flat ground, the same pair at every step, counted once and lost to the feet seen
    /// behind objects.) Hidden feet add nothing at all: where a location's first feet all pass
    /// behind one thing (the boat of the arrival, behind the silos), they agreed on its depth, and
    /// the line jumped between it and the ground.
    pub fn add(&mut self, x: f32, y: f32, depth: f32, z: f32) {
        if hidden(depth, z) {
            return;
        }
        let key = (x.round() as i32, y.round() as i32, (z * 1e4).round() as i32);
        if !self.seen.insert(key) {
            return;
        }
        self.samples.push_back((depth, z));
        self.keys.push_back(key);
        if self.samples.len() > MAX_SAMPLES {
            self.samples.pop_front();
            if let Some(k) = self.keys.pop_front() {
                self.seen.remove(&k);
            }
        }
        self.line = fit(self.samples.make_contiguous(), self.line.map(|(l, _)| l));
    }

    /// The line to use: the fit, or the game's until there is one.
    pub fn current(&self) -> Line {
        self.line.map_or(Line::GAME, |(l, _)| l)
    }
}

/// The line through the samples, leaving out those far off it: start from slope 1 and the most
/// common offset (the middle of the 2 × `KEEP` window holding the most samples: feet on the
/// ground agree, feet over a pit or past a ledge scatter), keep the samples within `KEEP`, fit again (least
/// squares) and repeat. With too little depth spread among those kept, only the offset (slope 1:
/// the walk's orthographic camera puts all feet at about one depth). The `previous` line is
/// refined the same way and wins unless the fresh start keeps more samples: where the true slope
/// is far from 1, the slope-1 start can settle on the feet at two near depths, find too little
/// spread and stay at slope 1 (the lab's generator entrance: slope 1.32, the heroes' feet 0.05
/// apart in depth), which would move every shadow off the ground as soon as one hero walks.
fn fit(samples: &[(f32, f32)], previous: Option<Line>) -> Option<(Line, usize)> {
    if samples.is_empty() {
        return None;
    }
    let mut offsets: Vec<f32> = samples.iter().map(|&(d, z)| z - d).collect();
    offsets.sort_by(f32::total_cmp);
    let (mut best, mut start) = ((0, 0), 0);
    for end in 0..offsets.len() {
        while offsets[end] - offsets[start] > 2.0 * KEEP {
            start += 1;
        }
        if end + 1 - start > best.1 - best.0 {
            best = (start, end + 1);
        }
    }
    let window = &offsets[best.0..best.1];
    let fresh = refine(samples, Line { slope: 1.0, offset: window.iter().sum::<f32>() / window.len() as f32 });
    match previous.map(|l| refine(samples, l)) {
        Some(kept) if kept.1 >= fresh.1 => Some(kept),
        _ => Some(fresh),
    }
}

/// `fit`'s rounds from a starting line: the line and how many samples lie within `KEEP` of it.
fn refine(samples: &[(f32, f32)], mut line: Line) -> (Line, usize) {
    let mut kept = 0;
    for _ in 0..4 {
        let near: Vec<(f32, f32)> = samples.iter().copied().filter(|&(d, z)| (z - (line.slope * d + line.offset)).abs() < KEEP).collect();
        kept = near.len();
        if near.len() < MIN_SAMPLES {
            break;
        }
        let (lo, hi) = near.iter().fold((f32::MAX, f32::MIN), |(a, b), &(d, _)| (a.min(d), b.max(d)));
        let n = near.len() as f64;
        if hi - lo < MIN_SPREAD {
            line = Line { slope: 1.0, offset: (near.iter().map(|&(d, z)| (z - d) as f64).sum::<f64>() / n) as f32 };
            continue;
        }
        let (md, mz) = (near.iter().map(|p| p.0 as f64).sum::<f64>() / n, near.iter().map(|p| p.1 as f64).sum::<f64>() / n);
        let sdd: f64 = near.iter().map(|p| (p.0 as f64 - md).powi(2)).sum();
        let sdz: f64 = near.iter().map(|p| (p.0 as f64 - md) * (p.1 as f64 - mz)).sum();
        let slope = sdz / sdd;
        line = Line { slope: slope as f32, offset: (mz - slope * md) as f32 };
    }
    (line, kept)
}

struct State {
    calibration: Calibration,
    /// Per caster, its feet's camera depth and the scenery's Z under them (`before_draw`;
    /// `feet_offset`), eased over the frames they are measured.
    feet_offsets: HashMap<Object, (f32, f32)>,
    /// The line the shadows use, on its way to the calibration's, and when it was last asked for
    /// (seconds; `follow_line`).
    shown: Option<(Line, f64)>,
    /// The ground under the last caster in view, for a bridge's shadow with nobody there.
    floor: Option<crate::render::shadows::penumbra::Floor>,
    /// Feet waiting for their caster's first draw: (object, screen x, y, camera depth).
    pending: Vec<(Object, f32, f32, f32)>,
    /// Draws since the last log line (`--log-shadow`).
    logged: u32,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut s = STATE.lock().unwrap();
    f(s.get_or_insert_with(|| State { calibration: Calibration::default(), feet_offsets: HashMap::new(), shown: None, floor: None, pending: Vec::new(), logged: 0 }))
}

/// A location is loading (`measure_zbuffer_depths`): its depth picture is a new one.
pub fn new_location() {
    with(|s| {
        s.calibration = Calibration::default();
        s.feet_offsets.clear();
        s.shown = None;
        s.floor = None;
        s.pending.clear();
    });
}

/// A caster was registered (render/shadows/penumbra.rs): its feet on screen and their camera depth.
/// With the walk's orthographic camera all feet lie at about one depth (0.499–0.501 in the
/// repro): the ground the characters stand on faces the camera, and so does the walk's scenery
/// ground under them (scenery Z 0.0021 deeper on most draws), so only the offset is measured.
pub fn note_feet(object: Object, x: f32, y: f32, depth: f32) {
    with(|s| {
        s.pending.retain(|p| p.0 != object);
        if s.pending.len() < 64 {
            s.pending.push((object, x, y, depth));
        }
    });
}

/// A Direct3D draw (ddraw.rs) into a target whose Z-buffer is `zbuffer`: if the object drawn is
/// a caster whose feet wait, the scenery's depth under them becomes a sample.
pub fn before_draw(zbuffer: &crate::render::renderer::Mem) {
    let object = DRAWING_OBJECT.get();
    with(|s| {
        let Some(i) = s.pending.iter().position(|p| p.0 == object) else {
            return;
        };
        let (_, x, y, depth) = s.pending.swap_remove(i);
        // The frame drawn, which may be narrower than the surfaces: beyond it there is no scenery to read.
        let (w, h) = (crate::game::widescreen::active() as f32, crate::platform::mac::display::HEIGHT as f32);
        if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
            return;
        }
        let (px, py) = (x.round().min(w - 1.0) as u32, y.round().min(h - 1.0) as u32);
        let (stairs, _) = ramps::stairs();
        let z = depth_for_shadows(zbuffer, &stairs, &View::now(), px, py);
        s.calibration.add(x, y, depth, z);
        // The caster's own offset from the line, only where its feet stand on visible ground
        // (feet behind scenery lie far off), against the smoothed ground the shadow pass rebuilds:
        // the raw Z-buffer's steps (0.002-0.004) would make the offset flip whenever an idle
        // caster's feet sway across one, and its shadow slide back and forth. Eased as well, for
        // what is left of the steps while walking. Kept as the depths themselves, so that the
        // offset follows a refitted line at once (`feet_offset`).
        let line = s.calibration.current();
        let ground = smoothed_depth(zbuffer, &stairs, x, y, w as i32, h as i32);
        let off = ground - (line.slope * depth + line.offset);
        if off.abs() < FEET_KEEP && !hidden(depth, ground) {
            s.feet_offsets
                .entry(object)
                .and_modify(|(d, z)| {
                    *d += FEET_EASE * (depth - *d);
                    *z += FEET_EASE * (ground - *z);
                })
                .or_insert((depth, ground));
        }
        if crate::state().log_shadow {
            eprintln!("gorky17: shadow: ground obj {} feet {x:.1},{y:.1} depth {depth:.5} raw {z:.5} smoothed {ground:.5} off the line {off:.5}", object_hex(object));
            s.logged += 1;
            if s.logged % 100 == 1 {
                let l = s.calibration.current();
                let kept = s.calibration.line.map_or(0, |(_, k)| k);
                eprintln!("gorky17: shadow: scenery line {:.4} {:.4} samples {} kept {kept}", l.slope, l.offset, s.calibration.samples.len());
            }
        }
    });
}

/// The scenery's depth (0..1) at a game pixel as the shadows take it: the ramp of open stairs there (`ramps`).
pub fn depth_for_shadows(zbuffer: &crate::render::renderer::Mem, stairs: &[ramps::Ramp], view: &View, x: u32, y: u32) -> f32 {
    let z = crate::render::background_plane::scenery_depth(zbuffer, x, y) as f32 / 65535.0;
    if stairs.is_empty() { z } else { ramps::laid(stairs, view.map_point([x as f32 + 0.5, y as f32 + 0.5]), z) }
}

/// The scenery's depth at screen point (`x`, `y`) of `zbuffer` (`w` × `h` game pixels) as the
/// shadow pass sees it: the nearest pixel's as the `smooth_depths` kernel makes it (the line through the
/// depths around, across, then down), carried on to the point along its slopes (`smooth_scenery`).
fn smoothed_depth(zbuffer: &crate::render::renderer::Mem, stairs: &[ramps::Ramp], x: f32, y: f32, w: i32, h: i32) -> f32 {
    let (qx, qy) = (x.clamp(0.0, (w - 1) as f32), y.clamp(0.0, (h - 1) as f32));
    let (ax, ay) = (qx.round() as i32, qy.round() as i32);
    let view = View::now();
    let raw = |px: i32, py: i32| {
        let there = (0..w).contains(&px) && (0..h).contains(&py);
        there.then(|| depth_for_shadows(zbuffer, stairs, &view, px as u32, py as u32)).filter(|&z| z < 1.0)
    };
    let across = std::array::from_fn(|j| {
        let py = ay + j as i32 - ROW_MIDDLE as i32;
        line_through(&std::array::from_fn(|i| raw(ax + i as i32 - ROW_MIDDLE as i32, py)), &[0.0; ROW])
    });
    let down = line_through(&across.map(|a| a.map(|a| a.0)), &across.map(|a| a.map_or(0.0, |a| a.1)));
    down.map_or(1.0, |(z, slope, other)| z + other * (qx - ax as f32) + slope * (qy - ay as f32))
}

/// How far `smooth_depths` (shadows/map.metal) reaches each way, in game pixels.
const SMOOTH_REACH: usize = 12;
/// The depth pictures' step (Z units) in most locations; none seen is coarser.
const DEPTH_STEP: f32 = 256.0 / 65535.0;
/// The depths `line_through` reads: one more each way, to tell a slope from a jump.
const ROW: usize = 2 * SMOOTH_REACH + 3;
const ROW_MIDDLE: usize = SMOOTH_REACH + 1;

/// One pass of the `smooth_depths` kernel at one pixel: the line through the depths `z` around the middle one,
/// as far as they go on without a jump: its depth there, its slope, and the mean of `other` over it.
fn line_through(z: &[Option<f32>; ROW], other: &[f32; ROW]) -> Option<(f32, f32, f32)> {
    let own = z[ROW_MIDDLE]?;
    let far = [-1i32, 1].map(|d| {
        let at = |k: i32| z[(ROW_MIDDLE as i32 + d * k) as usize];
        (1..=SMOOTH_REACH as i32)
            .take_while(|&k| {
                let (Some(u), Some(p)) = (at(k), at(k - 1)) else { return false };
                let step = u - p;
                step.abs() < 1.5 * DEPTH_STEP
                    || at(k - 2).is_some_and(|before| (p - before - step).abs() < 1.5 * DEPTH_STEP)
                    || at(k + 1).is_some_and(|after| (after - u - step).abs() < 1.5 * DEPTH_STEP)
            })
            .count()
    });
    let mut reach = SMOOTH_REACH;
    while reach >= 3 {
        let (mut n, mut sk, mut skk, mut su, mut sku, mut so) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for i in ROW_MIDDLE - far[0].min(reach)..=ROW_MIDDLE + far[1].min(reach) {
            let Some(z) = z[i] else { continue };
            let k = i as f32 - ROW_MIDDLE as f32;
            let t = k / (reach + 1) as f32;
            let (w, u) = (1.0 - t * t, z - own);
            n += w;
            sk += w * k;
            skk += w * k * k;
            su += w * u;
            sku += w * k * u;
            so += w * other[i];
        }
        let det = n * skk - sk * sk;
        if det < 1e-3 {
            break;
        }
        let slope = (n * sku - sk * su) / det;
        let off = (su - slope * sk) / n;
        if off.abs() <= 0.75 * DEPTH_STEP {
            return Some((own + off, slope, so / n));
        }
        reach /= 2;
    }
    Some((own, 0.0, other[ROW_MIDDLE]))
}

/// The scenery's line for this location, for the shadow pass at `now` (seconds). A location's first
/// line counts at once; a later one is eased in, as a jump would move every shadow at once.
pub fn scenery_line(now: f64) -> Line {
    with(|s| {
        let line = follow_line(s.shown, s.calibration.current(), now);
        s.shown = Some((line, now));
        line
    })
}

/// The scenery's Z of the ground at a camera depth, by the line the shadows use now; None until it is measured.
pub fn line_at(depth: f32) -> Option<f32> {
    with(|s| {
        s.calibration.line?;
        s.shown.map(|(line, _)| line.slope * depth + line.offset)
    })
}

/// The line to use at `now` on the way from the one `shown` at an earlier time to `to`.
fn follow_line(shown: Option<(Line, f64)>, to: Line, now: f64) -> Line {
    match shown {
        Some((from, at)) => from.toward(to, (1.0 - (-LINE_FOLLOWS * (now - at).max(0.0)).exp()) as f32),
        None => to,
    }
}

/// How fast a caster's feet depths follow their new measurements (a share per draw).
const FEET_EASE: f32 = 0.2;

/// How far the scenery's Z under this caster's feet lies off the location's line (Z units), if
/// its feet were seen on visible ground in this location. Each character stands at its own
/// depth against the painted ground: in the museum's guard battle one 0.0062 deeper than the
/// line, another 0.0052 nearer, each the same wherever it walks. With the line alone the
/// ground rebuilt around such a caster lay above or below its feet, and its shadow started a
/// dozen pixels off them; the shadow pass bends the ground's line to each caster's offset near
/// its feet (`renderer.metal`, `fragment_shadow`).
pub fn feet_offset(object: Object) -> Option<f32> {
    with(|s| {
        let line = s.shown.map_or(s.calibration.current(), |(l, _)| l);
        s.feet_offsets.get(&object).map(|&(d, z)| z - (line.slope * d + line.offset))
    })
}

/// Marks a caster's offset as unknown for the shader (`feet_offset`).
pub const NO_FEET_OFFSET: f32 = 1e9;

// ---- Step 2: the casters drawn from the light into a depth map ----------------------------
//
// At each Direct3D draw of a caster's mesh (`collect`: the object registered as a caster this
// frame, more than 8 vertices, depth writing on), its triangles go into camera space with the
// study's exact mapping (camera z = −screen z; x, y with or without the perspective divide). At
// Flip (`end_frame`) the light's view is fitted around them (`LightView`: a perspective view
// from the battle's light point, or an orthographic one along the walk's sun direction) and the
// GPU draws them into a `MAP_SIZE`² depth texture (`Gpu`). `--dump-shadow-map DIR` saves every
// 100th map as a picture (nearer the light darker, nothing white).

/// The shadow map's side in texels. 1024: 2048 costs more GPU time in the Trabant battle with no
/// visible gain.
pub const MAP_SIZE: usize = 1024;

/// The light this frame, from the casters (render/shadows/penumbra.rs): the battle's is a point (the
/// same for every caster); the walk's is a fixed offset from each caster, about 21 units away
/// against characters about 0.06 tall: a direction.
#[derive(Clone, Copy, Debug)]
pub enum Light {
    Point([f32; 3]),
    /// Toward the light (not normalized).
    Direction([f32; 3]),
}

/// The light's view of the casters: camera space to the shadow map's clip space, as a 4 × 4
/// matrix (rows), fitted so that every caster triangle is inside. Its z is linear, 0..1 from the
/// nearest to the farthest depth (not divided by w; the shader puts z · w into the position), so
/// depths compare in plain proportions of `depth_range` (camera units) from both kinds of light.
#[derive(Clone, Copy, Debug)]
pub struct LightView {
    pub rows: [[f32; 4]; 4],
    pub depth_range: f32,
}

impl LightView {
    /// Clip space of a camera-space point (x, y, z, w) (for the shadow pass, step 3; the unit
    /// tests use it now).
    #[allow(dead_code)]
    pub fn clip(&self, p: [f32; 3]) -> [f32; 4] {
        std::array::from_fn(|r| self.rows[r][0] * p[0] + self.rows[r][1] * p[1] + self.rows[r][2] * p[2] + self.rows[r][3])
    }

    /// Metal's float4x4 is column-major.
    fn columns(&self) -> [f32; 16] {
        std::array::from_fn(|i| self.rows[i % 4][i / 4])
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

/// Right and up axes for a view looking along `forward` (normalized).
fn axes(forward: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let hint = if forward[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let right = normalize(cross(forward, hint));
    (right, cross(right, forward))
}

/// The light's view of `points` (camera space): from a light point, a perspective view toward
/// their middle, wide enough for all of them (5% to spare), depth from 0.9 × the nearest to
/// 1.1 × the farthest; along a light direction, an orthographic view of their extent (5% to
/// spare across, 10% in depth). None if there is nothing to see or the light is among them.
pub fn light_view(light: Light, points: &[[f32; 3]]) -> Option<LightView> {
    if points.is_empty() {
        return None;
    }
    let n = points.len() as f32;
    let middle = points.iter().fold([0.0; 3], |m, p| [m[0] + p[0] / n, m[1] + p[1] / n, m[2] + p[2] / n]);
    match light {
        Light::Point(eye) => {
            let forward = normalize(sub(middle, eye));
            let (right, up) = axes(forward);
            // Each axis fitted on its own (an off-centre view): the casters often lie in a band
            // (the user's quick-save battle: a fifth of a square view's height).
            let (mut tx, mut ty, mut near, mut far) = ((f32::MAX, f32::MIN), (f32::MAX, f32::MIN), f32::MAX, 0.0f32);
            for &p in points {
                let d = sub(p, eye);
                let z = dot(d, forward);
                if z <= 1e-4 {
                    return None;
                }
                let (x, y) = (dot(d, right) / z, dot(d, up) / z);
                tx = (tx.0.min(x), tx.1.max(x));
                ty = (ty.0.min(y), ty.1.max(y));
                near = near.min(z);
                far = far.max(z);
            }
            let (near, far) = (0.9 * near, 1.1 * far);
            // x_clip = sx · (tan_x − cx) · w with w = depth along `forward`: the row sx · (right −
            // cx · forward), 2.5% to spare each side.
            let fit = |(lo, hi): (f32, f32)| {
                let half = ((hi - lo) / 2.0).max(1e-4) * 1.05;
                (1.0 / half, (lo + hi) / 2.0)
            };
            let ((sx, cx), (sy, cy)) = (fit(tx), fit(ty));
            let a = 1.0 / (far - near);
            let row = |axis: [f32; 3], k: f32, add: f32| [axis[0] * k, axis[1] * k, axis[2] * k, -dot(axis, eye) * k + add];
            let off = |axis: [f32; 3], c: f32| [axis[0] - c * forward[0], axis[1] - c * forward[1], axis[2] - c * forward[2]];
            Some(LightView { rows: [row(off(right, cx), sx, 0.0), row(off(up, cy), sy, 0.0), row(forward, a, -a * near), row(forward, 1.0, 0.0)], depth_range: far - near })
        }
        Light::Direction(toward) => {
            let forward = normalize([-toward[0], -toward[1], -toward[2]]);
            let (right, up) = axes(forward);
            let range = |axis: [f32; 3]| points.iter().map(|&p| dot(p, axis)).fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
            let ((x0, x1), (y0, y1), (z0, z1)) = (range(right), range(up), range(forward));
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let (hx, hy) = (((x1 - x0) / 2.0).max(1e-4) * 1.05, ((y1 - y0) / 2.0).max(1e-4) * 1.05);
            let pad = ((z1 - z0) * 0.1).max(1e-3);
            let (z0, z1) = (z0 - pad, z1 + pad);
            let row = |axis: [f32; 3], k: f32, add: f32| [axis[0] * k, axis[1] * k, axis[2] * k, add];
            Some(LightView { rows: [row(right, 1.0 / hx, -cx / hx), row(up, 1.0 / hy, -cy / hy), row(forward, 1.0 / (z1 - z0), -z0 / (z1 - z0)), [0.0, 0.0, 0.0, 1.0]], depth_range: z1 - z0 })
        }
    }
}

/// `--profile-shadows`: time per stage (seconds) since the last report, and the shadow passes.
#[derive(Default)]
struct Profile {
    frames: u32,
    stages: Vec<(&'static str, f64)>,
}

thread_local! {
    static PROFILE: std::cell::RefCell<Profile> = std::cell::RefCell::new(Profile::default());
}

/// Times a stage (`--profile-shadows`); every 600 shadow passes the averages per frame (ms).
fn timed<T>(stage: &'static str, f: impl FnOnce() -> T) -> T {
    let _t = Timer::new(stage);
    f()
}

struct Timer(Option<(&'static str, std::time::Instant)>);

impl Timer {
    fn new(stage: &'static str) -> Timer {
        Timer(crate::state().profile_shadows.then(|| (stage, std::time::Instant::now())))
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        let Some((stage, start)) = self.0 else { return };
        let took = start.elapsed().as_secs_f64();
        PROFILE.with_borrow_mut(|p| {
            match p.stages.iter_mut().find(|s| s.0 == stage) {
                Some(s) => s.1 += took,
                None => p.stages.push((stage, took)),
            }
            if stage == "shadow pass encoded (CPU)" && p.frames >= 600 {
                let n = p.frames as f64;
                let total: f64 = p.stages.iter().map(|s| s.1).sum();
                let parts: Vec<String> = p.stages.iter().map(|(name, t)| format!("{name} {:.3}", t * 1000.0 / n)).collect();
                eprintln!("gorky17: shadow profile: {:.3} ms a frame over {} frames: {}", total * 1000.0 / n, p.frames, parts.join(", "));
                *p = Profile::default();
            }
        });
    }
}

/// A vertex's screen depth is this times its camera depth: the same point from the model (the
/// game's matrices, `mesh_faces`) and back from the screen (`collect`) differed by this ratio in
/// every pair, 0.9980 in 6553 battle and 4983 walk samples of the user's quick save
/// (`--log-shadow`, `shadow: nearest`), x and y alike (the same line of sight). Taken as exact
/// (camera z = −z) it put every character's surface about a texel or two behind itself in the
/// map: speckles under the bias, no self-shadowing above it. (The game's shadow fill also scales
/// by 0.998.)
pub const SCREEN_DEPTH: f32 = 0.998;

/// A screen vertex (x, y in the frame's pixels, z the screen depth) in camera space: camera z =
/// −z / `SCREEN_DEPTH`; with the perspective camera x = (2 x / W − 1) · camera z / k, y = (1 − 2 y / H) ·
/// camera z / k; with the orthographic one x = 2 x / W − 1, y = 1 − 2 y / H
/// (`Runtime/Light.md`, "Shadow maps").
#[allow(dead_code)] // for the shadow pass's receivers (step 3); the unit tests use it now
pub fn screen_to_camera(x: f32, y: f32, z: f32, w: f32, h: f32, perspective: Option<f32>) -> [f32; 3] {
    let cz = -z / SCREEN_DEPTH;
    let (nx, ny) = (2.0 * x / w - 1.0, 1.0 - 2.0 * y / h);
    match perspective {
        // Perspective: x and y take the factor on top of the depth's (the battle repro: x, y
        // 0.9980 with the depth corrected, 0.996 before), as if the projection's k were 0.998 k.
        Some(k) => [nx * cz / (k * SCREEN_DEPTH), ny * cz / (k * SCREEN_DEPTH), cz],
        // Orthographic: x and y don't follow the depth, and are scaled the same way (the quick
        // save's walk and battle: x, y and z all 0.9980).
        None => [nx / SCREEN_DEPTH, ny / SCREEN_DEPTH, cz],
    }
}

/// What this frame has gathered for the shadow map.
#[derive(Default)]
struct Frame {
    /// The objects registered as casters (`note_feet`).
    casters: HashSet<Object>,
    /// Their triangles in camera space, three points each.
    triangles: Vec<[f32; 3]>,
    /// Each point's object (whose shadow it casts).
    owners: Vec<Object>,
    /// At each of their points, n · L of the smooth vertex normal (`mesh_faces`, from the last
    /// frame's light; 1 without one).
    facing: Vec<f32>,
    /// The light: the battle's point, or the walk's offsets from the casters' feet.
    point: Option<[f32; 3]>,
    offsets: Vec<[f32; 3]>,
    /// The walk's lamp itself.
    lamp: Option<[f32; 3]>,
    /// `--log-shadow`: per object, the point nearest the camera by both routes (from the model,
    /// `mesh_faces`; back from the screen, `collect`), to compare.
    nearest: std::collections::HashMap<Object, ([f32; 3], [f32; 3])>,
}

impl Frame {
    /// Empty again, as a new frame's, keeping the vectors' memory.
    fn clear(&mut self) {
        self.casters.clear();
        self.triangles.clear();
        self.owners.clear();
        self.facing.clear();
        self.point = None;
        self.offsets.clear();
        self.lamp = None;
        self.nearest.clear();
    }
}

thread_local! {
    static FRAME: std::cell::RefCell<Frame> = std::cell::RefCell::new(Frame::default());
    static GPU: std::cell::RefCell<Option<Gpu>> = const { std::cell::RefCell::new(None) };
    /// The last frame's light (camera space): `mesh_faces` lights the vertices with it, as the
    /// light of a frame is only known once its casters have drawn (it barely moves).
    static LAST_LIGHT: std::cell::Cell<Option<Light>> = const { std::cell::Cell::new(None) };
    /// The frame's shadow pass, for the ground mist (`for_mist`).
    static FOR_MIST: std::cell::RefCell<Option<ForMist>> = const { std::cell::RefCell::new(None) };
    /// The same for the lights of attacks and fire (`with_casters`).
    static FOR_LIGHTS: std::cell::RefCell<Option<Receivers>> = const { std::cell::RefCell::new(None) };
    /// The frame's light is laid over its picture (`light_laid`): what is drawn from then on doesn't get it.
    static LAID: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The object whose faces are taken after that (`fading_starts`), and whether they are its body's.
    static FADING: std::cell::Cell<Option<(WorldObject, bool)>> = const { std::cell::Cell::new(None) };
    /// Where the body that faded last this frame stands on screen, and its feet's depth.
    static FADING_FEET: std::cell::Cell<Option<(WorldObject, [f32; 2], f32)>> = const { std::cell::Cell::new(None) };
}

/// The frame's shadows, clouds and mist go over what is drawn so far (render/shadows/penumbra.rs, `upload`).
pub fn light_laid() {
    LAID.set(true);
}

/// Whether they do already.
pub fn is_light_laid() -> bool {
    LAID.get()
}

/// A body fading out (or with `body` false the weapon in its hands) is drawn after the frame's light
/// was laid (whole_fade.rs): its faces join the casters', for the light on itself (`fading_light`).
pub fn fading_starts(who: WorldObject, body: bool) {
    FADING.set(Some((who, body)));
}

/// Its depths are drawn: the light on it as on any body, for the renderer to draw its colours with
/// (`Renderer::shadow_pass`, `own`), and where it stands, if known, for its mist.
pub fn fading_light() -> Option<(WorldObject, [f32; 2], f32)> {
    let who = FADING.get()?.0;
    let s = crate::state();
    if !(s.shadow_maps && shadow_pass(true)) {
        cloud_pass(true);
    }
    FADING_FEET.get().filter(|f| f.0 == who)
}

/// Its colours are drawn next: its faces are not taken twice.
pub fn fading_ends() {
    FADING.set(None);
}

/// What the ground mist takes from the shadow pass: the closed map, whose shadow each of its texels is, the facing
/// buffer (which pixels are the casters'), and the shader's `ShadowParams` (their bytes) and feet.
#[derive(Clone)]
pub struct ForMist {
    pub map: Texture,
    pub owners: Texture,
    pub facing: Texture,
    pub params: Vec<u8>,
    pub feet: Vec<[f32; 4]>,
}

/// The frame's, if the shadow pass ran: the casters shade the ground mist too (render/mist.rs). Given out once.
pub fn for_mist() -> Option<ForMist> {
    FOR_MIST.take()
}

/// What takes a pixel back into camera space as the shadow pass does: the shader's `ShadowParams` (their
/// bytes) and feet, and the scenery's depths, plain and smoothed.
pub struct Receivers {
    pub params: Vec<u8>,
    pub feet: Vec<[f32; 4]>,
    pub scenery: Buffer,
    pub smooth: Buffer,
}

/// The frame's casters (their triangles in camera space, three points each, and each point's object) with
/// its `Receivers`, for the lights of attacks and fire (render/effect_lights.rs); None where no shadow pass ran.
pub fn with_casters<R>(f: impl FnOnce(&[[f32; 3]], &[Option<WorldObject>], &Receivers) -> R) -> Option<R> {
    let receivers = FOR_LIGHTS.take()?;
    Some(FRAME.with_borrow(|frame| f(&frame.triangles, &frame.owners, &receivers)))
}

/// The corners of a caster's triangles this frame, in camera space (none when it is not drawn):
/// where its body is (render/mist/falls.rs).
pub fn corners_of(object: WorldObject) -> Vec<[f32; 3]> {
    FRAME.with_borrow(|f| f.triangles.iter().zip(&f.owners).filter(|(_, owner)| **owner == Some(object)).map(|(p, _)| *p).collect())
}

/// Where a point in camera space is in the picture (game pixels) and its depth as the Z-buffer's,
/// with the projection of the moment (`screen_to_camera` the other way).
pub fn to_picture(p: [f32; 3]) -> [f32; 3] {
    camera_to_screen(p, PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32, PERSPECTIVE.get().then(|| PERSPECTIVE_SCALE.get()))
}

fn camera_to_screen(p: [f32; 3], w: f32, h: f32, perspective: Option<f32>) -> [f32; 3] {
    let k = perspective.map_or(SCREEN_DEPTH, |k| k * SCREEN_DEPTH / p[2]);
    [(p[0] * k + 1.0) * 0.5 * w, (1.0 - p[1] * k) * 0.5 * h, -p[2] * SCREEN_DEPTH]
}

/// A caster's light this frame (render/shadows/penumbra.rs, in camera space) and its feet.
pub fn note_light(light: [f32; 3], feet: [f32; 3], object: Object) {
    let perspective = PERSPECTIVE.get();
    FRAME.with_borrow_mut(|f| {
        f.casters.insert(object);
        if perspective {
            f.point = Some(light);
        } else {
            f.lamp = Some(light);
            if f.offsets.len() < 64 {
                f.offsets.push(sub(light, feet));
            }
        }
    });
}

/// A Direct3D draw (ddraw.rs) of a caster's mesh: with `--log-shadow`, which way its triangles
/// face on screen (how the culling was found). The map's triangles come from `mesh_faces`.
pub fn collect(kind: u32, vertices: &[crate::render::renderer::Vertex], indices: Option<&[u16]>, states: &std::collections::BTreeMap<u32, u32>) {
    if !crate::state().log_shadow || vertices.len() <= 8 || states.get(&14) != Some(&1) {
        return;
    }
    let object = DRAWING_OBJECT.get();
    FRAME.with_borrow_mut(|f| {
        if !f.casters.contains(&object) {
            return;
        }
        let Some((primitive, list)) = crate::render::renderer::primitive(kind, vertices.len(), indices) else {
            return;
        };
        let order: Vec<usize> = match (primitive, list) {
            (objc2_metal::MTLPrimitiveType::Triangle, Some(i)) => i.iter().map(|&v| v as usize).collect(),
            (objc2_metal::MTLPrimitiveType::Triangle, None) => (0..vertices.len()).collect(),
            (objc2_metal::MTLPrimitiveType::TriangleStrip, i) => {
                let at = |n: usize| i.as_ref().map_or(n, |i| i[n] as usize);
                let n = i.as_ref().map_or(vertices.len(), |i| i.len());
                (0..n.saturating_sub(2)).flat_map(|k| [at(k), at(k + 1), at(k + 2)]).collect()
            }
            _ => return,
        };
        // The triangles themselves come from `mesh_faces` (from the model, culled ones too); the
        // draws only tell which way the game's triangles face (`--log-shadow`), and give the
        // nearest point back from the screen.
        if crate::state().log_shadow {
            let (w, h) = (PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32);
            let perspective = PERSPECTIVE.get().then(|| PERSPECTIVE_SCALE.get());
            let e = f.nearest.entry(object).or_insert(([0.0, 0.0, -1e9], [0.0, 0.0, -1e9]));
            for v in vertices {
                let p = screen_to_camera(v.x, v.y, v.z, w, h, perspective);
                if p[2] > e.1[2] {
                    e.1 = p;
                }
            }
            // Which way the triangles face on screen (the sign of their area), and the cull mode
            // the game set (render state 22: 1 none, 2 clockwise, 3 counter-clockwise).
            let (mut cw, mut ccw) = (0, 0);
            for t in order.chunks_exact(3) {
                let [a, b, c] = [vertices[t[0]], vertices[t[1]], vertices[t[2]]];
                let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
                if area > 0.0 { cw += 1 } else if area < 0.0 { ccw += 1 }
            }
            eprintln!("gorky17: shadow: facing obj {} triangles {} clockwise {cw} counter {ccw} cullmode {:?}", object_hex(object), order.len() / 3, states.get(&22));
        }
    });
}

/// From the hook on `box_in_view`, which gave `place` for a model or a part of it: the game draws
/// nothing of what lies outside the view (-1), but its shadow may still fall into it, and the map
/// takes the casters' faces as they are drawn (`mesh_faces`): the shadow, on the ground and in the
/// mist, went out at once when a pose drew its caster wholly past the frame's edge, and came back with the next.
/// So in the shadow pass the game's own test of where the shadow falls decides alone
/// (`shadow_project_caster`), and what it registered is drawn as if across the edge (0): the
/// game cuts away all of its faces there.
pub fn keep_caster(place: i32) -> Flow<i32> {
    let s = crate::state();
    let keep = place < 0
        && s.shadow_maps
        && s.direct3d
        && (SHADOW_PASS.get() != 0 || FRAME.with_borrow(|f| f.casters.contains(&DRAWING_OBJECT.get())));
    Flow::Done(if keep { 0 } else { place })
}

/// The game culls back faces itself, on the CPU, before Direct3D: of 1 093 354 caster triangles
/// in the battle repro, 1 093 353 face the camera, with Direct3D's culling off. So the faces
/// turned away from the camera never reach `collect`, and the light, which sees the casters from
/// another side, looks through them. The test is in the mesh drawing that `f_004c65c0` calls,
/// `f_00446f20` and `f_00447460` (the face list, the face count, a vertex callback): each face
/// is drawn only if eye · normal (+ d with the perspective camera; without it the eye is a
/// direction) is at most 0, the eye in the mesh's model space (`models::MeshFace`).
///
/// `mesh_faces` (from the hook on both): for a caster's mesh this frame, all
/// its faces, those the game will drop as well as those it draws, go into the shadow map's
/// triangles, through the same transform to camera space as the shadow code's (camera =
/// A · (B · p + b) + a: the view's transform after the mesh's). The game's drawing is unchanged
/// (both renderers).
pub fn mesh_faces(faces: Option<MeshFaces>, count: i32) {
    timed("mesh faces (CPU)", || mesh_faces_timed(faces, count));
}

/// A transform's 3 × 3 matrix and translation.
pub fn transform_values(t: Transform) -> ([f32; 9], [f32; 3]) {
    (t.matrix().values(), point_values(t.translation()))
}

pub fn point_values(p: Point) -> [f32; 3] {
    p.coordinates().map(|v| v.get())
}

fn mesh_faces_timed(faces: Option<MeshFaces>, count: i32) {
    // Once the light is laid the current object is the main pass's last, whatever is drawn.
    let fading = FADING.get();
    let object = if LAID.get() { fading.map(|f| f.0) } else { DRAWING_OBJECT.get() };
    // The Software Renderer has no use for a shadow map: its drawing stays exactly the game's.
    if !crate::state().direct3d {
        return;
    }
    let caster = if LAID.get() { fading.is_some() } else { FRAME.with_borrow(|fr| fr.casters.contains(&object)) };
    if crate::state().log_shadow {
        // Which objects draw meshes, and whether they are this frame's casters (the user's
        // speckles: parts perhaps missing from the map).
        eprintln!("gorky17: shadow: mesh obj {} faces {count} caster {caster} screen {}", object_hex(object), CURRENT_SCREEN.get());
    }
    if !caster {
        return;
    }
    let (Some(faces), Some(eye_at)) = (faces, MESH_EYE.get_checked()) else { return };
    if !(1..=100_000).contains(&count) {
        return;
    }
    let eye = point_values(eye_at);
    let with_d = MESH_EYE_IS_POINT.get();
    let ((ma, ta), (mb, tb)) = (transform_values(VIEW_TRANSFORM), transform_values(MESH_TRANSFORM));
    let apply = |m: &[f32; 9], t: [f32; 3], p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|r| m[3 * r] * p[0] + m[3 * r + 1] * p[1] + m[3 * r + 2] * p[2] + t[r]) };
    let to_camera = |p: [f32; 3]| apply(&ma, ta, apply(&mb, tb, p));
    if let Some((who, true)) = fading {
        if let Some((at, depth)) = crate::render::shadows::penumbra::feet_of_fading(who, to_camera) {
            crate::render::scenery_light::note_feet(Some(who), at, depth);
            FADING_FEET.set(Some((who, at, depth)));
        }
    }
    let Some(corners) = crate::render::models::faces_of(faces, count as u32, eye, with_d) else { return };
    // Its work vectors, kept between calls.
    let mut scratch = SCRATCH.take();
    let Scratch { raw, numbers, places, camera, model, swapped } = &mut scratch;
    raw.clear();
    raw.extend(corners.iter().flat_map(|f| f.at.map(|p| p.map(f32::to_bits))));
    numbers.clear();
    numbers.extend(corners.iter().flat_map(|f| f.position));
    MESH_GROUPS.with_borrow_mut(|meshes| {
        if meshes.len() > MESHES_KEPT && !meshes.contains_key(&faces) {
            meshes.clear();
        }
        let groups = meshes.entry(faces).or_default();
        if groups.numbers != *numbers {
            groups.number(numbers);
        }
        groups.place(raw, places);
        // Each position once, in model and camera space, not at every corner on it (about six).
        model.clear();
        model.resize(groups.count, [f32::NAN; 3]);
        for (&g, p) in groups.groups.iter().zip(corners.iter().flat_map(|f| f.at)) {
            model[g as usize] = p;
        }
        camera.clear();
        camera.extend(model.iter().map(|&p| to_camera(p)));
        // Every face, drawn or culled, from the model through one transform: taken from the
        // draws (back from the screen) and from here, the two kinds met with thin gaps. Wound outward
        // (counter-clockwise seen from outside), by the game's own test: a face it draws faces the camera
        // (`away_from_light` keeps the faces turned from the light).
        swapped.clear();
        swapped.extend(corners.iter().zip(groups.groups.as_chunks::<3>().0).map(|(face, g)| {
            let t = g.map(|g| camera[g as usize]);
            let w = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let toward_camera = if with_d { [-t[0][0], -t[0][1], -t[0][2]] } else { [0.0, 0.0, 1.0] };
            (dot(w, toward_camera) > 0.0) != face.visible
        }));
        FRAME.with_borrow_mut(|fr| {
            fr.owners.extend(std::iter::repeat_n(object, 3 * corners.len()));
            let outward = groups.groups.as_chunks::<3>().0.iter().zip(swapped.iter()).map(|(&[a, b, c], &swap)| if swap { [a, c, b] } else { [a, b, c] });
            fr.triangles.extend(outward.clone().flatten().map(|g| camera[g as usize]));
            vertex_facing_into(model, outward, &ma, ta, &mb, tb, LAST_LIGHT.get(), lit_apart(), &mut fr.facing);
        });
    });
    if crate::state().log_shadow {
        static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 200 == 0 {
            let (e, flipped) = (to_camera(eye), swapped.iter().filter(|&&s| s).count());
            let culled_count = corners.iter().filter(|f| !f.visible).count();
            let o = object_hex(object);
            eprintln!("gorky17: shadow: faces obj {o} {count} culled {culled_count} flipped {flipped} eye in camera space {:.5} {:.5} {:.5} perspective {with_d}", e[0], e[1], e[2]);
            eprintln!("gorky17: shadow: matrices obj {o} A {:?} B {:?} b {:?}", ma, mb, tb);
        }
    }
    if crate::state().log_shadow {
        FRAME.with_borrow_mut(|fr| {
            let e = fr.nearest.entry(object).or_insert(([0.0, 0.0, -1e9], [0.0, 0.0, -1e9]));
            for p in camera.iter() {
                if p[2] > e.0[2] {
                    e.0 = *p;
                }
            }
        });
    }
    SCRATCH.set(scratch);
}

/// `mesh_faces_timed`'s work vectors, kept between calls.
#[derive(Default)]
struct Scratch {
    /// The corners' model positions as the mesh gives them (bits), and their numbers.
    raw: Vec<[u32; 3]>,
    numbers: Vec<u32>,
    /// Per group of corners (`MeshGroups`) its place in model and camera space.
    model: Vec<[f32; 3]>,
    camera: Vec<[f32; 3]>,
    /// Whether each face's corners 1 and 2 are swapped, to be wound outward.
    swapped: Vec<bool>,
    places: Places,
}

/// `MeshGroups::place`'s work: each group's position, and the groups by position.
#[derive(Default)]
struct Places {
    at: Vec<Option<[u32; 3]>>,
    seen: crate::render::models::QuickMap<[u32; 3], u32>,
    same: Vec<u32>,
}

/// A caster mesh's corners grouped by position (the same model position, to the bit, is one
/// group: `vertex_facing_into` sums the faces' normals around each). The game writes each pose
/// into the positions before the mesh is drawn, so they change from frame to frame, but the
/// corners at one position share its number (`MeshVertex::position_index`), which doesn't: the
/// corners are grouped by number once (kept by the face list, worked out again when the
/// numbers differ: a face list's memory can hold another mesh later), and at each draw only the
/// numbers' positions are checked and merged where two meet (`place`), so the groups are
/// always those of the positions.
#[derive(Default)]
struct MeshGroups {
    /// Its corners' position numbers, three a face, in the mesh's own order.
    numbers: Vec<u32>,
    /// Each corner's group by number (from 0), in the same order, and how many.
    by_number: Vec<u32>,
    numbered: usize,
    /// This draw's groups by position (`place`), in the same order, below `count`.
    groups: Vec<u32>,
    count: usize,
}

impl MeshGroups {
    /// The corners grouped by their position numbers.
    fn number(&mut self, numbers: &[u32]) {
        let mut ids = crate::render::models::QuickMap::<u32, u32>::default();
        self.by_number.clear();
        for &n in numbers {
            let next = ids.len() as u32;
            self.by_number.push(*ids.entry(n).or_insert(next));
        }
        self.numbered = ids.len();
        self.numbers.clear();
        self.numbers.extend_from_slice(numbers);
    }

    /// This draw's groups by position (`positions`: each corner's, bits, in the mesh's order):
    /// the groups by number, merged where two numbers' corners are at one position. If one
    /// number's corners are not all at one position, the corners are grouped by position alone.
    fn place(&mut self, positions: &[[u32; 3]], work: &mut Places) {
        work.at.clear();
        work.at.resize(self.numbered, None);
        for (&g, &p) in self.by_number.iter().zip(positions) {
            match work.at[g as usize] {
                None => work.at[g as usize] = Some(p),
                Some(q) if q == p => {}
                Some(_) => return self.group_by_position(positions, work),
            }
        }
        // Two numbers at one position: the later group joins the first one.
        work.seen.clear();
        work.same.clear();
        work.same.extend(0..self.numbered as u32);
        let mut merged = false;
        for (g, p) in work.at.iter().enumerate() {
            let Some(p) = *p else { continue };
            let first = *work.seen.entry(p).or_insert(g as u32);
            if first != g as u32 {
                work.same[g] = first;
                merged = true;
            }
        }
        self.groups.clear();
        if merged {
            self.groups.extend(self.by_number.iter().map(|&g| work.same[g as usize]));
        } else {
            self.groups.extend_from_slice(&self.by_number);
        }
        self.count = self.numbered;
    }

    /// The groups by position alone (each position's first corner's order).
    fn group_by_position(&mut self, positions: &[[u32; 3]], work: &mut Places) {
        work.seen.clear();
        self.groups.clear();
        for &p in positions {
            let next = work.seen.len() as u32;
            self.groups.push(*work.seen.entry(p).or_insert(next));
        }
        self.count = work.seen.len();
    }
}

/// How many meshes `MESH_GROUPS` keeps before it starts again (a location has a few hundred
/// caster parts at most).
const MESHES_KEPT: usize = 4096;

thread_local! {
    /// `mesh_faces_timed`'s work vectors.
    static SCRATCH: std::cell::RefCell<Scratch> = std::cell::RefCell::new(Scratch::default());
    /// The casters' meshes' corner groups, by face list.
    static MESH_GROUPS: std::cell::RefCell<crate::render::models::QuickMap<MeshFaces, MeshGroups>> = std::cell::RefCell::new(Default::default());
    /// `vertex_facing_into`'s sums of face normals by group.
    static NORMAL_SUMS: std::cell::RefCell<Vec<[f32; 3]>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn mul3(a: &[f32; 9], b: &[f32; 9]) -> [f32; 9] {
    std::array::from_fn(|i| (0..3).map(|k| a[3 * (i / 3) + k] * b[3 * k + i % 3]).sum())
}

pub(crate) fn inverse3(m: &[f32; 9]) -> Option<([f32; 9], f32)> {
    let [a, b, c, d, e, f, g, h, i] = m.map(|x| x as f64);
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-30 {
        return None;
    }
    let r = [e * i - f * h, c * h - b * i, b * f - c * e, f * g - d * i, a * i - c * g, c * d - a * f, d * h - e * g, b * g - a * h, a * e - b * d];
    Some((r.map(|x| (x / det) as f32), det as f32))
}

/// The characters' own lighting (the original has none of its own from the shadows' light): at
/// each point of a mesh's triangles (model space, wound outward as seen in camera space), n · L
/// of its smooth normal (the faces' normals around the same position, by area). Worked out in
/// the model's own space: the walk's model-to-world matrix is itself an isometric projection
/// (height into screen y and depth), so camera space has no true angles there; the light goes
/// into the model through the inverse of camera = A · (B · p + b) + a.
/// `model`: each position once; `faces`: each face's corners among them, wound outward. Appended to
/// `out`, one value a corner. `boxes`: a box's sides each have their own normal, not one rounded over its edges.
#[allow(clippy::too_many_arguments)]
fn vertex_facing_into(model: &[[f32; 3]], faces: impl Iterator<Item = [u32; 3]> + Clone, ma: &[f32; 9], ta: [f32; 3], mb: &[f32; 9], tb: [f32; 3], light: Option<Light>, boxes: bool, out: &mut Vec<f32>) {
    let m = mul3(ma, mb);
    let (Some(light), Some((inv, det))) = (light, inverse3(&m)) else {
        out.extend(faces.flatten().map(|_| 1.0));
        return;
    };
    let apply = |m: &[f32; 9], p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|r| m[3 * r] * p[0] + m[3 * r + 1] * p[1] + m[3 * r + 2] * p[2]) };
    // camera = m · p + t, with t = A · b + a.
    let t = { let q = apply(ma, tb); [q[0] + ta[0], q[1] + ta[1], q[2] + ta[2]] };
    let sign = det.signum();
    let mut sums = NORMAL_SUMS.take();
    sums.clear();
    sums.resize(model.len(), [0.0; 3]);
    // Summed in the order of the faces and their corners, the same at every frame.
    for corners in faces.clone() {
        let [a, b, c] = corners.map(|g| model[g as usize]);
        let n = cross(sub(b, a), sub(c, a)).map(|x| x * sign);
        for g in corners {
            let e = &mut sums[g as usize];
            *e = [e[0] + n[0], e[1] + n[1], e[2] + n[2]];
        }
    }
    let unit = |v: [f32; 3]| { let l = dot(v, v).sqrt(); if l > 0.0 { v.map(|x| x / l) } else { v } };
    let toward = match light {
        Light::Point(l) => Err(apply(&inv, sub(l, t))),
        Light::Direction(d) => Ok(unit(apply(&inv, d))),
    };
    if boxes && is_box(model, faces.clone()) {
        for corners in faces {
            let [a, b, c] = corners.map(|g| model[g as usize]);
            let n = unit(cross(sub(b, a), sub(c, a)).map(|x| x * sign));
            out.extend([a, b, c].map(|p| dot(n, toward.unwrap_or_else(|at| unit(sub(at, p))))));
        }
        NORMAL_SUMS.set(sums);
        return;
    }
    // The answer at each position takes its normal's sum's place.
    for (sum, &p) in sums.iter_mut().zip(model) {
        let l = match toward {
            Ok(d) => d,
            Err(at) => unit(sub(at, p)),
        };
        sum[0] = dot(unit(*sum), l);
    }
    out.extend(faces.flatten().map(|g| sums[g as usize][0]));
    NORMAL_SUMS.set(sums);
}

/// Whether all faces of a mesh lie along each other or at right angles (a crate).
fn is_box(model: &[[f32; 3]], faces: impl Iterator<Item = [u32; 3]>) -> bool {
    let mut first: Option<[f32; 3]> = None;
    faces.map(|corners| corners.map(|g| model[g as usize])).all(|[a, b, c]| {
        let n = cross(sub(b, a), sub(c, a));
        let long = dot(n, n).sqrt();
        if long <= 0.0 {
            return true;
        }
        let n = n.map(|x| x / long);
        let along = dot(*first.get_or_insert(n), n).abs();
        !(0.1..=0.98).contains(&along)
    })
}

/// Whether the light at each pixel shades the bodies, and not this pass.
fn lit_apart() -> bool {
    let s = crate::state();
    s.model_light && s.smooth_models
}

/// How dark a fully shadowed pixel gets (the twin times 1 − this), and how far nearer the light
/// than a receiver the map must be to shade it (camera units: against each surface shading
/// itself). One strength for the walk and battles, chosen by eye with the ground mist, which pales
/// the shadows under it (mist.metal darkens the mist in them by the same strength).
const STRENGTH: f32 = 0.67;
/// The most `--shadow-strength` makes of it: a shadow is never quite black.
const MOST: f32 = 0.9;
const BIAS: f32 = 0.003;
/// The light's radius by its distance, times `--shadow-penumbra` (0.075): what casts a shadow
/// from a distance d along the light softens its edge by this times d each way.
const LIGHT_SIZE: f32 = 0.06 / 0.075;

/// The shader's `ShadowParams` (render/renderer.metal).
#[derive(Default)]
#[repr(C)]
struct ShadowParams {
    light: [[f32; 4]; 4],
    frame_w: f32,
    frame_h: f32,
    k: f32,
    perspective: u32,
    slope: f32,
    offset: f32,
    strength: f32,
    bias: f32,
    feet: u32,
    light_size: f32,
    /// The soft edge's widest radius, in the lengths of `along`.
    widest: f32,
    map_size: f32,
    debug: u32,
    inv_range: f32,
    lit_scale: f32,
    body: f32,
    light_at: [f32; 4],
    /// Not 0 while the background's depths are upscaled (background_plane.rs): a pixel is a
    /// character in front of the upscaled scenery's depth there, as the depth twin got it.
    fine_scenery: u32,
    /// Not 0 where no shadows are drawn, only the clouds' (`cloud_pass`).
    only_clouds: u32,
    /// Not 0 where the models are lit at each pixel (render/model_light.rs): then only what stands before a body shades it here.
    lit_apart: u32,
    unused: u32,
    /// `penumbra::Floor`: two directions on the ground (their `w`: 1 / the sine of the light's height, and how many model units a length is) and up.
    along: [f32; 4],
    beside: [f32; 4],
    up: [f32; 4],
    /// A bridge's shadow (`under_bridge`): of a point in camera space, the places along and across it (0 to 1 under
    /// it) of what hides the light, and how far off that is.
    bridge: [[f32; 4]; 3],
}

/// `ShadowParams::bridge` without one: nothing lies under it.
const NO_BRIDGE: [[f32; 4]; 3] = [[0.0, 0.0, 0.0, -1.0]; 3];

/// How much deeper than its ground a bridge casts its shadow from (Z units), so that it throws none on itself: the
/// ground is bent to the feet on it by up to this.
const BRIDGE_BELOW: f32 = 0.006;

/// A map point at a camera depth, in the walk's camera space.
fn map_to_camera(view: &View, p: [f32; 2], depth: f32) -> [f32; 3] {
    let at = view.screen_point(p);
    // Direct3D's pixel centres lie at whole coordinates.
    screen_to_camera(at[0] - 0.5, at[1] - 0.5, depth * SCREEN_DEPTH, PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32, None)
}

/// The walk's light with a bridge in the location: from its middle to the lamp, in place of the mean from
/// everyone's feet, which turns as they walk and slid the bridge's shadow along. Its depth goes by the
/// scenery's Z, or the shadow would move with the line's slope, too.
fn bridge_light(bridge: &ramps::Bridge, lamp: [f32; 3], line: Line) -> Light {
    let middle = |[a, b]: [f32; 2]| 0.5 * (a + b);
    let p = bridge.ramp.point(middle(bridge.reach), middle(bridge.ramp.sides));
    let toward = sub(lamp, map_to_camera(&View::now(), p, Line::GAME.depth(bridge.ramp.at(p))));
    Light::Direction([toward[0], toward[1], toward[2] / line.slope])
}

/// The bridges in view as casters (render/shadows/ramps.rs): their triangles in camera space, and `ShadowParams::bridge`
/// for the first. Only in the walk, whose light is a direction.
fn bridge_casters(bridges: &[ramps::Bridge], line: Line, light: Light) -> (Vec<[f32; 3]>, [[f32; 4]; 3]) {
    let Light::Direction(toward) = light else { return (Vec::new(), NO_BRIDGE) };
    let view = View::now();
    let (w, h) = (PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32);
    let camera = |p: [f32; 2], z: f32| map_to_camera(&view, p, line.depth(z + BRIDGE_BELOW));
    let outside = |p: [f32; 2]| {
        let at = view.screen_point(p);
        (-at[0]).max(at[0] - w).max(-at[1]).max(at[1] - h)
    };
    let (mut triangles, mut under) = (Vec::new(), NO_BRIDGE);
    for bridge in bridges {
        let cast = bridge.triangles(camera, outside);
        if under == NO_BRIDGE && !cast.is_empty() {
            let corner = |along: f32, side: f32| {
                let p = bridge.ramp.point(along, side);
                camera(p, bridge.ramp.at(p))
            };
            let ([from, to], [left, right]) = (bridge.longer(), bridge.ramp.sides);
            let from_corner = corner(from, left);
            let (along, across) = (sub(corner(to, left), from_corner), sub(corner(from, right), from_corner));
            // p + s · toward = the corner + a · along + b · across, for (a, b, s).
            let rows = [0, 1, 2].map(|k| [along[k], across[k], -toward[k]]);
            if let Some((m, _)) = inverse3(&std::array::from_fn(|i| rows[i / 3][i % 3])) {
                under = std::array::from_fn(|k| {
                    let row = [m[3 * k], m[3 * k + 1], m[3 * k + 2]];
                    [row[0], row[1], row[2], -dot(row, from_corner)]
                });
            }
        }
        triangles.extend(cast);
    }
    (triangles, under)
}

/// Replace hook on `shadow_fill_casters` (`f_0041a8c0`, thiscall, `ret 8`): after each object's
/// draw the game projects every caster's triangles from the light onto the ground into its
/// shadow buffer, which only `shadow_texture_upload` reads. With shadow maps that upload is
/// replaced (`shadow_pass_instead`), so the fill is skipped: about 7% of the game thread in a
/// location. Its two settings are still made as the original makes them,
/// `view_setup_c` (`f_0040d610`) first and `f_00438d50(1.0)` last. `--game-shadow-fill` keeps
/// the fill.
pub fn skip_game_fill(_this: ShadowCasters, _first: u32, _second: u32) -> Flow {
    let s = crate::state();
    if !(s.shadow_maps && s.direct3d) || s.game_shadow_fill {
        return Flow::RunOriginal;
    }
    view_setup_c();
    set_stipple_opacity(1.0);
    Flow::Done(())
}

/// `--shadow-maps`: replaces `shadow_texture_upload` (`f_0040d150`, called once a frame after
/// the 3D scene, where the game draws its shadow squares; cdecl): the casters drawn into the map,
/// then the shadow pass over the frame instead of the game's squares (render/renderer.rs,
/// `shadow_pass`). Returns true: the game's own shadows are not drawn.
pub fn shadow_pass_instead() -> Flow {
    FOR_MIST.set(None);
    FOR_LIGHTS.set(None);
    PROFILE.with_borrow_mut(|p| p.frames += 1);
    if !shadow_pass(false) {
        // No caster in view: the clouds go on.
        cloud_pass(false);
    }
    Flow::Done(())
}

/// The map, the bodies' own lighting and the light worked out from both: over the whole frame, or `own`
/// where the body fading out is, with its faces among the casters'. False without a caster in view.
fn shadow_pass(own: bool) -> bool {
    // The walk's bridges cast as the characters do, also with nobody in view.
    let bridges = if PERSPECTIVE.get() { Vec::new() } else { crate::render::sprite_depths::bridges() };
    let seen_floor = crate::render::shadows::penumbra::floor();
    let floor = with(|s| {
        s.floor = seen_floor.or(s.floor);
        s.floor
    });
    let now = crate::state().frame_time().as_secs_f64();
    let line = scenery_line(now);
    let mut under_bridge = NO_BRIDGE;
    let view = FRAME.with_borrow(|frame| {
        // A body fading out alone in view has the light of the last frame with a caster.
        let light = frame_light(frame).or(LAST_LIGHT.get().filter(|_| own || !bridges.is_empty() && floor.is_some()))?;
        let light = match (bridges.first(), frame.lamp) {
            (Some(bridge), Some(lamp)) => bridge_light(bridge, lamp, line),
            _ => light,
        };
        LAST_LIGHT.set(Some(light));
        if crate::state().log_shadow && !bridges.is_empty() && let Light::Direction(d) = light {
            // Where a point 0.05 (Z) above the floor throws its shadow, in frame pixels: the same all along a crossing.
            let falls = 0.05 / (line.slope * d[2]);
            let corner = View::now().screen_point([0.0; 2]);
            eprintln!("gorky17: shadow: bridge light {:.4} {:.4} {:.4} slope {:.4} falls {:.2} {:.2} map at {:.1} {:.1}", d[0], d[1], d[2], line.slope, falls * d[0] * 0.5 * PROJECTION_WIDTH.get() as f32, falls * d[1] * 0.5 * PROJECTION_HEIGHT.get() as f32, corner[0], corner[1]);
        }
        let (cast, under) = bridge_casters(&bridges, line, light);
        under_bridge = under;
        // Beside the characters' (`frame.triangles`): the bridge has no lighting of its own.
        let with_bridges = (!cast.is_empty()).then(|| {
            let owners: Vec<Object> = frame.owners.iter().copied().chain(cast.iter().map(|_| None)).collect();
            ([&frame.triangles[..], &cast[..]].concat(), owners)
        });
        let (triangles, owners) = with_bridges.as_ref().map_or((&frame.triangles, &frame.owners), |(t, o)| (t, o));
        let view = timed("map triangles (CPU)", || light_view(light, triangles))?;
        GPU.with_borrow_mut(|gpu| {
            let g = gpu_or_new(gpu)?;
            let commands = timed("map and closing (GPU, waited)", || g.draw(triangles, owners, light, &view));
            if !own {
                g.maps += 1;
                dump(g, frame, light);
            }
            Some((view, light, commands))
        })
    });
    if view.is_none() {
        return false;
    }
    let s = crate::state();
    if let (Some((view, light, map_commands)), Some((target, Some(z)))) = (view, s.ddraw.target_and_depth()) {
        let cols = crate::game::widescreen::width() as usize;
        let Some(m) = s.ddraw.metal.as_mut() else {
            return true;
        };
        let (scenery, version) = timed("Z-buffer values (CPU)", || m.scenery_values(z));
        // How much of their shadows who walk on stairs and bridges throw on lower floors, in place of their depths.
        let mut feet = crate::render::shadows::penumbra::feet();
        let (stairs, _) = ramps::stairs();
        let at = View::now();
        for f in &mut feet {
            let (p, z) = (at.map_point([f[0] + 0.5, f[1] + 0.5]), line.slope * f[2] + line.offset);
            let ramps = stairs.iter().chain(bridges.iter().map(|b| &b.ramp));
            f[2] = if !PERSPECTIVE.get() { ramps.map(|r| r.share(p, z)).fold(0.0, f32::max) } else { 0.0 };
        }
        // The shader's feet buffer: the feet, then each one's ground (`penumbra::grounds`).
        let feet_and_grounds: Vec<[f32; 4]> = feet.iter().copied().chain(crate::render::shadows::penumbra::grounds()).collect();
        if s.log_shadow {
            FRAME.with_borrow(|fr| {
                for (o, (m, sc)) in &fr.nearest {
                    if m[2] > -1e8 && sc[2] > -1e8 {
                        let o = object_hex(*o);
                        eprintln!("gorky17: shadow: nearest obj {o} model {:.5} {:.5} {:.5} screen {:.5} {:.5} {:.5}", m[0], m[1], m[2], sc[0], sc[1], sc[2]);
                    }
                }
            });
        }
        if s.log_shadow {
            // How finely the scenery's depth varies: a column (x 200, y 250..300) of 16-bit values.
            static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 600 == 0 {
                let column: Vec<String> = (250..300).map(|y| format!("{}", crate::render::background_plane::scenery_depth(&z, 200, y))).collect();
                eprintln!("gorky17: shadow: scenery column x 200 y 250..300: {}", column.join(" "));
            }
        }
        let floor = floor.unwrap_or_default();
        let light_size = s.shadow_penumbra * LIGHT_SIZE;
        let params = ShadowParams {
            light: view.rows,
            frame_w: PROJECTION_WIDTH.get() as f32,
            frame_h: PROJECTION_HEIGHT.get() as f32,
            k: PERSPECTIVE_SCALE.get(),
            perspective: PERSPECTIVE.get() as u32,
            slope: line.slope,
            offset: line.offset,
            strength: (s.shadow_strength * STRENGTH).min(MOST),
            bias: BIAS / view.depth_range,
            feet: feet.len() as u32,
            light_size,
            widest: light_size * floor.tallest / floor.light_height,
            map_size: MAP_SIZE as f32,
            debug: s.shadow_debug,
            inv_range: 1.0 / view.depth_range,
            lit_scale: LIT_SCALE as f32,
            body: s.shadow_body,
            light_at: match light {
                Light::Point(p) => [p[0], p[1], p[2], 1.0],
                Light::Direction(d) => [d[0], d[1], d[2], 0.0],
            },
            fine_scenery: m.fine_scenery() as u32,
            only_clouds: 0,
            lit_apart: lit_apart() as u32,
            unused: 0,
            along: [floor.along[0], floor.along[1], floor.along[2], 1.0 / floor.light_height],
            beside: [floor.beside[0], floor.beside[1], floor.beside[2], 1.0 / floor.unit],
            up: floor.up,
            bridge: under_bridge,
        };
        // SAFETY: a plain #[repr(C)] struct of 4-byte fields, read as its bytes.
        let bytes = unsafe { std::slice::from_raw_parts((&params as *const ShadowParams).cast::<u8>(), std::mem::size_of::<ShadowParams>()) };
        GPU.with_borrow_mut(|gpu| {
            if let Some(g) = gpu.as_mut() {
                if let Some(commands) = &map_commands {
                    m.note_committed("shadow map", commands);
                }
                let facing_commands = FRAME.with_borrow(|fr| timed("facing buffer (GPU, waited)", || g.draw_facing(&fr.triangles, &fr.facing, [params.frame_w, params.frame_h, params.k, f32::from_bits(params.perspective)])));
                if let Some(commands) = &facing_commands {
                    m.note_committed("facing", commands);
                }
                let smooth = timed("Z-buffer smoothed (GPU, waited)", || g.smooth(&scenery, version, cols, crate::platform::mac::display::HEIGHT));
                let smooth = smooth.map(|(buffer, commands)| {
                    if let Some(commands) = &commands {
                        m.note_committed("smooth", commands);
                    }
                    buffer
                });
                if let (Some(facing), Some(smooth)) = (g.facing.as_ref(), smooth) {
                    let _t = Timer::new("shadow pass encoded (CPU)");
                    clouds::with_clouds(|clouds| m.shadow_pass(target, &g.closed, &g.owner, facing, &scenery, &smooth, &g.min_map, bytes, &feet_and_grounds, clouds, own));
                    if !own {
                        FOR_MIST.set(Some(ForMist { map: g.closed.clone(), owners: g.owner.clone(), facing: facing.clone(), params: bytes.to_vec(), feet: feet_and_grounds.clone() }));
                        FOR_LIGHTS.set(Some(Receivers { params: bytes.to_vec(), feet: feet_and_grounds.clone(), scenery: scenery.clone(), smooth: smooth.clone() }));
                    }
                }
            }
        });
    }
    true
}

/// The clouds' shadows alone (render/clouds.rs), by the same pass: where no caster is in view, and
/// without the shadow maps, whose game's own shadows are drawn after. `own`: only on the body fading out.
pub fn cloud_pass(own: bool) {
    let s = crate::state();
    if !clouds::here() || s.shadow_debug != 0 {
        return;
    }
    let Some((target, Some(z))) = s.ddraw.target_and_depth() else { return };
    let Some(m) = s.ddraw.metal.as_mut() else { return };
    let (scenery, version) = m.scenery_values(z);
    let params = ShadowParams { slope: 1.0, fine_scenery: m.fine_scenery() as u32, only_clouds: 1, ..ShadowParams::default() };
    // SAFETY: a plain #[repr(C)] struct of 4-byte fields, read as its bytes.
    let bytes = unsafe { std::slice::from_raw_parts((&params as *const ShadowParams).cast::<u8>(), std::mem::size_of::<ShadowParams>()) };
    GPU.with_borrow_mut(|gpu| {
        // The shadows' textures and buffers are stand-ins the shader doesn't read.
        let Some(g) = gpu_or_new(gpu) else { return };
        let Some((smooth, commands)) = g.smooth(&scenery, version, crate::game::widescreen::width() as usize, crate::platform::mac::display::HEIGHT) else { return };
        if let Some(commands) = &commands {
            m.note_committed("smooth", commands);
        }
        clouds::with_clouds(|clouds| m.shadow_pass(target, &g.closed, &g.owner, &g.min_map, &scenery, &smooth, &g.min_map, bytes, &[], clouds, own));
    });
}

/// This frame's light: the battle's point, or the mean of the walk's offsets (a direction; with a bridge `bridge_light`).
/// The casters' faces turned away from the light (wound outward by `mesh_faces`): the map holds
/// the far side of each body ("second-depth" shadow mapping), so a body's own side turned from
/// the light is not shaded by its other side (the game's lighting lights those; else a head's
/// shadow leaves a hole on a shoulder), while what lies between it and the light (a
/// head above a shoulder, another character) still shades it. `--shadow-all-faces`: every face.
/// Each point with its caster's number in `w` (its place in this frame's feet, from 1; 0 for a
/// caster without feet): the map keeps whose shadow each texel is (`Gpu::owner`).
/// Written into `out` (at least as long as `triangles`), the number of points written.
fn away_from_light_into(triangles: &[[f32; 3]], owners: &[Object], light: Light, out: &mut [[f32; 4]]) -> usize {
    let objects = crate::render::shadows::penumbra::feet_objects();
    let number = |o: Object| objects.iter().position(|&f| f == o).map_or(0.0, |i| (i + 1) as f32);
    let all = crate::state().shadow_all_faces;
    let mut n = 0;
    for (t, o) in triangles.chunks_exact(3).zip(owners.chunks_exact(3)) {
        if !all {
            let w = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let to_light = match light {
                Light::Point(p) => sub(p, t[0]),
                Light::Direction(d) => d,
            };
            if dot(w, to_light) > 0.0 {
                continue;
            }
        }
        let k = number(o[0]);
        for p in t {
            out[n] = [p[0], p[1], p[2], k];
            n += 1;
        }
    }
    n
}

/// The light of the last frame's shadows, in the camera's space.
pub fn last_light() -> Option<Light> {
    LAST_LIGHT.get()
}

fn frame_light(frame: &Frame) -> Option<Light> {
    match (frame.point, frame.offsets.is_empty()) {
        (Some(p), _) => Some(Light::Point(p)),
        (None, false) => {
            let n = frame.offsets.len() as f32;
            Some(Light::Direction(frame.offsets.iter().fold([0.0; 3], |m, o| [m[0] + o[0] / n, m[1] + o[1] / n, m[2] + o[2] / n])))
        }
        (None, true) => None,
    }
}

/// `compile_ahead`'s thread, until its result is taken.
static AHEAD: std::sync::Mutex<Option<std::thread::JoinHandle<Result<Gpu, String>>>> = std::sync::Mutex::new(None);

/// Makes the GPU side on a thread of its own as the game starts: made at the first shadow, it held
/// up the first location by 0.1 s when macOS had not kept its shaders compiled.
pub fn compile_ahead() {
    *AHEAD.lock().unwrap() = Some(std::thread::spawn(Gpu::new));
}

fn gpu_or_new(gpu: &mut Option<Gpu>) -> Option<&mut Gpu> {
    if gpu.is_none() {
        let ahead = AHEAD.lock().unwrap().take();
        let made = match ahead {
            Some(thread) => thread.join().unwrap_or_else(|_| Err("making it failed".into())),
            None => Gpu::new(),
        };
        match made {
            Ok(g) => {
                eprintln!("gorky17: shadow map: {MAP_SIZE} x {MAP_SIZE}");
                *gpu = Some(g);
            }
            Err(e) => {
                eprintln!("gorky17: warning: shadow map: {e}");
                return None;
            }
        }
    }
    gpu.as_mut()
}

/// `--dump-shadow-map`: every 100th map saved.
fn dump(g: &Gpu, frame: &Frame, light: Light) {
    if let Some(dir) = crate::state().dump_shadow_map.clone() {
        if g.maps % 100 == 0 {
            let path = dir.join(format!("shadow_map_{:06}.bmp", g.maps));
            match g.save(&path) {
                Ok(()) => eprintln!("gorky17: shadow map: {} ({} triangles, {light:?})", path.display(), frame.triangles.len() / 3),
                Err(e) => eprintln!("gorky17: warning: shadow map: {}: {e}", path.display()),
            }
        }
    }
}

/// The frame is finished (Flip, ddraw.rs). Without `--shadow-maps` the casters are drawn into
/// the map here (for `--dump-shadow-map`); with it, at the shadow pass.
/// The frame's vectors are emptied, keeping their memory for the next frame.
pub fn end_frame() {
    if crate::state().direct3d && !crate::state().shadow_maps {
        FRAME.with_borrow(draw_unused_map);
    }
    forget_frame();
}

/// What the frame drawn so far has left for the shadow map is forgotten: at its end, and after the
/// moment is drawn again in the original's look (original_look.rs, `draw_twin`), which has no end
/// of its own.
pub fn forget_frame() {
    FRAME.with_borrow_mut(Frame::clear);
    LAID.set(false);
    FADING.set(None);
    FADING_FEET.set(None);
    crate::render::whole_fade::frame_over();
}

/// Without `--shadow-maps`: the casters drawn into a map only for `--dump-shadow-map`.
fn draw_unused_map(frame: &Frame) {
    let Some(light) = frame_light(frame) else { return };
    LAST_LIGHT.set(Some(light));
    let Some(view) = light_view(light, &frame.triangles) else { return };
    GPU.with_borrow_mut(|gpu| {
        if let Some(g) = gpu_or_new(gpu) {
            g.draw(&frame.triangles, &frame.owners, light, &view);
            g.maps += 1;
            dump(g, frame, light);
        }
    });
}

pub type Texture = objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLTexture>>;
pub type Buffer = objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLBuffer>>;

const SHADER: &str = include_str!("map.metal");

/// The facing buffer's pixels per game pixel.
const LIT_SCALE: usize = 2;

/// The GPU side: the depth-only pipeline and the map.
struct Gpu {
    queue: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLCommandQueue>>,
    device: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLDevice>>,
    pipeline: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLRenderPipelineState>>,
    depth_state: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLDepthStencilState>>,
    map: Texture,
    /// The map closed (`close`), what the shadow pass reads, and the step between.
    between: Texture,
    closed: Texture,
    close_nearest: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLRenderPipelineState>>,
    close_farthest: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLRenderPipelineState>>,
    always: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLDepthStencilState>>,
    /// The scenery's depths smoothed (`smooth`): the kernel, and the step between and the result
    /// (made for the frame's width).
    smooth_pipeline: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLComputePipelineState>>,
    smoothed: Option<[Buffer; 2]>,
    /// The version of the input `smoothed`'s result was made from (`Renderer::scenery_values`), and of the stairs':
    /// the same depths again need no new work. Not the buffer itself: its buffers are reused.
    smoothed_from: Option<(u64, u64)>,
    /// The scenery's depths with open stairs as ramps (`lay_stairs`; ramps.rs), smoothed in their place.
    lay_stairs: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLComputePipelineState>>,
    laid: Option<Buffer>,
    /// Vertex buffers for the map's triangles and the facing points, given out again once the
    /// GPU has finished the command buffer that used them (`vertex_buffer`).
    vertices: crate::render::renderer::Reuse<Buffer>,
    /// Beside the map: whose shadow each texel is (the caster's number in this frame's feet,
    /// from 1; 0 none), so the soft edge grows from that caster's feet.
    owner: Texture,
    /// The closed map's minimum depths (`close`): R32Float at half the map's size with all its
    /// mip levels, what the shadow pass reads; the kernels that make it, and one single-level
    /// view of each level to write it through.
    min_map: Texture,
    min_levels: Vec<Texture>,
    min_first: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLComputePipelineState>>,
    min_next: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLComputePipelineState>>,
    /// Maps drawn so far.
    maps: u64,
    facing_pipeline: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLRenderPipelineState>>,
    /// The characters' n · L and camera depth from the camera (`draw_facing`), and its depth
    /// buffer; made for the frame's size.
    facing: Option<Texture>,
    facing_depth: Option<Texture>,
}

// SAFETY: Metal objects may be used from any thread (Apple's documentation), and the rest is
// plain data; it is moved to the game thread once, before its first use (`compile_ahead`).
unsafe impl Send for Gpu {}

impl Gpu {
    fn new() -> Result<Gpu, String> {
        use objc2_foundation::NSString;
        use objc2_metal::*;
        let metal = crate::platform::mac::display::metal()?;
        let (device, queue) = (metal.device.clone(), metal.queue.clone());
        let library = device.newLibraryWithSource_options_error(&NSString::from_str(SHADER), None).map_err(|e| format!("the shader doesn't compile: {e}"))?;
        let vertex = library.newFunctionWithName(&NSString::from_str("shadow_vertex")).ok_or("no shadow_vertex")?;
        let d = MTLRenderPipelineDescriptor::new();
        d.setVertexFunction(Some(&vertex));
        d.setFragmentFunction(Some(&*library.newFunctionWithName(&NSString::from_str("shadow_fragment")).ok_or("no shadow_fragment")?));
        // SAFETY: attachment 0 exists.
        unsafe { d.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(MTLPixelFormat::R16Uint);
        d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
        let pipeline = device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no pipeline: {e}"))?;
        // SAFETY: plain descriptor setters.
        let depth_state = unsafe {
            let d = MTLDepthStencilDescriptor::new();
            d.setDepthCompareFunction(MTLCompareFunction::Less);
            d.setDepthWriteEnabled(true);
            device.newDepthStencilStateWithDescriptor(&d).ok_or("no depth state")?
        };
        let depth_texture = || {
            // SAFETY: plain descriptor setters.
            unsafe {
                let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::Depth32Float, MAP_SIZE, MAP_SIZE, false);
                d.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
                d.setStorageMode(MTLStorageMode::Private);
                device.newTextureWithDescriptor(&d).ok_or("no shadow map texture")
            }
        };
        let (map, between, closed) = (depth_texture()?, depth_texture()?, depth_texture()?);
        let close_pipeline = |name: &str| -> Result<_, String> {
            let d = MTLRenderPipelineDescriptor::new();
            d.setVertexFunction(Some(&*library.newFunctionWithName(&NSString::from_str("close_vertex")).ok_or("no close_vertex")?));
            d.setFragmentFunction(Some(&*library.newFunctionWithName(&NSString::from_str(name)).ok_or("no close fragment")?));
            d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no close pipeline: {e}"))
        };
        let (close_nearest, close_farthest) = (close_pipeline("close_nearest")?, close_pipeline("close_farthest")?);
        let smooth_pipeline = device
            .newComputePipelineStateWithFunction_error(&*library.newFunctionWithName(&NSString::from_str("smooth_depths")).ok_or("no smooth_depths")?)
            .map_err(|e| format!("no smoothing pipeline: {e}"))?;
        // SAFETY: plain descriptor setters.
        let always = unsafe {
            let d = MTLDepthStencilDescriptor::new();
            d.setDepthCompareFunction(MTLCompareFunction::Always);
            d.setDepthWriteEnabled(true);
            device.newDepthStencilStateWithDescriptor(&d).ok_or("no depth state")?
        };
        // SAFETY: plain descriptor setters.
        let owner = unsafe {
            let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::R16Uint, MAP_SIZE, MAP_SIZE, false);
            d.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
            d.setStorageMode(MTLStorageMode::Private);
            device.newTextureWithDescriptor(&d).ok_or("no shadow owner texture")?
        };
        let facing_pipeline = {
            let d = MTLRenderPipelineDescriptor::new();
            d.setVertexFunction(Some(&*library.newFunctionWithName(&NSString::from_str("facing_vertex")).ok_or("no facing_vertex")?));
            d.setFragmentFunction(Some(&*library.newFunctionWithName(&NSString::from_str("facing_fragment")).ok_or("no facing_fragment")?));
            // SAFETY: attachment 0 exists.
            unsafe { d.colorAttachments().objectAtIndexedSubscript(0) }.setPixelFormat(MTLPixelFormat::RG32Float);
            d.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
            device.newRenderPipelineStateWithDescriptor_error(&d).map_err(|e| format!("no facing pipeline: {e}"))?
        };
        let kernel = |name: &str| -> Result<_, String> {
            device
                .newComputePipelineStateWithFunction_error(&*library.newFunctionWithName(&NSString::from_str(name)).ok_or_else(|| format!("no {name}"))?)
                .map_err(|e| format!("no {name} pipeline: {e}"))
        };
        let (min_first, min_next, lay_stairs) = (kernel("min_first")?, kernel("min_next")?, kernel("lay_stairs")?);
        // SAFETY: plain descriptor setters; views of single levels of the texture just made.
        let (min_map, min_levels) = unsafe {
            let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::R32Float, MAP_SIZE / 2, MAP_SIZE / 2, true);
            d.setUsage(MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite);
            d.setStorageMode(MTLStorageMode::Private);
            let t = device.newTextureWithDescriptor(&d).ok_or("no minimum depth texture")?;
            let levels = (0..t.mipmapLevelCount())
                .map(|l| {
                    t.newTextureViewWithPixelFormat_textureType_levels_slices(MTLPixelFormat::R32Float, MTLTextureType::MTLTextureType2D, objc2_foundation::NSRange { location: l, length: 1 }, objc2_foundation::NSRange { location: 0, length: 1 })
                        .ok_or("no minimum depth level view")
                })
                .collect::<Result<Vec<_>, _>>()?;
            (t, levels)
        };
        Ok(Gpu { queue, device, pipeline, depth_state, map, between, closed, close_nearest, close_farthest, always, smooth_pipeline, smoothed: None, smoothed_from: None, lay_stairs, laid: None, vertices: crate::render::renderer::Reuse::new(), owner, min_map, min_levels, min_first, min_next, maps: 0, facing_pipeline, facing: None, facing_depth: None })
    }

    /// A shared buffer of at least `bytes` bytes the GPU is not using: a finished one, or a new
    /// one (rounded up to a power of two, 64 KB at least).
    fn vertex_buffer(&mut self, bytes: usize) -> Option<Buffer> {
        use objc2_metal::*;
        if let Some(b) = self.vertices.take().filter(|b| b.length() >= bytes) {
            return Some(b);
        }
        self.device.newBufferWithLength_options(bytes.next_power_of_two().max(65536), MTLResourceOptions::MTLResourceStorageModeShared)
    }

    /// The caster triangles (camera space) turned away from the light, into the map as the light
    /// sees them, each point with its caster's number in `w` (`away_from_light_into`). Returns
    /// the command buffer (the map and its closing).
    fn draw(&mut self, triangles: &[[f32; 3]], owners: &[Object], light: Light, view: &LightView) -> Option<crate::render::renderer::CommandBuffer> {
        use objc2_metal::*;
        use std::ptr::NonNull;
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        let buffer = self.vertex_buffer(std::mem::size_of_val(triangles) / 3 * 4)?;
        // SAFETY: the buffer holds at least triangles.len() float4s (`vertex_buffer`), is shared
        // (page-aligned contents) and the GPU is done with it.
        let out = unsafe { std::slice::from_raw_parts_mut(buffer.contents().as_ptr() as *mut [f32; 4], triangles.len()) };
        let count = away_from_light_into(triangles, owners, light, out);
        let columns = view.columns();
        // SAFETY: the attachments exist; the shader reads float4s (`count` of them written) and a
        // float4x4 (16 floats, column-major).
        unsafe {
            let o = pass.colorAttachments().objectAtIndexedSubscript(0);
            o.setTexture(Some(&self.owner));
            o.setLoadAction(MTLLoadAction::Clear);
            o.setClearColor(MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 });
            o.setStoreAction(MTLStoreAction::Store);
            let d = pass.depthAttachment();
            d.setTexture(Some(&self.map));
            d.setLoadAction(MTLLoadAction::Clear);
            d.setClearDepth(1.0);
            d.setStoreAction(MTLStoreAction::Store);
            let commands = crate::render::renderer::command_buffer(&self.queue)?;
            let encoder = commands.renderCommandEncoderWithDescriptor(&pass)?;
            encoder.setRenderPipelineState(&self.pipeline);
            encoder.setDepthStencilState(Some(&self.depth_state));
            encoder.setCullMode(MTLCullMode::None);
            encoder.setVertexBuffer_offset_atIndex(Some(&buffer), 0, 0);
            encoder.setVertexBytes_length_atIndex(NonNull::from(&columns).cast(), 64, 1);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, count);
            encoder.endEncoding();
            self.close(&commands);
            commands.commit();
            if crate::state().profile_shadows {
                commands.waitUntilCompleted();
            }
            self.vertices.keep(buffer, commands.clone());
            Some(commands)
        }
    }

    /// The scenery's depths (`from`, `w` × `h` floats: the Z-buffer, `Renderer::scenery_values`)
    /// smoothed on the GPU (the `smooth_depths` kernel, across then down), for the shadow pass.
    /// Committed before the frame's command buffer on the same queue, so done before the pass
    /// reads it; the command buffer is returned (none when `version` is the one the last result
    /// was made from: the Z-buffer did not change).
    fn smooth(&mut self, from: &Buffer, version: u64, w: usize, h: usize) -> Option<(Buffer, Option<crate::render::renderer::CommandBuffer>)> {
        use objc2_metal::*;
        use std::ptr::NonNull;
        if w * h == 0 || from.length() != w * h * 4 {
            return None;
        }
        let (stairs, stairs_version) = ramps::stairs();
        let version = (version, stairs_version);
        // (depth, slope across, slope down, 1 on open stairs) a pixel.
        let bytes = w * h * 16;
        if let (Some(previous), Some([_, result])) = (&self.smoothed_from, &self.smoothed) {
            if *previous == version && result.length() == bytes {
                return Some((result.clone(), None));
            }
        }
        if self.smoothed.as_ref().is_none_or(|b| b[0].length() != bytes) {
            let make = || self.device.newBufferWithLength_options(bytes, MTLResourceOptions::MTLResourceStorageModePrivate);
            self.smoothed = Some([make()?, make()?]);
        }
        if !stairs.is_empty() && self.laid.as_ref().is_none_or(|b| b.length() != from.length()) {
            self.laid = Some(self.device.newBufferWithLength_options(from.length(), MTLResourceOptions::MTLResourceStorageModePrivate)?);
        }
        let [between, result] = self.smoothed.as_ref()?;
        // SAFETY: the kernel reads w × h floats (across) or float4s (down) and a uint3, and writes w × h float4s;
        // `lay_stairs` reads and writes w × h floats, and reads eight 4-byte values and the stairs.
        unsafe {
            let commands = crate::render::renderer::command_buffer(&self.queue)?;
            let size_of = MTLSize { width: w, height: h, depth: 1 };
            let from = match self.laid.as_ref().filter(|_| !stairs.is_empty()) {
                Some(laid) => {
                    let ramps = ramps::for_kernel(&stairs);
                    let view = View::now();
                    // `LaidView`: the camera, the frame's middle, the pull, the frame's width and how many stairs.
                    let place = [view.camera[0] as f32, view.camera[1] as f32, view.centre[0], view.centre[1], view.pull(), f32::from_bits(w as u32), f32::from_bits(ramps.len() as u32), 0.0];
                    let encoder = commands.computeCommandEncoder()?;
                    encoder.setComputePipelineState(&self.lay_stairs);
                    encoder.setBuffer_offset_atIndex(Some(&**from), 0, 0);
                    encoder.setBuffer_offset_atIndex(Some(&**laid), 0, 1);
                    encoder.setBytes_length_atIndex(NonNull::from(&place).cast(), std::mem::size_of_val(&place), 2);
                    encoder.setBytes_length_atIndex(NonNull::from(&ramps[..]).cast(), std::mem::size_of_val(&ramps[..]), 3);
                    encoder.dispatchThreads_threadsPerThreadgroup(size_of, MTLSize { width: 16, height: 16, depth: 1 });
                    encoder.endEncoding();
                    laid
                }
                None => from,
            };
            for (output, across) in [(&**between, 1u32), (&**result, 0u32)] {
                let encoder = commands.computeCommandEncoder()?;
                encoder.setComputePipelineState(&self.smooth_pipeline);
                let size = [w as u32, h as u32, across, 0];
                encoder.setBuffer_offset_atIndex(Some(&**from), 0, 0);
                // Written by the first pass, read by the second (a stand-in in the first).
                encoder.setBuffer_offset_atIndex(Some(if across == 1 { &**result } else { &**between }), 0, 3);
                encoder.setBuffer_offset_atIndex(Some(output), 0, 1);
                encoder.setBytes_length_atIndex(NonNull::from(&size).cast(), 16, 2);
                encoder.dispatchThreads_threadsPerThreadgroup(size_of, MTLSize { width: 16, height: 16, depth: 1 });
                encoder.endEncoding();
            }
            commands.commit();
            if crate::state().profile_shadows {
                commands.waitUntilCompleted();
            }
            let result = result.clone();
            self.smoothed_from = Some(version);
            Some((result, Some(commands)))
        }
    }

    /// The map closed into `closed`: a character's pieces (torso, limbs) part slightly at the
    /// joints as it moves, and the light through such a crack (a texel or two in the map, a long
    /// line on the walk's nearly edge-on ground) shows as lit pixels running over the shadow.
    /// The nearest depth over 5 x 5 texels, then the farthest over 5 x 5
    /// of that: cracks up to 4 texels wide filled, the outlines where they were (the game's own
    /// shadows hid the cracks in their 256-texel buffer). Each square as a pass along the rows
    /// and one down the columns, through `between`.
    fn close(&self, commands: &objc2::runtime::ProtocolObject<dyn objc2_metal::MTLCommandBuffer>) {
        use objc2_metal::*;
        use std::ptr::NonNull;
        let (across, down) = ([1i32, 0], [0i32, 1]);
        let passes = [
            (&self.map, &self.between, &self.close_nearest, across),
            (&self.between, &self.closed, &self.close_nearest, down),
            (&self.closed, &self.between, &self.close_farthest, across),
            (&self.between, &self.closed, &self.close_farthest, down),
        ];
        for (from, to, pipeline, step) in passes {
            let pass = MTLRenderPassDescriptor::renderPassDescriptor();
            // SAFETY: the depth attachment exists; the shader reads one depth texture and an int2.
            unsafe {
                let d = pass.depthAttachment();
                d.setTexture(Some(to));
                d.setLoadAction(MTLLoadAction::DontCare);
                d.setStoreAction(MTLStoreAction::Store);
                let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return };
                encoder.setRenderPipelineState(pipeline);
                encoder.setDepthStencilState(Some(&self.always));
                encoder.setFragmentTexture_atIndex(Some(from), 0);
                encoder.setFragmentBytes_length_atIndex(NonNull::from(&step).cast(), 8, 0);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
                encoder.endEncoding();
            }
        }
        // The minimum depths of the closed map as a pyramid (the shadow pass's early out).
        let Some(encoder) = commands.computeCommandEncoder() else { return };
        for (l, to) in self.min_levels.iter().enumerate() {
            let (size, from) = (to.width(), if l == 0 { &self.closed } else { &self.min_levels[l - 1] });
            encoder.setComputePipelineState(if l == 0 { &self.min_first } else { &self.min_next });
            // SAFETY: the kernels read the texture at 0 and write the one at 1.
            unsafe {
                encoder.setTexture_atIndex(Some(from), 0);
                encoder.setTexture_atIndex(Some(to), 1);
                let side = size.min(8);
                encoder.dispatchThreads_threadsPerThreadgroup(MTLSize { width: size, height: size, depth: 1 }, MTLSize { width: side, height: side, depth: 1 });
            }
        }
        encoder.endEncoding();
    }

    /// The characters' triangles (camera space, with n · L at each point) from the camera into
    /// the facing buffer: n · L and camera depth of the nearest surface (cleared to depth -1).
    /// `frame` is the game frame's width, height, k and the perspective flag (as bits).
    fn draw_facing(&mut self, triangles: &[[f32; 3]], facing_values: &[f32], frame: [f32; 4]) -> Option<crate::render::renderer::CommandBuffer> {
        use objc2_metal::*;
        use std::ptr::NonNull;
        let (w, h) = (frame[0] as usize * LIT_SCALE, frame[1] as usize * LIT_SCALE);
        if w == 0 || h == 0 {
            return None;
        }
        if self.facing.as_ref().is_none_or(|t| t.width() != w || t.height() != h) {
            let make = |format, usage| {
                // SAFETY: plain descriptor setters.
                unsafe {
                    let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, w, h, false);
                    d.setUsage(usage);
                    d.setStorageMode(MTLStorageMode::Private);
                    self.device.newTextureWithDescriptor(&d)
                }
            };
            self.facing = make(MTLPixelFormat::RG32Float, MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
            self.facing_depth = make(MTLPixelFormat::Depth32Float, MTLTextureUsage::RenderTarget);
        }
        // Each point as [x, y, z, n · L] straight into a reused buffer.
        let count = triangles.len().min(facing_values.len());
        let vertices = if count == 0 { None } else { self.vertex_buffer(count * 16) };
        if let Some(buffer) = &vertices {
            // SAFETY: the buffer holds at least `count` float4s (`vertex_buffer`), shared, and the GPU is done with it.
            let out = unsafe { std::slice::from_raw_parts_mut(buffer.contents().as_ptr() as *mut [f32; 4], count) };
            for ((o, p), &f) in out.iter_mut().zip(triangles).zip(facing_values) {
                *o = [p[0], p[1], p[2], f];
            }
        }
        let (Some(facing), Some(depth)) = (self.facing.as_ref(), self.facing_depth.as_ref()) else { return None };
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: the attachments exist; the vertex buffer holds `shade` (float4 each); the
        // parameters are four 4-byte values as FacingParams.
        unsafe {
            let c = pass.colorAttachments().objectAtIndexedSubscript(0);
            c.setTexture(Some(facing));
            c.setLoadAction(MTLLoadAction::Clear);
            c.setClearColor(MTLClearColor { red: 1.0, green: -1.0, blue: 0.0, alpha: 0.0 });
            c.setStoreAction(MTLStoreAction::Store);
            let d = pass.depthAttachment();
            d.setTexture(Some(depth));
            d.setLoadAction(MTLLoadAction::Clear);
            d.setClearDepth(1.0);
            d.setStoreAction(MTLStoreAction::DontCare);
            let Some(commands) = crate::render::renderer::command_buffer(&self.queue) else { return None };
            let Some(encoder) = commands.renderCommandEncoderWithDescriptor(&pass) else { return None };
            encoder.setRenderPipelineState(&self.facing_pipeline);
            encoder.setDepthStencilState(Some(&self.depth_state));
            encoder.setCullMode(MTLCullMode::None);
            if let Some(buffer) = vertices {
                encoder.setVertexBuffer_offset_atIndex(Some(&buffer), 0, 0);
                encoder.setVertexBytes_length_atIndex(NonNull::from(&frame).cast(), 16, 1);
                encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, count);
                encoder.endEncoding();
                commands.commit();
                if crate::state().profile_shadows {
                    commands.waitUntilCompleted();
                }
                self.vertices.keep(buffer, commands.clone());
            } else {
                encoder.endEncoding();
                commands.commit();
                if crate::state().profile_shadows {
                    commands.waitUntilCompleted();
                }
            }
            Some(commands)
        }
    }

    /// `--dump-shadow-map`: the map as a picture (depth 0 black, 1 white).
    fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        use objc2_metal::*;
        let bytes = MAP_SIZE * MAP_SIZE * 4;
        let buffer = self.device.newBufferWithLength_options(bytes, MTLResourceOptions::MTLResourceStorageModeShared).ok_or_else(|| std::io::Error::other("no buffer"))?;
        let commands = crate::render::renderer::command_buffer(&self.queue).ok_or_else(|| std::io::Error::other("no command buffer"))?;
        let blit = commands.blitCommandEncoder().ok_or_else(|| std::io::Error::other("no blit encoder"))?;
        let mut depths = vec![0f32; MAP_SIZE * MAP_SIZE];
        // SAFETY: the map is MAP_SIZE² 32-bit floats; the buffer holds them all; read after the
        // copy has completed.
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                &self.map, 0, 0, MTLOrigin { x: 0, y: 0, z: 0 }, MTLSize { width: MAP_SIZE, height: MAP_SIZE, depth: 1 }, &buffer, 0, MAP_SIZE * 4, bytes,
            );
            blit.endEncoding();
            commands.commit();
            commands.waitUntilCompleted();
            std::ptr::copy_nonoverlapping(buffer.contents().as_ptr() as *const f32, depths.as_mut_ptr(), depths.len());
        }
        // Stretch the depths seen (below 1) over the grey scale, so the casters show.
        let (lo, hi) = depths.iter().filter(|&&d| d < 1.0).fold((f32::MAX, f32::MIN), |(a, b), &d| (a.min(d), b.max(d)));
        let bgra: Vec<u8> = depths
            .iter()
            .flat_map(|&d| {
                let g = if d >= 1.0 { 255 } else { (((d - lo) / (hi - lo).max(1e-6)) * 200.0) as u8 };
                [g, g, g, 255]
            })
            .collect();
        crate::platform::mac::display::save_bmp_bgra(path, &bgra, MAP_SIZE, MAP_SIZE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_finds_the_line_and_leaves_hidden_feet_out() {
        let mut c = Calibration::default();
        assert_eq!(c.current(), Line::GAME);
        // Feet on the ground of the first battle's line, and some hidden behind scenery.
        for i in 0..40 {
            let d = 0.62 + 0.004 * i as f32;
            c.add(100.0, 100.0 + i as f32, d, 0.9047 * d + 0.0902);
            if i % 5 == 0 {
                c.add(200.0, 100.0 + i as f32, d + 0.001, 0.9047 * d + 0.0902 - 0.05);
            }
        }
        let (l, kept) = c.line.unwrap();
        assert!((l.slope - 0.9047).abs() < 1e-3 && (l.offset - 0.0902).abs() < 1e-3, "{l:?}");
        assert_eq!(kept, 40);
        assert!((l.depth(0.9047 * 0.7 + 0.0902) - 0.7).abs() < 1e-4);
    }

    #[test]
    fn calibration_takes_the_most_common_offset_not_the_median() {
        // The walk: feet at one depth; on visible ground (scenery 0.0021 deeper) along 30 pixels,
        // behind scenery (0.08 to 0.29 nearer) along 40: the median would be a hidden one.
        let mut c = Calibration::default();
        for i in 0..30 {
            c.add(300.0 + i as f32, 240.0, 0.4994, 0.50151);
        }
        for i in 0..40 {
            c.add(100.0 + i as f32, 300.0, 0.4994, 0.4194 - 0.005 * i as f32);
        }
        // Standing still adds nothing more.
        for _ in 0..100 {
            c.add(100.0, 300.0, 0.4994, 0.4194);
        }
        let (l, kept) = c.line.unwrap();
        assert_eq!(l.slope, 1.0);
        assert!((l.offset - 0.0021).abs() < 1e-4, "{l:?}");
        assert!(kept >= 30, "{kept}");
    }

    #[test]
    fn calibration_ignores_feet_all_hidden_by_one_thing() {
        // The boat of the arrival: at first all feet pass behind the silos, at one depth.
        let mut c = Calibration::default();
        for i in 0..60 {
            c.add(430.0, 100.0 + i as f32, 0.506, 0.4363);
        }
        assert_eq!(c.current(), Line::GAME);
        c.add(429.0, 170.0, 0.5005, 0.5249);
        assert!((c.current().offset - 0.0244).abs() < 1e-4, "{:?}", c.current());
    }

    #[test]
    fn depths_lose_their_steps_at_any_slope_and_keep_their_edges() {
        let row = |z: &dyn Fn(f32) -> f32| std::array::from_fn(|i| Some((z(i as f32 - ROW_MIDDLE as f32) / DEPTH_STEP).floor() * DEPTH_STEP));
        // Broad steps, and nearly two a pixel (a low camera's floor): the line through them, half a step
        // below the depths they were cut from.
        for slope in [0.05, 0.3, 1.4, 1.9f32].map(|s| s * DEPTH_STEP) {
            for start in [0.5, 0.501, 0.5023f32] {
                let (z, found, _) = line_through(&row(&|k| start + slope * k), &[0.0; ROW]).unwrap();
                assert!((z + 0.5 * DEPTH_STEP - start).abs() < 0.3 * DEPTH_STEP, "slope {slope}: {z} for {start}");
                assert!((found - slope).abs() < 0.1 * DEPTH_STEP, "slope {slope}: {found}");
            }
        }
        // A crate's edge 3 pixels on: the floor before it as without the crate.
        let (z, found, _) = line_through(&row(&|k| if k < 3.0 { 0.5 + 1.4 * DEPTH_STEP * k } else { 0.4 }), &[0.0; ROW]).unwrap();
        assert!((z + 0.5 * DEPTH_STEP - 0.5).abs() < 0.4 * DEPTH_STEP && (found - 1.4 * DEPTH_STEP).abs() < 0.15 * DEPTH_STEP, "{z} {found}");
        assert!(line_through(&[None; ROW], &[0.0; ROW]).is_none());
    }

    #[test]
    fn a_refitted_line_is_eased_in() {
        let (a, b) = (Line::GAME, Line { slope: 1.2, offset: 0.1 });
        assert_eq!(follow_line(None, b, 5.0), b);
        assert_eq!(follow_line(Some((a, 5.0)), b, 5.0), a);
        // The same whatever the frame rate.
        let half = follow_line(Some((a, 5.0)), b, 5.1);
        let twice = follow_line(Some((follow_line(Some((a, 5.0)), b, 5.05), 5.05)), b, 5.1);
        assert!((half.offset - twice.offset).abs() < 1e-5 && half.offset > 0.04 && half.offset < 0.06, "{half:?}");
        assert!((follow_line(Some((a, 5.0)), b, 6.0).offset - 0.1).abs() < 1e-3);
    }

    #[test]
    fn calibration_with_one_depth_measures_the_offset_only() {
        let mut c = Calibration::default();
        for i in 0..6 {
            c.add(100.0 + i as f32, 100.0, 0.70, 0.725 + 0.0001 * i as f32);
        }
        let (l, _) = c.line.unwrap();
        assert_eq!(l.slope, 1.0);
        assert!((l.offset - 0.02525).abs() < 1e-3, "{l:?}");
    }

    #[test]
    fn calibration_keeps_a_steep_line_when_one_hero_walks() {
        // The lab's generator entrance: three heroes on a line of slope 1.32, then the two
        // nearer ones walk a little (many samples at about their depths). Refitted from slope 1
        // alone, the two would settle at slope 1 and leave the third out.
        let z = |d: f32| 1.32 * d + 0.0074;
        let mut c = Calibration::default();
        for (x, d) in [(256.0, 0.533), (190.0, 0.501), (334.0, 0.4805), (378.0, 0.5345)] {
            c.add(x, 100.0, d, z(d));
        }
        for i in 0..40 {
            let (d1, d2) = (0.501 - 0.00003 * i as f32, 0.4805 + 0.00003 * i as f32);
            c.add(190.0, 110.0 + i as f32, d1, z(d1));
            c.add(334.0, 110.0 + i as f32, d2, z(d2));
        }
        let (l, kept) = c.line.unwrap();
        assert!((l.slope - 1.32).abs() < 1e-3, "{l:?}");
        assert_eq!(kept, 84);
    }

    #[test]
    fn light_views_hold_every_caster_point() {
        let points = [[0.1, -0.2, -0.65], [-0.2, 0.1, -0.7], [0.0, 0.0, -0.75], [0.15, 0.2, -0.62]];
        for light in [Light::Point([0.9993, 2.1721, 0.956]), Light::Direction([4.4, 21.1, 3.66])] {
            let view = light_view(light, &points).unwrap();
            for p in points {
                let c = view.clip(p);
                let (x, y, z) = (c[0] / c[3], c[1] / c[3], c[2]);
                assert!(x.abs() <= 1.0 && y.abs() <= 1.0 && (0.0..=1.0).contains(&z), "{light:?} {p:?} -> {x} {y} {z}");
            }
        }
        // Nearer the light is smaller in depth.
        let view = light_view(Light::Point([0.0, 2.0, 0.0]), &[[0.0, 0.5, -0.7], [0.0, 0.0, -0.7]]).unwrap();
        let depth = |p| view.clip(p)[2];
        assert!(depth([0.0, 0.5, -0.7]) < depth([0.0, 0.0, -0.7]));
        assert!(light_view(Light::Point([0.0, 0.0, 0.0]), &[]).is_none());
    }

    /// `vertex_facing_into` for faces wound outward, their corners grouped by position.
    fn vertex_facing(model: &[[f32; 3]], ma: &[f32; 9], ta: [f32; 3], mb: &[f32; 9], tb: [f32; 3], light: Option<Light>) -> Vec<f32> {
        let mut groups = MeshGroups::default();
        // Every corner its own number: the positions alone group them.
        groups.number(&(0..model.len() as u32).collect::<Vec<_>>());
        groups.place(&model.iter().map(|p| p.map(f32::to_bits)).collect::<Vec<_>>(), &mut Places::default());
        let mut places = vec![[0.0; 3]; groups.count];
        groups.groups.iter().zip(model).for_each(|(&g, &p)| places[g as usize] = p);
        let mut out = Vec::new();
        vertex_facing_into(&places, groups.groups.as_chunks::<3>().0.iter().copied(), ma, ta, mb, tb, light, false, &mut out);
        out
    }

    #[test]
    fn corners_at_one_position_share_their_normal() {
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let h = 0.5f32.sqrt();
        let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        // Two faces folded along x = 0 (one facing +z, one −x), meeting at two corners: those
        // add up both normals, as by position. The light comes from +x +z.
        let model = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
        let light = Some(Light::Direction([1.0, 0.0, 1.0]));
        let f = vertex_facing(&model, &id, [0.0; 3], &id, [0.0; 3], light);
        assert!(near(&f, &[0.0, h, 0.0, 0.0, 0.0, -h]), "{f:?}");
        let bits: Vec<[u32; 3]> = model.iter().map(|p| p.map(f32::to_bits)).collect();
        let mut groups = MeshGroups::default();
        // By number (the shared corners numbered alike), by number with two numbers at one
        // position, and with one number's corners apart (grouped by position alone): the same.
        for numbers in [[0, 1, 2, 0, 2, 3], [0, 1, 2, 4, 2, 3], [0, 1, 2, 0, 2, 0]] {
            groups.number(&numbers);
            groups.place(&bits, &mut Places::default());
            let shared = groups.groups[0] == groups.groups[3] && groups.groups[2] == groups.groups[4];
            let apart = [0, 1, 2, 5].map(|c| groups.groups[c]);
            assert!(shared && apart.iter().enumerate().all(|(i, a)| apart[i + 1..].iter().all(|b| a != b)), "{numbers:?}: {:?}", groups.groups);
        }
        // The second face's corners 1 and 2 swapped (wound the other way): it faces +x, and its
        // corners keep their groups.
        let swapped = [model[0], model[1], model[2], model[3], model[5], model[4]];
        let out = vertex_facing(&swapped, &id, [0.0; 3], &id, [0.0; 3], light);
        assert!(near(&out, &[1.0, h, 1.0, 1.0, h, 1.0]), "{out:?}");
    }

    #[test]
    fn vertices_face_the_light_in_their_own_model_space() {
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        // One triangle facing +z (counter-clockwise seen from +z).
        let tri = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let f = vertex_facing(&tri, &id, [0.0; 3], &id, [0.0; 3], Some(Light::Direction([0.0, 0.0, 3.0])));
        assert!(f.iter().all(|&x| (x - 1.0).abs() < 1e-6), "{f:?}");
        let f = vertex_facing(&tri, &id, [0.0; 3], &id, [0.0; 3], Some(Light::Point([0.0, 0.0, -5.0])));
        assert!(f.iter().all(|&x| x < -0.9), "{f:?}");
        // Camera space stretched along x (as the walk's is squashed): the angle is the model's.
        let wide = [2.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let f = vertex_facing(&tri, &wide, [0.0; 3], &id, [0.0; 3], Some(Light::Direction([1.0, 0.0, 1.0])));
        assert!((f[0] - 1.0 / 1.25f32.sqrt()).abs() < 1e-5, "{f:?}");
        // Mirrored (determinant below 0): wound outward in camera space it still faces camera +z.
        let mirror = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -1.0];
        let f = vertex_facing(&tri, &mirror, [0.0; 3], &id, [0.0; 3], Some(Light::Direction([0.0, 0.0, 1.0])));
        assert!(f.iter().all(|&x| (x - 1.0).abs() < 1e-6), "{f:?}");
        // No light yet: lit.
        assert_eq!(vertex_facing(&tri, &id, [0.0; 3], &id, [0.0; 3], None), vec![1.0; 3]);
    }

    #[test]
    fn screen_points_go_back_to_camera_space() {
        // The battle's mapping: screen x 262.24 from camera x -0.11165 at camera z -0.6186.
        let p = screen_to_camera(262.24, 334.39, 0.6186 * SCREEN_DEPTH, 640.0, 480.0, Some(-1.0));
        assert!((p[0] + 0.11165 / SCREEN_DEPTH).abs() < 1e-3 && (p[2] + 0.6186).abs() < 1e-6, "{p:?}");
        let o = screen_to_camera(320.0, 240.0, 0.5 * SCREEN_DEPTH, 640.0, 480.0, None);
        assert!(o[0] == 0.0 && o[1] == 0.0 && (o[2] + 0.5).abs() < 1e-6, "{o:?}");
        let o = screen_to_camera(640.0, 0.0, 0.5 * SCREEN_DEPTH, 640.0, 480.0, None);
        assert!((o[0] - 1.0 / SCREEN_DEPTH).abs() < 1e-6 && (o[1] - 1.0 / SCREEN_DEPTH).abs() < 1e-6, "{o:?}");
        // And from there to the picture again.
        for perspective in [Some(-1.0), None] {
            let back = camera_to_screen(screen_to_camera(262.24, 334.39, 0.6, 640.0, 480.0, perspective), 640.0, 480.0, perspective);
            assert!((back[0] - 262.24).abs() < 0.01 && (back[1] - 334.39).abs() < 0.01 && (back[2] - 0.6).abs() < 1e-5, "{back:?}");
        }
    }
}
