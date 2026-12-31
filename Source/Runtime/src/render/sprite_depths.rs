//! sprite_depths.rs: the depths of the location's animated scenery (background sprites with a .spz)
//! as the picture it shows has them (`scenery-animation-depths`).
//!
//! **The original** (`background_sprite_draw_depths`) draws depth frame `picture % depth frames`.
//! The observatory's bridge has 30 pictures and the laboratory's train 68, each with two depth
//! frames (the first and the last picture's), so while they move their depths jump between the two at
//! every picture: the whole bridge is there, or nothing of it. The game only cuts the characters by
//! them; the port's shadows, mist and light fall on them, and showed the bridge flicker before it came.
//!
//! **Here** (Runtime/Light.md, "Animated scenery"):
//! - **While it moves** a pixel has the nearer of the two depths where the picture shows what moves
//!   there: where its colour isn't that of the end picture without it (`present`); of a bridge, whose halves
//!   slide out from its ends, what lies before the gap between them (`Ramp::slid_out`).
//! - **A bridge**, what moves along a walk link (the characters go straight from one end to the
//!   other), is made the ground they walk on (`Ramp`): its grating's holes, through which the depths are
//!   the floor's far below, are closed, and it is moved in depth so that its ends meet the ground they
//!   join. It is painted up to 0.026 deeper than the feet on it, as far as a lower floor, which a
//!   shadow does not reach.
//! - **The port's boards** that break under Ovitz have no depths of their own (boards.rs).

pub mod boards;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use bridge::Flow;
use bridge::camera::CAMERA;
use bridge::characters::{WALK_SQUARE, WalkLink, walk_links};
use bridge::location::BackgroundSprite;
use bridge::sprites::SpriteSet;

use crate::platform::mac::cursor::{Frame, guest_frame};
use crate::render::shadows::ramps::{self, Bridge};

/// Two colours this far apart (the sum of the three 8-bit channels' differences) are different: the
/// pictures are compressed, so what stands still differs a little from one to the next.
const DIFFERENT: i32 = 40;
/// How far around a pixel (each way) the others say whether what moves is there: the bridge's holes
/// show the floor, and part of it is as dark as what it covers.
const VOTES: i32 = 2;
/// A bridge's depths lie on a plane but for this much (Z units).
const FLAT: f32 = 0.01;
/// The gap between a bridge's halves is this wide (pixels) or closed: so little is as likely some part of the
/// plate that is like the floor.
const GAP: usize = 6;
/// The slants its edges are tried at: how far along the bridge they go for each pixel across it, up to
/// `SLANTS` steps of this either way.
const SLANT: f32 = 0.1;
const SLANTS: i32 = 20;
/// The share of a sprite's moving pixels that must lie on it, for a bridge.
const MOSTLY: f32 = 0.7;
/// Its ends lie no farther in depth from the ground they join than this (Z units).
const NEAR_GROUND: f32 = 0.05;
/// Holes up to twice this wide are closed (pixels).
const CLOSE: i32 = 2;
/// How much deeper than the ground a bridge is left, so it does not cut into the soles (Z units).
const UNDER_SOLES: f32 = 0.002;
/// How far outside the sprite a link's end may lie (map pixels).
const OUTSIDE: f32 = 48.0;

/// A sprite's depths for one of its pictures at one place.
type Key = (Option<SpriteSet>, Option<SpriteSet>, u32, [i32; 2]);
/// What was made for it: its depths, and the bridge it shows.
type Made = (Option<Arc<Frame>>, Option<Bridge>);
static MADE: LazyLock<Mutex<HashMap<Key, Made>>> = LazyLock::new(Default::default);
/// More than the pictures of a location's sprites with depths.
const MOST: usize = 256;

/// A location was loaded: its sprites, map and links are others.
pub fn background_loaded() {
    MADE.lock().unwrap_or_else(|e| e.into_inner()).clear();
    boards::background_loaded();
}

