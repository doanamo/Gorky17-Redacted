//! clouds.rs: the shadows of drifting clouds over the outdoor locations (Direct3D on Metal only).
//! The original's nights stand still.
//!
//! **How** (`Runtime/Light.md`, "Cloud shadows"): the shadow pass (`shadows/map.rs`, the shader's
//! `cloud_light`) takes each pixel, scenery or character, from its depth back to a place in the
//! location and dims it by the cloud between that place and the moon. So a shadow climbs a wall
//! and bends over a car instead of sliding over the picture. Once per location this module works
//! out what the shader needs from the map the game holds:
//! - **the ground** (ground.rs): where a pixel lies in the location, from its depth;
//! - **the sky's share of the light** (`sky_share`): the painting mixes the moon's light with the
//!   lamps', and a cloud takes only the moon's. The sky gives about the same light everywhere, so
//!   its share is the smaller the brighter a place is, and smaller still in a lamp's warm colour.
//!   A second share is for who stands there, from whom a cloud takes less (`BODY`).
//!
//! **Rays:** the same pass adds the moonlight that the air shows in the gaps between the clouds
//! (the shader's `cloud_rays`), faint shafts in the upper part of the screen that stand over the
//! lit ground between the shadows and drift with them.
//!
//! **Which locations:** nothing in the game's data says what lies under the open sky, so
//! `OUTDOORS` lists it.

use std::cell::RefCell;

use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};

use crate::render::background_plane::map_part;
use crate::render::ground::{self, Found};
use crate::render::mist;
use crate::render::zoom::View;

/// The locations under the open sky (their backgrounds' names, which ground.rs must have).
const OUTDOORS: &[&str] = &[
    "01_port",
    "03_museum_observator",
    "04_city",
    "01__port_barge",
    "01__port_bulldozer",
    "01__port_bulldozer2",
    "01__port_castlegate",
    "01__port_citadel",
    "01__port_courtyard",
    "01__port_heavy",
    "01__port_park",
    "01__port_trabant",
    "01__port_truck",
    "03__museum_chopper",
    "03__museum_medusa'sdeath",
    "03__museum_redcard",
    "03__museum_stinger",
    "04__city_backofvideoshop",
    "04__city_crossing",
    "04__city_factoryentrance",
    "04__city_highway",
    "04__city_hotelentrance",
    "04__city_hotelroof",
    "04__city_mfd",
    "04__city_passing",
    "04__city_streentotenenment",
    "04__city_trapatthetruck",
];

/// Rooms shown cut open on an outdoor map, where no cloud's shadow falls: an ellipse (its middle
/// and half its size, map pixels). The observatory's dome.
const ROOMS: &[(&str, [f32; 2], [f32; 2])] = &[("03_museum_observator", [535.0, 215.0], [521.0, 306.0])];

