//! render/shadows/penumbra.rs: a soft edge (penumbra) on the shadows (Direct3D path), growing with the
//! distance from the caster's feet: sharp where a character stands, softer toward the far end of
//! a long shadow, as real shadows are (long shadows, cast where the light comes in at a narrow
//! angle, look too hard without it); sharper where it begins, a little
//! softer where it ends: the radius grows with the square of the distance, scaled by the shadow's
//! own length (`radius_at`).
//!
//! **The original** (render/shadows/resolution.rs has the rest): each frame `shadow_fill_triangle`
//! (`f_0040d810`) fills the casters' projected mesh triangles into an N × N byte buffer (one byte
//! per point, 0 or 1, the whole screen); `shadow_texture_upload` (`f_0040d150`) turns each used
//! cell's 2 × 2 blocks into texels with a copied routine (copied_code.c, `pixels_16bit`: the
//! block's sum 0..4 picks one of five grey levels
//! 0, 0x40, 0x80, 0xc0, 0xff from tables `shadow_texture_create` filled). So every edge is at
//! most one texel soft.
//!
//! **The change:**
//! - `caster` (wraps `shadow_project_caster`, `f_00419970`): after the original registers a
//!   caster, its feet (the model's origin at the ground height the game projects onto, or the
//!   nearest point of the bounding box's footprint if the origin lies outside it:
//!   `feet_in_model`) go to the screen with the transform the original just left
//!   (`models::CASTER_TRANSFORM`), the perspective and the frame's size, as the original does for
//!   the box's corners (x' = (x + 1) · W / 2,
//!   y' = (1 − y) · H / 2). The shadow's length: the top of the box projected from the light onto
//!   the ground as the original projects its corners (its tip), taken to the screen the same way.
//! - `upload` (hook on `shadow_texture_upload`, the original always runs): the used
//!   cells' 2 × 2 sums become a coverage grid (T × T, T = N / 2) and its summed-area table; each
//!   texel's blur radius comes from its distance to the nearest feet on screen and that shadow's
//!   length (`radius_at`, at most `MAX_RADIUS` screen pixels), and its level the mean coverage of a box that size around it
//!   (blended between the two whole sizes around the radius, so it grows smoothly). Texels outside
//!   the used cells count as no shadow.
//! - `texels` (the bridge's `rt_shadow_texels`, called by copied_code.c's `pixels_16bit` for
//!   every row): a row of the shadow buffer gets the blurred levels instead, as texels of the texture's format (worked out
//!   from the game's own tables, so the levels 0x40, 0x80, 0xc0, 0xff give the game's texels
//!   exactly). Near the feet the radius is under half a texel and the texel is the game's.
//!
//! `--shadow-penumbra F` (the radius at a shadow's tip as a share of its length; 0 = off),
//! `--no-soft-shadows` turns it off. With the shadow maps `caster` notes the casters whatever these say:
//! the maps, the depth of field, the mist and the dust need to know who stands where.

use bridge::models::{CASTER_LIGHT_MATRIX, CASTER_LIGHT_TRANSLATION, CASTER_TRANSFORM, Model, PERSPECTIVE, PERSPECTIVE_SCALE};
use bridge::renderer::{PROJECTION_HEIGHT, PROJECTION_WIDTH};
use bridge::shadows::{
    SHADOW_BUFFER, SHADOW_BUFFER_SIDE, SHADOW_CELLS, SHADOW_LEVELS, ShadowBuffer, ShadowCasters, set_shadow_texels, shadow_project_caster,
};
use bridge::world::{Point, WorldObject};
use bridge::Flow;
use std::sync::Mutex;

/// Shadows shorter than this (screen pixels) count as this long, so a tiny one doesn't blur at once.
const MIN_LENGTH: f32 = 20.0;
/// The widest blur radius, in screen pixels (game pixels, 640 × 480 or wider).
const MAX_RADIUS: f32 = 16.0;


/// The blur radius at a shadow's tip, as a share of the shadow's length on screen, that the
/// setting `shadow-penumbra` names (main.rs): 0 to 1 (`radius_at`).
pub fn parse(text: &str) -> Option<f32> {
    text.parse().ok().filter(|f| (0.0..=1.0).contains(f))
}

