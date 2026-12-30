//! The cursors that are plain shapes, drawn anew in the game's measures and colours (paint.rs): the battle's crosshairs, the
//! medical cross, the gears, the open door, and the arrow beside the taking hand.

use crate::render::paint::*;
use crate::render::pictures::Ready;
use std::f32::consts::TAU;

/// The game's frame `number`, `size` pixels large, if it is one of these.
pub fn draw(number: u32, size: (usize, usize)) -> Option<Ready> {
    match (number, size) {
        (1, (45, 45)) => Some(picture(size, |p| crosshair(p, Some(1.0)))),
        (2, (34, 29)) => Some(picture(size, gears)),
        (4, (39, 44)) => Some(picture(size, door)),
        (6, (24, 24)) => Some(picture(size, cross)),
        (7..=16, (45, 45)) => Some(picture(size, |p| crosshair(p, REACH[number as usize - 7]))),
        _ => None,
    }
}

/// How much of the crosshair's ring is red in frames 7 to 16, against the clock from the top (a hit's efficiency at its range).
/// None: out of reach, all grey.
const REACH: [Option<f32>; 10] = [None, Some(0.075), Some(0.25), Some(0.34), Some(0.5), Some(0.57), Some(0.63), Some(0.75), Some(0.905), Some(1.0)];

fn crosshair(p: &mut Pixel, red: Option<f32>) {
    const MIDDLE: f32 = 22.5;
    const BORDER: Rgb = [82.0, 8.0, 8.0];
    let (x, y) = (p.at[0] - MIDDLE, p.at[1] - MIDDLE);
    let r = length([x, y]);
    // Against the clock from the top: 0 to 1. The red's end is cut along the radius, in pixels of the ring's length there.
    let turn = (-x).atan2(-y).rem_euclid(TAU) / TAU;
    let share = match red {
        None => 0.0,
        Some(1.0) => 1.0,
        Some(end) => cover((turn - end) * TAU * r).min(cover(-turn * TAU * r).max(if turn > 0.01 { 1.0 } else { 0.0 })),
    };
    let band = |inner: Rgb, middle: Rgb, outer: Rgb| ramp(&[(15.6, inner), (16.8, middle), (17.8, outer)], r);
    let ring = mix(band([44.0, 46.0, 44.0], [58.0, 58.0, 58.0], [76.0, 75.0, 76.0]), band([150.0, 0.0, 0.0], [214.0, 14.0, 8.0], [255.0, 8.0, 2.0]), share);
    p.fill((r - 16.9).abs() - 1.6, ring);
    p.fill((r - 13.1).abs() - 0.5, if red.is_some() { [188.0, 0.0, 0.0] } else { [54.0, 56.0, 54.0] });
    // The four blades: from the edge inwards, with a small bar across.
    let (along, across) = if x.abs() > y.abs() { (MIDDLE - x.abs(), y) } else { (MIDDLE - y.abs(), x) };
    let blade = |half: f32, by: f32| block([along, across], [1.5 - half, -half, 18.5 + half, half], by);
    let bar = |half: f32, by: f32| block([along, across], [12.5 - half, -1.0 - half, 12.5 + half, 1.0 + half], by);
    p.fill(blade(1.5, 0.5).min(bar(1.5, 0.5)), if red.is_some() { BORDER } else { [60.0, 18.0, 18.0] });
    let core = match red {
        Some(_) => ramp(&[(1.0, [230.0, 44.0, 36.0]), (4.5, [240.0, 132.0, 52.0]), (9.0, [250.0, 144.0, 66.0]), (13.5, [240.0, 122.0, 58.0]), (15.5, [214.0, 38.0, 32.0])], along),
        None => ramp(&[(1.0, [96.0, 98.0, 96.0]), (6.0, [164.0, 164.0, 164.0]), (13.5, [150.0, 151.0, 150.0]), (15.5, [84.0, 86.0, 84.0])], along),
    };
    p.fill(bar(0.5, 0.2), mix(core, if red.is_some() { [236.0, 46.0, 26.0] } else { [100.0, 100.0, 100.0] }, smooth(0.4, 0.8, across.abs())));
    p.fill(blade(0.5, 0.3), core);
}

