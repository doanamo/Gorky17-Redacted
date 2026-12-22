//! Our lettering for the project's logo (the players' page's, exported) and the launcher's icon, a
//! redesign of the game's logo: tall, very heavy capitals, their strokes wider than their openings
//! and set close together, the G and O rounded, in brushed steel that rust has eaten into (the
//! letterforms our own). Each letter is one shape: one or more rings (an outline and its holes,
//! even-odd) in letter units, 100 high, y down. A pixel is shaded from its place in the letter and
//! its distance to the nearest edge (the bevel, the outline and the halo around the letters), and
//! pixels on an edge take the share of their 4 × 4 samples inside, which gives smooth edges at any
//! size. The title also carries a subtitle on a marker's bar (subtitle.rs).

mod subtitle;

type Point = (f32, f32);
type Ring = Vec<Point>;
type Shape = Vec<Ring>;

/// Letters' height, the gap between them and a space's width, in letter units.
const HEIGHT: f32 = 100.0;
const GAP: f32 = 5.0;
const SPACE: f32 = 12.0;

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

/// A ring from its corners, each (x, y, radius): a corner with a radius is rounded off, starting
/// that far from it along both of its edges.
fn ring(corners: &[(f32, f32, f32)]) -> Ring {
    const STEPS: usize = 8;
    let count = corners.len();
    let mut out = Ring::new();
    for (i, &(x, y, radius)) in corners.iter().enumerate() {
        if radius == 0.0 {
            out.push((x, y));
            continue;
        }
        let towards = |other: (f32, f32, f32)| {
            let (dx, dy) = (other.0 - x, other.1 - y);
            let length = (dx * dx + dy * dy).sqrt();
            (x + dx / length * radius, y + dy / length * radius)
        };
        let (from, to) = (towards(corners[(i + count - 1) % count]), towards(corners[(i + 1) % count]));
        for step in 0..=STEPS {
            let t = step as f32 / STEPS as f32;
            let weights = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
            out.push((weights.0 * from.0 + weights.1 * x + weights.2 * to.0, weights.0 * from.1 + weights.1 * y + weights.2 * to.1));
        }
    }
    out
}

/// The letters' width (the 1 is narrower), their stems' width, and how far their outer corners and
/// the ends of their openings are rounded, in letter units.
const WIDTH: f32 = 46.0;
const STEM: f32 = 17.0;
const ROUND: f32 = 11.0;
const ROUND_INSIDE: f32 = 5.0;

