//! Our block letters for the launcher's title and icon: tall, condensed and square-cut (a heavy
//! industrial style in the spirit of the game's title, drawn by us). Each letter is a set of
//! shapes, each shape one or more rings (an outline and its holes, even-odd), in letter units:
//! 40 wide (the G 48, a space 20), 100 high, y down, 12 between letters. A pixel's coverage is the share of
//! its 4 × 4 samples inside a shape, which gives smooth edges at any size.

type Ring = Vec<(f32, f32)>;
type Shape = Vec<Ring>;

/// Letters' height and gap, and a space's width, in letter units.
pub const HEIGHT: f32 = 100.0;
const GAP: f32 = 12.0;
const SPACE: f32 = 20.0;

/// The shapes of `letter` and its width.
fn letter(letter: char) -> (Vec<Shape>, f32) {
    let ring = |points: &[(f32, f32)]| points.to_vec();
    let shapes: Vec<Shape> = match letter {
        // The G is wider (48), so its inside and its spur have room.
        'G' => return (vec![vec![ring(&[(8.0, 0.0), (48.0, 0.0), (48.0, 26.0), (34.0, 26.0), (34.0, 14.0), (14.0, 14.0), (14.0, 86.0), (34.0, 86.0), (34.0, 62.0), (26.0, 62.0), (26.0, 48.0), (48.0, 48.0), (48.0, 100.0), (8.0, 100.0), (0.0, 92.0), (0.0, 8.0)])]], 48.0),
        'O' => vec![vec![
            ring(&[(8.0, 0.0), (32.0, 0.0), (40.0, 8.0), (40.0, 92.0), (32.0, 100.0), (8.0, 100.0), (0.0, 92.0), (0.0, 8.0)]),
            ring(&[(14.0, 14.0), (26.0, 14.0), (26.0, 86.0), (14.0, 86.0)]),
        ]],
        'R' => vec![
            vec![
                ring(&[(0.0, 0.0), (32.0, 0.0), (40.0, 8.0), (40.0, 48.0), (32.0, 56.0), (14.0, 56.0), (14.0, 100.0), (0.0, 100.0)]),
                ring(&[(14.0, 14.0), (26.0, 14.0), (26.0, 42.0), (14.0, 42.0)]),
            ],
            vec![ring(&[(20.0, 56.0), (34.0, 56.0), (40.0, 100.0), (26.0, 100.0)])],
        ],
        'K' => vec![
            vec![ring(&[(0.0, 0.0), (14.0, 0.0), (14.0, 100.0), (0.0, 100.0)])],
            vec![ring(&[(26.0, 0.0), (40.0, 0.0), (24.0, 54.0), (12.0, 50.0)])],
            vec![ring(&[(12.0, 50.0), (24.0, 46.0), (40.0, 100.0), (26.0, 100.0)])],
        ],
        'Y' => vec![
            vec![ring(&[(0.0, 0.0), (14.0, 0.0), (24.0, 44.0), (16.0, 54.0)])],
            vec![ring(&[(26.0, 0.0), (40.0, 0.0), (27.0, 54.0), (16.0, 44.0)])],
            vec![ring(&[(13.0, 46.0), (27.0, 46.0), (27.0, 100.0), (13.0, 100.0)])],
        ],
        '1' => vec![
            vec![ring(&[(14.0, 0.0), (32.0, 0.0), (32.0, 100.0), (14.0, 100.0)])],
            vec![ring(&[(14.0, 0.0), (14.0, 24.0), (2.0, 30.0), (2.0, 14.0)])],
        ],
        '7' => vec![
            vec![ring(&[(0.0, 0.0), (40.0, 0.0), (40.0, 14.0), (0.0, 14.0)])],
            vec![ring(&[(24.0, 14.0), (40.0, 14.0), (24.0, 100.0), (8.0, 100.0)])],
        ],
        _ => return (Vec::new(), SPACE),
    };
    (shapes, 40.0)
}

