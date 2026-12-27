//! ground_fire.rs: volumetric fire on ground set alight (the Napalm Launcher's 3 × 3 tiles), instead
//! of the flat "flame" sprite on each tile.
//!
//! **The original:** one object of the battle holds which tiles of its grid burn (`BurningGround`),
//! and draws a sprite as tall as a man on each.
//!
//! **Here:** a low, even fire over each burning square, so that the player sees which they are, with
//! taller flames only within the area: the same fluid as a burning body's (fire.rs,
//! fire.metal) of another kind: a floor that burns all over, three tiles each way, that goes on at
//! its other side. That one fluid is laid over all the ground that burns, so its cost does not grow
//! with the tiles; a map of how strongly each of them burns cuts the squares out of it as they are
//! drawn, so that each catches and goes out by itself. This module follows the tiles and says where
//! they lie in the world.
//!
//! When and where there is none, as fire.rs; `--no-volumetric-fire` turns it off too.

use std::cell::RefCell;

use bridge::Flow;
use bridge::battle::{GRID_ORIGIN, GRID_X_AXIS, GRID_Y_AXIS};
use bridge::effects::{BURNING_GROUND_SIDE, BurningGround};
use bridge::models::WORLD_TRANSFORM;

use crate::render::fire::{Burn, Frame, Fuel, METRES_TALL, Pace, STEP, Vector, Ways, length, times, wanted};
use crate::render::shadows::map::{point_values, transform_values};

/// The tiles a side of the map of what burns, the battle's grid (fire.metal, `FIRE_FIELD`), and all of them.
pub const SIDE: usize = BURNING_GROUND_SIDE as usize;
pub const TILES: usize = SIDE * SIDE;
/// The tiles a side of the fluid's box (fire.metal, `FIRE_ACROSS`).
pub const ACROSS: usize = 3;
/// The ground's among the fires' numbers (`Burn::number`).
pub const NUMBER: u64 = 0;
/// How far beyond the burning tiles their light is drawn, in tiles.
pub const BEYOND: f32 = 1.5;
/// How far the flames may reach beyond them as they fade at their sides (fire.metal, `fire_map`).
const EDGE: f32 = 0.15;
/// How many tiles are as long as a man is tall.
const TILES_TALL: f32 = 2.0;
/// How long a tile takes to catch and to go out, in seconds.
const CATCHES: f32 = 0.5;
const GOES_OUT: f32 = 2.0;

struct State {
    /// How strongly each tile burns, 0 to 1, and which the game has burning.
    strength: Box<[f32; TILES]>,
    burning: Box<[bool; TILES]>,
    /// The game drew its burning ground since the last frame.
    asked: bool,
    /// The renderer's last pass was done: without one the game's sprites are drawn.
    passed: bool,
    pace: Option<Pace>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State { strength: Box::new([0.0; TILES]), burning: Box::new([false; TILES]), asked: false, passed: false, pace: None });
}

pub fn new_location() {
    STATE.with_borrow_mut(|s| {
        s.strength.fill(0.0);
        s.burning.fill(false);
        s.pace = None;
    });
}

/// Hook on `burning_ground_draw`: which tiles burn, and none of the game's sprites on them.
pub fn draw(ground: BurningGround) -> Flow<()> {
    if !wanted() {
        return Flow::RunOriginal;
    }
    STATE.with_borrow_mut(|s| {
        s.asked = true;
        for (i, burns) in s.burning.iter_mut().enumerate() {
            *burns = ground.cell(i as u32).get() != 0;
        }
        if s.passed { Flow::Done(()) } else { Flow::RunOriginal }
    })
}

/// The renderer's pass was done, or could not be.
pub fn passed(done: bool) {
    STATE.with_borrow_mut(|s| s.passed = done);
}

/// The burning tiles' first and last, across and away.
fn bounds(strength: &[f32; TILES]) -> Option<[[usize; 2]; 2]> {
    let burning = || (0..TILES).filter(|&i| strength[i] > 0.0).map(|i| [i % SIDE, i / SIDE]);
    let first = burning().next()?;
    Some(burning().fold([first, first], |[a, b], t| [[a[0].min(t[0]), a[1].min(t[1])], [b[0].max(t[0]), b[1].max(t[1])]]))
}

