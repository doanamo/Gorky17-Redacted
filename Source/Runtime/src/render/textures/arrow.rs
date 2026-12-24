//! A new texture for the facing arrows (facing_arrows.rs): the game's `facingArrow.3df` arrow
//! redrawn smooth and symmetrical, in its style, by our own code (no game file is copied).
//!
//! **The game's texture** (32×32 ARGB 4444; `PrintTextureDump.py`, Runtime/Motion.md "The facing
//! arrows"): its alpha is a symmetrical arrow, but its colours put a dark brown drop shadow
//! (51,34,0) two texels wide on the right and bottom only, so the gold arrow inside sits up and to
//! the left and looks lopsided; at the window's size its texel steps show too.
//!
//! **This one:** the same outline (in the game texture's units: a 45° head from the tip at
//! (16, 1.5) to the full width at y 17.5, straight down to 19, a shaft from x 8 to 24 down to 30),
//! inset half a texel so it never touches the texture's edge (the game draws with wrap
//! addressing). Coloured from the exact distance to the outline: a dark brown edge all round,
//! then a rounded bevel three texels wide lit from straight ahead of the tip (left and right
//! alike: the head's front edges cream, the sides and back darker gold to brown), then the flat
//! gold body, in the game texture's colours. `SIZE` texels wide (8 per game texel),
//! antialiased, with mipmap levels made here (alpha-weighted, so no dark fringe).

/// The texture's width and height.
pub const SIZE: usize = 256;
/// Texels per texel of the game's 32×32 texture.
const K: f32 = SIZE as f32 / 32.0;

/// The outline in the game texture's units (clockwise from the tip).
const OUTLINE: [(f32, f32); 9] = [(16.0, 1.5), (32.0, 17.5), (32.0, 19.0), (24.0, 19.0), (24.0, 30.0), (8.0, 30.0), (8.0, 19.0), (0.0, 19.0), (0.0, 17.5)];
/// The outline moved in by this much (game texels): scaled about the texture's centre.
const INSET: f32 = 0.5;

/// The game texture's colours (RGB).
const BODY: [f32; 3] = [187.0, 136.0, 17.0];
const LIGHT: [f32; 3] = [238.0, 204.0, 153.0];
const DARK: [f32; 3] = [136.0, 102.0, 17.0];
const SHADE: [f32; 3] = [85.0, 57.0, 0.0];
const RIM: [f32; 3] = [51.0, 34.0, 0.0];
/// The rim's width and the bevel's (game texels).
const RIM_WIDTH: f32 = 0.3;
const BEVEL_WIDTH: f32 = 3.0;
/// Toward the light: ahead of the tip (up in the texture) and above, low enough that the head's
/// front edges catch it fully. FLAT: how lit the flat top is; PEAK: the most any slope gets.
const LIGHT_DIR: [f32; 3] = [0.0, -0.8, 0.6];
const FLAT: f32 = 0.6;
const PEAK: f32 = 0.82;

