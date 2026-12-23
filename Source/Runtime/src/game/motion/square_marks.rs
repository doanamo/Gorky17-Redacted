//! square_marks.rs: the light running around the active hero's square in a battle, drawn as one
//! continuous glowing line instead of separate dots.
//!
//! **The original:** 50 flat dots (`sel.3df`, added onto the picture in dark orange) sit on the
//! square's sides, 0.08 of a side apart: two trails of 25, each two sides long and growing from a
//! speck to a big dot at its head. `square_marks_draw` (f_0047d9a0) moves every dot on by 0.08 of
//! a side, just the gap between them, so the dots seem to stand still while their sizes run
//! around the square in steps; `selection_marks_draw` (f_0047de60) draws them. At the window's
//! size the dots, their texels and the steps all show.
//!
//! **How:** the game's draws run as they are, but ddraw.rs hands theirs to `replace`. First the
//! game draws the hero's square (`battle_square_draw`), only for its four corners as projected:
//! they give the ground's projection, exact for any point of it. A square cut off by the screen's
//! edge has other corners, so a whole one next to it is asked instead. Then the game draws the
//! dots, with their blend, depth test and colour: the first becomes our line, the rest are left
//! out. The line is a mesh along the four sides, its glow in the vertices' colours (no texture), so it
//! is smooth at any size. The trails keep the original's shape, and their place comes from the
//! game's time (a dot's step per tick, blended between ticks). `--no-smooth-square-outline`
//! turns this off (the original), as do F1's looks and `--no-metal`.

use std::cell::{Cell, RefCell};

use crate::render::renderer::Vertex;
use bridge::Flow;
use bridge::battle::{battle_square_draw, selection_marks_draw};
use bridge::program::{TICK_FRACTION, TICKS};

/// How far a trail moves in a tick, in sides (the original's step).
const STEP: f64 = 0.08;
/// A trail's length in sides: two of them fill the square's four.
const TRAIL: f32 = 2.0;
/// The length in sides over which a trail's head fades in, ahead of its brightest point.
const HEAD: f32 = 0.36;
/// Half the line's width with its glow, as a share of a side as long on the screen as the
/// square's two sides on average: at a trail's end, and what its head adds.
const WIDTH: f32 = 0.045;
const HEAD_WIDTH: f32 = 0.055;
/// The brightness at a trail's end, as a share of its head's.
const TAIL_LIGHT: f32 = 0.3;
/// The brightest point's colour, as a multiple of a dot's (the original's overlap at the head).
const LIGHT: f32 = 2.0;
/// The line across: how far from its middle (in half widths) and how bright.
const ACROSS: [(f32, f32); 11] =
    [(-1.0, 0.0), (-0.75, 0.05), (-0.5, 0.18), (-0.32, 0.45), (-0.18, 0.9), (0.0, 1.0), (0.18, 0.9), (0.32, 0.45), (0.5, 0.18), (0.75, 0.05), (1.0, 0.0)];
/// Pieces along each side.
const PIECES: usize = 50;
/// How many squares away a whole one is looked for.
const REACH: i32 = 2;
/// How near the picture's edge a corner may be a cut one, as a share of its size (the game cuts a
/// thousandth inside it).
const CUT: f32 = 0.002;

/// What the game is drawing for us.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    /// Nothing: its draws are its own.
    None,
    /// A square, for its corners.
    Corners,
    /// The dots: the line is still to be drawn.
    Line,
    /// The dots after the first.
    Rest,
}

thread_local! {
    static STEP_NOW: Cell<Step> = const { Cell::new(Step::None) };
    /// The square `square_marks_draw` was last given.
    static SQUARE: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    /// The corners of the square drawn at `Step::Corners`, when whole.
    static CORNERS: Cell<Option<[Vertex; 4]>> = const { Cell::new(None) };
    /// The line, made for `Step::Line`; its points' `diffuse` is still their light.
    static LINE: RefCell<Option<Mesh>> = const { RefCell::new(None) };
}

/// What ddraw.rs does with a draw of the game's.
pub enum Draw {
    /// Draws it: not ours.
    Keep,
    /// Leaves it out.
    Skip,
    /// Draws this instead, without a texture, in the draw's render states.
    Mesh(Mesh),
}

