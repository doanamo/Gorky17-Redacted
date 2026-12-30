//! smoke_cloud.rs: volumetric smoke where a stun or a gas grenade bursts, at the guns' muzzles and behind the guided missile,
//! instead of the flat "smoke1" and "smoke2" sprites and the string of "Trail1" puffs.
//!
//! **The original:** a grenade puts one standing sprite there, a white cloud filmed from the side (the gas grenade's tinted
//! green), a shot a small one before the gun; the missile's trail is a rocket's (rocket_trail.rs).
//!
//! **Here:** puffs of cold smoke (`Waft`) shoot out, take the air along and leave it whirling, in a fluid of a kind of its own (fire.rs,
//! fire.metal, `FIRE_COLD`): an explosion's without its fire. A grenade's cloud rolls out over the squares it hits and up; a shot's is the same fluid
//! in a box a few times smaller, blown the way of the shot; the missile's is fed as it falls through a box over its target.
//!
//! The game's sprites and its trail go on ticking undrawn. The Fang's poison has a trail of the missile's class and keeps it.
//!
//! When and where there is none, as fire.rs; `--no-volumetric-fire` turns it off too.

use std::cell::RefCell;

use bridge::battle::{GRID_ORIGIN, GRID_X_AXIS, GRID_Y_AXIS};
use bridge::effects::{GuidedMissile, SpriteEffect};
use bridge::models::WORLD_TRANSFORM;
use bridge::world::{WorldObject, objects};
use bridge::{Flow, GameStr, Place, place};

use crate::render::fire::{Burn, Frame, Fuel, METRES_TALL, PUFFS, Pace, Puff, STEP, Vector, Ways, length, sub, times, wanted, followed};
use crate::render::fire_burst::{Dice, tall, world};
use crate::render::shadows::map::{point_values, transform_values};

/// The first of the clouds' numbers among the fires' (`Burn::number`).
pub const NUMBER: u64 = 5 << 32;
/// The most clouds at once; more keep the game's sprites.
const MOST: usize = 4;
/// More objects than a location ever holds.
const MOST_OBJECTS: usize = 10_000;
/// How much smaller than a grenade's a shot's cloud is, with all that moves in it.
const SHOT_SCALE: f32 = 0.3;
/// How wide the missile's trail is at its tail, from its middle, and how fast the smoke is shot back (metres, metres / s).
const TRAIL_WIDE: f32 = 0.2;
const TRAIL_SHOT: f32 = 2.0;
/// The share of the box's height the missile's trail is fed in: it thins out toward the top.
const TRAIL_TOP: f32 = 0.97;

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Grenade,
    Shot,
    Missile,
}

impl What {
    /// How long its smoke is followed, and from when on all of it thins out, in seconds: the squares must come into view again.
    fn lasts(self) -> (f32, f32) {
        match self {
            What::Grenade => (2.4, 0.45),
            What::Shot => (1.1, 0.15),
            What::Missile => (2.6, 0.7),
        }
    }
    /// The world's metres in one of the fluid's.
    fn scale(self) -> f32 {
        if self == What::Shot { SHOT_SCALE } else { 1.0 }
    }
    /// Where in its box (0 to 1) it comes from, by where it is shot (a length of 1 or 0).
    fn from(self, toward: Vector) -> Vector {
        match self {
            What::Shot => [0.5 - 0.22 * toward[0], 0.4, 0.5 - 0.22 * toward[2]],
            What::Grenade | What::Missile => [0.5, 0.0, 0.5],
        }
    }
}

/// A puff of smoke shot out, in the fluid's metres from where it comes from (y up).
#[derive(Clone, Copy, Debug)]
struct Waft {
    at: Vector,
    way: Vector,
    /// How much the air slows it (1 / s).
    slows: f32,
    /// How wide it is at first and in the end, from its middle.
    wide: [f32; 2],
    /// How long it gives off smoke, in seconds.
    lasts: f32,
}

