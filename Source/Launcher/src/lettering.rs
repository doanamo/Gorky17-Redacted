//! Our lettering for the launcher's title and icon: very tall, tightly condensed, heavy capitals
//! with cut corners, in brushed steel (an industrial style in the mood of the game's title, the
//! letterforms our own). Each letter is one shape: one or more rings (an outline and its holes,
//! even-odd) in letter units, 100 high, y down. A pixel is shaded from its place in the letter and
//! its distance to the nearest edge (the bevel, the outline and the halo around the letters), and
//! pixels on an edge take the share of their 4 × 4 samples inside, which gives smooth edges at any
//! size.

type Point = (f32, f32);
type Ring = Vec<Point>;
type Shape = Vec<Ring>;

/// Letters' height, the gap between them and a space's width, in letter units.
const HEIGHT: f32 = 100.0;
const GAP: f32 = 7.0;
const SPACE: f32 = 15.0;

/// The room `text_picture` leaves around the letters for their outline and glow, in letter units.
const MARGIN: f32 = 8.0;

/// The width of the letters' bevelled edge and of the dark outline around them, in letter units.
const BEVEL: f32 = 3.6;
const OUTLINE: f32 = 1.8;

/// What surrounds the letters beyond their outline: a `colour` that starts `strength` opaque and
/// fades out over `reach` letter units.
struct Halo {
    colour: [f32; 3],
    strength: f32,
    reach: f32,
}

/// The title's cold glow and the icon's shadow.
const GLOW: Halo = Halo { colour: [120.0, 160.0, 215.0], strength: 0.3, reach: MARGIN };
const SHADOW: Halo = Halo { colour: [0.0, 0.0, 0.0], strength: 0.55, reach: 9.0 };

/// The shape of `letter` (none for a space or an unknown letter) and its width.
fn letter(letter: char) -> (Option<Shape>, f32) {
    let rings = |rings: &[&[Point]]| -> Shape { rings.iter().map(|ring| ring.to_vec()).collect() };
    match letter {
        'G' => (Some(rings(&[&[(8.0, 0.0), (30.0, 0.0), (38.0, 8.0), (38.0, 31.0), (25.0, 31.0), (25.0, 15.0), (22.0, 12.0), (16.0, 12.0), (13.0, 15.0), (13.0, 85.0), (16.0, 88.0), (22.0, 88.0), (25.0, 85.0), (25.0, 59.0), (19.0, 59.0), (19.0, 47.0), (38.0, 47.0), (38.0, 92.0), (30.0, 100.0), (8.0, 100.0), (0.0, 92.0), (0.0, 8.0)]])), 38.0),
        'O' => (Some(rings(&[
            &[(8.0, 0.0), (28.0, 0.0), (36.0, 8.0), (36.0, 92.0), (28.0, 100.0), (8.0, 100.0), (0.0, 92.0), (0.0, 8.0)],
            &[(16.0, 12.0), (20.0, 12.0), (23.0, 15.0), (23.0, 85.0), (20.0, 88.0), (16.0, 88.0), (13.0, 85.0), (13.0, 15.0)],
        ])), 36.0),
        'R' => (Some(rings(&[
            &[(0.0, 0.0), (28.0, 0.0), (36.0, 8.0), (36.0, 45.0), (31.0, 51.0), (36.0, 57.0), (36.0, 100.0), (23.0, 100.0), (23.0, 61.0), (20.0, 58.0), (13.0, 58.0), (13.0, 100.0), (0.0, 100.0)],
            &[(13.0, 12.0), (20.0, 12.0), (23.0, 15.0), (23.0, 43.0), (20.0, 46.0), (13.0, 46.0)],
        ])), 36.0),
        'K' => (Some(rings(&[&[(0.0, 0.0), (13.0, 0.0), (13.0, 37.0), (23.0, 0.0), (36.0, 0.0), (23.0, 48.0), (36.0, 100.0), (23.0, 100.0), (13.0, 61.0), (13.0, 100.0), (0.0, 100.0)]])), 36.0),
        'Y' => (Some(rings(&[&[(0.0, 0.0), (13.0, 0.0), (18.0, 31.0), (23.0, 0.0), (36.0, 0.0), (24.5, 54.0), (24.5, 100.0), (11.5, 100.0), (11.5, 54.0)]])), 36.0),
        '1' => (Some(rings(&[&[(10.0, 0.0), (23.0, 0.0), (23.0, 100.0), (10.0, 100.0), (10.0, 25.0), (0.0, 31.0), (0.0, 16.0)]])), 23.0),
        '7' => (Some(rings(&[&[(0.0, 0.0), (36.0, 0.0), (36.0, 15.0), (24.0, 100.0), (10.5, 100.0), (22.5, 13.0), (0.0, 13.0)]])), 36.0),
        _ => (None, SPACE),
    }
}

