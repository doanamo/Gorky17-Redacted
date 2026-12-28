//! feet.rs: a walking character's feet stay where they stand on the ground.
//!
//! **The original** (`Runtime/Motion.md`, "Walking"): the walks' animations take shorter steps than
//! the characters move, about two thirds, so the standing foot slides forward all the way.
//!
//! **How:** the two legs are found in the model itself (`Gait::of`). From its landing until it
//! lifts, a foot is held at its place in the world; the leg is drawn to it by shifting its bones'
//! points, by all of the way at the ankle down to nothing at the hip. A foot whose leg can't reach
//! farther lifts early. In the air it goes on to where it lands ahead of its place in the
//! animation, so that the way it is held back over is shared before and behind. The rest is made
//! up by quicker steps (`Gait::cadence`). A foot the turning body has left on the wrong side lifts
//! early too, and in the air stays on its own side. Setting off, the feet leave from where they stood; as
//! the body stops, one after the other steps to its place in the standing pose.
//!
//! Only for models with two legs that can be told apart: the others (the hound on its four, Garcia,
//! whose cement blocks aren't joined to his legs) keep stride.rs's pose.
//! Off: `--no-planted-feet`. With `--log-camera` a line per walk says what was found, and one per
//! drawing how far each foot moved over the ground.

use bridge::characters::{Character, MODEL_SCALE};
use bridge::models::{Animation, AnimationSet};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// How much of what the steps are too short by is made up by quicker ones (an exponent).
const QUICKER: f32 = 0.25;
/// How far a leg may stretch past its longest in the animation.
const STRETCH: f32 = 1.08;
/// How high a foot is lifted more than the animation has it, in heights of the model.
const LIFT: f32 = 0.025;
/// A foot is near the ground below this height, in heights of the model.
const NEAR_GROUND: f32 = 0.05;
/// A foot is held until it is this far to the side out of its place, in shares of the way between
/// the feet, as the body turns over it.
const ASIDE: f32 = 0.4;
/// How near a foot in the air comes to the middle between the feet, in the same shares.
const OWN_SIDE: f32 = 0.1;
/// How many frames of the walk a foot takes to step back to its side.
const BACK_TO_SIDE: f32 = 6.0;
/// How many ticks the feet take to step into the standing pose.
const SETTLE: f32 = 10.0;
/// How many of them each foot's step takes.
const STEP: f32 = 5.5;

type Vector = [f32; 3];
/// A direction or a place on the ground, in the world.
type Flat = [f32; 2];

/// A model's point as modelled, with its bones and their shares.
struct Point {
    rest: Vector,
    own: f32,
    bones: Vec<(usize, f32)>,
}

impl Point {
    /// Its place in a pose.
    fn posed(&self, pose: &[f32]) -> Vector {
        let mut at = self.rest.map(|v| v * self.own);
        for &(bone, share) in &self.bones {
            let p = by_bone(pose, bone, self.rest);
            for i in 0..3 {
                at[i] += share * p[i];
            }
        }
        at
    }
}

fn by_bone(pose: &[f32], bone: usize, p: Vector) -> Vector {
    let m = &pose[bone * 12..bone * 12 + 12];
    std::array::from_fn(|i| p[0] * m[i] + p[1] * m[3 + i] + p[2] * m[6 + i] + m[9 + i])
}

/// A joint: points as modelled that both its bones move.
struct Joint(Vec<(Vector, usize)>);

impl Joint {
    fn between(points: &[Point], a: &BTreeSet<usize>, b: &dyn Fn(usize) -> bool) -> Option<Joint> {
        let mut found = Vec::new();
        for point in points {
            let on = |inside: &dyn Fn(usize) -> bool| point.bones.iter().find(|w| w.1 > 0.1 && inside(w.0)).map(|w| w.0);
            if let (Some(bone), Some(_)) = (on(&|bone| a.contains(&bone)), on(b)) {
                found.push((point.rest, bone));
            }
        }
        (!found.is_empty()).then_some(Joint(found))
    }
    /// The height of its lowest point.
    fn lowest(&self, pose: &[f32]) -> f32 {
        self.0.iter().map(|&(rest, bone)| by_bone(pose, bone, rest)[1]).fold(f32::MAX, f32::min)
    }
    fn at(&self, pose: &[f32]) -> Vector {
        let mut sum = [0.0; 3];
        for &(rest, bone) in &self.0 {
            let p = by_bone(pose, bone, rest);
            for i in 0..3 {
                sum[i] += p[i] / self.0.len() as f32;
            }
        }
        sum
    }
}

