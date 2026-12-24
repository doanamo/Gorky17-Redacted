//! zoom.rs: the location's zoom (Lucky's critical hits, scriptlet `ZOOM`) drawn by the GPU.
//!
//! **The original** (Runtime/Motion.md, "The zoom"): one float, the zoom (`camera::ZOOM`, 1.0 to
//! 2.0), moved toward its target once per tick by `zoom_step` (`f_0041fe80`) and given to the
//! camera's scale (`camera_set_scale`, `f_004302b0`). The game draws a zoomed frame in one of two
//! ways. If the driver can stretch-blit (`DDCAPS_BLTSTRETCH`), `create_zoom_surface`
//! (`f_00408500`) makes a 640×480 surface; while zoomed, `location_frame` draws the background
//! unscaled into it (only the visible rectangle around the centre, which `camera_update_view`
//! works out in whole pixels) and `zoom_present` (`f_004085c0`) stretches that rectangle over the
//! whole back buffer with one `Blt`: the graphics card's zoom. Otherwise `draw_background_scaled`
//! (`f_0042ff30`) stretches the background on the CPU, at 640×480, nearest neighbour. The 3D
//! characters follow the zoom through the projection either way, and the background's depths are
//! always stretched on the CPU into the 640×480 Z-buffer.
//!
//! **Here:** the background is drawn on the GPU from the whole map (background_plane.rs), and the
//! zoom is only a part of where each map point lies on the screen: `View`, the one place that
//! says it, for the drawing, the shadows and the scenery's light. Nothing else changes with the
//! zoom, so the picture is as sharp and its water as smooth as unzoomed. The zoom also moves
//! between ticks, starting and stopping gently (camera.rs).
//!
//! Where the plane isn't used (`--no-upscale-whole-map`, another filter), ddraw.rs reports
//! `DDCAPS_BLTSTRETCH`, so the game takes the graphics card's way, and the `Blt` is drawn on
//! Metal at the window's resolution with the picture's filter (render/renderer.rs, `stretch`).
//! Its rectangle is in whole pixels, which would put the background up to a pixel (two at 2×)
//! off the characters; `exact_rect` gives the exact one instead, from the camera's scale.
//! `--no-sharp-zoom` keeps the CPU's way (no stretch-blits reported, no plane while zoomed).

use bridge::camera::CAMERA;

/// Where the map lies on the screen: seen from the camera's whole-pixel position `camera` (the
/// map point at the unzoomed picture's corner), zoomed around the frame's middle `centre`.
/// Screen points are game pixels, before the world's shift (camera.rs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub camera: [i32; 2],
    pub centre: [f32; 2],
    pub zoom: f32,
}

impl View {
    /// The game's camera as it draws now.
    pub fn now() -> View {
        let zoom = CAMERA.scale().get();
        View {
            camera: [CAMERA.x().get(), CAMERA.y().get()],
            centre: [(crate::game::widescreen::active() / 2) as f32, 240.0],
            // Below 1 the game draws unzoomed.
            zoom: if zoom.is_finite() { zoom.max(1.0) } else { 1.0 },
        }
    }

    /// How far a map point is pulled to the middle for each pixel it lies off it (0 unzoomed:
    /// written so, an unzoomed point is exactly the camera's plus the screen's).
    pub fn pull(&self) -> f32 {
        1.0 / self.zoom - 1.0
    }

    /// The map point at screen point `at` (the shaders' `map_point`).
    pub fn map_point(&self, at: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|k| self.camera[k] as f32 + at[k] + (at[k] - self.centre[k]) * self.pull())
    }

    /// The screen point of map point `at`.
    pub fn screen_point(&self, at: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|k| {
            let unzoomed = at[k] - self.camera[k] as f32;
            unzoomed + (unzoomed - self.centre[k]) * (self.zoom - 1.0)
        })
    }
}

/// The visible rectangle at `scale` as `camera_update_view` (f_00430070) works it out: for each
/// axis, half the screen minus half the screen divided by the scale, truncated (`_ftol`), at
/// least 0; the far edge the same distance from the other side, at most the last pixel.
#[cfg(test)]
fn game_rect(scale: f32) -> [u32; 4] {
    game_rect_of(640, scale)
}

/// The same for a frame `width` pixels wide (widescreen.rs).
fn game_rect_of(width: u32, scale: f32) -> [u32; 4] {
    let near = |half: f64| (half - half / scale as f64).max(0.0) as u32;
    let (x, y) = (near((width / 2) as f64), near(240.0));
    [x, y, (width - x).min(width - 1), (480 - y).min(479)]
}

/// The exact rectangle (fractions of a pixel) for a `Blt`'s source rectangle `rect`, if it is the
/// zoom's view at the camera's scale; None for any other rectangle.
pub fn exact_rect(rect: [u32; 4]) -> Option<[f32; 4]> {
    let scale = CAMERA.scale().get();
    // The frame's width: 640, or wider (widescreen.rs; a narrow battle is zoomed beyond 2).
    let width = crate::game::widescreen::active();
    if !(scale > 1.0 && scale <= 4.0) || game_rect_of(width, scale) != rect {
        return None;
    }
    let half = (width / 2) as f32;
    let (w, h) = (half / scale, 240.0 / scale);
    Some([half - w, 240.0 - h, half + w, 240.0 + h])
}

#[cfg(test)]
mod tests {
    use super::{View, game_rect, game_rect_of};

    #[test]
    fn a_view_zooms_around_the_middle() {
        let view = View { camera: [1237, 48], centre: [427.0, 240.0], zoom: 1.5 };
        assert_eq!(view.map_point([427.0, 240.0]), [1664.0, 288.0]);
        assert_eq!(view.map_point([577.0, 240.0])[0].round(), 1764.0);
        let there = view.screen_point(view.map_point([10.0, 470.0]));
        assert!((there[0] - 10.0).abs() < 1e-2 && (there[1] - 470.0).abs() < 1e-2, "{there:?}");
        // Unzoomed, exactly the camera's position further.
        let still = View { zoom: 1.0, ..view };
        assert_eq!(still.map_point([10.3, 470.7]), [1247.3, 518.7]);
        assert_eq!(still.screen_point([1247.0, 518.0]), [10.0, 470.0]);
    }

    #[test]
    fn zoom_rectangles_as_the_game_truncates_them() {
        assert_eq!(game_rect(2.0), [160, 120, 480, 360]);
        assert_eq!(game_rect(1.5), [106, 80, 534, 400]);
        // Just above 1: the near edge truncates to 0, the far one stops at the last pixel.
        assert_eq!(game_rect(1.001), [0, 0, 639, 479]);
        // 854 wide, a 640 battle zoomed to fit (widescreen.rs): 107 pixels off each side.
        assert_eq!(game_rect_of(854, 1.334375), [107, 60, 747, 420]);
    }
}