/// How much of the sky's light a full cloud takes at `cloud-shadow-strength` 1: the shadows are
/// meant to be seen as dark patches that shape the picture, and anything weaker was lost in the
/// dark pictures. And the most of it at any strength.
const STRENGTH: f32 = 0.93;
const MOST: f32 = 0.97;
/// The most the rays add to a pixel at `god-ray-strength` 1, of full white: faint, as
/// they are moonlight. Much brighter, they pass for sunbeams.
const RAYS: f32 = 0.155;
/// Toward the moon, per unit of height: right and away from the camera.
const MOON: [f32; 2] = [0.6, 0.45];
/// How fast the clouds' two layers drift, in widths of a 640-pixel picture a second: apart, so the
/// clouds change shape on their way. They go the ground mist's way (mist.rs, `WAY`) at a little over half
/// its pace in the port: as fast as the mist, the two blend into one.
const SPEEDS: [f64; 2] = [0.0067, 0.0087];
/// How fast the second layer slides across that way too, which changes the shapes further.
const ACROSS: f64 = 0.0023;
/// Game pixels a side of a cell of the sky's share.
const CELL: usize = 8;
/// A place counts as warm by how far its red is over its blue, against its brightness; a fully
/// warm one's share of the sky is this much smaller.
const WARM: f32 = 1.2;
const WARM_LESS: f32 = 0.2;
/// The least share of the sky in a lit place, before its warmth: by its brightness alone a lit
/// street had so little that no cloud showed on it. Only the brightest places come near it:
const LEAST: f32 = 0.5;
/// a place up to `REACH` times as bright as the sky's level counts as lit by the sky alone, and
/// past that the share falls slowly (the power `FALL`), so that the shadows cross dimly lit
/// scenery nearly whole and only a lamp's bright pool stands out of them.
const REACH: f32 = 6.0;
const FALL: f32 = 0.6;
/// What a cloud takes from who stands there, as a share of what it takes from the ground: a body
/// stands up into light from all round, and has no mist lying over it to keep it pale. As dark as
/// the ground, dark clothes were black in every shadow.
const BODY: f32 = 0.87;
/// And less where the painting itself is dark, between these times the sky's level, down to
/// `BODY_LEAST` of it: no moonlight falls there that a cloud could take, and the light from the
/// scenery (scenery_light.rs) has darkened the body for it already.
const BODY_DARK: (f32, f32) = (0.05, 0.4);
const BODY_LEAST: f32 = 0.6;
/// The place in the brightnesses of a map (black left out) taken as lit by the sky alone.
const SKY_LEVEL: f32 = 0.5;
const BLACK: f32 = 0.0015;

/// The shader's `Clouds`, in its order.
pub type Params = [f32; 26];

/// A location's sky share for the GPU: named by the map's key, two bytes a cell, the ground's
/// share and that of who stands there.
pub struct Share {
    pub key: u64,
    pub width: usize,
    pub height: usize,
    pub values: Vec<u8>,
}

struct Place {
    found: Found,
    share: Share,
}

#[derive(Default)]
struct State {
    /// The background loaded now, if it is outdoors.
    outdoors: Option<&'static str>,
    place: Option<Place>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// A location's background was loaded (background_plane.rs).
pub fn background_loaded(name: &[u8]) {
    let outdoors = OUTDOORS.iter().find(|n| n.as_bytes().eq_ignore_ascii_case(name)).copied();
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
        let (Some(name), Some(found)) = (state.outdoors, ground::now()) else {
            return draw(None);
        };
        if state.place.as_ref().is_none_or(|p| p.share.key != found.key) {
            state.place = Some(Place::new(name, found));
        }
        let place = state.place.as_ref().expect("made above");
        let params = place.params(View::now(), s.frame_time().as_secs_f64(), (s.cloud_shadow_strength * STRENGTH).min(MOST), if s.god_rays { s.god_ray_strength * RAYS } else { 0.0 }, s.cloud_shadow_debug);
        draw(Some((&params, &place.share)))
    })
}

/// Whether there are clouds here at all.
pub fn here() -> bool {
    let s = crate::state();
    s.cloud_shadows && s.direct3d && CURRENT_SCREEN.get() == SCREEN_LOCATION && STATE.with_borrow(|s| s.outdoors.is_some())
}

impl Place {
    fn new(name: &str, found: Found) -> Place {
        let started = std::time::Instant::now();
        let (key, width, height) = (found.key, found.size[0] as usize, found.size[1] as usize);
        let (cols, rows) = (width.div_ceil(CELL), height.div_ceil(CELL));
        let mut cells = vec![[0.0f32; 3]; cols * rows];
        // A strip of cells at a time: a large map's copy is tens of megabytes. Every other pixel
        // each way is enough.
        for row in 0..rows {
            let (top, bottom) = (row * CELL, ((row + 1) * CELL).min(height));
            let (colours, _) = map_part([0, top, width, bottom]);
            for y in (top..bottom).step_by(2) {
                for x in (0..width).step_by(2) {
                    let c = linear(colours[(y - top) * width + x]);
                    let cell = &mut cells[row * cols + x / CELL];
                    (0..3).for_each(|k| cell[k] += c[k]);
                }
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
                *v = v.map(|v| v * ((out - 0.98) / 0.04).clamp(0.0, 1.0));
            }
        }
        if crate::state().log_shadow {
            eprintln!("gorky17: clouds: {name} the sky's share made in {:.1} ms", started.elapsed().as_secs_f32() * 1000.0);
        }
        let values = share.iter().flatten().map(|v| (v * 255.0).round() as u8).collect();
        Place { found, share: Share { key, width: cols, height: rows, values } }
    }

