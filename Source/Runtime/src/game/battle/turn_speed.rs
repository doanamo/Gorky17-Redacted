//! turn_speed.rs: characters turn round smoothly, and a little faster, in a battle.
//!
//! **The original** (`Runtime/EnemyTurns.md`, "Turning"): a character turns at its script's rotSpeed, a
//! fixed angle each tick (0.1 or 0.18 radians in the hotel entrance's battle), so a half turn
//! takes 0.6 to 1 s, starting and stopping at once. A turn on the spot (action 0x12) is queued
//! before every attack, among others; the walk (0x11) also turns toward each next square as it
//! goes. Both step the angle through `character_turn_step` (f_00424d30) once a tick.
//!
//! **The hook** (`replace` on `character_turn_step`): while a battle runs, the character's turn
//! speed is set for the one call of the original, then put back, so the step (and its snap to
//! the target once within a step) works as it does, only with another step:
//! - `--turn-speed PERCENT` sets the full speed's share of the original's (100 is the original).
//! - The turn gathers speed over `RAMP` ticks and slows down as evenly to its target (`eased`);
//!   a walk's turn whose target moves on the same way keeps its speed. `--no-smooth-turning`
//!   turns at the full speed from the first tick to the last, as the original.
//!
//! **The end of the turn:** `fighter_face` puts each hero (and whoever starts an attack) straight,
//! its angle set to the nearest quarter turn in one tick. With `--smooth-turning` it is drawn
//! turning there (`still_to_turn`, added by characters.rs for each drawing). The angle itself is
//! the original's at once: it decides the side and back bonus, and replays record it.
//! - A unit with a turn still in its queue (an attack's or a push's, queued just before) isn't put
//!   straight: that turn sets its facing, and one that walked diagonally and attacks the same way
//!   would turn away from its target and back.
//!
//! **On the spot** a turn is drawn no faster than the feet can step round with it (`Behind`,
//! `DRAWN_SPEED`; feet/turning.rs), a few ticks behind the game. At a corner on the way, which the
//! game takes within a tick or two, it is drawn turning over about a step (`CORNER`), in a battle
//! and out of it. Off with `--no-planted-feet`.
//!
//! The model's turning animation is the game's. Each turn on the spot logs `turn speed: …`,
//! each unit put straight `turn end: …`.

use super::walk_speed;
use bridge::battle::{self, ACTION_TURN, ACTION_WALK, Unit};
use bridge::characters::{self, ACTION_QUEUE_LENGTH, Character};
use bridge::{Flow, program};
use std::f32::consts::{PI, TAU};
use std::sync::Mutex;

/// How many ticks a turn takes to reach its full speed, and to stop from it.
const RAMP: f32 = 3.0;

/// The character and target of the last turn on the spot logged.
static LOGGED: Mutex<Option<(Character, u32)>> = Mutex::new(None);

/// A turn under way.
struct Turn {
    character: Character,
    /// The game's tick count at its last step.
    tick: u32,
    /// Its last step (radians, signed).
    step: f32,
}

/// The eased turns stepped on the last tick or this one.
static TURNS: Mutex<Vec<Turn>> = Mutex::new(Vec::new());

/// Hook on `character_turn_step`: one tick of the character's turn, in a battle at the set
/// speed and eased.
pub fn step(this: Character) -> Flow<u32> {
    let (share, smooth) = (crate::state().turn_speed, crate::state().smooth_turning);
    // A faster walk turns as much faster (walk_speed.rs).
    let walk = if this.action().get().is_some_and(|action| action.kind().get() == ACTION_WALK) { walk_speed::share() } else { 1.0 };
    if (share == 100 && !smooth && walk == 1.0) || battle::BATTLE_RUNNING.get() == 0 {
        return Flow::RunOriginal;
    }
    let speed = this.turn_speed().get();
    let full = speed * share as f32 / 100.0 * walk;
    if this.action().get().is_some_and(|action| action.kind().get() == ACTION_TURN) {
        let turn = Some((this, this.turn_target().get().to_bits()));
        let mut logged = LOGGED.lock().unwrap();
        if *logged != turn {
            *logged = turn;
            eprintln!("gorky17: turn speed: {} -> {} radians a tick", speed.abs(), full.abs());
        }
    }
    let step = match this.angle().get() {
        Some(angle) if smooth => {
            let tick = program::TICKS.get();
            let mut turns = TURNS.lock().unwrap();
            turns.retain(|turn| tick.wrapping_sub(turn.tick) <= 1);
            let last = turns.iter().position(|turn| turn.character == this).map_or(0.0, |at| turns.swap_remove(at).step);
            let left = distance(angle.get(), this.turn_target().get());
            // A turn the other way starts from rest.
            let last = if last * full > 0.0 { last.abs() } else { 0.0 };
            let step = eased(last, left, full.abs()).copysign(full);
            if left > step.abs() {
                turns.push(Turn { character: this, tick, step });
            }
            step
        }
        _ => full,
    };
    this.turn_speed().set(step);
    let done = characters::character_turn_step::original(this);
    this.turn_speed().set(speed);
    Flow::Done(done)
}