/// A caster's feet on screen and the length of its shadow there (feet to tip, screen pixels),
/// and the caster's object (the shadow maps tell its shadow from the others', render/shadows/map.rs).
#[derive(Clone, Copy)]
struct Foot {
    x: f32,
    y: f32,
    length: f32,
    object: Option<WorldObject>,
    /// The feet's depth from the camera.
    depth: f32,
    /// The ground it stands on, in camera space: height above it in model units = n · p + w.
    ground: [f32; 4],
    /// The feet and the top of the head over them, in camera space.
    body: [[f32; 3]; 2],
    /// The ground's directions, and the light's height over it, for the shadow maps' soft edge.
    floor: Floor,
}

/// The ground as the shadow maps' soft edge needs it (`scenery_shadow` in renderer.metal), in lengths that
/// don't depend on the model: camera space's own with the perspective camera, across the
/// screen's in the walk (whose camera space is squashed).
#[derive(Clone, Copy)]
pub struct Floor {
    /// Two directions along it at right angles, each one length long, in camera space.
    pub along: [f32; 3],
    pub beside: [f32; 3],
    /// The height over it = up · p + w.
    pub up: [f32; 4],
    /// The sine of the angle the light comes in at.
    pub light_height: f32,
    /// How high the caster is (from `floor`: the tallest).
    pub tallest: f32,
    /// One model unit's length.
    pub unit: f32,
}

impl Default for Floor {
    fn default() -> Floor {
        Floor { along: [1.0, 0.0, 0.0], beside: [0.0, 0.0, 1.0], up: [0.0, 1.0, 0.0, 0.0], light_height: 1.0, tallest: 0.0, unit: 1.0 }
    }
}

/// The light no lower than this (a sine), or one nearly along the ground softens everything.
const LOWEST_LIGHT: f32 = 0.3;

/// The floor under the caster registered last: `at` its feet, `top` the top of its box and `light` the light
/// in model space.
fn floor_under(at: [f32; 3], top: f32, light: [f32; 3]) -> Floor {
    let (m, _) = caster_transform();
    let column = |i: usize| [m[i], m[3 + i], m[6 + i]];
    let (x, z) = (column(0), column(2));
    // One model unit's length: every way the same in the perspective camera's space, in the walk's
    // only across (its down is foreshortened).
    let unit = if PERSPECTIVE.get() { (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt() } else { x[0].hypot(z[0]) }.max(1e-9);
    let way: [f32; 3] = std::array::from_fn(|i| light[i] - at[i]);
    let far = (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]).sqrt().max(1e-9);
    Floor { along: x.map(|v| v / unit), beside: z.map(|v| v / unit), up: ground_plane(at).map(|v| v * unit), light_height: (way[1] / far).clamp(LOWEST_LIGHT, 1.0), tallest: ((top - at[1]) * unit).max(0.0), unit }
}

/// This frame's floor: the first caster's, with the height of the tallest. None without casters.
pub fn floor() -> Option<Floor> {
    let s = STATE.lock().unwrap();
    let mut seen = s.feet.iter().filter(|f| f.length.is_finite()).map(|f| f.floor);
    let first = seen.next()?;
    Some(Floor { tallest: seen.fold(first.tallest, |t, f| t.max(f.tallest)), ..first })
}

/// The blur radius (screen pixels) at `d` screen pixels from the nearest feet, whose shadow is
/// `length` long: `factor` × d² / length, so it starts near 0 and grows faster toward the tip,
/// where it is `factor` × length (long shadows the softest). Past the tip (arms, a sprawled
/// body: the length is the box's) it stays the tip's; at most `MAX_RADIUS`.
fn radius_at(d: f32, length: f32, factor: f32) -> f32 {
    let d = d.min(length);
    (factor * d * d / length).min(MAX_RADIUS)
}

/// The blurred levels for this frame's upload.
struct Levels {
    buffer: ShadowBuffer,
    side: u32,
    /// T × T levels 0..=256 (256 = full shadow).
    level: Vec<u16>,
    /// Texels of the texture's format for levels 0..=256.
    texel: Vec<u16>,
}

struct Penumbra {
    /// This frame's casters' feet on screen.
    feet: Vec<Foot>,
    levels: Option<Levels>,
    /// Work buffers kept between frames: the summed-area table, the 2 × 2 sums, the levels, two
    /// rows of the shadow buffer.
    sat: Vec<u32>,
    sums: Vec<u8>,
    levels_kept: Option<Vec<u16>>,
    rows: Vec<u8>,
}