    fn params(&self, view: View, seconds: f64, strength: f32, rays: f32, debug: u32) -> Params {
        let (g, size) = (&self.found.ground, self.found.size);
        // Places are counted in the width of a 640-pixel picture at the ground.
        let (walk, unit) = (g.walk(), g.unit());
        let drift = drift(mist::over_ground(mist::WAY, g.pitch.sin()), seconds);
        [
            view.camera[0] as f32, view.camera[1] as f32, view.centre[0], view.centre[1],
            size[0], size[1], drift[0][0], drift[0][1],
            drift[1][0], drift[1][1], MOON[0], MOON[1],
            view.pull(), if walk { 2.0 } else { 1.0 }, strength, 1.0 / unit.max(1e-6),
            g.z0, g.height, g.focal.max(1.0), g.pitch.sin(),
            g.pitch.cos(), g.rise, debug as f32, CELL as f32,
            rays, self.found.step.max(1e-6),
        ]
    }
}

/// How far the shader's two lookups of the pattern have moved at `seconds`, in its periods, for the
/// clouds to go `way` over the ground: back along it, at each lookup's scale and turn
/// (`cloud_thickness`).
fn drift(way: [f32; 2], seconds: f64) -> [[f32; 2]; 2] {
    let [x, y] = way.map(f64::from);
    let first = [SPEEDS[0] * x, SPEEDS[0] * y];
    let second = [SPEEDS[1] * x - ACROSS * y, SPEEDS[1] * y + ACROSS * x];
    let turned = [[0.44 * first[0], 0.44 * first[1]], [0.8 * (0.8 * second[0] - 0.6 * second[1]), 0.8 * (0.6 * second[0] + 0.8 * second[1])]];
    turned.map(|d| d.map(|v| (-v * seconds).rem_euclid(1.0) as f32))
}

fn linear(p: u16) -> [f32; 3] {
    let part = |v: u16, most: f32| (v as f32 / most).powi(2); // near enough to gamma 2.2
    [part(p >> 11, 31.0), part(p >> 5 & 63, 63.0), part(p & 31, 31.0)]
}

/// How much of each cell's light is the sky's, 0 to 1, from the cells' mean linear colours, and
/// how much a cloud there takes from a body as a share of that same light (`BODY`). The
/// neighbours are blended in first, so that a material's texture doesn't pass for light.
fn sky_share(cells: &[[f32; 3]], cols: usize) -> Vec<[f32; 2]> {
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
        return vec![[0.0; 2]; cells.len()];
    }
    let at = ((levels.len() - 1) as f32 * SKY_LEVEL) as usize;
    let sky = *levels.select_nth_unstable_by(at, f32::total_cmp).1;
    soft.iter()
        .map(|c| {
            let l = luminance(c).max(1e-5);
            let warm = ((c[0] - c[2]) / l / WARM).clamp(0.0, 1.0);
            let share = (LEAST + (1.0 - LEAST) * (REACH * sky / l).min(1.0).powf(FALL)) * (1.0 - WARM_LESS * warm);
            let t = ((l / sky - BODY_DARK.0) / (BODY_DARK.1 - BODY_DARK.0)).clamp(0.0, 1.0);
            [share, share * BODY * (BODY_LEAST + (1.0 - BODY_LEAST) * t * t * (3.0 - 2.0 * t))]
        })
        .collect()
}

