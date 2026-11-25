//! shadow_map.rs: shadow maps for the Direct3D path (in progress; TODO.md, "Shadow maps";
//! `RUNTIME.md`, "Shadow maps: the study"). So far: the scenery's depth line.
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
//! shadow_penumbra.rs, when a caster is registered) keeps the feet until the caster's first draw;
//! `before_draw` (ddraw.rs, at each Direct3D draw) then reads the Z-buffer in guest memory under
//! them, where the game has written only the scenery's depths this frame. Each distinct pair is a
//! sample (`Calibration`); the line is fitted to them, leaving out feet hidden behind scenery or
//! over a step in the depth picture. A new location (`new_location`, from depth_calibration.rs)
//! starts again. The walk's orthographic camera flattens the world: the ground faces the camera
//! (all feet at about one depth, height toward the camera), so there only the offset is
//! measured (`note_feet`).

use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;

/// The samples kept per location (the oldest go first).
const MAX_SAMPLES: usize = 2048;
/// A sample counts for the line when it lies within this of it (Z units: feet hidden behind
/// scenery lie far off, 0.02–0.3).
const KEEP: f32 = 0.01;
/// The fewest samples for a fit, and the depth spread a slope needs; with less, the slope stays 1
/// and only the offset is measured.
const MIN_SAMPLES: usize = 4;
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
    /// behind objects.)
    pub fn add(&mut self, x: f32, y: f32, depth: f32, z: f32) {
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
        self.line = fit(self.samples.make_contiguous());
    }

    /// The line to use: the fit, or the game's until there is one.
    pub fn current(&self) -> Line {
        self.line.map_or(Line::GAME, |(l, _)| l)
    }
}

/// The line through the samples, leaving out those far off it: start from slope 1 and the most
/// common offset (the middle of the 2 × `KEEP` window holding the most samples: feet on visible
/// ground agree, feet behind scenery scatter), keep the samples within `KEEP`, fit again (least
/// squares) and repeat. With too little depth spread among those kept, only the offset (slope 1:
/// the walk's orthographic camera puts all feet at about one depth).
fn fit(samples: &[(f32, f32)]) -> Option<(Line, usize)> {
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
    let mut line = Line { slope: 1.0, offset: window.iter().sum::<f32>() / window.len() as f32 };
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
    Some((line, kept))
}

struct State {
    calibration: Calibration,
    /// Feet waiting for their caster's first draw: (object, screen x, y, camera depth).
    pending: Vec<(u32, f32, f32, f32)>,
    /// Draws since the last log line (`--log-shadow`).
    logged: u32,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut s = STATE.lock().unwrap();
    f(s.get_or_insert_with(|| State { calibration: Calibration::default(), pending: Vec::new(), logged: 0 }))
}

/// A location is loading (`measure_zbuffer_depths`): its depth picture is a new one.
pub fn new_location() {
    with(|s| {
        s.calibration = Calibration::default();
        s.pending.clear();
    });
}

/// A caster was registered (shadow_penumbra.rs): its feet on screen and their camera depth.
/// With the walk's orthographic camera all feet lie at about one depth (0.499–0.501 in the
/// repro): the ground the characters stand on faces the camera, and so does the walk's scenery
/// ground under them (scenery Z 0.0021 deeper on most draws), so only the offset is measured.
pub fn note_feet(object: u32, x: f32, y: f32, depth: f32) {
    with(|s| {
        s.pending.retain(|p| p.0 != object);
        if s.pending.len() < 64 {
            s.pending.push((object, x, y, depth));
        }
    });
}

/// A Direct3D draw (ddraw.rs) into a target whose Z-buffer is `zbuffer`: if the object drawn is
/// a caster whose feet wait, the scenery's depth under them becomes a sample.
pub fn before_draw(zbuffer: &crate::direct3d::Mem) {
    let object = crate::cpu::rd32(0x59_2868);
    with(|s| {
        let Some(i) = s.pending.iter().position(|p| p.0 == object) else {
            return;
        };
        let (_, x, y, depth) = s.pending.swap_remove(i);
        let (w, h) = (crate::widescreen::width() as f32, crate::display::HEIGHT as f32);
        if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
            return;
        }
        let (px, py) = (x.round().min(w - 1.0) as u32, y.round().min(h - 1.0) as u32);
        let z = crate::cpu::rd16(zbuffer.pixels + py * zbuffer.pitch + 2 * px) as f32 / 65535.0;
        s.calibration.add(x, y, depth, z);
        if crate::state().log_shadow {
            s.logged += 1;
            if s.logged % 100 == 1 {
                let l = s.calibration.current();
                let kept = s.calibration.line.map_or(0, |(_, k)| k);
                eprintln!("gorky17: shadow: scenery line {:.4} {:.4} samples {} kept {kept}", l.slope, l.offset, s.calibration.samples.len());
            }
        }
    });
}

/// The scenery's line for this location (the shadow pass).
pub fn scenery_line() -> Line {
    with(|s| s.calibration.current())
}