/// The line as triangle lists.
#[derive(Default)]
pub struct Mesh {
    pub points: Vec<Vertex>,
    pub triangles: Vec<u16>,
    /// What it covers at most, in a few triangles: the renderer keeps a record of each one drawn
    /// (the pixels to paint again), which for the line's thousands is a cost of its own.
    pub covered: (Vec<Vertex>, Vec<u16>),
}

/// The ground's projection: x, y and z over w, and 1 over w, as they grow from a square's first
/// corner along its two sides. Straight-line in the ground's coordinates, unlike the screen's.
#[derive(Clone, Copy)]
struct Ground {
    origin: [f32; 4],
    right: [f32; 4],
    down: [f32; 4],
}

impl Ground {
    /// From a square's corners in the game's order: (0, 0), (1, 0), (1, 1), (0, 1).
    fn new(corners: &[Vertex; 4]) -> Ground {
        let point = |v: &Vertex| {
            let w = 1.0 / v.rhw;
            [v.x * w, v.y * w, v.z * w, w]
        };
        let (origin, right, down) = (point(&corners[0]), point(&corners[1]), point(&corners[3]));
        let from_origin = |p: [f32; 4]| std::array::from_fn(|i| p[i] - origin[i]);
        Ground { origin, right: from_origin(right), down: from_origin(down) }
    }

    /// The point `x`, `y` sides from the square's first corner, on the screen.
    fn vertex(&self, x: f32, y: f32) -> Vertex {
        let p: [f32; 4] = std::array::from_fn(|i| self.origin[i] + x * self.right[i] + y * self.down[i]);
        let rhw = 1.0 / p[3];
        Vertex { x: p[0] * rhw, y: p[1] * rhw, z: p[2] * rhw, rhw, ..Vertex::default() }
    }
}

/// Hook on `square_marks_draw`: notes the square.
pub fn placed(x: i32, y: i32) {
    SQUARE.set(Some((x, y)));
}

/// Hook on `selection_marks_draw`: draws the line instead of the dots.
pub fn draw() -> Flow {
    let s = crate::state();
    if s.dotted_square_outline || s.ddraw.metal.is_none() {
        return Flow::RunOriginal;
    }
    let Some(ground) = SQUARE.get().and_then(|(x, y)| ground(x, y)) else {
        return Flow::RunOriginal;
    };
    let fraction = TICK_FRACTION.get();
    let fraction = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
    let points = line(&ground, head(TICKS.get(), fraction));
    LINE.set(Some(Mesh { points, triangles: triangles(4 * PIECES, ACROSS.len()), covered: covered(&ground) }));
    STEP_NOW.set(Step::Line);
    selection_marks_draw::original();
    STEP_NOW.set(Step::None);
    Flow::Done(())
}

/// The ground's projection seen from the square (x, y): from its own corners or, when the
/// screen's edge cuts it, from the nearest whole square's.
fn ground(x: i32, y: i32) -> Option<Ground> {
    let mut offsets: Vec<(i32, i32)> = (-REACH..=REACH).flat_map(|dy| (-REACH..=REACH).map(move |dx| (dx, dy))).collect();
    offsets.sort_by_key(|(dx, dy)| dx * dx + dy * dy);
    offsets.into_iter().find_map(|(dx, dy)| {
        CORNERS.set(None);
        STEP_NOW.set(Step::Corners);
        battle_square_draw::original(x + dx, y + dy, 1.0, 1.0, 1.0, 0.0, 0);
        STEP_NOW.set(Step::None);
        let mut ground = Ground::new(&CORNERS.get()?);
        for i in 0..4 {
            ground.origin[i] -= dx as f32 * ground.right[i] + dy as f32 * ground.down[i];
        }
        Some(ground)
    })
}

/// Whether a square drawn in the `viewport` (x, y, width, height) has all its own corners: one
/// cut straight along a side still has four, but two of them on the edge.
fn whole(corners: &[Vertex; 4], viewport: [u32; 4]) -> bool {
    let [left, top, width, height] = viewport.map(|v| v as f32);
    let inside = |at: f32, from: f32, size: f32| at > from + CUT * size && at < from + (1.0 - CUT) * size;
    corners.iter().all(|v| inside(v.x, left, width) && inside(v.y, top, height))
}