/// Replace hook on `background_sprite_draw_depths`: the frame `depths` gives, written as the game does.
pub fn draw(sprite: BackgroundSprite) -> Flow {
    if !crate::state().scenery_animation_depths || crate::render::original_look::drawing() || CAMERA.row_spans().get() != 0 {
        return Flow::RunOriginal;
    }
    if sprite.hidden().get() != 0 {
        return Flow::Done(());
    }
    let (Some(x), Some(y), Some(index)) = (sprite.x().get(), sprite.y().get(), sprite.frame().get()) else { return Flow::RunOriginal };
    let at = [x.get(), y.get()];
    let (Some(frame), Some(target)) = (depths(sprite.sprites().get(), sprite.depth_sprites().get(), index.get(), at), CAMERA.target().get()) else { return Flow::RunOriginal };
    let c = CAMERA;
    let (dx, dy) = (at[0] - c.x().get(), at[1] - c.y().get());
    let (left, right) = (dx.max(c.clip_left().get()), (dx + frame.width as i32 - 1).min(c.clip_right().get()));
    let (top, bottom) = (dy.max(c.clip_top().get()), (dy + frame.height as i32 - 1).min(c.clip_bottom().get()));
    if left > right {
        return Flow::Done(());
    }
    for row in top..=bottom {
        let from = (row - dy) as usize * frame.width + (left - dx) as usize;
        let count = (right - left + 1) as usize;
        target.bytes(row * c.pitch().get() as i32).offset(left).with_slice(count, |to| {
            for (to, z) in to.iter_mut().zip(&frame.pixels[from..from + count]) {
                if let Some(z) = z {
                    *to = *z;
                }
            }
        });
    }
    Flow::Done(())
}

/// The depths of picture `index` of a sprite with its corner at map point `at`: its depths' set's frame, or
/// one made from its first and last (`scenery-animation-depths`) where it has fewer than pictures. None if it has none.
pub fn depths(pictures: Option<SpriteSet>, depths: Option<SpriteSet>, index: u32, at: [i32; 2]) -> Option<Arc<Frame>> {
    let key = (pictures, depths, index, at);
    let known = || MADE.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned();
    if pictures.is_some_and(|set| boards::are(set, at)) {
        return known().unwrap_or_else(|| keep(key, (boards::depths(index).map(Arc::new), None))).0;
    }
    let depths = depths?;
    let count = depths.frame_count().get();
    let game = || guest_frame(depths, index.checked_rem(count)?);
    let Some(set) = pictures.filter(|p| crate::state().scenery_animation_depths && count > 1 && count < p.frame_count().get()) else { return game() };
    if let Some(made) = known() {
        return made.0;
    }
    let started = std::time::Instant::now();
    let last = set.frame_count().get() - 1;
    let ends = (|| {
        let ends = [guest_frame(depths, 0)?, guest_frame(depths, count - 1)?];
        let pictures = [guest_frame(set, 0)?, guest_frame(set, last)?];
        let shown = guest_frame(set, index)?;
        let size = |f: &Frame| (f.width, f.height);
        let same = ends.iter().chain(&pictures).all(|f| size(f) == size(&shown));
        same.then_some((ends, pictures, shown))
    })();
    let made = match ends {
        Some((ends, pictures, shown)) => {
            let ramp = Ramp::find(&ends, at);
            if crate::state().log_shadow {
                eprintln!("gorky17: sprite depths: picture {index} of {} at {at:?}, bridge {}, made in {:.1} ms", last + 1, ramp.is_some(), started.elapsed().as_secs_f32() * 1000.0);
            }
            let (frame, gap) = at_picture(&ends, &pictures, &shown, ramp.as_ref());
            if crate::state().log_shadow && let Some(gap) = gap {
                eprintln!("gorky17: sprite depths: picture {index}: the bridge's gap (from, to, slant) {gap:?}");
            }
            (Some(Arc::new(frame)), ramp.zip(gap).map(|(r, gap)| r.bridge(at, gap)))
        }
        None => (game(), None),
    };
    keep(key, made).0
}

/// `made`, kept for `key`.
fn keep(key: Key, made: Made) -> Made {
    let mut all = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() >= MOST {
        all.clear();
    }
    all.insert(key, made.clone());
    made
}

/// The bridges the background sprites show now (`scenery-animation-depths`), for their shadows.
pub fn bridges() -> Vec<Bridge> {
    if !crate::state().scenery_animation_depths {
        return Vec::new();
    }
    let shown = crate::render::background_plane::sprites().filter(|s| s.hidden().get() == 0).filter_map(|s| {
        let at = [s.x().get()?.get(), s.y().get()?.get()];
        let key = (s.sprites().get(), Some(s.depth_sprites().get()?), s.frame().get()?.get(), at);
        depths(key.0, key.1, key.2, key.3);
        MADE.lock().unwrap_or_else(|e| e.into_inner()).get(&key)?.1.clone()
    });
    shown.collect()
}

