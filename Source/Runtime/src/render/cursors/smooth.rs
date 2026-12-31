//! An upscaler for small pictures with hard, stepped edges, such as a cursor of 30 pixels. The usual ones (MetalFX, the neural upscaler's
//! models, which were trained on photographs) take the steps for detail and keep them. This one goes by the direction of the
//! edges, as painters' filters do (coherence-enhancing filtering, Kyprianidis and Kang):
//!
//! 1. The picture is enlarged softly (a cubic), its shape as a fourth channel beside its colours.
//! 2. The edges' direction at each pixel is taken from a wide neighbourhood (`directions`), so that it follows the line and not
//!    its steps.
//! 3. The picture is averaged along that direction (`along`), which evens the steps out, and pulled apart across it (`across`),
//!    which makes the edge sharp again.
//! 4. The fine contrast lost on the way (a dark line one pixel wide) is measured against the original and put back, in
//!    the colours only, so the outline keeps its smooth line.
//!
//! Straight shapes come out with round corners: those are drawn instead (drawing.rs).

use crate::platform::mac::cursor::Frame;
use crate::render::paint::SCALE;
use crate::render::pictures::rgb;

/// Lengths in the game's pixels: how far the average along an edge reaches, how wide the neighbourhood of its direction is.
const ALONG: f32 = 1.0;
const AROUND: f32 = 0.7;
/// How often steps 2 and 3 run, and step 4.
const ROUNDS: usize = 2;
const RESTORED: usize = 2;
/// Empty pixels around the picture, for what lies at its edge.
const MARGIN: usize = 2;

/// Red, green, blue and alpha from 0 to 1, the colours multiplied by it.
type Value = [f32; 4];

#[derive(Clone)]
struct Image {
    w: usize,
    h: usize,
    values: Vec<Value>,
}

/// An edge's direction (a unit vector along it) and how clear it is, 0 to 1.
type Direction = ([f32; 2], f32);

/// `frame` at `SCALE` times its size: red, green, blue and alpha, the colours not multiplied by it.
pub fn upscaled(frame: &Frame) -> Vec<[u8; 4]> {
    let (w, h) = (frame.width + 2 * MARGIN, frame.height + 2 * MARGIN);
    let mut original = Image { w, h, values: vec![[0.0; 4]; w * h] };
    for (i, colour) in frame.pixels.iter().enumerate() {
        if let Some(c) = colour {
            let [r, g, b] = rgb(*c).map(|v| v / 255.0);
            original.values[(i / frame.width + MARGIN) * w + i % frame.width + MARGIN] = [r, g, b, 1.0];
        }
    }
    let mut image = original.enlarged();
    for _ in 0..ROUNDS {
        let edges = image.directions();
        image = image.along(&edges, ALONG * SCALE as f32);
        for _ in 0..3 {
            image = image.across(&edges, 1.5, 3.0);
        }
    }
    for _ in 0..RESTORED {
        let lost = image.lost(&original).enlarged();
        for (v, lost) in image.values.iter_mut().zip(&lost.values) {
            let share = 0.85 * ((v[3] - 0.6) * 3.0).clamp(0.0, 1.0);
            (0..3).for_each(|c| v[c] += lost[c] * share);
        }
        let edges = image.directions();
        image = image.along(&edges, 0.6 * ALONG * SCALE as f32);
        for _ in 0..2 {
            image = image.across(&edges, 1.2, 2.5);
        }
    }
    let edges = image.directions();
    for _ in 0..3 {
        image = image.across(&edges, 1.2, 2.0);
    }
    let pixel = |i: usize| {
        let (x, y) = (i % (frame.width * SCALE) + MARGIN * SCALE, i / (frame.width * SCALE) + MARGIN * SCALE);
        let v = image.values[y * image.w + x];
        if v[3] < 0.01 {
            return [0; 4];
        }
        let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        [byte(v[0] / v[3]), byte(v[1] / v[3]), byte(v[2] / v[3]), byte((v[3] - 0.5) * 2.5 + 0.5)]
    };
    (0..frame.width * frame.height * SCALE * SCALE).map(pixel).collect()
}