/// A character's turns to come, stepped as the game will.
#[derive(Clone, Copy)]
pub struct Ahead {
    pub angle: f32,
    last: f32,
    /// The full speed on the spot and on the way (radians a tick).
    full: [f32; 2],
    smooth: bool,
}

impl Ahead {
    pub fn new(this: Character, angle: f32) -> Self {
        let battle = battle::BATTLE_RUNNING.get() != 0;
        let speed = this.turn_speed().get().abs() * if battle { crate::state().turn_speed as f32 / 100.0 } else { 1.0 };
        let tick = program::TICKS.get();
        let last = TURNS.lock().unwrap().iter().find(|turn| turn.character == this && tick.wrapping_sub(turn.tick) <= 1).map_or(0.0, |turn| turn.step);
        Ahead { angle, last, full: [speed, speed * walk_speed::share()], smooth: battle && crate::state().smooth_turning }
    }

    /// One of whom only the way counts, turning at once.
    #[cfg(test)]
    pub fn at_once() -> Self {
        Ahead { angle: 0.0, last: 0.0, full: [10.0; 2], smooth: false }
    }

    /// A tick's turn toward `to`: true once it is there.
    pub fn step(&mut self, to: f32, on_the_way: bool) -> bool {
        let (left, full) = (signed(self.angle, to), self.full[usize::from(on_the_way)]);
        let last = if self.last * left > 0.0 { self.last.abs() } else { 0.0 };
        let step = if self.smooth { eased(last, left.abs(), full) } else { full };
        if left.abs() <= step || full <= 0.0 {
            (self.angle, self.last) = (to, 0.0);
            return true;
        }
        self.last = step.copysign(left);
        self.angle += self.last;
        false
    }
}

/// The full speed a unit is drawn put straight at (radians a tick): an eighth of a turn, the most
/// it can be, takes 9 ticks. The heroes' own rotSpeed (0.8) would do it in 3, still a jerk.
const STRAIGHTEN_SPEED: f32 = 0.15;

/// A unit put straight at the end of its turn, still drawn turning there.
struct Straighten {
    character: Character,
    /// The game's tick count when its angle was set.
    tick: u32,
    /// What is left to turn (radians, signed) after each tick, from that tick's own.
    left: Vec<f32>,
}

/// The units put straight in the last ticks.
static STRAIGHTENED: Mutex<Vec<Straighten>> = Mutex::new(Vec::new());

/// True while a turn on the spot waits in the character's queue.
fn turn_queued(this: Character) -> bool {
    let (next, end) = (this.queue_read().get(), this.queue_write().get());
    let count = (end + ACTION_QUEUE_LENGTH - next) % ACTION_QUEUE_LENGTH;
    (0..count).any(|k| this.queued(next + k).kind().get() == ACTION_TURN)
}

/// Runs `fighter_face` (for battle_replay's hook on it): a unit it turns at once is drawn turning,
/// or left as it is when a queued turn is about to set its facing.
pub fn face(unit: Unit, x: i32, y: i32, at_once: u32) {
    let this = unit.character();
    let smooth = at_once != 0 && crate::state().smooth_turning && battle::BATTLE_RUNNING.get() != 0;
    if smooth && turn_queued(this) {
        return;
    }
    let angle = || this.angle().get_checked().map(|angle| angle.get());
    let before = angle();
    battle::fighter_face::original(unit, x, y, at_once);
    if !smooth {
        return;
    }
    let (Some(before), Some(after)) = (before, angle()) else { return };
    let tick = program::TICKS.get();
    // Put straight again while still drawn turning, it goes on from where it is drawn.
    let turn = signed(after, before + still_to_turn(this, tick));
    if turn.abs() < 0.01 {
        return;
    }
    let mut straightened = STRAIGHTENED.lock().unwrap();
    straightened.retain(|s| s.character != this && (tick.wrapping_sub(s.tick) as usize) < s.left.len());
    straightened.push(Straighten { character: this, tick, left: straighten(turn) });
    eprintln!("gorky17: turn end: {before} -> {after}");
}

/// What a unit put straight has still to turn on `tick`, as it is drawn (radians, signed: added
/// to its angle).
pub fn still_to_turn(this: Character, tick: u32) -> f32 {
    let straightened = STRAIGHTENED.lock().unwrap();
    let left = straightened.iter().find(|s| s.character == this).and_then(|s| s.left.get(tick.wrapping_sub(s.tick) as usize));
    left.copied().unwrap_or(0.0)
}