// ---- Step 2: the casters drawn from the light into a depth map ----------------------------
//
// At each Direct3D draw of a caster's mesh (`collect`: the object registered as a caster this
// frame, more than 8 vertices, depth writing on), its triangles go into camera space with the
// study's exact mapping (camera z = −screen z; x, y with or without the perspective divide). At
// Flip (`end_frame`) the light's view is fitted around them (`LightView`: a perspective view
// from the battle's light point, or an orthographic one along the walk's sun direction) and the
// GPU draws them into a `MAP_SIZE`² depth texture (`Gpu`). `--dump-shadow-map DIR` saves every
// 100th map as a picture (nearer the light darker, nothing white).

/// The shadow map's side in texels. 1024 (2048 before, 2026-11-25: the map and its closing cost
/// 1.1 → 0.7 ms of GPU in the Trabant battle; the user saw no real loss).
pub const MAP_SIZE: usize = 1024;

/// The light this frame, from the casters (shadow_penumbra.rs): the battle's is a point (the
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
/// spare across, 10% in depth). Across, also `spare` camera units each side (`soft_edge_spare`).
/// None if there is nothing to see or the light is among them.
pub fn light_view(light: Light, points: &[[f32; 3]], spare: f32) -> Option<LightView> {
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
            let fit_near = near;
            let (near, far) = (0.9 * near, 1.1 * far);
            // x_clip = sx · (tan_x − cx) · w with w = depth along `forward`: the row sx · (right −
            // cx · forward), 2.5% to spare each side.
            let fit = |(lo, hi): (f32, f32)| {
                // `spare` at the nearest point's distance: the most it is across in this view.
                let half = ((hi - lo) / 2.0).max(1e-4) * 1.05 + spare / fit_near;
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
            let (hx, hy) = (((x1 - x0) / 2.0).max(1e-4) * 1.05 + spare, ((y1 - y0) / 2.0).max(1e-4) * 1.05 + spare);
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

/// How far the soft edge can reach beyond the casters, in camera units: its widest radius
/// (`MAX_RADIUS` game pixels, counted on a 640-pixel-wide frame, the narrowest) at the farthest
/// caster's depth with the perspective camera. The map is fitted that much wider, or the shadow
/// pass (which takes every pixel outside the map as lit) cut the soft edge with a straight line
/// where the map's edge crossed it: at a shadow's tip, beside the outermost caster, moving with
/// the casters as the map was fitted around them anew each frame (the user, 2026-11-20).
fn soft_edge_spare(points: &[[f32; 3]]) -> f32 {
    let across = 2.0 * crate::shadow_penumbra::MAX_RADIUS / 640.0;
    if crate::cpu::rd8(0x5a_5b80) == 0 {
        return across;
    }
    let k = f32::from_bits(crate::cpu::rd32(0x50_8558)).abs().max(1e-3);
    let farthest = points.iter().map(|p| -p[2]).fold(0.0f32, f32::max);
    across * farthest / k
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
/// (`RUNTIME.md`, "Shadow maps: the study").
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
    casters: HashSet<u32>,
    /// Their triangles in camera space, three points each.
    triangles: Vec<[f32; 3]>,
    /// Each point's object (whose shadow it casts).
    owners: Vec<u32>,
    /// At each of their points, n · L of the smooth vertex normal (`mesh_faces`, from the last
    /// frame's light; 1 without one).
    facing: Vec<f32>,
    /// The light: the battle's point, or the walk's offsets from the casters' feet.
    point: Option<[f32; 3]>,
    offsets: Vec<[f32; 3]>,
    /// `--log-shadow`: per object, the point nearest the camera by both routes (from the model,
    /// `mesh_faces`; back from the screen, `collect`), to compare.
    nearest: std::collections::HashMap<u32, ([f32; 3], [f32; 3])>,
}

thread_local! {
    static FRAME: std::cell::RefCell<Frame> = std::cell::RefCell::new(Frame::default());
    static GPU: std::cell::RefCell<Option<Gpu>> = const { std::cell::RefCell::new(None) };
    /// The last frame's light (camera space): `mesh_faces` lights the vertices with it, as the
    /// light of a frame is only known once its casters have drawn (it barely moves).
    static LAST_LIGHT: std::cell::Cell<Option<Light>> = const { std::cell::Cell::new(None) };
}

/// A caster's light this frame (shadow_penumbra.rs, in camera space) and its feet.
pub fn note_light(light: [f32; 3], feet: [f32; 3], object: u32) {
    let perspective = crate::cpu::rd8(0x5a_5b80) != 0;
    FRAME.with_borrow_mut(|f| {
        f.casters.insert(object);
        if perspective {
            f.point = Some(light);
        } else if f.offsets.len() < 64 {
            f.offsets.push(sub(light, feet));
        }
    });
}

/// A Direct3D draw (ddraw.rs) of a caster's mesh: with `--log-shadow`, which way its triangles
/// face on screen (how the culling was found). The map's triangles come from `mesh_faces`.
pub fn collect(kind: u32, vertices: &[crate::direct3d::Vertex], indices: Option<&[u16]>, states: &std::collections::BTreeMap<u32, u32>) {
    use crate::cpu::rd32;
    if !crate::state().log_shadow || vertices.len() <= 8 || states.get(&14) != Some(&1) {
        return;
    }
    let object = rd32(0x59_2868);
    FRAME.with_borrow_mut(|f| {
        if !f.casters.contains(&object) {
            return;
        }
        let Some((primitive, list)) = crate::direct3d::primitive(kind, vertices.len(), indices) else {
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
            let (w, h) = (rd32(0x51_cbc0) as f32, rd32(0x51_cbc4) as f32);
            let perspective = (crate::cpu::rd8(0x5a_5b80) != 0).then(|| f32::from_bits(rd32(0x50_8558)));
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
            eprintln!("gorky17: shadow: facing obj {object:#x} triangles {} clockwise {cw} counter {ccw} cullmode {:?}", order.len() / 3, states.get(&22));
        }
    });
}

/// The game culls back faces itself, on the CPU, before Direct3D: of 1 093 354 caster triangles
/// in the battle repro, 1 093 353 face the camera, with Direct3D's culling off. So the faces
/// turned away from the camera never reach `collect`, and the light, which sees the casters from
/// another side, looks through them. The test is in the mesh drawing that `f_004c65c0` calls,
/// `f_00446f20` and `f_00447460` (cdecl: the face list, the face count, a vertex callback): each
/// face (0x20 bytes: normal at +0, +4, +8, d at +0xC, vertex pointers at +0x10, +0x14, +0x18; a
/// vertex's position behind the pointer at +0) is drawn only if eye · normal (+ d with the
/// perspective camera, flag 0x642674; without it the eye is a direction) is at most 0, the eye in
/// the mesh's model space behind the pointer at 0x642618.
///
/// `mesh_faces` (`replace` hook on both, the original always runs): for a caster's mesh this
/// frame, all its faces, those the game will drop as well as those it draws, go into the shadow
/// map's triangles, through the same transform to camera space as the shadow code's (camera = A · (B · p + b) + a: A, a at
/// 0x648b50, 0x648b40; B, b at 0x648c30, 0x648c20). The game's drawing is unchanged (both
/// renderers).
pub fn mesh_faces(c: &crate::cpu::Cpu) -> bool {
    timed("mesh faces (CPU)", || mesh_faces_timed(c))
}

fn mesh_faces_timed(c: &crate::cpu::Cpu) -> bool {
    use crate::cpu::{rd8, rd32};
    let f = |a: u32| f32::from_bits(rd32(a));
    let object = rd32(0x59_2868);
    // The Software Renderer has no use for a shadow map: its drawing stays exactly the game's.
    if !crate::state().direct3d {
        return false;
    }
    let caster = FRAME.with_borrow(|fr| fr.casters.contains(&object));
    if crate::state().log_shadow {
        // Which objects draw meshes, and whether they are this frame's casters (the user's
        // speckles: parts perhaps missing from the map).
        let n = rd32(c.esp + 8);
        eprintln!("gorky17: shadow: mesh obj {object:#x} faces {n} caster {caster} screen {}", rd32(0x53_d0c8));
    }
    if !caster {
        return false;
    }
    let (faces, count) = (rd32(c.esp + 4), rd32(c.esp + 8) as i32);
    let eye_at = rd32(0x64_2618);
    if count < 1 || count > 100_000 || !(0x1_0000..0x7ff0_0000).contains(&faces) || !(0x1_0000..0x7ff0_0000).contains(&eye_at) {
        return false;
    }
    let eye = [f(eye_at), f(eye_at + 4), f(eye_at + 8)];
    let with_d = rd8(0x64_2674) != 0;
    let m = |a: u32| -> [f32; 9] { std::array::from_fn(|i| f(a + 4 * i as u32)) };
    let v3 = |a: u32| -> [f32; 3] { std::array::from_fn(|i| f(a + 4 * i as u32)) };
    let (ma, ta, mb, tb) = (m(0x64_8b50), v3(0x64_8b40), m(0x64_8c30), v3(0x64_8c20));
    let apply = |m: &[f32; 9], t: [f32; 3], p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|r| m[3 * r] * p[0] + m[3 * r + 1] * p[1] + m[3 * r + 2] * p[2] + t[r]) };
    let to_camera = |p: [f32; 3]| apply(&ma, ta, apply(&mb, tb, p));
    // This call's points, in vectors kept between calls (cleared here; an early return below
    // just drops them).
    let (mut culled, mut model) = SCRATCH.with_borrow_mut(std::mem::take);
    culled.clear();
    model.clear();
    let mut culled_count = 0;
    let mut flipped = 0;
    for i in 0..count as u32 {
        let face = faces + 0x20 * i;
        let n = v3(face);
        let value = dot(eye, n) + if with_d { f(face + 0xc) } else { 0.0 };
        // Every face, drawn or culled, from the model through one transform: taken from the
        // draws (back from the screen) and from here, the two kinds met with thin gaps.
        if value > 0.0 {
            culled_count += 1;
        }
        let mut t = [[0.0; 3]; 3];
        let mut pm = [[0.0; 3]; 3];
        for k in 0..3 {
            let vertex = rd32(face + 0x10 + 4 * k);
            let position = rd32(vertex);
            if !(0x1_0000..0x7ff0_0000).contains(&vertex) || !(0x1_0000..0x7ff0_0000).contains(&position) {
                return false;
            }
            pm[k as usize] = v3(position);
            t[k as usize] = to_camera(pm[k as usize]);
        }
        // Wound outward (counter-clockwise seen from outside), by the game's own test: a face it
        // draws faces the camera (`away_from_light` keeps the faces turned from the light).
        let w = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let toward_camera = if with_d { [-t[0][0], -t[0][1], -t[0][2]] } else { [0.0, 0.0, 1.0] };
        if (dot(w, toward_camera) > 0.0) != (value <= 0.0) {
            t.swap(1, 2);
            pm.swap(1, 2);
            flipped += 1;
        }
        culled.extend(t);
        model.extend(pm);
    }
    if crate::state().log_shadow {
        static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 200 == 0 {
            let e = to_camera(eye);
            eprintln!("gorky17: shadow: faces obj {object:#x} {count} culled {culled_count} flipped {flipped} eye in camera space {:.5} {:.5} {:.5} perspective {with_d}", e[0], e[1], e[2]);
            eprintln!("gorky17: shadow: matrices obj {object:#x} A {:?} B {:?} b {:?}", ma, mb, tb);
        }
    }
    if crate::state().log_shadow {
        FRAME.with_borrow_mut(|fr| {
            let e = fr.nearest.entry(object).or_insert(([0.0, 0.0, -1e9], [0.0, 0.0, -1e9]));
            for p in &culled {
                if p[2] > e.0[2] {
                    e.0 = *p;
                }
            }
        });
    }
    let facing = vertex_facing(&model, &ma, ta, &mb, tb, LAST_LIGHT.get());
    FRAME.with_borrow_mut(|fr| {
        fr.owners.extend(std::iter::repeat_n(object, culled.len()));
        fr.triangles.extend(culled.drain(..));
        fr.facing.extend(facing);
    });
    SCRATCH.set((culled, model));
    false
}