impl Waft {
    /// `gone` seconds further on; one over the ground (`floor` under it) stays over it.
    fn fly(&mut self, gone: f32, floor: f32) {
        let slower = (-self.slows * gone).exp();
        self.way = self.way.map(|v| v * slower);
        self.at = std::array::from_fn(|k| self.at[k] + gone * self.way[k]);
        self.at[1] = self.at[1].max(floor);
    }
    /// How wide it is and how thick its smoke, `age` seconds after it was shot out.
    fn now(&self, age: f32) -> (f32, f32) {
        let share = (age / self.lasts).clamp(0.0, 1.0);
        (self.wide[0] + (self.wide[1] - self.wide[0]) * share.sqrt(), 1.0 - share * share)
    }
}

/// A grenade's, `high` metres over the ground: most of it out over the squares around, the rest up.
fn bursts(seed: u32, high: f32) -> Vec<Waft> {
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b1) ^ 0x2545_f491);
    let mut all = Vec::new();
    for (n, up, speed, wide) in [(9, [0.0, 0.35], [4.0, 7.5], [0.16, 0.42]), (6, [0.5, 1.0], [3.5, 6.5], [0.18, 0.46]), (3, [1.2, 1.5], [3.0, 6.0], [0.2, 0.5])] {
        let first = dice.between(0.0, std::f32::consts::TAU);
        for i in 0..n {
            let around = first + (i as f32 + dice.between(-0.35, 0.35)) / n as f32 * std::f32::consts::TAU;
            let (up, speed, size) = (dice.between(up[0], up[1]), dice.between(speed[0], speed[1]), dice.between(0.75, 1.2));
            all.push(Waft {
                at: [0.1 * around.cos(), high, 0.1 * around.sin()],
                way: [speed * up.cos() * around.cos(), speed * up.sin(), speed * up.cos() * around.sin()],
                slows: 5.0,
                wide: wide.map(|w| w * size),
                lasts: dice.between(0.25, 0.5),
            });
        }
    }
    all
}

/// A shot's, blown `toward` where it was fired (a length of 1, or 0 for no side in particular).
fn puffs_out(seed: u32, toward: Vector) -> Vec<Waft> {
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b1) ^ 0x6c07_8965);
    (0..7).map(|i| {
        // The first ones furthest, the last ones hang at the muzzle.
        let speed = 9.0 * (1.0 - i as f32 / 8.0) * dice.between(0.8, 1.2);
        let aside: Vector = std::array::from_fn(|_| dice.between(-0.22, 0.22));
        Waft {
            at: [0.0; 3],
            way: std::array::from_fn(|k| speed * (toward[k] + aside[k])),
            slows: 6.0,
            wide: [0.14, 0.34 * dice.between(0.8, 1.2)],
            lasts: dice.between(0.12, 0.28),
        }
    }).collect()
}

/// What the game draws for a cloud.
#[derive(Clone, Copy, PartialEq)]
enum Original {
    Sprite(SpriteEffect),
    /// The missile while it flies, its trail while there is one, and where the missile was at the last step (in the world).
    Missile { missile: Option<Place>, trail: Option<Place>, last: Vector },
}

struct Cloud {
    what: What,
    original: Original,
    number: u64,
    colour: Vector,
    /// Where it is blown.
    toward: Vector,
    /// Seconds since it was first drawn, a missile's since that is gone; none before.
    age: Option<f32>,
    new: bool,
    /// Where it comes from, in the world.
    at: Vector,
    wafts: Vec<Waft>,
    pace: Pace,
    dice: Dice,
}

