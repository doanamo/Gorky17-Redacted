//! deband.rs: pictures known only in RGB 565 smoothed within their 16-bit steps (the walk maps
//! stored as .bkg and the animated scenery's frames: background_plane.rs, full_colour.rs).
//!
//! **The original** stores these in 565 (32 steps of red and blue, 64 of green): dark gradients
//! show as steps, and the steps as blotches where the channels step apart.
//!
//! **Here** each pixel known only in 565 takes the mean of the samples on rings of 2 to 32
//! pixels round it (eight a ring, turned from ring to ring) that lie within one 565 step of it in
//! every channel, so edges and detail are left out, clamped to the 8-bit colours its own 565
//! value stands for (those that narrow to it). Steps become ramps, and the picture never leaves
//! what its 16 bits say.

/// The rings' radii (pixels) and how many samples each has.
const RINGS: [i32; 5] = [2, 4, 8, 16, 32];
const PER_RING: usize = 8;
/// Bands of rows smoothed side by side.
pub const THREADS: usize = 4;

/// 0x00RRGGBB's 565 step in each channel (the 8-bit value's high bits).
fn steps(v: u32) -> [i32; 3] {
    [(v >> 19 & 31) as i32, (v >> 10 & 63) as i32, (v >> 3 & 31) as i32]
}

/// The sample offsets, ring by ring.
fn offsets() -> Vec<[i32; 2]> {
    let mut out = Vec::with_capacity(RINGS.len() * PER_RING);
    for (ring, &r) in RINGS.iter().enumerate() {
        for k in 0..PER_RING {
            let a = (k as f32 + 0.5 * ring as f32) * std::f32::consts::FRAC_PI_4;
            out.push([(r as f32 * a.cos()).round() as i32, (r as f32 * a.sin()).round() as i32]);
        }
    }
    out
}

/// Smooths `values` (`w` × `h`, 0xAARRGGBB; each value's colour narrows to its 565 step) in
/// place where `rough` is true, from the values as they were; the others stay. The result is
/// opaque where smoothed.
pub fn deband(values: &mut [u32], rough: &[bool], w: usize, h: usize, threads: usize) {
    if w == 0 || h == 0 || values.len() != w * h || rough.len() != w * h || !rough.contains(&true) {
        return;
    }
    let before = values.to_vec();
    let offsets = offsets();
    let band = h.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (i, chunk) in values.chunks_mut(band * w).enumerate() {
            let (before, offsets) = (&before, &offsets);
            scope.spawn(move || {
                for (k, v) in chunk.iter_mut().enumerate() {
                    let at = i * band * w + k;
                    if rough[at] {
                        *v = smoothed(before, w, h, at % w, at / w, offsets);
                    }
                }
            });
        }
    });
}

/// The pixel at (`x`, `y`) of `p` smoothed (see the module).
fn smoothed(p: &[u32], w: usize, h: usize, x: usize, y: usize, offsets: &[[i32; 2]]) -> u32 {
    let c = p[y * w + x];
    let q = steps(c);
    let channels = |v: u32| [(v >> 16 & 0xff) as f32, (v >> 8 & 0xff) as f32, (v & 0xff) as f32];
    let mut sum = channels(c);
    let mut n = 1.0;
    for [dx, dy] in offsets {
        let sx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
        let sy = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;
        let s = p[sy * w + sx];
        let qs = steps(s);
        if (0..3).all(|k| (qs[k] - q[k]).abs() <= 1) {
            let sc = channels(s);
            (0..3).for_each(|k| sum[k] += sc[k]);
            n += 1.0;
        }
    }
    let width = [8, 4, 8];
    let out: [u32; 3] = std::array::from_fn(|k| {
        let (low, high) = (q[k] * width[k], q[k] * width[k] + width[k] - 1);
        ((sum[k] / n).round() as i32).clamp(low, high) as u32
    });
    0xff00_0000 | out[0] << 16 | out[1] << 8 | out[2]
}

#[cfg(test)]
mod tests {
    use super::{THREADS, deband};
    use crate::render::full_colour::narrow;
    use crate::render::renderer::widen565;

    #[test]
    fn a_step_becomes_a_ramp_that_still_narrows_to_the_same_565() {
        // A dark grey step in 565: two flat halves one step apart.
        let (w, h) = (64, 4);
        let pixels: Vec<u16> = (0..w * h).map(|i| if i % w < 32 { 0x18e3 } else { 0x2104 }).collect();
        let mut values: Vec<u32> = pixels.iter().map(|&p| 0xfe00_0000 | widen565(p)).collect();
        deband(&mut values, &vec![true; w * h], w, h, THREADS);
        for (v, p) in values.iter().zip(&pixels) {
            assert_eq!(narrow(*v), *p);
            assert_eq!(v >> 24, 0xff);
        }
        // Near the step the two sides come closer than a whole step.
        let red = |x: usize| (values[w + x] >> 16 & 0xff) as i32;
        assert!(red(32) - red(31) < 8, "{} {}", red(31), red(32));
        assert!(red(31) > red(0) && red(32) < red(63));
    }

    #[test]
    fn an_edge_and_the_pixels_not_rough_stay() {
        let (w, h) = (16, 2);
        let pixels: Vec<u16> = (0..w * h).map(|i| if i % w < 8 { 0x0000 } else { 0xffff }).collect();
        let mut values: Vec<u32> = pixels.iter().map(|&p| 0xff00_0000 | widen565(p)).collect();
        let before = values.clone();
        deband(&mut values, &vec![true; w * h], w, h, THREADS);
        assert_eq!(values, before);
        let mut values: Vec<u32> = (0..w * h).map(|i| 0xff00_0000 | (i as u32 % w as u32) * 0x0101_01).collect();
        let before = values.clone();
        deband(&mut values, &vec![false; w * h], w, h, THREADS);
        assert_eq!(values, before);
    }
}