fn cross(p: &mut Pixel) {
    let shape = |at: Point| block(at, [1.0, 7.6, 23.0, 16.4], 0.4).min(block(at, [7.6, 1.0, 16.4, 23.0], 0.4));
    bevelled(p, shape, 1.3, [[126.0, 65.0, 42.0], [196.0, 134.0, 110.0], [58.0, 30.0, 18.0]]);
}

/// Two gears of seven teeth, the smaller behind.
fn gears(p: &mut Pixel) {
    const BODY: Rgb = [66.0, 118.0, 94.0];
    const LIGHT: Rgb = [128.0, 196.0, 166.0];
    const DARK: Rgb = [28.0, 52.0, 42.0];
    // The middle, the turn of the teeth, and the radii: of the hole, between the teeth, at their tips.
    for (middle, turn, [hole, root, tip]) in [([26.2, 8.9], 0.06, [3.1, 5.2, 7.7]), ([11.2, 17.4], 0.0, [3.9, 7.1, 10.2])] {
        let gear = |[x, y]: Point| {
            let (x, y) = (x - middle[0], y - middle[1]);
            let r = length([x, y]);
            let step = TAU / 7.0;
            let angle = ((y.atan2(x) - turn + step * 10.5).rem_euclid(step) - step / 2.0).abs();
            // A tooth is a block on the rim, narrower at its tip.
            let (out, side) = (r * angle.cos(), r * angle.sin());
            let tooth = (out - tip).max((side - (0.235 + 0.12 * (tip - out) / tip) * tip) * 0.97).max(root * 0.6 - out);
            (r - root).min(tooth).max(hole - r)
        };
        let d = gear(p.at);
        p.soft(gear([p.at[0] - 0.4, p.at[1] - 0.5]), 0.3, [6.0, 14.0, 11.0], 0.7);
        let lit = if (-1.5..0.2).contains(&d) { facing(p.at, gear) * smooth(1.5, 0.3, -d) } else { 0.0 };
        p.fill(d, if lit > 0.0 { mix(BODY, LIGHT, lit) } else { mix(BODY, DARK, -lit) });
    }
}

