//! The game's depth picture of a map with its surfaces moved to where the painting has them, by up to `UNSURE` pixels.
//!
//! The depths are a rough hull of the scenery, which often reaches over what lies beside it: a strip of floor along a railing
//! has the railing's depth. By its colours alone it can't be told from the floor seen through the railing's holes, which has that depth too.
//! But nothing parts it from the open floor, and the rail parts it from the rest of the railing. So each pixel takes the surface whose
//! middle is nearest by way of the colours, where an edge between them is a long way. Where the colours tell nothing, the surfaces
//! meet where they did.

use super::scenery_depths::{around, SURFACE};

/// So far inside its surface a pixel is sure of it: as far as an edge can move.
const UNSURE: u8 = 8;
/// An edge between colours is as far as so many pixels.
const PARTS: f32 = 20.0;
/// How much farther a pixel starts that isn't in the middle: held by an edge between it and the other surface, not over even colours.
const DOUBT: f32 = 12.0;
/// Colours (their square roots, 0..1) this little apart are the same surface's grain, and by `EDGE` more they part two.
const GRAIN: f32 = 0.04;
const EDGE: f32 = 0.08;
/// Gaps of up to twice as many pixels don't part what is around them.
const GAP: usize = 2;
/// The pixels around whose edges tell whether a surface moved, how much of an edge there has to be at the new place, and
/// how much there may be at the old one.
const ABOUT: usize = 9;
const SURE: [f32; 2] = [0.55, 0.3];
/// How far behind a moved edge its colour is followed, in pixels, edges counted as above.
const RIM: f32 = 10.0;
/// How often it goes over the picture, each time down and up again.
const ROUNDS: usize = 2;
/// The rows done at a time, each with `BESIDE` more on both sides: more than a depth moves.
const ROWS: usize = 128;
const BESIDE: usize = 32;

/// `depths`, in rows of `w`, of the picture `colours` (0xAARRGGBB).
pub fn moved(depths: &[u16], colours: &[u32], w: usize) -> Vec<u16> {
    let h = depths.len() / w.max(1);
    if h == 0 || colours.len() != depths.len() {
        return depths.to_vec();
    }
    let mut out = vec![0; depths.len()];
    let bands = std::sync::Mutex::new(out.chunks_mut(ROWS * w).enumerate());
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let Some((band, rows)) = bands.lock().unwrap_or_else(|e| e.into_inner()).next() else { break };
                let (from, to) = ((band * ROWS).saturating_sub(BESIDE), ((band + 1) * ROWS + BESIDE).min(h));
                let grown = grown(&depths[from * w..to * w], &colours[from * w..to * w], w);
                rows.copy_from_slice(&grown[(band * ROWS - from) * w..][..rows.len()]);
            });
        }
    });
    out
}

fn across(a: u16, b: u16) -> bool {
    a.abs_diff(b) > SURFACE
}