struct Leg {
    foot: BTreeSet<usize>,
    /// The shin's and the thigh's bones.
    upper: BTreeSet<usize>,
    /// The foot's own points.
    sole: Joint,
    /// Those of them that stay on the ground the longest: what is held there (the toes of a foot
    /// that rolls).
    contact: Joint,
    ankle: Joint,
    hip: Joint,
    /// How far to the side (x) it touches the ground, on average.
    side: f32,
    /// The frames (from the walk's first) it lands on and lifts from the ground at.
    lands: f32,
    lifts: f32,
    /// The longest it is in the walk.
    longest: f32,
}

impl Leg {
    /// How far from under the hip, ahead or behind, the leg can put the ankle at its height.
    fn reach(&self, ankle: Vector, hip: Vector) -> f32 {
        ((self.longest * STRETCH).powi(2) - (hip[1] - ankle[1]).powi(2)).max(0.0).sqrt()
    }
}

/// How a model walks.
pub struct Gait {
    legs: [Leg; 2],
    frames: f32,
    ground: f32,
    height: f32,
    /// How far the standing foot goes back in a frame (model units).
    pace: f32,
}

/// The bones' groups that hang together, `near` telling a bone's neighbours.
fn groups(bones: &BTreeSet<usize>, near: &BTreeMap<usize, BTreeSet<usize>>) -> Vec<BTreeSet<usize>> {
    let mut left = bones.clone();
    let mut groups = Vec::new();
    while let Some(first) = left.pop_first() {
        let (mut group, mut next) = (BTreeSet::from([first]), vec![first]);
        while let Some(bone) = next.pop() {
            for &other in near.get(&bone).into_iter().flatten() {
                if left.remove(&other) {
                    group.insert(other);
                    next.push(other);
                }
            }
        }
        groups.push(group);
    }
    groups
}

/// The bones from a foot to the other one, both left out; none when they don't hang together.
fn between(from: &BTreeSet<usize>, to: &BTreeSet<usize>, near: &BTreeMap<usize, BTreeSet<usize>>) -> Option<Vec<usize>> {
    let mut came: BTreeMap<usize, usize> = BTreeMap::new();
    let mut next: VecDeque<usize> = from.iter().copied().collect();
    while let Some(bone) = next.pop_front() {
        for &other in near.get(&bone).into_iter().flatten() {
            if to.contains(&other) {
                let (mut way, mut at) = (Vec::new(), bone);
                while !from.contains(&at) {
                    way.push(at);
                    at = came[&at];
                }
                way.reverse();
                return Some(way);
            }
            if !from.contains(&other) && !came.contains_key(&other) {
                came.insert(other, bone);
                next.push_back(other);
            }
        }
    }
    None
}

impl Gait {
    /// The character's walk `walk`, when its model walks on two feet.
    pub fn of(character: Character, set: AnimationSet, walk: Animation) -> Option<Gait> {
        let bones = set.bone_count().get();
        let count = bones as usize;
        let poses: Option<Vec<Vec<f32>>> =
            (walk.first_frame().get()..=walk.last_frame().get()).map(|f| Some(set.frame(f)?.numbers(bones))).collect();
        let model = character.model().get_checked()?;
        if [model.turned_x(), model.turned_y(), model.turned_z()].iter().any(|turned| turned.get().abs() > 0.01) {
            return None;
        }
        let parts = model.parts().get_checked()?;
        let mut points = Vec::new();
        for part in (0..model.part_count().get()).map(|i| parts.part(i)) {
            let (Some(rest), Some(ranges), Some(weights)) = (part.rest().get_checked(), part.ranges().get_checked(), part.weights().get_checked()) else {
                continue;
            };
            for i in 0..part.point_count().get() {
                let range = ranges.range(i);
                let moved_by = (range.first().get()..range.end().get()).map(|w| weights.weight(w.into()));
                points.push(Point {
                    rest: rest.point(i).coordinates().map(|v| v.get()),
                    own: range.own_share().get(),
                    bones: moved_by.map(|w| (w.bone().get() as usize, w.share().get())).filter(|w| w.0 < count).collect(),
                });
            }
        }
        let mut why = String::new();
        let gait = Gait::new(&points, &poses?, &mut why);
        if crate::state().log_camera {
            let does = if gait.is_some() { "walks on its feet" } else { "keeps its walk" };
            eprintln!("gorky17: feet: {} {} {does}: {why}", model.name().to_string_lossy(), walk.name().to_string_lossy());
        }
        gait
    }

