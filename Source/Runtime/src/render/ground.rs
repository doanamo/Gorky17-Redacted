//! ground.rs: where the pixels of a location's painted background lie in the location, from its
//! depth picture: for what lies on the ground or moves over it (the clouds' shadows, clouds.rs;
//! the ground mist, mist.rs).
//!
//! **How** (`Runtime/Light.md`, "Cloud shadows"): a battle's picture is in perspective, and its
//! depths lie on a line with the distance, so the flat ground, most of the picture, gives the
//! camera (`fit`); a walking map's depths are heights over a flat map. Nothing in the game's data
//! says which a background is, nor the camera's pitch or a map's scale of heights: `PLACES` lists
//! them, from the backgrounds' `.cfg` files. The shaders' `location_place` takes a pixel to its
//! place with these numbers, and `Ground::place` does the same here.

use std::cell::RefCell;

use crate::render::background_plane::{map_for_light, map_part};
use crate::render::zoom::View;

/// How a location's depths give places in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A battle: in perspective (`fit`), the camera looking down by this many degrees (from its
    /// place and target in the location's .cfg, `PITCH` where it has none: the ground alone
    /// doesn't tell it from the focal length).
    Battle(f32),
    /// A walking map (and one battle): heights, a vertical wall rising this many map pixels for each of the depth
    /// picture's steps.
    Walk(f32),
}

/// The pitch of a battle's camera where it is not known: about the others' mean.
const PITCH: f32 = 34.0;

/// The locations' backgrounds by name, with the numbers of
/// `Tools/Analysis/Scripts/BackgroundDepths.py`; three battles have no `.cfg` and take `PITCH`.
const PLACES: &[(&str, Kind)] = &[
    ("01__port_barge", Kind::Battle(48.0)),
    ("01__port_bulldozer", Kind::Battle(PITCH)),
    ("01__port_bulldozer2", Kind::Battle(29.2)),
    ("01__port_castlegate", Kind::Battle(PITCH)),
    ("01__port_citadel", Kind::Battle(39.2)),
    ("01__port_courtyard", Kind::Battle(31.4)),
    ("01__port_heavy", Kind::Walk(1.67)),
    ("01__port_park", Kind::Battle(26.0)),
    ("01__port_silos", Kind::Battle(37.1)),
    ("01__port_store", Kind::Battle(40.0)),
    ("01__port_trabant", Kind::Battle(PITCH)),
    ("01__port_truck", Kind::Battle(34.6)),
    ("01_port", Kind::Walk(1.56)),
    ("01_port_chief", Kind::Battle(8.2)),
    ("01_port_silos", Kind::Battle(26.0)),
    ("02__sewers_shogoth", Kind::Battle(37.4)),
    ("02_serwers", Kind::Walk(1.25)),
    ("03__museum_child", Kind::Battle(16.2)),
    ("03__museum_chopper", Kind::Battle(39.5)),
    ("03__museum_corner", Kind::Battle(47.3)),
    ("03__museum_fatman", Kind::Battle(25.0)),
    ("03__museum_guard", Kind::Battle(35.9)),
    ("03__museum_lumber", Kind::Battle(36.0)),
    ("03__museum_medusa'sdeath", Kind::Battle(25.7)),
    ("03__museum_monitor", Kind::Battle(44.6)),
    ("03__museum_monuments", Kind::Battle(37.0)),
    ("03__museum_orangecard", Kind::Battle(30.6)),
    ("03__museum_osdn", Kind::Battle(30.6)),
    ("03__museum_redcard", Kind::Battle(41.8)),
    ("03__museum_stairs", Kind::Battle(53.6)),
    ("03__museum_stinger", Kind::Battle(35.7)),
    ("03_museum", Kind::Walk(3.59)),
    ("03_museum_forgotten", Kind::Walk(2.70)),
    ("03_museum_observator", Kind::Walk(2.0)),
    ("03_museum_oldship", Kind::Walk(2.06)),
    ("04__city_backofvideoshop", Kind::Battle(37.8)),
    ("04__city_crossing", Kind::Battle(41.2)),
    ("04__city_factoryentrance", Kind::Battle(35.5)),
    ("04__city_highway", Kind::Battle(32.0)),
    ("04__city_hotelentrance", Kind::Battle(36.0)),
    ("04__city_hotelroof", Kind::Battle(27.9)),
    ("04__city_mfd", Kind::Battle(33.0)),
    ("04__city_passing", Kind::Battle(23.5)),
    ("04__city_streentotenenment", Kind::Battle(21.0)),
    ("04__city_trapatthetruck", Kind::Battle(29.4)),
    ("04__elevator_messiah", Kind::Battle(18.7)),
    ("04_city", Kind::Walk(3.10)),
    ("05__lab_generatorentrance", Kind::Battle(37.8)),
    ("05__lab_group3", Kind::Battle(34.0)),
    ("05__lab_incubus", Kind::Battle(36.0)),
    ("05__lab_lamare", Kind::Battle(44.2)),
    ("05__lab_rightlowercorner", Kind::Battle(36.0)),
    ("05__lab_thelastbattle", Kind::Battle(44.2)),
    ("05_laboratory", Kind::Walk(2.34)),
    ("05_laboratory_duty", Kind::Battle(20.6)),
    ("05_laboratory_reactor", Kind::Battle(51.4)),
];