/// For ddraw.rs, at every draw: what becomes of it.
pub fn replace(vertices: &[Vertex]) -> Draw {
    match STEP_NOW.get() {
        Step::None => Draw::Keep,
        Step::Corners => {
            CORNERS.set(vertices.try_into().ok().filter(|corners| whole(corners, crate::state().ddraw.viewport)));
            Draw::Skip
        }
        Step::Line => {
            STEP_NOW.set(Step::Rest);
            let colour = vertices.first().map_or(0, |v| v.diffuse);
            let mut mesh = LINE.take().unwrap_or_default();
            for v in &mut mesh.points {
                v.diffuse = tinted(colour, v.diffuse);
            }
            Draw::Mesh(mesh)
        }
        Step::Rest => Draw::Skip,
    }
}

/// How far along the sides the first trail's head is at a time of `tick + fraction` ticks.
fn head(tick: u32, fraction: f32) -> f32 {
    ((tick as f64 + fraction as f64) * STEP).rem_euclid(TRAIL as f64) as f32
}

/// The light `along` sides from the first corner with a head at `head`: 1 at the head, 0 at the
/// trail's end, growing toward the head as the original's dots do (by the square).
fn trail(along: f32, head: f32) -> f32 {
    let behind = (head - along).rem_euclid(TRAIL);
    let ahead = TRAIL - behind;
    if ahead < HEAD {
        // From the other trail's end up to this head's peak.
        let t = 1.0 - ahead / HEAD;
        return t * t * (3.0 - 2.0 * t);
    }
    let left = 1.0 - behind / (TRAIL - HEAD);
    left * left
}

/// A place on the square's edge, `along` sides from the original's first corner (1, 0), the way
/// the original's trails run.
fn on_edge(along: f32) -> (f32, f32) {
    let t = along.fract();
    match along as usize % 4 {
        0 => (1.0, t),
        1 => (1.0 - t, 1.0),
        2 => (0.0, 1.0 - t),
        _ => (t, 0.0),
    }
}

/// How much wider the line is across the square's two directions, in sides, so that it is as wide
/// on the screen on all four: the camera looks at a slant, and one direction is seen shortened.
fn evened(ground: &Ground) -> [f32; 2] {
    let middle = ground.vertex(0.5, 0.5);
    let length = |to: Vertex| (to.x - middle.x).hypot(to.y - middle.y).max(1e-3);
    let (right, down) = (length(ground.vertex(1.5, 0.5)), length(ground.vertex(0.5, 1.5)));
    [(down / right).sqrt(), (right / down).sqrt()]
}

/// The line's points, a row across it for each place along the sides; their `diffuse` is the
/// light there, 0 to 255. A row's points lie on rectangles around the square's middle, so the
/// rows of two sides meet in the corners.
fn line(ground: &Ground, head: f32) -> Vec<Vertex> {
    let rows = 4 * PIECES;
    let [wide, tall] = evened(ground);
    let mut points = Vec::with_capacity(rows * ACROSS.len());
    for row in 0..rows {
        let along = row as f32 / PIECES as f32;
        let (x, y) = on_edge(along);
        let strength = trail(along, head);
        let width = WIDTH + HEAD_WIDTH * strength;
        let light = TAIL_LIGHT + (1.0 - TAIL_LIGHT) * strength;
        for (across, share) in ACROSS {
            let size = |even: f32| 1.0 + 2.0 * across * width * even;
            let vertex = ground.vertex(0.5 + (x - 0.5) * size(wide), 0.5 + (y - 0.5) * size(tall));
            points.push(Vertex { diffuse: (light * share * 255.0).round() as u32, ..vertex });
        }
    }
    points
}

/// The band the line stays within at its widest: a row across it in each corner.
fn covered(ground: &Ground) -> (Vec<Vertex>, Vec<u16>) {
    let [wide, tall] = evened(ground);
    let points = [0.0, 1.0, 2.0, 3.0].into_iter().map(on_edge).flat_map(|(x, y)| {
        [-1.0, 1.0].map(|across| {
            let size = |even: f32| 1.0 + 2.0 * across * (WIDTH + HEAD_WIDTH) * even;
            ground.vertex(0.5 + (x - 0.5) * size(wide), 0.5 + (y - 0.5) * size(tall))
        })
    });
    (points.collect(), triangles(4, 2))
}

/// The triangles between neighbouring rows of `columns` points, the last row joined to the first.
fn triangles(rows: usize, columns: usize) -> Vec<u16> {
    let mut indices = Vec::with_capacity(rows * (columns - 1) * 6);
    for row in 0..rows {
        let next = (row + 1) % rows;
        for column in 0..columns - 1 {
            let [a, b, c, d] = [row * columns + column, row * columns + column + 1, next * columns + column, next * columns + column + 1].map(|i| i as u16);
            indices.extend([a, b, c, b, d, c]);
        }
    }
    indices
}

