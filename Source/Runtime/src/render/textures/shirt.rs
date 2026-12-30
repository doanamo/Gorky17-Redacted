//! Joan McFadden's shirt (`mac_fadden.3df`) without the anatomy painted on its bust: a small dark
//! ring with a bright point on each side, meant for a 640×480 picture, where it was a few pixels at
//! most, but plain to see at the window's size (`Runtime/Direct3D.md`, "Textures changed by the port").
//!
//! Worked out from the texture's own colours as it is uploaded (no game file is copied or changed):
//! each mark is filled in from the cloth around it, then the light patch it sat in is softened,
//! fading out before the zip's stitching, so the folds and the shading of the cloth stay.

/// The texture's width and height.
const SIZE: usize = 256;
/// The part of the texture worked on, in texels: left, top, width, height.
pub const AREA: (usize, usize, usize, usize) = (98, 168, 72, 30);
/// The hash (`hash`) of that part's RGB 565 texels in the game's file: how the texture is known.
const KNOWN: u64 = 0xfe35_3439_7aa0_c80e;

/// What is changed on one side, in the texture's texels.
struct Side {
    /// The mark's centre and radius: filled in from the texels around it.
    mark: (f32, f32),
    radius: f32,
    /// The centre of the light patch around it: softened fully up to `SOFT.0` from here, not at all
    /// from `SOFT.1` on.
    patch: (f32, f32),
}

const SIDES: [Side; 2] = [
    Side { mark: (113.0, 183.5), radius: 6.5, patch: (113.5, 183.0) },
    Side { mark: (153.0, 184.0), radius: 7.0, patch: (154.0, 183.0) },
];
const SOFT: (f32, f32) = (8.0, 12.5);
/// The softening's Gaussian, in texels.
const SIGMA: f32 = 3.0;
/// Passes of the fill: enough for a mark this small to settle.
const PASSES: usize = 300;

/// Whether these texels (RGB 565, the whole texture) are the shirt's.
pub fn is_shirt(texels: &[u16], width: usize, height: usize) -> bool {
    (width, height) == (SIZE, SIZE) && hash(texels) == KNOWN
}

/// FNV-1a over the area's texels.
fn hash(texels: &[u16]) -> u64 {
    let (left, top, width, height) = AREA;
    let area = (top..top + height).flat_map(|y| &texels[y * SIZE + left..][..width]);
    area.flat_map(|p| p.to_le_bytes()).fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// Smooths the shirt in a whole texture's colours, if they are its, `narrow` making 565 of one.
pub fn smooth_whole(texels: &mut [u32], (width, height): (usize, usize), narrow: impl Fn(u32) -> u16) {
    if !is_shirt(&texels.iter().map(|&t| narrow(t)).collect::<Vec<_>>(), width, height) {
        return;
    }
    let (left, top, w, h) = AREA;
    let mut area: Vec<u32> = (top..top + h).flat_map(|y| texels[y * SIZE + left..][..w].iter().copied()).collect();
    smooth(&mut area);
    for (y, row) in area.chunks_exact(w).enumerate() {
        texels[(top + y) * SIZE + left..][..w].copy_from_slice(row);
    }
}

/// The area's colours (0xAARRGGBB, row by row) with the marks gone.
pub fn smooth(texels: &mut [u32]) {
    let (left, top, width, height) = AREA;
    let mut colours: Vec<[f32; 3]> = texels.iter().map(|&p| [16, 8, 0].map(|shift| (p >> shift & 0xff) as f32)).collect();
    let distance = |i: usize, (x, y): (f32, f32)| ((left + i % width) as f32 - x).hypot((top + i / width) as f32 - y);
    for side in &SIDES {
        // Each texel the mean of its four neighbours, until the colours around the mark meet
        // evenly inside it.
        let inside: Vec<usize> = (0..colours.len()).filter(|&i| distance(i, side.mark) <= side.radius).collect();
        for _ in 0..PASSES {
            for &i in &inside {
                colours[i] = std::array::from_fn(|c| (colours[i - 1][c] + colours[i + 1][c] + colours[i - width][c] + colours[i + width][c]) / 4.0);
            }
        }
        // Then blurred, from the texels within the patch only: the zip's bright stitches lie outside.
        let patch: Vec<usize> = (0..colours.len()).filter(|&i| distance(i, side.patch) < SOFT.1).collect();
        let blurred: Vec<[f32; 3]> = patch.iter().map(|&i| {
            let mut sum = [0.0; 3];
            let mut weights = 0.0;
            for &j in &patch {
                let (dx, dy) = ((i % width) as f32 - (j % width) as f32, (i / width) as f32 - (j / width) as f32);
                let w = (-(dx * dx + dy * dy) / (2.0 * SIGMA * SIGMA)).exp();
                weights += w;
                (0..3).for_each(|c| sum[c] += w * colours[j][c]);
            }
            sum.map(|s| s / weights)
        }).collect();
        for (&i, blurred) in patch.iter().zip(&blurred) {
            let t = ((SOFT.1 - distance(i, side.patch)) / (SOFT.1 - SOFT.0)).clamp(0.0, 1.0);
            let t = t * t * (3.0 - 2.0 * t);
            colours[i] = std::array::from_fn(|c| colours[i][c] + (blurred[c] - colours[i][c]) * t);
        }
    }
    debug_assert_eq!(colours.len(), width * height);
    for (p, c) in texels.iter_mut().zip(&colours) {
        let [r, g, b] = c.map(|v| v.round().clamp(0.0, 255.0) as u32);
        *p = *p & 0xff00_0000 | r << 16 | g << 8 | b;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marks_go_and_the_rest_stays() {
        let (left, top, width, height) = AREA;
        // Even cloth with a black mark on each side, and a bright stitch beyond each patch.
        let mut texels = vec![0xff60_5c58; width * height];
        let at = |x: usize, y: usize| (y - top) * width + x - left;
        for (x, y) in [(113, 183), (114, 184), (153, 184), (152, 183)] {
            texels[at(x, y)] = 0xff00_0000;
        }
        let stitches = [at(127, 183), at(140, 188)];
        for s in stitches {
            texels[s] = 0xffff_ffff;
        }
        smooth(&mut texels);
        for (i, &p) in texels.iter().enumerate() {
            assert_eq!(p, if stitches.contains(&i) { 0xffff_ffff } else { 0xff60_5c58 }, "texel {i}");
        }
    }

    #[test]
    fn only_the_shirt_is_known() {
        assert!(!is_shirt(&[0; SIZE * SIZE], SIZE, SIZE));
        assert!(!is_shirt(&[0; 64], 8, 8));
    }
}
