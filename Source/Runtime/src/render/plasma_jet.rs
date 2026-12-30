//! plasma_jet.rs: the volumetric jet of plasma from the Medusa's mouth as she stuns (her Short Attack), and its
//! light, instead of the flat flash there.
//!
//! **The original:** a step of the attack hangs a gun's flash model ("chaingun", two crossed pictures) with the pictures
//! "gas" on her mouth (`Character::hung_gas`), and a later one takes it away: a white-hot jet, streaked along its way and
//! pale lime at its sides, that swings with her head.
//!
//! **Here:** the jet stands where the game would draw its flash (`flash`), and is as long. Puffs shot from there drive a fluid as a flame thrower's do (fire.rs, fire.metal, `FIRE_JET`), but tight, fast
//! and without weight (`FIRE_PLASMA`): it only glows and hides nothing, white in its core, and what the air tears off its sides is gone
//! in a moment. It lights what is around it as a shot does (lights.rs, `flash`): the scenery, the bodies with
//! their shadows, the mist.
//!
//! When and where there is none, as fire.rs; `--no-volumetric-fire` turns it off too, and `--no-effect-lights` the
//! light on the scenery and the bodies.

use std::cell::{Cell, RefCell};

use bridge::Flow;
use bridge::characters::{Character, WEAPON_DRAW, character_draw};
use bridge::models::{MESH_TRANSFORM, Model};

use crate::render::fire::{Burn, Frame, Fuel, METRES_TALL, PUFFS, Pace, Puff, STEP, Vector, Ways, follow, length, wanted, followed};
use crate::render::fire_burst::{Dice, tall};
use crate::render::lights::{self, Flash};
use crate::render::shadows::map::transform_values;

/// The first of the jets' numbers among the fires' (`Burn::number`).
pub const NUMBER: u64 = 6 << 32;
/// The most jets at once; more keep the game's flash.
const MOST: usize = 2;
/// How long the flash's model is, along its x axis from the tip to her mouth (its mesh has a scale of 8 of its own, not in the matrix yet).
const FLASH: f32 = 320.0;
/// How fast it leaves her mouth (metres / s) and how long it glows (seconds): as long as the game's flash is seen.
const SPEED: f32 = 11.0;
const LIFE: f32 = 0.14;
/// How wide it is at her mouth, and by how much more at its end, in metres from its middle.
const WIDE: [f32; 2] = [0.075, 0.19];
/// How soon what flies is back in line with her mouth as her head swings (1 / s): a jet, not a hose.
const STIFF: f32 = 22.0;
/// How far a puff strays from the way she aims (to each side, for a length of 1).
const STRAYS: f32 = 0.018;
/// How long the fluid is followed after its last puff, in seconds.
const AFTER: f32 = 0.6;
/// How soon its light is at its brightest and gone again, in seconds.
const RISES: f32 = 0.08;
const DIMS: f32 = 0.22;
/// Its light: the colour and strength (as a `Light`'s), how far along the jet and over it it is (metres),
/// and how far it reaches in the mist (game pixels at the ground).
const LIGHT: [f32; 3] = [0.92, 1.0, 0.5];
const BRIGHT: f32 = 1.5;
const LIGHT_ALONG: f32 = 0.45;
const LIGHT_OVER: f32 = 0.2;
const LIGHT_REACH: f32 = 50.0;

/// A puff of plasma in the world: where it is, where it flies (a second), and since when (seconds).
#[derive(Clone, Copy, Debug)]
struct Flying {
    at: Vector,
    way: Vector,
    age: f32,
}

struct Jet {
    who: Character,
    number: u64,
    /// The game drew its flash since the last frame.
    asked: bool,
    /// Her mouth and the way out of it (a length of 1), in the world, from the game's flash.
    mouth: Vector,
    toward: Vector,
    /// Seconds since it began, and since it ended.
    age: f32,
    ended: Option<f32>,
    /// The youngest first.
    flying: Vec<Flying>,
    pace: Pace,
    corner: Option<[i32; 3]>,
    dice: Dice,
}

