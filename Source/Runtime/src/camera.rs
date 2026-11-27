//! camera.rs: the location's camera drawn between ticks, so scrolling moves on every frame.
//!
//! The game moves its camera only on a tick, 30 a second (`main_loop`, f_00405ca0, counts them
//! in TICKS), but draws on every display refresh in between (`draw_screen`, f_00405e10). So the
//! scenery stood still on every other frame at 60 Hz and then jumped, by whole pixels of
//! uneven size: the jitter while scrolling (RUNTIME.md, "The camera").
//!
//! **How:** the camera's position is two integers (CAMERA_X/CAMERA_Y: the view's top-left in
//! the map, camera object 0x54c100 +0x58/+0x5c). The location's drawing (`location_frame`,
//! f_004205b0, `draw_screen`'s screen 1) reads them and rebuilds the 3D projection from them
//! (`camera_build_projection`, f_0042cf60) on every frame, so the scenery and the characters
//! follow whatever they hold while it draws. Before each drawing we remember where the camera
//! was after the last two ticks and set it to the point between them that the time since the
//! last tick gives (the game's own fraction, FRACTION, which it sets before drawing:
//! `previous + (current - previous) × fraction`, rounded to whole pixels); afterwards the
//! tick's position is put back and the projection rebuilt from it, so the game's decisions see
//! exactly what they saw before. The picture is up to one tick behind the game, as the
//! characters' own animation already is (`animation_blend`, f_0044fdc0, reads the same
//! fraction).
//!
//! **Not blended:** a move of more than JUMP pixels in one tick (a new location, a loaded
//! save, a cut to another place), a change of the map's size (another location), more than one tick between two drawings, a camera changed
//! outside a tick, and every screen but the location. The screen shake (screen_shake.rs, or
//! with `--frame-shake` the original's, which `location_frame` adds while it draws and puts
//! back) works on top of the blended position.
//! **The zoom** (zoom.rs, 0x51eccc, moved once per tick by `zoom_step`) is blended the same way,
//! in fractions: `location_frame` gives it to the camera's scale every frame and the projection
//! divides by it, so while the game draws, the zoom is the value between the last two ticks;
//! afterwards the tick's is put back, into the camera's scale too. A change of more than
//! ZOOM_JUMP in one tick is a cut; a cut of the position or the map is a cut of the zoom too,
//! and the other way round.
//! `--tick-camera` turns this off (the original). `--log-camera` (a study) prints a line per
//! drawing: tick count, fraction, the camera and the position shown.

use bridge::raw::{rd32, wr32, Cpu};
use std::cell::Cell;

const SCREEN: u32 = 0x0053_d0c8; // the current screen: 1 = the location
const TICKS: u32 = 0x0054_c46c; // main_loop counts its ticks here
const FRACTION: u32 = 0x0053_5958; // float: time since the last tick, in ticks (set before drawing)
const CAMERA_X: u32 = 0x0054_c158;
const CAMERA_Y: u32 = 0x0054_c15c;
const BUILD_PROJECTION: u32 = 0x0042_cf60; // camera_build_projection
const SET_SCALE: u32 = 0x0043_02b0; // camera_set_scale (thiscall: scale, clamp the position)
const CAMERA: u32 = 0x0054_c100;
/// A larger move in one tick is a cut, not scrolling (the fastest edge scroll moves about 15).
const JUMP: i32 = 64;
/// A larger zoom change in one tick is a cut too (the whole range is 1.0 to 2.0).
const ZOOM_JUMP: f32 = 0.5;

#[derive(Clone, Copy, Default)]
struct Track {
    /// The tick count at the last drawing; None before the first.
    tick: Option<u32>,
    /// The camera after the tick before the last one, and after the last one.
    previous: (i32, i32),
    current: (i32, i32),
    /// The position shown by the drawing in progress (to put the tick's back afterwards).
    shown: Option<(i32, i32)>,
    /// The zoom (zoom.rs) the same way: after the last two ticks, and as shown.
    zoom_previous: f32,
    zoom_current: f32,
    zoom_shown: Option<f32>,
    /// The map's size at the last drawing (camera +0x68/+0x6c): another map is a cut.
    map: (i32, i32),
    draws: u64,
}

thread_local! {
    static TRACK: Cell<Track> = Cell::new(Track::default());
    static START: std::time::Instant = std::time::Instant::now();
}

fn camera() -> (i32, i32) {
    (rd32(CAMERA_X) as i32, rd32(CAMERA_Y) as i32)
}

fn blend(previous: (i32, i32), current: (i32, i32), fraction: f32) -> (i32, i32) {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
    let one = |a: i32, b: i32| (a as f32 + (b - a) as f32 * f).round() as i32;
    (one(previous.0, current.0), one(previous.1, current.1))
}