static STATE: Mutex<Penumbra> =
    Mutex::new(Penumbra { feet: Vec::new(), levels: None, sat: Vec::new(), sums: Vec::new(), levels_kept: None, rows: Vec::new() });

/// A model-space point of the caster registered last, on screen as the original puts its box's
/// corners: the transform it left, the perspective, then x' = (x + 1) · W / 2, y' = (1 − y) · H / 2.
fn to_screen(p: [f32; 3]) -> (f32, f32) {
    on_screen(to_camera(p))
}

/// The same for a point in camera space.
fn on_screen(mut v: [f32; 3]) -> (f32, f32) {
    if PERSPECTIVE.get() && v[2] != 0.0 {
        let k = PERSPECTIVE_SCALE.get() / v[2];
        v[0] *= k;
        v[1] *= k;
    }
    let (w, h) = (PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32);
    ((v[0] + 1.0) * (w / 2.0), (1.0 - v[1]) * (h / 2.0))
}

/// The transform the original left for the caster registered last: (3 × 3, translation).
fn caster_transform() -> ([f32; 9], [f32; 3]) {
    (CASTER_TRANSFORM.matrix().values(), CASTER_TRANSFORM.translation().coordinates().map(|v| v.get()))
}

/// A model-space point of the caster registered last in camera space.
fn to_camera(p: [f32; 3]) -> [f32; 3] {
    let (m, t) = caster_transform();
    std::array::from_fn(|r| m[3 * r] * p[0] + m[3 * r + 1] * p[1] + m[3 * r + 2] * p[2] + t[r])
}

fn values(p: Point) -> [f32; 3] {
    p.coordinates().map(|v| v.get())
}

/// `--log-shadow` (the shadow map study): per object drawn, the last registered caster's feet on
/// screen and in camera space, its transform and its box.
pub struct StudyFeet {
    pub screen: (f32, f32),
    pub camera: [f32; 3],
    /// The caster's model-to-camera transform (3 × 3, translation) and bounding box.
    pub m: [f32; 9],
    pub t: [f32; 3],
    pub min: [f32; 3],
    pub max: [f32; 3],
}
pub static STUDY_FEET: Mutex<Vec<(Option<WorldObject>, StudyFeet)>> = Mutex::new(Vec::new());

/// Where a caster stands in model space (x, z): the model's origin, the character's place, or
/// the footprint's nearest point to it when a pose leaves it outside the box. The box is the
/// pose's, so its middle follows what the pose reaches out with, and going over to it moved the
/// feet at once: Garcia's lunge leaves the origin half a unit behind the box, whose middle is over
/// 50 pixels away on screen, in another light.
fn feet_in_model(lo: [f32; 3], hi: [f32; 3]) -> (f32, f32) {
    let nearest = |i: usize| 0f32.max(lo[i]).min(hi[i]);
    (nearest(0), nearest(2))
}

/// The ground through model point `at` (the feet) as a plane in camera space, scaled so that
/// n · p + w is the height above it in model units: spanned by the model's x and z, its y the
/// height. Planes and the side of a point stay true through the walk's squashed camera space
/// (an affine map of the model's).
fn ground_plane(at: [f32; 3]) -> [f32; 4] {
    let f = to_camera(at);
    let along = |i: usize| -> [f32; 3] {
        let mut q = at;
        q[i] += 1.0;
        let c = to_camera(q);
        std::array::from_fn(|k| c[k] - f[k])
    };
    let (x, up, z) = (along(0), along(1), along(2));
    let n = [x[1] * z[2] - x[2] * z[1], x[2] * z[0] - x[0] * z[2], x[0] * z[1] - x[1] * z[0]];
    let scale = n[0] * up[0] + n[1] * up[1] + n[2] * up[2];
    if scale.abs() < 1e-12 {
        return [0.0; 4];
    }
    let n = n.map(|v| v / scale);
    [n[0], n[1], n[2], -(n[0] * f[0] + n[1] * f[1] + n[2] * f[2])]
}

thread_local! {
    /// Each caster's feet in its model's space, as last found.
    static STOOD: std::cell::RefCell<std::collections::HashMap<WorldObject, [f32; 3]>> = std::cell::RefCell::new(Default::default());
}

/// A location was loaded: its objects are others.
pub fn new_location() {
    STOOD.with_borrow_mut(|s| s.clear());
}

