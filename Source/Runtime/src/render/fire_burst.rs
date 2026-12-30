//! fire_burst.rs: volumetric fire where a Molotov Cocktail breaks, and where something explodes, instead of the
//! flat "molotov" and "explosion1" sprites.
//!
//! **The original:** the bottle's impact puts one standing sprite there, 18 pictures
//! of a blast filmed from the side, over 36 ticks.
//!
//! **Here:** the fuel flies out of the bottle in gobs (`Gob`): a few large ones make the ball that
//! swells and rolls up, others splash over the squares the blast hits, small drops fly further. What
//! lands there is one pool (`pool`) that burns low and dries up in patches. The gobs fall and slow down by simple rules on the CPU, and drive a fluid of the
//! fourth kind (fire.rs, fire.metal, `FIRE_BURST`): a box that stands on the ground, in which each gob takes the air
//! along and burns. No two bursts are alike.
//!
//! **Explosions** ("explosion1": rockets, grenades, barrels, time bombs) are bursts too, of a kind of their own
//! (`FIRE_SMOKE`): a harder blow in all directions, sparks, no pool, and thick black smoke that
//! stays as the flames cool, rises and thins out.
//!
//! When and where there is none, as fire.rs; `--no-volumetric-fire` turns it off too.

use std::cell::RefCell;

use bridge::battle::{GRID_ORIGIN, GRID_X_AXIS, GRID_Y_AXIS};
use bridge::effects::SpriteEffect;
use bridge::models::WORLD_TRANSFORM;
use bridge::world::Point;
use bridge::{Flow, GameStr};

use crate::render::fire::{Burn, Frame, Fuel, METRES_TALL, Pace, Puff, STEP, Vector, Ways, length, times, wanted, followed};
use crate::render::shadows::map::{point_values, transform_values};

/// The first of the bursts' numbers among the fires' (`Burn::number`).
pub const NUMBER: u64 = 2 << 32;
/// The most bursts at once; more keep the game's sprites.
const MOST: usize = 4;
/// How long a burst is followed, in seconds: all of its fuel has burned and the last flames are gone.
const LASTS: f32 = 2.4;
/// The same of an explosion with its smoke, and from when on that thins out: the squares must come into view again.
const SMOKES: f32 = 2.9;
const SMOKE_THINS: f32 = 0.9;
/// How far beyond the box its light is drawn, in metres (fire.metal, `FIRE_REACH`).
pub const BEYOND: f32 = 1.7;
/// How many tiles are as long as a man is tall (as ground_fire.rs).
const TILES_TALL: f32 = 2.0;
/// How fast what flies falls, in metres / s^2.
pub const FALLS: f32 = 9.8;
/// How soon the gas is done swelling, in seconds.
const SWELLS: f32 = 0.10;
/// The pool of fuel on the ground: how far it spreads (metres; the blast hits three tiles each way), how
/// soon, and how long the last of it burns.
const POOL: f32 = 1.3;
const POOL_SPREADS: f32 = 0.11;
const POOL_BURNS: f32 = 1.35;

/// The pool's radius in metres, and how much of it has dried up (0 to 1), `age` seconds after the bottle broke.
fn pool(age: f32) -> [f32; 2] {
    [POOL * (1.0 - (-age / POOL_SPREADS).exp()), (age / POOL_BURNS).min(1.0)]
}

/// A gob of burning fuel, in metres from where the bottle broke (y up from the ground).
#[derive(Clone, Copy, Debug)]
struct Gob {
    at: Vector,
    way: Vector,
    /// How much the air slows it (1 / s).
    slows: f32,
    /// How wide it is at first and in the end, from its middle.
    wide: [f32; 2],
    /// How long it burns, in seconds.
    burns: f32,
}

