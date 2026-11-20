//! shadow_penumbra.rs: a soft edge (penumbra) on the shadows (Direct3D path), growing with the
//! distance from the caster's feet: sharp where a character stands, softer toward the far end of
//! a long shadow, as real shadows are (the user's choice: long shadows, cast where the light comes
//! in at a narrow angle, looked too hard). Then (the user): sharper where it begins, a little
//! softer where it ends: the radius grows with the square of the distance, scaled by the shadow's
//! own length (`radius_at`).
//!
//! **The original** (shadow_resolution.rs has the rest): each frame `shadow_fill_triangle`
//! (`f_0040d810`) fills the casters' projected mesh triangles into an N × N byte buffer (0x54bf04,
//! N at 0x54bf0c; one byte per point, 0 or 1, the whole screen); `shadow_texture_upload`
//! (`f_0040d150`) turns each used cell's 2 × 2 blocks into texels with the copied routine at
//! 0x53d100 (copied_code.c, `pixels_16bit`: the block's sum 0..4 picks one of five grey levels
//! 0, 0x40, 0x80, 0xc0, 0xff from tables `shadow_texture_create` filled). So every edge is at
//! most one texel soft.
//!
//! **The change:**
//! - `caster` (wraps `shadow_project_caster`, `f_00419970`): after the original registers a
//!   caster, its feet (the middle of the bounding box's bottom, at the ground height the game
//!   projects onto) go to the screen with the transform the original just left at 0x56f2b0
//!   (3 × 3) and 0x56f2a0 (translation), the perspective (0x5a5b80, 0x508558) and the screen size
//!   (0x51cbc0, 0x51cbc4), as the original does for the box's corners (x' = (x + 1) · W / 2,
//!   y' = (1 − y) · H / 2). The shadow's length: the top of the box projected from the light onto
//!   the ground as the original projects its corners (its tip), taken to the screen the same way.
//! - `upload` (replace hook on `shadow_texture_upload`, the original always runs): the used
//!   cells' 2 × 2 sums become a coverage grid (T × T, T = N / 2) and its summed-area table; each
//!   texel's blur radius comes from its distance to the nearest feet on screen and that shadow's
//!   length (`radius_at`, at most `MAX_RADIUS` screen pixels), and its level the mean coverage of a box that size around it
//!   (blended between the two whole sizes around the radius, so it grows smoothly). Texels outside
//!   the used cells count as no shadow.
//! - `rt_shadow_texels` (called by copied_code.c's `pixels_16bit` for every row): a row of the
//!   shadow buffer gets the blurred levels instead, as texels of the texture's format (worked out
//!   from the game's own tables, so the levels 0x40, 0x80, 0xc0, 0xff give the game's texels
//!   exactly). Near the feet the radius is under half a texel and the texel is the game's.
//!
//! `--shadow-penumbra F` (the radius at a shadow's tip as a share of its length; 0 = off),
//! `--original-shadows` turns it off.

use crate::cpu::{Cpu, rd8, rd32, wr16};
use std::sync::Mutex;

/// The blur radius at a shadow's tip, as a share of the shadow's length on screen, unless asked
/// otherwise (`radius_at`).
const DEFAULT: f32 = 0.075;
/// Shadows shorter than this (screen pixels) count as this long, so a tiny one doesn't blur at once.
const MIN_LENGTH: f32 = 20.0;
/// The widest blur radius, in screen pixels (game pixels, 640 × 480 or wider).
pub const MAX_RADIUS: f32 = 16.0;

const SHADOW_BUFFER: u32 = 0x54_bf04;
const SHADOW_SIDE: u32 = 0x54_bf0c;
const CELLS: u32 = 0x54_b200;
const CELL_SIZE: u32 = 0x34;
const SCREEN_W: u32 = 0x51_cbc0;
const SCREEN_H: u32 = 0x51_cbc4;
/// The level tables `shadow_texture_create` fills: entry i (0..4) is grey level
/// 0, 0x40, 0x80, 0xc0, 0xff in the texture's format (pixels_16bit uses the low 16 bits).
const LEVELS_TABLE: u32 = 0x53_d320;
const SHADOW_PROJECT_CASTER: u32 = 0x41_9970;