thread_local! {
    /// `mesh_faces_timed`'s camera-space and model-space points.
    static SCRATCH: std::cell::RefCell<(Vec<[f32; 3]>, Vec<[f32; 3]>)> = const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
    /// `vertex_facing`'s sums of face normals by position.
    static NORMAL_SUMS: std::cell::RefCell<crate::smooth_models::QuickMap<[u32; 3], [f32; 3]>> = std::cell::RefCell::new(Default::default());
}

fn mul3(a: &[f32; 9], b: &[f32; 9]) -> [f32; 9] {
    std::array::from_fn(|i| (0..3).map(|k| a[3 * (i / 3) + k] * b[3 * k + i % 3]).sum())
}

fn inverse3(m: &[f32; 9]) -> Option<([f32; 9], f32)> {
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
fn vertex_facing(model: &[[f32; 3]], ma: &[f32; 9], ta: [f32; 3], mb: &[f32; 9], tb: [f32; 3], light: Option<Light>) -> Vec<f32> {
    let m = mul3(ma, mb);
    let (Some(light), Some((inv, det))) = (light, inverse3(&m)) else { return vec![1.0; model.len()] };
    let apply = |m: &[f32; 9], p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|r| m[3 * r] * p[0] + m[3 * r + 1] * p[1] + m[3 * r + 2] * p[2]) };
    // camera = m · p + t, with t = A · b + a.
    let t = { let q = apply(ma, tb); [q[0] + ta[0], q[1] + ta[1], q[2] + ta[2]] };
    let sign = det.signum();
    let key = |p: [f32; 3]| p.map(f32::to_bits);
    let mut sums = NORMAL_SUMS.take();
    sums.clear();
    for tri in model.chunks_exact(3) {
        let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0])).map(|x| x * sign);
        for &p in tri {
            let e = sums.entry(key(p)).or_insert([0.0; 3]);
            *e = [e[0] + n[0], e[1] + n[1], e[2] + n[2]];
        }
    }
    let unit = |v: [f32; 3]| { let l = dot(v, v).sqrt(); if l > 0.0 { v.map(|x| x / l) } else { v } };
    let toward = match light {
        Light::Point(l) => Err(apply(&inv, sub(l, t))),
        Light::Direction(d) => Ok(unit(apply(&inv, d))),
    };
    let facing = model
        .iter()
        .map(|&p| {
            let n = unit(sums[&key(p)]);
            let l = match toward {
                Ok(d) => d,
                Err(at) => unit(sub(at, p)),
            };
            dot(n, l)
        })
        .collect();
    NORMAL_SUMS.set(sums);
    facing
}