/// The feet of a body that fades out, which casts no shadow any more, on screen and their depth: those of
/// its last frame as a caster (its pose stays), by its model's transform now.
pub fn feet_of_fading(who: WorldObject, to_camera: impl Fn([f32; 3]) -> [f32; 3]) -> Option<([f32; 2], f32)> {
    let camera = to_camera(STOOD.with_borrow(|s| s.get(&who).copied())?);
    let (x, y) = on_screen(camera);
    Some(([x, y], -camera[2]))
}

/// Hook on `shadow_project_caster` (f_00419970: the shadow object; the ground height, two mesh
/// words, the box's min and max, the object, the model): runs the original, then notes the feet
/// of a caster it took.
pub fn caster(
    this: ShadowCasters,
    ground: f32,
    first_mesh_word: u32,
    second_mesh_word: u32,
    min: Point,
    max: Point,
    object: Option<WorldObject>,
    model: Option<Model>,
) -> Flow<u32> {
    let state = crate::state();
    if state.shadow_penumbra <= 0.0 && !(state.shadow_maps && state.direct3d) {
        return Flow::RunOriginal;
    }
    let before = this.count().get();
    let result = shadow_project_caster::original(this, ground, first_mesh_word, second_mesh_word, min, max, object, model);
    let after = this.count().get();
    if after != before + 1 {
        return Flow::Done(result);
    }
    let mut s = STATE.lock().unwrap();
    if after == 1 {
        s.feet.clear(); // the first caster since `shadow_frame_reset`
    }
    let (lo, hi) = (values(min), values(max));
    let (cx, cz) = feet_in_model(lo, hi);
    let foot = to_screen([cx, ground, cz]);
    if let Some(who) = object {
        STOOD.with_borrow_mut(|s| {
            if s.len() < 256 || s.contains_key(&who) {
                s.insert(who, [cx, ground, cz]);
            }
        });
    }
    // The scenery's depth line (render/shadows/map.rs) measures the Z-buffer under the feet.
    let feet_camera = to_camera([cx, ground, cz]);
    crate::render::shadows::map::note_feet(object, foot.0, foot.1, -feet_camera[2]);
    crate::render::scenery_light::note_feet(object, [foot.0, foot.1], -feet_camera[2]);
    // The tip: the top of the box projected from the light onto the ground, as the original
    // projects the corners (the light in model space through the light's matrix and translation).
    let (Some(lm), Some(lt)) = (CASTER_LIGHT_MATRIX.get(), CASTER_LIGHT_TRANSLATION.get()) else {
        return Flow::Done(result);
    };
    let (lm, lt) = (lm.values(), values(lt));
    let light = values(this.light());
    let l: [f32; 3] = std::array::from_fn(|r| (0..3).map(|k| lm[3 * r + k] * light[k]).sum::<f32>() + lt[r]);
    // The shadow map (render/shadows/map.rs): the light in camera space.
    crate::render::shadows::map::note_light(to_camera(l), feet_camera, object);
    let top = [cx, hi[1], cz];
    let length = if l[1] > top[1] + 0.01 && top[1] > ground {
        let k = (top[1] - ground) / (top[1] - l[1]);
        let tip = to_screen(std::array::from_fn(|i| top[i] + (l[i] - top[i]) * k));
        (tip.0 - foot.0).hypot(tip.1 - foot.1).max(MIN_LENGTH)
    } else {
        f32::INFINITY // the light below the top: no tip on the ground
    };
    if s.feet.len() < 256 {
        s.feet.push(Foot { x: foot.0, y: foot.1, length, object, depth: -feet_camera[2], ground: ground_plane([cx, ground, cz]), body: [feet_camera, to_camera(top)], floor: floor_under([cx, ground, cz], hi[1], l) });
    }
    if crate::state().log_shadow {
        eprintln!("gorky17: shadow: feet {:.1},{:.1} length {length:.1} caster {after}", foot.0, foot.1);
        let (camera, light) = (to_camera([cx, ground, cz]), to_camera(l));
        eprintln!(
            "gorky17: shadow: camera obj {} feet {:.5} {:.5} {:.5} light {:.4} {:.4} {:.4} perspective {} k {}",
            crate::render::shadows::map::object_hex(object),
            camera[0],
            camera[1],
            camera[2],
            light[0],
            light[1],
            light[2],
            PERSPECTIVE.get() as u8,
            PERSPECTIVE_SCALE.get()
        );
        let mut study = STUDY_FEET.lock().unwrap();
        study.retain(|e| e.0 != object);
        let (m, t) = caster_transform();
        study.push((object, StudyFeet { screen: foot, camera, m, t, min: lo, max: hi }));
    }
    Flow::Done(result)
}