    /// None, and `why` says so, when they don't walk on two feet.
    fn new(points: &[Point], poses: &[Vec<f32>], why: &mut String) -> Option<Gait> {
        if poses.len() < 8 {
            *why = "a short walk".into();
            return None;
        }
        let placed: Vec<Vec<Vector>> = poses.iter().map(|pose| points.iter().map(|p| p.posed(pose)).collect()).collect();
        let heights = || placed.iter().flatten().map(|p| p[1]);
        let ground = heights().fold(f32::MAX, f32::min);
        let height = heights().fold(f32::MIN, f32::max) - ground;
        // Which bones move points together, and each bone's own points.
        let (mut near, mut own) = (BTreeMap::<usize, BTreeSet<usize>>::new(), BTreeMap::<usize, Vec<usize>>::new());
        for (i, point) in points.iter().enumerate() {
            let bones: Vec<_> = point.bones.iter().filter(|w| w.1 > 0.1).collect();
            for a in &bones {
                near.entry(a.0).or_default().extend(bones.iter().map(|b| b.0).filter(|&b| b != a.0));
                if a.1 >= 0.5 {
                    own.entry(a.0).or_default().push(i);
                }
            }
        }
        let touches = |own: &[usize]| {
            let low = placed.iter().filter(|at| own.iter().any(|&i| at[i][1] - ground < NEAR_GROUND * height));
            low.count() * 5 >= placed.len()
        };
        let on_ground: BTreeSet<usize> = own.iter().filter(|(_, own)| touches(own)).map(|(&bone, _)| bone).collect();
        let feet = groups(&on_ground, &near);
        *why = format!("on the ground {feet:?}");
        let feet: [BTreeSet<usize>; 2] = feet.try_into().ok()?;
        let way = between(&feet[0], &feet[1], &near);
        let leg = |k: usize| -> Option<Leg> {
            let foot = feet[k].clone();
            let upper: BTreeSet<usize> = match &way {
                // Up to the middle; the bone there, if any, is the hips.
                Some(way) if k == 0 => way[..way.len() / 2].iter().copied().collect(),
                Some(way) => way[way.len().div_ceil(2)..].iter().copied().collect(),
                // Legs apart from the body.
                None => {
                    let all = near.keys().copied().collect();
                    let whole = groups(&all, &near).into_iter().find(|g| g.is_superset(&foot))?;
                    whole.difference(&foot).copied().collect()
                }
            };
            let ankle = Joint::between(points, &foot, &|b| upper.contains(&b))?;
            let hip = Joint::between(points, &upper, &|b| !upper.contains(&b) && !foot.contains(&b)).or_else(|| {
                // Nothing above it: the leg's highest points.
                let mut top: Vec<(f32, Vector, usize)> = upper.iter().filter_map(|b| Some((b, own.get(b)?))).flat_map(|(&b, own)| own.iter().map(move |&i| (i, b))).map(|(i, b)| (placed[0][i][1], points[i].rest, b)).collect();
                top.sort_by(|a, b| b.0.total_cmp(&a.0));
                top.truncate(3);
                (!top.is_empty()).then(|| Joint(top.into_iter().map(|t| (t.1, t.2)).collect()))
            })?;
            let sole = foot.iter().filter_map(|b| Some((b, own.get(b)?))).flat_map(|(&b, own)| own.iter().map(move |&i| (points[i].rest, b)));
            let sole = Joint(sole.collect());
            let low = |i: usize| placed.iter().filter(|at| at[i][1] - ground < NEAR_GROUND * height).count();
            let own_points = || foot.iter().filter_map(|b| Some((b, own.get(b)?))).flat_map(|(&b, own)| own.iter().map(move |&i| (i, b)));
            let most = own_points().map(|(i, _)| low(i)).max()?;
            let contact = Joint(own_points().filter(|&(i, _)| low(i) * 5 >= most * 4).map(|(i, b)| (points[i].rest, b)).collect());
            let ahead: Vec<f32> = poses.iter().map(|pose| contact.at(pose)[2]).collect();
            let side = poses.iter().map(|pose| contact.at(pose)[0]).sum::<f32>() / poses.len() as f32;
            let ways: Vec<(Vector, Vector)> = poses.iter().map(|pose| (ankle.at(pose), hip.at(pose))).collect();
            let farthest = |sign: f32| (0..ahead.len()).max_by(|&a, &b| (sign * ahead[a]).total_cmp(&(sign * ahead[b])));
            let (lands, lifts) = (farthest(1.0)? as f32, farthest(-1.0)? as f32);
            let longest = ways.iter().map(|(a, h)| length([a[0] - h[0], a[1] - h[1], a[2] - h[2]])).fold(0.0, f32::max);
            Some(Leg { foot, upper, sole, contact, ankle, hip, side, lands, lifts, longest })
        };
        let legs = [leg(0)?, leg(1)?];
        let frames = poses.len() as f32;
        let mut pace = 0.0;
        for leg in &legs {
            let stands = (leg.lifts - leg.lands).rem_euclid(frames);
            let back = leg.contact.at(&poses[leg.lands as usize])[2] - leg.contact.at(&poses[leg.lifts as usize])[2];
            let long = leg.hip.at(&poses[0])[1] - leg.ankle.at(&poses[0])[1];
            *why += &format!(", its leg {:?} is {long:.1} high", leg.upper);
            if long < 0.12 * height {
                return None;
            }
            // Steps one can't tell the ground's part of.
            *why += &format!(", a foot stands {stands} of {frames} frames and goes back {back:.1} of a height of {height:.1}");
            if !(0.25 * frames..=0.8 * frames).contains(&stands) || back < 0.05 * height {
                return None;
            }
            pace += back / stands / 2.0;
        }
        Some(Gait { legs, frames, ground, height, pace })
    }

