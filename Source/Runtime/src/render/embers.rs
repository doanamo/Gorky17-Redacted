//! embers.rs: specks of fire that an explosion throws about, that a flame thrower's flame sheds and napalm splashes as
//! it hits, and that burn on where they land until the last has gone out (Direct3D on Metal only, in battles only).
//! The original has none.
//!
//! **How** (`Runtime/Fire.md`, "Embers"): where a sprite with the explosion's pictures is first drawn, embers fly out
//! of it. Each one's whole way is worked out then (`Hop`: a throw slowed by the air, then a bounce or two), so where it
//! is depends on its age alone, not on the frames. Each is drawn as a small teardrop of fire that
//! trails behind it in flight and stands up as a little flame where it lies, over a faint glow on the ground.
//! They burn for different times, none longer than `LASTS`, so they go out one by one.
//!
//! A flame sheds them bit by bit (`shed`) from the particles of the game's stream (flame_jet.rs), each on along
//! the flame's way; napalm throws its own as its hit lands (`napalm`).
//!
//! They do not need the volumetric fire (fire_burst.rs): the game's own explosion leaves them too.
//! `--no-explosion-embers` turns off the explosions', `--no-fire-embers` the flames' and napalm's.

use std::cell::RefCell;

use bridge::{GameStr, Place};
use bridge::battle::GRID_ORIGIN;
use bridge::effects::SpriteEffect;
use bridge::models::PERSPECTIVE;

use crate::render::blast_fire::{Square, squares_in_world};
use crate::render::fire::{METRES_TALL, Vector, Ways};
use crate::render::flame_jet::Flying;
use crate::render::fire_burst::{Dice, FALLS, tall, world};

/// How long the last ember burns, in seconds, and the first that goes out.
const LASTS: f32 = 10.0;
const SHORTEST: f32 = 0.7;
/// What is thrown: chunks, which break where they land, and small embers. Most of these fly in a few
/// sprays, each its own way.
#[derive(Clone, Copy)]
struct Throw {
    chunks: usize,
    small: usize,
    /// How fast they fly and how long they burn, next to an explosion's.
    speed: f32,
    lasts: f32,
}
const BLAST: Throw = Throw { chunks: 7, small: 95, speed: 1.0, lasts: 1.0 };
const NAPALM: Throw = Throw { chunks: 6, small: 80, speed: 0.85, lasts: 0.7 };
const SPRAYS: usize = 7;
/// How high over the ground napalm splashes, in metres.
const NAPALM_HIGH: f32 = 0.25;
/// The most embers that are followed: the oldest make room.
const MOST: usize = 1200;
/// How many embers a whole flame sheds in a second, and how long the longest of them burns.
const SHEDS: f32 = 75.0;
const SHED_LASTS: f32 = 5.0;
/// No ember of a flame starts lower than this, in metres.
const SHED_LOWEST: f32 = 0.05;
/// How much the air slows an ember (1 / s), and what a bounce leaves of its speed along the ground and upward.
const SLOWS: f32 = 1.1;
const BOUNCES: [f32; 2] = [0.4, 0.28];
/// An ember that comes up from the ground slower than this stays there (metres / s).
const LIES: f32 = 0.5;
/// An ember's radius in metres, from the many smallest to the few largest, and a chunk's.
const WIDE: [f32; 2] = [0.009, 0.036];
const CHUNK: [f32; 2] = [0.04, 0.062];
/// No ember is drawn with a smaller radius, in game pixels: it would flicker as the camera moves. It is fainter instead.
const LEAST: f32 = 0.55;
/// The glow on the ground of an ember of 3 cm: how wide in metres, and how bright.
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
    /// One that flies off `start` seconds after the blast.
    fn new(start: f32, from: Vector, way: Vector, wide: f32, burns: f32, seed: f32) -> Ember {
        let mut hops = vec![Hop { start, from, way }];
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
    /// How strongly it burns, 1 at first and 0 from its end on, and before it flies off.
    fn heat(&self, age: f32) -> f32 {
        if age < self.hops[0].start {
            return 0.0;
        }
        let left = (1.0 - age / self.burns).clamp(0.0, 1.0);
        // It dies down all along, and glows out softly.
        left.powf(0.8) * (left / 0.12).min(1.0)
    }
}