/// A cubic between a B-spline, which shows no steps, and an interpolating one (Mitchell and Netravali's, B 0.6, C 0.2).
fn cubic(t: f32) -> f32 {
    const B: f32 = 0.6;
    const C: f32 = 0.2;
    match t.abs() {
        t if t < 1.0 => ((12.0 - 9.0 * B - 6.0 * C) * t * t * t + (-18.0 + 12.0 * B + 6.0 * C) * t * t + 6.0 - 2.0 * B) / 6.0,
        t if t < 2.0 => ((-B - 6.0 * C) * t * t * t + (6.0 * B + 30.0 * C) * t * t + (-12.0 * B - 48.0 * C) * t + 8.0 * B + 24.0 * C) / 6.0,
        _ => 0.0,
    }
}

impl Image {
    fn at(&self, x: i32, y: i32) -> Value {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 { [0.0; 4] } else { self.values[y as usize * self.w + x as usize] }
    }

    /// The value between the pixels.
    fn between(&self, [x, y]: [f32; 2]) -> Value {
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        let (a, b, c, d) = (self.at(x, y), self.at(x + 1, y), self.at(x, y + 1), self.at(x + 1, y + 1));
        std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
    }

    /// An image of its size whose value at each pixel is `value`'s.
    fn map(&self, value: impl Fn(i32, i32) -> Value) -> Image {
        let values = (0..self.w * self.h).map(|i| value((i % self.w) as i32, (i / self.w) as i32)).collect();
        Image { w: self.w, h: self.h, values }
    }

    fn enlarged(&self) -> Image {
        let (w, h) = (self.w * SCALE, self.h * SCALE);
        let place = |i: usize| (i as f32 + 0.5) / SCALE as f32 - 0.5;
        let value = |i: usize| {
            let (x, y) = (place(i % w), place(i / w));
            let (left, top) = (x.floor() as i32, y.floor() as i32);
            let mut sum = [0.0; 4];
            for py in top - 1..=top + 2 {
                for px in left - 1..=left + 2 {
                    let (v, share) = (self.at(px, py), cubic(x - px as f32) * cubic(y - py as f32));
                    (0..4).for_each(|c| sum[c] += v[c] * share);
                }
            }
            sum
        };
        Image { w, h, values: (0..w * h).map(value).collect() }
    }

    /// What `original` has more than this image at its size.
    fn lost(&self, original: &Image) -> Image {
        original.map(|x, y| {
            let mut left = original.at(x, y);
            for i in 0..SCALE * SCALE {
                let v = self.at(x * SCALE as i32 + (i % SCALE) as i32, y * SCALE as i32 + (i / SCALE) as i32);
                (0..4).for_each(|c| left[c] -= v[c] / (SCALE * SCALE) as f32);
            }
            left
        })
    }