    /// How far the feet are apart to the side.
    fn apart(&self) -> f32 {
        (self.legs[1].side - self.legs[0].side).abs()
    }

    /// Foot `k`'s place `at`, moved to its own side of the body when it is on the other's.
    fn on_its_side(&self, k: usize, at: Flat, stand: &Stand) -> Flat {
        let [own, other] = [self.legs[k].side, self.legs[1 - k].side];
        let out = (own - other).signum();
        let least = (own + other) / 2.0 * out + OWN_SIDE * self.apart();
        let short = (least - stand.side(at) * out).max(0.0) * out;
        let way = stand.turned(short, 0.0);
        [at[0] + way[0], at[1] + way[1]]
    }

    /// How much quicker the walk's animation goes for a character that moves `step` world units
    /// for each of its frames; `scale` as in `Stand`.
    pub fn cadence(&self, step: f32, scale: f32) -> f32 {
        let short = step / (self.pace * scale);
        if short.is_finite() { short.clamp(1.0, 4.0).powf(QUICKER) } else { 1.0 }
    }
}

fn length(v: Vector) -> f32 {
    v.iter().map(|v| v * v).sum::<f32>().sqrt()
}

/// Gentle at both ends.
fn smooth(share: f32) -> f32 {
    let s = share.clamp(0.0, 1.0);
    s * s * (3.0 - 2.0 * s)
}

fn mix(a: Flat, b: Flat, share: f32) -> Flat {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share)
}

/// Where a character stands and looks, in the world.
#[derive(Clone, Copy)]
pub struct Stand {
    pub at: Flat,
    pub angle: f32,
    /// World units to a model's.
    pub scale: f32,
    /// Where the model's middle is moved to on the ground (its x and z).
    pub offset: Flat,
}

impl Stand {
    /// The character with its x, y, z and angle at `place`.
    pub fn new(character: Character, place: [f32; 4]) -> Self {
        let (size, offset) = character.model().get_checked().map_or((1.0, [0.0; 2]), |m| (m.size().get(), [m.offset().x().get(), m.offset().z().get()]));
        Stand { at: [place[0], place[1]], angle: place[3], scale: MODEL_SCALE.get() * size, offset }
    }
    /// A model's direction (x to the side, z ahead) on the ground.
    fn turned(&self, x: f32, z: f32) -> Flat {
        let (sin, cos) = self.angle.sin_cos();
        [(z * cos + x * sin) * self.scale, (z * sin - x * cos) * self.scale]
    }
    fn place(&self, p: Vector) -> Flat {
        let v = self.turned(p[0] + self.offset[0], p[2] + self.offset[1]);
        [self.at[0] + v[0], self.at[1] + v[1]]
    }
    /// How far to the model's side (its x) a place in the world is.
    fn side(&self, at: Flat) -> f32 {
        self.back([at[0] - self.at[0], at[1] - self.at[1]])[0] - self.offset[0]
    }
    /// A way on the ground as the model's (x, z).
    fn back(&self, v: Flat) -> [f32; 2] {
        let (sin, cos) = self.angle.sin_cos();
        [(v[0] * sin - v[1] * cos) / self.scale, (v[0] * cos + v[1] * sin) / self.scale]
    }
}