/// The signed distance (game texels; positive inside) from (x, y) to the outline, and the unit
/// vector from the nearest point of the outline toward (x, y)'s inside.
fn distance(x: f32, y: f32) -> (f32, [f32; 2]) {
    let scale = (32.0 - 2.0 * INSET) / 32.0;
    let p: Vec<(f32, f32)> = OUTLINE.iter().map(|&(px, py)| (16.0 + (px - 16.0) * scale, 16.0 + (py - 16.0) * scale)).collect();
    let mut best = f32::MAX;
    let mut toward = [0.0, 0.0];
    let mut inside = false;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let (ex, ey) = (b.0 - a.0, b.1 - a.1);
        let t = (((x - a.0) * ex + (y - a.1) * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
        let (dx, dy) = (x - (a.0 + t * ex), y - (a.1 + t * ey));
        let d = (dx * dx + dy * dy).sqrt();
        if d < best {
            best = d;
            toward = if d > 1e-6 { [dx / d, dy / d] } else { [0.0, 0.0] };
        }
        if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * ex {
            inside = !inside;
        }
    }
    if inside {
        (best, toward)
    } else {
        (-best, [-toward[0], -toward[1]])
    }
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The colour (RGB) and alpha at a point (game texels), `pixel` the size of a texel of ours.
fn shade(x: f32, y: f32, pixel: f32) -> ([f32; 3], f32) {
    let (d, inward) = distance(x, y);
    let alpha = (d / pixel + 0.5).clamp(0.0, 1.0);
    if d <= RIM_WIDTH {
        return (RIM, alpha);
    }
    // The bevel: a quarter circle rising from the rim to the flat top; its slope's normal is the
    // inward direction tilted. Lit above the flat top's level toward the game's cream highlight,
    // below it toward its darker golds and browns.
    let t = ((d - RIM_WIDTH) / BEVEL_WIDTH).min(1.0);
    let slope = if t < 1.0 { (1.0 - t) / (1.0 - (1.0 - t) * (1.0 - t)).max(1e-4).sqrt() } else { 0.0 };
    let n = [-inward[0] * slope, -inward[1] * slope, 1.0];
    let len = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
    let lit = (n[0] * LIGHT_DIR[0] + n[1] * LIGHT_DIR[1] + n[2] * LIGHT_DIR[2]) / len;
    let colour = if lit >= FLAT {
        mix(BODY, LIGHT, (lit - FLAT) / (PEAK - FLAT))
    } else if lit >= 0.0 {
        mix(BODY, DARK, (FLAT - lit) / FLAT)
    } else {
        mix(DARK, SHADE, -lit / 0.8)
    };
    // A soft step from the rim into the bevel, about a texel of ours wide.
    (mix(RIM, colour, (d - RIM_WIDTH) / pixel + 0.5), alpha)
}

/// The texture and its mipmap levels, largest first: (size, texels 0xAARRGGBB, straight alpha).
pub fn levels() -> Vec<(usize, Vec<u32>)> {
    // Level 0, 4 × 4 samples a texel; colour weighted by alpha. Clear texels take the rim's colour.
    // The left half is worked out and mirrored: symmetrical to the bit (rounding at points
    // equally far from two edges would otherwise differ by a unit here and there).
    let mut rgba = vec![[0.0f32; 4]; SIZE * SIZE];
    const N: usize = 4;
    for y in 0..SIZE {
        for x in 0..SIZE / 2 {
            let mut sum = [0.0f32; 4];
            for sy in 0..N {
                for sx in 0..N {
                    let gx = (x as f32 + (sx as f32 + 0.5) / N as f32) / K;
                    let gy = (y as f32 + (sy as f32 + 0.5) / N as f32) / K;
                    let (c, a) = shade(gx, gy, 1.0 / K);
                    sum = [sum[0] + c[0] * a, sum[1] + c[1] * a, sum[2] + c[2] * a, sum[3] + a];
                }
            }
            rgba[y * SIZE + x] = premultiplied_to_straight(sum, (N * N) as f32);
            rgba[y * SIZE + SIZE - 1 - x] = rgba[y * SIZE + x];
        }
    }
    let mut out = vec![(SIZE, pack(&rgba))];
    let mut size = SIZE;
    while size > 1 {
        let half = size / 2;
        let mut next = vec![[0.0f32; 4]; half * half];
        for y in 0..half {
            for x in 0..half {
                let mut sum = [0.0f32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = rgba[(2 * y + dy) * size + 2 * x + dx];
                    sum = [sum[0] + p[0] * p[3], sum[1] + p[1] * p[3], sum[2] + p[2] * p[3], sum[3] + p[3]];
                }
                next[y * half + x] = premultiplied_to_straight(sum, 4.0);
            }
        }
        rgba = next;
        size = half;
        out.push((size, pack(&rgba)));
    }
    out
}

/// Sums of colour × alpha and alpha over `n` samples to straight RGBA (0-255 colour, 0-1 alpha).
fn premultiplied_to_straight(sum: [f32; 4], n: f32) -> [f32; 4] {
    if sum[3] < 1e-6 {
        [RIM[0], RIM[1], RIM[2], 0.0]
    } else {
        [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], sum[3] / n]
    }
}

fn pack(rgba: &[[f32; 4]]) -> Vec<u32> {
    let byte = |v: f32| v.round().clamp(0.0, 255.0) as u32;
    rgba.iter().map(|p| byte(p[3] * 255.0) << 24 | byte(p[0]) << 16 | byte(p[1]) << 8 | byte(p[2])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symmetrical_and_shaped_like_the_game_arrow() {
        let levels = levels();
        assert_eq!(levels.len(), 9); // 256 down to 1
        let (size, texels) = &levels[0];
        // Mirror images left to right, colour and alpha alike.
        for y in 0..*size {
            for x in 0..size / 2 {
                assert_eq!(texels[y * size + x], texels[y * size + size - 1 - x], "texel {x},{y}");
            }
        }
        let alpha = |gx: f32, gy: f32| texels[(gy * K) as usize * size + (gx * K) as usize] >> 24;
        // Inside: the head, the shaft; outside: beside the shaft, above the tip's sides, the corners.
        assert_eq!(alpha(16.0, 10.0), 255);
        assert_eq!(alpha(16.0, 25.0), 255);
        assert_eq!(alpha(3.0, 18.0), 255);
        assert_eq!(alpha(4.0, 25.0), 0);
        assert_eq!(alpha(8.0, 4.0), 0);
        assert_eq!(alpha(0.1, 0.1), 0);
        assert_eq!(alpha(16.0, 31.5), 0);
        // The texture's edge stays clear (the game wraps), but for nothing at all.
        assert!((0..*size).all(|i| texels[i] >> 24 == 0 && texels[(size - 1) * size + i] >> 24 == 0));
        // The flat top is the game's body gold; lit toward the tip, darker toward the bottom.
        assert_eq!(texels[(16.0 * K) as usize * size + (16.0 * K) as usize] & 0xffffff, 0xbb8811);
        let red = |gx: f32, gy: f32| (texels[(gy * K) as usize * size + (gx * K) as usize] >> 16) & 0xff;
        assert!(red(16.0, 4.5) > 187, "the head's upper edges are lit");
        assert!(red(16.0, 28.6) < 187, "the shaft's bottom is darker");
    }
}
