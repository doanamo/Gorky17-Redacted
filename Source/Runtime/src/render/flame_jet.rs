//! flame_jet.rs: volumetric fire from a flame thrower, and from the Reverend Insect who breathes it, instead
//! of the row of flat "flame2" sprites.
//!
//! **The original:** a hand stream (`HandStream`) starts a particle at the muzzle every tick, which flies
//! straight on for 16 ticks (the insect's `HandSpray` does the same over a shorter way), while the shooter swings the weapon across the squares it hits; a sprite is
//! drawn on each, blue at first, then white, then yellow.
//!
//! **Here:** the game's particles are the puffs of fuel that drive a fluid of the third kind (fire.rs,
//! fire.metal, `FIRE_JET`): each pushes the air along its way and burns, wider and more ragged the
//! older it is. So the flame goes where the game's goes, as far and as fast, but rolls, tears and
//! rises as burning gas does, and what has left the weapon burns out after it. The box stands
//! in the world and follows the flame in whole cells, as a body's.
//!
//! The same particles shed embers (embers.rs) and set the squares they pass on fire (blast_fire.rs).
//!
//! When and where there is none, as fire.rs; `--no-volumetric-fire` turns it off too.

use std::cell::RefCell;

use bridge::{Flow, Place};
use bridge::battle::{GRID_X_AXIS, GRID_Y_AXIS};
use bridge::effects::{HAND_SPRAY_LIFE, HAND_SPRAY_MOST, HAND_STREAM_LIFE, HAND_STREAM_MOST, HandSpray, HandStream, StreamMouth, StreamParticle};
use bridge::models::WORLD_TRANSFORM;

use crate::render::fire::{Burn, Frame, Fuel, METRES_TALL, PUFFS, Pace, Puff, STEP, Vector, Ways, follow, length, sub, times, wanted, followed};
use crate::render::shadows::map::{point_values, transform_values};

/// The first of the flames' numbers among the fires' (`Burn::number`).
pub const NUMBER: u64 = 1 << 32;
/// The most flames at once; more keep the game's sprites.
const MOST: usize = 2;
/// How long a flame is followed after its stream ended, in seconds.
const AFTER: f64 = 1.2;
/// How far beyond the box its light is drawn, in metres (fire.metal, `FIRE_REACH`).
pub const BEYOND: f32 = 1.7;
/// The game's ticks in a second.
const TICKS: f32 = 30.0;
/// How many tiles are as long as a man is tall (as ground_fire.rs).
const TILES_TALL: f32 = 2.0;
/// How wide a puff is as it leaves the muzzle, and by how much more at its end, in metres from its middle.
const WIDE: [f32; 2] = [0.055, 0.35];

/// A particle of a stream in the world: where it is, where it flies (a second), how much of its life is over.
#[derive(Clone, Copy, Debug)]
pub struct Flying {
    pub at: Vector,
    pub way: Vector,
    pub age: f32,
}

struct Flame {
    /// Its stream, by the place of its particles.
    stream: Place,
    number: u64,
    /// The game drew it since the last frame, and when it last did.
    asked: bool,
    burned: f64,
    /// Its particles from the muzzle on.
    flying: Vec<Flying>,
    /// Where its muzzle last was, in the world, and how long its particles fly in seconds.
    muzzle: Vector,
    life: f32,
    pace: Pace,
    corner: Option<[i32; 3]>,
}

