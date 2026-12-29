//! shadows/ramps.rs: stairs and bridges as the shadow maps need them (Runtime/Light.md, "Stairs and bridges").
//!
//! **Open stairs** show the floor far below between their steps, and the characters go up them in a
//! straight line of depth from one end of a walk link to the other. In the painted depths their
//! shadow fell apart: some of it on a step, some on the floor, whose pieces came and went with every step, and
//! the feet measured the one and the other in turn. So for the shadows, and only for them, such stairs
//! are the ramp the characters walk on (`stairs`, `laid`).
//!
//! **A bridge** (render/sprite_depths.rs) casts a shadow of its own (`Bridge::triangles`), as the
//! characters do: its pictures have hardly any, and without it theirs hung in the air below it.
//!
//! **Who walks on either** throws a shadow on the lower floors beside it (`Ramp::share`), which shadows
//! otherwise don't reach: there is nothing under it to stop them. It fades out toward the ends that
//! meet an upper floor, where those who stand have none.

use std::sync::{Arc, Mutex};

use bridge::characters::{WALK_SQUARE, WalkLink, walk_links};

use crate::render::background_plane::map_part;
use crate::render::sprite_depths::{Plane, fit};

/// A step lies no farther from the ramp than this (Z units), a hole farther behind it.
const NEAR: f32 = 0.012;
/// Stairs join floors farther apart than this (Z units).
const RISE: f32 = 0.015;
/// Within this of an end's depth (Z units) a pixel may be the floor's there: it says nothing about the ramp.
const FLOOR: f32 = 0.004;
/// How far aside of the link they are looked for (map pixels).
const ASIDE: f32 = 64.0;
/// The share of a row along the stairs that is steps; less than that is beside them.
const STEPS: f32 = 0.3;
/// Open stairs have this many holes between steps, each at least `HOLE` pixels long, along most (`OPEN`) of
/// their rows. Solid stairs, driveways and ladders, whose own depths do, have not.
const HOLES: usize = 3;
const HOLE: usize = 2;
const OPEN: f32 = 0.7;
/// A row with a hole this much longer than those by the link is partly the floor beside the stairs.
const LONGER: f32 = 1.3;
/// The share of a ramp over which the shadows on lower floors fade out toward an upper floor.
const FADES: f32 = 0.3;
/// How far feet may lie off a ramp's depth to walk on it (Z units).
const ON_IT: f32 = 0.015;
/// More than any location has (`lay_stairs`' parameters are at most 4 KB).
pub const MOST: usize = 64;

/// A slope the characters walk along a link, over the location's map.
#[derive(Clone, Debug)]
pub struct Ramp {
    /// The link's first end (map pixels), its direction and length.
    pub from: [f32; 2],
    pub way: [f32; 2],
    pub length: f32,
    /// How far it reaches to either side of the link (map pixels).
    pub sides: [f32; 2],
    pub plane: Plane,
    /// The ground's Z at the link's ends.
    pub ends: [f32; 2],
    /// Both its ends meet an upper floor (a bridge); else only the nearer one in depth (stairs).
    pub bridge: bool,
}

/// `Ramp` as the kernel `lay_stairs` takes it (shadows/map.metal, `Stairs`).
pub type Laid = [f32; 12];

impl Ramp {
    /// A map point's place along it from its first end, and across it (map pixels).
    pub fn place(&self, p: [f32; 2]) -> [f32; 2] {
        let to = [p[0] - self.from[0], p[1] - self.from[1]];
        [to[0] * self.way[0] + to[1] * self.way[1], to[0] * self.way[1] - to[1] * self.way[0]]
    }

    /// The map point there (the other way of `place`).
    pub fn point(&self, along: f32, across: f32) -> [f32; 2] {
        [self.from[0] + along * self.way[0] + across * self.way[1], self.from[1] + along * self.way[1] - across * self.way[0]]
    }

    /// Its Z at a map point: level past its ends.
    pub fn at(&self, p: [f32; 2]) -> f32 {
        self.plane.at(p).clamp(self.ends[0].min(self.ends[1]), self.ends[0].max(self.ends[1]))
    }

