//! turning.rs: a character that turns on the spot steps round with its feet.
//!
//! **The original** (`Runtime/Motion.md`, "Turning on the spot"): the model turns as one piece,
//! its feet spinning on the ground. The stepping animation it plays for a turn is still being
//! blended in when a hero's turn is over.
//!
//! **How:** each foot is held on the ground, with the way it points, while the body turns over it
//! (as far behind the game as `turn_speed::Behind` has it), its leg twisted from the hip down. One
//! after the other the feet step round the body to where they stand once it has turned, the one
//! on the side it turns to first, at most `APART` past the other: a quarter turn takes a step of
//! each, a half turn one more. Then they follow the pose again. A turn right after a walk takes
//! the feet over from where they are.
//!
//! For the models whose legs feet.rs finds, by their usual walk when they haven't walked yet.

use super::{Flat, Gait, LIFT, OVERLAP, Stand, Step, Vector, distance, mix, place_leg, smooth};
use crate::game::battle::turn_speed::signed;

/// How many ticks the step of a foot takes that turns by `LARGE` radians or more, and the least.
const STEP: f32 = 5.0;
const SHORT_STEP: f32 = 2.5;
const LARGE: f32 = 1.2;
/// How far a foot steps round past the other one (radians).
const APART: f32 = 1.6;
/// A foot points where it should within this angle (radians).
const NEAR: f32 = 0.04;
/// A foot this far off where it should stand steps there, in lengths of the leg.
const OFF: f32 = 0.12;
/// Farther off, the character has been placed elsewhere.
const LOST: f32 = 2.0;
/// The highest a sole is held over the ground, in heights of the model.
const OVER: f32 = 0.008;
/// The most a leg twists between hip and foot (radians).
const TWIST: f32 = 1.2;
/// How many ticks a foot takes to follow the pose again.
const RELEASE: f32 = 3.0;

/// True when a turn of `to_turn` is worth stepping for.
pub fn turns(to_turn: f32) -> bool {
    to_turn.abs() > NEAR
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Foot {
    /// On the ground; `placed` when it has stepped to where it stands after the turn.
    Held { placed: bool },
    /// Round the body from `place` (from its middle, as the foot points) and `heading` by `turn`.
    Steps { place: Flat, heading: f32, turn: f32, low: f32, since: f32, takes: f32, placed: bool },
    /// Where the pose has it, but for what is left of `off` (the model's) and `twist`.
    Follows { since: f32, off: Vector, twist: f32 },
}

/// The feet of a character that turns on the spot, in the world.
#[derive(Clone)]
pub struct Turning {
    /// Where each touches the ground, or is over it.
    at: [Flat; 2],
    /// The angle the body has where the foot points straight ahead.
    heading: [f32; 2],
    /// How high each sole's lowest point is (model units).
    low: [f32; 2],
    foot: [Foot; 2],
    /// How far the body has to come down for the legs to keep their length (`Feet::sinks`).
    pub sinks: f32,
}

/// What a drawing of the turn needs.
pub struct Instant<'a> {
    pub drawn: Stand,
    /// Where the game has it.
    pub game: Stand,
    /// What the body has still to turn as it is drawn (radians, signed).
    pub to_turn: f32,
    /// The time, in ticks.
    pub time: f32,
    pub standing: &'a [f32],
}

impl Turning {
    /// The feet as they are in `pose`.
    pub fn new(gait: &Gait, pose: &[f32], stand: Stand) -> Self {
        let legs = gait.legs.each_ref();
        Turning {
            at: legs.map(|l| stand.place(l.contact.at(pose))),
            heading: [stand.angle; 2],
            low: legs.map(|l| l.sole.lowest(pose)),
            foot: [Foot::Held { placed: false }; 2],
            sinks: 0.0,
        }
    }

