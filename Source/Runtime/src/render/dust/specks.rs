//! specks.rs: the specks of dust themselves (dust.rs), each with its own place in the room.
//!
//! **How** (`Runtime/Dust.md`, "The specks"): a speck floats at a point of the room, taken to the
//! screen by the game's own camera as the characters are. The air carries it: the slow currents
//! of a closed room everywhere, and around who walks the flow of `air.rs`, with the small eddies
//! that flow is too coarse to hold. It lives for a while and comes back elsewhere.

use super::air::{Air, CELL};
use std::hash::Hash;

/// One speck for so many game pixels of the picture.
const EACH: f32 = 255.0;
/// How long a speck lives (seconds, the least and the most), and the share of it that it takes to
/// come and to go.
const LIVES: [f32; 2] = [14.0, 50.0];
const FADES: f32 = 0.2;
/// A speck's radius (body heights): a grain of dust as large as the picture can show.
const SIZES: [f32; 2] = [0.0028, 0.0055];
/// The nearest a speck floats to the camera: a share of the way to the scenery behind it, and of
/// the way to the walkers (right before the camera it was a blob, not dust).
const NEAREST: f32 = 0.35;
const BEFORE: f32 = 0.55;
/// How far beyond the picture's edge a speck is let go, game pixels.
const BEYOND: f32 = 24.0;
/// The room's currents: their speed (body heights a second) and their size (body heights to a
/// turn of their pattern, over 2 pi). And how fast each speck wanders by itself.
const CURRENTS: f32 = 0.007;
const CURRENT_SIZE: f32 = 0.35;
const WANDERS: f32 = 0.006;
/// Up to where a walker stirs the air fully and not at all, body heights over the floor.
const STIRRED: [f32; 2] = [0.85, 1.5];
/// How much the walkers' whirls lean toward the camera: what flows away from it rises by this share.
/// Level ones are seen from the side in a room with a low camera, as specks going to and fro.
const LEANS: f32 = 0.6;
/// The eddies too small for the grid: their speed as a share of the flow's, and how long one
/// carries a speck (seconds).
const EDDIES: f32 = 0.15;
const EDDY: f32 = 0.35;
/// How far out of focus what is before the walkers gets (game pixels for a point half as far).
const BLURS: f32 = 1.3;

/// The camera as the game has it: camera space is `m` times the room's place plus `t`; what is seen
/// at a depth lies at x and y times `k` over it, on a frame `size` large.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub m: [f32; 9],
    pub t: [f32; 3],
    pub k: f32,
    pub size: [f32; 2],
    back: [f32; 9],
}

impl Camera {
    /// None for a view that is flat (no way back into the room).
    pub fn new(m: [f32; 9], t: [f32; 3], k: f32, size: [f32; 2]) -> Option<Camera> {
        let [a, b, c, d, e, f, g, h, i] = m;
        let whole = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
        if whole == 0.0 || !whole.is_finite() || k == 0.0 {
            return None;
        }
        let back = [e * i - f * h, c * h - b * i, b * f - c * e, f * g - d * i, a * i - c * g, c * d - a * f, d * h - e * g, b * g - a * h, a * e - b * d].map(|v| v / whole);
        Some(Camera { m, t, k, size, back })
    }

    /// The room's place at a camera-space point.
    pub fn room(&self, c: [f32; 3]) -> [f32; 3] {
        let q: [f32; 3] = std::array::from_fn(|r| c[r] - self.t[r]);
        std::array::from_fn(|r| self.back[3 * r] * q[0] + self.back[3 * r + 1] * q[1] + self.back[3 * r + 2] * q[2])
    }

    /// The room's place seen at screen point `at` (game pixels), so deep.
    pub fn seen(&self, at: [f32; 2], depth: f32) -> [f32; 3] {
        let n = [2.0 * at[0] / self.size[0] - 1.0, 1.0 - 2.0 * at[1] / self.size[1]];
        self.room([-n[0] * depth / self.k, -n[1] * depth / self.k, -depth])
    }

    /// Where a place of the room is seen (game pixels), and its depth.
    pub fn screen(&self, p: [f32; 3]) -> ([f32; 2], f32) {
        let c: [f32; 3] = std::array::from_fn(|r| self.m[3 * r] * p[0] + self.m[3 * r + 1] * p[1] + self.m[3 * r + 2] * p[2] + self.t[r]);
        let k = self.k / c[2];
        ([(c[0] * k + 1.0) * 0.5 * self.size[0], (1.0 - c[1] * k) * 0.5 * self.size[1]], -c[2])
    }

