//! embers.rs: specks of fire that an explosion throws about, and that burn on where they land until the last has
//! gone out (Direct3D on Metal only, in battles only). The original's explosions leave nothing.
//!
//! **How** (`Runtime/Fire.md`, "Embers"): where a sprite with the explosion's pictures is first drawn, embers fly out
//! of it. Each one's whole way is worked out then (`Hop`: a throw slowed by the air, then a bounce or two), so where it
//! is depends on its age alone, not on the frames. Each is drawn as a small teardrop of fire that
//! trails behind it in flight and stands up as a little flame where it lies, over a faint glow on the ground.
//! They burn for different times, none longer than `LASTS`, so they go out one by one.
//!
//! They do not need the volumetric fire (fire_burst.rs): the game's own explosion leaves them too.

use std::cell::RefCell;

use bridge::GameStr;
use bridge::battle::GRID_ORIGIN;
use bridge::effects::SpriteEffect;
use bridge::models::PERSPECTIVE;

use crate::render::fire::{METRES_TALL, Vector, Ways};
use crate::render::fire_burst::{Dice, FALLS, tall, world};

/// How long the last ember burns, in seconds, and the first that goes out.
const LASTS: f32 = 10.0;
const SHORTEST: f32 = 1.5;
/// How many an explosion throws, and the most explosions whose embers are followed: the oldest make room.
const EMBERS: usize = 70;
const MOST: usize = 12;
/// How much the air slows an ember (1 / s), and what a bounce leaves of its speed along the ground and upward.
const SLOWS: f32 = 1.1;
const BOUNCES: [f32; 2] = [0.4, 0.28];
/// An ember that comes up from the ground slower than this stays there (metres / s).
const LIES: f32 = 0.5;
/// An ember's radius, in metres.
const WIDE: [f32; 2] = [0.014, 0.034];
/// No ember is drawn with a smaller radius, in game pixels: it would flicker as the camera moves. It is fainter instead.
const LEAST: f32 = 0.55;
/// The glow on the ground: how wide in metres, and how bright.
const GLOW: f32 = 0.24;
const GLOWS: f32 = 0.13;
/// How much nearer to the camera they are taken to be, in metres: the ground's painted depths come in steps.
const NEARER: f32 = 0.12;
/// How far out a teardrop and a glow are drawn, in radii (embers.metal fades them to nothing there).
const OUT: f32 = 2.0;

/// A corner of an ember's or a glow's square for the shader (embers.metal, `Ember`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Corner {
    /// Game pixels, and the depth there.
    pub at: [f32; 2],
    pub depth: f32,
    /// How many radii long the teardrop is toward its tip; 1 for a round one.
    pub long: f32,
    /// From the middle, in radii: across, and toward the tip.
    pub off: [f32; 2],
    /// How white the middle is.
    pub hot: f32,
    pub colour: [f32; 3],
}

/// A flight from the ground or the blast to the ground, in metres and seconds.
#[derive(Clone, Copy, Debug)]
struct Hop {
    start: f32,
    from: Vector,
    way: Vector,
}

impl Hop {
    /// Where it is and how it flies `gone` seconds after the start.
    fn at(&self, gone: f32) -> (Vector, Vector) {
        let slower = (-SLOWS * gone).exp();
        let mut at: Vector = std::array::from_fn(|k| self.from[k] + self.way[k] * (1.0 - slower) / SLOWS);
        let mut way = self.way.map(|v| v * slower);
        at[1] -= FALLS / SLOWS * (gone - (1.0 - slower) / SLOWS);
        way[1] -= FALLS / SLOWS * (1.0 - slower);
        (at, way)
    }
    /// How long it takes to the ground.
    fn lands(&self) -> f32 {
        let (mut up, mut down) = (0.0, 0.01);
        while self.at(down).0[1] > 0.0 {
            (up, down) = (down, down * 2.0);
        }
        for _ in 0..24 {
            let middle = 0.5 * (up + down);
            if self.at(middle).0[1] > 0.0 { up = middle } else { down = middle }
        }
        down
    }
}

#[derive(Clone, Debug)]
struct Ember {
    hops: Vec<Hop>,
    /// When and where it comes to lie.
    lies: (f32, Vector),
    wide: f32,
    burns: f32,
    /// Its own place in the flicker.
    seed: f32,
}

impl Ember {
    fn new(from: Vector, way: Vector, wide: f32, burns: f32, seed: f32) -> Ember {
        let mut hops = vec![Hop { start: 0.0, from, way }];
        loop {
            let hop = hops[hops.len() - 1];
            let gone = hop.lands();
            let (at, way) = hop.at(gone);
            let (start, from) = (hop.start + gone, [at[0], 0.0, at[2]]);
            let up = -way[1] * BOUNCES[1];
            if up < LIES {
                return Ember { hops, lies: (start, from), wide, burns, seed };
            }
            hops.push(Hop { start, from, way: [way[0] * BOUNCES[0], up, way[2] * BOUNCES[0]] });
        }
    }
    /// Where it is and how it flies, `age` seconds after the blast.
    fn at(&self, age: f32) -> (Vector, Vector) {
        if age >= self.lies.0 {
            return (self.lies.1, [0.0; 3]);
        }
        let hop = self.hops.iter().rev().find(|h| age >= h.start).unwrap_or(&self.hops[0]);
        hop.at(age - hop.start)
    }
    /// How strongly it burns, 1 at first and 0 from its end on.
    fn heat(&self, age: f32) -> f32 {
        let left = (1.0 - age / self.burns).clamp(0.0, 1.0);
        // It dies down all along, and glows out softly.
        left.powf(0.8) * (left / 0.12).min(1.0)
    }
}