/// The shape of `letter` (none for a space or an unknown letter) and its width. `Я` is the title's
/// R, which faces left as in the game's logo.
fn letter(letter: char) -> (Option<Shape>, f32) {
    const W: f32 = WIDTH;
    const S: f32 = STEM;
    const R: f32 = ROUND;
    const I: f32 = ROUND_INSIDE;
    let shape = |rings: &[&[(f32, f32, f32)]]| -> Shape { rings.iter().map(|corners| ring(corners)).collect() };
    match letter {
        'G' => (Some(shape(&[&[(0.0, 0.0, R), (W, 0.0, R), (W, 32.0, 0.0), (W - S, 32.0, 0.0), (W - S, 14.0, I), (S, 14.0, I), (S, 86.0, I), (W - S, 86.0, I), (W - S, 60.0, 0.0), (23.0, 60.0, 0.0), (23.0, 47.0, 0.0), (W, 47.0, 0.0), (W, 100.0, R), (0.0, 100.0, R)]])), W),
        'O' => (Some(shape(&[&[(0.0, 0.0, R), (W, 0.0, R), (W, 100.0, R), (0.0, 100.0, R)], &[(S, 14.0, I), (W - S, 14.0, I), (W - S, 86.0, I), (S, 86.0, I)]])), W),
        'R' => (Some(shape(&[
            &[(0.0, 0.0, 0.0), (W, 0.0, R), (W, 44.0, I), (41.0, 51.0, 0.0), (W, 58.0, I), (W, 100.0, 0.0), (W - S, 100.0, 0.0), (W - S, 58.0, I), (S, 58.0, 0.0), (S, 100.0, 0.0), (0.0, 100.0, 0.0)],
            &[(S, 14.0, I), (W - S, 14.0, I), (W - S, 45.0, I), (S, 45.0, I)],
        ])), W),
        'Я' => {
            let mirrored = self::letter('R').0.map(|shape| shape.into_iter().map(|ring| ring.into_iter().map(|(x, y)| (W - x, y)).collect()).collect());
            (mirrored, W)
        }
        'K' => (Some(shape(&[&[(0.0, 0.0, 0.0), (S, 0.0, 0.0), (S, 36.0, 0.0), (28.0, 0.0, 0.0), (W, 0.0, 0.0), (30.0, 48.0, 0.0), (W, 100.0, 0.0), (28.0, 100.0, 0.0), (S, 62.0, 0.0), (S, 100.0, 0.0), (0.0, 100.0, 0.0)]])), W),
        'Y' => (Some(shape(&[&[(0.0, 0.0, 0.0), (S, 0.0, 0.0), (23.0, 30.0, 0.0), (W - S, 0.0, 0.0), (W, 0.0, 0.0), (31.5, 54.0, 0.0), (31.5, 100.0, 0.0), (14.5, 100.0, 0.0), (14.5, 54.0, 0.0)]])), W),
        '1' => (Some(shape(&[&[(12.0, 0.0, 0.0), (12.0 + S, 0.0, 0.0), (12.0 + S, 100.0, 0.0), (12.0, 100.0, 0.0), (12.0, 27.0, 0.0), (0.0, 33.0, 0.0), (0.0, 17.0, 0.0)]])), 12.0 + S),
        '7' => (Some(shape(&[&[(0.0, 0.0, 0.0), (W, 0.0, 0.0), (W, 16.0, 0.0), (32.0, 100.0, 0.0), (14.0, 100.0, 0.0), (27.7, 14.0, 0.0), (0.0, 14.0, 0.0)]])), W),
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

/// Smooth noise, 0 to 1, with no visible grid: each grid point has a slope in its own direction
/// instead of a value.
fn soft_noise(x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let corner = |dx: i32, dy: i32| {
        let angle = hash(x0 as i32 + dx, y0 as i32 + dy) * std::f32::consts::TAU;
        angle.cos() * (fx - dx as f32) + angle.sin() * (fy - dy as f32)
    };
    let (tx, ty) = (ease(fx), ease(fy));
    let (top, bottom) = (corner(0, 0) + (corner(1, 0) - corner(0, 0)) * tx, corner(0, 1) + (corner(1, 1) - corner(0, 1)) * tx);
    ((top + (bottom - top) * ty) * 0.7 + 0.5).clamp(0.0, 1.0)
}

/// `soft_noise` in `layers` layers, each twice as fine and half as strong as the one before and
/// turned against it: large shapes with detail down to the finest layer. 0 to 1.
fn layered_noise(x: f32, y: f32, layers: usize) -> f32 {
    let (mut x, mut y, mut strength, mut sum, mut total) = (x, y, 1.0, 0.0, 0.0);
    for _ in 0..layers {
        sum += strength * soft_noise(x, y);
        total += strength;
        (x, y) = (1.62 * x - 1.21 * y + 19.7, 1.21 * x + 1.62 * y + 7.3);
        strength *= 0.5;
    }
    sum / total
}

/// `a` moved the share `t` of the way to `b`.
fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The steel's colour at `p` (letter units), `depth` inside the letter from an edge whose outward
/// side faces `normal`: light at the top, a dark band below the middle and lighter again at the
/// bottom, brushed sideways with a few slanted scratches and pitted, with a bevel
/// lit from the top left and hollows of rust in patches.
fn steel(p: Point, depth: f32, normal: Point, edge_rust: f32) -> [f32; 3] {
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
    // Small dark pits.
    let pit = ((soft_noise(p.0 * 1.9 + 70.0, p.1 * 1.9) - 0.74) / 0.08).clamp(0.0, 1.0);
    colour = colour.map(|c| c * (1.0 - 0.22 * pit));
    // Below the rust, brown water has run down the steel in narrow streaks.
    let above: f32 = (1..=4).map(|step| rust_at((p.0, p.1 - 3.0 * step as f32), edge_rust) * (1.0 - step as f32 / 5.0)).sum();
    let run = (above * 0.6).min(1.0) * noise(p.0 * 0.9 + 17.0, p.1 * 0.06 + 3.0);
    colour = mix(colour, [146.0, 92.0, 54.0], 0.4 * run);
    // The bevel: edges that face the light shine, the others are in shade. Where rust has eaten
    // the edge away there is none.
    let rust = rust_at(p, edge_rust);
    let hollow = (rust / 0.12).min(1.0);
    let edge = (1.0 - depth.max(0.0) / BEVEL).max(0.0) * (1.0 - hollow);
    let lit = -(normal.0 * 0.45 + normal.1 * 0.89);
    let surface = if lit > 0.0 { mix(colour, [250.0, 252.0, 255.0], 0.75 * lit * edge) } else { mix(colour, [22.0, 27.0, 38.0], -0.7 * lit * edge) };
    if rust == 0.0 {
        return surface;
    }
    // The rust lies in hollows it has eaten into the steel, below the surface. A hollow's wall is
    // cut steel: bright where it faces the light (the side away from it), dark on the other,
    // which also shades the floor beside it. The floor is matt rust, lit by its own roughness:
    // dark brown, redder in places, with a coarse grain.
    const REACH: f32 = 0.6;
    let slope = (
        (rust_at((p.0 + REACH, p.1), edge_rust) - rust_at((p.0 - REACH, p.1), edge_rust)) / (2.0 * REACH) * RELIEF,
        (rust_at((p.0, p.1 + REACH), edge_rust) - rust_at((p.0, p.1 - REACH), edge_rust)) / (2.0 * REACH) * RELIEF,
    );
    let facing = (1.0 + (slope.0 * LIGHT.0 + slope.1 * LIGHT.1) / LIGHT.2) / (1.0 + slope.0 * slope.0 + slope.1 * slope.1).sqrt();
    let shaded = (rust - rust_at((p.0 + LIGHT.0 * 1.8, p.1 + LIGHT.1 * 1.8), edge_rust)).clamp(0.0, 1.0);
    let deep = ((rust - 0.3) / 0.5).clamp(0.0, 1.0);
    let mut floor = mix([132.0, 80.0, 48.0], [70.0, 44.0, 34.0], deep);
    floor = mix(floor, [108.0, 54.0, 40.0], 0.5 * layered_noise(p.0 * 0.17 + 64.0, p.1 * 0.17 + 12.0, 3));
    floor = floor.map(|c| c * (0.8 + 0.4 * layered_noise(p.0 * 1.5 + 5.0, p.1 * 1.5 + 44.0, 4)) * facing.clamp(0.45, 1.25) * (1.0 - 0.6 * shaded));
    let wall = 1.0 - ((rust - 0.12) / 0.2).clamp(0.0, 1.0);
    let cut = colour.map(|c| (c * facing.clamp(0.2, 1.7)).min(255.0));
    mix(surface, mix(floor, cut, 0.75 * wall), hollow)
}

/// The direction to the light (up and to the left of the letters, and towards the viewer), and
/// how steep the walls and floors of the rust's hollows are.
const LIGHT: (f32, f32, f32) = (-0.37, -0.74, 0.56);
const RELIEF: f32 = 2.6;

/// How far from a letter's edge rust is more likely, how deep it eats into the edge, and how far
/// around an edge `edge_rust` looks for a crevice, in letter units.
const RUST_EDGE: f32 = 8.0;
const EATEN: f32 = 1.8;
const CREVICE: f32 = 7.0;

/// How much more likely rust is at `p` for where it is in its letter, `depth` inside from an edge
/// whose outward side faces `normal`: more along the edges, where water stays, more yet in
/// crevices (the letters' inner corners and narrow openings, where steel surrounds the edge), and
/// a little more on edges that face down. 0 away from the edges.
fn edge_rust(p: Point, depth: f32, normal: Point, shapes: &[Shape]) -> f32 {
    let near = (1.0 - depth.max(0.0) / RUST_EDGE).clamp(0.0, 1.0);
    if near == 0.0 {
        return 0.0;
    }
    // A crevice: more than half of a circle around the edge's nearest point is steel.
    const AROUND: usize = 16;
    let on_edge = (p.0 + normal.0 * depth.max(0.0), p.1 + normal.1 * depth.max(0.0));
    let steel = (0..AROUND).filter(|&i| {
        let angle = (i as f32 + 0.5) / AROUND as f32 * std::f32::consts::TAU;
        let q = (on_edge.0 + CREVICE * angle.cos(), on_edge.1 + CREVICE * angle.sin());
        shapes.iter().any(|shape| inside(q, shape))
    });
    let crevice = ((steel.count() as f32 / AROUND as f32 - 0.5) / 0.25).clamp(0.0, 1.0);
    near * near * (3.0 - 2.0 * near) * (0.09 + 0.09 * crevice + 0.02 * normal.1.max(0.0))
}

/// How deep rust has eaten into the steel at `p`: 0 on bare steel, about 1 at its deepest. It
/// grows in patches with ragged, wandering outlines, more of them where `edge_rust` (see there)
/// is high and a few more towards the letters' feet, and its floor is rough.
fn rust_at(p: Point, edge_rust: f32) -> f32 {
    let wander = (layered_noise(p.0 * 0.05 + 31.0, p.1 * 0.05 + 77.0, 2) - 0.5, layered_noise(p.0 * 0.05 + 59.0, p.1 * 0.05 + 13.0, 2) - 0.5);
    let patches = layered_noise((p.0 + 16.0 * wander.0) * 0.055 + 120.0, (p.1 + 16.0 * wander.1) * 0.07 + 30.0, 5);
    let cover = patches + edge_rust + 0.03 * (p.1 / HEIGHT).clamp(0.0, 1.0);
    let depth = ((cover - RUST_FROM) / 0.07).clamp(0.0, 1.0);
    depth * depth * (3.0 - 2.0 * depth) * (0.65 + 0.35 * layered_noise(p.0 * 0.8 + 91.0, p.1 * 0.8 + 23.0, 3))
}

/// How much of the steel has rusted: the lower, the more (the patches' noise is around 0.5).
const RUST_FROM: f32 = 0.63;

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
    // Rust has eaten ragged nicks into the letters' edges, where the dark outline shows instead.
    let edge_rust = edge_rust(p, distance, normal, shapes);
    let (distance, ink) = if distance > 0.0 && distance < EATEN + 1.0 / scale {
        let at_edge = self::edge_rust(p, 0.0, normal, shapes);
        let eaten = EATEN * rust_at(p, at_edge).min(1.0) * (0.3 + 0.7 * layered_noise(p.0 * 0.7 + 8.0, p.1 * 0.7 + 77.0, 3));
        (distance - eaten, ink.min(((distance - eaten) * scale + 0.5).clamp(0.0, 1.0)))
    } else {
        (distance, ink)
    };
    // Around the letters: the outline, which fades into the halo.
    let outside = (-distance).max(0.0);
    let outline = (1.0 - (outside - OUTLINE) * scale.min(1.0)).clamp(0.0, 1.0) * 0.9;
    let fade = (1.0 - outside / halo.reach).max(0.0);
    let glow = halo.strength * fade * fade;
    let around_opacity = outline + glow * (1.0 - outline);
    let around = mix(halo.colour.map(|c| c * glow), [6.0, 8.0, 12.0], outline);
    // The steel, from four places in the pixel: its rust and pits are finer than a pixel.
    let mut metal = [0.0; 3];
    if ink > 0.0 {
        for i in 0..4 {
            let q = unit(x as f32 + 0.25 + 0.5 * (i % 2) as f32, y as f32 + 0.25 + 0.5 * (i / 2) as f32);
            let part = steel(q, distance, normal, edge_rust);
            metal = [0, 1, 2].map(|c| metal[c] + part[c] / 4.0);
        }
    }
    ([0, 1, 2].map(|i| metal[i] * ink + around[i] * (1.0 - ink)), ink + around_opacity * (1.0 - ink))
}

/// `text` as an RGBA picture (premultiplied: transparent around the letters and their glow, which
/// take `MARGIN` on every side), the letters with their margins `height` pixels high. With a
/// `subtitle` (subtitle.rs) across the letters' bottom right, the picture is as much higher as the
/// subtitle hangs below that.
pub fn text_picture(text: &str, subtitle: Option<&str>, height: usize) -> (usize, usize, Vec<u8>) {
    let (shapes, width_units) = layout(text);
    let scale = height as f32 / (HEIGHT + 2.0 * MARGIN);
    let subtitle = subtitle.map(subtitle::Subtitle::new);
    let bounds = subtitle.as_ref().map(|subtitle| subtitle.bounds());
    // The picture's right and bottom edges, in letter units from the letters' top left.
    let (right, bottom) = bounds.map_or((0.0, 0.0), |(_, to)| (to.0 + 1.0, to.1 + 1.0));
    let (right, bottom) = (right.max(width_units + MARGIN), bottom.max(HEIGHT + MARGIN));
    let (width, height) = (((right + MARGIN) * scale).ceil() as usize, ((bottom + MARGIN) * scale).ceil() as usize);
    let origin = (MARGIN * scale, MARGIN * scale);
    let mut rgba = vec![0u8; width * height * 4];
    // The rows are shared out among the processor's cores: the launcher draws this as it starts.
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get());
    let (shapes, subtitle) = (&shapes, &subtitle);
    std::thread::scope(|scope| {
        for (part, rows) in rgba.chunks_mut(height.div_ceil(threads) * width * 4).enumerate() {
            scope.spawn(move || {
                for (i, pixel) in rows.chunks_exact_mut(4).enumerate() {
                    let (x, y) = (i % width, part * height.div_ceil(threads) + i / width);
                    let (mut colour, mut opacity) = paint(shapes, scale, origin, x, y, &GLOW);
                    // The subtitle lies over the letters: the marker, then the print on it.
                    let unit = ((x as f32 + 0.5 - origin.0) / scale, (y as f32 + 0.5 - origin.1) / scale);
                    if let (Some(subtitle), Some((from, to))) = (subtitle, bounds)
                        && unit.0 > from.0 - 1.0 && unit.0 < to.0 + 1.0 && unit.1 > from.1 - 1.0 && unit.1 < to.1 + 1.0
                    {
                        let (marker, letters) = subtitle.cover(scale, origin, x, y);
                        for (cover, layer) in [(marker * subtitle::INK_OPACITY, subtitle::INK), (letters * subtitle::PRINT_OPACITY, subtitle::PRINT)] {
                            colour = [0, 1, 2].map(|c| colour[c] * (1.0 - cover) + layer[c] * cover);
                            opacity += cover * (1.0 - opacity);
                        }
                    }
                    pixel.copy_from_slice(&[colour[0] as u8, colour[1] as u8, colour[2] as u8, (opacity * 255.0) as u8]);
                }
            });
        }
    });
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

/// Turns premultiplied RGBA into straight alpha, as a PNG holds it.
pub fn unpremultiply(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4).filter(|pixel| pixel[3] > 0) {
        for c in 0..3 {
            pixel[c] = (pixel[c] as f32 * 255.0 / pixel[3] as f32).min(255.0) as u8;
        }
    }
}

