//! models/skin.rs: a model's points and the bones that move them, on our side (`Runtime/Models.md`,
//! "The game's skeleton"). The animations stay the game's: a pose is its bones' places at the moment.
//!
//! The seam for models of our own: a `Skin` says nothing of where its points come from. Those the
//! game loaded are read with `Skin::read`; another mesh hung on the same skeleton is another `Skin`,
//! posed by the same bones (`posed`).

use crate::render::shadows::map::point_values;
use bridge::models::{ModelPart, Pose};

/// A part's points as modelled, and their bones.
pub struct Skin {
    points: Vec<[f32; 3]>,
    /// Per point the share of its place that no bone moves.
    own: Vec<f32>,
    /// Point i's shares are `shares[start[i]..start[i + 1]]`: which of `bones`, and how far it
    /// moves the point.
    start: Vec<u32>,
    shares: Vec<(u32, f32)>,
    /// The numbers in the pose of the bones that move the points.
    bones: Vec<u32>,
}

/// A bone's place: p' = turn · p + shift.
#[derive(Clone, Copy)]
pub struct Bone {
    pub turn: [f32; 9],
    pub shift: [f32; 3],
}

impl Bone {
    /// Bone `number` of the game's pose.
    pub fn of(pose: Pose, number: u32) -> Bone {
        let bone = pose.bone(number);
        let m = bone.matrix().values();
        Bone { turn: std::array::from_fn(|i| m[3 * (i % 3) + i / 3]), shift: point_values(bone.shift()) }
    }

    fn apply(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|r| self.turn[3 * r] * x + self.turn[3 * r + 1] * y + self.turn[3 * r + 2] * z + self.shift[r])
    }
}

impl Skin {
    /// The points of a part the game loaded.
    pub fn read(part: ModelPart) -> Option<Skin> {
        let (rest, count) = (part.rest().get_checked()?, part.point_count().get());
        if count > 1 << 16 {
            return None;
        }
        let mut skin = Skin { points: (0..count).map(|i| point_values(rest.point(i))).collect(), own: Vec::new(), start: vec![0], shares: Vec::new(), bones: Vec::new() };
        // A part without bones is drawn as modelled.
        let (Some(ranges), Some(weights)) = (part.ranges().get_checked(), part.weights().get_checked()) else {
            skin.own = vec![1.0; count as usize];
            skin.start.resize(count as usize + 1, 0);
            return Some(skin);
        };
        for i in 0..count {
            let range = ranges.range(i);
            skin.own.push(range.own_share().get());
            for w in range.first().get()..range.end().get() {
                let weight = weights.weight(w as u32);
                let number = weight.bone().get();
                let at = skin.bones.iter().position(|&b| b == number).unwrap_or_else(|| {
                    skin.bones.push(number);
                    skin.bones.len() - 1
                });
                skin.shares.push((at as u32, weight.share().get()));
            }
            skin.start.push(skin.shares.len() as u32);
        }
        Some(skin)
    }

    /// Its points in `pose` (none: as modelled), into `out`.
    pub fn posed(&self, pose: Option<Pose>, out: &mut Vec<[f32; 3]>) {
        out.clear();
        let Some(pose) = pose else {
            out.extend_from_slice(&self.points);
            return;
        };
        let bones: Vec<Bone> = self.bones.iter().map(|&b| Bone::of(pose, b)).collect();
        self.moved(&bones, out);
    }

    /// Its points moved by `bones` (as `self.bones` lists them), added to `out`.
    fn moved(&self, bones: &[Bone], out: &mut Vec<[f32; 3]>) {
        out.extend(self.points.iter().zip(&self.own).zip(self.start.array_windows()).map(|((&p, &own), &[start, end])| {
            self.shares[start as usize..end as usize].iter().fold(p.map(|v| v * own), |sum, &(bone, share)| {
                let q = bones[bone as usize].apply(p);
                std::array::from_fn(|c| sum[c] + q[c] * share)
            })
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_lies_between_its_bones_places_by_their_shares() {
        let still = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let quarter = [0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let skin = Skin { points: vec![[2.0, 0.0, 0.0], [2.0, 0.0, 0.0]], own: vec![0.5, 0.0], start: vec![0, 1, 3], shares: vec![(0, 0.5), (0, 0.25), (1, 0.75)], bones: vec![3, 7] };
        let mut out = Vec::new();
        skin.moved(&[Bone { turn: still, shift: [0.0, 4.0, 0.0] }, Bone { turn: quarter, shift: [0.0; 3] }], &mut out);
        assert_eq!(out, [[2.0, 2.0, 0.0], [0.5, 2.5, 0.0]]);
    }
}