/// The embers `throw` sends off `high` metres over the ground.
fn thrown(throw: Throw, seed: u32, high: f32) -> Vec<Ember> {
    let lasts = LASTS * throw.lasts;
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b1) ^ 0x2f6b_8d17);
    let way = |around: f32, up: f32, speed: f32| [speed * up.cos() * around.cos(), speed * up.sin(), speed * up.cos() * around.sin()];
    let start = |around: f32| [0.1 * around.cos(), high, 0.1 * around.sin()];
    // A larger one burns longer; the smallest are out soon.
    let burns = |dice: &mut Dice, size: f32| SHORTEST + (lasts - SHORTEST) * (dice.between(0.0, 0.55).powf(1.3) + 0.55 * size).min(1.0);
    let mut all = Vec::new();
    let turn = std::f32::consts::TAU;
    for i in 0..throw.chunks {
        let around = (i as f32 + dice.between(-0.4, 0.4)) / throw.chunks as f32 * turn;
        let sent = way(around, dice.between(0.5, 1.2), throw.speed * dice.between(2.2, 5.2));
        let (wide, seed) = (dice.between(CHUNK[0], CHUNK[1]), 40.0 * dice.roll());
        let chunk = Ember::new(0.0, start(around), sent, wide, lasts * dice.between(0.6, 1.0), seed);
        // Where it first meets the ground, pieces break off, most of them on along its way.
        let hop = chunk.hops[0];
        let gone = hop.lands();
        let (at, on) = hop.at(gone);
        for _ in 0..(3.0 + 6.0 * dice.roll()) as usize {
            let (off, speed, size) = (dice.between(0.0, turn), dice.between(0.2, 1.3), dice.roll().powi(3));
            let mut sent = way(off, dice.between(0.3, 1.2), speed);
            (sent[0], sent[2]) = (sent[0] + 0.3 * on[0], sent[2] + 0.3 * on[2]);
            let wide = WIDE[0] + (WIDE[1] - WIDE[0]) * size;
            let burns = gone + 0.9 * (burns(&mut dice, size) - gone).max(0.5);
            all.push(Ember::new(gone, [at[0], 0.0, at[2]], sent, wide, burns, 40.0 * dice.roll()));
        }
        all.push(chunk);
    }
    // Each spray's way around and up, its speed, and how many of ten fall to it.
    let sprays: [[f32; 3]; SPRAYS] = std::array::from_fn(|_| [dice.between(0.0, turn), dice.between(0.35, 1.1), dice.between(3.0, 7.5)]);
    for _ in 0..throw.small {
        let size = dice.roll().powi(4);
        let (around, up, speed) = if dice.roll() < 0.68 {
            // (The first sprays are the thickest. Two rolls together: close to its middle.)
            let [around, up, speed] = sprays[((dice.roll().powf(1.5)) * SPRAYS as f32) as usize % SPRAYS];
            (around + 0.16 * (dice.roll() - dice.roll()), up + 0.18 * (dice.roll() - dice.roll()), speed * dice.between(0.45, 1.1))
        } else {
            (dice.between(0.0, turn), dice.between(0.15, 1.4), 1.2 + 5.5 * dice.roll().powi(2))
        };
        let wide = WIDE[0] + (WIDE[1] - WIDE[0]) * size;
        let burns = burns(&mut dice, size);
        all.push(Ember::new(0.0, start(around), way(around, up, throw.speed * speed), wide, burns, 40.0 * dice.roll()));
    }
    all
}

/// An ember that a flame sheds from its particle at `from` (metres), which flies `way` (metres / s): on along with it,
/// a little aside and up.
fn shed_from(dice: &mut Dice, from: Vector, way: Vector, start: f32) -> Ember {
    let (along, around, aside) = (dice.between(0.35, 1.05), dice.between(0.0, std::f32::consts::TAU), 1.3 * dice.roll().powf(1.5));
    let sent = [along * way[0] + aside * around.cos(), along * way[1] + dice.between(-0.2, 2.4), along * way[2] + aside * around.sin()];
    let size = dice.roll().powi(4);
    let burns = start + 0.35 + (SHED_LASTS - 0.35) * (0.55 * dice.roll().powi(3) + 0.45 * size);
    Ember::new(start, [from[0], from[1].max(SHED_LOWEST), from[2]], sent, WIDE[0] + (WIDE[1] - WIDE[0]) * size, burns, 40.0 * dice.roll())
}