/// What is left of `turn` (radians, signed) after each tick of it, from the tick before its first.
fn straighten(turn: f32) -> Vec<f32> {
    let (mut left, mut last, mut lefts) = (turn.abs(), 0.0, Vec::new());
    while left > 0.0 {
        lefts.push(left.copysign(turn));
        last = eased(last, left, STRAIGHTEN_SPEED);
        left = if left <= last { 0.0 } else { left - last };
    }
    lefts
}

/// The full speed a turn on the spot is drawn at (radians a tick): as fast as the feet can step
/// round with it, a quarter turn in 9 ticks. The heroes' own takes 3.
const DRAWN_SPEED: f32 = 0.25;
/// The full speed at a corner on the way (radians a tick), an eighth of a turn in 9 ticks, about a
/// step; larger ones go quicker, by all of what is left in so many ticks.
const CORNER: (f32, f32) = (0.12, 7.0);
/// Out of a battle the game wobbles by up to so much a tick on a straight way (radians).
const WOBBLE: f32 = 0.04;

/// What a character does as it turns.
#[derive(Clone, Copy, PartialEq)]
pub enum Does {
    Stands,
    SetsOff,
    /// It is on its way.
    Walks,
}

/// How far a character's drawing is behind its turn on the spot or at a corner, so that its feet
/// keep up with it (motion/feet/turning.rs, motion/feet.rs). The game's angle is the original's.
pub struct Behind {
    tick: u32,
    angle: f32,
    /// What it has still to turn as drawn, and how far it turned in the last tick (radians, signed).
    left: f32,
    step: f32,
    /// The game turned it on the last tick, and what is left is of a corner on its way.
    turned: bool,
    corner: bool,
}

impl Behind {
    pub fn new(tick: u32, angle: f32) -> Self {
        Behind { tick, angle, left: 0.0, step: 0.0, turned: false, corner: false }
    }

    /// It comes round a corner, up to the last drawing of the tick it is round.
    pub fn corner(&self) -> bool {
        self.corner
    }

    /// What is left to turn on `tick`, the game having it at `angle`. Nothing is held back of a turn
    /// that a walk sets off in.
    pub fn follow(&mut self, tick: u32, angle: f32, does: Does, most_ticks: u32) -> f32 {
        let (gap, turn) = (tick.wrapping_sub(self.tick), signed(self.angle, angle));
        if gap > most_ticks {
            *self = Behind::new(tick, angle);
            return 0.0;
        }
        (self.tick, self.angle) = (tick, angle);
        if gap > 0 {
            self.corner &= self.left != 0.0 || self.turned;
        }
        let turns = turn.abs() > WOBBLE;
        if turns && !self.turned {
            self.corner = does == Does::Walks;
        }
        if gap > 0 {
            self.turned = turns;
        }
        if does == Does::Stands || self.corner {
            self.left += turn;
        }
        for _ in 0..gap {
            let last = if self.step * self.left > 0.0 { self.step.abs() } else { 0.0 };
            let full = if self.corner { (self.left.abs() / CORNER.1).clamp(CORNER.0, DRAWN_SPEED) } else { DRAWN_SPEED };
            self.step = eased(last, self.left.abs(), full).min(self.left.abs()).copysign(self.left);
            self.left -= self.step;
        }
        self.left
    }
}

/// What a character has still to turn by the turn on the spot it does now (radians, signed).
pub fn turn_under_way(this: Character) -> f32 {
    let turns = this.action().get_checked().is_some_and(|action| action.kind().get() == ACTION_TURN);
    let Some(angle) = this.angle().get_checked().filter(|_| turns) else { return 0.0 };
    let left = signed(angle.get(), this.turn_target().get());
    // Half a turn goes the way the game takes.
    if left.abs() > 3.0 { left.abs().copysign(this.turn_speed().get()) } else { left }
}

/// The turn from direction `a` to `b` (radians, signed), the shorter way round.
pub fn signed(a: f32, b: f32) -> f32 {
    (b - a + PI).rem_euclid(TAU) - PI
}

/// The angle between two directions (radians), the shorter way round.
fn distance(a: f32, b: f32) -> f32 {
    let d = (a - b).abs() % TAU;
    d.min(TAU - d)
}

/// The next step of a turn whose last step was `last`, with `left` to go, at most `full` a tick:
/// a `RAMP`th of `full` more than the last, but no more than lets the steps shrink as evenly to
/// the target. A step that reaches the target is a little longer than `left`, so the game's
/// snap ends the turn on this tick.
fn eased(last: f32, left: f32, full: f32) -> f32 {
    let change = full / RAMP;
    // The longest step s with s + (s - change) + (s - 2 change) + … (down to 0) within `left`.
    let braking = change * ((1.0 + 8.0 * left / change).sqrt() - 1.0) / 2.0;
    let step = (last + change).min(full).min(braking.max(change));
    if left <= step * 1.001 { step * 1.01 } else { step }
}