/// The shapes of `text`, laid out left to right, and the text's width.
fn layout(text: &str) -> (Vec<Shape>, f32) {
    let (mut out, mut x) = (Vec::new(), 0.0);
    for (i, c) in text.chars().enumerate() {
        if i > 0 {
            x += GAP;
        }
        let (shapes, width) = letter(c);
        out.extend(shapes.into_iter().map(|shape| shape.into_iter().map(|ring| ring.into_iter().map(|(px, py)| (px + x, py)).collect()).collect()));
        x += width;
    }
    (out, x)
}

/// Whether `p` is inside `shape` (its rings even-odd).
fn inside(p: (f32, f32), shape: &Shape) -> bool {
    let mut result = false;
    for ring in shape {
        for (i, &a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) * (b.0 - a.0) / (b.1 - a.1) {
                result = !result;
            }
        }
    }
    result
}

/// How much of the pixel (`x`, `y`) of a picture with `text` drawn `scale` pixels to a letter
/// unit, from `origin` (the text's top left in pixels), the letters cover: 0 to 1.
fn coverage(shapes: &[Shape], scale: f32, origin: (f32, f32), x: usize, y: usize) -> f32 {
    let mut hits = 0;
    for sy in 0..4 {
        for sx in 0..4 {
            let sample = (x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0);
            let p = ((sample.0 - origin.0) / scale, (sample.1 - origin.1) / scale);
            hits += shapes.iter().any(|shape| inside(p, shape)) as u32;
        }
    }
    hits as f32 / 16.0
}

/// The letters' shade at a share `t` of their height from the top: white to light grey.
fn shade(t: f32) -> f32 {
    255.0 - 45.0 * t.clamp(0.0, 1.0)
}

/// `text` as an RGBA picture `height` pixels high (premultiplied: transparent around the letters).
pub fn text_picture(text: &str, height: usize) -> (usize, usize, Vec<u8>) {
    let (shapes, width_units) = layout(text);
    let scale = height as f32 / HEIGHT;
    let width = (width_units * scale).ceil() as usize;
    let mut rgba = vec![0u8; width * height * 4];
    for y in 0..height {
        let grey = shade(y as f32 / height as f32);
        for x in 0..width {
            let ink = coverage(&shapes, scale, (0.0, 0.0), x, y);
            let v = (grey * ink) as u8;
            rgba[(y * width + x) * 4..][..4].copy_from_slice(&[v, v, v, (ink * 255.0) as u8]);
        }
    }
    (width, height, rgba)
}

/// `text` centred on a `size` × `size` square of `background` with rounded corners, the text
/// `text_height` of the side high (RGBA, not premultiplied: an icon).
pub fn badge(text: &str, size: usize, text_height: f32, background: [f32; 3]) -> Vec<u8> {
    let (shapes, width_units) = layout(text);
    let scale = size as f32 * text_height / HEIGHT;
    let origin = ((size as f32 - width_units * scale) / 2.0, (size as f32 - HEIGHT * scale) / 2.0);
    let radius = size as f32 * 0.18;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            // The rounded square, its edge anti-aliased too.
            let dx = (radius - px).max(px - (size as f32 - radius)).max(0.0);
            let dy = (radius - py).max(py - (size as f32 - radius)).max(0.0);
            let square = (radius - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if square == 0.0 {
                continue;
            }
            let ink = coverage(&shapes, scale, origin, x, y);
            let grey = shade((py - origin.1) / (HEIGHT * scale));
            let colour = background.map(|c| c + (grey - c) * ink);
            rgba[(y * size + x) * 4..][..4].copy_from_slice(&[colour[0] as u8, colour[1] as u8, colour[2] as u8, (square * 255.0) as u8]);
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_of_the_title_is_drawn() {
        for c in "GORKY17".chars() {
            assert!(!letter(c).0.is_empty(), "{c}");
        }
        let (width, height, rgba) = text_picture("GORKY 17", 50);
        assert_eq!(height, 50);
        assert!(width > 180 && rgba.chunks(4).any(|p| p[3] == 255) && rgba.chunks(4).any(|p| p[3] == 0));
        // O's hole is open: the middle of the O (letter 2: x 60..100) is transparent.
        let scale = 0.5;
        let (x, y) = ((80.0 * scale) as usize, 25);
        assert_eq!(rgba[(y * width + x) * 4 + 3], 0);
    }
}