/// The embers of an explosion `high` metres over the ground.
fn thrown(seed: u32, high: f32) -> Vec<Ember> {
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b1) ^ 0x2f6b_8d17);
    (0..EMBERS).map(|i| {
        let around = (i as f32 + dice.roll()) / EMBERS as f32 * std::f32::consts::TAU;
        let (up, speed) = (dice.between(0.15, 1.35), dice.between(1.8, 7.5));
        let way = [speed * up.cos() * around.cos(), speed * up.sin(), speed * up.cos() * around.sin()];
        // (Evenly spread over the time, in no order around.)
        let share = ((i * 29 % EMBERS) as f32 + dice.roll()) / EMBERS as f32;
        let wide = dice.between(WIDE[0], WIDE[1]);
        Ember::new([0.1 * around.cos(), high, 0.1 * around.sin()], way, wide, SHORTEST + (LASTS - SHORTEST) * share, 40.0 * dice.roll())
    }).collect()
}

/// What an explosion left.
struct Left {
    age: f32,
    /// Where on the ground, in the world.
    at: Vector,
    embers: Vec<Ember>,
}

#[derive(Default)]
struct State {
    /// The explosions' sprites that were made but not drawn yet.
    made: Vec<SpriteEffect>,
    left: Vec<Left>,
    numbers: u32,
    /// The last frame's time.
    last: Option<f64>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn wanted() -> bool {
    let s = crate::state();
    s.explosion_embers && s.direct3d && !crate::render::original_look::drawing() && PERSPECTIVE.get()
}

/// A location was loaded (depth_calibration.rs).
pub fn new_location() {
    STATE.with_borrow_mut(|s| {
        s.made.clear();
        s.left.clear();
    });
}

/// Hook on `sprite_effect_init`, after it: a sprite with the explosion's pictures will leave embers.
pub fn made(sprite: SpriteEffect, name: GameStr) {
    STATE.with_borrow_mut(|s| {
        s.made.retain(|m| *m != sprite);
        if crate::state().explosion_embers && name.eq_ignore_ascii_case(b"explosion1") {
            s.made.push(sprite);
        }
    });
}

/// Hook on `sprite_particle_draw`, before it: an explosion drawn for the first time throws its embers.
pub fn drawn(sprite: SpriteEffect) {
    if !wanted() {
        return;
    }
    STATE.with_borrow_mut(|s| {
        let Some(i) = s.made.iter().position(|m| *m == sprite) else { return };
        s.made.swap_remove(i);
        let (at, ground, metre) = (world(sprite.position()), world(GRID_ORIGIN)[1], tall() / METRES_TALL);
        if !(metre > 1e-9) || at.iter().any(|v| !v.is_finite()) {
            return;
        }
        if s.left.len() >= MOST {
            s.left.remove(0);
        }
        s.numbers += 1;
        let embers = thrown(s.numbers, ((at[1] - ground) / metre).clamp(0.2, 1.2));
        s.left.push(Left { age: 0.0, at: [at[0], ground, at[2]], embers });
    });
}

/// The colour of what burns as strongly as `heat` tells: orange, then a deep red.
fn colour(heat: f32) -> [f32; 3] {
    [1.0, 0.16 + 0.38 * heat, 0.03 + 0.09 * heat].map(|c| c * (0.3 + 0.7 * heat) * (heat / 0.15).min(1.0))
}

/// A square of two triangles from its corners (-1, -1), (1, -1), (-1, 1) and (1, 1).
fn square(corners: [Corner; 4], all: &mut Vec<Corner>) {
    all.extend([0, 1, 2, 1, 3, 2].map(|i| corners[i]));
}

/// The squares of an explosion's embers and their glows, as the camera sees them.
fn squares(left: &Left, metre: f32, ways: &Ways, all: &mut Vec<Corner>) {
    let place = |p: Vector| -> Vector { std::array::from_fn(|k| left.at[k] + p[k] * metre) };
    for e in &left.embers {
        let heat = e.heat(left.age);
        if heat <= 0.0 {
            continue;
        }
        let (at, way) = e.at(left.age);
        let Some([x, y, depth]) = ways.screen(place(at)) else { continue };
        let (pixels, deep) = ways.length(place(at), metre);
        let t = left.age + e.seed;
        let flicker = 0.8 + 0.2 * (t * 13.0).sin() * (t * 7.3 + 1.0).cos();
        let red = colour(heat);
        // The glow lies on the ground, so its corners have their own depths; high up there is none.
        let near = (1.0 - at[1] / 0.5).max(0.0) * heat * flicker * GLOWS;
        let ground = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]].map(|off: [f32; 2]| {
            let [x, y, depth] = ways.screen(place([at[0] + off[0] * OUT * GLOW, 0.0, at[2] + off[1] * OUT * GLOW]))?;
            Some(Corner { at: [x, y], depth: depth - NEARER * deep, long: 1.0, off: off.map(|v| v * OUT), hot: 0.0, colour: red.map(|c| c * near) })
        });
        if let (true, [Some(a), Some(b), Some(c), Some(d)]) = (near > 0.004, ground) {
            square([a, b, c, d], all);
        }
        // Its tip: up, swaying, as a flame that shrinks as it burns down; in flight behind it.
        let speed = way.iter().map(|v| v * v).sum::<f32>().sqrt();
        let still = 1.0 - (speed / 2.0).min(1.0);
        let flame = (2.0 + 3.0 * flicker) * e.wide * heat * still;
        let sway = 0.35 * (t * 5.1).sin() + 0.2 * (t * 11.7).sin();
        let tip = [at[0] - 0.03 * way[0] + sway * flame, at[1] - 0.03 * way[1] + flame, at[2] - 0.03 * way[2]];
        let Some([tx, ty, _]) = ways.screen(place(tip)) else { continue };
        let wide = e.wide * (0.6 + 0.4 * heat) * pixels;
        let radius = wide.max(LEAST);
        let faint = (wide / radius).powi(2);
        let (dx, dy) = (tx - x, ty - y);
        let far = dx.hypot(dy);
        let ahead = if far > 1e-3 { [dx / far, dy / far] } else { [0.0, -1.0] };
        let long = 1.0 + far / radius;
        let corner = |across: f32, along: f32| Corner {
            at: [x + radius * (ahead[0] * along - ahead[1] * across), y + radius * (ahead[1] * along + ahead[0] * across)],
            depth: depth - NEARER * deep,
            long,
            off: [across, along],
            hot: heat * flicker,
            colour: red.map(|c| c * faint * (0.7 + 0.3 * flicker)),
        };
        square([corner(-OUT, -OUT), corner(OUT, -OUT), corner(-OUT, OUT * long), corner(OUT, OUT * long)], all);
    }
}

