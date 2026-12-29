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
//! early too, and in the air stays on its own side. Setting off, the feet leave from where they stood.
//!
//! **The body** comes down as far as the legs need to keep their length over the longer steps, and
//! the knees bend (`lower`): evenly, by what each step of the walk needs (`Gait::dips`; stride.rs, `Dip`).
//!
//! **Where they slide:** round a corner the feet turn with the body, which is drawn coming round over
//! about a step (turn_speed.rs, `Behind`). And no foot is held farther from its place in the
//! animation than a straight walk needs (`PULLED`): when a walk turns back or changes its way all the
//! time, it slides rather than stretch the leg.
//!
//! **Arriving:** the walk's end is known some steps before (walk_ease.rs). The last foot to land
//! ahead does so where it stands afterwards, and the other closes up to it as the body stops
//! (`Arrival`); the steps before go a little quicker for that, by a few percent mostly. Where no
//! landing fits, or a walk ends some other way, one foot after the other steps to its place in the
//! standing pose once the body stops, the second as the first lands, so that the body doesn't leave
//! both behind. An order given while a foot is in the air can change where it lands: it goes on
//! from where it is then (`started`), no faster than `FASTEST`, and stands where it gets to.
//!
//! A turn on the spot: turning.rs.
//!
//! Only for models with two legs that can be told apart: the others (the hound on its four, Garcia,
//! whose cement blocks aren't joined to his legs) keep stride.rs's pose.
//! Off: `--no-planted-feet`. With `--log-camera` a line per walk says what was found, and one per
//! drawing how far each foot moved over the ground.

pub mod turning;

use bridge::characters::{Character, MODEL_SCALE};
use super::walk_ease::Way;
use crate::game::battle::turn_speed::signed;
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
/// A foot is held until it is this far to the side out of its place, toward the other foot, in
/// shares of the way between the feet, as the body turns over it.
const ASIDE: f32 = 0.4;
/// The same away from the other foot, where it is in no way: characters stand wider than they walk.
const WIDE: f32 = 1.25;
/// How near a foot in the air comes to the middle between the feet, in the same shares.
const OWN_SIDE: f32 = 0.1;
/// How fast a foot goes over the ground at most once an order has changed where it lands, in times the
/// mean of a step straight ahead.
const FASTEST: f32 = 2.0;
/// How many frames of the walk a foot takes to step back to its side.
const BACK_TO_SIDE: f32 = 6.0;
/// The farthest a foot is drawn from its place in the animation, past which it slides: in lengths of the
/// leg, or, for one that takes long steps on short legs, of what a walk straight ahead needs.
const PULLED: (f32, f32) = (0.5, 1.6);
/// How much farther than a leg reaches a standing foot may be: it lifts before that on a straight way.
const DRAGS: f32 = 1.07;
/// How many ticks the feet take to step into the standing pose.
const SETTLE: f32 = 10.0;
/// How many of them a foot's step takes: a long one, and the shortest.
const STEP: f32 = 5.0;
const SHORT_STEP: f32 = 1.0;
/// How long a long one is, in lengths of the leg.
const LONG: f32 = 0.5;
/// How many ticks the feet of a turn on the spot take to point ahead in the walk that follows it.
const STRAIGHTEN: f32 = 4.0;
/// A foot this near its place in the standing pose glides there, in lengths of the leg.
const NEAR: f32 = 0.08;
/// How many ticks before the first foot lands the second one lifts.
const OVERLAP: f32 = 1.0;
/// How many of a walk's last steps are timed for its end.
const LAST_STEPS: f32 = 3.0;
/// How much slower or quicker they go for it at most: else the walk ends as if nothing was known.
const PACE: (f32, f32) = (0.9, 1.3);
/// How much worse it is for them to go slower than quicker.
const SLOWER: f32 = 2.0;
/// How far the body is from the end at least as the last step but one lands, in frames of the walk.
const CLOSING: f32 = 2.0;
/// How far ahead that foot lands at least, of the farthest it can.
const NEAREST: f32 = 0.5;
/// The fewest ticks the closing step takes.
const CLOSES: f32 = 6.0;

/// How many times their length a thigh and a shin may be before the body comes down for them: not to
/// be seen, and it would come down much farther for the last bit.
const GIVES: f32 = 1.04;
/// How far ahead a straight knee counts as bent, in lengths of the thigh: so it bends no other way.
const AHEAD: f32 = 0.03;
/// How far to each side a dip of the body is rounded, in shares of the walk's frames.
const ROUNDED: f32 = 0.08;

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

/// The lengths of a thigh and a shin.
type Bones = [f32; 2];

struct Knee {
    joint: Joint,
    thigh: usize,
    shin: usize,
}