/// What a foot is doing.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// Held at its place.
    Stands,
    /// In the air from a frame of the walk to another, `off` its way (the model's x and z) from its
    /// place in the pose at the first: it turns with the body.
    Swings { since: f32, lands: f32, off: [f32; 2] },
    /// Stepping into the standing pose, since a tick after the walk's end (none: not yet).
    Settles { from: Flat, high: f32, since: Option<f32> },
}

/// The feet of a walking character, in the world.
#[derive(Clone)]
pub struct Feet {
    /// Where each touches the ground, or is over it (`Leg::contact`).
    at: [Flat; 2],
    /// How high each ankle is (model units).
    high: [f32; 2],
    step: [Step; 2],
    /// Which foot steps first into the standing pose, once the walk has ended.
    first: Option<usize>,
}

/// What the feet need of a drawing.
pub struct Moment<'a> {
    /// Where the character is drawn, and where the game has it.
    pub drawn: Stand,
    pub game: Stand,
    /// The walk's frame, from its first and not wrapped, and the world units moved in a frame.
    pub frame: f32,
    pub step: f32,
    /// Ticks since the body stopped.
    pub ended: Option<f32>,
    /// The pose without the walk.
    pub standing: &'a [f32],
}

impl Feet {
    /// The feet as they stand in `pose`.
    pub fn new(gait: &Gait, pose: &[f32], stand: Stand) -> Self {
        let legs = gait.legs.each_ref();
        Feet { at: legs.map(|l| stand.place(l.contact.at(pose))), high: legs.map(|l| l.ankle.at(pose)[1]), step: [Step::Stands; 2], first: None }
    }

    /// For the log: how far each foot has moved over the ground since `before`, what it does, and
    /// how far apart they are to the side (1: as in the walk on average, below 0: crossed).
    pub fn moved(&self, before: &Feet, gait: &Gait, stand: Stand) -> String {
        let foot = |k: usize| {
            let moved = (self.at[k][0] - before.at[k][0]).hypot(self.at[k][1] - before.at[k][1]);
            let step = match self.step[k] {
                Step::Stands => "stands",
                Step::Swings { .. } => "swings",
                Step::Settles { .. } => "settles",
            };
            format!("{step} {moved:.3}")
        };
        let apart = (stand.side(self.at[1]) - stand.side(self.at[0])) / (gait.legs[1].side - gait.legs[0].side);
        format!("{}, {}, apart {apart:.2}", foot(0), foot(1))
    }

    /// True once both feet stand as in the standing pose.
    pub fn settled(ended: f32) -> bool {
        ended >= SETTLE
    }

