//! dust.rs: specks of dust afloat in the small rooms (Direct3D on Metal only). The original's air
//! is empty.
//!
//! **How** (`Runtime/Dust.md`): a small square for each speck, drawn over the location's picture
//! after its bodies and their shadows (the shader's `vertex_dust`). The specks are not kept
//! anywhere: each is worked out anew from the time and its cell of a grid that lies on the map,
//! so they stay in the room as the camera goes. A speck shows by the light of the place it floats over, which this module
//! takes once per map from the painting (`Light`). Who walks through the room stirs the air: the
//! shader moves the specks out of each walker's way by how fast it has been going (`Walker`).
//!
//! **Which locations:** nothing in the game's data says what a small room is, so `ROOMS` lists
//! them. A location has dust or the ground mist (mist.rs), never both.

use std::cell::RefCell;
use std::collections::HashMap;

use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};
use bridge::world::WorldObject;

use crate::render::background_plane::{map_for_light, map_part};
use crate::render::mist::{blur, linear};
use crate::render::zoom::View;

/// The small rooms with no battle in them (their backgrounds' names), most of them entered by one
/// character alone.
pub const ROOMS: &[&str] = &[
    "01_port_castle",
    "01_port_citadel",
    "01_port_store",
    "01_port_tunnel",
    "01_port_worker",
    "04_city_elevator",
    "04_city_entrance",
    "04_city_factory",
    "04_city_garage",
    "04_city_shop",
    "04_city_tenement",
];

/// How bright a speck is in the room's full light at `floating-dust-strength` 1 (a share of
/// white, added to the picture), and the most at any strength.
const STRENGTH: f32 = 0.5;
const MOST: f32 = 1.0;
/// Map pixels a side of a cell of the light, and how far it is blurred, in cells: a speck takes
/// the light of the room around it, not of the one thing painted under it.
const CELL: usize = 8;
const BLUR: usize = 2;
/// The place in the brightnesses of a map's cells (black left out) taken as the room's full
/// light: every room, dim or bright, has specks in its lightest parts.
const FULL_LEVEL: f32 = 0.9;
const BLACK: f32 = 0.0015;
/// A room whose full light is under this (linear) has fainter specks, down to `DIM` of their
/// brightness: as bright as a lit room's they glowed in the dark.
const LIT_ROOM: f32 = 0.08;
const DIM: f32 = 0.6;
/// The time the shader counts in starts anew after this many seconds: single floats hold it finely
/// enough until then.
const TIME_WRAPS: f64 = 4096.0;

/// How many walkers stir the dust at once (the shader's `walkers`).
const WALKERS: usize = 4;
/// The pace (map pixels a second) at which a walker stirs the air fully, and how long the air
/// takes to follow: quick to rise, slow to calm.
const PACE: f32 = 45.0;
const RISES: f32 = 0.35;
const CALMS: f32 = 2.5;
/// A step longer than this in a frame is a jump to another place, not a walk.
const JUMP: f32 = 40.0;

/// The shader's `Dust`, in its order.
pub type Params = [f32; 12 + 4 * WALKERS + 4 * SIDES.len()];

/// A cell's side in each of the specks' three grids, map pixels: two of fine specks, and one of
/// few large, soft ones.
const SIDES: [f32; 3] = [17.0, 26.0, 44.0];
/// The furthest the air is moved, map pixels (the shader's `DUST_REACH`): the grids' cells that
/// far around the view have their specks drawn too.
const REACH: f32 = 40.0;

/// The cells across and down of a grid with cells of `side` that cover a view `wide` game pixels
/// across (never more of the map than that: the zoom only enlarges) and `REACH` around it.
fn cells(side: f32, wide: f32) -> [usize; 2] {
    [wide, 480.0].map(|v| ((v + 2.0 * REACH) / side).ceil() as usize + 1)
}

/// Someone in the room: where the feet were (map pixels) and when, and how much the air around
/// is stirred, 0 to 1.
#[derive(Clone, Copy)]
struct Walker {
    at: [f32; 2],
    seen: f64,
    stir: f32,
}