/// A pixel's depth, the farthest where the frame has none (the map's then).
fn depth(p: Option<u16>) -> u16 {
    p.unwrap_or(u16::MAX)
}

/// The gap between a bridge's halves (`Bridge::gap`), none when it is whole.
type Gap = Option<[f32; 3]>;

/// The depths of the picture `shown` between a sprite's first and last (`pictures`, their depths `ends`),
/// and of a bridge (`ramp`), the gap in it.
fn at_picture(ends: &[Arc<Frame>; 2], pictures: &[Arc<Frame>; 2], shown: &Frame, ramp: Option<&Ramp>) -> (Frame, Option<Gap>) {
    let (w, h) = (shown.width as i32, shown.height as i32);
    // For each pixel whose two depths differ, whether what moves shows there.
    let shows: Vec<Option<bool>> = (0..shown.pixels.len())
        .map(|i| {
            let (a, b) = (depth(ends[0].pixels[i]), depth(ends[1].pixels[i]));
            (a != b).then(|| different(shown.pixels[i], pictures[(a < b) as usize].pixels[i]))
        })
        .collect();
    let end = [0, 1].map(|k| shown.pixels == pictures[k].pixels);
    let present = |x: i32, y: i32| mostly(&shows, x, y, w, h);
    let moving = !end[0] && !end[1];
    // Folded away it has a gap, too: the ends of its halves still stick out.
    let gap = ramp.map(|r| {
        let bare = |i: usize| shows[i] == Some(false) && different(pictures[0].pixels[i], pictures[1].pixels[i]);
        if end[r.with] { None } else { r.gap(bare) }
    });
    let out = ramp.zip(gap).filter(|_| moving).map(|(r, gap)| r.slid_out(gap));
    let pixels = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let i = (y * w + x) as usize;
            let (a, b) = (ends[0].pixels[i], ends[1].pixels[i]);
            let on_ramp = ramp.and_then(|r| r.depths[i].map(|z| (z, r.with)));
            if on_ramp.is_none() && a == b {
                return a;
            }
            let (near, far) = if depth(a) <= depth(b) { (a, b) } else { (b, a) };
            // The first and last pictures' depths are the game's own.
            let there = match (end, on_ramp) {
                ([true, _], Some((_, with))) => with == 0,
                ([_, true], Some((_, with))) => with == 1,
                ([true, _], None) => return a,
                ([_, true], None) => return b,
                (_, Some(_)) => out.as_ref().is_some_and(|out| out[i]),
                _ => present(x, y),
            };
            match (there, on_ramp) {
                (true, Some((z, _))) => Some(z),
                (true, None) => near,
                (false, _) => far,
            }
        })
        .collect();
    (Frame { width: shown.width, height: shown.height, pixels }, gap)
}

/// Whether at least half of the votes around a pixel (`VOTES` each way) say yes.
fn mostly(votes: &[Option<bool>], x: i32, y: i32, w: i32, h: i32) -> bool {
    let (mut yes, mut of) = (0, 0);
    for v in (y - VOTES).max(0)..=(y + VOTES).min(h - 1) {
        for u in (x - VOTES).max(0)..=(x + VOTES).min(w - 1) {
            if let Some(vote) = votes[(v * w + u) as usize] {
                yes += vote as i32;
                of += 1;
            }
        }
    }
    2 * yes >= of
}

/// Whether two of a sprite's pixels (565, or none) show different things.
fn different(a: Option<u16>, b: Option<u16>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            let part = |p: u16| [(p >> 11 & 31) as i32 * 8, (p >> 5 & 63) as i32 * 4, (p & 31) as i32 * 8];
            part(a).iter().zip(part(b)).map(|(a, b)| (a - b).abs()).sum::<i32>() > DIFFERENT
        }
        (a, b) => a.is_some() != b.is_some(),
    }
}