fn grown(depths: &[u16], colours: &[u32], w: usize) -> Vec<u16> {
    let filled = closed(depths, w);
    let inside = inside(&filled, w);
    let widest = widest(&filled, &inside, w);
    // How far each pixel is from the middle of the surface it has now, by way of the colours. All middles start as far from
    // their surface's edge: so over even colours two surfaces meet where they did.
    let mut far: Vec<f32> = (0..depths.len()).map(|i| UNSURE.saturating_sub(inside[i]) as f32 + if inside[i] < widest[i] { DOUBT } else { 0.0 }).collect();
    let mut z = filled.clone();
    let root: [f32; 256] = std::array::from_fn(|v| (v as f32 / 255.0 + 0.02).sqrt());
    let colour = |i: usize| [16, 8, 0].map(|shift| root[(colours[i] >> shift & 255) as usize]);
    let between = |a: usize, b: usize| {
        let (a, b) = (colour(a), colour(b));
        let apart = (0..3).map(|k| (a[k] - b[k]) * (a[k] - b[k])).sum::<f32>().sqrt();
        PARTS * ((apart - GRAIN).max(0.0) / EDGE).min(1.0)
    };
    let h = depths.len() / w;
    let mut visit = |x: usize, y: usize, back: bool| {
        let i = y * w + x;
        if inside[i] > UNSURE {
            return;
        }
        let (left, right) = (x > 0, x + 1 < w);
        let beside = if back {
            let down = y + 1 < h;
            [right.then_some(i + 1), down.then_some(i + w), (down && left).then(|| i + w - 1), (down && right).then_some(i + w + 1)]
        } else {
            let up = y > 0;
            [left.then(|| i - 1), up.then(|| i - w), (up && left).then(|| i - w - 1), (up && right).then(|| i + 1 - w)]
        };
        for (n, j) in beside.into_iter().enumerate() {
            let Some(j) = j else { continue };
            let least = far[j] + if n < 2 { 1.0 } else { 1.4 };
            if least >= far[i] {
                continue;
            }
            let comes = least + between(i, j);
            if comes < far[i] {
                far[i] = comes;
                z[i] = if across(filled[i], z[j]) { z[j] } else { filled[i] };
            }
        }
    };
    for _ in 0..ROUNDS {
        for y in 0..h {
            (0..w).for_each(|x| visit(x, y, false));
            (0..w).rev().for_each(|x| visit(x, y, true));
        }
        for y in (0..h).rev() {
            (0..w).rev().for_each(|x| visit(x, y, true));
            (0..w).for_each(|x| visit(x, y, false));
        }
    }
    // Where an edge moved in, the hull's holes are shifted as well, and may lie on what makes the edge now: its colour tells how far that reaches.
    let moved = surely_moved(&filled, &z, w, between);
    let mut rim: Vec<(usize, f32)> = Vec::new();
    let mut along = vec![RIM; z.len()];
    for i in 0..z.len() {
        if !moved[i] && neighbours(i, w, h).any(|j| moved[j] && filled[j] < z[j] && !across(filled[i], filled[j])) {
            along[i] = 0.0;
            rim.push((i, 0.0));
        }
    }
    while let Some((i, far)) = rim.pop() {
        if far > along[i] {
            continue;
        }
        for j in neighbours(i, w, h) {
            // No edge is a single pixel wide.
            let comes = far + 1.0 + if far > 0.0 { between(i, j) } else { 0.0 };
            if !moved[j] && comes < along[j] && !across(filled[i], filled[j]) {
                along[j] = comes;
                rim.push((j, comes));
            }
        }
    }
    (0..z.len()).map(|i| if moved[i] { z[i] } else if along[i] < RIM { filled[i] } else { depths[i] }).collect()
}

/// Where the surfaces `to` differ from those `from`, and the colours have an edge where they part now and hardly one where they did, all in
/// all within `ABOUT` pixels. Among beams, planks and rubble there are edges everywhere, and the hull knows better.
fn surely_moved(from: &[u16], to: &[u16], w: usize, between: impl Fn(usize, usize) -> f32) -> Vec<bool> {
    let h = from.len() / w;
    let is_moved = |i: usize| across(from[i], to[i]);
    // Each place's edges' sum and number: where they part now less where they did.
    let mut now = vec![[0f32; 2]; from.len()];
    let mut before = now.clone();
    for i in (0..from.len()).filter(|i| is_moved(*i)) {
        for j in neighbours(i, w, h).filter(|j| !is_moved(*j)) {
            // An edge is seldom sharp: also to the pixel after.
            let after = (2 * j).checked_sub(i).filter(|k| *k < from.len()).map_or(0.0, |k| between(i, k));
            let edge = between(i, j).max(after);
            let sums = if across(to[i], to[j]) { &mut now[i] } else { &mut before[i] };
            *sums = [sums[0] + edge, sums[1] + 1.0];
        }
    }
    let (now, before) = (sums_about(&now, w), sums_about(&before, w));
    let mean = |[sum, count]: [f32; 2]| sum / count.max(1.0);
    (0..from.len()).map(|i| is_moved(i) && mean(now[i]) > SURE[0] * PARTS && mean(before[i]) < SURE[1] * PARTS).collect()
}

/// For each place the sum of those within `ABOUT` across and down.
fn sums_about(of: &[[f32; 2]], w: usize) -> Vec<[f32; 2]> {
    let along = |of: &[[f32; 2]], length: usize, step: usize, starts: &mut dyn Iterator<Item = usize>| {
        let mut out = vec![[0f32; 2]; of.len()];
        for start in starts {
            let at = |k: usize| start + k * step;
            let mut sum = [0f32; 2];
            for k in 0..length + ABOUT {
                if k < length {
                    let v = of[at(k)];
                    sum = [sum[0] + v[0], sum[1] + v[1]];
                }
                if k > 2 * ABOUT {
                    let v = of[at(k - 2 * ABOUT - 1)];
                    sum = [sum[0] - v[0], sum[1] - v[1]];
                }
                if k >= ABOUT {
                    out[at(k - ABOUT)] = sum;
                }
            }
        }
        out
    };
    let h = of.len() / w;
    let rows = along(of, w, 1, &mut (0..h).map(|y| y * w));
    along(&rows, h, w, &mut (0..w))
}