/// How dark a fully shadowed pixel gets (the twin times 1 − this), and how far nearer the light
/// than a receiver the map must be to shade it (camera units: against each surface shading
/// itself). First guesses, to be tuned against the game's own shadows.
/// One for the walk and battles: the user found the walk's 0.35 too faint, then its 0.55 too dark
/// and the battle's 0.35 a bit light, and chose the middle (2026-11-19).
const STRENGTH: f32 = 0.45;
const BIAS: f32 = 0.003;
/// The shadow maps' soft edge at a shadow's tip, times `--shadow-penumbra` (0.075): 0.15 of the
/// shadow's length (0.2 until the user found it a bit strong, 2026-11-20; the game's shadows'
/// soft edge keeps 0.075 and its square growth).
const TIP_SPREAD: f32 = 2.0;

/// The shader's `ShadowParams` (direct3d.rs), 144 bytes.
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
    factor: f32,
    max_radius: f32,
    map_size: f32,
    debug: u32,
    inv_range: f32,
    lit_scale: f32,
    body: f32,
    light_at: [f32; 4],
}

/// Replace hook on `shadow_fill_casters` (`f_0041a8c0`, thiscall, `ret 8`): after each object's
/// draw the game projects every caster's triangles from the light onto the ground into its
/// shadow buffer, which only `shadow_texture_upload` reads. With shadow maps that upload is
/// replaced (`shadow_pass_instead`), so the fill is skipped: about 7% of the game thread in a
/// location (profile, 2026-11-20). Its two settings are still made as the original makes them,
/// `view_setup_c` (`f_0040d610`) first and `f_00438d50(1.0)` last. `--game-shadow-fill` keeps
/// the fill.
pub fn skip_game_fill(c: &mut crate::cpu::Cpu) -> bool {
    let s = crate::state();
    if !(s.shadow_maps && s.direct3d) || s.game_shadow_fill {
        return false;
    }
    let saved = (c.ecx, c.edx);
    crate::call_guest(c, 0x0040_d610, &[]);
    crate::call_guest(c, 0x0043_8d50, &[1.0f32.to_bits()]);
    (c.ecx, c.edx) = saved;
    c.esp += 12; // the return address and two arguments
    true
}