/// A bridge: what moves in a sprite, where it lies along a walk link.
struct Ramp {
    /// Its depths as the ground the characters walk on it, none beside it.
    depths: Vec<Option<u16>>,
    /// Which of the two ends has it: 0 the first picture, 1 the last.
    with: usize,
    /// Each pixel's place along it from its first end and across it (pixels).
    places: Vec<[f32; 2]>,
    /// The same as a slope along the link, in the sprite's pixels.
    slope: ramps::Ramp,
}

impl Ramp {
    /// It as a caster of shadows, with its sprite at map point `at` and that gap in it.
    fn bridge(&self, at: [i32; 2], gap: Gap) -> Bridge {
        let at = at.map(|v| v as f32);
        let mut slope = self.slope.clone();
        slope.from = [slope.from[0] + at[0], slope.from[1] + at[1]];
        slope.plane.z -= slope.plane.x * at[0] + slope.plane.y * at[1];
        // Its middle nine tenths and more: a few pixels past its edges are other scenery's.
        let range = |k: usize| {
            let mut all: Vec<f32> = self.places.iter().zip(&self.depths).filter(|(_, z)| z.is_some()).map(|(p, _)| p[k]).collect();
            all.sort_by(f32::total_cmp);
            let last = all.len().saturating_sub(1);
            [all.get(last / 200), all.get(last - last / 200)].map(|v| v.copied().unwrap_or_default())
        };
        slope.sides = range(1);
        Bridge { ramp: slope, reach: range(0), gap }
    }

    /// Where the gap is until its halves have slid out from its ends, given which pixels are `bare`: like the end
    /// picture without it, and unlike the one with it (the ends of its halves that always stick out look alike in
    /// both). Pixel by pixel that says little: its plate is here and there like the floor behind it, and its
    /// painted shadow runs ahead of it as unlike the floor as itself. But both halves end in straight lines across
    /// it, at one slant: so the gap is the band across it, at any slant, with the most bare pixels against the others.
    fn gap(&self, bare: impl Fn(usize) -> bool) -> Gap {
        let seen: Vec<([f32; 2], i32)> =
            (0..self.places.len()).filter(|&i| self.depths[i].is_some()).map(|i| (self.places[i], if bare(i) { 1 } else { -1 })).collect();
        let (mut most, mut found) = (0, None);
        for step in -SLANTS..=SLANTS {
            let slant = step as f32 * SLANT;
            let along = |p: &[f32; 2]| (p[0] - slant * p[1]).floor() as i32;
            let Some((first, last)) = seen.iter().map(|(p, _)| along(p)).fold(None, |r, a| Some(r.map_or((a, a), |(b, c): (i32, i32)| (b.min(a), c.max(a))))) else { break };
            let mut rows = vec![0; (last - first + 1) as usize];
            for (p, like) in &seen {
                rows[(along(p) - first) as usize] += like;
            }
            let (sum, from, to) = most_in_a_row(&rows);
            if sum > most {
                (most, found) = (sum, Some((slant, first + from as i32, first + to as i32)).filter(|_| to - from >= GAP));
            }
        }
        found.map(|(slant, from, to)| [from as f32, to as f32, slant])
    }

    /// Which of its pixels are there with that gap.
    fn slid_out(&self, gap: Gap) -> Vec<bool> {
        let there = |p: &[f32; 2]| {
            gap.is_none_or(|[from, to, slant]| {
                let at = (p[0] - slant * p[1]).floor();
                at < from || at >= to
            })
        };
        self.places.iter().zip(&self.depths).map(|(p, z)| z.is_some() && there(p)).collect()
    }

    /// The bridge of a sprite (`ends`: its first and last pictures' depths) at map point `at`, if it is one.
    fn find(ends: &[Arc<Frame>; 2], at: [i32; 2]) -> Option<Ramp> {
        let square = WALK_SQUARE.get();
        let links = walk_links().map(WalkLink::ends).map(|(a, b)| [a, b].map(|(x, y)| [(x * square + square / 2) as f32, (y * square + square / 2) as f32]));
        for link in links {
            let ground = link.map(ground_at);
            let link = link.map(|p| [p[0] - at[0] as f32, p[1] - at[1] as f32]);
            if let [Some(a), Some(b)] = ground
                && let Some(ramp) = Ramp::along(ends, link, [a, b])
            {
                return Some(ramp);
            }
        }
        None
    }