    /// Whether a map point lies between its sides and its ends.
    fn holds(&self, p: [f32; 2]) -> bool {
        let (across, z) = (self.place(p)[1], self.plane.at(p));
        across >= self.sides[0] && across <= self.sides[1] && z > self.ends[0].min(self.ends[1]) && z < self.ends[0].max(self.ends[1])
    }

    /// How much of its shadow who stands at a map point with feet at Z `z` throws on the lower floors: 1 on
    /// it, 0 at an end that meets an upper floor and off it.
    pub fn share(&self, p: [f32; 2], z: f32) -> f32 {
        let [along, across] = self.place(p);
        let t = along / self.length;
        if !(0.0..=1.0).contains(&t) || across < self.sides[0] || across > self.sides[1] || (self.at(p) - z).abs() > ON_IT {
            return 0.0;
        }
        let from_upper = match (self.bridge, self.ends[0] < self.ends[1]) {
            (true, _) => t.min(1.0 - t),
            (false, true) => t,
            (false, false) => 1.0 - t,
        };
        let s = (from_upper / FADES).min(1.0);
        s * s * (3.0 - 2.0 * s)
    }

    fn laid(&self) -> Laid {
        let (low, high) = (self.ends[0].min(self.ends[1]), self.ends[0].max(self.ends[1]));
        [self.from[0], self.from[1], self.way[0], self.way[1], self.sides[0], self.sides[1], low, high, self.plane.x, self.plane.y, self.plane.z, NEAR]
    }
}

/// The location's stairs, and the links they were found from.
type Found = (Vec<[[f32; 2]; 2]>, Arc<Vec<Ramp>>, u64);
static STAIRS: Mutex<Option<Found>> = Mutex::new(None);

/// A location was loaded: its map and links are others.
pub fn background_loaded() {
    *STAIRS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The location's open stairs, and a number that differs when they do.
pub fn stairs() -> (Arc<Vec<Ramp>>, u64) {
    static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let square = WALK_SQUARE.get();
    let links: Vec<[[f32; 2]; 2]> =
        walk_links().map(WalkLink::ends).map(|(a, b)| [a, b].map(|(x, y)| [(x * square + square / 2) as f32, (y * square + square / 2) as f32])).collect();
    let mut found = STAIRS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, ramps, made)) = found.as_ref().filter(|(l, ..)| *l == links) {
        return (ramps.clone(), *made);
    }
    let started = std::time::Instant::now();
    let mut ramps: Vec<Ramp> = Vec::new();
    for link in &links {
        let ramp = find(*link);
        if crate::state().log_shadow {
            eprintln!("gorky17: shadow: link {link:?} open stairs {ramp:?}");
        }
        // Several links may lie on the same stairs.
        if let Some(ramp) = ramp.filter(|r| ramps.len() < MOST && !ramps.iter().any(|o| o.from == r.from && o.way == r.way)) {
            ramps.push(ramp);
        }
    }
    if crate::state().log_shadow {
        eprintln!("gorky17: shadow: {} links, {} open stairs, found in {:.1} ms", links.len(), ramps.len(), started.elapsed().as_secs_f32() * 1000.0);
    }
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let ramps = Arc::new(ramps);
    *found = Some((links, ramps.clone(), made));
    (ramps, made)
}

/// The stairs for the kernel `lay_stairs`.
pub fn for_kernel(stairs: &[Ramp]) -> Vec<Laid> {
    stairs.iter().map(Ramp::laid).collect()
}

/// The scenery's Z at a map point as the shadows take it, where it is `z` in the map: the stairs' there
/// (the CPU's twin of the kernel `lay_stairs`).
pub fn laid(stairs: &[Ramp], p: [f32; 2], z: f32) -> f32 {
    stairs.iter().find(|r| r.holds(p) && z > r.plane.at(p) - NEAR).map_or(z, |r| r.plane.at(p))
}

