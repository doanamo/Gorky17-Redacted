//! scorch.rs: the marks explosions burn into the ground, which fade over twenty seconds
//! (Direct3D on Metal only). The original's explosions leave none.
//!
//! **How:** rockets, grenades, time bombs and barrels all show the "explosion1" sprite
//! (`Runtime/Fire.md`, "Explosions"). Where one is first drawn, the ground under it gets a mark:
//! its place in the location (ground.rs) and the height of what is painted there. The marks are
//! drawn over the painted scenery before anything stands on it (background_plane.rs), so
//! characters, barrels and the game's shadows cover them, and only where the scenery's depth says
//! it lies at the mark's height: not on a crate, a wall or a lower floor beside it.
//!
//! In battles only, as the explosions; not in the original's looks; `--no-scorch-marks` turns it off.

use std::cell::RefCell;

use bridge::GameStr;
use bridge::battle::BATTLE_RUNNING;
use bridge::effects::SpriteEffect;

use crate::game::battle::unit_cards::{grid_on_map, world_to_grid};
use crate::render::background_plane::map_part;
use crate::render::ground::{self, Found, Ground};
use crate::render::renderer::{Mem, Renderer};
use crate::render::zoom::View;

/// How long a mark is seen, and how soon it is there, in seconds.
const LASTS: f32 = 20.0;
const COMES: f32 = 0.15;
/// How far its longest streaks reach, in tiles (a blast hits the squares next to it).
const REACH: f32 = 1.9;
/// How far over or under its ground it still lies, in tiles (about half a man's height each): whole
/// up to the first, gone from the second on; and the same at least, in the depth picture's steps.
const LIES: [f32; 2] = [0.2, 0.45];
const LIES_STEPS: [f32; 2] = [1.5, 3.0];
/// The furthest the painted ground is taken to lie off the location's, in tiles: past it something
/// that stands before the place is seen there.
const OFF_GROUND: f32 = 0.5;
/// The most marks at once; the oldest goes for a new one.
const MOST: usize = 24;

/// A mark, in the location's places on its own ground.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    /// The map it is on (`Found::key`) and that map's size.
    key: u64,
    pub size: [f32; 2],
    /// The location's ground at the height of the mark.
    pub ground: Ground,
    pub middle: [f32; 2],
    pub reach: f32,
    /// How far over or under its ground it still lies: whole up to the first, gone from the second.
    pub lies: [f32; 2],
    pub seed: f32,
    age: f32,
}

impl Mark {
    /// How dark it is now, 0 to 1: it goes slowly at first, as an explosion's smoke hides it for some seconds.
    pub fn strength(&self) -> f32 {
        (self.age / COMES).min(1.0) * (1.0 - (self.age / LASTS).powf(1.5)).max(0.0)
    }