#[derive(Default)]
struct State {
    flames: Vec<Flame>,
    numbers: u64,
    /// The renderer's last pass was done: without one the game's sprites are drawn.
    passed: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn new_location() {
    STATE.with_borrow_mut(|s| s.flames.clear());
}

/// The renderer's pass was done, or could not be.
pub fn passed(done: bool) {
    STATE.with_borrow_mut(|s| s.passed = done);
}

/// The particles of a stream (its youngest first) that still fly, of a life of `life` ticks, in the
/// world, from its muzzle on.
fn flying(particles: impl Iterator<Item = StreamParticle>, mouth: Option<StreamMouth>, life: i32) -> Vec<Flying> {
    let (matrix, translation) = transform_values(WORLD_TRANSFORM);
    let world = |p: Vector| -> Vector { let p = times(&matrix, p); std::array::from_fn(|k| p[k] + translation[k]) };
    let mouth = mouth.map(|m| world(point_values(m.point())));
    let mut all: Vec<Flying> = Vec::new();
    for p in particles {
        let left = p.left().get();
        if left <= 0 {
            continue;
        }
        let at = world(point_values(p.position()));
        let way = times(&matrix, point_values(p.velocity())).map(|v| v * TICKS);
        let fast = length(way);
        if !(fast > 1e-9) || at.iter().chain(&way).any(|v| !v.is_finite()) {
            continue;
        }
        // Its age between the ticks too, by how far it has come.
        let counted = 1.0 - left as f32 / life as f32;
        let flown = mouth.map_or(counted, |m| length(sub(at, m)) / fast * TICKS / life as f32);
        let age = flown.clamp(counted - 2.0 / life as f32, counted + 2.0 / life as f32).clamp(0.0, 1.0);
        // While the weapon fires the flame begins at its very muzzle.
        if let Some(m) = mouth.filter(|m| all.is_empty() && left + 2 >= life && length(sub(at, *m)) > 1e-3 * fast) {
            all.push(Flying { at: m, way, age: 0.0 });
        }
        all.push(Flying { at, way, age });
    }
    all
}

/// Hook on `hand_stream_draw`: where the stream's particles are, and none of the game's sprites on them.
pub fn draw(this: HandStream) -> Flow<()> {
    let count = this.count().get().min(HAND_STREAM_MOST);
    drawn((0..count).rev().map(|i| this.particle(i)), this.mouth().get(), HAND_STREAM_LIFE.get(), this.particle(0).position().x().place())
}

/// The same on `hand_spray_draw`.
pub fn draw_spray(this: HandSpray) -> Flow<()> {
    let count = this.count().get().min(HAND_SPRAY_MOST);
    drawn((0..count).rev().map(|i| this.particle(i)), this.mouth().get(), HAND_SPRAY_LIFE.get(), this.particle(0).position().x().place())
}

fn drawn(particles: impl Iterator<Item = StreamParticle>, mouth: Option<StreamMouth>, life: i32, stream: Place) -> Flow<()> {
    let life = life.max(1);
    let flying = flying(particles, mouth, life);
    crate::render::embers::shed(stream, &flying, life as f32);
    if !followed() {
        return Flow::RunOriginal;
    }
    crate::render::blast_fire::flame_passes(&flying);
    let now = crate::state().frame_time().as_secs_f64();
    STATE.with_borrow_mut(|s| {
        let i = s.flames.iter().position(|f| f.stream == stream).or_else(|| {
            (s.flames.len() < MOST).then(|| {
                let number = NUMBER + s.numbers;
                s.numbers += 1;
                s.flames.push(Flame { stream, number, asked: false, burned: now, flying: Vec::new(), muzzle: [0.0; 3], life: 0.0, pace: Pace::new(false), corner: None });
                s.flames.len() - 1
            })
        });
        let Some(flame) = i.map(|i| &mut s.flames[i]) else { return Flow::RunOriginal };
        (flame.asked, flame.burned) = (true, now);
        flame.life = life as f32 / TICKS;
        flame.flying = flying;
        if let Some(first) = flame.flying.first().filter(|f| f.age < 0.1) {
            flame.muzzle = first.at;
        }
        if s.passed && wanted() { Flow::Done(()) } else { Flow::RunOriginal }
    })
}

/// The box's corner wanted for a flame, in cells: around it and where its muzzle now sends it, with
/// more room over it than under it.
fn corner_for(flying: &[Flying], life: f32, cell: f32, low: [usize; 3]) -> Option<Vector> {
    let first = flying.first()?;
    let end: Vector = std::array::from_fn(|k| first.at[k] + (1.0 - first.age) * life * first.way[k]);
    let all = || flying.iter().map(|f| f.at).chain([end]);
    let middle = |k: usize| 0.5 * (all().map(|p| p[k]).fold(f32::MAX, f32::min) + all().map(|p| p[k]).fold(f32::MIN, f32::max)) / cell;
    Some(std::array::from_fn(|k| middle(k) - if k == 1 { 0.36 } else { 0.5 } * low[k] as f32))
}

/// The flames of this frame (from fire.rs, `pass`), `gone` seconds after the last.
pub fn burns(now: f64, gone: f32, ways: &Ways) -> Vec<Burn> {
    STATE.with_borrow_mut(|s| {
        s.flames.retain(|f| now - f.burned < AFTER && now >= f.burned);
        let grid = crate::state().fire_quality.jet();
        s.flames.iter_mut().filter_map(|f| {
            if !std::mem::take(&mut f.asked) {
                f.flying.clear();
            }
            let (matrix, _) = transform_values(WORLD_TRANSFORM);
            let [across, away] = [GRID_X_AXIS, GRID_Y_AXIS].map(|axis| length(times(&matrix, point_values(axis))));
            let cell = 0.5 * (across + away) * TILES_TALL / grid.tall;
            if !(cell > 1e-9) {
                return None;
            }
            let metre = grid.tall / METRES_TALL;
            let new = f.corner.is_none();
            let steps = f.pace.steps(gone);
            let steps = if new { steps.max(1) } else { steps };
            // The box moves only with a step, which takes the gas along.
            let before = f.corner;
            if steps > 0 && let Some(wanted) = corner_for(&f.flying, f.life, cell, grid.low) {
                f.corner = Some(follow(before, wanted));
            }
            let corner = f.corner?;
            let shift: [i32; 3] = before.map_or([0; 3], |b| std::array::from_fn(|k| corner[k] - b[k]));
            let far = (0..3).any(|k| shift[k].unsigned_abs() as usize > grid.low[k] / 2);
            let puffs = f.flying.iter().take(PUFFS).map(|p| {
                let at: Vector = std::array::from_fn(|k| p.at[k] / cell - corner[k] as f32);
                let way = p.way.map(|v| v / cell);
                Puff { at: [at[0], at[1], at[2], (WIDE[0] + WIDE[1] * p.age) * metre], way: [way[0], way[1], way[2], p.age] }
            }).collect();
            let frame = Frame { corner: corner.map(|v| v as f32 * cell), sides: std::array::from_fn(|k| std::array::from_fn(|i| if i == k { cell } else { 0.0 })) };
            let burn = Burn {
                number: f.number,
                grid,
                new: new || far,
                steps,
                step: STEP,
                metre,
                time: (now % 600.0) as f32,
                seed: (f.number % 7) as f32 * 4.37,
                strength: 1.0,
                origin: corner.map(|v| v as f32),
                shift: if far { [0; 3] } else { shift },
                fuel: Fuel::Jet { puffs, life: f.life, muzzle: std::array::from_fn(|k| f.muzzle[k] / cell - corner[k] as f32) },
                frame,
                seen: [[0.0; 3], grid.low.map(|n| n as f32)],
            };
            // Its glow for the ground mist, at its middle and its end.
            for p in f.flying.iter().filter(|p| p.age > 0.3).step_by(4) {
                let side = 0.35 * metre * cell;
                if let (Some(a), Some(b)) = (ways.screen(p.at), ways.screen([p.at[0], p.at[1] + side, p.at[2]])) {
                    let flicker = 0.85 + 0.15 * ((now * 23.0 + 5.0 * p.age as f64).sin() * (now * 9.7).cos()) as f32;
                    crate::render::lights::glow([a[0], a[1]], a[2], (a[1] - b[1]).abs() * 2.0, [1.0, 0.45, 0.13].map(|c| c * 0.5 * flicker));
                }
            }
            burn.reach(ways).is_some().then_some(burn)
        }).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_holds_the_whole_flame_and_where_it_is_sent() {
        // Just lit at the muzzle, sent along x: the box reaches to its end at once.
        let flying = [Flying { at: [10.0, 1.0, 5.0], way: [4.0, 0.0, 0.0], age: 0.0 }];
        let corner = corner_for(&flying, 0.5, 0.1, [32, 16, 32]).unwrap();
        for (x, y, z) in [(10.0, 1.0, 5.0), (12.0, 1.0, 5.0)] {
            for (k, p) in [x, y, z].into_iter().enumerate() {
                let at = p / 0.1 - corner[k];
                assert!(at > 4.0 && at < [32.0, 16.0, 32.0][k] - 4.0, "{k}: {at}");
            }
        }
        assert!(corner_for(&[], 0.5, 0.1, [32, 16, 32]).is_none());
    }
}
