//! clouds.rs: the shadows of drifting clouds over the outdoor locations (Direct3D on Metal only).
//! The original's nights stand still.
//!
//! **How** (`Runtime/Light.md`, "Cloud shadows"): the shadow pass (`shadows/map.rs`, the shader's
//! `cloud_light`) takes each pixel, scenery or character, from its depth back to a place in the
//! location and dims it by the cloud between that place and the moon. So a shadow climbs a wall
//! and bends over a car instead of sliding over the picture. Once per location this module works
//! out what the shader needs from the map the game holds:
//! - **the ground** (`Ground`): a battle's picture is in perspective, and its depths lie on a line
//!   with the distance, so the flat ground, most of the picture, gives the camera (`fit`); a
//!   walking map's depths are heights over a flat map, whose scale is in `OUTDOORS`;
//! - **the sky's share of the light** (`sky_share`): the painting mixes the moon's light with the
//!   lamps', and a cloud takes only the moon's. The sky gives about the same light everywhere, so
//!   its share is the smaller the brighter a place is, and smaller still in a lamp's warm colour.
//!
//! **Which locations:** nothing in the game's data says what lies under the open sky, so
//! `OUTDOORS` lists it.

use std::cell::RefCell;

use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};

use crate::render::background_plane::{map_for_light, map_part};
use crate::render::zoom::View;

/// How a location's depths give places in it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// A battle: in perspective (`fit`), the camera looking down by this many degrees (from its
    /// place and target in the location's .cfg, `PITCH` where it has none: the ground alone
    /// doesn't tell it from the focal length).
    Battle(f32),
    /// A walking map (and one battle): heights, a vertical wall rising this many map pixels for each of the depth
    /// picture's steps.
    Walk(f32),
}

/// The pitch of a battle's camera where it is not known: about the others' mean.
const PITCH: f32 = 34.0;

/// The locations under the open sky (their backgrounds' names), with the numbers of
/// `Tools/Analysis/Scripts/BackgroundDepths.py`.
const OUTDOORS: &[(&str, Kind)] = &[
    ("01_port", Kind::Walk(1.56)),
    ("03_museum_observator", Kind::Walk(2.0)),
    ("04_city", Kind::Walk(3.10)),
    ("01__port_barge", Kind::Battle(48.0)),
    ("01__port_bulldozer", Kind::Battle(PITCH)),
    ("01__port_bulldozer2", Kind::Battle(29.2)),
    ("01__port_castlegate", Kind::Battle(PITCH)),
    ("01__port_citadel", Kind::Battle(39.2)),
    ("01__port_courtyard", Kind::Battle(31.4)),
    ("01__port_heavy", Kind::Walk(1.67)),
    ("01__port_park", Kind::Battle(26.0)),
    ("01__port_trabant", Kind::Battle(PITCH)),
    ("01__port_truck", Kind::Battle(34.6)),
    ("03__museum_chopper", Kind::Battle(39.5)),
    ("03__museum_medusa'sdeath", Kind::Battle(25.7)),
    ("03__museum_redcard", Kind::Battle(41.8)),
    ("03__museum_stinger", Kind::Battle(35.7)),
    ("04__city_backofvideoshop", Kind::Battle(37.8)),
    ("04__city_crossing", Kind::Battle(41.2)),
    ("04__city_factoryentrance", Kind::Battle(35.5)),
    ("04__city_highway", Kind::Battle(32.0)),
    ("04__city_hotelentrance", Kind::Battle(36.0)),
    ("04__city_hotelroof", Kind::Battle(27.9)),
    ("04__city_mfd", Kind::Battle(33.0)),
    ("04__city_passing", Kind::Battle(23.5)),
    ("04__city_streentotenenment", Kind::Battle(21.0)),
    ("04__city_trapatthetruck", Kind::Battle(29.4)),
];

/// Rooms shown cut open on an outdoor map, where no cloud's shadow falls: an ellipse (its middle
/// and half its size, map pixels). The observatory's dome.
const ROOMS: &[(&str, [f32; 2], [f32; 2])] = &[("03_museum_observator", [535.0, 215.0], [521.0, 306.0])];