/// The ground's fire of this frame (from fire.rs, `pass`), `gone` seconds after the last; none where nothing burns.
pub fn burn(now: f64, gone: f32, ways: &Ways) -> Option<Burn> {
    STATE.with_borrow_mut(|s| {
        let asked = std::mem::take(&mut s.asked);
        for (strength, &burns) in s.strength.iter_mut().zip(s.burning.iter()) {
            *strength = if burns && asked { (*strength + gone / CATCHES).min(1.0) } else { (*strength - gone / GOES_OUT).max(0.0) };
        }
        let Some([first, last]) = bounds(&s.strength) else {
            s.pace = None;
            return None;
        };
        let new = s.pace.is_none();
        let grid = crate::state().fire_quality.ground();
        // A tile's sides and the grid's first corner in the world, y up.
        let (matrix, translation) = transform_values(WORLD_TRANSFORM);
        let [across, away] = [GRID_X_AXIS, GRID_Y_AXIS].map(|axis| times(&matrix, point_values(axis)));
        let corner = times(&matrix, point_values(GRID_ORIGIN));
        let corner: Vector = std::array::from_fn(|k| corner[k] + translation[k]);
        let tile = 0.5 * (length(across) + length(away));
        // The cells in a tile.
        let cells = grid.low[0] as f32 / ACROSS as f32;
        let frame = Frame { corner, sides: [across.map(|v| v / cells), [0.0, tile / cells, 0.0], away.map(|v| v / cells)] };
        // In whole blocks of two cells, within the map.
        let from = |t: usize| ((t as f32 - EDGE).max(0.0) * cells / 2.0).floor() * 2.0;
        let to = |t: usize| ((t as f32 + 1.0 + EDGE).min(SIDE as f32) * cells / 2.0).ceil() * 2.0;
        let mut tiles = Box::new([0; TILES]);
        tiles.iter_mut().zip(s.strength.iter()).for_each(|(t, v)| *t = (v * 255.0) as u8);
        let mut burn = Burn {
            number: NUMBER,
            grid,
            new,
            steps: 0,
            step: STEP,
            metre: TILES_TALL * cells / METRES_TALL,
            time: (now % 600.0) as f32,
            seed: 0.0,
            strength: 1.0,
            origin: [0.0; 3],
            shift: [0; 3],
            fuel: Fuel::Ground(tiles),
            frame,
            seen: [[from(first[0]), 0.0, from(first[1])], [to(last[0]), grid.low[1] as f32, to(last[1])]],
        };
        let steps = s.pace.get_or_insert_with(|| Pace::new(true)).steps(gone);
        // Off the screen the fluid rests; the tiles go on.
        burn.steps = if burn.reach(ways).is_none() { 0 } else if new { steps.max(1) } else { steps };
        for i in (0..TILES).filter(|&i| s.strength[i] > 0.0) {
            // Its glow for the ground mist, a little over the tile's middle.
            let (x, y) = ((i % SIDE) as f32 + 0.5, (i / SIDE) as f32 + 0.5);
            let at = |right: f32| ways.screen(frame.world([(x + right) * cells, 0.3 * cells, y * cells]));
            if let (Some(a), Some(b)) = (at(-0.4), at(0.4)) {
                let flicker = 0.85 + 0.15 * ((now * 11.0 + x as f64 * 2.1).sin() * (now * 6.3 + y as f64 * 1.7).cos()) as f32;
                crate::render::lights::glow([0.5 * (a[0] + b[0]), a[1]], a[2], (a[0] - b[0]).abs(), [1.0, 0.45, 0.13].map(|c| 0.045 * c * s.strength[i] * flicker));
            }
        }
        Some(burn)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_burns_is_bounded_by_its_tiles() {
        let mut strength = [0.0; TILES];
        assert_eq!(bounds(&strength), None);
        for (x, y) in [(4, 22), (6, 22), (5, 24)] {
            strength[y * SIDE + x] = 0.5;
        }
        assert_eq!(bounds(&strength), Some([[4, 22], [6, 24]]));
    }
}