/// The texture's texel for each level 0..=256, from the game's five table entries (grey 0, 0x40,
/// 0x80, 0xc0, 0xff): each channel's top bit is set at 0x80, and the channel runs down from it
/// through the bits set at 0xff. None if the tables don't fit that (then the game's texels stay).
fn texel_table(entries: [u16; 5]) -> Option<Vec<u16>> {
    let (full, half) = (entries[4], entries[2]);
    let mut channels = Vec::new(); // (lowest bit, width)
    let mut bit = 15i32;
    while bit >= 0 {
        if half & (1 << bit) != 0 {
            let top = bit;
            let mut low = bit;
            while low > 0 && full & (1 << (low - 1)) != 0 && half & (1 << (low - 1)) == 0 {
                low -= 1;
            }
            channels.push((low as u32, (top - low + 1) as u32));
            bit = low - 1;
        } else {
            bit -= 1;
        }
    }
    if channels.is_empty() || channels.iter().any(|&(_, w)| w > 8) {
        return None;
    }
    let grey = |v: u32| channels.iter().fold(0u16, |t, &(low, w)| t | (((v >> (8 - w)) << low) as u16));
    if [0u32, 0x40, 0x80, 0xc0, 0xff].iter().zip(entries).any(|(&v, e)| grey(v) != e) {
        return None;
    }
    Some((0..=256u32).map(|l| grey(l.min(255))).collect())
}

/// The rectangle of texels to work on: x0..x1 across, y0..y1 down.
#[derive(Clone, Copy)]
struct Area {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

/// Blurs a T × T grid of 2 × 2 sums (0..4, `sums`) into `level` (levels 0..=256), inside `area`
/// only (texels outside it count as no shadow), at the texels `used` says, the radius at each
/// given by `radius` (in texels across and down). `widest` (texels across and down) bounds every
/// radius: a texel whose box that size is all shadow or all ground keeps its own level without
/// working out its radius (most of them). `sat` is reused from frame to frame. The rows are
/// shared out among the CPU's cores.
fn blur(
    sums: &[u8],
    t: usize,
    area: Area,
    widest: (usize, usize),
    sat: &mut Vec<u32>,
    level: &mut [u16],
    used: impl Fn(usize, usize) -> bool + Sync,
    radius: impl Fn(usize, usize) -> (f32, f32) + Sync,
) {
    let (w, h) = (area.x1 - area.x0, area.y1 - area.y0);
    let stride = w + 1;
    sat.clear();
    sat.resize(stride * (h + 1), 0);
    for y in 0..h {
        let mut row = 0u32;
        let line = &sums[(area.y0 + y) * t + area.x0..][..w];
        for x in 0..w {
            row += line[x] as u32;
            sat[(y + 1) * stride + x + 1] = sat[y * stride + x + 1] + row;
        }
    }
    // The sum of the sums in the box of half-sizes (rx, ry) around (x, y) (area coordinates),
    // and the box's size in texels (its full size, past the area's edge too).
    let boxed = |x: usize, y: usize, rx: usize, ry: usize| -> (u32, u32) {
        let (x0, x1) = (x.saturating_sub(rx), (x + rx + 1).min(w));
        let (y0, y1) = (y.saturating_sub(ry), (y + ry + 1).min(h));
        let sum = sat[y1 * stride + x1] + sat[y0 * stride + x0] - sat[y0 * stride + x1] - sat[y1 * stride + x0];
        (sum, ((2 * rx + 1) * (2 * ry + 1)) as u32)
    };
    let mean = |b: (u32, u32)| b.0 as f32 * 64.0 / b.1 as f32;
    let rows = |first: usize, out: &mut [u16]| {
        for (i, line) in out.chunks_mut(t).enumerate() {
            let y = first + i;
            let gy = area.y0 + y;
            for x in 0..w {
                let gx = area.x0 + x;
                if !used(gx, gy) {
                    continue;
                }
                let own = sums[gy * t + gx] as u16 * 64;
                let at = &mut line[gx];
                let (near, size) = boxed(x, y, widest.0, widest.1);
                if near == 0 || near == 4 * size {
                    *at = own;
                    continue;
                }
                let (rx, ry) = radius(gx, gy);
                let r = rx.max(ry);
                if r < 0.5 {
                    *at = own;
                    continue;
                }
                // Between the boxes of whole sizes below and above, by the fraction.
                let (ax, ay) = (rx.floor() as usize, ry.floor() as usize);
                let fx = if rx >= ry { rx.fract() } else { ry.fract() };
                let v = mean(boxed(x, y, ax, ay)) * (1.0 - fx) + mean(boxed(x, y, ax + 1, ay + 1)) * fx;
                *at = v.round().clamp(0.0, 256.0) as u16;
            }
        }
    };
    // The rows in bands, one per core.
    let threads = std::thread::available_parallelism().map_or(4, |c| c.get()).min(8);
    let band = h.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (i, out) in level[area.y0 * t..area.y1 * t].chunks_mut(band * t).enumerate() {
            let rows = &rows;
            scope.spawn(move || rows(i * band, out));
        }
    });
}

