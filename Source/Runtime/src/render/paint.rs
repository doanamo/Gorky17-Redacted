//! Pictures painted by our own code (status_icons/drawing.rs, cursors/drawing.rs): shapes laid over each other, back to front.
//! Lengths are in the pixels of the game's small picture that is drawn anew (y down); a shape is its signed distance (negative
//! inside), so its edge is smooth at any size.

use super::pictures::Ready;

/// Our pixels for each of the game's: enough for a screen of 3840 lines; the window averages them down to its own.
pub const SCALE: usize = 8;

pub type Rgb = [f32; 3];
pub type Point = [f32; 2];

/// Where the light comes from: the upper left, as on the game's own.
const LIGHT: Point = [-0.62, -0.78];

/// A picture of `size` of the game's pixels, each of ours painted by `paint`, as a look's finer picture.
pub fn picture(size: (usize, usize), paint: impl Fn(&mut Pixel)) -> Ready {
    ready(pixels(size, paint), (size.0 * SCALE, size.1 * SCALE))
}

/// The same picture's pixels: red, green, blue and alpha, the colours not multiplied by it.
pub fn pixels((width, height): (usize, usize), paint: impl Fn(&mut Pixel)) -> Vec<[u8; 4]> {
    let at = |i: usize| (i as f32 + 0.5) / SCALE as f32;
    let (w, h) = (width * SCALE, height * SCALE);
    let pixel = |i: usize| {
        let mut p = Pixel { at: [at(i % w), at(i / w)], colour: [0.0; 3], alpha: 0.0 };
        paint(&mut p);
        let [r, g, b] = p.colour.map(|c| c.round().clamp(0.0, 255.0) as u8);
        [r, g, b, (p.alpha * 255.0).round() as u8]
    };
    (0..w * h).map(pixel).collect()
}

/// `pixels`' result, `w` × `h`, as a look's finer picture. The colours go on
/// beside the shape, or the window's pixels across its edge would mix in black.
pub fn ready(mut pixels: Vec<[u8; 4]>, (w, h): (usize, usize)) -> Ready {
    let mut known: Vec<bool> = pixels.iter().map(|p| p[3] > 0).collect();
    for _ in 0..4 {
        let (last, before) = (pixels.clone(), known.clone());
        for i in (0..w * h).filter(|&i| !before[i]) {
            let (x, y) = (i % w, i / w);
            let beside = [(x > 0).then(|| i - 1), (x + 1 < w).then_some(i + 1), (y > 0).then(|| i - w), (y + 1 < h).then_some(i + w)];
            if let Some(from) = beside.into_iter().flatten().find(|&n| before[n]) {
                let [r, g, b, _] = last[from];
                (pixels[i], known[i]) = ([r, g, b, 0], true);
            }
        }
    }
    (pixels.iter().flat_map(|&[r, g, b, _]| [b, g, r, 255]).collect(), pixels.iter().flat_map(|&[_, _, _, a]| [a, a, a, 255]).collect())
}

/// A pixel being painted.
pub struct Pixel {
    pub at: Point,
    colour: Rgb,
    alpha: f32,
}

impl Pixel {
    /// `colour` over what is there, as much of it as `share`.
    pub fn over(&mut self, colour: Rgb, share: f32) {
        let alpha = share + self.alpha * (1.0 - share);
        if share > 0.0 {
            self.colour = mix(self.colour, colour, share / alpha);
            self.alpha = alpha;
        }
    }

    /// A shape at the signed distance `d`, in `colour`.
    pub fn fill(&mut self, d: f32, colour: Rgb) {
        self.over(colour, cover(d));
    }

    /// The same with a soft edge, `soft` wide.
    pub fn soft(&mut self, d: f32, soft: f32, colour: Rgb, share: f32) {
        self.over(colour, share * (1.0 - smooth(-soft, soft, d)));
    }
}