/// An open door, seen from the side, and an arrow into the doorway.
fn door(p: &mut Pixel) {
    const LEAF: Outline<6> = Outline([2.0, 1.0], [
        [5.4, 1.0, 5.4, 1.0], [11.2, 5.2, 11.2, 5.2], [11.2, 37.6, 11.2, 37.6], [5.2, 43.0, 5.2, 43.0], [2.0, 43.0, 2.0, 43.0], [2.0, 1.0, 2.0, 1.0],
    ]);
    const FRAME: Outline<4> = Outline([11.0, 5.0], [[21.0, 7.0, 21.0, 7.0], [21.0, 35.0, 21.0, 35.0], [11.0, 38.0, 11.0, 38.0], [11.0, 5.0, 11.0, 5.0]]);
    const OPENING: Outline<4> = Outline([13.0, 7.2], [[20.0, 8.6, 20.0, 8.6], [20.0, 33.8, 20.0, 33.8], [13.0, 35.6, 13.0, 35.6], [13.0, 7.2, 13.0, 7.2]]);
    const TRIM: Rgb = [112.0, 168.0, 146.0];
    const RIVET: Rgb = [16.0, 34.0, 30.0];
    let [x, y] = p.at;
    p.fill(FRAME.distance(p.at), ramp(&[(11.0, [28.0, 46.0, 40.0]), (13.0, [18.0, 40.0, 36.0]), (19.6, [34.0, 66.0, 54.0]), (20.4, [50.0, 92.0, 78.0])], x));
    p.fill(OPENING.distance(p.at), [0.0; 3]);
    let leaf = LEAF.distance(p.at);
    // From the hinge to the edge: a rib with rivets, a bright panel, a groove, a rib with rivets.
    const ACROSS: [(f32, Rgb); 11] = [
        (2.2, [46.0, 42.0, 32.0]), (3.2, [40.0, 72.0, 58.0]), (4.5, [80.0, 132.0, 112.0]), (5.5, [42.0, 76.0, 62.0]), (6.2, [78.0, 146.0, 122.0]), (7.0, [94.0, 164.0, 138.0]),
        (7.9, [66.0, 128.0, 104.0]), (8.4, [30.0, 58.0, 46.0]), (9.6, [24.0, 42.0, 32.0]), (10.0, [66.0, 112.0, 94.0]), (11.2, [58.0, 100.0, 84.0]),
    ];
    let shade = mix([0.0; 3], ramp(&ACROSS, x), 0.72 + 0.28 * smooth(6.0, 32.0, y));
    p.fill(leaf, shade);
    // The slanted ribs above and below.
    let inside = cover(leaf);
    let above = line(p.at, [3.6, 1.9], [10.6, 6.9], 1.1, 1.1);
    let below = line(p.at, [3.9, 41.4], [10.6, 35.8], 1.0, 1.0);
    p.over(TRIM, inside * cover(above));
    p.over(TRIM.map(|c| c * 0.66), inside * cover(below));
    for i in 0..16 {
        let rivet = |at: Point| length([x - at[0], y - at[1]]) - 0.42;
        let y = 7.0 + 2.1 * i as f32;
        p.over(RIVET, inside * cover(rivet([4.5, y])));
        if (9.0..35.0).contains(&y) {
            p.over(RIVET, inside * cover(rivet([10.6, y])));
        }
    }
    for i in 0..4 {
        let t = (i as f32 + 0.6) / 4.0;
        for (from, to) in [([3.6, 1.9], [10.6, 6.9]), ([3.9, 41.4], [10.6, 35.8])] {
            let at = [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t];
            p.over(RIVET, inside * cover(length([x - at[0], y - at[1]]) - 0.42));
        }
    }
    const ARROW: Outline<7> = Outline([17.1, 19.9], [
        [26.7, 11.9, 26.7, 11.9], [26.7, 15.1, 26.7, 15.1], [38.0, 13.2, 38.0, 13.2], [38.0, 30.8, 38.0, 30.8], [27.8, 25.8, 27.8, 25.8], [27.8, 28.2, 27.8, 28.2], [17.1, 19.9, 17.1, 19.9],
    ]);
    bevelled(p, |at| ARROW.distance(at), 1.3, [[122.0, 132.0, 124.0], [240.0, 248.0, 246.0], [34.0, 52.0, 46.0]]);
}

/// The frame of the hand that takes something: it is no plain shape, but the arrow in the columns left of it is (`arrow`).
pub const TAKING_HAND: (Option<u32>, (usize, usize)) = (Some(5), (32, 36));
pub const ARROW_WIDTH: usize = 11;

pub fn arrow(p: &mut Pixel) {
    const ARROW: Outline<7> = Outline([0.7, 20.5], [
        [6.8, 14.7, 6.8, 14.7], [6.8, 18.0, 6.8, 18.0], [11.0, 18.0, 11.0, 18.0], [11.0, 23.8, 11.0, 23.8], [6.8, 23.8, 6.8, 23.8], [6.8, 26.3, 6.8, 26.3], [0.7, 20.5, 0.7, 20.5],
    ]);
    bevelled(p, |at| ARROW.distance(at), 1.1, [[58.0, 108.0, 91.0], [90.0, 198.0, 160.0], [36.0, 70.0, 57.0]]);
}

/// A plate with slanted edges `wide`: its colour, and those of an edge toward the light and away from it.
fn bevelled(p: &mut Pixel, shape: impl Fn(Point) -> f32, wide: f32, [body, light, dark]: [Rgb; 3]) {
    let d = shape(p.at);
    let lit = if (-wide..0.2).contains(&d) { facing(p.at, &shape) * smooth(wide, wide * 0.7, -d) } else { 0.0 };
    p.fill(d, if lit > 0.0 { mix(body, light, lit) } else { mix(body, dark, -lit) });
}