/// The open stairs along a link, if there are any.
fn find(link: [[f32; 2]; 2]) -> Option<Ramp> {
    let size = [bridge::camera::CAMERA.map_width().get(), bridge::camera::CAMERA.map_height().get()];
    let edge = |k: usize, far: bool| {
        let (a, b) = (link[0][k].min(link[1][k]), link[0][k].max(link[1][k]));
        (if far { b + ASIDE } else { a - ASIDE }).clamp(0.0, size[k].max(0) as f32) as usize
    };
    let rect = [edge(0, false), edge(1, false), edge(0, true), edge(1, true)];
    if rect[0] >= rect[2] || rect[1] >= rect[3] {
        return None;
    }
    find_in(&map_part(rect).1, rect, link)
}

/// The same in the map's depths of `rect` (left, top, right, bottom, the ends exclusive).
fn find_in(depths: &[u16], rect: [usize; 4], link: [[f32; 2]; 2]) -> Option<Ramp> {
    let width = rect[2] - rect[0];
    let z = |x: i32, y: i32| {
        let there = x >= rect[0] as i32 && y >= rect[1] as i32 && x < rect[2] as i32 && y < rect[3] as i32;
        there.then(|| depths[(y as usize - rect[1]) * width + x as usize - rect[0]]).filter(|&z| z != u16::MAX).map(|z| z as f32 / 65535.0)
    };
    // The ground at the ends: the middle of the depths around, as one pixel may be a hole's.
    let ground = |p: [f32; 2]| {
        let mut around: Vec<f32> = (-4..=4).flat_map(|v| (-4..=4).map(move |u| (u, v))).filter_map(|(u, v)| z(p[0] as i32 + u, p[1] as i32 + v)).collect();
        around.sort_by(f32::total_cmp);
        around.get(around.len() / 2).copied()
    };
    let ends = [ground(link[0])?, ground(link[1])?];
    let to = [link[1][0] - link[0][0], link[1][1] - link[0][1]];
    let length = to[0].hypot(to[1]);
    if length < 16.0 || (ends[0] - ends[1]).abs() < RISE {
        return None;
    }
    let way = to.map(|v| v / length);
    let slope = (ends[1] - ends[0]) / length;
    let straight = Plane { x: slope * way[0], y: slope * way[1], z: ends[0] - slope * (link[0][0] * way[0] + link[0][1] * way[1]) };
    let mut ramp = Ramp { from: link[0], way, length, sides: [-ASIDE, ASIDE], plane: straight, ends, bridge: false };
    let (low, high) = (ends[0].min(ends[1]) + FLOOR, ends[0].max(ends[1]) - FLOOR);
    let pixels: Vec<([f32; 2], f32)> = (rect[1]..rect[3])
        .flat_map(|y| (rect[0]..rect[2]).map(move |x| (x, y)))
        .filter_map(|(x, y)| Some(([x as f32 + 0.5, y as f32 + 0.5], z(x as i32, y as i32)?)))
        .collect();
    // Its slant across: from the steps by the link outward.
    for band in [8.0, 16.0, 32.0] {
        let steps: Vec<([f32; 2], f32)> = pixels
            .iter()
            .copied()
            .filter(|&(p, z)| ramp.place(p)[1].abs() < band && z > low && z < high && (z - ramp.plane.at(p)).abs() < NEAR)
            .collect();
        ramp.plane = met(fit(&steps)?, &ramp);
    }
    // Row by row along it, outward from the link, as far as there are steps: each pixel a step or a hole.
    let mut rows = vec![vec![None; length as usize + 1]; 2 * ASIDE as usize];
    for &(p, z) in &pixels {
        let on = ramp.plane.at(p);
        let [along, across] = ramp.place(p);
        if on > low && on < high && z > on - NEAR && along >= 0.0
            && let Some(pixel) = rows.get_mut((across + ASIDE).floor().max(0.0) as usize).and_then(|r| r.get_mut(along as usize))
        {
            *pixel = Some(z >= on + NEAR);
        }
    }
    let middle = ASIDE as usize;
    let mut by_link: Vec<usize> = rows[middle - 8..middle + 8].iter().map(|r| holes(r).1).collect();
    by_link.sort_unstable();
    let longest = LONGER * by_link[by_link.len() / 2] as f32;
    let steps = |r: &Vec<Option<bool>>| {
        let (all, steps) = (r.iter().flatten().count(), r.iter().flatten().filter(|&&hole| !hole).count());
        steps > 0 && steps as f32 >= STEPS * all as f32 && holes(r).1 as f32 <= longest
    };
    let up = rows[middle..].iter().take_while(|r| steps(r)).count();
    let down = rows[..middle].iter().rev().take_while(|r| steps(r)).count();
    let open = rows[middle - down..middle + up].iter().filter(|r| holes(r).0 >= HOLES).count();
    ramp.sides = [-(down as f32), up as f32];
    (up + down >= 8 && open as f32 >= OPEN * (up + down) as f32).then_some(ramp)
}

