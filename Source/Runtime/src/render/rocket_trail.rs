//! rocket_trail.rs: a volumetric smoke trail and exhaust flame behind rockets (Jet Elmer's, the SmokeRider's, the
//! rocket launcher's), instead of the string of flat "Trail1" puffs and the flat flame.
//!
//! **The original:** the rocket's tick adds a puff to a ring of 32 behind it, which jitter in place and are drawn smaller and fainter
//! along the trail; on the rocket itself a flat animated flame.
//!
//! **Here:** the rocket's nozzle feeds a fluid of a kind of its own (fire.rs, fire.metal, `FIRE_TRAIL`), a burst
//! whose fuel comes out along the way: hot gas shot backwards burns for a hand's breadth or two, and what cools is pale smoke, which
//! the exhaust has set whirling, so that it rolls, widens and thins out from its old end on. The box is long and stands on the ground along the
//! rocket's way from where it starts to where it hits, so nothing has to follow the rocket.
//!
//! The game's trail and flame go on ticking undrawn. The guided missile, which falls from the sky, and the Fang's poison have trails of the same class and keep them.
//!
//! When and where there is none, as fire.rs; `--no-volumetric-fire` turns it off too.

use std::cell::RefCell;

use bridge::battle::GRID_ORIGIN;
use bridge::effects::{ROCKET_EXHAUST_SIZE, Rocket, rocket_draw};
use bridge::models::WORLD_TRANSFORM;
use bridge::world::{WorldObject, objects};
use bridge::{Flow, Place, place};

use crate::render::fire::{Burn, Frame, Fuel, Grid, METRES_TALL, PUFFS, Pace, Puff, STEP, Vector, Ways, length, sub, times, wanted};
use crate::render::fire_burst::{Dice, tall, world};
use crate::render::shadows::map::{point_values, transform_values};

/// The first of the trails' numbers among the fires' (`Burn::number`).
pub const NUMBER: u64 = 4 << 32;
/// The most trails at once; more keep the game's.
const MOST: usize = 4;
/// More objects than a location ever holds.
const MOST_OBJECTS: usize = 10_000;
/// How long a trail is followed after its rocket is gone, in seconds, and from when on all of it thins out: the
/// squares must come into view again.
const LINGERS: f32 = 2.6;
const THINS: f32 = 0.7;
/// The room around the rocket's way within its box, in metres: before and behind it, to a side, over it.
const ROOM: f32 = 0.9;
const ROOM_OVER: f32 = 1.0;
/// How wide the exhaust is at the nozzle, from its middle, and how fast it is shot backwards (metres, metres / s).
const WIDE: f32 = 0.12;
const SHOT: f32 = 2.2;
/// The launch throws out more, for so long (seconds), and so much wider.
const LAUNCHES: f32 = 0.09;
const LAUNCH_WIDER: f32 = 0.6;
/// How strong the flame's light is (cubic metres of flame, as fire.metal sums up the other fires').
const LIGHT: f32 = 0.011;
/// How far beyond the box that is drawn, in metres.
pub const BEYOND: f32 = 1.4;

struct Trail {
    /// The rocket while it flies, and the game's trail while there is one.
    rocket: Option<Place>,
    smoke: Option<Place>,
    number: u64,
    grid: Grid,
    /// Its box, and a cell's side in the world.
    frame: Frame,
    cell: f32,
    /// Where the nozzle was at the last step, in cells.
    nozzle: Vector,
    /// Seconds since the launch, and since the rocket is gone.
    age: f32,
    gone: Option<f32>,
    new: bool,
    pace: Pace,
    dice: Dice,
}