    /// The same for one link: its ends in the sprite's pixels and the ground's Z there (0..1).
    fn along(ends: &[Arc<Frame>; 2], link: [[f32; 2]; 2], ground: [f32; 2]) -> Option<Ramp> {
        let (w, h) = (ends[0].width, ends[0].height);
        let way = [link[1][0] - link[0][0], link[1][1] - link[0][1]];
        let length = way[0].hypot(way[1]);
        let inside = |p: [f32; 2]| p[0] > -OUTSIDE && p[1] > -OUTSIDE && p[0] < w as f32 + OUTSIDE && p[1] < h as f32 + OUTSIDE;
        if !link.into_iter().all(inside) || length < 1.0 {
            return None;
        }
        let place = |i: usize| [(i % w) as f32 + 0.5, (i / w) as f32 + 0.5];
        let aside = |p: [f32; 2]| ((p[0] - link[0][0]) * way[1] - (p[1] - link[0][1]) * way[0]).abs() / length;
        let along = |p: [f32; 2]| (((p[0] - link[0][0]) * way[0] + (p[1] - link[0][1]) * way[1]) / (length * length)).clamp(0.0, 1.0);
        // The end with more of its pixels nearer has it.
        let nearer = |k: usize| move |i: &usize| depth(ends[k].pixels[*i]) < depth(ends[1 - k].pixels[*i]);
        let counts = [0, 1].map(|k| (0..w * h).filter(nearer(k)).count());
        let with = (counts[1] > counts[0]) as usize;
        let z = |i: usize| depth(ends[with].pixels[i]) as f32 / 65535.0;
        let moving: Vec<([f32; 2], f32)> = (0..w * h).filter(nearer(with)).map(|i| (place(i), z(i))).collect();
        // It lies on a plane: found from all of it, then from what lies near.
        let mut plane = fit(&moving)?;
        let mut on: Vec<([f32; 2], f32)> = Vec::new();
        for _ in 0..4 {
            on = moving.iter().copied().filter(|&(p, z)| (z - plane.at(p)).abs() < FLAT).collect();
            plane = fit(&on)?;
        }
        if (on.len() as f32) < MOSTLY * moving.len() as f32 {
            return None;
        }
        let shift = [0, 1].map(|k| ground[k] - plane.at(link[k]) + UNDER_SOLES);
        if shift.iter().any(|s| s.abs() > NEAR_GROUND) {
            return None;
        }
        let mut wide: Vec<f32> = on.iter().map(|&(p, _)| aside(p)).collect();
        wide.sort_by(f32::total_cmp);
        // Its sides are straight but for a few pixels of other scenery.
        let wide = wide[wide.len() * 98 / 100] + 1.0;
        if wide > length / 2.0 {
            return None;
        }
        let painted: Vec<bool> = (0..w * h).map(|i| aside(place(i)) <= wide && (z(i) - plane.at(place(i))).abs() < FLAT).collect();
        let whole = closed(&painted, w as i32, h as i32);
        let level = [ground[0].min(ground[1]), ground[0].max(ground[1])].map(|z| z + UNDER_SOLES);
        let depths = (0..w * h)
            .map(|i| {
                let p = place(i);
                let t = along(p);
                let z = if painted[i] { z(i) } else { plane.at(p) } + shift[0] + (shift[1] - shift[0]) * t;
                // Past the link's ends it goes on level: rising on, it would cut into who stands there.
                whole[i].then_some((z.clamp(level[0], level[1]) * 65535.0) as u16)
            })
            .collect();
        let places = (0..w * h)
            .map(|i| {
                let p = [place(i)[0] - link[0][0], place(i)[1] - link[0][1]];
                [(p[0] * way[0] + p[1] * way[1]) / length, (p[0] * way[1] - p[1] * way[0]) / length]
            })
            .collect();
        let way = way.map(|v| v / length);
        let slope = ramps::Ramp { from: link[0], way, length, sides: [-wide, wide], plane: plane.moved(link[0], way, length, shift), ends: ground.map(|z| z + UNDER_SOLES), bridge: true };
        Some(Ramp { depths, with, places, slope })
    }
}

/// The stretch of `values` with the largest sum: that, its start and its end (exclusive).
fn most_in_a_row(values: &[i32]) -> (i32, usize, usize) {
    let (mut best, mut sum, mut from) = ((0, 0, 0), 0, 0);
    for (i, v) in values.iter().enumerate() {
        if sum <= 0 {
            (sum, from) = (0, i);
        }
        sum += v;
        if sum > best.0 {
            best = (sum, from, i + 1);
        }
    }
    best
}

