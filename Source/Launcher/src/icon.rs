//! The launcher's icon (window and Dock): "G17" in smooth bold white letters, centred on a red
//! rounded square, drawn in code so no picture file is needed. Each letter is a few thick strokes
//! (lines, and an arc for the G); a pixel's coverage comes from its distance to the nearest
//! stroke, which gives smooth, anti-aliased edges and round ends.

/// The icon's side in pixels.
const SIZE: usize = 256;

/// The letters' strokes in letter units (each letter 60 wide, 100 high, y down), as polylines.
fn strokes() -> Vec<Vec<(f32, f32)>> {
    let mut out = Vec::new();
    // G: an oval open at the upper right, and its bar inwards from the right side.
    let arc: Vec<(f32, f32)> = (0..=64)
        .map(|i| {
            let angle = (40.0 + 320.0 * i as f32 / 64.0).to_radians();
            (30.0 + 21.0 * angle.cos(), 50.0 - 41.0 * angle.sin())
        })
        .collect();
    out.push(arc);
    out.push(vec![(33.0, 54.0), (51.0, 54.0), (51.0, 66.0)]);
    // 1: the stem with its flag.
    let x = 80.0;
    out.push(vec![(x + 6.0, 24.0), (x + 22.0, 9.0), (x + 22.0, 91.0)]);
    // 7: the top and the diagonal.
    let x = 128.0;
    out.push(vec![(x + 4.0, 9.0), (x + 51.0, 9.0), (x + 22.0, 91.0)]);
    out
}

/// The strokes' width in letter units.
const STROKE: f32 = 17.0;

/// The distance from `p` to the segment `a`-`b`.
fn distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let (x, y) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
    (x * x + y * y).sqrt()
}

/// The icon as RGBA pixels, `SIZE` × `SIZE`.
pub fn icon() -> eframe::egui::IconData {
    const RED: [f32; 3] = [176.0, 28.0, 32.0];
    let strokes = strokes();
    // The text's ink box (the strokes and half their width), scaled to 70% of the icon's width
    // and centred on it.
    let points = strokes.iter().flatten();
    let (min_x, max_x) = points.clone().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
    let (min_y, max_y) = points.fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    let width = max_x - min_x + STROKE;
    let scale = SIZE as f32 * 0.7 / width;
    let (centre_x, centre_y) = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    let radius = SIZE as f32 * 0.18;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            // The rounded square, its edge anti-aliased too.
            let dx = (radius - px).max(px - (SIZE as f32 - radius)).max(0.0);
            let dy = (radius - py).max(py - (SIZE as f32 - radius)).max(0.0);
            let square = (radius - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if square == 0.0 {
                continue;
            }
            // The pixel in letter units, and its coverage by the nearest stroke.
            let p = (centre_x + (px - SIZE as f32 / 2.0) / scale, centre_y + (py - SIZE as f32 / 2.0) / scale);
            let nearest = strokes.iter().flat_map(|line| line.windows(2).map(|w| distance(p, w[0], w[1]))).fold(f32::MAX, f32::min);
            let ink = ((STROKE / 2.0 - nearest) * scale + 0.5).clamp(0.0, 1.0);
            let colour = RED.map(|c| c + (255.0 - c) * ink);
            let out = &mut rgba[(y * SIZE + x) * 4..][..4];
            out.copy_from_slice(&[colour[0] as u8, colour[1] as u8, colour[2] as u8, (square * 255.0) as u8]);
        }
    }
    eframe::egui::IconData { rgba, width: SIZE as u32, height: SIZE as u32 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_red_with_white_letters_in_the_middle() {
        let icon = super::icon();
        let size = super::SIZE;
        let pixel = |x: usize, y: usize| &icon.rgba[(y * size + x) * 4..][..4];
        assert_eq!(pixel(0, 0)[3], 0, "a rounded corner");
        assert_eq!(pixel(size / 2, 20), [176, 28, 32, 255], "red above the letters");
        // The white ink's box is centred.
        let white: Vec<(usize, usize)> = (0..size * size).map(|i| (i % size, i / size)).filter(|&(x, y)| pixel(x, y) == [255, 255, 255, 255]).collect();
        let (left, right) = (white.iter().map(|p| p.0).min().unwrap(), white.iter().map(|p| p.0).max().unwrap());
        let (top, bottom) = (white.iter().map(|p| p.1).min().unwrap(), white.iter().map(|p| p.1).max().unwrap());
        assert!((left as i32 - (size - 1 - right) as i32).abs() <= 2 && (top as i32 - (size - 1 - bottom) as i32).abs() <= 2, "{left} {right} {top} {bottom}");
    }
}
