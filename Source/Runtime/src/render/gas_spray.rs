//! gas_spray.rs: volumetric gas from the Medusa's mouth as she stuns (her Short Attack), and its light, instead of
//! the flat yellow flash.
//!
//! **The original:** the step before the hit hangs a gun's flash model ("chaingun") with the pictures "gas" on her
//! mouth (`Character::hung_gas`), and a later one takes it away. It turns with her head, past whom she hits.
//!
//! **Here:** as long as it hangs there, puffs of gas (`Whiff`) are shot from her mouth at the target and drive a
//! fluid of cold smoke (fire.rs, fire.metal, `FIRE_COLD`; smoke_cloud.rs has the others) in a box that stands
//! between them. They splash off whom she hits (`Body`): nothing stops the fluid itself, which was lost to sight within a
//! large creature. The gas glows by itself, the most at her mouth, and thins out once she is done. It
//! lights what is around it as a shot does (lights.rs, `flash`): the scenery, the bodies with their shadows, the mist.
//!
//! When and where there is none, as fire.rs; `--no-volumetric-fire` turns it off too, and `--no-effect-lights` the
//! light on the scenery and the bodies.

use std::cell::RefCell;

use bridge::battle::{GRID, GRID_ORIGIN};
use bridge::characters::{Character, MEDUSA_MOUTH, character_draw};
use bridge::world::WorldObject;
use bridge::Flow;

use crate::render::blast_fire::squares_in_world;
use crate::render::fire::{Burn, Frame, Fuel, METRES_TALL, PUFFS, Pace, Puff, STEP, Vector, Ways, length, sub, wanted};
use crate::render::fire_burst::{Dice, tall, world, world_of};
use crate::render::lights::{self, Flash};

/// The first of the sprays' numbers among the fires' (`Burn::number`).
pub const NUMBER: u64 = 6 << 32;
/// The most sprays at once; more keep the game's flash.
const MOST: usize = 2;
/// The world's metres in one of the fluid's: a box about half as large as a grenade's cloud has.
const SCALE: f32 = 0.55;
/// Where in its box (0 to 1) her mouth is: this far back from the middle, and at the most this high.
const BACK: f32 = 0.24;
const HIGH: f32 = 0.6;
/// How fast the gas leaves her mouth and how much the air slows it (the fluid's metres / s; 1 / s): some 1.3 of the
/// world's metres while it gives off gas.
const SPEED: f32 = 7.8;
const SLOWS: f32 = 2.2;
/// How long a puff gives off gas, in seconds: all that do fit into `PUFFS`, one each step.
const LASTS: f32 = 0.5;
/// How wide a puff is at her mouth and in the end, from its middle (the fluid's metres).
const WIDE: [f32; 2] = [0.1, 0.4];
/// How high over the ground she aims, in metres.
const AIM_HIGH: f32 = 1.1;
/// How wide a body is that the gas splashes off, from its middle, for each square it covers in a row (metres); how much
/// of its speed is left then, and how soon it is out of the body (1 / s).
const STOUT: f32 = 0.34;
const SPLASHED: f32 = 0.85;
const LEAVES: f32 = 14.0;
/// How far the spray swings to each side (radians), and how often (a second).
const SWINGS: f32 = 0.16;
const SWING: f32 = 1.1;
/// Once she is done: how long the gas is followed, from when on it thins out, and how soon its glow is gone (seconds).
const AFTER: f32 = 1.5;
const THINS: f32 = 0.15;
const DIMS: f32 = 0.45;
/// How soon the spray is at its brightest, in seconds.
const RISES: f32 = 0.12;
/// The gas's colour (linear) and how strongly it glows.
const COLOUR: Vector = [0.72, 0.88, 0.035];
const GLOW: f32 = 9.0;
/// Its light: the colour and strength (as a `Light`'s), how far before and over her mouth it is, clear of whom she hits (metres), and how far it reaches in the
/// mist (game pixels at the ground).
const LIGHT: [f32; 3] = [0.84, 1.0, 0.18];
const BRIGHT: f32 = 1.25;
const LIGHT_AHEAD: f32 = 0.3;
const LIGHT_OVER: f32 = 0.35;
const LIGHT_REACH: f32 = 46.0;