    fn blurred(&self, sigma: f32) -> Image {
        let reach = (sigma * 2.5).ceil() as i32;
        let weights: Vec<f32> = (-reach..=reach).map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp()).collect();
        let all: f32 = weights.iter().sum();
        let pass = |from: &Image, dx: i32, dy: i32| {
            from.map(|x, y| {
                let mut sum = [0.0; 4];
                for (i, weight) in (-reach..=reach).zip(&weights) {
                    let v = from.at(x + i * dx, y + i * dy);
                    (0..4).for_each(|c| sum[c] += v[c] * weight / all);
                }
                sum
            })
        };
        pass(&pass(self, 1, 0), 0, 1)
    }

    /// The direction of the edges at each pixel, from the slopes of all channels around it (the structure tensor).
    fn directions(&self) -> Vec<Direction> {
        let soft = self.blurred(1.5);
        let slopes = soft.map(|x, y| {
            let (left, right, up, down) = (soft.at(x - 1, y), soft.at(x + 1, y), soft.at(x, y - 1), soft.at(x, y + 1));
            let mut sum = [0.0; 4];
            for c in 0..4 {
                let (dx, dy, weight) = (right[c] - left[c], down[c] - up[c], if c == 3 { 1.5 } else { 1.0 });
                sum[0] += weight * dx * dx;
                sum[1] += weight * dx * dy;
                sum[2] += weight * dy * dy;
            }
            sum
        });
        let direction = |&[xx, xy, yy, _]: &Value| {
            let apart = ((xx - yy) * (xx - yy) + 4.0 * xy * xy).sqrt();
            let across = 0.5 * (2.0 * xy).atan2(xx - yy);
            ([-across.sin(), across.cos()], if xx + yy > 1e-9 { apart / (xx + yy) } else { 0.0 })
        };
        slopes.blurred(AROUND * SCALE as f32).values.iter().map(direction).collect()
    }

    /// Each pixel the mean along the line its edge follows, both ways, `sigma` far where the edge is clear.
    fn along(&self, edges: &[Direction], sigma: f32) -> Image {
        self.map(|x, y| {
            let (direction, clear) = edges[y as usize * self.w + x as usize];
            let far = (sigma * (0.25 + 0.75 * clear)).max(0.5);
            let (mut sum, mut all) = (self.at(x, y), 1.0);
            for way in [1.0, -1.0] {
                let mut at = [x as f32, y as f32];
                let mut step = direction.map(|v| v * way);
                for i in 1..=(2.0 * sigma) as i32 {
                    at = [at[0] + step[0], at[1] + step[1]];
                    let (px, py) = (at[0].round() as i32, at[1].round() as i32);
                    if px < 0 || py < 0 || px >= self.w as i32 || py >= self.h as i32 {
                        break;
                    }
                    let (v, weight) = (self.between(at), (-((i * i) as f32) / (2.0 * far * far)).exp());
                    (0..4).for_each(|c| sum[c] += v[c] * weight);
                    all += weight;
                    // A direction has no sign: on, not back.
                    let next = edges[py as usize * self.w + px as usize].0;
                    let sign = if next[0] * step[0] + next[1] * step[1] < 0.0 { -1.0 } else { 1.0 };
                    step = next.map(|v| v * sign);
                }
            }
            sum.map(|v| v / all)
        })
    }

    /// Each pixel beside an edge takes the value up to `step` further from it, on its own side: the edge gets steeper.
    fn across(&self, edges: &[Direction], step: f32, sigma: f32) -> Image {
        /// What makes an edge: the shape more than the colours.
        const WEIGHTS: Value = [0.45, 0.8, 0.35, 1.6];
        let soft = self.blurred(sigma);
        let level = |v: Value| (0..4).map(|c| v[c] * WEIGHTS[c]).sum::<f32>();
        self.map(|x, y| {
            let ([ex, ey], clear) = edges[y as usize * self.w + x as usize];
            let at = |by: f32| [x as f32 - ey * by, y as f32 + ex * by];
            let (ahead, behind) = (level(soft.between(at(1.2 * sigma))), level(soft.between(at(-1.2 * sigma))));
            let slope = ahead - behind;
            if slope.abs() < 0.02 {
                return self.at(x, y);
            }
            // Curved up: at the edge's low side, so from further down; curved down: from further up.
            let curve = ahead + behind - 2.0 * level(soft.at(x, y));
            let side = (3.0 * curve / (slope.abs() + 0.05)).clamp(-1.0, 1.0);
            self.between(at(-side * slope.signum() * step * clear.max(0.3) * (4.0 * slope.abs()).min(1.0)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stepped_edge_becomes_a_straight_one() {
        // A slope of one row in three columns, drawn below it.
        let (width, height) = (24, 16);
        let frame = Frame { width, height, pixels: (0..width * height).map(|i| (i / width >= 4 + i % width / 3).then_some(0xffff)).collect() };
        let made = upscaled(&frame);
        let w = width * SCALE;
        // Where the shape begins in each column, away from the picture's sides, against the straight line.
        let begins = |x: usize| (0..height * SCALE).position(|y| made[y * w + x][3] > 127).expect("drawn below") as f32 / SCALE as f32;
        let farthest = (6 * SCALE..18 * SCALE).map(|x| (begins(x) - (4.0 + (x as f32 / SCALE as f32 - 1.5) / 3.0)).abs()).fold(0.0, f32::max);
        assert!(farthest < 0.25, "{farthest} pixels off the line; the game's steps are 0.5");
        assert_eq!(made[(12 * SCALE) * w + 8 * SCALE], [255; 4], "white inside");
        assert_eq!(made[SCALE * w + 12 * SCALE][3], 0, "empty above");
    }
}
