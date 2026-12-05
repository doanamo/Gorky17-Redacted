//! The launcher's icon (window and Dock): "G17" centred on a red rounded square, in tall,
//! condensed, square-cut block letters (a heavy industrial style in the spirit of the game's
//! title, drawn by us), white shading to light grey towards the bottom. Drawn in code, so no
//! picture file is needed: each letter is a few polygons, and a pixel's coverage is the share of
//! its 4 × 4 samples inside one, which gives smooth edges.

/// The icon's side in pixels.
const SIZE: usize = 256;

/// The letters as polygons in letter units (y down; each letter 40 wide, 100 high, 12 apart).
fn polygons() -> Vec<Vec<(f32, f32)>> {
    let offset = |x: f32, points: &[(f32, f32)]| points.iter().map(|&(px, py)| (px + x, py)).collect::<Vec<_>>();
    let mut out = Vec::new();
    // G: a block C with a cut top-left and bottom-left corner, and its spur.
    out.push(offset(0.0, &[(8.0, 0.0), (40.0, 0.0), (40.0, 26.0), (26.0, 26.0), (26.0, 14.0), (14.0, 14.0), (14.0, 86.0), (26.0, 86.0), (26.0, 62.0), (20.0, 62.0), (20.0, 48.0), (40.0, 48.0), (40.0, 100.0), (8.0, 100.0), (0.0, 92.0), (0.0, 8.0)]));
    // 1: the stem and its flag.
    out.push(offset(52.0, &[(14.0, 0.0), (32.0, 0.0), (32.0, 100.0), (14.0, 100.0)]));
    out.push(offset(52.0, &[(14.0, 0.0), (14.0, 24.0), (2.0, 30.0), (2.0, 14.0)]));
    // 7: the top bar and its stem, slanting down to the left.
    out.push(offset(104.0, &[(0.0, 0.0), (40.0, 0.0), (40.0, 14.0), (0.0, 14.0)]));
    out.push(offset(104.0, &[(24.0, 14.0), (40.0, 14.0), (24.0, 100.0), (8.0, 100.0)]));
    out
}

/// Whether `p` is inside `polygon` (even-odd).
fn inside(p: (f32, f32), polygon: &[(f32, f32)]) -> bool {
    let mut result = false;
    for (i, &a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) * (b.0 - a.0) / (b.1 - a.1) {
            result = !result;
        }
    }
    result
}

/// The icon as RGBA pixels, `SIZE` × `SIZE`.
pub fn icon() -> eframe::egui::IconData {
    const RED: [f32; 3] = [168.0, 24.0, 28.0];
    let polygons = polygons();
    // The text's box, scaled so it is 58% of the icon high, and centred on it.
    let points = polygons.iter().flatten();
    let (min_x, max_x) = points.clone().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
    let (min_y, max_y) = points.fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    let scale = SIZE as f32 * 0.58 / (max_y - min_y);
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
            let mut hits = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let sample = (x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0);
                    let p = (centre_x + (sample.0 - SIZE as f32 / 2.0) / scale, centre_y + (sample.1 - SIZE as f32 / 2.0) / scale);
                    hits += polygons.iter().any(|polygon| inside(p, polygon)) as u32;
                }
            }
            let ink = hits as f32 / 16.0;
            // White at the letters' top, light grey at their bottom.
            let shade = 255.0 - 45.0 * ((py - (SIZE as f32 / 2.0 - (max_y - min_y) * scale / 2.0)) / ((max_y - min_y) * scale)).clamp(0.0, 1.0);
            let colour = RED.map(|c| c + (shade - c) * ink);
            rgba[(y * SIZE + x) * 4..][..4].copy_from_slice(&[colour[0] as u8, colour[1] as u8, colour[2] as u8, (square * 255.0) as u8]);
        }
    }
    eframe::egui::IconData { rgba, width: SIZE as u32, height: SIZE as u32 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_red_with_light_letters_in_the_middle() {
        let icon = super::icon();
        let size = super::SIZE;
        let pixel = |x: usize, y: usize| &icon.rgba[(y * size + x) * 4..][..4];
        assert_eq!(pixel(0, 0)[3], 0, "a rounded corner");
        assert_eq!(pixel(size / 2, 20), [168, 24, 28, 255], "red above the letters");
        // The letters' box (fully covered pixels: light grey or white) is centred.
        let light: Vec<(usize, usize)> = (0..size * size).map(|i| (i % size, i / size)).filter(|&(x, y)| pixel(x, y)[1] > 200).collect();
        let (left, right) = (light.iter().map(|p| p.0).min().unwrap(), light.iter().map(|p| p.0).max().unwrap());
        let (top, bottom) = (light.iter().map(|p| p.1).min().unwrap(), light.iter().map(|p| p.1).max().unwrap());
        assert!((left as i32 - (size - 1 - right) as i32).abs() <= 2 && (top as i32 - (size - 1 - bottom) as i32).abs() <= 2, "{left} {right} {top} {bottom}");
    }
}