/// How much of the sky's light a full cloud takes at `cloud-shadow-strength` 1: at 0.6 the shadows
/// were lost in the dark pictures. And the most of it at any strength.
const STRENGTH: f32 = 0.8;
const MOST: f32 = 0.95;
/// Toward the moon, per unit of height: right and away from the camera.
const MOON: [f32; 2] = [0.6, 0.45];
/// How fast the clouds' two layers drift, in periods of their pattern a second: apart, so the
/// clouds change shape on their way.
const DRIFT: [[f64; 2]; 2] = [[0.0240, 0.0085], [0.0450, 0.0250]];
/// Game pixels a side of a cell of the sky's share.
const CELL: usize = 8;
/// The walking maps' camera looks down by 30 degrees (every such map's .cfg).
const WALK_PITCH: f32 = std::f32::consts::FRAC_PI_6;
/// A place counts as warm by how far its red is over its blue, against its brightness; a fully
/// warm one's share of the sky is this much smaller.
const WARM: f32 = 1.2;
const WARM_LESS: f32 = 0.3;
/// The least share of the sky in a lit place, before its warmth: by its brightness alone a lit
/// street had so little that no cloud showed on it.
const LEAST: f32 = 0.55;
/// The place in the brightnesses of a map (black left out) taken as lit by the sky alone.
const SKY_LEVEL: f32 = 0.5;
const BLACK: f32 = 0.0015;

/// The shader's `Clouds`, in its order.
pub type Params = [f32; 24];

/// A location's sky share for the GPU: named by the map's key, a byte a cell.
pub struct Share {
    pub key: u64,
    pub width: usize,
    pub height: usize,
    pub values: Vec<u8>,
}

/// The ground of a battle's picture: Z = `z0` + `height` / (sin + y cos), y the way down from the
/// picture's middle over the focal length `focal` (map pixels).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ground {
    z0: f32,
    height: f32,
    focal: f32,
    pitch: f32,
    /// A walking map instead: how many map pixels a wall rises for a Z of 1.
    rise: f32,
}

struct Place {
    ground: Ground,
    size: [f32; 2],
    share: Share,
}