    /// Puts the legs of `pose` to where the feet are at this moment.
    pub fn pose(&mut self, gait: &Gait, pose: &mut [f32], now: &Moment) {
        if now.ended.is_none() {
            self.first = None;
        } else if self.first.is_none() {
            // The foot in the air first, else the one farther from where it will stand.
            let far = |k: usize| {
                let to = now.game.place(gait.legs[k].contact.at(now.standing));
                (to[0] - self.at[k][0]).hypot(to[1] - self.at[k][1])
            };
            let first = match self.step {
                [Step::Swings { .. }, Step::Stands] => 0,
                [Step::Stands, Step::Swings { .. }] => 1,
                _ => usize::from(far(1) > far(0)),
            };
            self.first = Some(first);
            self.step = [0, 1].map(|k| Step::Settles { from: self.at[k], high: self.high[k], since: None });
        }
        for (k, leg) in gait.legs.iter().enumerate() {
            let (ankle, hip) = (leg.ankle.at(pose), leg.hip.at(pose));
            let own = now.drawn.place(leg.contact.at(pose));
            let mut lift = 0.0;
            let at = match now.ended {
                Some(ended) => {
                    if !matches!(self.step[k], Step::Settles { .. }) {
                        self.step[k] = Step::Settles { from: self.at[k], high: self.high[k], since: None };
                    }
                    let Step::Settles { from, high, since } = self.step[k] else { unreachable!() };
                    let stands = leg.ankle.at(now.standing);
                    let to = now.game.place(leg.contact.at(now.standing));
                    // In its turn, or once its leg can't reach farther or the body has turned over it.
                    let off = now.drawn.back([from[0] - own[0], from[1] - own[1]]);
                    let away = (ankle[0] + off[0] - hip[0]).hypot(ankle[2] + off[1] - hip[2]);
                    let turn = if self.first == Some(k) { 0.0 } else { SETTLE - STEP };
                    let aside = off[0].abs() > ASIDE * gait.apart();
                    let since = since.or((ended >= turn || aside || away > leg.reach(ankle, hip)).then_some(ended.min(turn)));
                    self.step[k] = Step::Settles { from, high, since };
                    let share = since.map_or(0.0, |since| ((ended - since) / STEP).clamp(0.0, 1.0));
                    // As high as the step is long, up to the walk's own.
                    let long = (to[0] - from[0]).hypot(to[1] - from[1]) / (now.drawn.scale * gait.height);
                    lift = 2.0 * LIFT * (long / 0.15).min(1.0) * (share * std::f32::consts::PI).sin();
                    // Down to the ground as it stands, however high the walk's last pose holds it.
                    lift += (high + (stands[1] - high) * smooth(share) - ankle[1]) / gait.height;
                    let at = mix(from, to, smooth(share));
                    // The body still moves on: the foot comes along in the air, never farther off
                    // than its leg reaches.
                    let off = now.drawn.back([at[0] - own[0], at[1] - own[1]]);
                    let (x, z) = (ankle[0] + off[0] - hip[0], ankle[2] + off[1] - hip[2]);
                    let much = (leg.reach(ankle, hip) / x.hypot(z)).min(1.0);
                    let short = now.drawn.turned(x * (much - 1.0), z * (much - 1.0));
                    [at[0] + short[0], at[1] + short[1]]
                }
                None => {
                    if matches!(self.step[k], Step::Settles { .. }) {
                        self.step[k] = Step::Stands;
                    }
                    self.walk(gait, k, now, pose, own, ankle, hip, &mut lift)
                }
            };
            let at = if let Step::Stands = self.step[k] { at } else { gait.on_its_side(k, at, &now.drawn) };
            // A foot tilted in the air doesn't sink into the ground as it comes down.
            let ground = gait.ground.min(leg.sole.lowest(now.standing));
            lift = lift.max((ground - leg.sole.lowest(pose)) / gait.height);
            self.at[k] = at;
            self.high[k] = ankle[1] + lift * gait.height;
            let off = now.drawn.back([at[0] - own[0], at[1] - own[1]]);
            shift(pose, leg, [off[0], lift * gait.height, off[1]], ankle[1], hip[1]);
        }
    }

    /// Where foot `k` is on the walk; `own` its place in the pose.
    #[allow(clippy::too_many_arguments)] // the leg's places, worked out once for both branches
    fn walk(&mut self, gait: &Gait, k: usize, now: &Moment, pose: &[f32], own: Flat, ankle: Vector, hip: Vector, lift: &mut f32) -> Flat {
        let leg = &gait.legs[k];
        let since_landing = (now.frame - leg.lands).rem_euclid(gait.frames);
        let stands = (leg.lifts - leg.lands).rem_euclid(gait.frames);
        let reach = leg.reach(ankle, hip);
        let on_ground = since_landing < stands;
        if let Step::Stands = self.step[k] {
            let off = now.drawn.back([self.at[k][0] - own[0], self.at[k][1] - own[1]]);
            let behind = hip[2] - (ankle[2] + off[1]);
            let aside = off[0].abs() > ASIDE * gait.apart();
            if on_ground && behind <= reach && !aside {
                // On the ground all the while, where the animation has it a little over it.
                let down = (since_landing.min(stands - since_landing) / 3.0).min(1.0);
                *lift = (gait.ground - leg.sole.lowest(pose)).min(0.0) * down / gait.height;
                return self.at[k];
            }
            let since = now.frame;
            // The frame it lands on next, or, turned away from its place with time to stand on, a
            // quick step.
            let next = (leg.lands - since).rem_euclid(gait.frames);
            let quick = aside && on_ground && stands - since_landing > 2.0 * BACK_TO_SIDE;
            let lands = since + if quick { BACK_TO_SIDE } else { next };
            self.step[k] = Step::Swings { since, lands, off };
        }
        let Step::Swings { since, lands, off } = self.step[k] else { return own };
        let share = if lands > since { (now.frame - since) / (lands - since) } else { 1.0 };
        // Held back over the ground by `slip` a frame: half of it before its place, half behind.
        let slip = (now.step / now.drawn.scale - gait.pace).max(0.0);
        let stands_on = stands - (lands - leg.lands).rem_euclid(gait.frames).min(stands);
        let ahead = (slip * stands_on / 2.0).min((reach + hip[2] - ankle[2]).max(0.0));
        let [x, z] = mix(off, [0.0, ahead], smooth(share));
        let at = now.drawn.turned(x, z);
        *lift = LIFT * (share.clamp(0.0, 1.0) * std::f32::consts::PI).sin();
        if share >= 1.0 {
            self.step[k] = Step::Stands;
        }
        [own[0] + at[0], own[1] + at[1]]
    }
}

