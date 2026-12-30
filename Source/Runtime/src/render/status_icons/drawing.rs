//! The status icons' drawings (status_icons.rs), each in the game's icon's motif, colours and place (paint.rs).

use crate::render::paint::*;
use crate::render::pictures::Ready;

/// The icons, in the order of the game's frames.
pub const COUNT: usize = 10;
/// The game's icon's side.
pub const SIDE: usize = 16;

/// Icon `icon`.
pub fn draw(icon: usize) -> Ready {
    let paint: fn(&mut Pixel) = match icon {
        0 => flame,
        1 => lightning,
        2 => ear,
        3 => coil,
        4 => snowflake,
        5 => sleep,
        6 => spray,
        7 => |p| shield(p, &LETTER_L, [82.0, 148.0, 147.0]),
        8 => |p| shield(p, &LETTER_M, [138.0, 137.0, 80.0]),
        _ => |p| shield(p, &LETTER_H, [218.0, 78.0, 72.0]),
    };
    picture((SIDE, SIDE), paint)
}

const FLAME: Outline<10> = Outline([7.2, 15.8], [
    [1.4, 15.8, 0.8, 9.8], [0.6, 7.6, 1.1, 5.9], [2.0, 8.6, 3.6, 9.2],
    [5.0, 4.4, 0.9, 0.1], [4.6, 1.6, 5.4, 6.4], [6.0, 7.6, 7.0, 7.2],
    [8.6, 4.6, 6.0, 0.9], [10.2, 2.0, 11.0, 6.4], [11.8, 5.4, 11.5, 3.9], [18.0, 15.4, 7.2, 15.8],
]);
const FLAME_HEART: Outline<6> = Outline([7.4, 14.2], [
    [3.2, 14.0, 3.6, 10.2], [4.4, 9.4, 4.7, 7.6], [5.8, 9.2, 7.2, 8.8], [8.8, 8.0, 9.4, 5.8], [10.0, 7.6, 11.2, 8.6], [11.6, 14.0, 7.4, 14.2],
]);

fn flame(p: &mut Pixel) {
    const RED: Rgb = [206.0, 28.0, 14.0];
    const ORANGE: Rgb = [240.0, 104.0, 10.0];
    const YELLOW: Rgb = [250.0, 204.0, 40.0];
    let d = FLAME.distance(p.at);
    // Darker at the foot, as in the game's.
    let low = smooth(11.0, 16.0, p.at[1]);
    p.fill(d, mix(ramp(&[(0.0, RED), (0.7, [228.0, 56.0, 14.0]), (2.2, ORANGE)], -d), [178.0, 28.0, 20.0], 0.55 * low));
    let heart = FLAME_HEART.distance(p.at);
    p.soft(heart, 0.8, mix(ORANGE, YELLOW, smooth(0.2, 2.2, -heart)), 1.0 - 0.5 * low);
}

fn lightning(p: &mut Pixel) {
    // Straight sides: each curve's control point lies on its end.
    const BOLT: Outline<6> = Outline([0.5, 15.8], [
        [5.9, 4.9, 5.9, 4.9], [9.2, 8.0, 9.2, 8.0], [13.8, 0.7, 13.8, 0.7], [9.8, 11.7, 9.8, 11.7], [6.6, 8.6, 6.6, 8.6], [0.5, 15.8, 0.5, 15.8],
    ]);
    let d = BOLT.distance(p.at);
    p.soft(d, 0.9, [40.0, 104.0, 230.0], 0.35);
    p.fill(d, ramp(&[(0.0, [52.0, 124.0, 246.0]), (0.45, [98.0, 184.0, 255.0]), (0.9, [176.0, 240.0, 255.0])], -d));
}