struct Leg {
    foot: BTreeSet<usize>,
    /// The shin's and the thigh's bones.
    upper: BTreeSet<usize>,
    /// The middle of each one's own points, as modelled.
    middles: Vec<(usize, Vector)>,
    /// The foot's own points.
    sole: Joint,
    /// Those of them that stay on the ground the longest: what is held there (the toes of a foot
    /// that rolls).
    contact: Joint,
    ankle: Joint,
    hip: Joint,
    /// Between a thigh and a shin: none for a leg of other bones.
    knee: Option<Knee>,
    /// How far to the side (x) it touches the ground, on average.
    side: f32,
    /// How far ahead (z) it can touch the ground as it lands.
    farthest: f32,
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
    /// How far the hip has to come down for the leg to be no longer with its foot moved by `off` than
    /// it was, or than its thigh and shin (`bones`; else its longest in the animation) reach.
    fn sinks(&self, ankle: Vector, hip: Vector, off: Vector, bones: Option<Bones>) -> f32 {
        let own: Vector = std::array::from_fn(|i| hip[i] - ankle[i]);
        let long = length(own).max(bones.map_or(self.longest, |b| ((b[0] + b[1]) * GIVES).min(self.longest)));
        let [x, up, z] = std::array::from_fn(|i| own[i] - off[i]);
        (up - (long * long - x * x - z * z).max(0.0).sqrt()).max(0.0)
    }
    /// How long the thigh and the shin are in a pose, for a leg with a knee.
    fn bones(&self, pose: &[f32]) -> Option<Bones> {
        let at = self.knee.as_ref()?.joint.at(pose);
        Some([distance(self.hip.at(pose), at), distance(self.ankle.at(pose), at)])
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
    /// The walk's poses, a frame each.
    poses: Vec<Vec<f32>>,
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
            let middles = upper.iter().filter_map(|b| Some((*b, own.get(b)?))).map(|(b, own)| {
                (b, std::array::from_fn(|i| own.iter().map(|&p| points[p].rest[i]).sum::<f32>() / own.len() as f32))
            });
            let middles: Vec<(usize, Vector)> = middles.collect();
            let knee = if let [a, b] = middles[..] && upper.len() == 2 {
                let (thigh, shin) = if a.1[1] > b.1[1] { (a.0, b.0) } else { (b.0, a.0) };
                Joint::between(points, &BTreeSet::from([thigh]), &|b| b == shin).map(|joint| Knee { joint, thigh, shin })
            } else {
                None
            };
            let farthest = {
                let (ankle, hip) = ways[lands as usize];
                let down = hip[1] - ankle[1];
                hip[2] + ((longest * STRETCH).powi(2) - down * down).max(0.0).sqrt() - ankle[2] + ahead[lands as usize]
            };
            Some(Leg { farthest, foot, upper, middles, sole, contact, ankle, hip, knee, side, lands, lifts, longest })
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
        Some(Gait { legs, frames, ground, height, pace, poses: poses.to_vec() })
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

    /// A foot `off` to the side (the model's x) of its place in the pose is too far out of it.
    fn aside(&self, k: usize, off: f32) -> bool {
        let out = off * (self.legs[k].side - self.legs[1 - k].side).signum();
        out < -ASIDE * self.apart() || out > WIDE * self.apart()
    }

    /// How far the body comes down at each frame of a walk straight ahead by `step` model units a
    /// frame: evenly, and at each at least as far as the legs need to keep their length.
    pub fn dips(&self, step: f32) -> Vec<f32> {
        let count = self.poses.len();
        let stand = |i: usize| Stand { at: [step * i as f32, 0.0], angle: 0.0, scale: 1.0, offset: [0.0; 2] };
        let mut feet = Feet::new(self, &self.poses[0], stand(0));
        // From the third time round it repeats.
        let needed: Vec<f32> = (0..3 * count).map(|i| {
            let mut pose = self.poses[i % count].clone();
            feet.pose(self, &mut pose, &Moment { drawn: stand(i), game: stand(i), frame: i as f32, step, ended: None, time: 0.0, standing: &self.poses[0], arrival: None, left: 0.0, corner: false });
            feet.sinks
        }).skip(2 * count).collect();
        // The most around each frame, then the mean of that over as many.
        let wide = (count as f32 * ROUNDED).round() as usize;
        let around = |values: &[f32], i: usize| (0..=2 * wide).map(|k| values[(i + count + k - wide) % count]).collect::<Vec<_>>();
        let most: Vec<f32> = (0..count).map(|i| around(&needed, i).into_iter().fold(0.0, f32::max)).collect();
        (0..count).map(|i| {
            let shares = (0..=2 * wide).map(|k| (wide + 1 - k.abs_diff(wide)) as f32);
            around(&most, i).into_iter().zip(shares).map(|(v, share)| v * share).sum::<f32>() / ((wide + 1) * (wide + 1)) as f32
        }).collect()
    }

    /// How long each leg's thigh and shin are in a pose.
    pub fn bones(&self, pose: &[f32]) -> [Option<Bones>; 2] {
        self.legs.each_ref().map(|leg| leg.bones(pose))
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

fn distance(a: Vector, b: Vector) -> f32 {
    length(std::array::from_fn(|i| b[i] - a[i]))
}

/// Gentle at both ends.
fn smooth(share: f32) -> f32 {
    let s = share.clamp(0.0, 1.0);
    s * s * (3.0 - 2.0 * s)
}

fn mix(a: Flat, b: Flat, share: f32) -> Flat {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share)
}

/// Where a way to `to` began that is `at` after `share` of it (`mix`).
fn started(at: Flat, to: Flat, share: f32) -> Flat {
    mix(to, at, 1.0 / (1.0 - share.clamp(0.0, 0.999)))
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
    /// A place in the world from the character's middle, as the model's (x, z).
    fn from_middle(&self, at: Flat) -> Flat {
        self.back([at[0] - self.at[0], at[1] - self.at[1]])
    }
    /// How far to the model's side (its x) a place in the world is.
    fn side(&self, at: Flat) -> f32 {
        self.from_middle(at)[0] - self.offset[0]
    }
    /// A way on the ground as the model's (x, z).
    fn back(&self, v: Flat) -> [f32; 2] {
        let (sin, cos) = self.angle.sin_cos();
        [(v[0] * sin - v[1] * cos) / self.scale, (v[0] * cos + v[1] * sin) / self.scale]
    }
}

/// How a walk ends: one foot lands where it stands afterwards, and the other closes up to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    /// The foot that lands first, and the walk's frame it does so at.
    first: usize,
    lands: f32,
    /// The way that is left then (world units).
    rest: f32,
    /// Where the walk ends, and the way it goes there.
    end: Flat,
    faces: f32,
    /// How much quicker the steps go until then.
    pace: f32,
}

impl Arrival {
    /// Of a walk at `frame` that goes `way` by `step` world units a frame: `last` as it was found, or
    /// the one that needs the least change of the last steps' pace. None while the end isn't near, or
    /// where no landing fits. `scale` as in `Stand`.
    pub fn of(last: Option<Arrival>, gait: &Gait, standing: &[f32], frame: f32, way: &Way, step: f32, scale: f32) -> Option<Arrival> {
        let (end, left) = (way.end(), way.left(0.0));
        let same = |a: &Arrival| (a.end[0] - end[0]).hypot(a.end[1] - end[1]) < step;
        if !way.ends() || standing.len() < 12 || step <= 0.0 {
            return None;
        }
        if let Some(last) = last.filter(same) {
            return Some(last);
        }
        if left > LAST_STEPS * gait.frames / 2.0 * step || left < 2.0 * CLOSING * step {
            return None;
        }
        let ends = (0..2).flat_map(|k| {
            let leg = &gait.legs[k];
            let lands = frame + (leg.lands - frame).rem_euclid(gait.frames);
            // It lands ahead of the body, as far as it reaches or nearer.
            let stands = leg.contact.at(standing)[2];
            let least = ((leg.farthest * NEAREST - stands) * scale).max(CLOSING * step);
            let most = ((leg.farthest - stands) * scale).max(least);
            [lands, lands + gait.frames].map(|lands| {
                let rest = (left - (lands - frame) * step).clamp(least, most);
                Arrival { first: k, lands, rest, end, faces: way.heading(way.ticks()).unwrap_or(0.0), pace: (lands - frame) * step / (left - rest) }
            })
        });
        // Slower steps are longer ones.
        let change = |a: &Arrival| if a.pace >= 1.0 { a.pace.ln() } else { -SLOWER * a.pace.ln() };
        ends.filter(|a| (PACE.0..=PACE.1).contains(&a.pace)).min_by(|a, b| change(a).total_cmp(&change(b)))
    }