/// Whom she sprays: an upright post, by its middle over the ground and how wide it is from there (the fluid's metres
/// from the box's corner).
#[derive(Clone, Copy, Debug)]
struct Body {
    at: [f32; 2],
    wide: f32,
}

/// A puff of gas shot from her mouth, in the fluid's metres from the box's corner (y up).
#[derive(Clone, Copy, Debug)]
struct Whiff {
    at: Vector,
    way: Vector,
    age: f32,
    /// How much wider than usual it is.
    size: f32,
    /// Which way around the body it goes (-1 or 1), and how much of its speed goes up there (0 to 1).
    around: f32,
    up: f32,
}

impl Whiff {
    /// `gone` seconds further on, over the ground and around `body`.
    fn fly(&mut self, gone: f32, body: Body) {
        let slower = (-SLOWS * gone).exp();
        self.way = self.way.map(|v| v * slower);
        let off = [self.at[0] - body.at[0], self.at[2] - body.at[1]];
        let far = off[0].hypot(off[1]).max(1e-3);
        let out = off.map(|v| v / far);
        let into = -(self.way[0] * out[0] + self.way[2] * out[1]);
        if far < body.wide {
            if into > 0.0 {
                // What flew at it goes along it.
                let speed = SPLASHED * length(self.way);
                let level = speed * (1.0 - self.up * self.up).max(0.0).sqrt();
                self.way = [-self.around * level * out[1], speed * self.up, self.around * level * out[0]];
            }
            let push = (body.wide - far) * (1.0 - (-LEAVES * gone).exp());
            self.at[0] += push * out[0];
            self.at[2] += push * out[1];
        }
        self.at = std::array::from_fn(|k| self.at[k] + gone * self.way[k]);
        self.at[1] = self.at[1].max(0.1);
        self.age += gone;
    }
    /// How wide it is and how thick its gas.
    fn now(&self) -> (f32, f32) {
        let share = (self.age / LASTS).clamp(0.0, 1.0);
        (self.size * (WIDE[0] + (WIDE[1] - WIDE[0]) * share), 0.6 * (1.0 - share))
    }
}

struct Spray {
    who: Character,
    number: u64,
    /// The square she aims at, and the way there over the battle's grid (squares).
    to: (i32, i32),
    way: [f32; 2],
    /// Where she aims, in the world, and how wide the body there is from its middle (metres), from the first frame on.
    target: Vector,
    wide: f32,
    /// The game drew the flash since the last frame.
    asked: bool,
    /// Seconds since it began, and since it ended.
    age: f32,
    ended: Option<f32>,
    /// Where her mouth is and where it sends the gas (a length of 1), in the world.
    mouth: Vector,
    toward: Vector,
    /// The box's corner in the world, from the first frame on.
    corner: Option<Vector>,
    whiffs: Vec<Whiff>,
    pace: Pace,
    dice: Dice,
}

impl Spray {
    /// How bright the gas is made to glow, 0 to 1.
    fn power(&self) -> f32 {
        let on = (self.age / RISES).clamp(0.0, 1.0);
        let left = 1.0 - (self.ended.unwrap_or(0.0) / DIMS).clamp(0.0, 1.0);
        on * left * left
    }
}