fn ear(p: &mut Pixel) {
    const EAR: Outline<7> = Outline([5.0, 0.9], [
        [0.5, 0.9, 0.5, 5.8], [0.6, 9.0, 3.0, 10.6], [4.9, 11.8, 5.9, 13.4], [7.0, 15.4, 8.7, 14.9], [10.2, 14.3, 9.6, 11.6], [9.1, 9.8, 9.5, 7.6], [10.2, 0.9, 5.0, 0.9],
    ]);
    const SKIN: Rgb = [206.0, 172.0, 186.0];
    const PALE: Rgb = [255.0, 238.0, 246.0];
    const SHADE: Rgb = [104.0, 74.0, 86.0];
    const DARK: Rgb = [24.0, 12.0, 18.0];
    let ear = |at: Point| EAR.distance(at);
    let d = ear(p.at);
    p.soft(ear([p.at[0] - 0.9, p.at[1] - 0.5]), 0.25, [0.0; 3], 0.9);
    p.fill(d - 0.22, [52.0, 32.0, 40.0]);
    // Round at its edge: pale toward the light, shaded away from it.
    let round = 1.0 - smooth(0.0, 1.3, -d);
    let lit = if round > 0.0 && d < 0.2 { facing(p.at, ear) } else { 0.0 };
    let skin = if lit > 0.0 { mix(SKIN, PALE, lit * round) } else { mix(SKIN, SHADE, -lit * round) };
    p.fill(d, skin);
    let inside = cover(d);
    // The groove under the rim, then the hollow with the way in, and the light on the ridge between them.
    let groove = [[7.6, 2.6, 5.5, 2.6], [2.6, 2.6, 2.6, 5.9], [2.7, 7.6, 3.7, 8.7]];
    p.soft(stroke(p.at, [8.2, 5.0], &groove, 0.5), 0.16, [64.0, 32.0, 42.0], inside);
    let ridge = [[4.3, 3.6, 4.1, 6.2], [4.1, 8.0, 5.2, 9.3]];
    p.soft(stroke(p.at, [6.9, 4.4], &ridge, 0.42), 0.25, PALE, 0.9 * inside);
    let hollow = ellipse(p.at, [6.6, 7.0], [1.75, 2.35]).min(line(p.at, [6.6, 8.6], [7.6, 10.6], 0.9, 0.45));
    p.soft(hollow, 0.16, DARK, inside);
    p.soft(ellipse(p.at, [8.35, 7.9], [0.75, 1.2]), 0.2, [232.0, 204.0, 216.0], inside);
}

fn coil(p: &mut Pixel) {
    // From above to below: each ring's height, and how wide and high it is.
    const RINGS: [(f32, Point); 3] = [(3.1, [3.3, 1.2]), (7.7, [4.2, 1.6]), (12.2, [5.7, 1.9])];
    const MIDDLE: f32 = 6.9;
    const ROD: f32 = 1.9;
    const BLUE: Rgb = [44.0, 152.0, 218.0];
    let [x, y] = p.at;
    let ring = |[x, y]: Point, (at, size): (f32, Point)| ellipse([x, y], [MIDDLE, at], size).abs() - 0.42;
    let colour = |(at, [rx, ry]): (f32, Point)| {
        let side = ((x - MIDDLE) / rx).clamp(-1.0, 1.0);
        let front = (y - at) / ry;
        mix(mix(BLUE, [22.0, 84.0, 134.0], (0.5 - 0.5 * front).clamp(0.0, 1.0)), [150.0, 222.0, 255.0], smooth(0.75, 0.0, (side + 0.35).abs()) * smooth(0.5, 1.0, front))
    };
    let around = |p: &mut Pixel, in_front: bool| {
        for r in RINGS {
            if (y > r.0) == in_front {
                p.soft(ring([x - 0.25, y - 0.6], r), 0.35, [0.0, 4.0, 10.0], 0.6);
                p.fill(ring(p.at, r), colour(r));
            }
        }
    };
    around(p, false);
    let across = (x - MIDDLE) / ROD;
    p.fill((x - MIDDLE).abs() - ROD, ramp(&[(-1.0, [92.0, 14.0, 6.0]), (-0.3, [186.0, 38.0, 24.0]), (0.1, [158.0, 26.0, 16.0]), (1.0, [62.0, 6.0, 6.0])], across));
    around(p, true);
}