    /// For the log.
    pub fn told(&self, frame: f32) -> String {
        format!(" foot {} lands in {:.1} frames, {:.2} before the end, pace {:.2}", self.first, self.lands - frame, self.rest, self.pace)
    }

    /// How many frames the walk goes on by from `frame` in the next `ticks` on its `way`: `usual` ones
    /// once the foot has landed.
    pub fn frames(&self, frame: f32, usual: f32, way: &Way, ticks: f32) -> f32 {
        let (left, next) = (way.left(0.0) - self.rest, way.left(ticks) - self.rest);
        if self.lands <= frame || left <= 0.0 || (self.pace - 1.0).abs() < 0.005 { usual } else { (self.lands - frame) * (1.0 - next / left).min(1.0) }
    }

    /// Foot `k`, which lands at the frame `lands`, is the first with that.
    fn lands_with(&self, k: usize, lands: f32) -> bool {
        self.first == k && (lands - self.lands).abs() < 0.5
    }

    fn stand(&self, now: &Moment) -> Stand {
        Stand { at: self.end, angle: self.faces, ..now.drawn }
    }
}

/// What a foot is doing.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// Held at its place.
    Stands,
    /// In the air from a frame of the walk to another, `off` its way (the model's x and z) from its
    /// place in the pose at the first: it turns with the body. Or straight `from` a place in the world
    /// to where it stands after the walk. `changed`: it lifted for another place than it goes to now.
    Swings { since: f32, lands: f32, off: [f32; 2], from: Option<Flat>, changed: bool },
    /// Closing up to the other one as the walk ends (`Arrival`), its times as `Moment::time`.
    Closes(Settling),
    /// Stepping into the standing pose.
    Settles(Settling),
}

/// A foot's step into the standing pose.
#[derive(Clone, Copy, Debug)]
struct Settling {
    from: Flat,
    high: f32,
    /// How much of its step in the walk was done as that ended (0 on the ground): the more, the
    /// less it has to gather speed.
    flying: f32,
    /// The tick after the walk's end it starts at (none: not yet), and how many it takes.
    since: Option<(f32, f32)>,
    /// How much of it is done.
    done: f32,
}

impl Settling {
    /// Where the foot is at `time` on its way `to` where it stands, and how high its ankle, there
    /// `stands` high (in heights of the model, `height`, which is `size` in the world).
    fn at(&mut self, time: f32, to: Flat, stands: f32, size: f32, height: f32) -> (Flat, f32) {
        self.done = self.since.map_or(0.0, |(since, takes)| ((time - since) / takes).clamp(0.0, 1.0));
        let share = self.done;
        let gone = smooth(share) + (1.0 - (1.0 - share).powi(2) - smooth(share)) * self.flying;
        // As high as the step is long, up to the walk's own.
        let long = (to[0] - self.from[0]).hypot(to[1] - self.from[1]) / size;
        let arc = 2.0 * LIFT * (long / 0.15).min(1.0) * (share * std::f32::consts::PI).sin();
        // Down to the ground as it stands, however high the walk's last pose holds it.
        (mix(self.from, to, gone), arc + (self.high + (stands - self.high) * smooth(share)) / height)
    }
}

/// The feet of a walking character, in the world.
#[derive(Clone)]
pub struct Feet {
    /// Where each touches the ground, or is over it (`Leg::contact`).
    at: [Flat; 2],
    /// How high each ankle is (model units).
    high: [f32; 2],
    step: [Step; 2],
    /// The foot that steps first into the standing pose, once the walk has ended, and the tick after
    /// it that the other one follows at.
    first: Option<(usize, f32)>,
    /// How far each pointed off the body as the walk set off in a turn on the spot, and when.
    twist: Option<([f32; 2], f32)>,
    /// The body's angle at the last drawing.
    angle: f32,
    /// The walk's frame at the last drawing, and how it was to end.
    frame: Option<f32>,
    arrival: Option<Arrival>,
    /// How far each is from its place in the animation, in lengths of the leg (for the log).
    pulled: [f32; 2],
    /// How far the body has to come down for the legs to keep their length (model units).
    pub sinks: f32,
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
    /// The time, in ticks.
    pub time: f32,
    /// The pose without the walk.
    pub standing: &'a [f32],
    /// How the walk ends, once that is near, and the ticks left until the body stops.
    pub arrival: Option<Arrival>,
    pub left: f32,
    /// The body comes round a corner.
    pub corner: bool,
}