#[derive(Default)]
struct State {
    trails: Vec<Trail>,
    numbers: u64,
    /// The renderer's last pass was done: without one the game's are drawn.
    passed: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn new_location() {
    STATE.with_borrow_mut(|s| s.trails.clear());
}

/// The renderer's pass was done, or could not be.
pub fn passed(done: bool) {
    STATE.with_borrow_mut(|s| s.passed = done);
}

/// Hook on `rocket_draw`: the rocket without its flat flame.
pub fn draw(rocket: Rocket) -> Flow<()> {
    if !wanted() || !STATE.with_borrow(|s| s.passed && s.trails.iter().any(|t| t.rocket == Some(place(rocket)))) {
        return Flow::RunOriginal;
    }
    // Drawn with no size, nothing of it is left.
    let size = ROCKET_EXHAUST_SIZE.get();
    ROCKET_EXHAUST_SIZE.set(0.0);
    rocket_draw::original(rocket);
    ROCKET_EXHAUST_SIZE.set(size);
    Flow::Done(())
}

/// Whether the smoke stands for this trail of the game's (blood.rs, `draw_trail`).
pub fn stands_for(trail: WorldObject) -> bool {
    wanted() && STATE.with_borrow(|s| s.passed && s.trails.iter().any(|t| t.smoke == Some(place(trail))))
}

/// The box for a rocket's way `from` its start `to` where it hits, over the `ground` (in the world, y up; `metre`
/// of it), and a cell's side: standing along the way, its cells larger where that is too long or too high for it.
fn box_for(from: Vector, to: Vector, ground: f32, metre: f32, grid: Grid) -> Option<(Frame, f32)> {
    let way = sub(to, from);
    let far = way[0].hypot(way[2]);
    if !(metre > 1e-9 && far > 0.1 * metre) || from.iter().chain(&to).any(|v| !v.is_finite()) {
        return None;
    }
    let along = [way[0] / far, 0.0, way[2] / far];
    let across = [-along[2], 0.0, along[0]];
    let (low, high) = (from[1].min(to[1]), from[1].max(to[1]));
    let size = grid.low.map(|n| n as f32);
    // As deep under it as over it, but never into the ground.
    let bottom = (low - ROOM * metre).max(ground);
    let cell = (metre * METRES_TALL / grid.tall).max((far + 2.0 * ROOM * metre) / size[0]).max((high + ROOM_OVER * metre - bottom) / size[1]);
    // (Room left over is left over it, where the smoke goes, unless the ground is near.)
    let bottom = if low - ground < 2.0 * ROOM * metre { ground } else { bottom };
    let cell = cell.max((high + ROOM_OVER * metre - bottom) / size[1]);
    let corner: Vector = std::array::from_fn(|k| from[k] - ROOM * metre * along[k] - 0.5 * size[2] * cell * across[k]);
    let frame = Frame { corner: [corner[0], bottom, corner[2]], sides: [along.map(|v| v * cell), [0.0, cell, 0.0], across.map(|v| v * cell)] };
    Some((frame, cell))
}

/// The gas shot out as the nozzle went from `from` to `to` (cells): puffs so close that they make one stream.
fn puffs(from: Vector, to: Vector, back: Vector, wide: f32, dice: &mut Dice) -> Vec<Puff> {
    let went = sub(to, from);
    let n = ((length(went) / (0.6 * wide.max(1.0))).ceil() as usize).clamp(1, PUFFS);
    (0..n).map(|i| {
        let t = (i as f32 + 1.0) / n as f32;
        // Never quite straight nor even.
        let aside: Vector = std::array::from_fn(|_| dice.between(-0.3, 0.3) * wide);
        let swerve: Vector = std::array::from_fn(|_| dice.between(-0.3, 0.3) * length(back));
        let at: Vector = std::array::from_fn(|k| from[k] + t * went[k] + aside[k]);
        Puff { at: [at[0], at[1], at[2], wide * dice.between(0.8, 1.2)], way: [back[0] + swerve[0], back[1] + swerve[1], back[2] + swerve[2], dice.between(0.75, 1.0)] }
    }).collect()
}

impl Trail {
    fn new(rocket: Rocket, number: u64, grid: Grid) -> Option<Trail> {
        let metre = tall() / METRES_TALL;
        let (matrix, _) = transform_values(WORLD_TRANSFORM);
        let from = world(rocket.start());
        let way = times(&matrix, point_values(rocket.direction())).map(|v| v * rocket.reach().get());
        let to = std::array::from_fn(|k| from[k] + way[k]);
        let (frame, cell) = box_for(from, to, world(GRID_ORIGIN)[1], metre, grid)?;
        let smoke = rocket.trail().get().map(place);
        let mut trail = Trail {
            rocket: Some(place(rocket)), smoke, number, grid, frame, cell, nozzle: [0.0; 3], age: 0.0, gone: None, new: true, pace: Pace::new(number % 2 == 1), dice: Dice(number as u32),
        };
        trail.nozzle = trail.cells(from);
        Some(trail)
    }

    /// A place in the world in its box's cells.
    fn cells(&self, p: Vector) -> Vector {
        self.frame.cells(sub(p, self.frame.corner))
    }