fn snowflake(p: &mut Pixel) {
    const MIDDLE: Point = [8.4, 8.0];
    const REACH: f32 = 7.2;
    let (x, y) = (p.at[0] - MIDDLE[0], p.at[1] - MIDDLE[1]);
    // Folded onto half of one of its six arms, which points along `u`.
    let sixth = std::f32::consts::FRAC_PI_3;
    let angle = (y.atan2(x) + 10.0 * sixth).rem_euclid(sixth) - sixth / 2.0;
    let r = length([x, y]);
    let at = [r * angle.cos(), r * angle.sin().abs()];
    let twig = |from: f32, long: f32| line(at, [from, 0.0], [from + long * 0.5, long * 0.866], 0.36, 0.24);
    let arm = line(at, [0.0, 0.0], [REACH - 0.3, 0.0], 0.5, 0.3);
    let hub = at[0] * 0.966 + at[1] * 0.259 - 1.35;
    let d = arm.min(twig(2.5, 1.9)).min(twig(4.6, 1.9)).min(hub);
    p.soft(d - 0.15, 0.5, [70.0, 88.0, 170.0], 0.45);
    p.fill(d, ramp(&[(0.0, [238.0, 244.0, 255.0]), (2.2, [204.0, 212.0, 246.0]), (REACH, [150.0, 166.0, 214.0])], r));
}

/// A cloud with three Zs, each larger than the last: asleep. They lean back so far that their long strokes stand upright.
fn sleep(p: &mut Pixel) {
    const WHITE: Rgb = [228.0, 233.0, 246.0];
    const GREY: Rgb = [138.0, 148.0, 170.0];
    const BLACK: Rgb = [8.0, 10.0, 14.0];
    // Its lumps: the middle and the radius of each.
    const LUMPS: [(Point, f32); 6] = [([3.3, 8.8], 2.7), ([5.5, 5.4], 3.0), ([10.2, 4.7], 3.9), ([13.0, 8.0], 2.6), ([10.8, 10.5], 2.7), ([6.6, 10.6], 2.7)];
    let cloud = |[x, y]: Point| {
        let lumps = LUMPS.iter().map(|(c, r)| length([x - c[0], y - c[1]]) - r).fold(f32::MAX, f32::min);
        lumps.min(ellipse([x, y], [8.0, 7.8], [4.6, 3.6]))
    };
    let d = cloud(p.at);
    p.soft(cloud([p.at[0] - 0.4, p.at[1] - 0.6]) - 0.3, 0.3, [0.0; 3], 0.8);
    p.fill(d - 0.3, BLACK);
    let lit = if (-1.8..0.2).contains(&d) { facing(p.at, cloud) * smooth(1.8, 0.1, -d) } else { 0.0 };
    p.fill(d, if lit > 0.0 { mix(WHITE, [255.0; 3], lit) } else { mix(WHITE, GREY, -lit) });
    // Each Z's four corners and half its strokes' width.
    const ZS: [([Point; 4], f32); 3] = [
        ([[1.9, 8.7], [3.5, 7.8], [3.5, 10.9], [5.1, 10.0]], 0.34),
        ([[4.7, 7.0], [7.4, 5.4], [7.4, 11.0], [10.1, 9.4]], 0.46),
        ([[8.9, 4.7], [12.2, 2.9], [12.2, 9.8], [14.0, 8.8]], 0.58),
    ];
    for (corners, stroke) in ZS {
        p.fill(corners.windows(2).map(|w| line(p.at, w[0], w[1], stroke, stroke)).fold(f32::MAX, f32::min), BLACK);
    }
}