/// The walking maps' camera looks down by 30 degrees (every such map's .cfg).
const WALK_PITCH: f32 = std::f32::consts::FRAC_PI_6;

/// The ground of a battle's picture: Z = `z0` + `height` / (sin + y cos), y the way down from the
/// picture's middle over the focal length `focal` (map pixels).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ground {
    pub z0: f32,
    pub height: f32,
    pub focal: f32,
    pub pitch: f32,
    /// A walking map instead: how many map pixels a wall rises for a Z of 1.
    pub rise: f32,
}


/// The ground of the map the game holds now, with the map's key and size: worked out once per map.
#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub key: u64,
    pub size: [f32; 2],
    pub ground: Ground,
    /// The Z between two neighbouring values of its depth picture.
    pub step: f32,
}

thread_local! {
    /// The background loaded now, if `PLACES` has it, and its ground once asked for.
    static NOW: RefCell<(Option<(&'static str, Kind)>, Option<Found>)> = const { RefCell::new((None, None)) };
}

/// A location's background was loaded (background_plane.rs).
pub fn background_loaded(name: &[u8]) {
    let place = PLACES.iter().find(|(n, _)| n.as_bytes().eq_ignore_ascii_case(name)).copied();
    NOW.with_borrow_mut(|now| *now = (place, None));
}

/// The loaded background's name as `PLACES` has it.
#[cfg(test)]
pub fn name() -> Option<&'static str> {
    NOW.with_borrow(|now| now.0.map(|p| p.0))
}

/// The ground of the map the game holds now; None for a background `PLACES` doesn't have.
pub fn now() -> Option<Found> {
    let (key, width, height) = map_for_light()?;
    NOW.with_borrow_mut(|now| {
        let (name, kind) = now.0?;
        if now.1.is_none_or(|f| f.key != key) {
            let started = std::time::Instant::now();
            // Some 6000 points over the map, a row at a time: a large map's copy is tens of megabytes.
            let every = (width * height / 6000).isqrt().max(1);
            let mut depths = Vec::new();
            for y in (0..height).step_by(every) {
                let (_, z) = map_part([0, y, width, y + 1]);
                depths.extend((0..width).step_by(every).map(|x| ([x as f32, y as f32], z[x])).filter(|&(_, z)| z != u16::MAX));
            }
            let step = depth_step(&depths);
            let (ground, on) = match kind {
                Kind::Battle(pitch) => fit(&depths, [width as f32, height as f32], step, pitch.to_radians()),
                Kind::Walk(rise) => (Ground { z0: 0.5, rise: rise / step, pitch: WALK_PITCH, ..Ground::default() }, 1.0),
            };
            if crate::state().log_shadow {
                eprintln!("gorky17: ground: {name} {ground:?} on the ground {on:.2} depth step {step:.6}, found in {:.1} ms", started.elapsed().as_secs_f32() * 1000.0);
            }
            now.1 = Some(Found { key, size: [width as f32, height as f32], ground, step });
        }
        now.1
    })
}

impl Ground {
    /// A walking map's, not a picture in perspective.
    pub fn walk(&self) -> bool {
        self.rise > 0.0
    }

    /// The width of a 640-pixel picture at the ground, in the units of `place`: what the patterns
    /// over a location are counted in.
    pub fn unit(&self) -> f32 {
        if self.walk() { 640.0 } else { 640.0 / self.focal.max(1.0) * self.height / self.pitch.sin().max(0.1) }
    }

    /// How high `pixels` game pixels of something upright in the picture's middle reach, in the
    /// units of `place`.
    pub fn tall(&self, pixels: f32) -> f32 {
        if self.walk() { pixels / self.pitch.cos() } else { pixels * self.height / (self.pitch.sin().max(0.1) * self.focal.max(1.0) * self.pitch.cos()) }
    }

    /// How much higher a point one step of the depth picture nearer lies.
    pub fn step_up(&self, step: f32) -> f32 {
        if self.walk() { step * self.rise / self.pitch.cos() } else { step * self.pitch.sin() }
    }

    /// The place in the location of what is seen at screen point `at` (game pixels) with depth `z`,
    /// on a map `size` large: across and away over the ground, and its height over it (the
    /// shaders' `location_place`).
    pub fn place(&self, view: View, size: [f32; 2], at: [f32; 2], z: f32) -> [f32; 3] {
        self.place_on_map(size, view.map_point(at), z)
    }

    /// The same of what the map shows at its point `[x, y]`.
    pub fn place_on_map(&self, size: [f32; 2], [x, y]: [f32; 2], z: f32) -> [f32; 3] {
        if self.walk() {
            let risen = (self.z0 - z) * self.rise;
            return [x, -(y + risen) / self.pitch.sin(), risen / self.pitch.cos()];
        }
        let (sin, cos) = self.pitch.sin_cos();
        let p = [(x - 0.5 * size[0]) / self.focal, (y - 0.5 * size[1]) / self.focal];
        let away = (z - self.z0).max(1e-4);
        [p[0] * away, away * (cos - p[1] * sin), self.height - away * (sin + p[1] * cos)]
    }

    /// The depth the ground has where it is seen at screen point `at` (game pixels).
    pub fn depth(&self, view: View, size: [f32; 2], at: [f32; 2]) -> f32 {
        if self.walk() {
            return self.z0;
        }
        let y = (view.map_point(at)[1] - 0.5 * size[1]) / self.focal;
        self.z0 + self.height / (self.pitch.sin() + y * self.pitch.cos()).max(1e-3)
    }

    /// The map point of the ground under `place` (its first two numbers).
    pub fn below(&self, size: [f32; 2], place: [f32; 2]) -> [f32; 2] {
        if self.walk() {
            return [place[0], -place[1] * self.pitch.sin()];
        }
        let (sin, cos) = self.pitch.sin_cos();
        let r = place[1] / self.height;
        let y = (cos - r * sin) / (r * cos + sin).max(1e-3);
        [place[0] * (sin + y * cos) / self.height * self.focal + 0.5 * size[0], y * self.focal + 0.5 * size[1]]
    }
}

/// The Z between two neighbouring values of the depth picture, which has 8 bits.
fn depth_step(depths: &[([f32; 2], u16)]) -> f32 {
    let mut values: Vec<u16> = depths.iter().map(|d| d.1).collect();
    values.sort_unstable();
    values.dedup();
    let gaps: Vec<f32> = values.windows(2).map(|w| (w[1] - w[0]) as f32).filter(|&g| g > 8.0).collect();
    let least = gaps.iter().copied().fold(f32::MAX, f32::min);
    let (sum, n) = gaps.iter().filter(|&&g| g < least * 1.5).fold((0.0, 0.0), |(s, n), g| (s + g, n + 1.0));
    if n > 0.0 { sum / n / 65535.0 } else { 1.0 / 256.0 }
}

/// The ground of a picture in perspective, and the share of the points on it: for each focal
/// length the ground's Z lies on a line with 1 / (sin + y cos), so two points give one, and
/// the line with the most points within a depth step wins.
fn fit(depths: &[([f32; 2], u16)], size: [f32; 2], step: f32, pitch: f32) -> (Ground, f32) {
    // The top of a picture is walls and what lies far away.
    let points: Vec<(f32, f32)> = depths.iter().filter(|(p, _)| p[1] > size[1] / 6.0).map(|&(p, z)| (p[1] - size[1] / 2.0, z as f32 / 65535.0)).collect();
    let mut best = (Ground { z0: 0.0, height: 0.5, focal: size[0] * 2.0, pitch, rise: 0.0 }, 0);
    if points.len() < 16 {
        return (best.0, 0.0);
    }
    let mut seed = 1u32;
    let mut pick = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % points.len()
    };
    let mut line = vec![0.0f32; points.len()];
    // Up to a picture seen from so far that it is hardly in perspective.
    for focal in (0..16).map(|i| 0.6 * 1.17f32.powi(i) * size[0]) {
        line.iter_mut().zip(&points).for_each(|(u, p)| *u = 1.0 / (pitch.sin() + p.0 / focal * pitch.cos()));
        if line.iter().any(|&u| u <= 0.0) {
            continue;
        }
        for _ in 0..80 {
            let (a, b) = (pick(), pick());
            if (line[a] - line[b]).abs() < 0.03 {
                continue;
            }
            let height = (points[a].1 - points[b].1) / (line[a] - line[b]);
            if height <= 0.0 {
                continue;
            }
            let z0 = points[a].1 - height * line[a];
            let on = line.iter().zip(&points).filter(|(u, p)| (z0 + height * **u - p.1).abs() < 1.2 * step).count();
            if on > best.1 {
                best = (Ground { z0, height, focal, pitch, rise: 0.0 }, on);
            }
        }
    }
    (best.0, best.1 as f32 / points.len() as f32)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_is_found_among_other_things() {
        let true_one = Ground { z0: 0.2, height: 0.3, focal: 1500.0, pitch: 37f32.to_radians(), rise: 0.0 };
        let size = [1000.0, 800.0];
        let depths: Vec<_> = (0..5000)
            .map(|i| {
                let p = [(i % 100) as f32 * 10.0, (i / 100) as f32 * 16.0];
                let ground = true_one.z0 + true_one.height / (true_one.pitch.sin() + (p[1] - 400.0) / 1500.0 * true_one.pitch.cos());
                // A wall over the left third.
                let z = if p[0] < 300.0 { 0.55 } else { ground };
                (p, ((z * 256.0).round() * 255.0) as u16)
            })
            .collect();
        let (found, on) = fit(&depths, size, depth_step(&depths), true_one.pitch);
        assert!(on > 0.6, "{found:?} {on}");
        for y in [-250.0, 0.0, 350.0] {
            let z = |g: &Ground| g.z0 + g.height / (g.pitch.sin() + y / g.focal * g.pitch.cos());
            assert!((z(&found) - z(&true_one)).abs() < 0.01, "{found:?} at {y}");
        }
    }


    #[test]
    fn no_location_is_listed_twice() {
        for (i, (name, _)) in PLACES.iter().enumerate() {
            assert!(PLACES[i + 1..].iter().all(|(n, _)| n != name), "{name}");
        }
    }

    #[test]
    fn a_place_on_the_ground_is_found_again() {
        let view = View { camera: [40, 10], centre: [320.0, 240.0], zoom: 1.0 };
        let size = [800.0, 600.0];
        for ground in [Ground { z0: 0.1, height: 0.3, focal: 1500.0, pitch: 0.6, rise: 0.0 }, Ground { z0: 0.5, rise: 400.0, pitch: WALK_PITCH, ..Ground::default() }] {
            // A point of the ground itself, and one straight above it.
            let at = [200.0, 300.0];
            let [x, y] = view.map_point(at);
            let z = if ground.walk() { ground.z0 } else { ground.z0 + ground.height / (ground.pitch.sin() + (y - 300.0) / ground.focal * ground.pitch.cos()) };
            let place = ground.place(view, size, at, z);
            assert!(place[2].abs() < 1e-4, "{place:?}");
            let below = ground.below(size, [place[0], place[1]]);
            assert!((below[0] - x).abs() < 0.01 && (below[1] - y).abs() < 0.01, "{below:?}");
        }
    }
}
