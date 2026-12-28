//! dust.rs: specks of dust afloat in the small rooms (Direct3D on Metal only). The original's air
//! is empty.
//!
//! **How** (`Runtime/Dust.md`): each speck has its own place in the room (`dust/specks.rs`), which
//! the game's own camera takes to the screen, so it passes behind a pillar or a character as it
//! should and is the smaller the further off it is. The air carries it (`dust/air.rs`): a fluid
//! over the room's floor, stirred by those who walk and going around the scenery. A speck shows
//! by the light of what is painted where it is seen, which this module takes once per map from the
//! painting (`Light`).
//!
//! **Which locations:** nothing in the game's data says what a small room is, so `ROOMS` lists
//! them. A location has dust or the ground mist (mist.rs), never both.

mod air;
mod specks;

use std::cell::RefCell;
use std::collections::HashMap;

use bridge::models::{PERSPECTIVE, PERSPECTIVE_SCALE, VIEW_TRANSFORM};
use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION};
use bridge::renderer::{PROJECTION_HEIGHT, PROJECTION_WIDTH};
use bridge::world::WorldObject;

use self::air::Air;
use self::specks::{Camera, Room, Specks};
use crate::render::background_plane::{map_for_light, map_part, scenery_depth};
use crate::render::mist::{blur, linear};
use crate::render::shadows::map::SCREEN_DEPTH;
use crate::render::shadows::penumbra;
use crate::render::zoom::View;

pub use self::specks::Drawn;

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
/// Game pixels between the points of the scenery asked for what stands in the room; what counts:
/// points this high over the floor (body heights), so many in a cell of the air. Asked again once
/// the view has moved on by so many pixels.
const EVERY: usize = 4;
const STANDS: [f32; 2] = [0.25, 0.9];
const POINTS: u32 = 3;
const MOVED_ON: i32 = 40;
/// A body's height on the screen, game pixels, until one is seen.
const TALL: f32 = 130.0;

/// The shader's `Dust`, in its order.
pub type Params = [f32; 12];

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
    /// The floor's height and a body's, in the room's units, and whether a body gave them.
    measured: Option<(f32, f32, bool)>,
    /// How deep the walkers are seen.
    sharp: Option<f32>,
    specks: Specks,
    air: Option<Air<WorldObject>>,
    /// Where the view and the floor were when the scenery was last asked for what stands in the room.
    looked: Option<([i32; 2], f32)>,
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

/// The game's camera now; None with the walking maps' flat one.
fn camera() -> Option<Camera> {
    if !PERSPECTIVE.get() {
        return None;
    }
    let (m, t) = (VIEW_TRANSFORM.matrix().values(), VIEW_TRANSFORM.translation().coordinates().map(|v| v.get()));
    Camera::new(m, t, PERSPECTIVE_SCALE.get(), [PROJECTION_WIDTH.get() as f32, PROJECTION_HEIGHT.get() as f32])
}

/// The frame's dust, after the 3D scene's bodies, their shadows and the light on them
/// (render/shadows/penumbra.rs, `upload`), under the interface.
pub fn pass() {
    if !here() {
        return;
    }
    let s = crate::state();
    let Some((target, Some(depths))) = s.ddraw.target_and_depth() else { return };
    let Some((key, width, height)) = map_for_light() else { return };
    let Some(camera) = camera() else { return };
    let seconds = s.frame_time().as_secs_f64();
    let strength = (s.floating_dust_strength * STRENGTH).min(MOST);
    let log = s.log_shadow;
    let view = View::now();
    // The part of the frame that shows the map.
    let (first, last) = (view.screen_point([0.0; 2]), view.screen_point([width as f32, height as f32]));
    let shown = [first[0].max(0.0), first[1].max(0.0), last[0].min(2.0 * view.centre[0]), last[1].min(480.0)];
    if shown[2] - shown[0] < 32.0 || shown[3] - shown[1] < 32.0 {
        return;
    }
    let scenery = |at: [f32; 2]| match scenery_depth(&depths, at[0] as u32, at[1] as u32) {
        u16::MAX => None,
        z => Some(z as f32 / 65535.0 / SCREEN_DEPTH),
    };
    let bodies: Vec<(WorldObject, [[f32; 3]; 2])> = penumbra::bodies().into_iter().map(|(who, b)| (who, b.map(|p| camera.room(p)))).collect();
    let drawn = STATE.with_borrow_mut(|state| {
        let started = std::time::Instant::now();
        if state.light.as_ref().is_none_or(|l| l.key != key) {
            state.light = Some(light(key, width, height));
        }
        state.measure(&camera, shown, &scenery, &bodies);
        let (floor, tall, _) = state.measured?;
        let deep = bodies.iter().map(|b| camera.screen(b.1[0]).1).fold(f32::MAX, f32::min);
        // The eye follows who walks nearest, over a moment.
        let sharp = match state.sharp {
            _ if bodies.is_empty() => state.sharp.or_else(|| scenery([0.5 * (shown[0] + shown[2]), 0.5 * (shown[1] + shown[3])]))?,
            Some(was) => was + (deep - was) * 0.05,
            None => deep,
        };
        state.sharp = Some(sharp);
        let cell = tall * air::CELL;
        let air = state.air.get_or_insert_with(Air::new);
        if state.looked.is_none_or(|(at, level)| (0..2).any(|k| (at[k] - view.camera[k]).abs() > MOVED_ON) || (floor - level).abs() > STANDS[0] * tall) {
            if state.looked.is_some_and(|(_, level)| (floor - level).abs() > STANDS[0] * tall) {
                // Another floor (the elevator goes down): other things stand on it.
                air.clear();
            }
            state.looked = Some((view.camera, floor));
            let walls = walls(&camera, shown, &scenery, floor, tall);
            if log {
                eprintln!("gorky17: dust: floor {floor:.2}, a body {tall:.3} tall, scenery in {} cells of the air, looked in {:.1} ms", walls.len(), started.elapsed().as_secs_f32() * 1000.0);
            }
            air.stand(walls);
        }
        let here: Vec<_> = bodies.iter().map(|&(who, [feet, _])| (who, [feet[0] / cell, feet[2] / cell])).collect();
        air.frame(seconds, &here);
        let room = Room { camera, shown, floor, tall, sharp, scenery: &scenery };
        let drawn = state.specks.frame(seconds, &room, air);
        if log {
            eprintln!("gorky17: dust: {} specks and the air in {:.3} ms", drawn.len(), started.elapsed().as_secs_f32() * 1000.0);
        }
        Some(drawn)
    });
    let (Some(drawn), Some(m)) = (drawn, s.ddraw.metal.as_mut()) else { return };
    STATE.with_borrow(|state| {
        let Some(light) = &state.light else { return };
        let params: Params = [
            view.camera[0] as f32, view.camera[1] as f32, view.centre[0], view.centre[1],
            width as f32, height as f32, view.pull(), CELL as f32,
            strength * light.bright, SCREEN_DEPTH, 0.0, 0.0,
        ];
        m.dust_pass(target, Some(depths), &params, light, &drawn);
    });
}