    /// The way it looks, over the floor: shorter than 1 the more it looks down.
    fn away(&self) -> [f32; 2] {
        let (eye, ahead) = (self.room([0.0; 3]), self.room([0.0, 0.0, -1.0]));
        let way: [f32; 3] = std::array::from_fn(|k| ahead[k] - eye[k]);
        let length = way.iter().map(|v| v * v).sum::<f32>().sqrt();
        [way[0] / length, way[2] / length]
    }

    /// Game pixels for a length of 1 in the room, seen so deep.
    fn pixels(&self, depth: f32) -> f32 {
        (self.m[0] * self.m[0] + self.m[1] * self.m[1] + self.m[2] * self.m[2]).sqrt() * self.k.abs() * 0.5 * self.size[0] / depth.max(1e-4)
    }
}

/// The room as the specks need it.
pub struct Room<'a> {
    pub camera: Camera,
    /// The part of the frame that shows the map: left, top, right, bottom (game pixels).
    pub shown: [f32; 4],
    /// The height of the floor the walkers are on, and a body's, in the room's units.
    pub floor: f32,
    pub tall: f32,
    /// The depth the picture is sharp at: the walkers'.
    pub sharp: f32,
    /// The scenery's depth at a screen point; None where nothing is painted.
    pub scenery: &'a dyn Fn([f32; 2]) -> Option<f32>,
}

/// What the shader draws of a speck (its `Speck`): where on the screen (game pixels), its depth
/// from the camera, its radius (game pixels) and how bright it is.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    pub at: [f32; 2],
    pub depth: f32,
    pub radius: f32,
    pub bright: f32,
}

#[derive(Clone, Copy, Default)]
struct Speck {
    at: [f32; 3],
    /// The small eddies' push (the room's units a second).
    eddy: [f32; 3],
    age: f32,
    lives: f32,
    /// No place was found for it: not drawn, and tried again soon.
    nowhere: bool,
    /// Its own: size, pace and phase, 0 to 1.
    own: [f32; 3],
}

#[derive(Default)]
pub struct Specks {
    specks: Vec<Speck>,
    seed: u64,
    last: Option<f64>,
}

