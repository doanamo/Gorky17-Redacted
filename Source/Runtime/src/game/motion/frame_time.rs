//! frame_time.rs: everything between ticks blended at the time of the display's refresh, not at
//! the moment the drawing happens to start.
//!
//! The game ticks on a fixed grid (its tick timer: tick n is due n / 30 s after the timer's
//! start) and, just before each drawing, takes the fraction of a tick from its clock
//! (`main_loop`: ((clock - TICK_ZERO) × TICK_RATE) mod 1). The characters' animation and every
//! blend in this folder read that fraction. But a drawing starts after `Flip` has waited for a
//! refresh, the game thread has woken, the window's messages are handled and, on some frames, a
//! whole tick has run, so it starts a varying time after the refresh, while the display shows
//! the frames at even intervals. Blended at the drawing's time, a steady move draws uneven
//! steps: a battle's edge scroll (23 pixels a tick) goes 9.9 to 13.2 pixels a frame, not 11.5.
//!
//! **Instead** the fraction is worked out the game's way from the time of the refresh the last
//! `Flip` waited for (ddraw.rs, `frame_at`: the display link's own timestamp, or the timer's
//! refresh), so frames are blended at evenly spaced times, a constant time behind; after the
//! drawing the game's own value is put back. When the tick the game ran last fell between the
//! refresh and the drawing, the fraction is 0 (that tick as it is). A refresh more than a tick
//! before the drawing (a slow frame), and the game's fixed 1.0 (no blending), keep the game's
//! fraction. Deterministic runs keep it too (their clock moves only when read).
//! `--fraction-at-draw` turns this off.

use bridge::program::{TICK_FRACTION, TICK_RATE, TICK_ZERO, TIMER_START, TIMER_TICKS};
use std::cell::Cell;

thread_local! {
    /// The game's own fraction while the drawing uses the refresh's.
    static GAME_FRACTION: Cell<Option<f32>> = const { Cell::new(None) };
}

/// The fraction at the refresh `at` (clock seconds), with the clock at `now`, the fraction's
/// zero `zero`, the tick timer's start `start`, `rate` ticks a second and `ticks` given so far;
/// None to keep the game's.
fn fraction_at(at: f64, now: f64, zero: f64, start: f64, rate: f64, ticks: u32) -> Option<f32> {
    if !(rate > 0.0) || at > now || now - at > 1.0 / rate {
        return None;
    }
    // The refresh came before the last tick was due: that tick as it is.
    if ((at - start) * rate).floor() < ticks as f64 {
        return Some(0.0);
    }
    Some(((at - zero) * rate).rem_euclid(1.0) as f32)
}

/// Before the drawing (ui_mouse.rs, `draw_screen`, before the camera reads the fraction).
pub fn before_draw() {
    let s = crate::state();
    let game = TICK_FRACTION.get();
    let Some(at) = s.frame_at.filter(|_| !s.fraction_at_draw && game != 1.0) else {
        return;
    };
    let now = s.clock.now().as_secs_f64();
    if let Some(f) = fraction_at(at.as_secs_f64(), now, TICK_ZERO.get(), TIMER_START.get(), TICK_RATE.get() as f64, TIMER_TICKS.get()) {
        GAME_FRACTION.with(|g| g.set(Some(game)));
        TICK_FRACTION.set(f);
    }
}

/// After the drawing: the game's own fraction back.
pub fn after_draw() {
    if let Some(f) = GAME_FRACTION.with(Cell::take) {
        TICK_FRACTION.set(f);
    }
}

#[cfg(test)]
mod tests {
    use super::fraction_at;

    #[test]
    fn the_refresh_s_time_gives_the_fraction() {
        // Timer and fraction from 10 s, 30 ticks a second; 3 ticks given (the last due at 10.1 s).
        let f = |at: f64, now: f64| fraction_at(at, now, 10.0, 10.0, 30.0, 3);
        // A refresh a third of a tick after the last tick, drawn later: a third, not later.
        assert!((f(10.1 + 1.0 / 90.0, 10.1 + 2.0 / 90.0).unwrap() - 1.0 / 3.0).abs() < 1e-5);
        // The tick fell between the refresh and the drawing: that tick.
        assert_eq!(f(10.099, 10.101), Some(0.0));
        // A refresh more than a tick old, or after the drawing: the game's own.
        assert_eq!(f(10.10, 10.15), None);
        assert_eq!(f(10.11, 10.105), None);
    }
}