impl Jet {
    /// How bright it is, 0 to 1.
    fn power(&self) -> f32 {
        let left = 1.0 - (self.ended.unwrap_or(0.0) / DIMS).clamp(0.0, 1.0);
        (self.age / RISES).clamp(0.0, 1.0) * left * left
    }
    /// A step on: what flies goes on, and a new puff leaves her mouth. `metre`: the world's units in one.
    fn step(&mut self, metre: f32) {
        self.age += STEP;
        let back = if self.ended.is_none() { 1.0 - (-STIFF * STEP).exp() } else { 0.0 };
        for p in &mut self.flying {
            p.age += STEP;
            let far = SPEED * metre * p.age;
            for k in 0..3 {
                p.way[k] += back * (SPEED * metre * self.toward[k] - p.way[k]);
                p.at[k] += STEP * p.way[k];
                p.at[k] += back * (self.mouth[k] + far * self.toward[k] - p.at[k]);
            }
        }
        self.flying.retain(|p| p.age < LIFE);
        match &mut self.ended {
            Some(ended) => *ended += STEP,
            None => {
                let way = self.toward.map(|v| SPEED * metre * (v + self.dice.between(-STRAYS, STRAYS)));
                self.flying.insert(0, Flying { at: self.mouth, way, age: 0.0 });
            }
        }
    }
}

#[derive(Default)]
struct State {
    jets: Vec<Jet>,
    numbers: u64,
    /// The renderer's last pass was done: without one the game's flash is drawn.
    passed: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    /// Whose drawing goes on, and her flash's model.
    static DRAWN: Cell<Option<(Character, Model)>> = const { Cell::new(None) };
}

pub fn new_location() {
    STATE.with_borrow_mut(|s| s.jets.clear());
}

/// The renderer's pass was done, or could not be.
pub fn passed(done: bool) {
    STATE.with_borrow_mut(|s| s.passed = done);
}

/// Hook on `character_draw`, around `draw`, all else that hooks it: notes the Medusa's flash, for `flash`.
pub fn around(this: Character, draw: impl FnOnce() -> Flow<()>) -> Flow<()> {
    let Some(flash) = this.hung_gas().filter(|_| followed()) else { return draw() };
    DRAWN.set(flash.model().get().map(|model| (this, model)));
    if matches!(draw(), Flow::RunOriginal) {
        character_draw::original(this);
    }
    DRAWN.set(None);
    Flow::Done(())
}

/// Hook on `object_draw`, before it: true where a model is the flash on the Medusa's mouth and the jet is drawn for it.
/// Its place is set by then.
pub fn flash(model: Model) -> bool {
    let Some((who, _)) = DRAWN.get().filter(|(_, flash)| *flash == model && bridge::caller() == WEAPON_DRAW) else { return false };
    let (matrix, tip) = transform_values(MESH_TRANSFORM);
    let along = [matrix[0], matrix[3], matrix[6]];
    let long = length(along);
    let mouth: Vector = std::array::from_fn(|k| tip[k] + FLASH * along[k]);
    if !(long > 1e-9) || mouth.iter().chain(&along).any(|v| !v.is_finite()) {
        return false;
    }
    let toward = along.map(|v| -v / long);
    STATE.with_borrow_mut(|s| {
        if let Some(jet) = s.jets.iter_mut().find(|j| j.who == who && j.ended.is_none()) {
            (jet.asked, jet.mouth, jet.toward) = (true, mouth, toward);
        } else if s.jets.len() < MOST {
            s.numbers += 1;
            s.jets.push(Jet { who, number: NUMBER + s.numbers, asked: true, mouth, toward, age: 0.0, ended: None, flying: Vec::new(), pace: Pace::new(s.numbers % 2 == 1), corner: None, dice: Dice(s.numbers as u32 ^ 0x1f83_d9ab) });
        } else {
            return false;
        }
        s.passed && wanted()
    })
}

/// The box's corner wanted, in cells: around what flies and where her mouth now sends it.
fn corner_for(mouth: Vector, toward: Vector, flying: &[Flying], metre: f32, cell: f32, low: [usize; 3]) -> Vector {
    let end: Vector = std::array::from_fn(|k| mouth[k] + SPEED * LIFE * metre * toward[k]);
    let all = || flying.iter().map(|p| p.at).chain([mouth, end]);
    std::array::from_fn(|k| 0.5 * (all().map(|p| p[k]).fold(f32::MAX, f32::min) + all().map(|p| p[k]).fold(f32::MIN, f32::max)) / cell - 0.5 * low[k] as f32)
}