fn neighbours(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    [(x > 0).then(|| i - 1), (x + 1 < w).then_some(i + 1), (y > 0).then(|| i - w), (y + 1 < h).then_some(i + w)].into_iter().flatten()
}

/// The depths with the gaps in what is nearer filled, up to twice `GAP` wide.
fn closed(depths: &[u16], w: usize) -> Vec<u16> {
    let nearest = around(depths, w, GAP, u16::min);
    let mut out = around(&nearest, w, GAP, u16::max);
    out.iter_mut().zip(depths).filter(|(o, d)| !across(**o, **d)).for_each(|(o, d)| *o = *d);
    out
}

/// For each pixel how far inside its surface it lies: 1 beside an edge, up to `UNSURE` + 1.
fn inside(depths: &[u16], w: usize) -> Vec<u8> {
    let mut out = vec![UNSURE + 1; depths.len()];
    for i in 0..depths.len() {
        for j in [(i % w + 1 < w).then_some(i + 1), (i + w < depths.len()).then_some(i + w)].into_iter().flatten() {
            if across(depths[i], depths[j]) {
                (out[i], out[j]) = (1, 1);
            }
        }
    }
    spread(&mut out, w, |out, i, j| out[i] = out[i].min(out[j] + 1));
    out
}

/// For each pixel how far inside the widest part of its surface within reach lies, up to `UNSURE`.
fn widest(depths: &[u16], inside: &[u8], w: usize) -> Vec<u8> {
    let mut out: Vec<u8> = inside.iter().map(|i| (*i).min(UNSURE)).collect();
    spread(&mut out, w, |out, i, j| {
        if out[j] > out[i] && !across(depths[i], depths[j]) {
            out[i] = out[j];
        }
    });
    out
}

/// Calls `take` for each pixel with the ones beside and above it, then for each with the ones beside and below it, from the end.
fn spread(out: &mut [u8], w: usize, mut take: impl FnMut(&mut [u8], usize, usize)) {
    for i in 0..out.len() {
        if i % w > 0 {
            take(out, i, i - 1);
        }
        if i >= w {
            take(out, i, i - w);
        }
    }
    for i in (0..out.len()).rev() {
        if i % w + 1 < w {
            take(out, i, i + 1);
        }
        if i + w < out.len() {
            take(out, i, i + w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 60;
    const NEAR: u16 = 30000;
    const FAR: u16 = 40000;

    fn map(near: impl Fn(usize) -> bool, colour: impl Fn(usize) -> u32) -> (Vec<u16>, Vec<u32>) {
        (0..W * 40).map(|i| (if near(i % W) { NEAR } else { FAR }, colour(i % W))).unzip()
    }

    #[test]
    fn a_hull_over_the_floor_ends_at_the_painted_edge() {
        let (depths, colours) = map(|x| x < 30, |x| if x < 26 { 0xff40_5058 } else { 0xffa0_8050 });
        assert!(moved(&depths, &colours, W).iter().enumerate().all(|(i, z)| *z == if i % W < 26 { NEAR } else { FAR }));
    }

    #[test]
    fn an_edge_stays_where_the_colours_tell_nothing() {
        let (depths, _) = map(|x| x < 30, |_| 0);
        assert_eq!(moved(&depths, &vec![0xffa0_8050; depths.len()], W), depths);
        // Nor does it leave an edge for another.
        let (_, colours) = map(|_| true, |x| [0xff40_5058, 0xff90_3020, 0xffa0_8050][(x >= 26) as usize + (x >= 30) as usize]);
        assert_eq!(moved(&depths, &colours, W), depths);
    }

    #[test]
    fn a_rail_the_hull_has_beside_itself_is_not_seen_through() {
        // The rail is 23 to 26; the hull has it at 27 to 29, and a hole on it.
        let (depths, colours) = map(|x| x < 23 || (27..30).contains(&x), |x| if x < 18 || (23..27).contains(&x) { 0xff40_5058 } else { 0xffa0_8050 });
        for row in moved(&depths, &colours, W).chunks(W) {
            assert!(row[..27].iter().all(|z| *z == NEAR) && row[27..].iter().all(|z| *z == FAR), "{row:?}");
        }
    }
}