/// The shapes of `text`, laid out left to right, and the text's width.
fn layout(text: &str) -> (Vec<Shape>, f32) {
    let (mut out, mut x) = (Vec::new(), 0.0);
    for (i, c) in text.chars().enumerate() {
        if i > 0 {
            x += GAP;
        }
        let (shape, width) = letter(c);
        out.extend(shape.map(|shape| shape.into_iter().map(|ring| ring.into_iter().map(|(px, py)| (px + x, py)).collect()).collect::<Shape>()));
        x += width;
    }
    (out, x)
}

/// Whether `p` is inside `shape` (its rings even-odd).
fn inside(p: Point, shape: &Shape) -> bool {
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

/// The distance from `p` to the nearest edge of `shapes` (positive inside a letter, negative
/// outside) and the direction of that edge's outward side.
fn nearest_edge(p: Point, shapes: &[Shape]) -> (f32, Point) {
    let (mut best, mut to_edge) = (f32::MAX, (0.0, 0.0));
    for ring in shapes.iter().flatten() {
        for (i, &a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            let (ab, ap) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
            let along = ((ap.0 * ab.0 + ap.1 * ab.1) / (ab.0 * ab.0 + ab.1 * ab.1)).clamp(0.0, 1.0);
            let d = (a.0 + ab.0 * along - p.0, a.1 + ab.1 * along - p.1);
            let squared = d.0 * d.0 + d.1 * d.1;
            if squared < best {
                (best, to_edge) = (squared, d);
            }
        }
    }
    let distance = best.sqrt();
    let unit = (to_edge.0 / distance.max(1e-6), to_edge.1 / distance.max(1e-6));
    if shapes.iter().any(|shape| inside(p, shape)) { (distance, unit) } else { (-distance, (-unit.0, -unit.1)) }
}

/// A fixed pseudo-random number, 0 to 1, for the grid point (`x`, `y`).
fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// Smooth noise, 0 to 1, that changes about once per unit of `x` and of `y`.
fn noise(x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty) = (ease(x - x0), ease(y - y0));
    let corner = |dx: i32, dy: i32| hash(x0 as i32 + dx, y0 as i32 + dy);
    let (top, bottom) = (corner(0, 0) + (corner(1, 0) - corner(0, 0)) * tx, corner(0, 1) + (corner(1, 1) - corner(0, 1)) * tx);
    top + (bottom - top) * ty
}

/// `a` moved the share `t` of the way to `b`.
fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The steel's colour at `p` (letter units), `depth` inside the letter from an edge whose outward
/// side faces `normal`: light at the top, a dark band below the middle and lighter again at the
/// bottom, brushed sideways with a few slanted scratches, and a bevel lit from the top left.
fn steel(p: Point, depth: f32, normal: Point) -> [f32; 3] {
    const STOPS: [(f32, [f32; 3]); 5] = [
        (0.0, [234.0, 240.0, 248.0]),
        (0.38, [142.0, 156.0, 176.0]),
        (0.54, [66.0, 79.0, 101.0]),
        (0.62, [100.0, 115.0, 138.0]),
        (1.0, [180.0, 192.0, 209.0]),
    ];
    let t = (p.1 / HEIGHT).clamp(0.0, 1.0);
    let after = STOPS.iter().position(|stop| stop.0 >= t).unwrap_or(STOPS.len() - 1).max(1);
    let (from, to) = (STOPS[after - 1], STOPS[after]);
    let mut colour = mix(from.1, to.1, (t - from.0) / (to.0 - from.0));
    // The brushing: streaks much longer than they are high.
    let streaks = 0.6 * noise(p.0 * 0.05, p.1 * 0.9) + 0.4 * noise(p.0 * 0.13 + 40.0, p.1 * 2.1) - 0.5;
    colour = colour.map(|c| c * (1.0 + 0.3 * streaks));
    // The scratches: thin light lines that run down to the right.
    let (along, across) = (p.0 * 0.5 + p.1 * 0.87, p.0 * 0.87 - p.1 * 0.5);
    let scratch = ((noise(along * 0.03 + 9.0, across * 1.3) - 0.8) / 0.2).max(0.0);
    colour = mix(colour, [235.0, 242.0, 252.0], 0.35 * scratch);
    // The bevel: edges that face the light shine, the others are in shade.
    let edge = (1.0 - depth.max(0.0) / BEVEL).max(0.0);
    let lit = -(normal.0 * 0.45 + normal.1 * 0.89);
    if lit > 0.0 { mix(colour, [250.0, 252.0, 255.0], 0.75 * lit * edge) } else { mix(colour, [22.0, 27.0, 38.0], -0.7 * lit * edge) }
}

