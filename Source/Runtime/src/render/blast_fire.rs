//! blast_fire.rs: small fires that an explosion leaves on the ground it hit, and that burn down until the last has
//! gone out. The original's explosions leave nothing.
//!
//! **How** (`Runtime/Fire.md`, "What an explosion leaves burning"): patches of burning fuel (`Patch`) lie on the squares
//! the hit covers, one on each and more beside them, large and small, and drive a fluid of a kind of its own (fire.rs,
//! fire.metal, `FIRE_REMAINS`). Unlike the napalm's (ground_fire.rs) no low fire joins them: it does
//! no damage, and must not look as if it did. They catch under the explosion's own ball of fire (fire_burst.rs), and each
//! shrinks and goes out in its own time.
//!
//! When and where there is none, as fire.rs; `--no-explosion-fires` turns it off alone.

use std::cell::RefCell;

use bridge::battle::{GRID_ORIGIN, GRID_X_AXIS, GRID_Y_AXIS};
use bridge::effects::SpriteEffect;
use bridge::items::Item;
use bridge::models::WORLD_TRANSFORM;
use bridge::GameStr;

use crate::render::fire::{Burn, Frame, Fuel, METRES_TALL, PUFFS, Pace, Puff, STEP, Vector, Ways, length, sub, times, wanted};
use crate::render::fire_burst::{Dice, tall, world};
use crate::render::shadows::map::{point_values, transform_values};

/// The first of these fires' numbers among the fires' (`Burn::number`).
pub const NUMBER: u64 = 3 << 32;
/// When the patches catch, in seconds after the explosion (a barrel's hit, which tells the squares, comes half a second after it).
const CATCHES: f32 = 0.7;
/// When the last of them is out.
const LASTS: f32 = 10.0;
/// The most at once; more explosions leave none.
const MOST: usize = 6;
/// A hit on fewer squares than this is no explosion's, but the shot that set it off.
const LEAST_SQUARES: usize = 4;
/// How long before the patches catch a hit may have been, in seconds.
const HIT_WITHIN: f64 = 2.0;
/// The box is at least so wide, and so much wider than the squares hit, in metres.
const WIDE: f32 = 3.6;
const ROOM: f32 = 0.9;

type Square = (i32, i32);

/// Burning fuel on the ground.
#[derive(Clone, Copy, Debug)]
struct Patch {
    /// Where, in squares from the grid's corner.
    at: [f32; 2],
    /// Its radius in metres.
    wide: f32,
    /// When it is out, in seconds after it caught.
    burns: f32,
}

impl Patch {
    /// How wide it is and how hard it burns, `age` seconds after it caught.
    fn now(&self, age: f32) -> (f32, f32) {
        let share = (age / self.burns).clamp(0.0, 1.0);
        (self.wide * (1.0 - 0.45 * share), (age / 0.35).min(1.0) * (1.0 - share).powf(0.3))
    }
}

/// The patches on `squares` around `middle`: the largest close to it, each square with one at least (as far as there
/// can be so many), the others against one that is there, so that their shapes are uneven.
fn patches(seed: u32, squares: &[Square], middle: [f32; 2], square: f32) -> Vec<Patch> {
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b1) ^ 0x6a09_e667);
    let far = |at: [f32; 2]| (at[0] - middle[0]).hypot(at[1] - middle[1]);
    let furthest = squares.iter().map(|s| far([s.0 as f32 + 0.5, s.1 as f32 + 0.5])).fold(1.0, f32::max);
    let burns = LASTS - CATCHES;
    let mut all: Vec<Patch> = squares.iter().take(PUFFS).map(|s| {
        let at = [s.0 as f32 + dice.between(0.2, 0.8), s.1 as f32 + dice.between(0.2, 0.8)];
        let size = dice.roll().powi(2) * (1.0 - 0.45 * far(at) / furthest).max(0.3);
        Patch { at, wide: 0.24 + 0.36 * size, burns: burns * (0.45 + 0.35 * size.sqrt() + 0.35 * dice.roll()).min(1.0) }
    }).collect();
    let first = all.len();
    while (1..PUFFS).contains(&all.len()) {
        // (Two of three beside the larger of two.)
        let [a, b] = [0; 2].map(|_| all[(dice.roll() * first as f32) as usize % first]);
        let by = if (a.wide > b.wide) == (dice.roll() < 0.8) { a } else { b };
        let (around, off) = (dice.between(0.0, std::f32::consts::TAU), by.wide * dice.between(0.7, 1.5) / square);
        let at = [by.at[0] + off * around.cos(), by.at[1] + off * around.sin()];
        if squares.contains(&(at[0].floor() as i32, at[1].floor() as i32)) {
            all.push(Patch { at, wide: by.wide * dice.between(0.45, 0.9), burns: by.burns * dice.between(0.45, 0.95) });
        } else {
            all.push(Patch { wide: by.wide * 0.5, burns: by.burns * dice.between(0.45, 0.95), ..by });
        }
    }
    all
}