/// This frame's casters' feet on screen, their depth from the camera and how far the scenery under
/// the feet lies off the location's depth line, as (x, y, depth, offset) (the shadow maps' pass,
/// render/shadows/map.rs; offset `NO_FEET_OFFSET` where unknown).
pub fn feet() -> Vec<[f32; 4]> {
    let feet: Vec<Foot> = STATE.lock().unwrap().feet.iter().filter(|f| f.length.is_finite()).copied().collect();
    feet.iter().map(|f| [f.x, f.y, f.depth, crate::render::shadows::map::feet_offset(f.object).unwrap_or(crate::render::shadows::map::NO_FEET_OFFSET)]).collect()
}

/// The ground each caster stands on (`Foot::ground`), in the order of `feet`.
pub fn grounds() -> Vec<[f32; 4]> {
    STATE.lock().unwrap().feet.iter().filter(|f| f.length.is_finite()).map(|f| f.ground).collect()
}

/// Who stands where on screen this frame (game pixels), and how far from the camera: every
/// caster's feet, for the ground mist (render/mist.rs).
pub fn standing() -> Vec<(WorldObject, [f32; 2], f32)> {
    STATE.lock().unwrap().feet.iter().filter_map(|f| Some((f.object?, [f.x, f.y], f.depth))).collect()
}

/// Every character among this frame's casters: its feet and its top over them in camera space, for
/// the floating dust (render/dust.rs).
pub fn bodies() -> Vec<(WorldObject, [[f32; 3]; 2])> {
    STATE.lock().unwrap().feet.iter().filter_map(|f| Some((f.object.filter(|o| o.as_character().is_some())?, f.body))).collect()
}

/// The casters' objects, in the order of `feet`.
pub fn feet_objects() -> Vec<Option<WorldObject>> {
    STATE.lock().unwrap().feet.iter().filter(|f| f.length.is_finite()).map(|f| f.object).collect()
}