/// A side of the clouds' pattern, which repeats.
pub const PATTERN: usize = 256;

/// The pattern of the clouds and the mist, `PATTERN` a side, two values of 16 bits a texel: plain
/// noise for the mist's wisps and the rays' streaks, and the clouds' own shapes. Those are `BILLOWS`
/// part round lumps: of noise alone a cloud was a blot with no shape to know it by.
pub fn pattern() -> Vec<u16> {
    let lumps = scaled(&billows());
    let shapes: Vec<f32> = scaled(&noise(5)).iter().zip(lumps).map(|(n, l)| n * (1.0 - BILLOWS) + l * BILLOWS).collect();
    let texels = |values: Vec<f32>| values.into_iter().map(|v| (v * 65535.0) as u16);
    texels(scaled(&noise(5))).zip(texels(ranked(&shapes))).flat_map(|(n, s)| [n, s]).collect()
}

/// A side of the wisps' pattern (`wisps`).
pub const WISPS: usize = PATTERN / 2;

/// The plain noise of `pattern` for the mist's wisps, `WISPS` a side: small enough for the GPU's cache.
/// Its texels are fitted so that what the shader's linear filter makes of them is the whole pattern, as
/// near as it goes: the means of 2 x 2 texels would be three times as far off, and softer.
pub fn wisps(pattern: &[u16]) -> Vec<u16> {
    let whole: Vec<f32> = pattern.iter().step_by(2).map(|&v| v as f32 / 65535.0).collect();
    let means = |of: &[f32]| -> Vec<f32> {
        (0..WISPS * WISPS)
            .map(|i| {
                let j = i / WISPS * 2 * PATTERN + i % WISPS * 2;
                0.25 * (of[j] + of[j + 1] + of[j + PATTERN] + of[j + PATTERN + 1])
            })
            .collect()
    };
    let mut fitted = means(&whole);
    for _ in 0..3 {
        let off: Vec<f32> = doubled(&fitted).iter().zip(&whole).map(|(made, wanted)| wanted - made).collect();
        fitted.iter_mut().zip(means(&off)).for_each(|(v, off)| *v += 1.5 * off);
    }
    fitted.into_iter().map(|v| (v.clamp(0.0, 1.0) * 65535.0) as u16).collect()
}

/// `WISPS` a side made `PATTERN` a side as a linear filter makes it: each texel lies a quarter of the
/// way from the middle of the nearest to that of the next.
fn doubled(values: &[f32]) -> Vec<f32> {
    let near = |v: usize| (v / 2, (v / 2 + if v.is_multiple_of(2) { WISPS - 1 } else { 1 }) % WISPS);
    (0..PATTERN * PATTERN)
        .map(|i| {
            let ((x, beside), (y, beyond)) = (near(i % PATTERN), near(i / PATTERN));
            let row = |y: usize| 0.75 * values[y * WISPS + x] + 0.25 * values[y * WISPS + beside];
            0.75 * row(y) + 0.25 * row(beyond)
        })
        .collect()
}

const BILLOWS: f32 = 0.4;

/// The values spread over 0 to 1.
fn scaled(values: &[f32]) -> Vec<f32> {
    let (low, high) = values.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    values.iter().map(|v| (v - low) / (high - low)).collect()
}

/// The share of the values that each is higher than. So the shader's thicknesses (`CLOUD_EDGE`) say how
/// much of the sky is cloud, whatever the noise happens to be.
fn ranked(values: &[f32]) -> Vec<f32> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_unstable_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut ranks = vec![0.0; values.len()];
    for (rank, &i) in order.iter().enumerate() {
        ranks[i] = rank as f32 / (values.len() - 1) as f32;
    }
    ranks
}

/// A number from 0 to 1 for a point of a lattice.
fn lattice(x: usize, y: usize, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ seed.wrapping_mul(0xc2b2_ae3d);
    h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ h >> 12).wrapping_mul(0x297a_2d39);
    (h ^ h >> 15) as f32 / u32::MAX as f32
}