    /// The feet of a walk that has just ended, `pose` the one they were given on.
    pub fn after_walk(gait: &Gait, feet: &super::Feet, pose: &[f32], now: &Instant) -> Self {
        let mut turning = Turning::new(gait, pose, now.drawn);
        turning.at = feet.at;
        for (k, leg) in gait.legs.iter().enumerate() {
            turning.low[k] = feet.high[k] - leg.ankle.at(pose)[1] + leg.sole.lowest(pose);
            let in_the_air = match feet.step[k] {
                Step::Stands => false,
                Step::Swings { .. } => true,
                Step::Closes(step) | Step::Settles(step) => step.done > 0.0 && step.done < 1.0,
            };
            if in_the_air {
                turning.step(k, now, now.to_turn.clamp(-APART / 2.0, APART / 2.0));
            }
        }
        turning
    }

    /// Where the feet are, how high the ankles, which are in the air and how far each points off
    /// the body: for a walk that sets off before they have come round.
    pub fn into_walk(self, gait: &Gait, pose: &[f32], angle: f32) -> ([Flat; 2], [f32; 2], [bool; 2], [f32; 2]) {
        let high = [0, 1].map(|k| self.low[k] + gait.legs[k].ankle.at(pose)[1] - gait.legs[k].sole.lowest(pose));
        (self.at, high, self.foot.map(|f| matches!(f, Foot::Steps { .. })), self.heading.map(|h| signed(angle, h)))
    }

    /// True once both feet follow the pose again.
    pub fn done(&self, time: f32) -> bool {
        self.foot.iter().all(|foot| matches!(foot, Foot::Follows { since, .. } if time - since >= RELEASE))
    }

    /// Foot `k` lifts, to turn to `aim` from the body as drawn.
    fn step(&mut self, k: usize, now: &Instant, aim: f32) {
        let turn = aim - signed(now.drawn.angle, self.heading[k]);
        let place = Stand { angle: self.heading[k], ..now.drawn }.from_middle(self.at[k]);
        let takes = (STEP * turn.abs() / LARGE).clamp(SHORT_STEP, STEP);
        let placed = (aim - now.to_turn).abs() < NEAR;
        self.foot[k] = Foot::Steps { place, heading: self.heading[k], turn, low: self.low[k], since: now.time, takes, placed };
    }

    /// Lifts the foot whose turn it is, if any.
    fn next(&mut self, gait: &Gait, now: &Instant) {
        let left = self.foot.map(|foot| if let Foot::Steps { since, takes, .. } = foot { since + takes - now.time } else { 0.0 });
        if left.iter().any(|&left| left > OVERLAP) {
            return;
        }
        // Where each points, or will as it lands, from the body as drawn.
        let points = [0, 1].map(|k| match self.foot[k] {
            Foot::Steps { heading, turn, .. } => signed(now.drawn.angle, heading) + turn,
            _ => signed(now.drawn.angle, self.heading[k]),
        });
        // Turning on, the angle grows toward the model's lower x.
        let lower = usize::from(gait.legs[1].side < gait.legs[0].side);
        let first = if now.to_turn > 0.0 { lower } else { 1 - lower };
        for k in [first, 1 - first] {
            let Foot::Held { placed } = self.foot[k] else { continue };
            let aim = now.to_turn.clamp(points[1 - k] - APART, points[1 - k] + APART);
            let leg = &gait.legs[k];
            let to = Stand { angle: now.drawn.angle + aim, ..now.game }.place(leg.contact.at(now.standing));
            let off = (to[0] - self.at[k][0]).hypot(to[1] - self.at[k][1]) / (leg.longest * now.drawn.scale);
            if (aim - points[k]).abs() > NEAR || (off > OFF && !placed) {
                self.step(k, now, aim);
                return;
            }
        }
    }