impl Walker {
    /// The walker is at `at` at `seconds`: the stir follows its pace.
    fn moved(&mut self, at: [f32; 2], seconds: f64) {
        let dt = (seconds - self.seen) as f32;
        if dt <= 0.0 {
            return;
        }
        let step = (at[0] - self.at[0]).hypot(at[1] - self.at[1]);
        // After a jump or a long gap (another screen was shown) the air is as it was left.
        let pace = if step > JUMP || dt > 0.5 { 0.0 } else { (step / dt / PACE).min(1.0) };
        let takes = if pace > self.stir { RISES } else { CALMS };
        self.stir += (pace - self.stir) * (1.0 - (-dt / takes).exp());
        (self.at, self.seen) = (at, seconds);
    }
}

/// A room's light for the GPU: named by the map's key, four bytes a cell (the light's colour as a
/// share of the room's full light, its square root).
pub struct Light {
    pub key: u64,
    pub width: usize,
    pub height: usize,
    pub values: Vec<u8>,
    /// How bright the specks are in the room's full light, `DIM` to 1.
    pub bright: f32,
}

#[derive(Default)]
struct State {
    /// Whether the background loaded now is one of `ROOMS`.
    room: bool,
    light: Option<Light>,
    walkers: HashMap<WorldObject, Walker>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// A location's background was loaded (background_plane.rs).
pub fn background_loaded(name: &[u8]) {
    let room = ROOMS.iter().any(|n| n.as_bytes().eq_ignore_ascii_case(name));
    STATE.with_borrow_mut(|s| *s = State { room, ..State::default() });
}

/// Whether there is dust here at all.
pub fn here() -> bool {
    let s = crate::state();
    s.floating_dust && s.direct3d && CURRENT_SCREEN.get() == SCREEN_LOCATION && STATE.with_borrow(|s| s.room)
}

/// The frame's dust, after the 3D scene's bodies, their shadows and the light on them
/// (render/shadows/penumbra.rs, `upload`), under the interface.
pub fn pass() {
    if !here() {
        return;
    }
    let s = crate::state();
    let Some((target, depth)) = s.ddraw.target_and_depth() else { return };
    let Some((key, width, height)) = map_for_light() else { return };
    let seconds = s.clock.now().as_secs_f64();
    let strength = (s.floating_dust_strength * STRENGTH).min(MOST);
    let log = s.log_shadow;
    let standing = crate::render::shadows::penumbra::standing();
    let Some(m) = s.ddraw.metal.as_mut() else { return };
    STATE.with_borrow_mut(|state| {
        if state.light.as_ref().is_none_or(|l| l.key != key) {
            let started = std::time::Instant::now();
            state.light = Some(light(key, width, height));
            if log {
                eprintln!("gorky17: dust: the room's light made in {:.1} ms", started.elapsed().as_secs_f32() * 1000.0);
            }
        }
        let light = state.light.as_ref().expect("made above");
        let view = View::now();
        // Who is here now, the most stirring first; who left is forgotten.
        let mut here: Vec<Walker> = standing
            .iter()
            .map(|&(who, at, _)| {
                let at = view.map_point(at);
                let walker = state.walkers.entry(who).or_insert(Walker { at, seen: seconds, stir: 0.0 });
                walker.moved(at, seconds);
                *walker
            })
            .collect();
        state.walkers.retain(|_, w| w.seen == seconds);
        here.sort_by(|a, b| b.stir.total_cmp(&a.stir));
        here.truncate(WALKERS);
        let mut params: Params = [0.0; 12 + 4 * WALKERS + 4 * SIDES.len()];
        params[..12].copy_from_slice(&[
            view.camera[0] as f32, view.camera[1] as f32, view.centre[0], view.centre[1],
            width as f32, height as f32, view.pull(), CELL as f32,
            (seconds % TIME_WRAPS) as f32, strength * light.bright, here.len() as f32, 0.0,
        ]);
        for (i, w) in here.iter().enumerate() {
            params[12 + 4 * i..16 + 4 * i].copy_from_slice(&[w.at[0], w.at[1], w.stir, 0.0]);
        }
        let mut specks = 0;
        for (i, side) in SIDES.into_iter().enumerate() {
            let [across, down] = cells(side, 2.0 * view.centre[0]);
            let from = 12 + 4 * WALKERS + 4 * i;
            params[from..from + 4].copy_from_slice(&[across as f32, down as f32, specks as f32, side]);
            specks += across * down;
        }
        m.dust_pass(target, depth, &params, light, specks);
    });
}

/// The light of the map the game holds: each cell's mean colour, blurred, as a share of the
/// room's full light.
fn light(key: u64, width: usize, height: usize) -> Light {
    let (cols, rows) = (width.div_ceil(CELL), height.div_ceil(CELL));
    let mut cells = vec![[0.0f32; 3]; cols * rows];
    // A strip of cells at a time, every other pixel each way.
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
    let (values, full) = shares(cells, cols);
    Light { key, width: cols, height: rows, values, bright: (full / LIT_ROOM).powf(0.25).clamp(DIM, 1.0) }
}

/// The cells' colours blurred and as shares of the room's full light, four bytes each, and that
/// full light.
fn shares(mut cells: Vec<[f32; 3]>, cols: usize) -> (Vec<u8>, f32) {
    blur(&mut cells, cols, BLUR);
    let luminance = |c: &[f32; 3]| 0.21 * c[0] + 0.72 * c[1] + 0.07 * c[2];
    let mut levels: Vec<f32> = cells.iter().map(luminance).filter(|&l| l > BLACK).collect();
    let full = match levels.len() {
        0 => 1.0,
        n => *levels.select_nth_unstable_by(((n - 1) as f32 * FULL_LEVEL) as usize, f32::total_cmp).1,
    };
    let byte = |v: f32| ((v / full).min(1.0).sqrt() * 255.0).round() as u8;
    (cells.iter().flat_map(|c| [byte(c[0]), byte(c[1]), byte(c[2]), 255]).collect(), full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dim_room_has_specks_in_its_lightest_part() {
        // A dark room with one pool of weak, warm light.
        let mut cells = vec![[0.004f32, 0.004, 0.005]; 40 * 30];
        for y in 8..20 {
            for x in 8..24 {
                cells[y * 40 + x] = [0.06, 0.04, 0.02];
            }
        }
        let (values, full) = shares(cells, 40);
        let (pool, dark) = (&values[(14 * 40 + 16) * 4..][..3], &values[(27 * 40 + 36) * 4..][..3]);
        assert!(pool[0] == 255 && pool[0] > pool[2] && dark[0] < 128 && full < LIT_ROOM, "{pool:?} {dark:?} {full}");
    }

    #[test]
    fn a_walk_stirs_the_air_at_once_and_it_calms_slowly() {
        let mut w = Walker { at: [100.0, 100.0], seen: 0.0, stir: 0.0 };
        // A second's walk at the full pace, 30 frames a second.
        for i in 1..=30 {
            w.moved([100.0 + PACE * i as f32 / 30.0, 100.0], i as f64 / 30.0);
        }
        let walking = w.stir;
        // Standing a second, then a jump elsewhere: neither stirs.
        for i in 31..=60 {
            w.moved(w.at, i as f64 / 30.0);
        }
        let stood = w.stir;
        w.moved([900.0, 500.0], 61.0 / 30.0);
        assert!(walking > 0.9 && stood > 0.5 && stood < walking && w.stir < stood, "{walking} {stood} {}", w.stir);
        // The same time twice (a frame drawn again) changes nothing.
        let before = w.stir;
        w.moved([950.0, 500.0], 61.0 / 30.0);
        assert_eq!(w.stir, before);
    }

    #[test]
    fn the_cells_cover_the_view_and_the_airs_reach_wherever_the_grid_lies() {
        for side in SIDES {
            let [across, down] = cells(side, 640.0);
            // The first cell starts up to a side before the view's corner less the reach.
            assert!((across as f32 - 1.0) * side >= 640.0 + 2.0 * REACH && (down as f32 - 1.0) * side >= 480.0 + 2.0 * REACH);
        }
    }

    #[test]
    fn a_black_map_gives_no_light() {
        assert!(shares(vec![[0.0; 3]; 16], 4).0.chunks(4).all(|c| c[..3] == [0, 0, 0]));
    }

    #[test]
    fn no_room_is_listed_twice() {
        for (i, name) in ROOMS.iter().enumerate() {
            assert!(!ROOMS[i + 1..].contains(name), "{name}");
        }
    }
}