fn spray(p: &mut Pixel) {
    const NOZZLE: Point = [2.6, 6.3];
    let [x, y] = p.at;
    // The cloud: drops on arcs around the nozzle, more and larger ones further out.
    for arc in 0..6 {
        let (r, drops) = (2.6 + 2.0 * arc as f32, 2 + arc);
        for i in 0..drops {
            let angle = (i as f32 / (drops - 1) as f32 - 0.5) * 1.04;
            let drop = [NOZZLE[0] + r * angle.cos(), NOZZLE[1] + 0.3 + r * angle.sin()];
            let size = 0.36 + 0.035 * arc as f32;
            let d = length([x - drop[0], y - drop[1]]) - size;
            let shine = smooth(size, 0.0, length([x - drop[0] + 0.12, y - drop[1] + 0.14]));
            p.fill(d, mix([72.0, 94.0, 184.0], [142.0, 162.0, 240.0], shine));
        }
    }
    let can = [(0.0, [104.0, 112.0, 158.0]), (0.9, [142.0, 154.0, 220.0]), (2.1, [190.0, 200.0, 255.0]), (3.0, [140.0, 150.0, 226.0])];
    p.fill(block(p.at, [0.0, 14.4, 3.0, 16.0], 0.3), [6.0, 7.0, 14.0]);
    p.fill(block(p.at, [0.9, 5.7, 2.2, 7.6], 0.3), ramp(&can, x));
    p.fill(block(p.at, [0.0, 7.0, 3.0, 15.0], 0.55), ramp(&can, x));
    p.fill((y - 8.25).abs().max(0.12) - 0.2 + if (0.05..2.95).contains(&x) { 0.0 } else { 9.0 }, [92.0, 100.0, 160.0]);
}

/// A letter's strokes: the ends of each.
type Letter = [(Point, Point)];
const LETTER_L: [(Point, Point); 2] = [([5.7, 4.0], [5.7, 9.2]), ([5.7, 9.2], [9.5, 9.2])];
const LETTER_M: [(Point, Point); 4] = [([4.9, 9.2], [4.9, 4.0]), ([4.9, 4.0], [7.6, 7.4]), ([7.6, 7.4], [10.3, 4.0]), ([10.3, 4.0], [10.3, 9.2])];
const LETTER_H: [(Point, Point); 3] = [([5.3, 4.0], [5.3, 9.2]), ([9.9, 4.0], [9.9, 9.2]), ([5.3, 6.6], [9.9, 6.6])];

/// A shield of `body`'s colour with `letter` cut into it.
fn shield(p: &mut Pixel, letter: &Letter, body: Rgb) {
    const SHIELD: Outline<8> = Outline([3.9, 0.2], [
        [11.3, 0.2, 11.3, 0.2], [12.4, 1.5, 14.8, 1.7], [15.2, 1.8, 15.1, 3.0], [14.6, 11.2, 7.6, 15.8],
        [0.6, 11.2, 0.1, 3.0], [0.0, 1.8, 0.4, 1.7], [2.8, 1.5, 3.9, 0.2], [3.9, 0.2, 3.9, 0.2],
    ]);
    let light = mix(body, [255.0; 3], 0.62);
    let dark = body.map(|c| c * 0.26);
    let edge = |at: Point| SHIELD.distance(at);
    let d = edge(p.at);
    p.soft(edge([p.at[0] - 0.75, p.at[1] - 0.55]), 0.2, [0.0; 3], 0.95);
    let shaded = |lit: f32, share: f32| if lit > 0.0 { mix(body, light, lit * share) } else { mix(body, dark, -lit * share) };
    p.fill(d, if (-1.15..0.2).contains(&d) { shaded(facing(p.at, edge), smooth(1.15, 0.75, -d)) } else { body });
    // The letter: every stroke the same dark, with the light on the edge below and right of it.
    let cut = |[x, y]: Point| letter.iter().map(|&(a, b)| line([x, y], a, b, 0.68, 0.68)).fold(f32::MAX, f32::min);
    // Both together lie in the shield's middle.
    p.fill(cut([p.at[0] - 0.2, p.at[1] - 0.2]), light);
    p.fill(cut([p.at[0] + 0.2, p.at[1] + 0.2]), dark);
}