    /// Puts the legs of `pose` to where the feet are at this moment.
    pub fn pose(&mut self, gait: &Gait, pose: &mut [f32], now: &Instant) {
        let lost = |k: usize| {
            let leg = &gait.legs[k];
            let own = now.drawn.place(leg.contact.at(pose));
            (own[0] - self.at[k][0]).hypot(own[1] - self.at[k][1]) > LOST * leg.longest * now.drawn.scale
        };
        if lost(0) || lost(1) {
            *self = Turning::new(gait, pose, now.drawn);
        }
        if turns(now.to_turn) {
            for foot in &mut self.foot {
                if let Foot::Follows { .. } = foot {
                    *foot = Foot::Held { placed: false };
                }
            }
        }
        self.next(gait, now);
        self.sinks = 0.0;
        for (k, leg) in gait.legs.iter().enumerate() {
            let own = leg.contact.at(pose);
            let own_low = leg.sole.lowest(pose);
            // On the ground, however high the pose has the foot: the game's stepping lifts it.
            let ground = own_low.clamp(gait.ground, gait.ground + OVER * gait.height);
            if let Foot::Steps { place, heading, turn, low, since, takes, placed } = self.foot[k] {
                let share = ((now.time - since) / takes).clamp(0.0, 1.0);
                let stands = [own[0] + now.drawn.offset[0], own[2] + now.drawn.offset[1]];
                let [x, z] = mix(place, stands, smooth(share));
                self.heading[k] = heading + turn * smooth(share);
                let to = Stand { angle: self.heading[k], ..now.drawn };
                let way = to.turned(x, z);
                self.at[k] = [to.at[0] + way[0], to.at[1] + way[1]];
                // As high as the step is long, up to the walk's own.
                let radius = stands[0].hypot(stands[1]);
                let long = ((stands[0] - place[0]).hypot(stands[1] - place[1]) + turn.abs() * radius) / gait.height;
                let arc = 2.0 * LIFT * gait.height * (long / 0.15).min(1.0) * (share * std::f32::consts::PI).sin();
                self.low[k] = low + (ground - low) * smooth(share) + arc;
                if share >= 1.0 {
                    self.foot[k] = Foot::Held { placed };
                }
            }
            let twist = signed(now.drawn.angle, self.heading[k]);
            let from_pose = |at: Flat| {
                let [x, z] = now.drawn.from_middle(at);
                [x - now.drawn.offset[0] - own[0], z - now.drawn.offset[1] - own[2]]
            };
            if let Foot::Held { .. } = self.foot[k]
                && !turns(now.to_turn)
                && twist.abs() < 2.0 * NEAR
            {
                let [x, z] = from_pose(self.at[k]);
                self.foot[k] = Foot::Follows { since: now.time, off: [x, self.low[k] - own_low, z], twist };
            }
            let (off, twist) = match self.foot[k] {
                Foot::Follows { since, off, twist } => {
                    let left = 1.0 - smooth((now.time - since) / RELEASE);
                    (off.map(|v| v * left), twist * left)
                }
                _ => {
                    let [x, z] = from_pose(self.at[k]);
                    ([x, self.low[k] - own_low, z], twist.clamp(-TWIST, TWIST))
                }
            };
            let (long, bones) = (distance(leg.ankle.at(pose), leg.hip.at(pose)), leg.bones(pose));
            let off = place_leg(pose, leg, off, twist);
            self.sinks = self.sinks.max(leg.sinks(pose, long, bones));
            self.at[k] = now.drawn.place([own[0] + off[0], 0.0, own[2] + off[2]]);
            self.low[k] = own_low + off[1];
            self.heading[k] = now.drawn.angle + twist;
        }
    }