/// The map's Z (0..1) at a map point: the ground's where a link ends.
fn ground_at(p: [f32; 2]) -> Option<f32> {
    let (w, h) = (CAMERA.map_width().get(), CAMERA.map_height().get());
    if p[0] < 0.0 || p[1] < 0.0 || p[0] >= w as f32 || p[1] >= h as f32 {
        return None;
    }
    let (x, y) = (p[0] as usize, p[1] as usize);
    let (_, depths) = crate::render::background_plane::map_part([x, y, x + 1, y + 1]);
    depths.first().filter(|&&z| z != u16::MAX).map(|&z| z as f32 / 65535.0)
}

/// Z = `x` · x + `y` · y + `z`.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Plane {
    /// Moved in depth by `by[0]` at `from`, by `by[1]` `length` farther in direction `way`, and evenly between.
    pub fn moved(self, from: [f32; 2], way: [f32; 2], length: f32, by: [f32; 2]) -> Plane {
        let more = (by[1] - by[0]) / length;
        Plane { x: self.x + more * way[0], y: self.y + more * way[1], z: self.z + by[0] - more * (from[0] * way[0] + from[1] * way[1]) }
    }

    pub fn at(&self, p: [f32; 2]) -> f32 {
        self.x * p[0] + self.y * p[1] + self.z
    }
}