impl Specks {
    /// 0 to 1: our own numbers, as the game's decide hits.
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.seed ^ self.seed >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ z >> 31) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A new speck seen at `at`, somewhere between the camera and the scenery there.
    fn new_at(&mut self, room: &Room, at: [f32; 2]) -> Option<Speck> {
        let inside = [at[0].clamp(room.shown[0] + 1.0, room.shown[2] - 1.0), at[1].clamp(room.shown[1] + 1.0, room.shown[3] - 1.0)];
        let behind = 0.99 * (room.scenery)(inside)?;
        let nearest = (NEAREST * behind).max(BEFORE * room.sharp);
        if nearest >= behind {
            return None; // painted before the room: a cut wall, a pipe by the camera
        }
        let depth = nearest + (behind - nearest) * self.random();
        let place = room.camera.seen(at, depth);
        let lives = LIVES[0] + (LIVES[1] - LIVES[0]) * self.random();
        Some(Speck { at: place, eddy: [0.0; 3], age: 0.0, lives, nowhere: false, own: std::array::from_fn(|_| self.random()) })
    }

    /// A new speck anywhere in the picture; one that is over at once where there is none.
    fn anywhere(&mut self, room: &Room) -> Speck {
        for _ in 0..8 {
            let [x0, y0, x1, y1] = room.shown;
            let at = [x0 + (x1 - x0) * self.random(), y0 + (y1 - y0) * self.random()];
            if let Some(speck) = self.new_at(room, at) {
                return speck;
            }
        }
        Speck { lives: 0.5, nowhere: true, ..Speck::default() }
    }

    /// The specks at `seconds`, carried by the air since the last frame, as they are drawn.
    pub fn frame<Who: Copy + Eq + Hash>(&mut self, seconds: f64, room: &Room, air: &Air<Who>) -> Vec<Drawn> {
        let [x0, y0, x1, y1] = room.shown;
        let count = ((x1 - x0) * (y1 - y0) / EACH).clamp(0.0, 6000.0) as usize;
        self.specks.truncate(count);
        while self.specks.len() < count {
            // The first ones are of any age.
            let mut speck = self.anywhere(room);
            speck.age = speck.lives * self.random();
            self.specks.push(speck);
        }
        // After another screen the dust is as it was left.
        let passed = ((seconds - self.last.unwrap_or(seconds)) as f32).clamp(0.0, 0.1);
        self.last = Some(seconds);
        let mut drawn = Vec::with_capacity(count);
        let mut specks = std::mem::take(&mut self.specks);
        for speck in &mut specks {
            speck.age += passed;
            if speck.age >= speck.lives {
                *speck = self.anywhere(room);
            }
            if speck.nowhere {
                continue;
            }
            if passed > 0.0 {
                self.carry(speck, seconds, passed, room, air);
            }
            let (mut at, mut depth) = room.camera.screen(speck.at);
            // Out of the picture (the view moved on, or it floated off): one comes in opposite.
            if depth <= 0.0 || at[0] < x0 - BEYOND || at[0] > x1 + BEYOND || at[1] < y0 - BEYOND || at[1] > y1 + BEYOND {
                let around = |v: f32, from: f32, to: f32| from - BEYOND + (v - from + BEYOND).rem_euclid(to - from + 2.0 * BEYOND);
                let opposite = [around(at[0], x0, x1), around(at[1], y0, y1)];
                let age = speck.lives * (FADES + (1.0 - 2.0 * FADES) * self.random());
                *speck = self.new_at(room, opposite).map_or_else(|| self.anywhere(room), |s| Speck { age, ..s });
                if speck.nowhere {
                    continue;
                }
                (at, depth) = room.camera.screen(speck.at);
            }
            let share = speck.age / speck.lives;
            let shown = ease(share / FADES) * ease((1.0 - share) / FADES);
            // It turns in the light.
            let [size, pace, phase] = speck.own;
            let glint = 0.62 + 0.38 * ((seconds as f32 % 4096.0) * (0.7 + 1.6 * pace) + phase * 40.0).sin();
            let sharp = (SIZES[0] + (SIZES[1] - SIZES[0]) * size) * room.tall * room.camera.pixels(depth);
            // Nearer than the walkers it is out of focus: wider and fainter.
            let radius = sharp.hypot(BLURS * (room.sharp / depth.max(1e-4) - 1.0).clamp(0.0, 1.0));
            drawn.push(Drawn { at, depth, radius, bright: shown * glint * (sharp / radius).powf(1.7) });
        }
        self.specks = specks;
        drawn
    }

    fn carry<Who: Copy + Eq + Hash>(&mut self, speck: &mut Speck, seconds: f64, passed: f32, room: &Room, air: &Air<Who>) {
        let (tall, away) = (room.tall, room.camera.away());
        let t = (seconds % 4096.0) as f32;
        let [_, pace, phase] = speck.own;
        // The room's currents: a flow that keeps its volume in space, its pattern shifting slowly.
        let [x, y, z] = speck.at.map(|v| v / (tall * CURRENT_SIZE));
        let (a, b, c) = (t * 0.050, t * 0.037, t * 0.043);
        let currents = [(z + a).sin() + (y - b).cos(), 0.6 * ((x + b).sin() + (z - c).cos()), (y + c).sin() + (x - a).cos()];
        let own = t * (0.2 + 0.3 * pace) + phase * 6.283;
        let wanders = [own.sin(), (own * 1.31 + 2.0).sin(), (own * 0.83 + 4.0).sin()];
        let mut speed: [f32; 3] = std::array::from_fn(|k| tall * (CURRENTS * currents[k] + WANDERS * wanders[k]));
        // What the walkers stir, up to a little over their heads.
        let height = (speck.at[1] - room.floor) / tall;
        let stirred = if height < 0.0 { 0.0 } else { 1.0 - ease((height - STIRRED[0]) / (STIRRED[1] - STIRRED[0])) };
        let cell = tall * CELL;
        let flow = if stirred > 0.0 { air.at([speck.at[0] / cell, speck.at[2] / cell]).map(|v| v * cell * stirred) } else { [0.0; 2] };
        let fast = flow[0].hypot(flow[1]);
        if fast > 0.0 || speck.eddy != [0.0; 3] {
            let lasts = (-passed / EDDY).exp();
            let new = EDDIES * fast * (3.0 * (1.0 - lasts * lasts)).sqrt();
            for k in 0..3 {
                speck.eddy[k] = speck.eddy[k] * lasts + new * (2.0 * self.random() - 1.0);
            }
            if fast == 0.0 && speck.eddy.iter().all(|v| v.abs() < 1e-3 * tall) {
                speck.eddy = [0.0; 3];
            }
        }
        speed[0] += flow[0] + speck.eddy[0];
        speed[1] += LEANS * (flow[0] * away[0] + flow[1] * away[1]) + speck.eddy[1];
        speed[2] += flow[1] + speck.eddy[2];
        (0..3).for_each(|k| speck.at[k] += speed[k] * passed);
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The castle's camera (its floor at -0.86, a body about 0.9 tall).
    fn castle() -> Camera {
        Camera::new([0.1535, 0.0, 0.0478, 0.0155, 0.2089, -0.0497, -0.0280, 0.0144, 0.0900], [-0.212, 0.052, -0.540], -1.0, [640.0, 480.0]).unwrap()
    }

    fn room<'a>(camera: Camera, scenery: &'a dyn Fn([f32; 2]) -> Option<f32>) -> Room<'a> {
        Room { camera, shown: [0.0, 0.0, 640.0, 430.0], floor: -0.86, tall: 0.9, sharp: 0.38, scenery }
    }

    #[test]
    fn a_place_seen_is_found_again() {
        let camera = castle();
        for (at, depth) in [([294.0, 382.0], 0.3773), ([20.0, 60.0], 0.7)] {
            let (again, deep) = camera.screen(camera.seen(at, depth));
            assert!((again[0] - at[0]).abs() < 0.01 && (again[1] - at[1]).abs() < 0.01 && (deep - depth).abs() < 1e-4, "{again:?} {deep}");
        }
        // Where the probe saw the hero stand.
        let feet = camera.seen([294.0, 382.0], 0.3773);
        assert!((feet[1] + 0.86).abs() < 0.02, "{feet:?}");
    }

    #[test]
    fn the_specks_fill_the_room_between_the_camera_and_the_scenery() {
        let (mut specks, air) = (Specks::default(), Air::<u32>::new());
        let room = room(castle(), &|_| Some(0.4));
        let drawn = specks.frame(0.0, &room, &air);
        assert!((1000..=1079).contains(&drawn.len()), "{}", drawn.len());
        assert!(drawn.iter().all(|d| d.bright == 0.0 || (d.depth < 0.4 && d.depth > 0.2)));
        // As many in each half of the picture.
        let left = drawn.iter().filter(|d| d.at[0] < 320.0).count();
        assert!((450..630).contains(&left), "{left}");
    }

    #[test]
    fn only_those_near_a_walker_are_carried_off() {
        let (mut specks, mut air) = (Specks::default(), Air::<u32>::new());
        // A bare floor, up to a wall far off.
        let camera = castle();
        let scenery = |at: [f32; 2]| {
            let (eye, down) = (camera.seen(at, 0.0)[1], camera.seen(at, 1.0)[1]);
            Some(if down < eye { ((-0.86 - eye) / (down - eye)).min(0.8) } else { 0.8 })
        };
        let room = room(camera, &scenery);
        let cell = room.tall * CELL;
        specks.frame(0.0, &room, &air);
        let before: Vec<_> = specks.specks.iter().map(|s| s.at).collect();
        // Two seconds past the middle of the room.
        for i in 0..=120 {
            let t = i as f64 / 60.0;
            air.frame(t, &[(1, [(0.2 + 0.4 * t as f32) / cell, 1.8 / cell])]);
            specks.frame(t, &room, &air);
        }
        let (mut near, mut far) = (Vec::new(), Vec::new());
        for (s, b) in specks.specks.iter().zip(&before).filter(|(s, _)| s.age > 2.0) {
            let moved = (0..3).map(|k| (s.at[k] - b[k]).powi(2)).sum::<f32>().sqrt() / room.tall;
            let off = (b[2] - 1.8).abs() / room.tall;
            if off < 0.3 && (0.2..1.1).contains(&b[0]) && (room.floor..room.floor + room.tall).contains(&b[1]) {
                near.push(moved);
            } else if off > 1.5 {
                far.push(moved);
            }
        }
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        assert!(near.len() > 5 && far.len() > 50 && mean(&near) > 3.0 * mean(&far), "{} {} {} {}", near.len(), mean(&near), far.len(), mean(&far));
    }

    #[test]
    fn a_frame_drawn_again_is_the_same() {
        let (mut specks, air) = (Specks::default(), Air::<u32>::new());
        let room = room(castle(), &|_| Some(0.5));
        specks.frame(0.0, &room, &air);
        let once = specks.frame(0.5, &room, &air);
        assert_eq!(once, specks.frame(0.5, &room, &air));
    }
}