impl Moment<'_> {
    /// How far a standing foot is held back over the ground in a frame of the walk (model units).
    fn slip(&self, gait: &Gait) -> f32 {
        (self.step / self.drawn.scale - gait.pace).max(0.0)
    }
    /// Where the leg's foot will stand. The body turns there as it is drawn: the game has its
    /// angle a tick at a time, and at the end of a unit's turn all at once.
    fn goal(&self, leg: &Leg) -> Flat {
        Stand { angle: self.drawn.angle, ..self.game }.place(leg.contact.at(self.standing))
    }
    /// How far from there `at` is, in lengths of the leg.
    fn away(&self, leg: &Leg, at: Flat) -> f32 {
        let to = self.goal(leg);
        (to[0] - at[0]).hypot(to[1] - at[1]) / (leg.longest * self.drawn.scale)
    }
}

/// How many ticks a step into the standing pose takes, `far` as in `Moment::away`; down to half
/// as many for a foot in the air already, `flying` as in `Settling`.
fn step_ticks(far: f32, flying: f32) -> f32 {
    if far < NEAR { STEP } else { ((STEP * far / LONG).min(STEP) * (1.0 - flying / 2.0)).max(SHORT_STEP) }
}

impl Feet {
    /// The feet as they stand in `pose`.
    pub fn new(gait: &Gait, pose: &[f32], stand: Stand) -> Self {
        let legs = gait.legs.each_ref();
        Feet { at: legs.map(|l| stand.place(l.contact.at(pose))), high: legs.map(|l| l.ankle.at(pose)[1]), step: [Step::Stands; 2], first: None, twist: None, angle: stand.angle, frame: None, arrival: None, pulled: [0.0; 2], sinks: 0.0 }
    }

    /// The feet of a character that sets off while it turns on the spot.
    pub fn after_turn(gait: &Gait, turning: turning::Turning, pose: &[f32], stand: Stand, time: f32) -> Self {
        let (at, high, in_the_air, twist) = turning.into_walk(gait, pose, stand.angle);
        // One in the air swings on (`pose`).
        let step = [0, 1].map(|k| {
            let settling = Settling { from: at[k], high: high[k], flying: 0.0, since: None, done: 0.5 };
            if in_the_air[k] { Step::Settles(settling) } else { Step::Stands }
        });
        Feet { at, high, step, first: None, twist: Some((twist, time)), angle: stand.angle, frame: None, arrival: None, pulled: [0.0; 2], sinks: 0.0 }
    }