struct Blaze {
    number: u64,
    /// Seconds since the explosion.
    age: f32,
    /// Where the explosion was, in squares from the grid's corner.
    at: [f32; 2],
    /// Once they have caught.
    lit: Option<Lit>,
}

struct Lit {
    patches: Vec<Patch>,
    /// The box's middle in squares, and its width in metres.
    middle: [f32; 2],
    wide: f32,
    pace: Pace,
    unseen: bool,
}

#[derive(Default)]
struct State {
    /// The explosions' sprites that were made but not drawn yet.
    made: Vec<SpriteEffect>,
    blazes: Vec<Blaze>,
    /// The hits of the last moments: when, and the squares.
    hits: Vec<(f64, Vec<Square>)>,
    numbers: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn here() -> bool {
    crate::state().explosion_fires && wanted()
}

pub fn new_location() {
    STATE.with_borrow_mut(|s| {
        s.made.clear();
        s.blazes.clear();
        s.hits.clear();
    });
}

/// Hook on `weapon_hit`, before it: the squares an explosion covers.
pub fn hit(weapon: Item, from: Square, to: Square) {
    if !here() {
        return;
    }
    let squares = weapon.hit_tiles(from, to);
    let now = crate::state().clock.now().as_secs_f64();
    STATE.with_borrow_mut(|s| {
        s.hits.retain(|h| (0.0..HIT_WITHIN).contains(&(now - h.0)));
        if squares.len() >= LEAST_SQUARES {
            s.hits.push((now, squares));
        }
    });
}

/// Hook on `sprite_effect_init`, after it: a sprite with the explosion's pictures will leave fires.
pub fn made(sprite: SpriteEffect, name: GameStr) {
    STATE.with_borrow_mut(|s| {
        s.made.retain(|m| *m != sprite);
        if here() && name.eq_ignore_ascii_case(b"explosion1") {
            s.made.push(sprite);
        }
    });
}

/// The battle's grid in the world: its corner, and its squares' two sides.
fn squares_in_world() -> (Vector, [Vector; 2]) {
    let (matrix, _) = transform_values(WORLD_TRANSFORM);
    (world(GRID_ORIGIN), [GRID_X_AXIS, GRID_Y_AXIS].map(|axis| times(&matrix, point_values(axis))))
}

/// Hook on `sprite_particle_draw`, before it: an explosion drawn for the first time.
pub fn drawn(sprite: SpriteEffect) {
    if !here() {
        return;
    }
    STATE.with_borrow_mut(|s| {
        let Some(i) = s.made.iter().position(|m| *m == sprite) else { return };
        s.made.swap_remove(i);
        let (corner, sides) = squares_in_world();
        let from = sub(world(sprite.position()), corner);
        let at = sides.map(|side| (0..3).map(|k| from[k] * side[k]).sum::<f32>() / side.iter().map(|v| v * v).sum::<f32>());
        if s.blazes.len() >= MOST || at.iter().any(|v| !v.is_finite()) {
            return;
        }
        s.numbers += 1;
        s.blazes.push(Blaze { number: NUMBER + s.numbers, age: 0.0, at, lit: None });
    });
}

/// The squares of the hit an explosion at `at` made: the hits' that covers it, the largest; the usual 3 x 3 when none is known.
fn covered(hits: &[(f64, Vec<Square>)], at: [f32; 2]) -> Vec<Square> {
    let here = (at[0].floor() as i32, at[1].floor() as i32);
    let found = hits.iter().map(|h| &h.1).filter(|squares| squares.contains(&here)).max_by_key(|squares| squares.len());
    found.cloned().unwrap_or_else(|| (0..9).map(|i| (here.0 + i % 3 - 1, here.1 + i / 3 - 1)).collect())
}

impl Lit {
    fn new(seed: u32, squares: &[Square], at: [f32; 2], square: f32) -> Lit {
        let of = |k: usize| squares.iter().map(move |s| if k == 0 { s.0 } else { s.1 });
        let ends = [0, 1].map(|k| [of(k).min().unwrap_or(0) as f32, of(k).max().unwrap_or(0) as f32 + 1.0]);
        let across = ends.iter().map(|e| e[1] - e[0]).fold(0.0, f32::max) * square;
        Lit { patches: patches(seed, squares, at, square), middle: ends.map(|e| 0.5 * (e[0] + e[1])), wide: (across + ROOM).max(WIDE), pace: Pace::new(true), unseen: true }
    }
}

/// The fires of this frame (from fire.rs, `pass`), `gone` seconds after the last.
pub fn burns(now: f64, gone: f32, ways: &Ways) -> Vec<Burn> {
    STATE.with_borrow_mut(|s| {
        if !crate::state().explosion_fires {
            s.blazes.clear();
        }
        s.blazes.iter_mut().for_each(|b| b.age += gone);
        s.blazes.retain(|b| b.age < LASTS + 0.5);
        if s.blazes.is_empty() {
            return Vec::new();
        }
        let grid = crate::state().fire_quality.remains();
        let (corner, sides) = squares_in_world();
        let square = 0.5 * (length(sides[0]) + length(sides[1]));
        let in_metre = tall() / METRES_TALL;
        if !(in_metre > 1e-9) {
            return Vec::new();
        }
        let hits = &s.hits;
        s.blazes.iter_mut().filter_map(|b| {
            let age = b.age - CATCHES;
            if age < 0.0 {
                return None;
            }
            let (number, at) = (b.number, b.at);
            let lit = b.lit.get_or_insert_with(|| {
                let squares = covered(hits, at);
                if crate::state().log_fire {
                    eprintln!("gorky17: fire {number}: left by an explosion at {at:.1?} on {} squares, of {} hits", squares.len(), hits.len());
                }
                Lit::new(number as u32, &squares, at, square / in_metre)
            });
            // The cells in a metre, and a cell's size in the world.
            let metre = grid.low[0] as f32 / lit.wide;
            let cell = in_metre / metre;
            let middle = [0.5 * grid.low[0] as f32, 0.0, 0.5 * grid.low[2] as f32];
            let ways_out = sides.map(|side| side.map(|v| v / length(side) * cell));
            let frame = Frame {
                corner: std::array::from_fn(|k| corner[k] + lit.middle[0] * sides[0][k] + lit.middle[1] * sides[1][k] - middle[0] * ways_out[0][k] - middle[2] * ways_out[1][k]),
                sides: [ways_out[0], [0.0, cell, 0.0], ways_out[1]],
            };
            let a_square = square / cell;
            let mut strength = 0.0;
            let puffs: Vec<Puff> = lit.patches.iter().filter(|p| age < p.burns).map(|p| {
                let (wide, burns) = p.now(age);
                strength += wide * wide * burns;
                Puff { at: [middle[0] + (p.at[0] - lit.middle[0]) * a_square, 0.0, middle[2] + (p.at[1] - lit.middle[1]) * a_square, wide * metre], way: [0.0, 0.0, 0.0, burns] }
            }).collect();
            // Its glow for the ground mist.
            let on_screen = |right: f32| ways.screen(frame.world([middle[0] + right * metre, 0.3 * metre, middle[2]]));
            if let (true, Some(a), Some(c)) = (strength > 0.0, on_screen(-0.8), on_screen(0.8)) {
                let flicker = 0.85 + 0.15 * ((now * 11.0).sin() * (now * 6.3).cos()) as f32;
                crate::render::lights::glow([0.5 * (a[0] + c[0]), 0.5 * (a[1] + c[1])], a[2], (a[0] - c[0]).abs(), [1.0, 0.45, 0.13].map(|v| 0.12 * v * strength.min(1.5) * flicker));
            }
            let steps = lit.pace.steps(gone);
            let mut burn = Burn {
                number,
                grid,
                new: false,
                steps: 0,
                step: STEP,
                metre,
                time: (now % 600.0) as f32,
                seed: (number % 7) as f32 * 4.37,
                strength: 1.0,
                origin: [0.0; 3],
                shift: [0; 3],
                fuel: Fuel::Burst { puffs, middle, swells: 0.0, pool: [0.0; 2] },
                frame,
                seen: [[0.0; 3], grid.low.map(|n| n as f32)],
            };
            if burn.reach(ways).is_none() {
                lit.unseen = true;
                return None;
            }
            burn.new = std::mem::take(&mut lit.unseen);
            burn.steps = if burn.new { steps.max(1) } else { steps };
            Some(burn)
        }).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(side: i32) -> Vec<Square> {
        (0..side * side).map(|i| (10 + i % side, 20 + i / side)).collect()
    }

    #[test]
    fn each_square_hit_burns_and_no_other() {
        for seed in 0..50 {
            for side in [3, 5] {
                let squares = block(side);
                let middle = [10.0 + 0.5 * side as f32, 20.0 + 0.5 * side as f32];
                let all = patches(seed, &squares, middle, 0.9);
                assert_eq!(all.len(), PUFFS);
                let on = |p: &Patch| (p.at[0].floor() as i32, p.at[1].floor() as i32);
                assert!(all.iter().all(|p| squares.contains(&on(p))));
                assert!(squares.iter().all(|s| all.iter().any(|p| on(p) == *s)));
            }
        }
    }

    #[test]
    fn they_burn_down_within_the_time() {
        for seed in 0..50 {
            let all = patches(seed, &block(3), [11.5, 21.5], 0.9);
            let burning = |age: f32| all.iter().map(|p| p.now(age)).map(|(wide, burns)| wide * wide * burns).sum::<f32>();
            assert!(all.iter().all(|p| p.burns <= LASTS - CATCHES));
            assert!((1..20).all(|i| burning(0.5 * i as f32 + 0.5) <= burning(0.5 * i as f32)), "less and less");
            assert_eq!(burning(LASTS - CATCHES), 0.0);
        }
    }

    #[test]
    fn a_shot_at_a_barrel_does_not_tell_its_squares() {
        let hits = vec![(0.0, block(3)), (0.1, block(5))];
        assert_eq!(covered(&hits, [11.5, 21.5]).len(), 25);
        assert_eq!(covered(&hits, [2.5, 2.5]).len(), 9);
        assert!(covered(&[], [2.5, 2.5]).contains(&(1, 3)));
    }
}