    /// The nozzle now, in cells (the rocket's place is its tail), and which way the rocket flies.
    fn nozzle_of(&self, rocket: Rocket) -> (Vector, Vector) {
        let (matrix, _) = transform_values(WORLD_TRANSFORM);
        let ahead = self.frame.cells(times(&matrix, point_values(rocket.direction())));
        let long = length(ahead).max(1e-9);
        (self.cells(world(rocket.position())), ahead.map(|v| v / long))
    }
}

/// The trails of this frame (from fire.rs, `pass`), `gone` seconds after the last.
pub fn burns(now: f64, gone: f32, ways: &Ways) -> Vec<Burn> {
    // The rockets and the game's trails there are: a trail's place may be another's once it is gone.
    let (mut rockets, mut smokes) = (Vec::new(), Vec::new());
    for o in objects(MOST_OBJECTS) {
        rockets.extend(o.as_rocket());
        smokes.extend(o.is_smoke_trail().then(|| place(o)));
    }
    let grid = crate::state().fire_quality.trail();
    STATE.with_borrow_mut(|s| {
        let State { trails, numbers, .. } = s;
        for t in trails.iter_mut() {
            t.smoke = t.smoke.filter(|p| smokes.contains(p));
            let flies = rockets.iter().any(|r| Some(place(*r)) == t.rocket && r.trail().get().map(place) == t.smoke);
            if !flies {
                t.rocket = None;
            }
        }
        for rocket in &rockets {
            if trails.len() < MOST && trails.iter().all(|t| t.rocket != Some(place(*rocket))) && let Some(trail) = Trail::new(*rocket, NUMBER + *numbers + 1, grid) {
                *numbers += 1;
                trails.push(trail);
            }
        }
        trails.retain(|t| t.gone.is_none_or(|g| g < LINGERS));
        trails.iter_mut().filter_map(|t| {
            let metre = tall() / METRES_TALL / t.cell;
            let steps = t.pace.steps(gone);
            let steps = if t.new { steps.max(1) } else { steps };
            let passed = steps as f32 * STEP;
            let flying = rockets.iter().find(|r| Some(place(**r)) == t.rocket).map(|r| t.nozzle_of(*r));
            let mut out = Vec::new();
            if let (Some((at, ahead)), true) = (flying, steps > 0) {
                let launch = (1.0 - t.age / LAUNCHES).max(0.0);
                let wide = WIDE * metre * (1.0 + LAUNCH_WIDER * launch);
                out = puffs(t.nozzle, at, ahead.map(|v| -v * SHOT * metre), wide, &mut t.dice);
                t.nozzle = at;
            }
            t.age += passed;
            if t.rocket.is_none() {
                t.gone = Some(t.gone.unwrap_or(0.0) + passed);
            }
            let flicker = 0.85 + 0.15 * ((now * 47.0 + t.number as f64).sin() * (now * 31.0).cos()) as f32;
            if let Some((at, ahead)) = flying {
                // Its glow for the ground mist, on the flame.
                let place = t.frame.world(std::array::from_fn(|k| at[k] - 0.15 * metre * ahead[k]));
                let side = 0.3 * metre * t.cell;
                if let (Some(a), Some(b)) = (ways.screen(place), ways.screen([place[0], place[1] + side, place[2]])) {
                    crate::render::lights::glow([a[0], a[1]], a[2], (a[1] - b[1]).abs() * 1.1, [1.0, 0.5, 0.18].map(|c| 0.8 * c * flicker));
                }
            }
            let light = if flying.is_some() { LIGHT * flicker } else { 0.0 };
            let burn = Burn {
                number: t.number,
                grid: t.grid,
                new: std::mem::take(&mut t.new),
                steps,
                step: STEP,
                metre,
                time: (now % 600.0) as f32,
                seed: (t.number % 7) as f32 * 4.37,
                strength: 1.0 - ((t.gone.unwrap_or(0.0) - THINS) / (LINGERS - THINS)).clamp(0.0, 1.0),
                origin: [0.0; 3],
                shift: [0; 3],
                fuel: Fuel::Trail { puffs: out, flame: [t.nozzle[0], t.nozzle[1], t.nozzle[2], light] },
                frame: t.frame,
                seen: [[0.0; 3], t.grid.low.map(|n| n as f32)],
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
    fn the_box_holds_the_whole_way_with_room_around_it() {
        for quality in [Quality::Low, Quality::Medium, Quality::High] {
            let grid = quality.trail();
            assert!((0..3).all(|k| grid.low[k] % 8 == 0), "{quality:?}");
            // Short, long, steep, from high up; a metre is 40 of the world's units.
            for (from, to) in [([0.0, 60.0, 0.0], [80.0, 40.0, 60.0]), ([5.0, 50.0, 9.0], [-600.0, 30.0, 200.0]), ([0.0, 200.0, 0.0], [90.0, 20.0, 0.0]), ([0.0, 300.0, 0.0], [0.0, 280.0, -200.0])] {
                let (frame, cell) = box_for(from, to, 10.0, 40.0, grid).unwrap();
                assert!(frame.corner[1] >= 10.0);
                for p in [from, to] {
                    let at = frame.cells(sub(p, frame.corner));
                    let room = 0.75 * 40.0 / cell;
                    assert!(at[0] >= room && at[0] <= grid.low[0] as f32 - room, "{at:?}");
                    assert!(at[1] >= 0.0 && at[1] <= grid.low[1] as f32 - room, "{at:?}");
                    assert!((at[2] - 0.5 * grid.low[2] as f32).abs() < 0.01, "{at:?}");
                }
            }
        }
        assert!(box_for([0.0; 3], [0.0, 50.0, 0.0], 0.0, 40.0, Quality::Low.trail()).is_none(), "straight up");
    }

    #[test]
    fn the_stream_has_no_gaps() {
        let all = puffs([10.0, 5.0, 8.0], [16.0, 5.0, 8.0], [-40.0, 0.0, 0.0], 1.4, &mut Dice(3));
        assert!(all.len() > 3 && all.len() <= PUFFS);
        let mut last = 10.0;
        for p in &all {
            assert!(p.at[0] - last < 2.0 * 1.4, "{} after {last}", p.at[0]);
            last = p.at[0];
        }
        assert_eq!(puffs([0.0; 3], [0.0; 3], [-1.0, 0.0, 0.0], 1.0, &mut Dice(1)).len(), 1, "standing still");
    }
}