    /// The map's part it may lie on: left, top, right, bottom.
    pub fn bounds(&self) -> [f32; 4] {
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for i in 0..16 {
            // Corners of a shape with 16 sides around it.
            let (sin, cos) = (i as f32 * std::f32::consts::TAU / 16.0).sin_cos();
            let r = self.reach * 1.03;
            let [x, y] = self.ground.below(self.size, [self.middle[0] + r * cos, self.middle[1] + r * sin]);
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
        b
    }
}

#[derive(Default)]
struct State {
    /// Explosions made and not yet drawn.
    coming: Vec<SpriteEffect>,
    marks: Vec<Mark>,
    made: u32,
    last: Option<f64>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn wanted() -> bool {
    let s = crate::state();
    s.scorch_marks && s.direct3d
}

/// A location was loaded (depth_calibration.rs).
pub fn new_location() {
    STATE.with_borrow_mut(|s| *s = State::default());
}

/// Hook on `sprite_effect_init`, after it.
pub fn made(sprite: SpriteEffect, name: GameStr) {
    STATE.with_borrow_mut(|s| {
        // A new sprite may lie where an old one did.
        s.coming.retain(|c| *c != sprite);
        if wanted() && name.eq_ignore_ascii_case(b"explosion1") {
            s.coming.push(sprite);
        }
    });
}

/// Hook on `sprite_particle_draw`, before it: an explosion's first draw makes its mark.
pub fn drawn(sprite: SpriteEffect) {
    STATE.with_borrow_mut(|s| {
        let Some(i) = s.coming.iter().position(|c| *c == sprite) else { return };
        s.coming.swap_remove(i);
        s.add(world_to_grid(sprite.position().coordinates().map(|v| v.get())));
    });
}

/// A mark in the middle of the battle's tile `x`, `y` (testing/save_repair.rs, `scorch`); false if it can't be.
pub fn test_mark(x: i32, y: i32) -> bool {
    STATE.with_borrow_mut(|s| s.add((x as f64 + 0.5, y as f64 + 0.5)))
}

impl State {
    /// The mark of an explosion over the place `at` on the battle's grid, in tiles; false if it can't be placed.
    fn add(&mut self, at: (f64, f64)) -> bool {
        let Some(mark) = mark(at, self.made) else { return false };
        self.made += 1;
        if self.marks.len() >= MOST {
            self.marks.remove(0);
        }
        self.marks.push(mark);
        true
    }
}

/// The painted ground at a place of the battle's grid.
pub struct Painted {
    pub found: Found,
    /// The map point there, and how long a tile is in the units of the location's ground.
    pub middle: [f32; 2],
    pub tile: f32,
    /// How high what is painted there lies over the location's ground (0 where something tall hides it).
    pub up: f32,
}

/// What is painted at the place `x`, `y` of the battle's grid (in tiles).
pub fn painted_ground((x, y): (f64, f64)) -> Option<Painted> {
    let found = ground::now()?;
    let middle = grid_on_map(x, y)?;
    // A tile further each way.
    let tiles = [grid_on_map(x + 1.0, y), grid_on_map(x, y + 1.0)];
    let place = |ground: &Ground, m: [f32; 2]| ground.on_ground(found.size, m);
    let from = place(&found.ground, middle);
    let across = |to: [f32; 2]| (to[0] - from[0]).hypot(to[1] - from[1]);
    let tile = 0.5 * (across(place(&found.ground, tiles[0]?)) + across(place(&found.ground, tiles[1]?)));
    if !(tile.is_finite() && tile > 1e-9) {
        return None;
    }
    let up = painted_height(&found, middle, tile).filter(|up| up.abs() < OFF_GROUND * tile).unwrap_or(0.0);
    Some(Painted { found, middle, tile, up })
}

fn mark(at: (f64, f64), number: u32) -> Option<Mark> {
    if BATTLE_RUNNING.get() == 0 {
        return None;
    }
    let Painted { found, middle, tile, up } = painted_ground(at)?;
    let ground = found.ground.raised(up);
    let step = found.ground.step_up(found.step);
    let mark = Mark {
        key: found.key,
        size: found.size,
        ground,
        middle: ground.on_ground(found.size, middle),
        reach: REACH * tile,
        lies: std::array::from_fn(|k| (LIES[k] * tile).max(LIES_STEPS[k] * step)),
        seed: (number % 97) as f32 + 1.0,
        age: 0.0,
    };
    if crate::state().log_fire {
        eprintln!("gorky17: scorch: at map {middle:?}, a tile {tile:.5}, the ground {up:.5} up, a depth step {step:.5}, bounds {:?}", mark.bounds());
    }
    Some(mark)
}

/// How high what is painted around map point `at` lies over the location's ground: the middle
/// one of its points within about half a tile. None off the map.
fn painted_height(found: &Found, at: [f32; 2], tile: f32) -> Option<f32> {
    let [width, height] = found.size;
    let from = found.ground.on_ground(found.size, at);
    let beside = found.ground.below(found.size, [from[0] + 0.5 * tile, from[1]]);
    let wide = (beside[0] - at[0]).abs().clamp(2.0, 40.0);
    let rect = [(at[0] - wide).clamp(0.0, width), (at[1] - 0.5 * wide).clamp(0.0, height), (at[0] + wide).clamp(0.0, width), (at[1] + 0.5 * wide).clamp(0.0, height)].map(|v| v as usize);
    if rect[0] >= rect[2] || rect[1] >= rect[3] {
        return None;
    }
    let (_, depths) = map_part(rect);
    let across = rect[2] - rect[0];
    let mut ups: Vec<f32> = depths.iter().enumerate().filter(|(_, z)| **z != u16::MAX).map(|(i, &z)| {
        let point = [(rect[0] + i % across) as f32 + 0.5, (rect[1] + i / across) as f32 + 0.5];
        found.ground.place_on_map(found.size, point, z as f32 / 65535.0)[2]
    }).collect();
    if ups.is_empty() {
        return None;
    }
    let middle = ups.len() / 2;
    Some(*ups.select_nth_unstable_by(middle, f32::total_cmp).1)
}

/// The marks over the scenery just drawn (background_plane.rs), once a frame.
pub fn draw(renderer: &mut Renderer, target: Mem, depth: Mem, view: View, clip: [i32; 4]) {
    STATE.with_borrow_mut(|s| {
        let now = crate::state().clock.now().as_secs_f64();
        // Time stands still for them while the location isn't drawn.
        let gone = s.last.map_or(0.0, |last| (now - last).clamp(0.0, 0.25) as f32);
        s.last = Some(now);
        if s.marks.is_empty() || !wanted() {
            return;
        }
        let Some(found) = ground::now() else { return };
        s.marks.iter_mut().for_each(|m| m.age += gone);
        s.marks.retain(|m| m.age < LASTS && m.key == found.key);
        renderer.scorch_marks(target, depth, &s.marks, view, clip);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_comes_at_once_and_is_gone_after_twenty_seconds() {
        let ground = Ground { z0: 0.1, height: 0.4, focal: 900.0, pitch: 0.6, rise: 0.0 };
        let mut m = Mark { key: 0, size: [1000.0, 800.0], ground, middle: [0.0, 0.5], reach: 0.05, lies: [0.01, 0.02], seed: 1.0, age: 0.0 };
        assert_eq!(m.strength(), 0.0);
        m.age = COMES;
        assert!(m.strength() > 0.95);
        m.age = 10.0;
        assert!((0.5..0.8).contains(&m.strength()));
        m.age = LASTS;
        assert_eq!(m.strength(), 0.0);
        let ([x, y], b) = (ground.below(m.size, m.middle), m.bounds());
        assert!(b[0] < x && x < b[2] && b[1] < y && y < b[3]);
    }
}