/// Hook on `shadow_texture_upload` (f_0040d150): works out this frame's blurred levels, then
/// lets the original run (its row copies come to `texels`). With shadow maps (the default) the
/// shadow maps' pass instead (render/shadows/map.rs), and the game's shadows are not drawn.
pub fn upload() -> Flow {
    if crate::state().shadow_maps && crate::state().direct3d {
        let done = crate::render::shadows::map::shadow_pass_instead();
        crate::render::shadows::map::light_laid();
        crate::render::lights::pass();
        crate::render::effect_lights::pass();
        crate::render::mist::pass();
        crate::render::motion_blur::pass();
        crate::render::blood::pass();
        crate::render::bloom::look_around();
        crate::render::fire::pass();
        crate::render::embers::pass();
        crate::render::renderer::smaa::pass();
        crate::render::depth_of_field::pass();
        crate::render::bloom::pass();
        // The specks have a blur of their own, by where they float.
        crate::render::dust::pass();
        crate::render::colour_grade::pass();
        return done;
    }
    // The clouds alone, under the game's own shadows, and the ground mist.
    crate::render::shadows::map::cloud_pass(false);
    crate::render::shadows::map::light_laid();
    crate::render::lights::pass();
    crate::render::mist::pass();
    crate::render::motion_blur::pass();
    crate::render::blood::pass();
    crate::render::bloom::look_around();
    crate::render::fire::pass();
    crate::render::embers::pass();
    crate::render::renderer::smaa::pass();
    crate::render::depth_of_field::pass();
    crate::render::bloom::pass();
    // The specks have a blur of their own, by where they float.
    crate::render::dust::pass();
    crate::render::colour_grade::pass();
    let factor = crate::state().shadow_penumbra;
    let mut s = STATE.lock().unwrap();
    if let Some(l) = s.levels.take() {
        s.levels_kept = Some(l.level);
    }
    if factor <= 0.0 {
        return Flow::RunOriginal;
    }
    let (Some(buffer), side) = (SHADOW_BUFFER.get(), SHADOW_BUFFER_SIDE.get()) else {
        return Flow::RunOriginal;
    };
    let t = (side / 2) as usize;
    if t < 8 || t % 8 != 0 {
        return Flow::RunOriginal;
    }
    let entries: [u16; 5] = std::array::from_fn(|i| SHADOW_LEVELS.level(i as u32).get() as u16);
    let Some(texel) = texel_table(entries) else {
        return Flow::RunOriginal;
    };
    // The used cells: cell k is the texture's block (k % 8, k / 8) of T/8 × T/8 texels.
    let cell = t / 8;
    let used: [bool; 64] = std::array::from_fn(|k| SHADOW_CELLS.cell(k as u32).used().get() != 0.0);
    if !used.iter().any(|&u| u) {
        return Flow::RunOriginal;
    }
    // The used cells' bounding rectangle, a blur's width larger each way.
    let (w, h) = (PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32);
    let (per_x, per_y) = (w / t as f32, h / t as f32); // screen pixels per texel
    let widest = ((MAX_RADIUS / per_x).ceil() as usize + 1, (MAX_RADIUS / per_y).ceil() as usize + 1);
    let cols = (0..64).filter(|&k| used[k]).map(|k| k % 8);
    let rows = (0..64).filter(|&k| used[k]).map(|k| k / 8);
    let area = Area {
        x0: (cols.clone().min().unwrap() * cell).saturating_sub(widest.0),
        x1: ((cols.max().unwrap() + 1) * cell + widest.0).min(t),
        y0: (rows.clone().min().unwrap() * cell).saturating_sub(widest.1),
        y1: ((rows.max().unwrap() + 1) * cell + widest.1).min(t),
    };
    let mut sums = std::mem::take(&mut s.sums);
    sums.resize(t * t, 0);
    for y in area.y0..area.y1 {
        sums[y * t + area.x0..y * t + area.x1].fill(0);
    }
    let n = side as usize;
    let mut two_rows = std::mem::take(&mut s.rows);
    two_rows.resize(2 * n, 0);
    for k in (0..64).filter(|&k| used[k]) {
        let (cx, cy) = ((k % 8) * cell, (k / 8) * cell);
        for y in cy..cy + cell {
            buffer.read((2 * y) as u32 * side, &mut two_rows);
            let (top, below) = two_rows.split_at(n);
            for x in cx..cx + cell {
                let s = top[2 * x] as u32 + top[2 * x + 1] as u32 + below[2 * x] as u32 + below[2 * x + 1] as u32;
                sums[y * t + x] = s.min(4) as u8;
            }
        }
    }
    s.rows = two_rows;
    let feet = s.feet.clone();
    let radius = |x: usize, y: usize| -> (f32, f32) {
        let (sx, sy) = ((x as f32 + 0.5) * per_x, (y as f32 + 0.5) * per_y);
        let (d2, length) = feet.iter().map(|ft| ((ft.x - sx) * (ft.x - sx) + (ft.y - sy) * (ft.y - sy), ft.length)).fold((f32::INFINITY, 1.0), |a, b| if b.0 < a.0 { b } else { a });
        if !d2.is_finite() || !length.is_finite() {
            return (0.0, 0.0);
        }
        let r = radius_at(d2.sqrt(), length, factor);
        (r / per_x, r / per_y)
    };
    let is_used = |x: usize, y: usize| used[(y / cell) * 8 + x / cell];
    let mut sat = std::mem::take(&mut s.sat);
    let mut level = s.levels_kept.take().unwrap_or_default();
    level.resize(t * t, 0);
    blur(&sums, t, area, widest, &mut sat, &mut level, is_used, radius);
    s.sat = sat;
    s.sums = sums;
    s.levels = Some(Levels { buffer, side, level, texel });
    set_shadow_texels(texels);
    Flow::RunOriginal
}

