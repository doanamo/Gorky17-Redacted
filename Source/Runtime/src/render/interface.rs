//! The interface upscaled by MetalFX (Direct3D on Metal; `--no-upscale-interface` for the sharp
//! filter). Screens that are all interface (inventory, map, dialogues, load and save) go through
//! MetalFX whole, as the location's background does. The interface over the 3D scene (the
//! location's interface pass, an overlay of the pixels the game writes) can't: the picture it
//! lies on is the GPU's, so MetalFX gets only the interface. Its colours, spread into the pixels
//! the game didn't write so the edges take no dark fringe, and its shape (where written, and the
//! carried item's shadow's alpha) are upscaled each to the twin's size, and the colours are
//! blended over the twin by the upscaled shape: smooth outlines over the 3D picture, as the
//! portraits get (portraits.rs). This module makes MetalFX's two inputs; renderer.rs upscales and
//! draws them.

/// How many pixels the colours are spread past the drawn ones: MetalFX reads a few around each.
const SPREAD: usize = 4;

/// The interface pass's values (`columns` × `rows`, 0xAARRGGBB: alpha 0 where the game didn't
/// write, 0xff where it did, less for the carried item's shadow, which is black) as MetalFX takes
/// them, each as BGRA 8 in the same 0xAARRGGBB words: the colours, with each pixel without one
/// given the mean of its neighbours that have one, ring by ring `SPREAD` pixels out (black
/// beyond), all opaque; and the shape, the alpha as grey. Only the rows `y0..y1` hold values;
/// the others are transparent.
pub fn upscaler_input(values: &[u32], columns: usize, rows: usize, (y0, y1): (usize, usize)) -> (Vec<u32>, Vec<u32>) {
    let total = columns * rows;
    let mut colour = vec![0xff00_0000u32; total];
    let mut shape = vec![0xff00_0000u32; total];
    let mut has = vec![0u8; total];
    for y in y0..y1 {
        let o = y * columns;
        for x in 0..columns {
            let v = values[o + x];
            let a = v >> 24;
            if a != 0 {
                colour[o + x] = 0xff00_0000 | (v & !0xff00_0000);
                shape[o + x] = 0xff00_0000 | a * 0x0001_0101;
                has[o + x] = 1;
            }
        }
    }
    // Rings out from the drawn pixels: the pixels next to one with a colour (the 3×3 around each,
    // dilated in two passes over whole rows) that have none yet take the mean of those that have.
    let (r0, r1) = (y0.saturating_sub(SPREAD), (y1 + SPREAD).min(rows));
    let mut across = vec![0u8; total];
    let mut near = vec![0u8; total];
    let mut ring: Vec<(usize, u32)> = Vec::new();
    for _ in 0..SPREAD {
        for y in r0..r1 {
            let o = y * columns;
            let (h, a) = (&has[o..o + columns], &mut across[o..o + columns]);
            for x in 0..columns {
                let left = if x > 0 { h[x - 1] } else { 0 };
                let right = if x + 1 < columns { h[x + 1] } else { 0 };
                a[x] = left | h[x] | right;
            }
        }
        for y in r0..r1 {
            let o = y * columns;
            for x in 0..columns {
                let up = if y > 0 { across[o + x - columns] } else { 0 };
                let down = if y + 1 < rows { across[o + x + columns] } else { 0 };
                near[o + x] = (up | across[o + x] | down) & (1 ^ has[o + x]);
            }
        }
        ring.clear();
        for y in r0..r1 {
            let o = y * columns;
            for x in (0..columns).filter(|&x| near[o + x] != 0) {
                let (mut sum, mut n) = ([0u32; 3], 0u32);
                for ny in y.saturating_sub(1)..(y + 2).min(rows) {
                    for nx in x.saturating_sub(1)..(x + 2).min(columns) {
                        let i = ny * columns + nx;
                        if has[i] != 0 {
                            let c = colour[i];
                            sum[0] += (c >> 16) & 0xff;
                            sum[1] += (c >> 8) & 0xff;
                            sum[2] += c & 0xff;
                            n += 1;
                        }
                    }
                }
                let mean = sum.map(|s| (s + n / 2) / n);
                ring.push((o + x, 0xff00_0000 | mean[0] << 16 | mean[1] << 8 | mean[2]));
            }
        }
        if ring.is_empty() {
            break;
        }
        for &(i, c) in &ring {
            colour[i] = c;
            has[i] = 1;
        }
    }
    (colour, shape)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreads_colours_and_keeps_the_shape() {
        // 6×3, one red pixel at (1, 1) and a shadow pixel (black, alpha 0x80) at (3, 1).
        let mut values = vec![0u32; 18];
        values[7] = 0xffff_0000;
        values[9] = 0x8000_0000;
        let (colour, shape) = upscaler_input(&values, 6, 3, (1, 2));
        assert_eq!(shape[7], 0xffff_ffff);
        assert_eq!(shape[9], 0xff80_8080);
        assert_eq!(shape[0], 0xff00_0000);
        // Next to the red pixel only: red. Between red and the shadow's black: their mean.
        assert_eq!(colour[0], 0xffff_0000);
        assert_eq!(colour[2 * 6 + 1], 0xffff_0000);
        assert_eq!(colour[8], 0xff80_0000);
        // Every pixel is opaque.
        assert!(colour.iter().all(|c| c >> 24 == 0xff));
    }
}