/// The radius factor from the options (main.rs): 0 with --original-shadows, else
/// --shadow-penumbra's value (0 or more), else the default.
pub fn factor(original: bool, asked: Option<String>) -> f32 {
    if original {
        return 0.0;
    }
    match asked.as_deref().map(str::parse::<f32>) {
        None => DEFAULT,
        Some(Ok(f)) if (0.0..=1.0).contains(&f) => f,
        Some(_) => {
            eprintln!("gorky17: warning: --shadow-penumbra takes a number from 0 to 1; using {DEFAULT}");
            DEFAULT
        }
    }
}

/// A caster's feet on screen and the length of its shadow there (feet to tip, screen pixels),
/// and the caster's object (the shadow maps tell its shadow from the others', shadow_map.rs).
#[derive(Clone, Copy)]
struct Foot {
    x: f32,
    y: f32,
    length: f32,
    object: u32,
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
    buffer: u32,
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
    /// Set while our own call of `shadow_project_caster` runs.
    calling: bool,
    /// Work buffers kept between frames: the summed-area table, the 2 × 2 sums, the levels.
    sat: Vec<u32>,
    sums: Vec<u8>,
    levels_kept: Option<Vec<u16>>,
}

static STATE: Mutex<Penumbra> = Mutex::new(Penumbra { feet: Vec::new(), levels: None, calling: false, sat: Vec::new(), sums: Vec::new(), levels_kept: None });

fn f(a: u32) -> f32 {
    f32::from_bits(rd32(a))
}

/// A model-space point of the caster registered last, on screen as the original puts its box's
/// corners: the transform it left at 0x56f2b0 (3 × 3) and 0x56f2a0, the perspective (0x5a5b80,
/// 0x508558), then x' = (x + 1) · W / 2, y' = (1 − y) · H / 2.
fn to_screen(p: [f32; 3]) -> (f32, f32) {
    let mut v = to_camera(p);
    if rd8(0x5a_5b80) != 0 && v[2] != 0.0 {
        let k = f(0x50_8558) / v[2];
        v[0] *= k;
        v[1] *= k;
    }
    let (w, h) = (rd32(SCREEN_W) as f32, rd32(SCREEN_H) as f32);
    ((v[0] + 1.0) * (w / 2.0), (1.0 - v[1]) * (h / 2.0))
}