/// The shadow texture's row copy (the bridge's `rt_shadow_texels`): the row of `texels.len()`
/// texels starting at the shadow buffer's `row` and `column` gets this frame's blurred levels;
/// false to let the game's copy run (not a shadow row, or no penumbra this frame).
fn texels(buffer: ShadowBuffer, row: u32, column: u32, texels: &mut [u16]) -> bool {
    let s = STATE.lock().unwrap();
    let Some(l) = &s.levels else {
        return false;
    };
    if l.buffer != buffer || l.side != SHADOW_BUFFER_SIDE.get() {
        return false;
    }
    let t = (l.side / 2) as usize;
    let (y, x0) = ((row / 2) as usize, (column / 2) as usize);
    let n = texels.len();
    if row % 2 != 0 || column % 2 != 0 || y >= t || x0 + n > t {
        return false;
    }
    for (i, out) in texels.iter_mut().enumerate() {
        *out = l.texel[l.level[y * t + x0 + i] as usize];
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texels_follow_the_games_tables() {
        // RGB 565 grey and ARGB 4444 grey, as shadow_texture_create makes them.
        let rgb565 = |v: u32| ((v >> 3) << 11 | (v >> 2) << 5 | (v >> 3)) as u16;
        let t = texel_table([0, 0x40, 0x80, 0xc0, 0xff].map(rgb565)).unwrap();
        assert_eq!([t[0], t[64], t[128], t[192], t[256]], [0, 0x40, 0x80, 0xc0, 0xff].map(rgb565));
        assert_eq!(t[100], rgb565(100));
        let argb4444 = |v: u32| ((v >> 4) << 8 | (v >> 4) << 4 | (v >> 4)) as u16;
        let t = texel_table([0, 0x40, 0x80, 0xc0, 0xff].map(argb4444)).unwrap();
        assert_eq!(t[256], 0x0fff);
        assert_eq!(t[128], 0x0888);
        assert!(texel_table([0, 1, 2, 3, 4]).is_none());
    }

    #[test]
    fn feet_stay_put_while_a_pose_reaches_out() {
        // Garcia standing, then lunging: the box leaves the model's origin by half a unit.
        assert_eq!(feet_in_model([-7.9, 1.9, -1.2], [12.6, 31.0, 12.9]), (0.0, 0.0));
        assert_eq!(feet_in_model([-7.8, 1.4, 0.5], [14.0, 25.8, 30.4]), (0.0, 0.5));
        assert_eq!(feet_in_model([-9.0, 0.0, -20.0], [-2.0, 9.0, -3.0]), (-2.0, -3.0));
    }

    #[test]
    fn radius_grows_faster_toward_the_tip() {
        // A shadow 100 pixels long: nothing at the feet, a quarter of the tip's radius half way.
        assert_eq!(radius_at(0.0, 100.0, 0.075), 0.0);
        assert!((radius_at(50.0, 100.0, 0.075) - 1.875).abs() < 1e-4);
        assert!((radius_at(100.0, 100.0, 0.075) - 7.5).abs() < 1e-4);
        // A long shadow's tip is softer, up to the widest radius.
        assert!((radius_at(200.0, 200.0, 0.075) - 15.0).abs() < 1e-4);
        assert_eq!(radius_at(400.0, 400.0, 0.075), MAX_RADIUS);
        // Past the tip, the tip's radius.
        assert!((radius_at(150.0, 100.0, 0.075) - 7.5).abs() < 1e-4);
    }

    #[test]
    fn blur_keeps_the_feet_sharp_and_softens_far_away() {
        // A half-plane of shadow (x < 32) on a 64 × 64 grid; radius 0 on the top half, 4 texels
        // on the bottom half.
        let t = 64;
        let sums: Vec<u8> = (0..t * t).map(|i| if i % t < 32 { 4 } else { 0 }).collect();
        let mut level = vec![0u16; t * t];
        let all = Area { x0: 0, y0: 0, x1: t, y1: t };
        blur(&sums, t, all, (6, 6), &mut Vec::new(), &mut level, |_, _| true, |_, y| if y < 32 { (0.0, 0.0) } else { (4.0, 4.0) });
        let at = |x: usize, y: usize| level[y * t + x];
        // Sharp: the game's levels.
        assert_eq!((at(31, 10), at(32, 10)), (256, 0));
        // Soft: a ramp over the box's width, half way at the edge.
        assert_eq!((at(26, 50), at(37, 50)), (256, 0));
        assert!(at(30, 50) > at(31, 50) && at(31, 50) > at(32, 50) && at(32, 50) > at(33, 50));
        assert_eq!(at(31, 50) + at(32, 50), 256);
    }
}