    /// For the log: how far each foot has moved over the ground since `before`, what it does, how
    /// far apart they are to the side (1: as in the walk on average, below 0: crossed), how far each
    /// is ahead of its hip in `pose`, in lengths of the leg, and how many times as long as `bones` its
    /// thigh and shin are.
    pub fn moved(&self, before: &Feet, gait: &Gait, stand: Stand, pose: &[f32], bones: [Option<Bones>; 2]) -> String {
        let foot = |k: usize| {
            let moved = (self.at[k][0] - before.at[k][0]).hypot(self.at[k][1] - before.at[k][1]);
            let step = match self.step[k] {
                Step::Stands => "stands",
                Step::Swings { .. } => "swings",
                Step::Closes(_) => "closes",
                Step::Settles(_) => "settles",
            };
            format!("{step} {moved:.3}")
        };
        let apart = (stand.side(self.at[1]) - stand.side(self.at[0])) / (gait.legs[1].side - gait.legs[0].side);
        let long = gait.legs.each_ref().map(|leg| length(std::array::from_fn(|i| leg.ankle.at(pose)[i] - leg.hip.at(pose)[i])) / leg.longest);
        let ahead = gait.legs.each_ref().map(|leg| (leg.ankle.at(pose)[2] - leg.hip.at(pose)[2]) / leg.longest);
        let drawn = [0, 1].map(|k| match (gait.legs[k].bones(pose), bones[k]) {
            (Some(drawn), Some(own)) => format!("{:.2} {:.2}", drawn[0] / own[0], drawn[1] / own[1]),
            _ => "- -".into(),
        });
        format!("{}, {}, apart {apart:.2}, ahead {:.2} {:.2}, pulled {:.2} {:.2}, long {:.2} {:.2}, bones {} {}", foot(0), foot(1), ahead[0], ahead[1], self.pulled[0], self.pulled[1], long[0], long[1], drawn[0], drawn[1])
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
            let far = [0, 1].map(|k| now.away(&gait.legs[k], self.at[k]));
            let flying = self.step.map(|step| match step {
                Step::Closes(step) => Some(step.done),
                Step::Swings { since, lands, .. } if lands > since => Some(((now.frame - since) / (lands - since)).clamp(0.0, 1.0)),
                Step::Swings { .. } => Some(1.0),
                _ => None,
            });
            let first = match flying.map(|f| f.is_some()) {
                [true, false] => 0,
                [false, true] => 1,
                _ => usize::from(far[1] > far[0]),
            };
            // The other one follows as it lands, but with far to go doesn't wait for it to glide.
            let glides = far[first] < NEAR && far[1 - first] > LONG / 2.0;
            let next = if glides { 0.0 } else { step_ticks(far[first], flying[first].unwrap_or(0.0)) - OVERLAP };
            self.first = Some((first, next.max(0.0)));
            let ended = now.ended.unwrap_or(0.0);
            self.step = [0, 1].map(|k| {
                if let Step::Closes(step) = self.step[k] {
                    // Goes on as it was.
                    return Step::Settles(Settling { since: step.since.map(|(since, takes)| (ended - (now.time - since), takes)), ..step });
                }
                let since = flying[k].map(|flying| (0.0, step_ticks(far[k], flying)));
                Step::Settles(Settling { from: self.at[k], high: self.high[k], flying: flying[k].unwrap_or(0.0), since, done: 0.0 })
            });
        }
        // Round a corner the feet on the ground slide with the body.
        let (sin, cos) = signed(self.angle, now.drawn.angle).sin_cos();
        self.angle = now.drawn.angle;
        if now.corner {
            let middle = now.drawn.at;
            self.at = self.at.map(|at| {
                let (x, y) = (at[0] - middle[0], at[1] - middle[1]);
                [middle[0] + x * cos - y * sin, middle[1] + y * cos + x * sin]
            });
        }
        self.sinks = 0.0;
        for (k, leg) in gait.legs.iter().enumerate() {
            let (ankle, hip) = (leg.ankle.at(pose), leg.hip.at(pose));
            let own = now.drawn.place(leg.contact.at(pose));
            let mut lift = 0.0;
            let at = match now.ended {
                Some(ended) => {
                    let Step::Settles(mut step) = self.step[k] else { unreachable!("both settle once the walk has ended") };
                    let from = step.from;
                    let stands = leg.ankle.at(now.standing);
                    let to = now.goal(leg);
                    // In its turn, or once its leg can't reach farther or the body has turned over it.
                    let off = now.drawn.back([from[0] - own[0], from[1] - own[1]]);
                    let away = (ankle[0] + off[0] - hip[0]).hypot(ankle[2] + off[1] - hip[2]);
                    let turn = self.first.map_or(0.0, |(first, next)| if first == k { 0.0 } else { next });
                    if step.since.is_none() && (ended >= turn || gait.aside(k, off[0]) || away > leg.reach(ankle, hip)) {
                        step.since = Some((ended.min(turn), step_ticks(now.away(leg, from), 0.0)));
                    }
                    let (at, up) = step.at(ended, to, stands[1], now.drawn.scale * gait.height, gait.height);
                    self.step[k] = Step::Settles(step);
                    lift = up - ankle[1] / gait.height;
                    at
                }
                None => {
                    // Walking on before it stood: a foot in the air goes on in it.
                    let closes = now.arrival.is_some_and(|a| a.first != k);
                    if let Step::Settles(Settling { done, .. }) | Step::Closes(Settling { done, .. }) = self.step[k]
                        && !(closes && self.arrival == now.arrival && matches!(self.step[k], Step::Closes(_)))
                    {
                        let off = now.drawn.back([self.at[k][0] - own[0], self.at[k][1] - own[1]]);
                        let lands = now.frame + (leg.lands - now.frame).rem_euclid(gait.frames);
                        self.step[k] = if done > 0.0 && done < 1.0 { Step::Swings { since: now.frame, lands, off, from: None, changed: false } } else { Step::Stands };
                    }
                    self.walk(gait, k, now, pose, own, ankle, hip, &mut lift)
                }
            };
            // Whatever the walk does, the leg isn't stretched: the foot comes along, in the air or
            // sliding.
            let on_ground = matches!(self.step[k], Step::Stands);
            let off = now.drawn.back([at[0] - own[0], at[1] - own[1]]);
            let stands = (leg.lifts - leg.lands).rem_euclid(gait.frames);
            let most = (PULLED.0 * leg.longest).max(PULLED.1 * now.slip(gait) * stands / 2.0);
            let near = (most / off[0].hypot(off[1])).min(1.0);
            let (x, z) = (ankle[0] + off[0] * near - hip[0], ankle[2] + off[1] * near - hip[2]);
            let reach = leg.reach(ankle, hip) * if on_ground { DRAGS } else { 1.0 };
            let within = (reach / x.hypot(z)).min(1.0);
            let mut at = at;
            if near < 1.0 || within < 1.0 {
                let slides = now.drawn.turned(off[0] * near + x * (within - 1.0), off[1] * near + z * (within - 1.0));
                at = [own[0] + slides[0], own[1] + slides[1]];
            }
            if !on_ground {
                at = gait.on_its_side(k, at, &now.drawn);
            }
            // A foot tilted in the air doesn't sink into the ground as it comes down.
            let ground = gait.ground.min(leg.sole.lowest(now.standing));
            lift = lift.max((ground - leg.sole.lowest(pose)) / gait.height);
            self.at[k] = at;
            self.high[k] = ankle[1] + lift * gait.height;
            let off = now.drawn.back([at[0] - own[0], at[1] - own[1]]);
            self.pulled[k] = off[0].hypot(off[1]) / leg.longest;
            let off = [off[0], lift * gait.height, off[1]];
            self.sinks = self.sinks.max(leg.sinks(ankle, hip, off, leg.bones(pose)));
            shift(pose, leg, off, ankle[1], hip[1]);
            if let Some((twist, since)) = self.twist {
                let left = 1.0 - smooth((now.time - since) / STRAIGHTEN);
                if left > 0.0 {
                    place_leg(pose, leg, [0.0; 3], twist[k] * left);
                }
            }
        }
        (self.frame, self.arrival) = (Some(now.frame), now.arrival);
    }

    /// Where foot `k` is on the walk; `own` its place in the pose.
    #[allow(clippy::too_many_arguments)] // the leg's places, worked out once for both branches
    fn walk(&mut self, gait: &Gait, k: usize, now: &Moment, pose: &[f32], own: Flat, ankle: Vector, hip: Vector, lift: &mut f32) -> Flat {
        let leg = &gait.legs[k];
        let since_landing = (now.frame - leg.lands).rem_euclid(gait.frames);
        let stands = (leg.lifts - leg.lands).rem_euclid(gait.frames);
        let reach = leg.reach(ankle, hip);
        let on_ground = since_landing < stands;
        // The walk's last step but one has landed: it stays there.
        let stays = now.arrival.is_some_and(|a| a.first == k && now.frame >= a.lands - 0.01);
        if let Step::Stands = self.step[k] {
            let off = now.drawn.back([self.at[k][0] - own[0], self.at[k][1] - own[1]]);
            let behind = hip[2] - (ankle[2] + off[1]);
            let aside = gait.aside(k, off[0]);
            if stays || on_ground && behind <= reach && !aside {
                // On the ground all the while, where the animation has it a little over it.
                let down = (since_landing.min(stands - since_landing) / 3.0).clamp(0.0, 1.0);
                *lift = (gait.ground - leg.sole.lowest(pose)).min(0.0) * down / gait.height;
                return self.at[k];
            }
            let since = now.frame;
            // The frame it lands on next, or, turned away from its place with time to stand on, a
            // quick step.
            let next = (leg.lands - since).rem_euclid(gait.frames);
            let quick = aside && on_ground && stands - since_landing > 2.0 * BACK_TO_SIDE;
            let lands = since + if quick { BACK_TO_SIDE } else { next };
            let last = now.arrival.is_some_and(|a| a.lands_with(k, lands));
            self.step[k] = Step::Swings { since, lands, off, from: last.then_some(self.at[k]), changed: false };
        }
        if let Some(a) = now.arrival.filter(|a| a.first != k) {
            // The step after that one is the last: up to it, as the body stops.
            if let Step::Swings { since, lands, .. } = self.step[k]
                && lands > a.lands + 1.0
            {
                let flying = ((now.frame - since) / (lands - since)).clamp(0.0, 1.0);
                let takes = now.left.max(CLOSES * (1.0 - flying / 2.0));
                self.step[k] = Step::Closes(Settling { from: self.at[k], high: self.high[k], flying, since: Some((now.time, takes)), done: 0.0 });
            }
            if let Step::Closes(mut step) = self.step[k] {
                let to = a.stand(now).place(leg.contact.at(now.standing));
                let (at, up) = step.at(now.time, to, leg.ankle.at(now.standing)[1], now.drawn.scale * gait.height, gait.height);
                self.step[k] = Step::Closes(step);
                *lift = up - ankle[1] / gait.height;
                return at;
            }
        }
        let Step::Swings { since, lands, mut off, mut from, mut changed } = self.step[k] else { return own };
        let share = if lands > since { (now.frame - since) / (lands - since) } else { 1.0 };
        let stands_on = stands - (lands - leg.lands).rem_euclid(gait.frames).min(stands);
        // Half of the way it is held back over is before its place, half behind.
        let ahead = (now.slip(gait) * stands_on / 2.0).min((reach + hip[2] - ankle[2]).max(0.0));
        let to = [0.0, ahead];
        let last = now.arrival.filter(|a| a.lands_with(k, lands)).map(|a| a.stand(now).place(leg.contact.at(now.standing)));
        // On the walk's last step it comes down as it gets there.
        let (gone, gone_last) = (smooth(share), (share + smooth(share)) / 2.0);
        // An order given meanwhile changes where it lands: it goes on from where it is.
        match last {
            Some(place) if share > 0.0 && self.arrival != now.arrival => (from, changed) = (Some(started(self.at[k], place, gone_last)), true),
            None if from.is_some() => {
                off = started(now.drawn.back([self.at[k][0] - own[0], self.at[k][1] - own[1]]), to, gone);
                (from, changed) = (None, true);
            }
            _ => {}
        }
        self.step[k] = Step::Swings { since, lands, off, from, changed };
        let at = match (from, last) {
            (Some(from), Some(place)) => mix(from, place, gone_last),
            _ => {
                let to = last.map_or(to, |place| now.drawn.back([place[0] - own[0], place[1] - own[1]]));
                let [x, z] = mix(off, to, gone);
                let way = now.drawn.turned(x, z);
                [own[0] + way[0], own[1] + way[1]]
            }
        };
        // Where it can't get in time it doesn't jump: it lands on the way there.
        let most = FASTEST * now.step * gait.frames / (gait.frames - stands) * self.frame.map_or(0.0, |frame| (now.frame - frame).max(0.0));
        let far = (at[0] - self.at[k][0]).hypot(at[1] - self.at[k][1]);
        let at = if changed && far > most { mix(self.at[k], at, most / far) } else { at };
        *lift = LIFT * (share.clamp(0.0, 1.0) * std::f32::consts::PI).sin();
        if share >= 1.0 {
            self.step[k] = Step::Stands;
        }
        at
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
    shear(pose, leg, off, ankle, hip);
}

