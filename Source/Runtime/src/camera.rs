//! camera.rs: the location's camera drawn between ticks, so scrolling moves on every frame.
//!
//! The game moves its camera only on a tick, 30 a second (`main_loop`, f_00405ca0, counts them
//! in TICKS), but draws on every display refresh in between (`draw_screen`, f_00405e10). So the
//! scenery stood still on every other frame at 60 Hz and then jumped, by whole pixels of
//! uneven size: the jitter while scrolling (Source/Runtime/RESULTS.md, "The camera").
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
//! save, a cut to another place), more than one tick between two drawings, a camera changed
//! outside a tick, and every screen but the location. The screen shake (`location_frame` adds
//! rand() to the position while it draws and puts it back) works on top of the blended
//! position.
//! `--tick-camera` turns this off (the original). `--log-camera` (a study) prints a line per
//! drawing: tick count, fraction, the camera and the position shown.

use crate::cpu::{rd32, wr32, Cpu};
use std::cell::Cell;

const SCREEN: u32 = 0x0053_d0c8; // the current screen: 1 = the location
const TICKS: u32 = 0x0054_c46c; // main_loop counts its ticks here
const FRACTION: u32 = 0x0053_5958; // float: time since the last tick, in ticks (set before drawing)
const CAMERA_X: u32 = 0x0054_c158;
const CAMERA_Y: u32 = 0x0054_c15c;
const BUILD_PROJECTION: u32 = 0x0042_cf60; // camera_build_projection
/// A larger move in one tick is a cut, not scrolling (the fastest edge scroll moves about 15).
const JUMP: i32 = 64;

#[derive(Clone, Copy, Default)]
struct Track {
    /// The tick count at the last drawing; None before the first.
    tick: Option<u32>,
    /// The camera after the tick before the last one, and after the last one.
    previous: (i32, i32),
    current: (i32, i32),
    /// The position shown by the drawing in progress (to put the tick's back afterwards).
    shown: Option<(i32, i32)>,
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
    if (t.current.0 - t.previous.0).abs() > JUMP || (t.current.1 - t.previous.1).abs() > JUMP {
        t.previous = t.current;
    }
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
    }
    if let Some((first, last)) = s.log_objects.filter(|_| screen == 1) {
        if (first..=last).contains(&t.draws) {
            crate::studies::log_objects(t.draws, tick);
        }
    }
    if s.log_camera {
        let ms = START.with(|s| s.elapsed().as_secs_f64() * 1000.0);
        eprintln!(
            "gorky17: camera: draw {} ms {ms:.1} screen {screen} tick {tick} fraction {fraction:.3} camera {},{} shown {},{}",
            t.draws, now.0, now.1, shown.0, shown.1
        );
    }
    if screen == 1 {
        // The characters between ticks too (characters.rs), after the study saw the game's values.
        crate::characters::before_draw(tick, fraction, !s.tick_characters);
        // The facing arrows' pulse by game time, not by frame (facing_arrows.rs).
        if !s.frame_arrows {
            crate::facing_arrows::before_draw(tick, fraction);
        }
    }
    TRACK.with(|c| c.set(t));
}

/// After `draw_screen`'s original: the tick's position back, with its projection.
pub fn after_draw(c: &mut Cpu) {
    crate::characters::after_draw();
    let mut t = TRACK.with(Cell::get);
    if let Some(shown) = t.shown.take() {
        if camera() == shown {
            wr32(CAMERA_X, t.current.0 as u32);
            wr32(CAMERA_Y, t.current.1 as u32);
            crate::call_guest(c, BUILD_PROJECTION, &[]);
        } else {
            // The drawing moved the camera itself: keep that, and start again from it.
            t.previous = camera();
            t.current = t.previous;
        }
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