    /// For the log: how far each foot has moved over the ground since `before`, what it does, how
    /// far each is ahead of its hip in `pose` (lengths of the leg) and how far each leg is twisted.
    pub fn moved(&self, before: &Turning, gait: &Gait, angle: f32, pose: &[f32]) -> String {
        let foot = |k: usize| {
            let does = match self.foot[k] {
                Foot::Held { .. } => "held",
                Foot::Steps { .. } => "steps",
                Foot::Follows { .. } => "follows",
            };
            let moved = (self.at[k][0] - before.at[k][0]).hypot(self.at[k][1] - before.at[k][1]);
            let leg = &gait.legs[k];
            let (ankle, hip) = (leg.ankle.at(pose), leg.hip.at(pose));
            let away = (ankle[0] - hip[0]).hypot(ankle[2] - hip[2]) / leg.longest;
            format!("{does} {moved:.3} away {away:.2} twist {:.2} low {:.2}", signed(angle, self.heading[k]), self.low[k] - gait.ground)
        };
        format!("turning: {}, {}", foot(0), foot(1))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{figure, pose, walk};
    use super::*;
    use std::f32::consts::{FRAC_PI_2, PI};

    /// Turns the figure by `turn`, `speed` a tick, four drawings a tick: the ticks until its feet
    /// follow the pose again.
    fn turned(turn: f32, speed: f32) -> f32 {
        let gait = Gait::new(&figure(), &walk(), &mut String::new()).unwrap();
        // One foot ahead, as most stand.
        let standing = pose([(0.0, -2.0), (0.0, 2.0)]);
        let stand = |angle: f32| Stand { at: [5.0, -3.0], angle, scale: 1.0, offset: [0.0; 2] };
        let from = 5.5;
        let mut turning = Turning::new(&gait, &standing, stand(from));
        for i in 0..400 {
            let time = i as f32 / 4.0;
            let gone = (speed * time).min(turn.abs()).copysign(turn);
            let drawn = stand((from + gone).rem_euclid(2.0 * PI));
            let before = turning.clone();
            let mut now = standing.clone();
            turning.pose(&gait, &mut now, &Instant { drawn, game: drawn, to_turn: turn - gone, time, standing: &standing });
            for (k, leg) in gait.legs.iter().enumerate() {
                let foot = drawn.place(leg.contact.at(&now));
                assert!((foot[0] - turning.at[k][0]).hypot(foot[1] - turning.at[k][1]) < 1e-3, "the leg follows its foot");
                let moved = (turning.at[k][0] - before.at[k][0]).hypot(turning.at[k][1] - before.at[k][1]);
                match (before.foot[k], turning.foot[k]) {
                    (Foot::Held { .. }, Foot::Held { .. }) => assert!(moved < 1e-3, "a held foot moved {moved} at {time}"),
                    _ => assert!(moved < 1.6, "a foot jumped {moved} at {time}"),
                }
                assert!(signed(drawn.angle, turning.heading[k]).abs() <= TWIST + 1e-3);
            }
            assert!(turning.low.iter().any(|&low| low < 0.5), "both feet in the air at {time}: {:?}", turning.low);
            let [a, b] = turning.at;
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) > 1.5, "the feet meet at {time}: {a:?} {b:?}");
            if i > 0 && turning.done(time) {
                assert!(now.iter().zip(&standing).all(|(a, b)| (a - b).abs() < 1e-3), "it ends as it stands");
                return time;
            }
        }
        panic!("a turn of {turn} never ends");
    }

    #[test]
    fn feet_step_round_with_the_body() {
        for speed in [0.15, 0.25] {
            for turn in [0.1, 0.4, PI / 4.0, FRAC_PI_2, 2.3, 3.1] {
                for sign in [1.0, -1.0] {
                    let ticks = turned(turn * sign, speed);
                    // The body's own time, one more step and the release.
                    assert!(ticks <= turn / speed + 2.0 * STEP + RELEASE, "a turn of {turn} at {speed} took {ticks}");
                }
            }
        }
    }

    #[test]
    fn a_leg_twists_from_the_hip_down() {
        let gait = Gait::new(&figure(), &walk(), &mut String::new()).unwrap();
        let mut twisted = pose([(0.0, 0.0); 2]);
        let leg = &gait.legs[0];
        let hip = leg.hip.at(&twisted);
        place_leg(&mut twisted, leg, [0.0; 3], 0.9);
        // A point ahead of the foot's goes to the side, the hip stays.
        let ahead = |bone: usize| super::super::by_bone(&twisted, bone, [-2.0, 0.0, 1.0]);
        assert!((ahead(3)[0] + 2.0 + 0.9f32.sin()).abs() < 1e-4 && (ahead(3)[2] - 0.9f32.cos()).abs() < 1e-4, "{:?}", ahead(3));
        let after = leg.hip.at(&twisted);
        assert!(hip.iter().zip(after).all(|(a, b)| (a - b).abs() < 1e-3), "{hip:?} {after:?}");
    }
}