/// Shifts a leg in a pose: its foot by `off`, its upper bones' points by the share of it that they
/// are down from the hip's height to the ankle's.
fn shift(pose: &mut [f32], leg: &Leg, off: Vector, ankle: f32, hip: f32) {
    for &bone in &leg.foot {
        for i in 0..3 {
            pose[bone * 12 + 9 + i] += off[i];
        }
    }
    let down = hip - ankle;
    if down <= 0.0 {
        return;
    }
    for &bone in &leg.upper {
        let m = &mut pose[bone * 12..bone * 12 + 12];
        for row in 0..4 {
            let height = m[row * 3 + 1];
            let share = if row == 3 { (hip - height) / down } else { -height / down };
            for i in 0..3 {
                m[row * 3 + i] += off[i] * share;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAMES: usize = 20;

    /// Hips (bone 0) on two legs, each a thigh, a shin and a foot.
    fn figure() -> Vec<Point> {
        let mut points = vec![Point { rest: [0.0, 28.0, 0.0], own: 0.0, bones: vec![(0, 1.0)] }];
        for (k, x) in [(0usize, -2.0f32), (1, 2.0)] {
            let bone = |i: usize| 1 + 3 * k + i;
            let mut add = |y: f32, bones: Vec<(usize, f32)>| points.push(Point { rest: [x, y, 0.0], own: 0.0, bones });
            add(13.0, vec![(0, 0.5), (bone(0), 0.5)]);
            add(10.0, vec![(bone(0), 1.0)]);
            add(7.0, vec![(bone(0), 0.5), (bone(1), 0.5)]);
            add(4.0, vec![(bone(1), 1.0)]);
            add(2.0, vec![(bone(1), 0.5), (bone(2), 0.5)]);
            add(0.0, vec![(bone(2), 1.0)]);
        }
        points
    }

    /// The figure's pose, each leg slanted to put its foot at (height, ahead).
    fn pose(feet: [(f32, f32); 2]) -> Vec<f32> {
        let still = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
        let mut pose = still.repeat(7);
        for (k, (up, ahead)) in feet.into_iter().enumerate() {
            for i in 0..3 {
                let m = &mut pose[(1 + 3 * k + i) * 12..][..12];
                if i == 2 {
                    (m[10], m[11]) = (up, ahead);
                } else {
                    // z grows, and y, by the way down from 13 to 2.
                    (m[4], m[10]) = (1.0 - up / 11.0, up * 13.0 / 11.0);
                    (m[5], m[11]) = (-ahead / 11.0, ahead * 13.0 / 11.0);
                }
            }
        }
        pose
    }

    /// Ahead 5 to behind 5 on the ground over half the walk, then back through the air.
    fn walk() -> Vec<Vec<f32>> {
        let foot = |frame: usize| {
            let t = (frame % FRAMES) as f32 / (FRAMES / 2) as f32;
            if t <= 1.0 { (0.0, 5.0 - 10.0 * t) } else { (3.0 * (1.0 - (2.0 * t - 3.0).abs()), 10.0 * t - 15.0) }
        };
        (0..FRAMES).map(|f| pose([foot(f), foot(f + FRAMES / 2)])).collect()
    }

    #[test]
    fn finds_the_legs() {
        let gait = Gait::new(&figure(), &walk(), &mut String::new()).expect("a walk on two feet");
        assert_eq!(gait.legs.each_ref().map(|l| l.foot.clone()), [BTreeSet::from([3]), BTreeSet::from([6])]);
        assert_eq!(gait.legs.each_ref().map(|l| l.upper.clone()), [BTreeSet::from([1, 2]), BTreeSet::from([4, 5])]);
        assert_eq!([gait.legs[0].lands, gait.legs[0].lifts], [0.0, 10.0]);
        assert!((gait.pace - 1.0).abs() < 1e-4);
        // One that never lifts its feet doesn't walk.
        assert!(Gait::new(&figure(), &vec![pose([(0.0, 0.0); 2]); FRAMES], &mut String::new()).is_none());
    }

    #[test]
    fn feet_stay_where_they_stand() {
        let (gait, poses) = (Gait::new(&figure(), &walk(), &mut String::new()).unwrap(), walk());
        let standing = pose([(0.0, 0.0); 2]);
        let stand = |x: f32| Stand { at: [x, 0.0], angle: 0.0, scale: 1.0, offset: [0.0; 2] };
        let mut feet = Feet::new(&gait, &standing, stand(0.0));
        let (mut held, mut x) = (0, 0.0);
        for frame in 0..60 {
            // Half as far again as the animation steps.
            x += 1.5;
            let mut now = poses[frame % FRAMES].clone();
            let before = feet.clone();
            let moment = Moment { drawn: stand(x), game: stand(x), frame: frame as f32, step: 1.5, ended: None, standing: &standing };
            feet.pose(&gait, &mut now, &moment);
            for (k, leg) in gait.legs.iter().enumerate() {
                let ankle = moment.drawn.place(leg.ankle.at(&now));
                let foot = moment.drawn.place(leg.contact.at(&now));
                assert!((foot[0] - feet.at[k][0]).abs() < 1e-3, "the leg follows its foot");
                let long = leg.longest * STRETCH;
                assert!((ankle[0] - x).abs() <= long, "{ankle:?} at {x}");
                if matches!((before.step[k], feet.step[k]), (Step::Stands, Step::Stands)) {
                    assert_eq!(before.at[k], feet.at[k]);
                    held += 1;
                }
            }
        }
        assert!(held > 40, "a foot held in {held} of 120");
        // Both step to where they stand.
        for ended in 0..=12 {
            let mut now = standing.clone();
            let moment = Moment { drawn: stand(x), game: stand(x), frame: 60.0, step: 1.5, ended: Some(ended as f32), standing: &standing };
            feet.pose(&gait, &mut now, &moment);
        }
        assert!(feet.at.iter().all(|at| (at[0] - x).abs() < 1e-3), "{:?} at {x}", feet.at);
    }

    #[test]
    fn feet_dont_cross_as_the_body_turns() {
        let (gait, poses) = (Gait::new(&figure(), &walk(), &mut String::new()).unwrap(), walk());
        let standing = pose([(0.0, 0.0); 2]);
        for start in 0..FRAMES {
            for turn in [0.12, -0.12, 0.25, -0.25] {
                let stand = |i: usize| Stand { at: [i as f32, 0.0], angle: (turn * i as f32).clamp(-3.1, 3.1), scale: 1.0, offset: [0.0; 2] };
                let mut feet = Feet::new(&gait, &standing, stand(0));
                for i in 0..40 {
                    let mut now = poses[(start + i) % FRAMES].clone();
                    let ended = (i >= 28).then(|| i as f32 - 28.0);
                    let stand = stand(i.min(28));
                    feet.pose(&gait, &mut now, &Moment { drawn: stand, game: stand, frame: (start + i) as f32, step: 1.0, ended, standing: &standing });
                    let apart = (stand.side(feet.at[1]) - stand.side(feet.at[0])) / (gait.legs[1].side - gait.legs[0].side);
                    assert!(apart > 0.1, "from frame {start}, turning {turn}: {apart} apart at {i}");
                }
            }
        }
    }

    #[test]
    fn world_and_model_agree() {
        let stand = Stand { at: [3.0, 4.0], angle: 0.7, scale: 2.5, offset: [0.0; 2] };
        let way = stand.back(stand.turned(1.5, -2.0));
        assert!((way[0] - 1.5).abs() < 1e-5 && (way[1] + 2.0).abs() < 1e-5);
    }
}