/// Lowers the body in a pose by `by` (model units), its feet staying where they are: the knees
/// bend so that the thighs and shins are as long as `bones` (`Gait::bones`).
pub fn lower(pose: &mut [f32], gait: &Gait, by: f32, bones: [Option<Bones>; 2]) {
    let legs = gait.legs.each_ref().map(|leg| (leg, leg.ankle.at(pose), leg.hip.at(pose)));
    sink(pose, by);
    for ((leg, ankle, hip), long) in legs.into_iter().zip(bones) {
        shift(pose, leg, [0.0, by, 0.0], ankle[1] - by, hip[1] - by);
        if let Some((knee, long)) = leg.knee.as_ref().zip(long) {
            bend(pose, knee, long, [hip[0], hip[1] - by, hip[2]], ankle);
        }
    }
}

/// Puts a leg's knee where its thigh and shin are `long`, on the side it is on; on the straight way
/// from hip to ankle when that is longer.
fn bend(pose: &mut [f32], knee: &Knee, long: Bones, hip: Vector, ankle: Vector) {
    let at = knee.joint.at(pose);
    let whole = distance(hip, ankle);
    let (above, below) = (hip[1] - at[1], at[1] - ankle[1]);
    if whole <= 0.0 || above <= 0.0 || below <= 0.0 {
        return;
    }
    let down: Vector = std::array::from_fn(|i| (ankle[i] - hip[i]) / whole);
    let (along, out) = if whole >= long[0] + long[1] {
        (whole * long[0] / (long[0] + long[1]), 0.0)
    } else {
        let along = (long[0].powi(2) - long[1].powi(2) + whole * whole) / (2.0 * whole);
        (along, (long[0].powi(2) - along * along).max(0.0).sqrt())
    };
    // Where it is bent to; a straight one bends ahead.
    let mut side: Vector = std::array::from_fn(|i| at[i] - hip[i]);
    side[2] += AHEAD * long[0];
    let over: f32 = (0..3).map(|i| side[i] * down[i]).sum();
    let side: Vector = std::array::from_fn(|i| side[i] - over * down[i]);
    let wide = length(side).max(1e-6);
    let off: Vector = std::array::from_fn(|i| hip[i] + down[i] * along + side[i] / wide * out - at[i]);
    // All of the way at the knee, none at the hip and the ankle.
    for (bone, from, over) in [(knee.thigh, hip[1], -above), (knee.shin, ankle[1], below)] {
        let m = &mut pose[bone * 12..bone * 12 + 12];
        for row in 0..4 {
            let share = (m[row * 3 + 1] - if row == 3 { from } else { 0.0 }) / over;
            for i in 0..3 {
                m[row * 3 + i] += off[i] * share;
            }
        }
    }
}