/// The colour (0 to 255, premultiplied) and opacity (0 to 1) of the pixel (`x`, `y`) of a picture
/// with `shapes` drawn `scale` pixels to a letter unit from `origin` (the text's top left in
/// pixels): the steel letters, their dark outline and `halo` around them.
fn paint(shapes: &[Shape], scale: f32, origin: Point, x: usize, y: usize, halo: &Halo) -> ([f32; 3], f32) {
    let unit = |px: f32, py: f32| ((px - origin.0) / scale, (py - origin.1) / scale);
    let p = unit(x as f32 + 0.5, y as f32 + 0.5);
    let (distance, normal) = nearest_edge(p, shapes);
    // How much of the pixel the letters cover: all or nothing away from the edges.
    let ink = if distance.abs() * scale > 1.0 {
        (distance > 0.0) as u32 as f32
    } else {
        let sample = |i: usize| unit(x as f32 + ((i % 4) as f32 + 0.5) / 4.0, y as f32 + ((i / 4) as f32 + 0.5) / 4.0);
        (0..16).filter(|&i| shapes.iter().any(|shape| inside(sample(i), shape))).count() as f32 / 16.0
    };
    // Around the letters: the outline, which fades into the halo.
    let outside = (-distance).max(0.0);
    let outline = (1.0 - (outside - OUTLINE) * scale.min(1.0)).clamp(0.0, 1.0) * 0.9;
    let fade = (1.0 - outside / halo.reach).max(0.0);
    let glow = halo.strength * fade * fade;
    let around_opacity = outline + glow * (1.0 - outline);
    let around = mix(halo.colour.map(|c| c * glow), [6.0, 8.0, 12.0], outline);
    let metal = steel(p, distance, normal);
    ([0, 1, 2].map(|i| metal[i] * ink + around[i] * (1.0 - ink)), ink + around_opacity * (1.0 - ink))
}

/// `text` as an RGBA picture `height` pixels high (premultiplied: transparent around the letters
/// and their glow, which take `MARGIN` on every side).
pub fn text_picture(text: &str, height: usize) -> (usize, usize, Vec<u8>) {
    let (shapes, width_units) = layout(text);
    let scale = height as f32 / (HEIGHT + 2.0 * MARGIN);
    let width = ((width_units + 2.0 * MARGIN) * scale).ceil() as usize;
    let mut rgba = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let (colour, opacity) = paint(&shapes, scale, (MARGIN * scale, MARGIN * scale), x, y, &GLOW);
            rgba[(y * width + x) * 4..][..4].copy_from_slice(&[colour[0] as u8, colour[1] as u8, colour[2] as u8, (opacity * 255.0) as u8]);
        }
    }
    (width, height, rgba)
}

/// `text` centred on a `size` × `size` square with rounded corners, the text `text_height` of the
/// side high (RGBA, not premultiplied: an icon). The square is `background` at the top and darkens
/// towards the bottom and the edges.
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
            let from_edge = radius - (dx * dx + dy * dy).sqrt();
            let square = (from_edge + 0.5).clamp(0.0, 1.0);
            if square == 0.0 {
                continue;
            }
            let rim = (1.0 - from_edge / (size as f32 * 0.07)).clamp(0.0, 1.0);
            let light = (1.0 - 0.62 * py / size as f32) * (1.0 - 0.35 * rim * rim);
            let (colour, opacity) = paint(&shapes, scale, origin, x, y, &SHADOW);
            let colour = [0, 1, 2].map(|i| colour[i] + background[i] * light * (1.0 - opacity));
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
            assert!(letter(c).0.is_some(), "{c}");
        }
        let (width, height, rgba) = text_picture("GORKY 17", 116);
        assert_eq!(height, 116);
        assert!(width > 300 && rgba.chunks(4).any(|p| p[3] == 255) && rgba[3] == 0, "{width}");
        // One pixel is one letter unit, the letters `MARGIN` in. The O (second letter, from 45)
        // has a steel stem and an open middle, where only the dark outline and the glow show.
        let pixel = |x: usize, y: usize| &rgba[((y + MARGIN as usize) * width + x + MARGIN as usize) * 4..][..4];
        assert!(pixel(51, 30)[3] == 255 && pixel(51, 30)[1] > 120, "{:?}", pixel(51, 30));
        assert!(pixel(63, 30)[1] < 60, "{:?}", pixel(63, 30));
    }

    #[test]
    fn a_letter_is_bevelled_and_outlined() {
        let shapes = layout("1").0;
        // Inside the stem (10 to 23): the distance to its left edge, which faces left.
        let (distance, normal) = nearest_edge((12.0, 60.0), &shapes);
        assert!((distance - 2.0).abs() < 1e-3 && normal.0 < -0.99, "{distance} {normal:?}");
        assert!(nearest_edge((25.0, 60.0), &shapes).0 < 0.0);
        // The edge that faces the light is brighter than the steel further in, the other darker.
        let green = |x: f32| steel((x, 60.0), nearest_edge((x, 60.0), &shapes).0, nearest_edge((x, 60.0), &shapes).1)[1];
        assert!(green(10.2) > green(16.5) + 20.0 && green(22.8) < green(16.5) - 20.0, "{} {} {}", green(10.2), green(16.5), green(22.8));
    }
}