/// The frame's embers, after the 3D scene's bodies (render/shadows/penumbra.rs, `upload`), under the fires' smoke.
pub fn pass() {
    let state = crate::state();
    let now = state.clock.now().as_secs_f64();
    let corners = STATE.with_borrow_mut(|s| {
        // After a pause of the picture they burn on from where they were.
        let gone = s.last.map_or(0.0, |last| (now - last).clamp(0.0, 0.25) as f32);
        s.last = Some(now);
        s.left.iter_mut().for_each(|l| l.age += gone);
        s.left.retain(|l| l.age < LASTS);
        let mut all = Vec::new();
        if s.left.is_empty() || !wanted() {
            return all;
        }
        let Some(ways) = Ways::now() else { return all };
        let metre = tall() / METRES_TALL;
        s.left.iter().for_each(|l| squares(l, metre, &ways, &mut all));
        all
    });
    if corners.is_empty() {
        return;
    }
    let Some((target, depth)) = state.ddraw.target_and_depth() else { return };
    if let Some(m) = state.ddraw.metal.as_mut() {
        m.embers_pass(target, depth, &corners);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embers_land_and_lie_still() {
        for seed in 0..30 {
            for e in thrown(seed, 0.6) {
                assert!(e.lies.0 < 3.0, "lands after {} s", e.lies.0);
                let far = e.lies.1[0].hypot(e.lies.1[2]);
                assert!(far < 6.0, "{far} m");
                assert_eq!(e.at(e.lies.0 + 1.0).0, e.lies.1);
                // No jump where a flight ends, and never under the ground.
                let mut last = e.at(0.0).0;
                for i in 1..1200 {
                    let at = e.at(i as f32 / 400.0).0;
                    assert!(at[1] > -1e-3 && (0..3).all(|k| (at[k] - last[k]).abs() < 0.04), "{last:?} {at:?}");
                    last = at;
                }
            }
        }
    }

    #[test]
    fn they_go_out_one_by_one() {
        let all = thrown(3, 0.6);
        let burning = |age: f32| all.iter().filter(|e| e.heat(age) > 0.0).count();
        let counts: Vec<usize> = (0..=10).map(|age| burning(age as f32)).collect();
        assert_eq!((counts[0], counts[1], counts[10]), (EMBERS, EMBERS, 0));
        assert!(counts[2..].windows(2).all(|c| c[1] < c[0] && c[0] - c[1] < EMBERS / 5), "{counts:?}");
        assert!(all.iter().all(|e| (0..100).all(|i| e.heat(0.1 * i as f32) >= e.heat(0.1 * (i + 1) as f32))));
    }
}