/// Lowers all of a pose.
pub fn sink(pose: &mut [f32], by: f32) {
    for bone in pose.chunks_exact_mut(12) {
        bone[10] -= by;
    }
}

/// The part of `shift` above the foot.
fn shear(pose: &mut [f32], leg: &Leg, off: Vector, ankle: f32, hip: f32) {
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

/// Turns a bone's points in a pose by `angle` (radians, as `Stand::angle`) about the upright line
/// through `middle`.
fn turn_bone(pose: &mut [f32], bone: usize, angle: f32, middle: Vector) {
    let (sin, cos) = angle.sin_cos();
    let m = &mut pose[bone * 12..bone * 12 + 12];
    for row in 0..4 {
        let from = if row == 3 { [middle[0], middle[2]] } else { [0.0; 2] };
        let (x, z) = (m[row * 3] - from[0], m[row * 3 + 2] - from[1]);
        m[row * 3] = from[0] + x * cos - z * sin;
        m[row * 3 + 2] = from[1] + z * cos + x * sin;
    }
}

/// Moves a leg's foot in a pose by `off` and turns it by `twist` on the ground, the leg following
/// from nothing at the hip. Gives how far the foot has moved: no farther than the leg reaches.
fn place_leg(pose: &mut [f32], leg: &Leg, off: Vector, twist: f32) -> Vector {
    let (before, hip) = (leg.ankle.at(pose), leg.hip.at(pose));
    let on = leg.contact.at(pose);
    for &bone in &leg.foot {
        turn_bone(pose, bone, twist, on);
    }
    for &(bone, middle) in &leg.middles {
        let middle = by_bone(pose, bone, middle);
        let share = ((hip[1] - middle[1]) / (hip[1] - before[1])).clamp(0.0, 1.0);
        turn_bone(pose, bone, twist * share, middle);
    }
    // The ankle goes round the point the foot stands on.
    let (sin, cos) = twist.sin_cos();
    let (x, z) = (before[0] - on[0], before[2] - on[2]);
    let round = [on[0] + x * cos - z * sin - before[0], 0.0, on[2] + z * cos + x * sin - before[2]];
    shear(pose, leg, round, before[1], hip[1]);
    let ankle = [before[0] + round[0], before[1], before[2] + round[2]];
    let (x, z) = (ankle[0] + off[0] - hip[0], ankle[2] + off[2] - hip[2]);
    let up = [ankle[0], ankle[1] + off[1], ankle[2]];
    let much = (leg.reach(up, hip) / x.hypot(z)).min(1.0);
    let off = [off[0] + x * (much - 1.0), off[1], off[2] + z * (much - 1.0)];
    shift(pose, leg, off, ankle[1], hip[1]);
    off
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAMES: usize = 20;

    /// Hips (bone 0) on two legs, each a thigh, a shin and a foot.
    pub fn figure() -> Vec<Point> {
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
    pub fn pose(feet: [(f32, f32); 2]) -> Vec<f32> {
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
    pub fn walk() -> Vec<Vec<f32>> {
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
            // Half as far again as the animation steps, once the body has gathered speed and the
            // stride has blended in, over 6 ticks (walk_ease.rs).
            let share = (frame as f32 / 6.0).min(1.0);
            x += 1.5 * share;
            let mut now: Vec<f32> = standing.iter().zip(&poses[frame % FRAMES]).map(|(a, b)| a + (b - a) * share).collect();
            let before = feet.clone();
            let moment = Moment { drawn: stand(x), game: stand(x), frame: frame as f32, step: 1.5, ended: None, time: 0.0, standing: &standing, arrival: None, left: 0.0, corner: false };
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
            let moment = Moment { drawn: stand(x), game: stand(x), frame: 60.0, step: 1.5, ended: Some(ended as f32), time: 0.0, standing: &standing, arrival: None, left: 0.0, corner: false };
            feet.pose(&gait, &mut now, &moment);
        }
        assert!(feet.at.iter().all(|at| (at[0] - x).abs() < 1e-3), "{:?} at {x}", feet.at);
    }

    #[test]
    fn the_body_comes_down_for_the_legs() {
        let (gait, poses) = (Gait::new(&figure(), &walk(), &mut String::new()).unwrap(), walk());
        let dips = gait.dips(1.5);
        let stand = |i: usize| Stand { at: [1.5 * i as f32, 0.0], angle: 0.0, scale: 1.0, offset: [0.0; 2] };
        let mut feet = Feet::new(&gait, &poses[0], stand(0));
        let mut sank = 0.0f32;
        for i in 0..4 * FRAMES {
            let mut now = poses[i % FRAMES].clone();
            let bones = gait.bones(&now);
            feet.pose(&gait, &mut now, &Moment { drawn: stand(i), game: stand(i), frame: i as f32, step: 1.5, ended: None, time: 0.0, standing: &poses[0], arrival: None, left: 0.0, corner: false });
            if i < 2 * FRAMES {
                continue;
            }
            let dip = dips[i % FRAMES];
            assert!(dip >= feet.sinks - 1e-3, "{dip} of {} at {i}", feet.sinks);
            sank = sank.max(feet.sinks);
            let (hips, before) = (gait.legs.each_ref().map(|l| l.hip.at(&now)), gait.legs.each_ref().map(|l| l.ankle.at(&now)));
            lower(&mut now, &gait, dip, bones);
            for (k, leg) in gait.legs.iter().enumerate() {
                assert!(distance(leg.ankle.at(&now), before[k]) < 1e-3, "the foot stays");
                assert!((hips[k][1] - leg.hip.at(&now)[1] - dip).abs() < 1e-3, "the hip comes down");
                for (drawn, own) in leg.bones(&now).unwrap().into_iter().zip(bones[k].unwrap()) {
                    assert!((0.99..GIVES + 0.01).contains(&(drawn / own)), "a bone of {own} is {drawn} at {i}");
                }
            }
        }
        assert!(sank > 0.1, "the legs need it: {sank}");
        // Where the animation steps as far as the body moves, nothing changes.
        assert!(gait.dips(1.0).iter().all(|&dip| dip < 1e-3));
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
                    feet.pose(&gait, &mut now, &Moment { drawn: stand, game: stand, frame: (start + i) as f32, step: 1.0, ended, time: 0.0, standing: &standing, arrival: None, left: 0.0, corner: false });
                    let apart = (stand.side(feet.at[1]) - stand.side(feet.at[0])) / (gait.legs[1].side - gait.legs[0].side);
                    assert!(apart > 0.1, "from frame {start}, turning {turn}: {apart} apart at {i}");
                }
            }
        }
    }

    #[test]
    fn the_body_doesnt_leave_its_feet_behind_as_it_stops() {
        let (gait, poses) = (Gait::new(&figure(), &walk(), &mut String::new()).unwrap(), walk());
        // One foot ahead, as most stand.
        let standing = pose([(0.0, -2.0), (0.0, 2.0)]);
        for start in 0..FRAMES {
            // The game stops at 40, the body as drawn 6 ticks later, 2.5 steps on.
            let game = 42.5;
            let stand = |x: f32| Stand { at: [x, 0.0], angle: 0.0, scale: 1.0, offset: [0.0; 2] };
            let mut feet = Feet::new(&gait, &standing, stand(0.0));
            let mut x = 0.0;
            let mut behind = 0.0f32;
            for i in 1..=52 {
                x += if i <= 40 { 1.0 } else { (1.0 - (i - 40) as f32 / 6.0).max(0.0) };
                let ended = (i > 40).then(|| (i - 40) as f32);
                let mut now = if i <= 46 { poses[(start + i) % FRAMES].clone() } else { standing.clone() };
                feet.pose(&gait, &mut now, &Moment { drawn: stand(x), game: stand(game), frame: (start + i) as f32, step: 1.0, ended, time: 0.0, standing: &standing, arrival: None, left: 0.0, corner: false });
                behind = behind.max(feet.at.iter().map(|at| x - at[0]).fold(f32::MAX, f32::min));
            }
            // The nearer foot: 2 when the second waits for a full step of the first.
            assert!(behind < 1.75, "from frame {start}: both {behind} behind");
            assert!(feet.at.iter().zip([-2.0, 2.0]).all(|(at, stands)| (at[0] - x - stands).abs() < 0.1), "{:?} at {x}", feet.at);
        }
    }

    #[test]
    fn feet_dont_jump_as_the_game_turns_at_once() {
        let (gait, poses) = (Gait::new(&figure(), &walk(), &mut String::new()).unwrap(), walk());
        let standing = pose([(0.0, 0.0); 2]);
        let stand = |x: f32, angle: f32| Stand { at: [x, 0.0], angle, scale: 1.0, offset: [0.0; 2] };
        let mut feet = Feet::new(&gait, &standing, stand(0.0, 0.0));
        for i in 0..40 {
            let ended = (i >= 28).then(|| i as f32 - 28.0);
            let x = i.min(28) as f32;
            // The game has turned at 32, the body does so over 8 ticks.
            let game = stand(x, if i >= 32 { 1.6 } else { 0.0 });
            let drawn = stand(x, 0.2 * (i as f32 - 32.0).clamp(0.0, 8.0));
            let mut now = if i < 28 { poses[i % FRAMES].clone() } else { standing.clone() };
            let before = feet.clone();
            feet.pose(&gait, &mut now, &Moment { drawn, game, frame: i as f32, step: 1.0, ended, time: 0.0, standing: &standing, arrival: None, left: 0.0, corner: false });
            for (a, b) in before.at.iter().zip(&feet.at).filter(|_| i >= 32) {
                assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1.5, "{a:?} to {b:?} at {i}");
            }
        }
    }

    #[test]
    fn a_foot_in_the_air_goes_on_from_where_it_is_as_the_order_changes() {
        let (gait, poses) = (Gait::new(&figure(), &walk(), &mut String::new()).unwrap(), walk());
        let standing = pose([(0.0, 0.0); 2]);
        let stand = |x: f32| Stand { at: [x, 0.0], angle: 0.0, scale: 1.0, offset: [0.0; 2] };
        // A walk's end known, moved farther and unknown again, each at any moment of the step.
        for start in 41..41 + FRAMES {
            let mut feet = Feet::new(&gait, &standing, stand(0.0));
            for i in 1..80 {
                let x = 1.5 * i as f32;
                let ends = |more: f32| {
                    let landing = |k: usize| i as f32 + (gait.legs[k].lands - i as f32).rem_euclid(FRAMES as f32);
                    let first = usize::from(landing(1) < landing(0));
                    let lands = landing(first);
                    Arrival { first, lands, rest: 5.0, end: [1.5 * lands + 5.0 + more, 0.0], faces: 0.0, pace: 1.0 }
                };
                let arrival = match i - start.min(i) {
                    1..=3 => Some(ends(0.0)),
                    4..=6 => Some(ends(3.0)),
                    _ => None,
                };
                let before = feet.at;
                feet.pose(&gait, &mut poses[i % FRAMES].clone(), &Moment { drawn: stand(x), game: stand(x), frame: i as f32, step: 1.5, ended: None, time: i as f32, standing: &standing, arrival, left: 20.0, corner: false });
                // A step is 3 a frame on average.
                for (a, b) in before.iter().zip(&feet.at).filter(|_| i > start) {
                    assert!((b[0] - a[0]).abs() < 3.0 * FASTEST + 0.01, "{} to {} at {i}, the order changed from {start}", a[0], b[0]);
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