/// The holes between steps in a row along stairs (each pixel: whether it is a hole's, none unknown): how many,
/// and the longest one's pixels.
fn holes(row: &[Option<bool>]) -> (usize, usize) {
    let (mut count, mut longest, mut long, mut step) = (0, 0, 0, false);
    for hole in row.iter().flatten() {
        if *hole {
            long += 1;
        } else {
            count += (step && long >= HOLE) as usize;
            longest = if step { longest.max(long) } else { longest };
            (long, step) = (0, true);
        }
    }
    (count, longest)
}

/// A plane moved in depth so that it meets a ramp's ends.
fn met(plane: Plane, ramp: &Ramp) -> Plane {
    let end = ramp.point(ramp.length, 0.0);
    plane.moved(ramp.from, ramp.way, ramp.length, [ramp.ends[0] - plane.at(ramp.from), ramp.ends[1] - plane.at(end)])
}

/// A bridge as a picture shows it.
#[derive(Clone, Debug)]
pub struct Bridge {
    pub ramp: Ramp,
    /// How far it reaches along the link, from its first end (map pixels): past both.
    pub reach: [f32; 2],
    /// While its halves slide out, the gap between them: from and to along the link, and how much farther
    /// along for each pixel across it.
    pub gap: Option<[f32; 3]>,
}

/// The pieces a bridge is cut into along it: it is level past its ends, and only what is near the frame casts.
const PIECES: usize = 24;
/// How far outside the frame a piece still casts (pixels): its shadow may fall into it.
const OUTSIDE: f32 = 160.0;

impl Bridge {
    /// From and to along the link, as `reach`, of its longer piece while there is a gap in it.
    pub fn longer(&self) -> [f32; 2] {
        let ([first, last], Some([from, to, slant])) = (self.reach, self.gap) else { return self.reach };
        let aside = 0.5 * slant * (self.ramp.sides[0] + self.ramp.sides[1]);
        let (from, to) = ((from + aside).clamp(first, last), (to + aside).clamp(first, last));
        if from - first > last - to { [first, from] } else { [to, last] }
    }