/// A model-space point of the caster registered last in camera space: the transform the original
/// left at 0x56f2b0 (3 × 3) and 0x56f2a0.
fn to_camera(p: [f32; 3]) -> [f32; 3] {
    let m: [f32; 9] = std::array::from_fn(|i| f(0x56_f2b0 + 4 * i as u32));
    let t: [f32; 3] = std::array::from_fn(|i| f(0x56_f2a0 + 4 * i as u32));
    std::array::from_fn(|r| m[3 * r] * p[0] + m[3 * r + 1] * p[1] + m[3 * r + 2] * p[2] + t[r])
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
pub static STUDY_FEET: Mutex<Vec<(u32, StudyFeet)>> = Mutex::new(Vec::new());

/// Hook on `shadow_project_caster` (f_00419970, thiscall: ecx the shadow object; stack: return
/// address, ground height, two mesh words, the box's min and max (pointers to 3 floats), the
/// object, the model; `ret 1Ch`): runs the original, then notes the feet of a caster it took.
pub fn caster(c: &mut Cpu) -> bool {
    if STATE.lock().unwrap().calling {
        return false;
    }
    crate::studies::log_shadow_caster(c);
    if crate::state().shadow_penumbra <= 0.0 {
        return false;
    }
    let this = c.ecx;
    let args: [u32; 7] = std::array::from_fn(|i| rd32(c.esp + 4 + 4 * i as u32));
    let before = rd32(this + 0x2000);
    STATE.lock().unwrap().calling = true;
    crate::call_guest(c, SHADOW_PROJECT_CASTER, &args);
    let mut s = STATE.lock().unwrap();
    s.calling = false;
    let after = rd32(this + 0x2000);
    if after == before + 1 {
        if after == 1 {
            s.feet.clear(); // the first caster since `shadow_frame_reset`
        }
        let (ground, min, max) = (f32::from_bits(args[0]), args[3], args[4]);
        let (cx, cz) = ((f(min) + f(max)) / 2.0, (f(min + 8) + f(max + 8)) / 2.0);
        let foot = to_screen([cx, ground, cz]);
        // The scenery's depth line (shadow_map.rs) measures the Z-buffer under the feet.
        let feet_camera = to_camera([cx, ground, cz]);
        crate::shadow_map::note_feet(args[5], foot.0, foot.1, -feet_camera[2]);
        // The tip: the top of the box projected from the light onto the ground, as the original
        // projects the corners (the light in model space from the matrix behind 0x56f2e0 and the
        // translation behind 0x56f2dc, the light at +0x240c).
        let (lm, lt) = (rd32(0x56_f2e0), rd32(0x56_f2dc));
        let light: [f32; 3] = std::array::from_fn(|i| f(this + 0x240c + 4 * i as u32));
        let l: [f32; 3] = std::array::from_fn(|r| (0..3).map(|k| f(lm + 4 * (3 * r + k) as u32) * light[k]).sum::<f32>() + f(lt + 4 * r as u32));
        // The shadow map (shadow_map.rs): the light in camera space.
        crate::shadow_map::note_light(to_camera(l), feet_camera, args[5]);
        let top = [cx, f(max + 4), cz];
        let length = if l[1] > top[1] + 0.01 && top[1] > ground {
            let k = (top[1] - ground) / (top[1] - l[1]);
            let tip = to_screen(std::array::from_fn(|i| top[i] + (l[i] - top[i]) * k));
            (tip.0 - foot.0).hypot(tip.1 - foot.1).max(MIN_LENGTH)
        } else {
            f32::INFINITY // the light below the top: no tip on the ground
        };
        if s.feet.len() < 256 {
            s.feet.push(Foot { x: foot.0, y: foot.1, length, object: args[5] });
        }
        if crate::state().log_shadow {
            eprintln!("gorky17: shadow: feet {:.1},{:.1} length {length:.1} caster {after}", foot.0, foot.1);
            let (camera, light) = (to_camera([cx, ground, cz]), to_camera(l));
            eprintln!(
                "gorky17: shadow: camera obj {:#x} feet {:.5} {:.5} {:.5} light {:.4} {:.4} {:.4} perspective {} k {}",
                args[5], camera[0], camera[1], camera[2], light[0], light[1], light[2], rd8(0x5a_5b80), f(0x50_8558)
            );
            let mut study = STUDY_FEET.lock().unwrap();
            study.retain(|e| e.0 != args[5]);
            let m: [f32; 9] = std::array::from_fn(|i| f(0x56_f2b0 + 4 * i as u32));
            let t: [f32; 3] = std::array::from_fn(|i| f(0x56_f2a0 + 4 * i as u32));
            let (lo, hi) = (std::array::from_fn(|i| f(min + 4 * i as u32)), std::array::from_fn(|i| f(max + 4 * i as u32)));
            study.push((args[5], StudyFeet { screen: foot, camera, m, t, min: lo, max: hi }));
        }
    }
    // thiscall: pop the return address and the 7 arguments.
    c.esp += 4 + 28;
    true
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

/// This frame's casters' feet on screen and their shadows' lengths, as (x, y, length, 0) (the
/// shadow maps' pass, shadow_map.rs).
pub fn feet() -> Vec<[f32; 4]> {
    STATE.lock().unwrap().feet.iter().filter(|f| f.length.is_finite()).map(|f| [f.x, f.y, f.length, 0.0]).collect()
}

/// The casters' objects, in the order of `feet`.
pub fn feet_objects() -> Vec<u32> {
    STATE.lock().unwrap().feet.iter().filter(|f| f.length.is_finite()).map(|f| f.object).collect()
}

/// Replace hook on `shadow_texture_upload` (f_0040d150): works out this frame's blurred levels,
/// then lets the original run (its row copies come to `rt_shadow_texels`). With shadow maps (the default)
/// the shadow maps' pass instead (shadow_map.rs), and the game's shadows are not drawn.
pub fn upload(c: &mut Cpu) -> bool {
    if crate::state().shadow_maps && crate::state().direct3d {
        return crate::shadow_map::shadow_pass_instead(c);
    }
    let factor = crate::state().shadow_penumbra;
    let mut s = STATE.lock().unwrap();
    if let Some(l) = s.levels.take() {
        s.levels_kept = Some(l.level);
    }
    if factor <= 0.0 {
        return false;
    }
    let (buffer, side) = (rd32(SHADOW_BUFFER), rd32(SHADOW_SIDE));
    let t = (side / 2) as usize;
    if buffer == 0 || t < 8 || t % 8 != 0 {
        return false;
    }
    let entries: [u16; 5] = std::array::from_fn(|i| rd32(LEVELS_TABLE + 4 * i as u32) as u16);
    let Some(texel) = texel_table(entries) else {
        return false;
    };
    // The used cells: cell k is the texture's block (k % 8, k / 8) of T/8 × T/8 texels.
    let cell = t / 8;
    let used: [bool; 64] = std::array::from_fn(|k| f(CELLS + CELL_SIZE * k as u32) != 0.0);
    if !used.iter().any(|&u| u) {
        return false;
    }
    // The used cells' bounding rectangle, a blur's width larger each way.
    let (w, h) = (rd32(SCREEN_W) as f32, rd32(SCREEN_H) as f32);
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
    let mem = crate::cpu::base();
    let n = side as usize;
    for k in (0..64).filter(|&k| used[k]) {
        let (cx, cy) = ((k % 8) * cell, (k / 8) * cell);
        for y in cy..cy + cell {
            let rows = unsafe { std::slice::from_raw_parts(mem.add((buffer + (2 * y) as u32 * side) as usize), 2 * n) };
            let (top, below) = rows.split_at(n);
            for x in cx..cx + cell {
                let s = top[2 * x] as u32 + top[2 * x + 1] as u32 + below[2 * x] as u32 + below[2 * x + 1] as u32;
                sums[y * t + x] = s.min(4) as u8;
            }
        }
    }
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
    false
}

/// From copied_code.c (`pixels_16bit`, the shadow texture's row copy: `steps` steps of 4
/// texels from 8 buffer bytes; dst the texture row, src the buffer row): writes the row's
/// blurred texels and returns 1, or 0 to let the game's copy run (not a shadow row, or no
/// penumbra this frame).
#[unsafe(no_mangle)]
pub extern "C" fn rt_shadow_texels(dst: u32, src: u32, steps: u32) -> i32 {
    let s = STATE.lock().unwrap();
    let Some(l) = &s.levels else {
        return 0;
    };
    let size = l.side * l.side;
    if src < l.buffer || src >= l.buffer + size {
        return 0;
    }
    let offset = src - l.buffer;
    let (row, col) = (offset / l.side, offset % l.side);
    let t = (l.side / 2) as usize;
    let (y, x0) = ((row / 2) as usize, (col / 2) as usize);
    let n = 4 * steps as usize;
    if row % 2 != 0 || col % 2 != 0 || y >= t || x0 + n > t {
        return 0;
    }
    for i in 0..n {
        wr16(dst + 2 * i as u32, l.texel[l.level[y * t + x0 + i] as usize]);
    }
    1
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