/// Writes straight-alpha RGBA pixels to `path` as a PNG.
pub fn write_png(path: &std::path::Path, width: usize, height: usize, rgba: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path)?), width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(rgba)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_of_the_title_is_drawn() {
        for c in "GOЯKY17".chars() {
            assert!(letter(c).0.is_some(), "{c}");
        }
        let (width, height, rgba) = text_picture("GOЯKY 17", None, 116);
        assert_eq!(height, 116);
        assert!(width > 300 && rgba.chunks(4).any(|p| p[3] == 255) && rgba[3] == 0, "{width}");
        // One pixel is one letter unit, the letters `MARGIN` in. The O (second letter, from 51)
        // has a steel stem (rusty or not) and an open middle, where only the dark outline and the glow show.
        let pixel = |x: usize, y: usize| &rgba[((y + MARGIN as usize) * width + x + MARGIN as usize) * 4..][..4];
        assert!(pixel(58, 30)[3] == 255 && pixel(58, 30)[1] > 90, "{:?}", pixel(58, 30));
        assert!(pixel(74, 30)[1] < 60, "{:?}", pixel(74, 30));
    }

    #[test]
    fn a_subtitle_lies_over_the_title_and_hangs_below_it() {
        let (plain_width, _, plain) = text_picture("GOЯKY 17", None, 116);
        let (width, height, rgba) = text_picture("GOЯKY 17", Some("REDACTED"), 116);
        assert!(width == plain_width && height > 116 && height < 130, "{width} {height}");
        // The title's left half is untouched. Below the 7's foot, where the plain title is clear,
        // there is the marker (dark, three quarters opaque), and across the letters' feet its off-white
        // print (warmer than the steel, which is blue).
        let row = |rgba: &[u8], width: usize, y: usize| rgba[y * width * 4..][..width * 2].to_vec();
        assert_eq!(row(&plain, plain_width, 60), row(&rgba, width, 60));
        let below: Vec<&[u8]> = (width / 2..width).map(|x| &rgba[(112 * width + x) * 4..][..4]).collect();
        assert!(plain[(112 * plain_width + width * 3 / 4) * 4 + 3] < 40);
        assert!(below.iter().filter(|p| p[3] > 170 && p[3] < 210 && p[1] < 40).count() > 40, "the marker");
        let print = (width / 2..width).map(|x| &rgba[(100 * width + x) * 4..][..4]).filter(|p| p[3] > 240 && p[1] > 190 && p[0] > p[2] + 8);
        assert!(print.count() > 20, "the print");
    }

    #[test]
    fn a_letter_is_bevelled_and_outlined() {
        let shapes = layout("1").0;
        // Inside the stem (12 to 29): the distance to its left edge, which faces left.
        let (distance, normal) = nearest_edge((14.0, 60.0), &shapes);
        assert!((distance - 2.0).abs() < 1e-3 && normal.0 < -0.99, "{distance} {normal:?}");
        assert!(nearest_edge((31.0, 60.0), &shapes).0 < 0.0);
        // The edge that faces the light is brighter than the steel further in, the other darker.
        let green = |x: f32| steel((x, 60.0), nearest_edge((x, 60.0), &shapes).0, nearest_edge((x, 60.0), &shapes).1, 0.0)[1];
        assert!(green(12.2) > green(20.5) + 20.0 && green(28.8) < green(20.5) - 20.0, "{} {} {}", green(12.2), green(20.5), green(28.8));
    }
}