/// What an explosion, a splash of napalm or a moment of a flame left.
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
    /// The squares napalm has hit since the last frame.
    napalm: Vec<Square>,
    /// The flame's stream that sheds embers: which, when it last did, and the part of an ember still due.
    flames: Vec<(Place, f64, f32)>,
    numbers: u32,
    /// The last frame's time.
    last: Option<f64>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

impl State {
    /// Embers thrown at `at` in the world, from now on.
    fn leave(&mut self, at: Vector, embers: Vec<Ember>) {
        self.left.push(Left { age: 0.0, at, embers });
        while self.left.len() > 1 && self.left.iter().map(|l| l.embers.len()).sum::<usize>() > MOST {
            self.left.remove(0);
        }
    }
    fn seed(&mut self) -> u32 {
        self.numbers += 1;
        self.numbers
    }
}

/// Whether embers are thrown: where they are drawn, and in the window's frames in the original's look, in which they
/// burn on unseen (`go_on`).
fn followed() -> bool {
    crate::render::original_look::followed() && PERSPECTIVE.get()
}

/// A location was loaded (depth_calibration.rs).
pub fn new_location() {
    STATE.with_borrow_mut(|s| {
        s.made.clear();
        s.left.clear();
        s.napalm.clear();
        s.flames.clear();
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
    if !followed() {
        return;
    }
    STATE.with_borrow_mut(|s| {
        let Some(i) = s.made.iter().position(|m| *m == sprite) else { return };
        s.made.swap_remove(i);
        let (at, ground, metre) = (world(sprite.position()), world(GRID_ORIGIN)[1], tall() / METRES_TALL);
        if !(metre > 1e-9) || at.iter().any(|v| !v.is_finite()) {
            return;
        }
        let embers = thrown(BLAST, s.seed(), ((at[1] - ground) / metre).clamp(0.2, 1.2));
        s.leave([at[0], ground, at[2]], embers);
    });
}

/// Napalm hit the square `to` (hook on `weapon_hit`): the next frame throws its embers, as the world's place is
/// known only while the game draws.
pub fn napalm(to: Square) {
    if crate::state().fire_embers && followed() {
        STATE.with_borrow_mut(|s| s.napalm.push(to));
    }
}

/// A flame thrower's flame is drawn (flame_jet.rs): its particles in the world, of the `whole` it has at most. It sheds
/// embers for the time since it was last drawn.
pub fn shed(stream: Place, flying: &[Flying], whole: f32) {
    if !crate::state().fire_embers || !followed() || flying.is_empty() {
        return;
    }
    let now = crate::state().frame_time().as_secs_f64();
    let (ground, metre) = (world(GRID_ORIGIN)[1], tall() / METRES_TALL);
    if !(metre > 1e-9) {
        return;
    }
    STATE.with_borrow_mut(|s| {
        s.flames.retain(|f| (0.0..1.0).contains(&(now - f.1)));
        let i = s.flames.iter().position(|f| f.0 == stream).unwrap_or_else(|| {
            s.flames.push((stream, now, 0.0));
            s.flames.len() - 1
        });
        let gone = (now - s.flames[i].1).min(0.1) as f32;
        let due = s.flames[i].2 + gone * SHEDS * (flying.len() as f32 / whole.max(1.0)).min(1.0);
        s.flames[i] = (stream, now, due.fract());
        if due < 1.0 {
            return;
        }
        let mut dice = Dice(s.seed().wrapping_mul(0x9e37_79b1) ^ 0x7c15_a3d9);
        let first = flying[0].at;
        let at = [first[0], ground, first[2]];
        let embers = (0..due as usize).map(|_| {
            let p = &flying[(dice.roll() * flying.len() as f32) as usize % flying.len()];
            let start = gone * dice.roll();
            shed_from(&mut dice, std::array::from_fn(|k| (p.at[k] - at[k]) / metre), p.way.map(|v| v / metre), start)
        }).collect();
        s.leave(at, embers);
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

/// The squares of the embers in `left` and their glows, as the camera sees them.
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
        // (As wide as the ember is large.)
        let glow = GLOW * (e.wide / 0.03).sqrt();
        // The glow lies on the ground, so its corners have their own depths; high up there is none.
        let near = (1.0 - at[1] / 0.5).max(0.0) * heat * flicker * GLOWS * (e.wide / 0.03).min(1.6);
        let ground = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]].map(|off: [f32; 2]| {
            let [x, y, depth] = ways.screen(place([at[0] + off[0] * OUT * glow, 0.0, at[2] + off[1] * OUT * glow]))?;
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
    if crate::render::original_look::drawing() {
        return;
    }
    go_on();
    let state = crate::state();
    if !state.direct3d || !PERSPECTIVE.get() {
        return;
    }
    let corners = STATE.with_borrow(|s| {
        let mut all = Vec::new();
        if let (false, Some(ways)) = (s.left.is_empty(), Ways::now()) {
            let metre = tall() / METRES_TALL;
            s.left.iter().for_each(|l| squares(l, metre, &ways, &mut all));
        }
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

/// The embers a frame on: those thrown since the last one start, and all burn down; also before each frame of the
/// window in the original's look (original_look.rs, `live_frame`), which does not show them.
pub fn go_on() {
    let now = crate::state().frame_time().as_secs_f64();
    STATE.with_borrow_mut(|s| {
        // After a pause of the picture they burn on from where they were.
        let gone = s.last.map_or(0.0, |last| (now - last).clamp(0.0, 0.25) as f32);
        s.last = Some(now);
        s.left.iter_mut().for_each(|l| l.age += gone);
        s.left.retain(|l| l.embers.iter().any(|e| l.age < e.burns));
        let hit = std::mem::take(&mut s.napalm);
        if !hit.is_empty() && followed() {
            let (corner, sides) = squares_in_world();
            for (x, y) in hit {
                let at = std::array::from_fn(|k| corner[k] + (x as f32 + 0.5) * sides[0][k] + (y as f32 + 0.5) * sides[1][k]);
                let embers = thrown(NAPALM, s.seed(), NAPALM_HIGH);
                s.leave(at, embers);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embers_land_and_lie_still() {
        for seed in 0..30 {
            for e in thrown(BLAST, seed, 0.6) {
                assert!(e.lies.0 < 3.5, "lands after {} s", e.lies.0);
                let far = e.lies.1[0].hypot(e.lies.1[2]);
                assert!(far < 7.0, "{far} m");
                assert_eq!(e.at(e.lies.0 + 1.0).0, e.lies.1);
                // No jump where a flight ends, and never under the ground.
                let start = e.hops[0].start;
                let mut last = e.at(start).0;
                for i in 1..1400 {
                    let at = e.at(start + i as f32 / 400.0).0;
                    assert!(at[1] > -1e-3 && (0..3).all(|k| (at[k] - last[k]).abs() < 0.04), "{last:?} {at:?}");
                    last = at;
                }
            }
        }
    }

    #[test]
    fn they_go_out_one_by_one() {
        for seed in 0..30 {
            let all = thrown(BLAST, seed, 0.6);
            let burning = |age: f32| all.iter().filter(|e| e.heat(age) > 0.0).count();
            let counts: Vec<usize> = (2..=10).map(|age| burning(age as f32)).collect();
            assert!(counts[0] > all.len() / 2 && counts[6] > 0 && counts[8] == 0, "{counts:?}");
            assert!(counts.windows(2).all(|c| c[1] <= c[0] && c[0] - c[1] < all.len() / 3), "{counts:?}");
        }
    }

    #[test]
    fn most_are_small_and_a_few_large() {
        let all = thrown(BLAST, 5, 0.6);
        let small = all.iter().filter(|e| e.wide < 0.018).count();
        assert!(small > all.len() / 2 && all.iter().filter(|e| e.wide >= CHUNK[0]).count() == BLAST.chunks);
    }

    #[test]
    fn napalm_and_flames_throw_theirs_less_far_and_shorter() {
        for seed in 0..30 {
            let mut dice = Dice(seed);
            let shed = (0..100).map(|_| shed_from(&mut dice, [0.0, 1.1, 0.0], [4.0, 0.0, 0.0], 0.05));
            for e in thrown(NAPALM, seed, NAPALM_HIGH).into_iter().chain(shed) {
                assert!(e.lies.1[0].hypot(e.lies.1[2]) < 6.0 && e.lies.0 < 3.5, "{:?}", e.lies);
                assert!(e.burns <= LASTS * NAPALM.lasts + 0.5, "{}", e.burns);
            }
        }
    }
}