/// `--shadow-maps`: replaces `shadow_texture_upload` (`f_0040d150`, called once a frame after
/// the 3D scene, where the game draws its shadow squares; cdecl): the casters drawn into the map,
/// then the shadow pass over the frame instead of the game's squares (direct3d.rs,
/// `shadow_pass`). Returns true: the game's own shadows are not drawn.
pub fn shadow_pass_instead(c: &mut crate::cpu::Cpu) -> bool {
    use crate::cpu::{rd8, rd16, rd32};
    PROFILE.with_borrow_mut(|p| p.frames += 1);
    let view = FRAME.with_borrow(|frame| {
        let light = frame_light(frame)?;
        LAST_LIGHT.set(Some(light));
        let view = timed("map triangles (CPU)", || light_view(light, &frame.triangles, soft_edge_spare(&frame.triangles)))?;
        GPU.with_borrow_mut(|gpu| {
            let g = gpu_or_new(gpu)?;
            let commands = timed("map and closing (GPU, waited)", || g.draw(&frame.triangles, &frame.owners, light, &view));
            g.maps += 1;
            dump(g, frame, light);
            Some((view, light, commands))
        })
    });
    let s = crate::state();
    if let (Some((view, light, map_commands)), Some((target, Some(z)))) = (view, s.ddraw.target_and_depth()) {
        let cols = crate::widescreen::width() as usize;
        let Some(m) = s.ddraw.metal.as_mut() else {
            c.esp += 4;
            return true;
        };
        let scenery = timed("Z-buffer values (CPU)", || m.scenery_values(z));
        let line = scenery_line();
        let feet = crate::shadow_penumbra::feet();
        if s.log_shadow {
            FRAME.with_borrow(|fr| {
                for (o, (m, sc)) in &fr.nearest {
                    if m[2] > -1e8 && sc[2] > -1e8 {
                        eprintln!("gorky17: shadow: nearest obj {o:#x} model {:.5} {:.5} {:.5} screen {:.5} {:.5} {:.5}", m[0], m[1], m[2], sc[0], sc[1], sc[2]);
                    }
                }
            });
        }
        if s.log_shadow {
            // How finely the scenery's depth varies: a column (x 200, y 250..300) of 16-bit values.
            static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 600 == 0 {
                let column: Vec<String> = (250..300).map(|y| format!("{}", rd16(z.pixels + y * z.pitch + 400))).collect();
                eprintln!("gorky17: shadow: scenery column x 200 y 250..300: {}", column.join(" "));
            }
        }
        let params = ShadowParams {
            light: view.rows,
            frame_w: rd32(0x51_cbc0) as f32,
            frame_h: rd32(0x51_cbc4) as f32,
            k: f32::from_bits(rd32(0x50_8558)),
            perspective: (rd8(0x5a_5b80) != 0) as u32,
            slope: line.slope,
            offset: line.offset,
            strength: s.shadow_strength * STRENGTH,
            bias: BIAS / view.depth_range,
            feet: feet.len() as u32,
            factor: s.shadow_penumbra * TIP_SPREAD,
            max_radius: crate::shadow_penumbra::MAX_RADIUS,
            map_size: MAP_SIZE as f32,
            debug: s.shadow_debug,
            inv_range: 1.0 / view.depth_range,
            lit_scale: LIT_SCALE as f32,
            body: s.shadow_body,
            light_at: match light {
                Light::Point(p) => [p[0], p[1], p[2], 1.0],
                Light::Direction(d) => [d[0], d[1], d[2], 0.0],
            },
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
                let smooth = timed("Z-buffer smoothed (GPU, waited)", || g.smooth(&scenery, cols, crate::display::HEIGHT));
                let smooth = smooth.map(|(buffer, commands)| {
                    if let Some(commands) = &commands {
                        m.note_committed("smooth", commands);
                    }
                    buffer
                });
                if let (Some(facing), Some(smooth)) = (g.facing.as_ref(), smooth) {
                    let _t = Timer::new("shadow pass encoded (CPU)");
                    m.shadow_pass(target, &g.closed, &g.owner, facing, &scenery, &smooth, &g.min_map, bytes, &feet);
                }
            }
        });
    }
    c.esp += 4; // cdecl: pop the return address
    true
}