#[cfg(test)]
mod tests {
    use super::{Behind, DRAWN_SPEED, Does, RAMP, distance, eased, signed, straighten};

    /// The steps of a turn of `angle` from rest.
    fn turn(angle: f32, full: f32) -> Vec<f32> {
        let (mut left, mut last, mut steps) = (angle, 0.0, Vec::new());
        while left > 0.0 {
            let step = eased(last, left, full);
            steps.push(step.min(left));
            left = if left <= step { 0.0 } else { left - step };
            last = step;
            assert!(steps.len() < 1000, "a turn of {angle} never ends");
        }
        steps
    }

    #[test]
    fn a_turn_starts_and_stops_gently() {
        for full in [0.125, 0.225] {
            for angle in [0.01, 0.3, 0.785, 1.571, 2.4, 3.1415] {
                let steps = turn(angle, full);
                let change = full / RAMP;
                assert!((steps.iter().sum::<f32>() - angle).abs() < 1e-4);
                assert!(steps[0] <= change * 1.02 && steps[steps.len() - 1] <= change * 1.02, "{steps:?}");
                // Few angles are a whole number of even steps: slowing down may take a little more.
                assert!(steps.windows(2).all(|s| s[1] - s[0] <= change * 1.02 && s[0] - s[1] <= change * 1.25), "{steps:?}");
                // Only the ramps' length more than at the full speed throughout.
                assert!(steps.len() as f32 <= angle / full + RAMP + 2.0, "{} steps", steps.len());
            }
        }
    }

    #[test]
    fn a_quick_turn_is_drawn_no_faster_than_the_feet_step() {
        // A hero's quarter turn, and one across the angle's wrap.
        for (from, steps) in [(0.0, [0.33, 0.67, 0.47, 0.1]), (6.0, [0.33, 0.67, 0.47, 0.1]), (1.0, [-0.33, -0.67, -0.47, -0.1])] {
            let (mut behind, mut angle) = (Behind::new(0, from), from);
            let (mut last, mut ticks) = (0.0, 0);
            for tick in 1..30u32 {
                let step = steps.get(tick as usize - 1).copied().unwrap_or(0.0);
                angle = (angle + step).rem_euclid(std::f32::consts::TAU);
                let left = behind.follow(tick, angle, Does::Stands, 8);
                let drawn = last + step - left;
                assert!(drawn.abs() <= DRAWN_SPEED * 1.02 && drawn * steps[0] >= 0.0, "{drawn} at {tick}");
                ticks += u32::from(drawn != 0.0);
                last = left;
            }
            assert!(last == 0.0 && ticks <= 10, "{last} left after {ticks} ticks");
        }
        // A walk's turn isn't held back.
        assert_eq!(Behind::new(0, 0.0).follow(1, 0.8, Does::SetsOff, 8), 0.0);
    }

    #[test]
    fn a_corner_is_turned_evenly() {
        // The game takes it in two ticks.
        for corner in [0.785f32, -0.785, 1.571] {
            let (mut behind, mut last, mut done) = (Behind::new(0, 0.0), 0.0f32, 0);
            for tick in 1..40u32 {
                let game = corner * (tick as f32 / 2.0).min(1.0);
                let drawn = game - behind.follow(tick, game, Does::Walks, 8);
                assert!((drawn - last) * corner >= -1e-4 && (drawn - last).abs() < 0.24, "from {last} to {drawn}");
                done += u32::from((drawn - last).abs() > 1e-4);
                last = drawn;
            }
            assert!((last - corner).abs() < 1e-3 && (8..=15).contains(&done) && !behind.corner(), "{last} after {done} ticks");
        }
    }

    #[test]
    fn a_unit_is_put_straight_in_even_steps() {
        for turn in [0.785, -0.785, 0.3, -0.02] {
            let lefts = straighten(turn);
            assert_eq!(lefts[0], turn);
            assert!(lefts.len() <= 9, "{lefts:?}");
            assert!(lefts.windows(2).all(|l| l[1] * turn > 0.0 && l[1].abs() < l[0].abs() && (l[0] - l[1]).abs() <= 0.16), "{lefts:?}");
            assert!(lefts[lefts.len() - 1].abs() <= 0.06, "{lefts:?}");
        }
        assert!((signed(6.2, 0.1) - (0.1 + std::f32::consts::TAU - 6.2)).abs() < 1e-5);
        assert!((signed(1.0, 0.5) + 0.5).abs() < 1e-6);
    }

    #[test]
    fn distance_goes_the_shorter_way() {
        assert!((distance(0.1, 6.2) - (0.1 + std::f32::consts::TAU - 6.2)).abs() < 1e-5);
        assert!((distance(1.0, 2.5) - 1.5).abs() < 1e-6);
    }
}
