//! area_markers.rs: the pulsing markers on places to examine or use (the four arrows pointing
//! in, shown while a hero is near) grow and shrink smoothly at any frame rate.
//!
//! **The original:** each active area's late draw (`active_area_draw`, f_004bd640) sets the pulse
//! from the clock, so it moves on every drawn frame, but draws `strzalki.3df` through
//! `draw_sprite` in whole pixels of the 640×480 picture: its size is the pulse times 35,
//! truncated (17 to 35), and its corner the area's point less half of that. The size changes
//! by a pixel about every 30 ms, so at 60 frames a second or more the marker grows in steps
//! about 30 times a second, and each step is several screen pixels at the window's size; its
//! corner moves by a pixel every other step, so it also wobbles around its point.
//!
//! **How:** the game's draw runs as it is; its `draw_sprite` call (`AREA_MARKER_SPRITE`) is
//! marked, and ddraw.rs hands the quad it draws to `scale`, which stretches it about the area's
//! point to the pulse's exact size (Metal only). Its brightness already follows the pulse every
//! frame. A quad the game clipped at the screen's edge is left as it is.
//! `--no-smooth-markers` turns this off (the original).

use std::cell::Cell;

use crate::render::renderer::Vertex;
use bridge::location::{AREA_MARKER_PULSE, AREA_MARKER_SIZE};

/// A marker being drawn: what the game asked for and the size to draw it at.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Marker {
    /// The corner `draw_sprite` was given, in pixels.
    x: i32,
    y: i32,
    /// Its whole-pixel size.
    size: i32,
    /// The size the pulse gives.
    exact: f32,
}

thread_local! {
    /// Inside the marker's `draw_sprite`, run by `draw`.
    static MARKER: Cell<Option<Marker>> = const { Cell::new(None) };
}

/// For the hook on `draw_sprite` at `AREA_MARKER_SPRITE`: runs the game's draw (`original`)
/// with the marker's quad marked for `scale`.
pub fn draw(x: i32, y: i32, size: i32, original: impl FnOnce()) {
    if crate::state().whole_pixel_markers || size <= 0 {
        return original();
    }
    let exact = AREA_MARKER_PULSE.get() * AREA_MARKER_SIZE.get();
    MARKER.with(|m| m.set(Some(Marker { x, y, size, exact })));
    original();
    MARKER.with(|m| m.set(None));
}

/// For ddraw.rs, at every draw: the marker's quad stretched about its point to its exact size.
pub fn scale(vertices: &mut [Vertex]) {
    if let Some(marker) = MARKER.with(Cell::get) {
        stretch(marker, vertices);
    }
}

/// Stretches the quad `draw_sprite` drew for `marker` about the area's point (the corner plus
/// half the whole-pixel size, as the game took it off) to the exact size; any offset
/// `draw_sprite` gives its vertices is kept. A quad not as big as asked (clipped) is left.
fn stretch(marker: Marker, vertices: &mut [Vertex]) {
    let bounds = |of: fn(&Vertex) -> f32| {
        vertices.iter().map(of).fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
    };
    let (xs, ys) = (bounds(|v| v.x), bounds(|v| v.y));
    let size = marker.size as f32;
    let whole = |(lo, hi): (f32, f32)| (hi - lo - size).abs() < 0.01;
    if vertices.is_empty() || !whole(xs) || !whole(ys) || !marker.exact.is_finite() || marker.exact <= 0.0 {
        return;
    }
    let ratio = marker.exact / size;
    // The point: the corner plus half the size in whole pixels (the game's `size / 2`).
    let point = |corner: i32, lo: f32| (corner + marker.size / 2) as f32 + (lo - corner as f32);
    let (px, py) = (point(marker.x, xs.0), point(marker.y, ys.0));
    let (cx, cy) = (xs.0 + size / 2.0, ys.0 + size / 2.0);
    for v in vertices {
        v.x = px + (v.x - cx) * ratio;
        v.y = py + (v.y - cy) * ratio;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(x: f32, y: f32, size: f32) -> Vec<Vertex> {
        let corner = |x, y| Vertex { x, y, z: 0.0, rhw: 1.0, diffuse: 0, specular: 0, u: 0.0, v: 0.0 };
        vec![corner(x, y), corner(x + size, y), corner(x + size, y + size), corner(x, y + size)]
    }

    fn box_of(v: &[Vertex]) -> (f32, f32, f32, f32) {
        let f = |g: fn(&Vertex) -> f32, max: bool| v.iter().map(g).fold(if max { f32::MIN } else { f32::MAX }, |a, b| if max { a.max(b) } else { a.min(b) });
        (f(|v| v.x, false), f(|v| v.y, false), f(|v| v.x, true), f(|v| v.y, true))
    }

    #[test]
    fn centred_on_the_point_at_the_exact_size() {
        // The game's point (140, 130), size 17.5 truncated to 17: corner (140 - 8, 130 - 8).
        let marker = Marker { x: 132, y: 122, size: 17, exact: 17.5 };
        let mut v = quad(132.0, 122.0, 17.0);
        stretch(marker, &mut v);
        let (l, t, r, b) = box_of(&v);
        assert!((l - (140.0 - 8.75)).abs() < 1e-4 && (r - (140.0 + 8.75)).abs() < 1e-4);
        assert!((t - (130.0 - 8.75)).abs() < 1e-4 && (b - (130.0 + 8.75)).abs() < 1e-4);
    }

    #[test]
    fn keeps_the_offset_of_the_vertices() {
        // Vertices half a pixel up and left of the corner: the point moves with them.
        let marker = Marker { x: 100, y: 50, size: 20, exact: 21.0 };
        let mut v = quad(99.5, 49.5, 20.0);
        stretch(marker, &mut v);
        let (l, t, r, b) = box_of(&v);
        assert!((l - (109.5 - 10.5)).abs() < 1e-4 && (r - (109.5 + 10.5)).abs() < 1e-4);
        assert!((t - (59.5 - 10.5)).abs() < 1e-4 && (b - (59.5 + 10.5)).abs() < 1e-4);
    }

    #[test]
    fn leaves_a_clipped_quad() {
        let marker = Marker { x: -5, y: 10, size: 20, exact: 20.5 };
        let mut v = quad(0.0, 10.0, 15.0);
        let before = box_of(&v);
        stretch(marker, &mut v);
        assert_eq!(box_of(&v), before);
    }
}