/// Noise of `sizes` sizes, each half as large and half as strong as the one before.
fn noise(sizes: u32) -> Vec<f32> {
    let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let mut sums = vec![0.0f32; PATTERN * PATTERN];
    for size in 0..sizes {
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
    sums
}

/// Round lumps of three sizes: the nearer a texel to the closest of the points strewn one to a cell,
/// the higher.
fn billows() -> Vec<f32> {
    let mut sums = vec![0.0f32; PATTERN * PATTERN];
    for (seed, cells, strength) in [(11, 8usize, 0.55), (12, 16, 0.3), (13, 32, 0.15)] {
        let wide = (PATTERN / cells) as f32;
        for (i, sum) in sums.iter_mut().enumerate() {
            let (x, y) = ((i % PATTERN) as f32 / wide, (i / PATTERN) as f32 / wide);
            let mut nearest = f32::MAX;
            for dy in 0..3 {
                for dx in 0..3 {
                    // A cell before, this one and the one after, counted from one pattern on.
                    let (cx, cy) = (x as usize + cells + dx - 1, y as usize + cells + dy - 1);
                    let (px, py) = (lattice(cx % cells, cy % cells, seed), lattice(cx % cells, cy % cells, seed + 10));
                    nearest = nearest.min((cx as f32 - cells as f32 + px - x).hypot(cy as f32 - cells as f32 + py - y));
                }
            }
            *sum += (1.0 - nearest.min(1.0)) * strength;
        }
    }
    sums
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wisps_small_pattern_gives_the_whole_ones_values() {
        let pattern = pattern();
        let small: Vec<f32> = wisps(&pattern).into_iter().map(|v| v as f32 / 65535.0).collect();
        let off = doubled(&small).iter().zip(pattern.iter().step_by(2)).map(|(made, &wanted)| (made - wanted as f32 / 65535.0).abs()).fold(0.0, f32::max);
        assert!(off < 0.008, "{off}");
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
        let (dim, white, warm) = (share[25 * 40 + 20][0], share[10 * 40 + 10][0], share[10 * 40 + 30][0]);
        assert!(dim > 0.9 && white < 0.85 && warm < white && warm > 0.3, "{dim} {white} {warm}");
    }

    #[test]
    fn a_cloud_takes_less_from_a_body_and_least_in_painted_darkness() {
        // Dim ground with a nearly black corner.
        let mut cells = vec![[0.02f32, 0.02, 0.022]; 40 * 30];
        for y in 0..12 {
            for x in 0..12 {
                cells[y * 40 + x] = [0.0016; 3];
            }
        }
        let share = sky_share(&cells, 40);
        let ([ground, body], [_, dark]) = (share[25 * 40 + 20], share[4 * 40 + 4]);
        assert!((body / ground - BODY).abs() < 0.01 && (dark / body - BODY_LEAST).abs() < 0.03, "{ground} {body} {dark}");
    }

    #[test]
    fn the_pattern_repeats_without_a_seam() {
        let p: Vec<u16> = pattern().chunks(2).map(|t| t[1]).collect();
        let gap = |a: u16, b: u16| (a as i32 - b as i32).abs();
        let inside = (0..PATTERN * PATTERN).filter(|i| i % PATTERN != 0).map(|i| gap(p[i], p[i - 1])).max();
        let seam = (0..PATTERN).map(|y| gap(p[y * PATTERN], p[y * PATTERN + PATTERN - 1])).max();
        assert!(seam <= inside);
    }

    #[test]
    fn no_location_is_listed_twice() {
        for (i, name) in OUTDOORS.iter().enumerate() {
            assert!(!OUTDOORS[i + 1..].contains(name), "{name}");
        }
        assert!(ROOMS.iter().all(|r| OUTDOORS.contains(&r.0)));
    }
}