impl Gob {
    /// `gone` seconds further on: it falls and slows, and lies where it reaches the ground.
    fn fly(&mut self, gone: f32) {
        let slower = (-self.slows * gone).exp();
        self.way = self.way.map(|v| v * slower);
        self.way[1] -= FALLS * gone;
        self.at = std::array::from_fn(|k| self.at[k] + gone * self.way[k]);
        if self.at[1] <= 0.0 {
            self.at[1] = 0.0;
            self.way = [0.0; 3];
        }
    }
    /// How wide it is and how hard it burns, `age` seconds after the bottle broke.
    fn now(&self, age: f32) -> (f32, f32) {
        let share = (age / self.burns).clamp(0.0, 1.0);
        let grown = 1.0 - (1.0 - share) * (1.0 - share);
        (self.wide[0] + (self.wide[1] - self.wide[0]) * grown, 1.0 - share * share * share)
    }
}

/// Numbers from 0 to 1 that look random, the same for the same burst.
pub struct Dice(pub u32);
impl Dice {
    pub fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(0x915f_77f5).wrapping_add(0x3c6e_f35f);
        let h = (self.0 ^ self.0 >> 15).wrapping_mul(0x2c1b_3c6d);
        (h ^ h >> 13) as f32 / u32::MAX as f32
    }
    pub fn between(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.roll()
    }
}

/// What makes the gobs of a burst.
struct Fling {
    dice: Dice,
    high: f32,
    all: Vec<Gob>,
}
impl Fling {
    /// `n` of them all around, sent `up` radians over the ground.
    fn fling(&mut self, n: usize, up: [f32; 2], speed: [f32; 2], slows: f32, wide: [f32; 2], burns: [f32; 2]) {
        let dice = &mut self.dice;
        let first = dice.between(0.0, std::f32::consts::TAU);
        for i in 0..n {
            let around = first + (i as f32 + dice.between(-0.35, 0.35)) / n as f32 * std::f32::consts::TAU;
            let (up, speed, size) = (dice.between(up[0], up[1]), dice.between(speed[0], speed[1]), dice.between(0.75, 1.25));
            self.all.push(Gob {
                at: [0.12 * around.cos(), self.high, 0.12 * around.sin()],
                way: [speed * up.cos() * around.cos(), speed * up.sin(), speed * up.cos() * around.sin()],
                slows,
                wide: wide.map(|w| w * size),
                burns: dice.between(burns[0], burns[1]),
            });
        }
    }
}

/// The fuel as the bottle breaks, `high` metres over the ground.
fn gobs(seed: u32, high: f32) -> Vec<Gob> {
    let mut fuel = Fling { dice: Dice(seed.wrapping_mul(0x9e37_79b1) ^ 0x51ed_270b), high, all: Vec::new() };
    fuel.fling(6, [0.8, 1.5], [2.5, 6.0], 3.5, [0.2, 0.46], [0.3, 0.55]);
    fuel.fling(10, [0.1, 0.6], [4.0, 6.5], 5.0, [0.12, 0.26], [0.16, 0.34]);
    // (No faster, or the furthest would land beyond the box.)
    fuel.fling(9, [0.4, 1.1], [3.5, 5.6], 1.4, [0.06, 0.08], [0.4, 0.9]);
    fuel.all
}

/// The fuel of an explosion `high` metres over the ground, and its sparks.
fn blast(seed: u32, high: f32) -> Vec<Gob> {
    let mut fuel = Fling { dice: Dice(seed.wrapping_mul(0x9e37_79b1) ^ 0x1b87_3593), high, all: Vec::new() };
    fuel.fling(5, [0.8, 1.5], [4.0, 8.0], 5.0, [0.3, 0.6], [0.24, 0.42]);
    fuel.fling(8, [0.0, 0.6], [5.0, 9.0], 6.0, [0.24, 0.46], [0.14, 0.32]);
    fuel.fling(12, [0.3, 1.2], [5.5, 9.5], 2.2, [0.04, 0.03], [0.35, 0.8]);
    fuel.all
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    Molotov,
    Explosion,
}

struct Burst {
    what: What,
    /// The game's sprite.
    sprite: SpriteEffect,
    number: u64,
    /// Seconds since it was first drawn; none before.
    age: Option<f32>,
    /// Where the bottle broke, in the world, and the box's corner on the ground.
    at: Vector,
    gobs: Vec<Gob>,
    pace: Pace,
}