#[derive(Default)]
struct State {
    sprays: Vec<Spray>,
    numbers: u64,
    /// The last attack: whose, and its squares.
    attack: Option<(WorldObject, (i32, i32), (i32, i32))>,
    /// The renderer's last pass was done: without one the game's flash is drawn.
    passed: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn new_location() {
    STATE.with_borrow_mut(|s| {
        s.sprays.clear();
        s.attack = None;
    });
}

/// The renderer's pass was done, or could not be.
pub fn passed(done: bool) {
    STATE.with_borrow_mut(|s| s.passed = done);
}

/// Hook on `attack_effect_start`, before it: whom an attacker aims at (it starts in the tick that hangs the flash).
pub fn attack_starts(attacker: Option<WorldObject>, from: (i32, i32), to: (i32, i32)) {
    STATE.with_borrow_mut(|s| s.attack = attacker.map(|a| (a, from, to)));
}

/// Hook on `character_draw`, around `draw`, all else that hooks it: the Medusa without the flash on her mouth while the gas
/// stands for it.
pub fn without_flash(this: Character, draw: impl FnOnce() -> Flow<()>) -> Flow<()> {
    let Some(flash) = this.hung_gas().filter(|_| wanted() && !crate::render::enemy_pictures::recording() && sprays(this)) else { return draw() };
    let model = flash.model().get();
    flash.model().set(0);
    if matches!(draw(), Flow::RunOriginal) {
        character_draw::original(this);
    }
    flash.model().set(model);
    Flow::Done(())
}

/// `who` sprays in this frame; false where the game's flash is to be drawn.
fn sprays(who: Character) -> bool {
    STATE.with_borrow_mut(|s| {
        if let Some(spray) = s.sprays.iter_mut().find(|p| p.who == who && p.ended.is_none()) {
            spray.asked = true;
            return s.passed;
        }
        let Some((_, from, to)) = s.attack.filter(|(attacker, ..)| *attacker == who.object()) else { return false };
        if s.sprays.len() >= MOST {
            return false;
        }
        s.numbers += 1;
        s.sprays.push(Spray {
            who, number: NUMBER + s.numbers, to, way: [(to.0 - from.0) as f32, (to.1 - from.1) as f32], asked: true, age: 0.0, ended: None,
            target: [0.0; 3], wide: STOUT, mouth: [0.0; 3], toward: [0.0; 3], corner: None, whiffs: Vec::new(), pace: Pace::new(s.numbers % 2 == 1), dice: Dice(s.numbers as u32 ^ 0x1f83_d9ab),
        });
        s.passed
    })
}

/// Where the fighter on a square stands, in the world, and how many squares it covers: a large one's body is over none of
/// their middles.
fn body_on(square: (i32, i32)) -> Option<(Vector, usize)> {
    let grid = GRID.get()?;
    let on = |x: i32, y: i32| grid.cell(x, y).and_then(|c| c.unit);
    let unit = on(square.0, square.1)?;
    let [x, y, z, _] = unit.as_character()?.placement()?;
    let covers = (-3..=3).flat_map(|i| (-3..=3).map(move |j| (i, j))).filter(|(i, j)| on(square.0 + i, square.1 + j) == Some(unit)).count();
    Some((world_of([x.get(), y.get(), z.get()]), covers)).filter(|(p, _)| p.iter().all(|v| v.is_finite()))
}

/// The middle of a square of the battle's grid, in the world.
fn middle_of(square: (i32, i32)) -> Vector {
    let (origin, sides) = squares_in_world();
    std::array::from_fn(|k| origin[k] + (square.0 as f32 + 0.5) * sides[0][k] + (square.1 as f32 + 0.5) * sides[1][k])
}

/// Where the gas goes from `mouth` (a length of 1): at the `target`, and never far off `ahead`, the way of the attack.
fn aim(mouth: Vector, target: Vector, ahead: Vector) -> Vector {
    let to = sub(target, mouth);
    // (She leans over whom she hits: what is left of the way may point anywhere.)
    let along = to[0] * ahead[0] + to[2] * ahead[2];
    let level = along.max(0.3 * length(to)).max(1e-6);
    let aside = [to[0] - ahead[0] * along, to[2] - ahead[2] * along];
    let most = (1.5 * level / aside[0].hypot(aside[1]).max(1e-6)).min(1.0);
    let way = [ahead[0] * level + most * aside[0], to[1].clamp(-0.6 * level, 0.25 * level), ahead[2] * level + most * aside[1]];
    let long = length(way);
    way.map(|v| v / long)
}

/// `way` turned by `angle` about the way up.
fn turned(way: Vector, angle: f32) -> Vector {
    let (s, c) = angle.sin_cos();
    [c * way[0] - s * way[2], way[1], s * way[0] + c * way[2]]
}

/// The sprays of this frame (from fire.rs, `pass`), `gone` seconds after the last.
pub fn burns(now: f64, gone: f32, ways: &Ways) -> Vec<Burn> {
    let grid = crate::state().fire_quality.cloud();
    STATE.with_borrow_mut(|s| {
        s.sprays.retain(|p| p.ended.is_none_or(|e| e < AFTER));
        if s.sprays.is_empty() {
            return Vec::new();
        }
        let (ground, metre) = (world(GRID_ORIGIN)[1], tall() / METRES_TALL);
        let cell = tall() / grid.tall * SCALE;
        if !(cell > 1e-9) {
            return Vec::new();
        }
        // The box, in the fluid's metres.
        let room = grid.low.map(|n| n as f32 * METRES_TALL / grid.tall);
        s.sprays.iter_mut().filter_map(|p| {
            if !std::mem::take(&mut p.asked) && p.ended.is_none() {
                p.ended = Some(0.0);
            }
            if p.ended.is_none() && let Some(mouth) = p.who.attachment_point(MEDUSA_MOUTH).map(world_of) {
                let ahead = crate::render::smoke_cloud::over_grid(p.way);
                if p.corner.is_none() {
                    let ([x, _, z], squares) = body_on(p.to).unwrap_or_else(|| (middle_of(p.to), 1));
                    p.target = [x, ground + AIM_HIGH * metre, z];
                    p.wide = STOUT * (squares as f32).sqrt();
                }
                (p.mouth, p.toward) = (mouth, aim(mouth, p.target, ahead));
            }
            let new = p.corner.is_none();
            if new {
                if length(p.toward) < 0.5 {
                    return None;
                }
                let size = room.map(|r| r * SCALE * metre);
                p.corner = Some([
                    p.mouth[0] - (0.5 - BACK * p.toward[0]) * size[0],
                    ground.max(p.mouth[1] - HIGH * size[1]),
                    p.mouth[2] - (0.5 - BACK * p.toward[2]) * size[2],
                ]);
            }
            let corner = p.corner?;
            let steps = p.pace.steps(gone);
            let steps = if new { steps.max(1) } else { steps };
            let from: Vector = std::array::from_fn(|k| (p.mouth[k] - corner[k]) / (SCALE * metre));
            let body = Body { at: [0, 2].map(|k| (p.target[k] - corner[k]) / (SCALE * metre)), wide: p.wide / SCALE };
            for _ in 0..steps {
                p.whiffs.iter_mut().for_each(|w| w.fly(STEP, body));
                p.whiffs.retain(|w| w.age < LASTS);
                p.age += STEP;
                match &mut p.ended {
                    Some(ended) => *ended += STEP,
                    None => {
                        let swing = SWINGS * (std::f32::consts::TAU * SWING * p.age).sin();
                        let way = turned(p.toward, swing + p.dice.between(-0.09, 0.09));
                        let speed = SPEED * p.dice.between(0.8, 1.05);
                        let up = p.dice.between(-0.09, 0.09);
                        p.whiffs.push(Whiff { at: from, way: [speed * way[0], speed * (way[1] + up), speed * way[2]], age: 0.0, size: p.dice.between(0.8, 1.25), around: if p.dice.roll() < 0.5 { -1.0 } else { 1.0 }, up: p.dice.between(-0.1, 0.6) });
                    }
                }
            }
            let cells = grid.tall / METRES_TALL;
            let puffs = p.whiffs.iter().rev().take(PUFFS).map(|w| {
                let (wide, thick) = w.now();
                Puff { at: [w.at[0] * cells, w.at[1] * cells, w.at[2] * cells, wide * cells], way: [w.way[0] * cells, w.way[1] * cells, w.way[2] * cells, thick] }
            }).collect();
            let burn = Burn {
                number: p.number,
                grid,
                new,
                steps,
                step: STEP,
                metre: cells,
                time: (now % 600.0) as f32,
                seed: (p.number % 7) as f32 * 4.37,
                strength: 1.0 - ((p.ended.unwrap_or(0.0) - THINS) / (AFTER - THINS)).clamp(0.0, 1.0),
                origin: corner.map(|v| v / cell),
                shift: [0; 3],
                fuel: Fuel::Cloud { puffs, middle: from.map(|v| v * cells), colour: COLOUR, glow: (GLOW * p.power()).max(1e-3) },
                frame: Frame { corner, sides: std::array::from_fn(|k| std::array::from_fn(|i| if i == k { cell } else { 0.0 })) },
                seen: [[0.0; 3], grid.low.map(|n| n as f32)],
            };
            burn.reach(ways).is_some().then_some(burn)
        }).collect()
    })
}

/// The sprays' light, as lights of this frame (lights.rs, `pass`).
pub fn light() {
    STATE.with_borrow(|s| {
        if s.sprays.is_empty() || !s.passed {
            return;
        }
        let Some(ways) = Ways::now() else { return };
        let now = crate::state().frame_time().as_secs_f64();
        let metre = tall() / METRES_TALL;
        for p in s.sprays.iter().filter(|p| p.corner.is_some()) {
            let flicker = 0.9 + 0.1 * ((now * 31.0).sin() * (now * 13.7).cos()) as f32;
            let strength = BRIGHT * p.power() * flicker;
            let at = std::array::from_fn(|k| p.mouth[k] + metre * (LIGHT_AHEAD * p.toward[k] + if k == 1 { LIGHT_OVER } else { 0.0 }));
            if strength > 0.01 && let Some([x, y, z]) = ways.screen(at) {
                lights::flash(Flash { at: [x, y], z, colour: LIGHT.map(|c| c * strength), reach: LIGHT_REACH });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::fire::Quality;

    #[test]
    fn she_sprays_at_her_target() {
        let ahead = [1.0, 0.0, 0.0];
        let near = |a: Vector, b: Vector| length(sub(a, b)) < 1e-3;
        assert!(near(aim([0.0, 1.0, 0.0], [1.0, 1.0, 0.0], ahead), ahead));
        let down = aim([0.0, 1.4, 0.0], [1.0, 1.0, 0.0], ahead);
        assert!(down[1] < -0.3 && (length(down) - 1.0).abs() < 1e-3);
        // Her head is over the target, or past it: still ahead.
        for mouth in [[1.0, 1.3, 0.1], [1.4, 1.3, -0.2]] {
            let way = aim(mouth, [1.0, 1.1, 0.0], ahead);
            assert!(way[0] > 0.5 && way.iter().all(|v| v.is_finite()), "{way:?}");
        }
    }

    #[test]
    fn the_gas_splashes_off_a_body() {
        let body = Body { at: [3.0, 2.0], wide: 1.0 };
        for around in [-1.0, 1.0] {
            let mut whiff = Whiff { at: [1.0, 1.5, 2.0], way: [SPEED, 0.0, 0.0], age: 0.0, size: 1.0, around, up: 0.3 };
            while whiff.age < LASTS {
                whiff.fly(STEP, body);
                assert!((whiff.at[0] - 3.0).hypot(whiff.at[2] - 2.0) > 0.7, "{whiff:?}");
            }
            assert!((whiff.at[2] - 2.0) * around < -0.4 && whiff.at[1] > 1.5, "around it to one side, and up: {whiff:?}");
        }
    }

    #[test]
    fn the_gas_stays_within_its_box() {
        for quality in [Quality::Low, Quality::Medium, Quality::High] {
            let grid = quality.cloud();
            let room = grid.low.map(|n| n as f32 * METRES_TALL / grid.tall);
            for turn in 0..16 {
                let toward = turned([1.0, 0.0, 0.0], turn as f32 * 0.4);
                let way = turned(toward, SWINGS + 0.09).map(|v| 1.05 * SPEED * v);
                let from: Vector = std::array::from_fn(|k| if k == 1 { HIGH * room[1] } else { (0.5 - BACK * toward[k]) * room[k] });
                // Past a body, and off a large one half a metre away.
                for (far, wide) in [(9.0, 0.3), (0.5 / SCALE + 1.0, 2.0 * STOUT / SCALE)] {
                    let body = Body { at: [from[0] + far * toward[0], from[2] + far * toward[2]], wide };
                    let mut whiff = Whiff { at: from, way, age: 0.0, size: 1.0, around: 1.0, up: 0.5 };
                    while whiff.age < LASTS {
                        whiff.fly(STEP, body);
                    }
                    assert!((0..3).all(|k| whiff.at[k] > 0.0 && whiff.at[k] < room[k]), "{quality:?}: {:?} in {room:?}", whiff.at);
                }
            }
        }
        assert!((LASTS / STEP).ceil() as usize <= PUFFS);
    }
}