#[derive(Default)]
struct State {
    clouds: Vec<Cloud>,
    numbers: u64,
    /// The way of the last attack over the battle's grid, in tiles.
    attack: [f32; 2],
    /// The renderer's last pass was done: without one the game's are drawn.
    passed: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn new_location() {
    STATE.with_borrow_mut(|s| s.clouds.clear());
}

/// The renderer's pass was done, or could not be.
pub fn passed(done: bool) {
    STATE.with_borrow_mut(|s| s.passed = done);
}

/// Hook on `attack_effect_start`, before it: the way of the shot whose smoke it may make.
pub fn attack_starts(from: (i32, i32), to: (i32, i32)) {
    STATE.with_borrow_mut(|s| s.attack = [(to.0 - from.0) as f32, (to.1 - from.1) as f32]);
}

/// The way `[x, y]` tiles over the battle's grid in the world, a length of 1; 0 for none.
pub fn over_grid([x, y]: [f32; 2]) -> Vector {
    let (matrix, _) = transform_values(WORLD_TRANSFORM);
    let [across, away] = [GRID_X_AXIS, GRID_Y_AXIS].map(|axis| times(&matrix, point_values(axis)));
    let way: Vector = std::array::from_fn(|k| x * across[k] + y * away[k]);
    let long = length(way);
    if long > 1e-9 { way.map(|v| v / long) } else { [0.0; 3] }
}

/// Hook on `sprite_effect_init`, after it: a sprite with the smoke's pictures is a cloud, in the colour it is given.
pub fn made(sprite: SpriteEffect, name: GameStr, colour: Vector) {
    STATE.with_borrow_mut(|s| {
        // A new one may lie where an old one did; the old one's smoke stays.
        s.clouds.retain(|c| c.original != Original::Sprite(sprite) || c.age.is_some());
        let what = [(&b"smoke1"[..], What::Grenade), (b"smoke2", What::Shot)].into_iter().find(|(n, _)| name.eq_ignore_ascii_case(n));
        if let Some((_, what)) = what && wanted() && s.clouds.len() < MOST {
            s.numbers += 1;
            let toward = if what == What::Shot { over_grid(s.attack) } else { [0.0; 3] };
            s.clouds.push(Cloud {
                what, original: Original::Sprite(sprite), number: NUMBER + s.numbers, colour: linear(colour), toward, age: None, new: true, at: [0.0; 3], wafts: Vec::new(), pace: Pace::new(s.numbers % 2 == 1), dice: Dice(s.numbers as u32),
            });
        }
    });
}

/// Hook on `sprite_particle_draw`: the smoke of a cloud instead of its sprite.
pub fn draw(sprite: SpriteEffect) -> Flow<()> {
    if !followed() {
        return Flow::RunOriginal;
    }
    STATE.with_borrow_mut(|s| {
        // (The latest: an old one's smoke may hang on by the same place.)
        let Some(cloud) = s.clouds.iter_mut().rev().find(|c| c.original == Original::Sprite(sprite)) else { return Flow::RunOriginal };
        if cloud.age.is_none() {
            let (at, ground, metre) = (world(sprite.position()), world(GRID_ORIGIN)[1], tall() / METRES_TALL);
            if !(metre > 1e-9) || at.iter().any(|v| !v.is_finite()) {
                return Flow::RunOriginal;
            }
            let seed = cloud.number as u32;
            if cloud.what == What::Shot {
                (cloud.at, cloud.wafts) = (at, puffs_out(seed, cloud.toward));
            } else {
                (cloud.at, cloud.wafts) = ([at[0], ground, at[2]], bursts(seed, ((at[1] - ground) / metre).clamp(0.2, 0.8)));
            }
            cloud.age = Some(0.0);
        }
        if s.passed && wanted() { Flow::Done(()) } else { Flow::RunOriginal }
    })
}

/// Whether the smoke stands for this trail of the game's (blood.rs, `draw_trail`).
pub fn stands_for(object: WorldObject) -> bool {
    wanted() && STATE.with_borrow(|s| s.passed && s.clouds.iter().any(|c| matches!(c.original, Original::Missile { trail, .. } if trail == Some(place(object)))))
}

/// The smoke a missile shot out as it went from `from` to `to` (cells, down the box): puffs so close that they make one stream.
fn trail(from: Vector, to: Vector, metre: f32, top: f32, dice: &mut Dice) -> Vec<Puff> {
    // Only what is in the box: it comes from far over it.
    let (from, to) = (if from[1] > top && from[1] > to[1] { let t = (from[1] - top) / (from[1] - to[1]); std::array::from_fn(|k| from[k] + t.min(1.0) * (to[k] - from[k])) } else { from }, to);
    if to[1] > top {
        return Vec::new();
    }
    let went = sub(to, from);
    let long = length(went);
    let wide = TRAIL_WIDE * metre;
    let back: Vector = if long > 1e-6 { went.map(|v| -v / long * TRAIL_SHOT * metre) } else { [0.0; 3] };
    let n = ((long / (0.6 * wide.max(1.0))).ceil() as usize).clamp(1, PUFFS);
    (0..n).map(|i| {
        let t = (i as f32 + 1.0) / n as f32;
        // Never quite straight nor even.
        let aside: Vector = std::array::from_fn(|_| dice.between(-0.3, 0.3) * wide);
        let swerve: Vector = std::array::from_fn(|_| dice.between(-0.6, 0.6) * TRAIL_SHOT * metre);
        let at: Vector = std::array::from_fn(|k| from[k] + t * went[k] + aside[k]);
        Puff { at: [at[0], at[1], at[2], wide * dice.between(0.8, 1.3)], way: [back[0] + swerve[0], back[1] + swerve[1], back[2] + swerve[2], dice.between(0.75, 1.0)] }
    }).collect()
}

/// A colour of the game's in linear light, never without a trace of the others: thick smoke is not as pure as a flat picture.
fn linear(colour: Vector) -> Vector {
    colour.map(|c| 0.06 + 0.94 * c.clamp(0.0, 1.0).powf(2.2))
}

/// The missiles that fly: a cloud for each new one, and what is left of the others'.
fn follow_missiles(s: &mut State) {
    let (mut missiles, mut trails): (Vec<GuidedMissile>, Vec<Place>) = (Vec::new(), Vec::new());
    for o in objects(MOST_OBJECTS) {
        missiles.extend(o.as_guided_missile());
        trails.extend(o.is_smoke_trail().then(|| place(o)));
    }
    for c in &mut s.clouds {
        let Original::Missile { missile, trail, .. } = &mut c.original else { continue };
        // (A trail's place may be another's once it is gone.)
        *trail = trail.filter(|t| trails.contains(t));
        if !missiles.iter().any(|m| Some(place(*m)) == *missile && m.trail().get().map(place) == *trail) {
            *missile = None;
        }
    }
    for m in missiles {
        let known = s.clouds.iter().any(|c| matches!(c.original, Original::Missile { missile, .. } if missile == Some(place(m))));
        let at = world(m.position());
        if known || s.clouds.len() >= MOST || at.iter().any(|v| !v.is_finite()) {
            continue;
        }
        s.numbers += 1;
        // Over where it hits, which is where it falls.
        let (matrix, _) = transform_values(WORLD_TRANSFORM);
        let (start, way) = (world(m.start()), times(&matrix, point_values(m.direction())));
        let hits: Vector = std::array::from_fn(|k| start[k] + m.reach().get() * way[k]);
        s.clouds.push(Cloud {
            what: What::Missile,
            original: Original::Missile { missile: Some(place(m)), trail: m.trail().get().map(place), last: at },
            number: NUMBER + s.numbers,
            colour: [1.0; 3],
            toward: [0.0; 3],
            age: Some(0.0),
            new: true,
            at: [hits[0], world(GRID_ORIGIN)[1], hits[2]],
            wafts: Vec::new(),
            pace: Pace::new(s.numbers % 2 == 1),
            dice: Dice(s.numbers as u32),
        });
    }
}

/// The clouds of this frame (from fire.rs, `pass`), `gone` seconds after the last.
pub fn burns(now: f64, gone: f32, ways: &Ways) -> Vec<Burn> {
    let grid = crate::state().fire_quality.cloud();
    STATE.with_borrow_mut(|s| {
        s.clouds.retain(|c| c.age.is_none_or(|age| age < c.what.lasts().0));
        follow_missiles(s);
        s.clouds.iter_mut().filter_map(|c| {
            let cell = tall() / grid.tall * c.what.scale();
            if !(cell > 1e-9) || c.age.is_none() {
                return None;
            }
            let metre = grid.tall / METRES_TALL;
            let from = c.what.from(c.toward);
            let middle: Vector = std::array::from_fn(|k| from[k] * grid.low[k] as f32);
            let corner: Vector = std::array::from_fn(|k| c.at[k] - middle[k] * cell);
            let frame = Frame { corner, sides: std::array::from_fn(|k| std::array::from_fn(|i| if i == k { cell } else { 0.0 })) };
            let steps = c.pace.steps(gone);
            let steps = if c.new { steps.max(1) } else { steps };
            let passed = steps as f32 * STEP;
            let mut age = c.age.unwrap_or(0.0);
            let out = match &mut c.original {
                Original::Sprite(_) => {
                    let floor = if c.what == What::Shot { f32::MIN } else { 0.12 };
                    c.wafts.iter_mut().for_each(|w| (0..steps).for_each(|_| w.fly(STEP, floor)));
                    age += passed;
                    c.wafts.iter().filter(|w| age < w.lasts).map(|w| {
                        let (wide, thick) = w.now(age);
                        let at: Vector = std::array::from_fn(|k| middle[k] + w.at[k] * metre);
                        Puff { at: [at[0], at[1], at[2], wide * metre], way: [w.way[0] * metre, w.way[1] * metre, w.way[2] * metre, thick] }
                    }).collect()
                }
                Original::Missile { missile, last, .. } => {
                    let flying = objects(MOST_OBJECTS).filter_map(|o| o.as_guided_missile()).find(|m| Some(place(*m)) == *missile);
                    match flying {
                        Some(m) if steps > 0 => {
                            let at = world(m.position());
                            let [a, b] = [*last, at].map(|p| frame.cells(sub(p, corner)));
                            *last = at;
                            trail(a, b, metre, TRAIL_TOP * grid.low[1] as f32, &mut c.dice)
                        }
                        Some(_) => Vec::new(),
                        None => {
                            age += passed;
                            Vec::new()
                        }
                    }
                }
            };
            c.age = Some(age);
            let (lasts, thins) = c.what.lasts();
            let burn = Burn {
                number: c.number,
                grid,
                new: std::mem::take(&mut c.new),
                steps,
                step: STEP,
                metre,
                time: (now % 600.0) as f32,
                seed: (c.number % 7) as f32 * 4.37,
                strength: 1.0 - ((age - thins) / (lasts - thins)).clamp(0.0, 1.0),
                origin: corner.map(|v| v / cell),
                shift: [0; 3],
                fuel: Fuel::Cloud { puffs: out, middle, colour: c.colour },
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
    use crate::render::fire::Quality;

    #[test]
    fn the_smoke_shot_out_stays_within_its_box() {
        for quality in [Quality::Low, Quality::Medium, Quality::High] {
            let grid = quality.cloud();
            assert!((0..3).all(|k| grid.low[k] % 8 == 0), "{quality:?}");
            let metre = grid.tall / METRES_TALL;
            for seed in 0..50 {
                let turn = seed as f32;
                let toward = [turn.cos(), 0.0, turn.sin()];
                for (what, mut wafts, floor) in [(What::Grenade, bursts(seed, 0.5), 0.12), (What::Shot, puffs_out(seed, toward), f32::MIN)] {
                    assert!(wafts.len() <= PUFFS);
                    let from = what.from(toward);
                    for _ in 0..(0.5 / STEP) as usize {
                        wafts.iter_mut().for_each(|w| w.fly(STEP, floor));
                    }
                    for w in &wafts {
                        let at: Vector = std::array::from_fn(|k| from[k] * grid.low[k] as f32 + w.at[k] * metre);
                        assert!((0..3).all(|k| at[k] >= 0.0 && at[k] <= grid.low[k] as f32), "{quality:?} {what:?}: {at:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_missile_leaves_smoke_only_within_the_box() {
        let mut dice = Dice(5);
        assert!(trail([24.0, 400.0, 24.0], [24.0, 300.0, 24.0], 10.0, 46.0, &mut dice).is_empty(), "far over it");
        let entering = trail([24.0, 100.0, 24.0], [24.0, 30.0, 24.0], 10.0, 46.0, &mut dice);
        assert!(!entering.is_empty() && entering.len() <= PUFFS);
        assert!(entering.iter().all(|p| p.at[1] < 48.0 && p.at[1] > 28.0 && p.way[1] > 0.0), "from its top on, shot back up");
    }
}