#[derive(Default)]
struct State {
    /// The background loaded now, if it is outdoors.
    outdoors: Option<(&'static str, Kind)>,
    place: Option<Place>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// A location's background was loaded (background_plane.rs).
pub fn background_loaded(name: &[u8]) {
    let outdoors = OUTDOORS.iter().find(|(n, _)| n.as_bytes().eq_ignore_ascii_case(name)).copied();
    STATE.with_borrow_mut(|s| *s = State { outdoors, place: None });
}

/// The clouds over what is drawn now: the shader's parameters, given to `draw` with the location's
/// sky share. None indoors, on other screens and with `--no-cloud-shadows`.
pub fn with_clouds<R>(draw: impl FnOnce(Option<(&Params, &Share)>) -> R) -> R {
    if !here() {
        return draw(None);
    }
    let s = crate::state();
    STATE.with_borrow_mut(|state| {
        let (Some((name, kind)), Some((key, width, height))) = (state.outdoors, map_for_light()) else {
            return draw(None);
        };
        if state.place.as_ref().is_none_or(|p| p.share.key != key) {
            state.place = Some(Place::new(name, kind, key, width, height));
        }
        let place = state.place.as_ref().expect("made above");
        let params = place.params(View::now(), s.clock.now().as_secs_f64(), (s.cloud_shadow_strength * STRENGTH).min(MOST), s.cloud_shadow_debug);
        draw(Some((&params, &place.share)))
    })
}

/// Whether there are clouds here at all.
pub fn here() -> bool {
    let s = crate::state();
    s.cloud_shadows && s.direct3d && CURRENT_SCREEN.get() == SCREEN_LOCATION && STATE.with_borrow(|s| s.outdoors.is_some())
}

impl Place {
    fn new(name: &str, kind: Kind, key: u64, width: usize, height: usize) -> Place {
        let started = std::time::Instant::now();
        let (cols, rows) = (width.div_ceil(CELL), height.div_ceil(CELL));
        let mut cells = vec![[0.0f32; 3]; cols * rows];
        let mut depths = Vec::new();
        let step = (width * height / 6000).isqrt().max(1);
        // A strip of cells at a time: a large map's copy is tens of megabytes. Every other pixel
        // each way is enough.
        for row in 0..rows {
            let (top, bottom) = (row * CELL, ((row + 1) * CELL).min(height));
            let (colours, z) = map_part([0, top, width, bottom]);
            for y in (top..bottom).step_by(2) {
                for x in (0..width).step_by(2) {
                    let c = linear(colours[(y - top) * width + x]);
                    let cell = &mut cells[row * cols + x / CELL];
                    (0..3).for_each(|k| cell[k] += c[k]);
                }
            }
            for y in (top..bottom).filter(|y| y % step == 0) {
                depths.extend((0..width).step_by(step).map(|x| ([x as f32, y as f32], z[(y - top) * width + x])).filter(|&(_, z)| z != u16::MAX));
            }
        }
        for (i, cell) in cells.iter_mut().enumerate() {
            let w = (width - i % cols * CELL).min(CELL).div_ceil(2);
            let h = (height - i / cols * CELL).min(CELL).div_ceil(2);
            cell.iter_mut().for_each(|v| *v /= (w * h) as f32);
        }
        let mut share = sky_share(&cells, cols);
        for (_, middle, half) in ROOMS.iter().filter(|r| r.0 == name) {
            for (i, v) in share.iter_mut().enumerate() {
                let at = [(i % cols * CELL + CELL / 2) as f32, (i / cols * CELL + CELL / 2) as f32];
                let out = ((at[0] - middle[0]) / half[0]).hypot((at[1] - middle[1]) / half[1]);
                *v *= ((out - 0.98) / 0.04).clamp(0.0, 1.0);
            }
        }
        let step = depth_step(&depths);
        let (ground, on) = match kind {
            Kind::Battle(pitch) => fit(&depths, [width as f32, height as f32], step, pitch.to_radians()),
            Kind::Walk(rise) => (Ground { z0: 0.5, rise: rise / step, pitch: WALK_PITCH, ..Ground::default() }, 1.0),
        };
        if crate::state().log_shadow {
            eprintln!("gorky17: clouds: {name} {ground:?} on the ground {on:.2} depth step {step:.6}, made in {:.1} ms", started.elapsed().as_secs_f32() * 1000.0);
        }
        let values = share.iter().map(|v| (v * 255.0).round() as u8).collect();
        Place { ground, size: [width as f32, height as f32], share: Share { key, width: cols, height: rows, values } }
    }

    fn params(&self, view: View, seconds: f64, strength: f32, debug: u32) -> Params {
        let g = &self.ground;
        let walk = g.rise > 0.0;
        // Places are counted in the width of a 640-pixel picture at the ground.
        let unit = if walk { 640.0 } else { 640.0 / g.focal.max(1.0) * g.height / g.pitch.sin().max(0.1) };
        let drift = DRIFT.map(|d| d.map(|v| (seconds * v).fract() as f32));
        [
            view.camera[0] as f32, view.camera[1] as f32, view.centre[0], view.centre[1],
            self.size[0], self.size[1], drift[0][0], drift[0][1],
            drift[1][0], drift[1][1], MOON[0], MOON[1],
            view.pull(), if walk { 2.0 } else { 1.0 }, strength, 1.0 / unit.max(1e-6),
            g.z0, g.height, g.focal.max(1.0), g.pitch.sin(),
            g.pitch.cos(), g.rise, debug as f32, CELL as f32,
        ]
    }
}

fn linear(p: u16) -> [f32; 3] {
    let part = |v: u16, most: f32| (v as f32 / most).powi(2); // near enough to gamma 2.2
    [part(p >> 11, 31.0), part(p >> 5 & 63, 63.0), part(p & 31, 31.0)]
}

/// How much of each cell's light is the sky's, 0 to 1, from the cells' mean linear colours. The
/// neighbours are blended in first, so that a material's texture doesn't pass for light.
fn sky_share(cells: &[[f32; 3]], cols: usize) -> Vec<f32> {
    let rows = cells.len() / cols.max(1);
    let mut soft = cells.to_vec();
    for (along, across, step, skip) in [(cols, rows, 1, cols), (rows, cols, cols, 1)] {
        for _ in 0..2 {
            let from = soft.clone();
            for line in 0..across {
                for i in 0..along {
                    let at = |k: usize| from[line * skip + k * step];
                    let (a, b, c) = (at(i.saturating_sub(1)), at(i), at((i + 1).min(along - 1)));
                    soft[line * skip + i * step] = std::array::from_fn(|k| (a[k] + b[k] + c[k]) / 3.0);
                }
            }
        }
    }
    let luminance = |c: &[f32; 3]| 0.21 * c[0] + 0.72 * c[1] + 0.07 * c[2];
    let mut levels: Vec<f32> = soft.iter().map(luminance).filter(|&l| l > BLACK).collect();
    if levels.is_empty() {
        return vec![0.0; cells.len()];
    }
    let at = ((levels.len() - 1) as f32 * SKY_LEVEL) as usize;
    let sky = *levels.select_nth_unstable_by(at, f32::total_cmp).1;
    soft.iter()
        .map(|c| {
            let l = luminance(c).max(1e-5);
            let warm = ((c[0] - c[2]) / l / WARM).clamp(0.0, 1.0);
            (LEAST + (1.0 - LEAST) * (sky / l).min(1.0).powf(0.8)) * (1.0 - WARM_LESS * warm)
        })
        .collect()
}

/// The Z between two neighbouring values of the depth picture, which has 8 bits.
fn depth_step(depths: &[([f32; 2], u16)]) -> f32 {
    let mut values: Vec<u16> = depths.iter().map(|d| d.1).collect();
    values.sort_unstable();
    values.dedup();
    let gaps: Vec<f32> = values.windows(2).map(|w| (w[1] - w[0]) as f32).filter(|&g| g > 8.0).collect();
    let least = gaps.iter().copied().fold(f32::MAX, f32::min);
    let (sum, n) = gaps.iter().filter(|&&g| g < least * 1.5).fold((0.0, 0.0), |(s, n), g| (s + g, n + 1.0));
    if n > 0.0 { sum / n / 65535.0 } else { 1.0 / 256.0 }
}

/// The ground of a picture in perspective, and the share of the points on it: for each focal
/// length the ground's Z lies on a line with 1 / (sin + y cos), so two points give one, and
/// the line with the most points within a depth step wins.
fn fit(depths: &[([f32; 2], u16)], size: [f32; 2], step: f32, pitch: f32) -> (Ground, f32) {
    // The top of a picture is walls and what lies far away.
    let points: Vec<(f32, f32)> = depths.iter().filter(|(p, _)| p[1] > size[1] / 6.0).map(|&(p, z)| (p[1] - size[1] / 2.0, z as f32 / 65535.0)).collect();
    let mut best = (Ground { z0: 0.0, height: 0.5, focal: size[0] * 2.0, pitch, rise: 0.0 }, 0);
    if points.len() < 16 {
        return (best.0, 0.0);
    }
    let mut seed = 1u32;
    let mut pick = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % points.len()
    };
    let mut line = vec![0.0f32; points.len()];
    // Up to a picture seen from so far that it is hardly in perspective.
    for focal in (0..16).map(|i| 0.6 * 1.17f32.powi(i) * size[0]) {
        line.iter_mut().zip(&points).for_each(|(u, p)| *u = 1.0 / (pitch.sin() + p.0 / focal * pitch.cos()));
        if line.iter().any(|&u| u <= 0.0) {
            continue;
        }
        for _ in 0..80 {
            let (a, b) = (pick(), pick());
            if (line[a] - line[b]).abs() < 0.03 {
                continue;
            }
            let height = (points[a].1 - points[b].1) / (line[a] - line[b]);
            if height <= 0.0 {
                continue;
            }
            let z0 = points[a].1 - height * line[a];
            let on = line.iter().zip(&points).filter(|(u, p)| (z0 + height * **u - p.1).abs() < 1.2 * step).count();
            if on > best.1 {
                best = (Ground { z0, height, focal, pitch, rise: 0.0 }, on);
            }
        }
    }
    (best.0, best.1 as f32 / points.len() as f32)
}

/// A side of the clouds' pattern, which repeats.
pub const PATTERN: usize = 256;

/// The clouds' pattern (16 bits a texel, `PATTERN` a side): noise of five sizes, each half as large
/// and half as strong as the one before.
pub fn pattern() -> Vec<u16> {
    let lattice = |x: usize, y: usize, seed: u32| {
        let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ seed.wrapping_mul(0xc2b2_ae3d);
        h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
        h = (h ^ h >> 12).wrapping_mul(0x297a_2d39);
        (h ^ h >> 15) as f32 / u32::MAX as f32
    };
    let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let mut sums = vec![0.0f32; PATTERN * PATTERN];
    for size in 0..5u32 {
        let cells = 4usize << size;
        let wide = PATTERN / cells;
        for (i, sum) in sums.iter_mut().enumerate() {
            let (x, y) = (i % PATTERN, i / PATTERN);
            let (cx, cy) = (x / wide, y / wide);
            let (tx, ty) = (ease((x % wide) as f32 / wide as f32), ease((y % wide) as f32 / wide as f32));
            let at = |dx: usize, dy: usize| lattice((cx + dx) % cells, (cy + dy) % cells, size);
            let (top, bottom) = (at(0, 0) + (at(1, 0) - at(0, 0)) * tx, at(0, 1) + (at(1, 1) - at(0, 1)) * tx);
            *sum += (top + (bottom - top) * ty) * 0.5f32.powi(size as i32 + 1);
        }
    }
    let (low, high) = sums.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    sums.iter().map(|v| ((v - low) / (high - low) * 65535.0) as u16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_is_found_among_other_things() {
        let true_one = Ground { z0: 0.2, height: 0.3, focal: 1500.0, pitch: 37f32.to_radians(), rise: 0.0 };
        let size = [1000.0, 800.0];
        let depths: Vec<_> = (0..5000)
            .map(|i| {
                let p = [(i % 100) as f32 * 10.0, (i / 100) as f32 * 16.0];
                let ground = true_one.z0 + true_one.height / (true_one.pitch.sin() + (p[1] - 400.0) / 1500.0 * true_one.pitch.cos());
                // A wall over the left third.
                let z = if p[0] < 300.0 { 0.55 } else { ground };
                (p, ((z * 256.0).round() * 255.0) as u16)
            })
            .collect();
        let (found, on) = fit(&depths, size, depth_step(&depths), true_one.pitch);
        assert!(on > 0.6, "{found:?} {on}");
        for y in [-250.0, 0.0, 350.0] {
            let z = |g: &Ground| g.z0 + g.height / (g.pitch.sin() + y / g.focal * g.pitch.cos());
            assert!((z(&found) - z(&true_one)).abs() < 0.01, "{found:?} at {y}");
        }
    }

    #[test]
    fn lamps_leave_the_sky_a_smaller_share() {
        // Dim ground, with a white and a warm lamp's pool in it.
        let mut cells = vec![[0.02f32, 0.02, 0.022]; 40 * 30];
        for y in 5..15 {
            for x in 5..15 {
                cells[y * 40 + x] = [0.4, 0.4, 0.4];
                cells[y * 40 + x + 20] = [0.6, 0.4, 0.1];
            }
        }
        let share = sky_share(&cells, 40);
        let (dim, white, warm) = (share[25 * 40 + 20], share[10 * 40 + 10], share[10 * 40 + 30]);
        assert!(dim > 0.9 && white < 0.7 && warm < white && warm > 0.3, "{dim} {white} {warm}");
    }

    #[test]
    fn the_pattern_repeats_without_a_seam() {
        let p = pattern();
        let gap = |a: u16, b: u16| (a as i32 - b as i32).abs();
        let inside = (0..PATTERN * PATTERN).filter(|i| i % PATTERN != 0).map(|i| gap(p[i], p[i - 1])).max();
        let seam = (0..PATTERN).map(|y| gap(p[y * PATTERN], p[y * PATTERN + PATTERN - 1])).max();
        assert!(seam <= inside);
    }

    #[test]
    fn no_location_is_listed_twice() {
        for (i, (name, _)) in OUTDOORS.iter().enumerate() {
            assert!(OUTDOORS[i + 1..].iter().all(|(n, _)| n != name), "{name}");
        }
        assert!(ROOMS.iter().all(|r| OUTDOORS.iter().any(|o| o.0 == r.0)));
    }
}
