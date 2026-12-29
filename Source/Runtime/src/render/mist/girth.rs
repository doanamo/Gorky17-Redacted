//! girth.rs: how wide a path each enemy treads in the ground mist, by the size of its own body.
//!
//! The squares a unit stands on don't tell: of those on 3 x 3 the Stinger is no wider than a Garcia
//! on 2 x 2, the Cripple twice as wide, and a Hound fills its one square far less than a man. So the
//! triangles gathered for the shadow map are measured (`lower_half`): of the lower half of the body,
//! which is what goes through the mist, how far it spreads around the upright and how large its
//! surface is.

use std::collections::HashMap;

use bridge::models::{VIEW_TRANSFORM, WORLD_TRANSFORM};
use bridge::world::WorldObject;

use crate::render::shadows::map;

/// A man's spread (metres) and the surface of his lower half (square metres).
const MAN: f32 = 0.225;
const MAN_SURFACE: f32 = 1.1;
/// How much wider a path a body treads for each man's spread more. Most of a man's path is room
/// around him, which is no larger around a larger body: only what the body has more is added, and
/// not all of it, as the mist lies about its legs.
const WIDER: f32 = 0.2;
/// A body is measured this many times, this long apart (seconds), and the mean kept: a step or a
/// swung arm makes it wider or thinner for a moment.
const TIMES: u32 = 16;
const APART: f64 = 0.25;

/// What was measured of each body so far.
#[derive(Default)]
pub struct Girths(HashMap<WorldObject, Measured>);

/// The sums of what was measured, how many times, and when last.
#[derive(Default)]
struct Measured {
    spread: f32,
    surface: f32,
    times: u32,
    last: f64,
}

impl Girths {
    /// Measures the bodies of `units` drawn this frame that are due.
    pub fn measure(&mut self, units: &[WorldObject], seconds: f64) {
        let due = |known: &Measured| known.times < TIMES && seconds - known.last >= APART;
        if units.iter().all(|who| self.0.get(who).is_some_and(|known| !due(known))) {
            return;
        }
        let Some(to_ground) = to_ground() else { return };
        for &who in units {
            if !self.0.get(&who).is_none_or(due) {
                continue;
            }
            let corners: Vec<[f32; 3]> = map::corners_of(who).into_iter().map(&to_ground).collect();
            let Some((spread, surface)) = lower_half(&corners) else { continue };
            let known = self.0.entry(who).or_default();
            *known = Measured { spread: known.spread + spread, surface: known.surface + surface, times: known.times + 1, last: seconds };
            if known.times == TIMES && crate::state().ground_mist_debug == 9 {
                let (spread, surface) = known.mean();
                eprintln!("gorky17: mist: {} spreads {spread:.2} m, has {surface:.2} square metres below and treads a path {:.2} times a man's", who.name_text(), self.path(who));
            }
        }
    }

    /// How many times as wide as a man's its path is (a man's until it is measured). A unit on one
    /// square has no wider one than a man, however long it is: a Hound spreads along its way.
    pub fn path(&self, who: WorldObject) -> f32 {
        self.0.get(&who).map_or(1.0, |known| if super::side(who) > 1.0 { wider(known.mean().0) } else { 1.0 }) * self.smaller(who)
    }

    /// How large its body is against a man's, when it is smaller (1 when not, or not measured): a
    /// length, so the root of its surface against his.
    pub fn smaller(&self, who: WorldObject) -> f32 {
        self.0.get(&who).map_or(1.0, |known| smaller(known.mean().1))
    }
}

impl Measured {
    fn mean(&self) -> (f32, f32) {
        (self.spread / self.times as f32, self.surface / self.times as f32)
    }
}

fn wider(spread: f32) -> f32 {
    1.0 + WIDER * (spread / MAN - 1.0).max(0.0)
}

fn smaller(surface: f32) -> f32 {
    (surface / MAN_SURFACE).sqrt().min(1.0)
}

/// Lengths in camera space as they are over the ground: across it and up (metres). Camera space has none
/// of its own, as its depths are squashed: a body measured there grew and shrank as it turned. None on
/// a battle's first frame, whose grid has no size yet.
fn to_ground() -> Option<impl Fn([f32; 3]) -> [f32; 3]> {
    let turned = |m: [f32; 9]| move |p: [f32; 3]| [0, 3, 6].map(|r| m[r] * p[0] + m[r + 1] * p[1] + m[r + 2] * p[2]);
    let back = |t| Some(turned(map::inverse3(&map::transform_values(t).0)?.0));
    let (view, world, metre) = (back(VIEW_TRANSFORM)?, back(WORLD_TRANSFORM)?, crate::render::blood::metre());
    (metre > 0.0).then_some(move |p| world(view(p)).map(|v| v / metre))
}

/// How far the surface of a body's lower half lies from the upright through its middle (the root of the
/// mean square, metres) and how large it is (square metres), from its triangles' `corners` over the
/// ground; None when nothing of it is drawn.
/// Wings and raised arms are over the mist and don't count. The half is of what is drawn, not of the
/// height over the ground: some hover.
fn lower_half(corners: &[[f32; 3]]) -> Option<(f32, f32)> {
    let (lowest, highest) = corners.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[2]), h.max(p[2])));
    let half = 0.5 * (lowest + highest);
    let first = corners.first()?;
    let (mut whole, mut sum, mut squares) = (0.0f32, [0.0f32; 2], 0.0f32);
    for &[a, b, c] in corners.as_chunks::<3>().0 {
        let middle: [f32; 3] = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0);
        if middle[2] > half {
            continue;
        }
        let (e, f): ([f32; 3], [f32; 3]) = (std::array::from_fn(|i| b[i] - a[i]), std::array::from_fn(|i| c[i] - a[i]));
        let area = 0.5 * (e[1] * f[2] - e[2] * f[1]).hypot(e[2] * f[0] - e[0] * f[2]).hypot(e[0] * f[1] - e[1] * f[0]);
        let aside = [middle[0] - first[0], middle[1] - first[1]];
        whole += area;
        sum = [0, 1].map(|i| sum[i] + area * aside[i]);
        squares += area * (aside[0] * aside[0] + aside[1] * aside[1]);
    }
    let middle = sum.map(|v| v / whole);
    let spread = squares / whole - middle[0] * middle[0] - middle[1] * middle[1];
    (spread.is_finite() && whole.is_finite()).then(|| (spread.max(0.0).sqrt(), whole))
}