impl State {
    /// The floor's height, where the walkers' feet are, and a body's, by the tallest character seen
    /// here (who bends down is less); before one is seen as good as the scenery tells.
    fn measure(&mut self, camera: &Camera, shown: [f32; 4], scenery: &dyn Fn([f32; 2]) -> Option<f32>, bodies: &[(WorldObject, [[f32; 3]; 2])]) {
        let tallest = bodies.iter().map(|b| (b.1[0][1], b.1[1][1] - b.1[0][1])).max_by(|a, b| a.1.total_cmp(&b.1)).filter(|b| b.1 > 0.0);
        match (self.measured, tallest) {
            (Some((_, tall, true)), Some((floor, now))) if now < 1.05 * tall => {
                self.measured = Some((floor, tall, true));
                return;
            }
            (Some(_), None) => return,
            (_, Some((floor, tall))) => self.measured = Some((floor, tall, true)),
            (None, None) => {
                let mut seen: Vec<(f32, f32)> = points(shown).filter_map(|at| scenery(at).map(|z| (camera.seen(at, z)[1], z))).collect();
                if seen.is_empty() {
                    return;
                }
                let few = seen.len() / 20;
                let floor = seen.select_nth_unstable_by(few, |a, b| a.0.total_cmp(&b.0)).1.0;
                let middle = [0.5 * (shown[0] + shown[2]), 0.5 * (shown[1] + shown[3])];
                let depth = scenery(middle).unwrap_or(0.5);
                let tall = camera.seen([middle[0], middle[1] - TALL], depth)[1] - camera.seen(middle, depth)[1];
                self.measured = Some((floor, tall.abs().max(1e-4), false));
            }
        }
        // The air's cells are of another size now.
        (self.air, self.looked) = (None, None);
    }
}

/// The points of the picture the scenery is asked at.
fn points([x0, y0, x1, y1]: [f32; 4]) -> impl Iterator<Item = [f32; 2]> {
    (y0 as usize..y1 as usize).step_by(EVERY).flat_map(move |y| (x0 as usize..x1 as usize).step_by(EVERY).map(move |x| [x as f32 + 0.5, y as f32 + 0.5]))
}

/// The cells of the air that the scenery stands in, as far as the picture shows it: those with a
/// few points at the height of a body.
fn walls(camera: &Camera, shown: [f32; 4], scenery: &dyn Fn([f32; 2]) -> Option<f32>, floor: f32, tall: f32) -> Vec<[i32; 2]> {
    let cell = tall * air::CELL;
    let mut found: HashMap<[i32; 2], u32> = HashMap::new();
    for at in points(shown) {
        let Some(depth) = scenery(at) else { continue };
        let [x, y, z] = camera.seen(at, depth);
        if (STANDS[0]..STANDS[1]).contains(&((y - floor) / tall)) {
            *found.entry([(x / cell).floor() as i32, (z / cell).floor() as i32]).or_default() += 1;
        }
    }
    let mut cells: Vec<_> = found.into_iter().filter(|f| f.1 >= POINTS).map(|f| f.0).collect();
    cells.sort_unstable();
    cells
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
    fn a_crate_stands_in_the_air_and_the_floor_does_not() {
        // The castle's camera over its floor, with a crate half a body high before the middle.
        let camera = Camera::new([0.1535, 0.0, 0.0478, 0.0155, 0.2089, -0.0497, -0.0280, 0.0144, 0.0900], [-0.212, 0.052, -0.540], -1.0, [640.0, 480.0]).unwrap();
        let (floor, tall, shown) = (-0.86, 0.9, [0.0, 200.0, 640.0, 430.0]);
        // Along the way of sight until it meets the floor or the crate.
        let scenery = |at: [f32; 2]| {
            (1..4000).map(|i| i as f32 * 2.5e-4).find(|&d| {
                let [x, y, z] = camera.seen(at, d);
                y <= floor || (y <= floor + 0.5 * tall && (0.2..0.8).contains(&x) && (1.6..2.2).contains(&z))
            })
        };
        let cells = walls(&camera, shown, &scenery, floor, tall);
        let cell = tall * air::CELL;
        assert!(cells.len() > 8, "{}", cells.len());
        assert!(cells.iter().all(|c| (0.1..0.9).contains(&(c[0] as f32 * cell)) && (1.5..2.3).contains(&(c[1] as f32 * cell))), "{cells:?}");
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