/// How much of a pixel of ours a shape at the signed distance `d` covers.
pub fn cover(d: f32) -> f32 {
    (0.5 - d * SCALE as f32).clamp(0.0, 1.0)
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// 0 below `from`, 1 above `to`, smooth between.
pub fn smooth(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The colour at `t` along `stops` (each its place and its colour).
pub fn ramp(stops: &[(f32, Rgb)], t: f32) -> Rgb {
    let next = stops.iter().position(|s| s.0 > t).unwrap_or(stops.len());
    match next {
        0 => stops[0].1,
        n if n == stops.len() => stops[n - 1].1,
        n => mix(stops[n - 1].1, stops[n].1, (t - stops[n - 1].0) / (stops[n].0 - stops[n - 1].0)),
    }
}

pub fn length([x, y]: Point) -> f32 {
    x.hypot(y)
}

/// A line from `a` to `b` whose half width goes from `ra` to `rb`.
pub fn line([x, y]: Point, a: Point, b: Point, ra: f32, rb: f32) -> f32 {
    let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
    let t = (((x - a[0]) * ex + (y - a[1]) * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
    length([x - a[0] - t * ex, y - a[1] - t * ey]) - (ra + (rb - ra) * t)
}

/// An ellipse, near its edge.
pub fn ellipse([x, y]: Point, centre: Point, [rx, ry]: Point) -> f32 {
    let (px, py) = (x - centre[0], y - centre[1]);
    let k = length([px / rx, py / ry]);
    let slope = length([px / (rx * rx), py / (ry * ry)]);
    if slope < 1e-6 { -rx.min(ry) } else { k * (k - 1.0) / slope }
}

/// A closed outline: its start, then curves, each a control point and an end.
pub struct Outline<const N: usize>(pub Point, pub [[f32; 4]; N]);

/// The straight pieces a curve is drawn in.
const PIECES: usize = 8;

/// The point at `t` (0 to 1) of the curve that starts at `from`.
pub fn on_curve(from: Point, [cx, cy, ex, ey]: [f32; 4], t: f32) -> Point {
    let on = |s: f32, c: f32, e: f32| (1.0 - t) * (1.0 - t) * s + 2.0 * t * (1.0 - t) * c + t * t * e;
    [on(from[0], cx, ex), on(from[1], cy, ey)]
}

impl<const N: usize> Outline<N> {
    pub fn distance(&self, [x, y]: Point) -> f32 {
        let (mut nearest, mut inside, mut from) = (f32::MAX, false, self.0);
        let mut a = from;
        for curve in self.1 {
            // One whose control point is its end is straight.
            let pieces = if curve[..2] == curve[2..] { 1 } else { PIECES };
            for i in 1..=pieces {
                let b = on_curve(from, curve, i as f32 / pieces as f32);
                nearest = nearest.min(line([x, y], a, b, 0.0, 0.0));
                if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                    inside = !inside;
                }
                a = b;
            }
            from = [curve[2], curve[3]];
        }
        if inside { -nearest } else { nearest }
    }
}

/// An open curve of half width `r`: its start, then curves as an `Outline`'s.
pub fn stroke(at: Point, start: Point, curves: &[[f32; 4]], r: f32) -> f32 {
    let (mut nearest, mut a) = (f32::MAX, start);
    let mut from = start;
    for &curve in curves {
        for i in 1..=PIECES {
            let b = on_curve(from, curve, i as f32 / PIECES as f32);
            nearest = nearest.min(line(at, a, b, r, r));
            a = b;
        }
        from = [curve[2], curve[3]];
    }
    nearest
}

/// How far a slope that falls away from the shape `distance` at `at` faces the light: -1 to 1.
pub fn facing(at: Point, distance: impl Fn(Point) -> f32) -> f32 {
    const STEP: f32 = 0.12;
    let [x, y] = at;
    let slope = [distance([x + STEP, y]) - distance([x - STEP, y]), distance([x, y + STEP]) - distance([x, y - STEP])];
    let n = length(slope).max(1e-6);
    (slope[0] * LIGHT[0] + slope[1] * LIGHT[1]) / n
}

/// A box (left, top, right, bottom) with round corners.
pub fn block([x, y]: Point, [x0, y0, x1, y1]: [f32; 4], round: f32) -> f32 {
    let (dx, dy) = ((x - (x0 + x1) / 2.0).abs() - (x1 - x0) / 2.0 + round, (y - (y0 + y1) / 2.0).abs() - (y1 - y0) / 2.0 + round);
    length([dx.max(0.0), dy.max(0.0)]) + dx.max(dy).min(0.0) - round
}