    /// The triangles that cast its shadow, wound both ways (the map keeps the faces turned from the
    /// light): `camera` gives a map point's place in camera space for a Z, `outside` how far off the frame it lies.
    pub fn triangles(&self, camera: impl Fn([f32; 2], f32) -> [f32; 3], outside: impl Fn([f32; 2]) -> f32) -> Vec<[f32; 3]> {
        let [first, last] = self.reach;
        let halves = match self.gap {
            Some([from, to, slant]) => vec![([first, 0.0], [from, slant]), ([to, slant], [last, 0.0])],
            None => vec![([first, 0.0], [last, 0.0])],
        };
        let mut out = Vec::new();
        for (start, end) in halves {
            // The two points across it at a share of the way from its start to its end.
            let across = |i: usize| {
                let t = i as f32 / PIECES as f32;
                self.ramp.sides.map(|side| {
                    let [a, b] = [start, end].map(|[at, slant]| (at + slant * side).clamp(first, last));
                    self.ramp.point(a + (b - a) * t, side)
                })
            };
            for i in 0..PIECES {
                let [[a, b], [c, d]] = [across(i), across(i + 1)];
                if [a, b, c, d].iter().all(|&p| outside(p) > OUTSIDE) {
                    continue;
                }
                let [a, b, c, d] = [a, b, c, d].map(|p| camera(p, self.ramp.at(p)));
                out.extend([a, b, c, c, b, d, a, c, b, c, d, b]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: [usize; 4] = [0, 0, 200, 200];
    const LINK: [[f32; 2]; 2] = [[100.0, 40.0], [100.0, 160.0]];

    /// Stairs down the middle from Z 0.55 to 0.6 (the floor's), 20 pixels a step of which `step` are painted.
    fn stairs(step: usize) -> Vec<u16> {
        let depth = |x: usize, y: usize| match (x, y) {
            (_, 0..45) => 0.55,
            (80..121, 45..160) if (y - 40) % 20 < step => 0.55 + ((y - 40) / 20 * 20 + 10) as f32 * 0.05 / 120.0,
            _ => 0.6,
        };
        (0..200 * 200).map(|i| (depth(i % 200, i / 200) * 65535.0) as u16).collect()
    }

    #[test]
    fn open_stairs_are_a_ramp_between_their_floors() {
        let depths = stairs(12);
        let ramp = find_in(&depths, RECT, LINK).unwrap();
        assert!((ramp.sides[0] + 20.0).abs() <= 2.0 && (ramp.sides[1] - 20.0).abs() <= 2.0, "{:?}", ramp.sides);
        let ramps = [ramp];
        for y in 45..155 {
            let p = [100.5, y as f32 + 0.5];
            let z = laid(&ramps, p, depths[y * 200 + 100] as f32 / 65535.0);
            let walked = 0.55 + (p[1] - 40.0) * 0.05 / 120.0;
            assert!((z - walked).abs() < 0.002, "{y}: {z} {walked}");
        }
        // Beside them, and what stands before them, stays. Also where they are narrower toward one end.
        let mut narrow = depths.clone();
        for y in 85..160 {
            narrow[y * 200 + 110..y * 200 + 121].fill((0.6 * 65535.0) as u16);
        }
        let narrow = find_in(&narrow, RECT, LINK).unwrap();
        assert!((narrow.sides[1] - narrow.sides[0] - 30.0).abs() <= 3.0, "{:?}", narrow.sides);
        assert_eq!(laid(&ramps, [140.5, 100.5], 0.6), 0.6);
        assert_eq!(laid(&ramps, [100.5, 100.5], 0.5), 0.5);
    }

    #[test]
    fn solid_stairs_and_level_links_stay_as_painted() {
        assert!(find_in(&stairs(20), RECT, LINK).is_none());
        assert!(find_in(&vec![39321; 200 * 200], RECT, LINK).is_none());
    }

    #[test]
    fn shadows_on_lower_floors_fade_out_toward_the_upper_one() {
        let mut ramp = find_in(&stairs(12), RECT, LINK).unwrap();
        let share = |r: &Ramp, y: f32| r.share([100.0, y], r.at([100.0, y]));
        assert!(share(&ramp, 41.0) < 0.01 && share(&ramp, 100.0) == 1.0 && share(&ramp, 159.0) == 1.0);
        assert_eq!(ramp.share([100.0, 100.0], 0.6), 0.0, "who walks below them");
        ramp.bridge = true;
        assert!(share(&ramp, 41.0) < 0.01 && share(&ramp, 100.0) == 1.0 && share(&ramp, 159.0) < 0.01);
    }

    #[test]
    fn a_bridge_sliding_out_leaves_its_gap_open() {
        let ramp = find_in(&stairs(12), RECT, LINK).unwrap();
        let mut bridge = Bridge { ramp, reach: [-5.0, 125.0], gap: None };
        let area = |b: &Bridge| {
            let t = b.triangles(|p, z| [p[0], p[1], z], |_| 0.0);
            t.chunks_exact(3).map(|t| ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0])).abs() / 4.0).sum::<f32>()
        };
        let whole = area(&bridge);
        bridge.gap = Some([40.0, 90.0, 0.2]);
        assert!((area(&bridge) / whole - 80.0 / 130.0).abs() < 0.01, "{} {whole}", area(&bridge));
        assert!(bridge.triangles(|p, z| [p[0], p[1], z], |_| 1000.0).is_empty());
    }
}