/// A dot's colour (0xAARRGGBB) at a light of 0 to 255.
fn tinted(colour: u32, light: u32) -> u32 {
    let channel = |shift: u32| {
        let value = (colour >> shift & 0xff) as f32 * LIGHT * light as f32 / 255.0;
        (value.round().min(255.0) as u32) << shift
    };
    0xff00_0000 | channel(16) | channel(8) | channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square as the game draws it, seen at a slant.
    fn corners() -> [Vertex; 4] {
        let ground = Ground { origin: [100.0, 200.0, 0.7, 1.0], right: [60.0, -10.0, 0.01, 0.02], down: [5.0, 40.0, -0.02, -0.1] };
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(x, y)| ground.vertex(x, y))
    }

    #[test]
    fn the_ground_goes_through_the_corners() {
        let corners = corners();
        let ground = Ground::new(&corners);
        // The third corner is not among those it is made from.
        let far = ground.vertex(1.0, 1.0);
        assert!((far.x - corners[2].x).abs() < 1e-3 && (far.y - corners[2].y).abs() < 1e-3);
        assert!((far.z - corners[2].z).abs() < 1e-5 && (far.rhw - corners[2].rhw).abs() < 1e-5);
    }

    #[test]
    fn a_square_cut_by_the_edge_is_not_whole() {
        let mut square = corners();
        assert!(whole(&square, [0, 0, 640, 480]));
        assert!(!whole(&square, [0, 0, 150, 480]));
        square[0].x = 0.64;
        square[3].x = 0.64;
        assert!(!whole(&square, [0, 0, 640, 480]));
    }

    #[test]
    fn the_trails_are_brightest_at_their_heads_and_unbroken() {
        for head in [0.0, 0.7, 1.95] {
            assert!((trail(head, head) - 1.0).abs() < 1e-5);
            assert!((trail(head + TRAIL, head) - 1.0).abs() < 1e-5);
            let steps = 4000;
            for i in 0..steps {
                let at = |i: i32| trail(i as f32 * 4.0 / steps as f32, head);
                assert!((0.0..=1.0).contains(&at(i)));
                assert!((at(i + 1) - at(i)).abs() < 0.02, "a jump at {i}");
            }
        }
    }

    #[test]
    fn the_heads_move_a_dot_a_tick() {
        assert!((head(1, 0.0) - 0.08).abs() < 1e-6);
        assert!((head(1, 0.5) - 0.12).abs() < 1e-6);
        assert!((head(25, 0.0)).min(TRAIL - head(25, 0.0)) < 1e-6);
    }

    #[test]
    fn the_edge_is_closed_and_the_mesh_whole() {
        assert_eq!(on_edge(0.0), (1.0, 0.0));
        assert_eq!(on_edge(1.0), (1.0, 1.0));
        assert_eq!(on_edge(2.0), (0.0, 1.0));
        assert_eq!(on_edge(3.0), (0.0, 0.0));
        let points = line(&Ground::new(&corners()), 0.3);
        assert_eq!(points.len(), 4 * PIECES * ACROSS.len());
        assert!(triangles(4 * PIECES, ACROSS.len()).iter().all(|&i| (i as usize) < points.len()));
    }

    #[test]
    fn the_line_stays_within_what_it_covers() {
        let ground = Ground::new(&corners());
        let (band, triangles) = covered(&ground);
        assert_eq!((band.len(), triangles.len()), (8, 24));
        let within = |p: &Vertex| {
            triangles.chunks(3).any(|t| {
                let [a, b, c] = [0, 1, 2].map(|i| &band[t[i] as usize]);
                let side = |a: &Vertex, b: &Vertex| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
                let sides = [side(a, b), side(b, c), side(c, a)];
                sides.iter().all(|s| *s >= -0.1) || sides.iter().all(|s| *s <= 0.1)
            })
        };
        assert!([0.0, 0.5, 1.0, 1.7].into_iter().all(|head| line(&ground, head).iter().all(within)));
    }

    #[test]
    fn the_light_takes_the_dots_colour() {
        assert_eq!(tinted(0xff82_4714, 0), 0xff00_0000);
        assert_eq!(tinted(0xff20_1008, 255), 0xff40_2010);
        assert_eq!(tinted(0xff82_4714, 255), 0xffff_8e28);
    }
}