#[derive(Default)]
struct State {
    bursts: Vec<Burst>,
    numbers: u64,
    /// The renderer's last pass was done: without one the game's sprites are drawn.
    passed: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn new_location() {
    STATE.with_borrow_mut(|s| s.bursts.clear());
}

/// The renderer's pass was done, or could not be.
pub fn passed(done: bool) {
    STATE.with_borrow_mut(|s| s.passed = done);
}

/// Hook on `sprite_effect_init`, after it: a sprite with the Molotov's or the explosion's pictures is a burst.
pub fn made(sprite: SpriteEffect, name: GameStr) {
    STATE.with_borrow_mut(|s| {
        // A new one may lie where an old one did; the old one's fire burns on.
        s.bursts.retain(|b| b.sprite != sprite || b.age.is_some());
        let what = [(&b"molotov"[..], What::Molotov), (b"explosion1", What::Explosion)].into_iter().find(|(n, _)| name.eq_ignore_ascii_case(n));
        if let Some((_, what)) = what && wanted() && s.bursts.len() < MOST {
            s.numbers += 1;
            s.bursts.push(Burst { what, sprite, number: NUMBER + s.numbers, age: None, at: [0.0; 3], gobs: Vec::new(), pace: Pace::new(false) });
        }
    });
}

/// Whether a burst is there, drawn or about to be.
pub fn any() -> bool {
    wanted() && STATE.with_borrow(|s| !s.bursts.is_empty())
}

/// The world's place of a point of the game's.
pub fn world(p: Point) -> Vector {
    world_of(point_values(p))
}

/// The same of a point's values.
pub fn world_of(p: Vector) -> Vector {
    let (matrix, translation) = transform_values(WORLD_TRANSFORM);
    let p = times(&matrix, p);
    std::array::from_fn(|k| p[k] + translation[k])
}

/// A man's height in the world's units.
pub fn tall() -> f32 {
    let (matrix, _) = transform_values(WORLD_TRANSFORM);
    let [across, away] = [GRID_X_AXIS, GRID_Y_AXIS].map(|axis| length(times(&matrix, point_values(axis))));
    0.5 * (across + away) * TILES_TALL
}

/// Hook on `sprite_particle_draw`: the fire of a burst instead of its sprite.
pub fn draw(sprite: SpriteEffect) -> Flow<()> {
    if !followed() {
        return Flow::RunOriginal;
    }
    STATE.with_borrow_mut(|s| {
        // (The latest: an old one's fire may burn on by the same place.)
        let Some(burst) = s.bursts.iter_mut().rev().find(|b| b.sprite == sprite) else { return Flow::RunOriginal };
        if burst.age.is_none() {
            let (at, ground, metre) = (world(sprite.position()), world(GRID_ORIGIN)[1], tall() / METRES_TALL);
            if !(metre > 1e-9) || at.iter().any(|v| !v.is_finite()) {
                return Flow::RunOriginal;
            }
            burst.at = [at[0], ground, at[2]];
            let high = (at[1] - ground) / metre;
            burst.gobs = match burst.what {
                What::Molotov => gobs(burst.number as u32, high.clamp(0.1, 0.5)),
                What::Explosion => blast(burst.number as u32, high.clamp(0.3, 1.2)),
            };
            burst.age = Some(0.0);
        }
        if s.passed && wanted() { Flow::Done(()) } else { Flow::RunOriginal }
    })
}

/// The bursts of this frame (from fire.rs, `pass`), `gone` seconds after the last.
pub fn burns(now: f64, gone: f32, ways: &Ways) -> Vec<Burn> {
    STATE.with_borrow_mut(|s| {
        s.bursts.retain(|b| b.age.is_none_or(|age| age < if b.what == What::Molotov { LASTS } else { SMOKES }));
        let quality = crate::state().fire_quality;
        s.bursts.iter_mut().filter_map(|b| {
            let explodes = b.what == What::Explosion;
            let grid = if explodes { quality.blast() } else { quality.burst() };
            let cell = tall() / grid.tall;
            if !(cell > 1e-9) {
                return None;
            }
            let metre = grid.tall / METRES_TALL;
            let age = b.age.as_mut()?;
            let new = *age == 0.0;
            let steps = b.pace.steps(gone);
            let steps = if new { steps.max(1) } else { steps };
            // Its time is the fluid's: what flies moves with the steps.
            for _ in 0..steps {
                b.gobs.iter_mut().for_each(|g| g.fly(STEP));
                *age += STEP;
            }
            let age = *age;
            let middle = [0.5 * grid.low[0] as f32, 0.0, 0.5 * grid.low[2] as f32];
            let puffs = b.gobs.iter().filter(|g| age < g.burns).map(|g| {
                let (wide, burns) = g.now(age);
                let at: Vector = std::array::from_fn(|k| middle[k] + g.at[k] * metre);
                let way = g.way.map(|v| v * metre);
                Puff { at: [at[0], at[1], at[2], wide * metre], way: [way[0], way[1], way[2], burns] }
            }).collect();
            let corner: Vector = std::array::from_fn(|k| b.at[k] - middle[k] * cell);
            let frame = Frame { corner, sides: std::array::from_fn(|k| std::array::from_fn(|i| if i == k { cell } else { 0.0 })) };
            // Its glow for the ground mist: bright at once, then less and less.
            let glows = if explodes { 1.6 * (1.0 - age / 0.7).max(0.0) } else { (1.0 - age / 1.4).max(0.0) };
            let at = |up: f32| ways.screen([b.at[0], b.at[1] + up * metre * cell, b.at[2]]);
            if let (true, Some(low), Some(high)) = (glows > 0.0, at(0.3), at(1.5)) {
                let flicker = 0.85 + 0.15 * ((now * 19.0).sin() * (now * 8.3).cos()) as f32;
                crate::render::lights::glow([low[0], low[1]], low[2], (low[1] - high[1]).abs(), [1.0, 0.45, 0.13].map(|c| 1.4 * c * glows * flicker));
            }
            let burn = Burn {
                number: b.number,
                grid,
                new,
                steps,
                step: STEP,
                metre,
                time: (now % 600.0) as f32,
                seed: (b.number % 7) as f32 * 4.37,
                strength: if explodes { ((SMOKES - age) / (SMOKES - SMOKE_THINS)).clamp(0.0, 1.0) } else { 1.0 },
                origin: corner.map(|v| v / cell),
                shift: [0; 3],
                fuel: Fuel::Burst { puffs, middle, swells: (-age / SWELLS).exp(), pool: if explodes { [0.0, (age / SMOKES).min(0.99)] } else { [pool(age)[0] * metre, pool(age)[1]] } },
                frame,
                seen: [[0.0; 3], grid.low.map(|n| n as f32)],
            };
            burn.reach(ways).is_some().then_some(burn)
        }).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fuel_lands_within_the_squares_the_blast_hits() {
        for seed in 0..50 {
            let mut all = gobs(seed, 0.3);
            assert!(all.len() <= crate::render::fire::PUFFS);
            for _ in 0..(1.2 / STEP) as usize {
                all.iter_mut().for_each(|g| g.fly(STEP));
            }
            for g in &all {
                assert_eq!(g.at[1], 0.0, "on the ground");
                // A tile is 0.9 m: three of them are 1.35 m from the middle, small drops fly a little further.
                let far = g.at[0].hypot(g.at[2]);
                assert!(far < if g.wide[1] > 0.12 { 1.7 } else { 2.2 }, "{far}");
            }
        }
    }

    #[test]
    fn a_gob_burns_down() {
        let g = gobs(1, 0.3)[6];
        let (start, end) = (g.now(0.0), g.now(g.burns));
        assert!(start.1 == 1.0 && end.1 == 0.0 && end.0 > start.0);
    }
}