/// Before `draw_screen`'s original runs: sets the camera to the blended position.
pub fn before_draw() {
    let s = crate::state();
    let mut t = TRACK.with(Cell::get);
    t.draws += 1;
    t.shown = None;
    let tick = rd32(TICKS);
    let now = camera();
    let zoom = f32::from_bits(rd32(crate::zoom::ZOOM));
    t.zoom_shown = None;
    match t.tick {
        Some(last) if tick == last.wrapping_add(1) => {
            t.zoom_previous = t.zoom_current;
            t.zoom_current = zoom;
        }
        Some(last) if tick == last && zoom == t.zoom_current => {}
        _ => {
            t.zoom_previous = zoom;
            t.zoom_current = zoom;
        }
    }
    match t.tick {
        Some(last) if tick == last.wrapping_add(1) => {
            t.previous = t.current;
            t.current = now;
        }
        Some(last) if tick == last && now == t.current => {}
        // The first drawing, several ticks at once, or the camera moved without a tick.
        _ => {
            t.previous = now;
            t.current = now;
        }
    }
    t.tick = Some(tick);
    // A cut in either the position or the zoom, or another map, is a cut in both: the battle's
    // end showed the location's first frame at the battle's zoom (1.36 for a 640 map zoomed to
    // fit at 854, widescreen.rs) blending to 1.0, as the camera jumped.
    let map = (rd32(CAMERA + 0x68) as i32, rd32(CAMERA + 0x6c) as i32);
    let jump = (t.current.0 - t.previous.0).abs() > JUMP || (t.current.1 - t.previous.1).abs() > JUMP;
    if jump || (t.zoom_current - t.zoom_previous).abs() > ZOOM_JUMP || map != t.map {
        t.previous = t.current;
        t.zoom_previous = t.zoom_current;
    }
    t.map = map;
    let fraction = f32::from_bits(rd32(FRACTION));
    let screen = rd32(SCREEN);
    let mut shown = now;
    if !s.tick_camera && screen == 1 {
        shown = blend(t.previous, t.current, fraction);
        if shown != now {
            wr32(CAMERA_X, shown.0 as u32);
            wr32(CAMERA_Y, shown.1 as u32);
            t.shown = Some(shown);
        }
        // The zoom: `location_frame` gives it to the camera's scale and the projection divides
        // by it, so the background and the characters follow.
        let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
        let zoom_shown = t.zoom_previous + (t.zoom_current - t.zoom_previous) * f;
        if zoom_shown != zoom {
            wr32(crate::zoom::ZOOM, zoom_shown.to_bits());
            t.zoom_shown = Some(zoom_shown);
        }
    }
    if let Some((first, last)) = s.log_objects.filter(|_| screen == 1) {
        if (first..=last).contains(&t.draws) {
            crate::studies::log_objects(t.draws, tick);
        }
    }
    if s.log_camera {
        let ms = START.with(|s| s.elapsed().as_secs_f64() * 1000.0);
        // The camera object's visible size (+0x60/+0x64) and the map's size (+0x68/+0x6c), which
        // camera_move_to clamps the position to (widescreen study).
        let (view_w, view_h) = (rd32(CAMERA + 0x60) as i32, rd32(CAMERA + 0x64) as i32);
        let (map_w, map_h) = (rd32(CAMERA + 0x68) as i32, rd32(CAMERA + 0x6c) as i32);
        eprintln!(
            "gorky17: camera: draw {} ms {ms:.1} screen {screen} tick {tick} fraction {fraction:.3} camera {},{} shown {},{} zoom {zoom:.4} shown {:.4} view {view_w}x{view_h} map {map_w}x{map_h}",
            t.draws, now.0, now.1, shown.0, shown.1, t.zoom_shown.unwrap_or(zoom)
        );
    }
    if screen == 1 {
        // The characters between ticks too (characters.rs).
        crate::characters::before_draw(tick, fraction, !s.tick_characters);
        crate::effects::before_draw(tick, fraction, !s.tick_effects);
        // The facing arrows' pulse by game time, not by frame (facing_arrows.rs).
        if !s.frame_arrows {
            crate::facing_arrows::before_draw(tick, fraction);
        }
        // The side popups' and the level-up screen's slide (popup_slide.rs).
        if !s.original_popup_slide {
            crate::popup_slide::before_draw(fraction);
        }
    }
    // The screen shake by game time, on top of the position shown (screen_shake.rs).
    if !s.frame_shake {
        crate::screen_shake::before_draw(tick, fraction, screen == 1);
    }
    TRACK.with(|c| c.set(t));
}

/// After `draw_screen`'s original: the tick's position back, with its projection.
pub fn after_draw(c: &mut Cpu) {
    crate::characters::after_draw();
    crate::effects::after_draw();
    crate::popup_slide::after_draw();
    let mut t = TRACK.with(Cell::get);
    // The shake's offset off first, so the position below is the one this file showed.
    let mut rebuild = crate::screen_shake::after_draw();
    if let Some(shown) = t.zoom_shown.take() {
        if f32::from_bits(rd32(crate::zoom::ZOOM)) == shown {
            // The tick's zoom back, into the camera's scale too (without clamping its position).
            wr32(crate::zoom::ZOOM, t.zoom_current.to_bits());
            c.ecx = CAMERA;
            bridge::raw::call_guest(c, SET_SCALE, &[t.zoom_current.to_bits(), 0]);
            rebuild = true;
        } else {
            t.zoom_previous = f32::from_bits(rd32(crate::zoom::ZOOM));
            t.zoom_current = t.zoom_previous;
        }
    }
    if let Some(shown) = t.shown.take() {
        if camera() == shown {
            wr32(CAMERA_X, t.current.0 as u32);
            wr32(CAMERA_Y, t.current.1 as u32);
            rebuild = true;
        } else {
            // The drawing moved the camera itself: keep that, and start again from it.
            t.previous = camera();
            t.current = t.previous;
        }
    }
    if rebuild {
        bridge::raw::call_guest(c, BUILD_PROJECTION, &[]);
    }
    TRACK.with(|c| c.set(t));
}

#[cfg(test)]
mod tests {
    use super::blend;

    #[test]
    fn blends_and_rounds() {
        assert_eq!(blend((1000, 50), (1005, 50), 0.0), (1000, 50));
        assert_eq!(blend((1000, 50), (1005, 50), 0.5), (1003, 50));
        assert_eq!(blend((1000, 50), (1005, 46), 1.0), (1005, 46));
        assert_eq!(blend((1000, 50), (995, 50), 0.5), (998, 50));
        assert_eq!(blend((1000, 50), (1005, 50), 7.0), (1005, 50));
        assert_eq!(blend((1000, 50), (1005, 50), f32::NAN), (1005, 50));
    }
}
