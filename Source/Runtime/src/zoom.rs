//! zoom.rs: the location's zoom (Lucky's critical hits, scriptlet `ZOOM`) drawn by the GPU.
//!
//! **The original** (Source/Runtime/RESULTS.md, "The zoom"): one float, the zoom (1.0 to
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
//! **Here:** on the Direct3D path ddraw.rs reports `DDCAPS_BLTSTRETCH`, so the game takes the
//! graphics card's way, and the `Blt` is drawn on Metal at the window's resolution with the
//! picture's filter (direct3d.rs, `stretch`). Its rectangle is in whole pixels, which would
//! put the background up to a pixel (two at 2×) off the characters; `exact_rect` gives the
//! exact one instead, from the camera's scale. The zoom also moves between ticks (camera.rs).
//! `--software-zoom` keeps the CPU's way (no stretch-blits reported).

use crate::cpu::rd32;

/// The camera's scale (camera object 0x54c100, +0x54, a float): the zoom the frame is drawn at.
const CAMERA_SCALE: u32 = 0x0054_c154;
/// The game's zoom (a float, 1.0 to 2.0): `location_frame` gives it to the camera every frame.
pub const ZOOM: u32 = 0x0051_eccc;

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
    let scale = f32::from_bits(rd32(CAMERA_SCALE));
    // The frame's width: 640, or wider (widescreen.rs; a narrow battle is zoomed beyond 2).
    let width = crate::widescreen::active();
    if !(scale > 1.0 && scale <= 4.0) || game_rect_of(width, scale) != rect {
        return None;
    }
    let half = (width / 2) as f32;
    let (w, h) = (half / scale, 240.0 / scale);
    Some([half - w, 240.0 - h, half + w, 240.0 + h])
}

#[cfg(test)]
mod tests {
    use super::{game_rect, game_rect_of};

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