/// The plane through points (least squares).
pub fn fit(points: &[([f32; 2], f32)]) -> Option<Plane> {
    let n = points.len() as f64;
    if n < 100.0 {
        return None;
    }
    let mean = |f: fn(&([f32; 2], f32)) -> f32| points.iter().map(|p| f(p) as f64).sum::<f64>() / n;
    let (mx, my, mz) = (mean(|p| p.0[0]), mean(|p| p.0[1]), mean(|p| p.1));
    let (mut xx, mut xy, mut yy, mut xz, mut yz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for &([x, y], z) in points {
        let (x, y, z) = (x as f64 - mx, y as f64 - my, z as f64 - mz);
        xx += x * x;
        xy += x * y;
        yy += y * y;
        xz += x * z;
        yz += y * z;
    }
    let det = xx * yy - xy * xy;
    if det < 1.0 {
        return None;
    }
    let (x, y) = ((xz * yy - yz * xy) / det, (yz * xx - xz * xy) / det);
    Some(Plane { x: x as f32, y: y as f32, z: (mz - x * mx - y * my) as f32 })
}

/// A shape with its holes up to 2 × `CLOSE` pixels wide closed: grown by that, then shrunk by it.
fn closed(shape: &[bool], w: i32, h: i32) -> Vec<bool> {
    let around = |from: &[bool], want: bool| -> Vec<bool> {
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| {
                ((y - CLOSE).max(0)..=(y + CLOSE).min(h - 1)).any(|v| ((x - CLOSE).max(0)..=(x + CLOSE).min(w - 1)).any(|u| from[(v * w + u) as usize] == want))
            })
            .collect()
    };
    let grown = around(shape, true);
    around(&grown, false).into_iter().map(|out| !out).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 120;
    const H: usize = 30;

    fn frame(f: impl Fn(usize, usize) -> u16) -> Arc<Frame> {
        Arc::new(Frame { width: W, height: H, pixels: (0..W * H).map(|i| Some(f(i % W, i / W))).collect() })
    }

    /// A bridge across the middle rows, every fourth pixel a hole, over a floor at Z 60000.
    fn bridge() -> ([Arc<Frame>; 2], [Arc<Frame>; 2]) {
        let there = |x: usize, y: usize| (9..21).contains(&y) && (x + 2 * y) % 4 != 0;
        let depths = [frame(|_, _| 60000), frame(move |x, y| if there(x, y) { 50000 + 25 * x as u16 } else { 60000 })];
        let pictures = [frame(|_, _| 0xffff), frame(move |x, y| if there(x, y) { 0 } else { 0xffff })];
        (depths, pictures)
    }

    const LINK: [[f32; 2]; 2] = [[0.0, 15.0], [W as f32, 15.0]];

    #[test]
    fn a_bridge_meets_the_ground_at_both_ends_without_holes() {
        let (depths, pictures) = bridge();
        let ground = [49000.0 / 65535.0, 52000.0 / 65535.0];
        let ramp = Ramp::along(&depths, LINK, ground).unwrap();
        assert_eq!(ramp.with, 1);
        let (last, gap) = at_picture(&depths, &pictures, &pictures[1], Some(&ramp));
        assert_eq!(gap, Some(None));
        for x in 2..W - 2 {
            let z = last.pixels[15 * W + x].unwrap() as f32 / 65535.0;
            let ground = ground[0] + (ground[1] - ground[0]) * x as f32 / W as f32;
            assert!((z - ground - UNDER_SOLES).abs() < 0.002, "{x}: {z} {ground}");
        }
        assert_eq!(last.pixels[2 * W + 30], Some(60000));
        // Folded away, nothing of it: all of it is the gap.
        let (away, gap) = at_picture(&depths, &pictures, &pictures[0], Some(&ramp));
        assert!(away.pixels.iter().all(|&z| z == Some(60000)));
        let [from, to, _] = gap.unwrap().unwrap();
        assert!(from < 3.0 && to > W as f32 - 3.0, "{from} {to}");
        // As a caster it lies where its pixels do.
        let cast = ramp.bridge([1000, 500], None);
        for x in 2..W - 2 {
            let z = last.pixels[15 * W + x].unwrap() as f32 / 65535.0;
            assert!((cast.ramp.at([x as f32 + 1000.5, 515.5]) - z).abs() < 0.001, "{x}");
        }
    }

    #[test]
    fn a_moving_bridges_halves_end_where_their_picture_does() {
        let (depths, pictures) = bridge();
        let ramp = Ramp::along(&depths, LINK, [0.75, 0.8]).unwrap();
        // One half up to 40, with a patch like the floor in it; the other from 90; a shadow at 60 to 66 on
        // one side of the bridge.
        let shown = frame(|x, y| match x {
            20..26 if y < 14 => 0xffff,
            0..40 | 90.. => pictures[1].pixels[y * W + x].unwrap(),
            60..66 if y > 16 => 0x8410,
            _ => 0xffff,
        });
        let (z, gap) = at_picture(&depths, &pictures, &shown, Some(&ramp));
        let [from, to, _] = gap.unwrap().unwrap();
        assert!((from - 40.0).abs() < 3.0 && (to - 90.0).abs() < 3.0, "{from} {to}");
        for y in 10..20 {
            let there: Vec<usize> = (2..W - 2).filter(|x| z.pixels[y * W + x].unwrap() < 60000).collect();
            assert!((2..38).chain(92..W - 2).all(|x| there.contains(&x)), "{y}: {there:?}");
            assert!((42..88).all(|x| !there.contains(&x)), "{y}: {there:?}");
        }
    }

    #[test]
    fn a_folded_bridges_halves_reach_as_far_as_they_stick_out() {
        // The half at its far end sticks out to 100, also in the picture without the bridge.
        let (depths, [_, whole]) = bridge();
        let folded = frame(|x, y| if x >= 100 { whole.pixels[y * W + x].unwrap() } else { 0xffff });
        let pictures = [folded.clone(), whole.clone()];
        let ramp = Ramp::along(&depths, LINK, [0.75, 0.8]).unwrap();
        let gap = |out: usize| {
            let shown = frame(|x, y| if x < out { whole.pixels[y * W + x] } else { folded.pixels[y * W + x] }.unwrap());
            at_picture(&depths, &pictures, &shown, Some(&ramp)).1.unwrap()
        };
        for out in [0, 10, 40, 85] {
            let [from, to, _] = gap(out).unwrap();
            assert!((from - out as f32).abs() < 3.0 && (to - 100.0).abs() < 3.0, "{out}: {from} {to}");
        }
        // Closed but for less than can be told: whole, not open where its end sticks out.
        assert_eq!(gap(97), None);
    }

    #[test]
    fn what_is_no_plane_along_the_link_is_no_bridge() {
        let depths = [frame(|_, _| 60000), frame(|x, y| if (5..25).contains(&y) { 30000 + ((x * 7919 + y * 104729) % 20000) as u16 } else { 60000 })];
        assert!(Ramp::along(&depths, LINK, [0.75, 0.8]).is_none());
    }
}