/// The jets of this frame (from fire.rs, `pass`), `gone` seconds after the last.
pub fn burns(now: f64, gone: f32, ways: &Ways) -> Vec<Burn> {
    let grid = crate::state().fire_quality.plasma();
    STATE.with_borrow_mut(|s| {
        s.jets.retain(|j| j.ended.is_none_or(|e| e < AFTER));
        if s.jets.is_empty() {
            return Vec::new();
        }
        let (metre, cell) = (tall() / METRES_TALL, tall() / grid.tall);
        if !(cell > 1e-9) {
            return Vec::new();
        }
        s.jets.iter_mut().filter_map(|j| {
            if !std::mem::take(&mut j.asked) && j.ended.is_none() {
                j.ended = Some(0.0);
            }
            let new = j.corner.is_none();
            let steps = j.pace.steps(gone);
            let steps = if new { steps.max(1) } else { steps };
            (0..steps).for_each(|_| j.step(metre));
            // The box moves only with a step, which takes the gas along.
            let before = j.corner;
            if steps > 0 && (j.ended.is_none() || new) {
                j.corner = Some(follow(before, corner_for(j.mouth, j.toward, &j.flying, metre, cell, grid.low)));
            }
            let corner = j.corner?;
            let shift: [i32; 3] = before.map_or([0; 3], |b| std::array::from_fn(|k| corner[k] - b[k]));
            let far = (0..3).any(|k| shift[k].unsigned_abs() as usize > grid.low[k] / 2);
            let cells = grid.tall / METRES_TALL;
            let within = |p: Vector| -> Vector { std::array::from_fn(|k| p[k] / cell - corner[k] as f32) };
            let puffs = j.flying.iter().take(PUFFS).map(|p| {
                let (at, way, age) = (within(p.at), p.way.map(|v| v / cell), p.age / LIFE);
                Puff { at: [at[0], at[1], at[2], (WIDE[0] + WIDE[1] * age) * cells], way: [way[0], way[1], way[2], age] }
            }).collect();
            let burn = Burn {
                number: j.number,
                grid,
                new: new || far,
                steps,
                step: STEP,
                metre: cells,
                time: (now % 600.0) as f32,
                seed: (j.number % 7) as f32 * 4.37,
                strength: 1.0,
                origin: corner.map(|v| v as f32),
                shift: if far { [0; 3] } else { shift },
                fuel: Fuel::Plasma { puffs, life: LIFE, mouth: within(j.mouth), toward: j.toward },
                frame: Frame { corner: corner.map(|v| v as f32 * cell), sides: std::array::from_fn(|k| std::array::from_fn(|i| if i == k { cell } else { 0.0 })) },
                seen: [[0.0; 3], grid.low.map(|n| n as f32)],
            };
            burn.reach(ways).is_some().then_some(burn)
        }).collect()
    })
}

/// The jets' light, as lights of this frame (lights.rs, `pass`).
pub fn light() {
    STATE.with_borrow(|s| {
        if s.jets.is_empty() || !s.passed {
            return;
        }
        let Some(ways) = Ways::now() else { return };
        let now = crate::state().frame_time().as_secs_f64();
        let metre = tall() / METRES_TALL;
        for j in &s.jets {
            let flicker = 0.92 + 0.08 * ((now * 71.0).sin() * (now * 29.3).cos()) as f32;
            let strength = BRIGHT * j.power() * flicker;
            let at = std::array::from_fn(|k| j.mouth[k] + metre * (LIGHT_ALONG * j.toward[k] + if k == 1 { LIGHT_OVER } else { 0.0 }));
            if strength > 0.01 && let Some([x, y, z]) = ways.screen(at) {
                lights::flash(Flash { at: [x, y], z, colour: LIGHT.map(|c| c * strength), reach: LIGHT_REACH, shot: true, shocked: None });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::fire::Quality;

    #[test]
    fn the_jet_stays_within_its_box() {
        for quality in [Quality::Low, Quality::Medium, Quality::High] {
            let grid = quality.plasma();
            let cell = METRES_TALL / grid.tall;
            for turn in 0..32 {
                let (s, c) = (turn as f32 * 0.2).sin_cos();
                for down in [-0.7f32, -0.3, 0.0, 0.4] {
                    let level = (1.0 - down * down).sqrt();
                    let (mouth, toward) = ([3.0, 1.7, -2.0], [level * c, down, level * s]);
                    let corner = corner_for(mouth, toward, &[], 1.0, cell, grid.low);
                    for far in [0.0, SPEED * LIFE] {
                        let at: Vector = std::array::from_fn(|k| (mouth[k] + far * toward[k]) / cell - corner[k]);
                        assert!((0..3).all(|k| at[k] > 3.0 && at[k] < grid.low[k] as f32 - 3.0), "{quality:?}: {at:?} in {:?}", grid.low);
                    }
                }
            }
        }
        assert!((LIFE / STEP).ceil() as usize + 1 <= PUFFS);
    }
}