/// This frame's light: the battle's point, or the mean of the walk's offsets (a direction).
/// The casters' faces turned away from the light (wound outward by `mesh_faces`): the map holds
/// the far side of each body ("second-depth" shadow mapping), so a body's own side turned from
/// the light is not shaded by its other side (the game's lighting lights those, the user's hole
/// in a head's shadow on a shoulder, 2026-11-19), while what lies between it and the light (a
/// head above a shoulder, another character) still shades it. `--shadow-all-faces`: every face.
/// Each point with its caster's number in `w` (its place in this frame's feet, from 1; 0 for a
/// caster without feet): the map keeps whose shadow each texel is (`Gpu::owner`).
/// Written into `out` (at least as long as `triangles`), the number of points written.
fn away_from_light_into(triangles: &[[f32; 3]], owners: &[u32], light: Light, out: &mut [[f32; 4]]) -> usize {
    let objects = crate::shadow_penumbra::feet_objects();
    let number = |o: u32| objects.iter().position(|&f| f == o).map_or(0.0, |i| (i + 1) as f32);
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

fn gpu_or_new(gpu: &mut Option<Gpu>) -> Option<&mut Gpu> {
    if gpu.is_none() {
        match Gpu::new() {
            Ok(g) => *gpu = Some(g),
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
pub fn end_frame() {
    let frame = FRAME.with_borrow_mut(std::mem::take);
    if !crate::state().direct3d || crate::state().shadow_maps {
        return;
    }
    let Some(light) = frame_light(&frame) else { return };
    LAST_LIGHT.set(Some(light));
    let Some(view) = light_view(light, &frame.triangles, soft_edge_spare(&frame.triangles)) else { return };
    GPU.with_borrow_mut(|gpu| {
        if let Some(g) = gpu_or_new(gpu) {
            g.draw(&frame.triangles, &frame.owners, light, &view);
            g.maps += 1;
            dump(g, &frame, light);
        }
    });
}

type Texture = objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLTexture>>;
type Buffer = objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLBuffer>>;

const SHADER: &str = r#"
#include <metal_stdlib>
using namespace metal;
struct Lit { float4 position [[position]]; ushort owner [[flat]]; };
vertex Lit shadow_vertex(uint id [[vertex_id]], const device float4 *p [[buffer(0)]], constant float4x4 &light [[buffer(1)]]) {
    Lit o;
    float4 c = light * float4(p[id].xyz, 1.0);
    o.position = float4(c.xy, c.z * c.w, c.w);  // z linear after the divide
    o.owner = ushort(p[id].w);
    return o;
}
// Whose shadow: the caster's number of the face nearest the light (`Gpu::owner`).
fragment ushort shadow_fragment(Lit in [[stage_in]]) { return in.owner; }

// The closed map's minimum depths as a pyramid (`Gpu::close`), for the shadow pass's early out:
// level 0 holds the minimum of each 2 x 2 texels, each level above that of 2 x 2 of the one
// below.
kernel void min_first(depth2d<float> from [[texture(0)]], texture2d<float, access::write> to [[texture(1)]],
                      uint2 at [[thread_position_in_grid]]) {
    if (at.x >= to.get_width() || at.y >= to.get_height()) return;
    uint2 b = at * 2;
    float m = min(min(from.read(b), from.read(b + uint2(1, 0))), min(from.read(b + uint2(0, 1)), from.read(b + uint2(1, 1))));
    to.write(float4(m), at);
}
kernel void min_next(texture2d<float, access::read> from [[texture(0)]], texture2d<float, access::write> to [[texture(1)]],
                     uint2 at [[thread_position_in_grid]]) {
    if (at.x >= to.get_width() || at.y >= to.get_height()) return;
    uint2 b = at * 2;
    float m = min(min(from.read(b).r, from.read(b + uint2(1, 0)).r), min(from.read(b + uint2(0, 1)).r, from.read(b + uint2(1, 1)).r));
    to.write(float4(m), at);
}

// The scenery's depths without their terraces (`Gpu::smooth`): the locations' depth pictures
// have only about 8 bits of precision (in the user's quick-save battle a column reads 40465 x3,
// 40245 x3, 40025 x4, ...: steps of 220 of 65535, each 3-4 game pixels tall), so the ground
// rebuilt from them is a staircase and a shadow's edge jumps from step to step. Each depth becomes
// the mean of those within REACH pixels across (`s.z` 1), then down (0), that lie within two steps
// of it (so walls and kerbs keep their edges). 1.0 (nothing) stays. (On the CPU it cost 2.9 ms a
// frame on one core, 0.9 on all: `--profile-shadows`, 2026-11-20.)
kernel void smooth_depths(const device float *from [[buffer(0)]], device float *to [[buffer(1)]],
                          constant uint3 &s [[buffer(2)]], uint2 at [[thread_position_in_grid]]) {
    const int REACH = 4;
    const float NEAR = 2.0 * 220.0 / 65535.0;
    if (at.x >= s.x || at.y >= s.y) return;
    uint i = at.y * s.x + at.x;
    float v = from[i];
    if (v >= 1.0) { to[i] = v; return; }
    float sum = 0.0, n = 0.0;
    for (int k = -REACH; k <= REACH; k++) {
        int x = int(at.x) + (s.z != 0 ? k : 0), y = int(at.y) + (s.z != 0 ? 0 : k);
        if (x < 0 || y < 0 || x >= int(s.x) || y >= int(s.y)) continue;
        float u = from[uint(y) * s.x + uint(x)];
        if (abs(u - v) <= NEAR) { sum += u; n += 1.0; }
    }
    to[i] = precise::divide(sum, n);
}

// The map closed (`Gpu::close`): the nearest depth around each texel, then the farthest around
// that, CLOSE texels each way: cracks up to 2 x CLOSE texels wide filled, outlines kept. Each
// over a square as one pass along the rows, then one down the columns (`step`): the same result
// with 2 x 5 reads instead of 25.
constant int CLOSE = 2;
struct Whole { float4 position [[position]]; };
vertex Whole close_vertex(uint id [[vertex_id]]) {
    Whole o;
    o.position = float4(float(id == 1) * 4.0 - 1.0, float(id == 2) * 4.0 - 1.0, 0.0, 1.0);
    return o;
}
struct Closed { float depth [[depth(any)]]; };
fragment Closed close_nearest(Whole in [[stage_in]], depth2d<float> from [[texture(0)]], constant int2 &step [[buffer(0)]]) {
    int2 c = int2(in.position.xy), last = int2(from.get_width() - 1, from.get_height() - 1);
    float m = 1.0;
    for (int k = -CLOSE; k <= CLOSE; k++)
        m = min(m, from.read(uint2(clamp(c + k * step, int2(0), last))));
    Closed o;
    o.depth = m;
    return o;
}
fragment Closed close_farthest(Whole in [[stage_in]], depth2d<float> from [[texture(0)]], constant int2 &step [[buffer(0)]]) {
    int2 c = int2(in.position.xy), last = int2(from.get_width() - 1, from.get_height() - 1);
    float m = 0.0;
    for (int k = -CLOSE; k <= CLOSE; k++)
        m = max(m, from.read(uint2(clamp(c + k * step, int2(0), last))));
    Closed o;
    o.depth = m;
    return o;
}

// The characters' lighting seen from the camera (`draw_facing`): n · L of the smooth vertex
// normals, interpolated across each face, and the camera depth, at LIT_SCALE x game pixels.
struct FacingParams { float w; float h; float k; uint perspective; };
struct Facing { float4 position [[position]]; float facing; float depth; };
vertex Facing facing_vertex(uint id [[vertex_id]], const device float4 *v [[buffer(0)]], constant FacingParams &s [[buffer(1)]]) {
    float3 p = v[id].xyz;
    // The inverse of the shadow pass's screen_to_camera (a screen coordinate is 0.998 x the camera's).
    float2 n = s.perspective != 0 ? p.xy * (s.k * 0.998) / p.z : p.xy * 0.998;
    Facing o;
    // Game pixel g (Direct3D's centres at g - 0.5) at clip 2 g / size - 1.
    o.position = float4(n.x + 1.0 / s.w, n.y - 1.0 / s.h, clamp(-p.z * 0.998, 0.0, 1.0), 1.0);
    o.facing = v[id].w;
    o.depth = -p.z;
    return o;
}
fragment float2 facing_fragment(Facing in [[stage_in]]) { return float2(in.facing, in.depth); }
"#;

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
    /// The input `smoothed`'s result was made from: the same buffer again needs no new work.
    smoothed_from: Option<Buffer>,
    /// Vertex buffers for the map's triangles and the facing points, given out again once the
    /// GPU has finished the command buffer that used them (`vertex_buffer`).
    vertices: crate::direct3d::Reuse<Buffer>,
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

impl Gpu {
    fn new() -> Result<Gpu, String> {
        use objc2_foundation::NSString;
        use objc2_metal::*;
        let metal = crate::display::metal()?;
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
        let (min_first, min_next) = (kernel("min_first")?, kernel("min_next")?);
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
        eprintln!("gorky17: shadow map: {MAP_SIZE} x {MAP_SIZE}");
        Ok(Gpu { queue, device, pipeline, depth_state, map, between, closed, close_nearest, close_farthest, always, smooth_pipeline, smoothed: None, smoothed_from: None, vertices: crate::direct3d::Reuse::new(), owner, min_map, min_levels, min_first, min_next, maps: 0, facing_pipeline, facing: None, facing_depth: None })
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
    fn draw(&mut self, triangles: &[[f32; 3]], owners: &[u32], light: Light, view: &LightView) -> Option<crate::direct3d::CommandBuffer> {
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
            let commands = self.queue.commandBuffer()?;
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
    /// reads it; the command buffer is returned (none when `from` is the buffer the last result
    /// was made from: the Z-buffer did not change).
    fn smooth(&mut self, from: &Buffer, w: usize, h: usize) -> Option<(Buffer, Option<crate::direct3d::CommandBuffer>)> {
        use objc2_metal::*;
        use std::ptr::NonNull;
        let bytes = w * h * 4;
        if bytes == 0 || from.length() != bytes {
            return None;
        }
        if let (Some(previous), Some([_, result])) = (&self.smoothed_from, &self.smoothed) {
            if objc2::rc::Retained::as_ptr(previous) == objc2::rc::Retained::as_ptr(from) && result.length() == bytes {
                return Some((result.clone(), None));
            }
        }
        if self.smoothed.as_ref().is_none_or(|b| b[0].length() != bytes) {
            let make = || self.device.newBufferWithLength_options(bytes, MTLResourceOptions::MTLResourceStorageModePrivate);
            self.smoothed = Some([make()?, make()?]);
        }
        let [between, result] = self.smoothed.as_ref()?;
        // SAFETY: the kernel reads and writes w × h floats and a uint3.
        unsafe {
            let commands = self.queue.commandBuffer()?;
            for (input, output, across) in [(&**from, &**between, 1u32), (&**between, &**result, 0u32)] {
                let encoder = commands.computeCommandEncoder()?;
                encoder.setComputePipelineState(&self.smooth_pipeline);
                let size = [w as u32, h as u32, across, 0];
                encoder.setBuffer_offset_atIndex(Some(input), 0, 0);
                encoder.setBuffer_offset_atIndex(Some(output), 0, 1);
                encoder.setBytes_length_atIndex(NonNull::from(&size).cast(), 16, 2);
                encoder.dispatchThreads_threadsPerThreadgroup(MTLSize { width: w, height: h, depth: 1 }, MTLSize { width: 16, height: 16, depth: 1 });
                encoder.endEncoding();
            }
            commands.commit();
            if crate::state().profile_shadows {
                commands.waitUntilCompleted();
            }
            let result = result.clone();
            self.smoothed_from = Some(from.clone());
            Some((result, Some(commands)))
        }
    }

    /// The map closed into `closed`: a character's pieces (torso, limbs) part slightly at the
    /// joints as it moves, and the light through such a crack (a texel or two in the map, a long
    /// line on the walk's nearly edge-on ground) showed as lit pixels running over the shadow
    /// (the user, 2026-11-20). The nearest depth over 5 x 5 texels, then the farthest over 5 x 5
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
    fn draw_facing(&mut self, triangles: &[[f32; 3]], facing_values: &[f32], frame: [f32; 4]) -> Option<crate::direct3d::CommandBuffer> {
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
            let Some(commands) = self.queue.commandBuffer() else { return None };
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
        let commands = self.queue.commandBuffer().ok_or_else(|| std::io::Error::other("no command buffer"))?;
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
        crate::display::save_bmp_bgra(path, &bgra, MAP_SIZE, MAP_SIZE)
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
    fn light_views_hold_every_caster_point() {
        let points = [[0.1, -0.2, -0.65], [-0.2, 0.1, -0.7], [0.0, 0.0, -0.75], [0.15, 0.2, -0.62]];
        for light in [Light::Point([0.9993, 2.1721, 0.956]), Light::Direction([4.4, 21.1, 3.66])] {
            let view = light_view(light, &points, 0.0).unwrap();
            for p in points {
                let c = view.clip(p);
                let (x, y, z) = (c[0] / c[3], c[1] / c[3], c[2]);
                assert!(x.abs() <= 1.0 && y.abs() <= 1.0 && (0.0..=1.0).contains(&z), "{light:?} {p:?} -> {x} {y} {z}");
            }
        }
        // Nearer the light is smaller in depth.
        let view = light_view(Light::Point([0.0, 2.0, 0.0]), &[[0.0, 0.5, -0.7], [0.0, 0.0, -0.7]], 0.0).unwrap();
        let depth = |p| view.clip(p)[2];
        assert!(depth([0.0, 0.5, -0.7]) < depth([0.0, 0.0, -0.7]));
        assert!(light_view(Light::Point([0.0, 0.0, 0.0]), &[], 0.0).is_none());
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
    }
}
