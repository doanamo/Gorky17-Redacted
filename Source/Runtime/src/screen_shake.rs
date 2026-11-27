//! screen_shake.rs: the screen shake lasts as long and moves as fast at any frame rate.
//!
//! **The original:** `shake_start` (f_004205a0) sets a counter (SHAKE, 0x59286c). Three things
//! call it: the scriptlet command `EARTHQUAKE(n)` (`run_scriptlet_command`, f_004763f0; used
//! by `01_port_wybuch`, 50, and the hotel doors' rocket, 10) and the battle attack of kind 27
//! (`attack_effect_start`, f_004863c0, for `attack_sq_life` frames). While it is not zero,
//! `location_frame` (f_004205b0) saves the camera and the no-clamp flag (NO_CLAMP, so
//! `camera_move_to` and `camera_update_view` let the position past the map's edge), adds
//! `rand()%6` to x and to y (`rand()%4` once the counter is 10 or less), draws, puts the
//! camera back and **takes one from the counter: once per drawn frame**. So the shake is as
//! long as the game draws fast: `EARTHQUAKE(50)` lasts 1.7 s at 30 frames a second, 0.42 s at
//! 120, and jitters four times as fast, a blur nobody sees.
//!
//! **How:** the counter goes down once per **tick** (30 a second), counted at each drawing of
//! the location from the ticks since the last one (ticks while another screen is shown don't
//! count, as the original doesn't draw the location then). Each tick gets an offset in the
//! original's range from the tick count (no `rand()` call, so the game's random numbers no
//! longer depend on the frame rate either), and the offset shown is blended between the last
//! two ticks' by the game's fraction. While the game draws, the counter reads 0 (so
//! `location_frame` adds nothing and takes nothing), the camera has our offset and the flag
//! is set as the original sets it; afterwards all three are put back.
//! `--frame-shake` turns this off (the original).

use bridge::raw::{rd32, rd8, wr32, wr8};
use std::cell::Cell;

const SHAKE: u32 = 0x0059_286c; // the shake's counter (`shake_start`)
const NO_CLAMP: u32 = 0x0059_283d; // byte: the camera may go past the map's edge
const CAMERA_X: u32 = 0x0054_c158;
const CAMERA_Y: u32 = 0x0054_c15c;

#[derive(Clone, Copy, Default)]
struct Shake {
    /// The tick the counter was last counted down to; None while there is no shake.
    tick: Option<u32>,
    /// What the drawing in progress changed: the counter, the flag, and the camera it showed
    /// with the one it had before.
    counter: u32,
    flag: u8,
    shown: Option<((i32, i32), (i32, i32))>,
}

thread_local! {
    static SHAKE_STATE: Cell<Shake> = Cell::new(Shake::default());
}

/// The original's range for a counter: 0..6 above 10, 0..4 from 10 down.
fn range(counter: u32) -> u32 {
    if counter > 10 { 6 } else { 4 }
}

/// A tick's offset: two numbers in 0..range from the tick count (a hash, the same every run).
fn offset(tick: u32, counter: u32) -> (i32, i32) {
    let mut h = tick.wrapping_mul(0x9e37_79b9) ^ 0x85eb_ca6b;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    let r = range(counter);
    ((h % r) as i32, ((h >> 16) % r) as i32)
}

/// The offset shown at `tick + fraction`: the last tick's blended to this tick's.
fn shown_offset(tick: u32, counter: u32, fraction: f32) -> (i32, i32) {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 1.0 };
    let previous = offset(tick.wrapping_sub(1), counter + 1);
    let current = offset(tick, counter);
    let one = |a: i32, b: i32| (a as f32 + (b - a) as f32 * f).round() as i32;
    (one(previous.0, current.0), one(previous.1, current.1))
}

/// Before every `draw_screen` (camera.rs, after the camera's own blending); `location` is
/// whether it draws the location.
pub fn before_draw(tick: u32, fraction: f32, location: bool) {
    let mut s = SHAKE_STATE.with(Cell::get);
    s.shown = None;
    let mut counter = rd32(SHAKE);
    if !location || counter == 0 {
        s.tick = None;
        SHAKE_STATE.with(|c| c.set(s));
        return;
    }
    if let Some(last) = s.tick {
        counter = counter.saturating_sub(tick.wrapping_sub(last).min(counter));
        wr32(SHAKE, counter);
    }
    s.tick = Some(tick);
    if counter != 0 {
        let camera = (rd32(CAMERA_X) as i32, rd32(CAMERA_Y) as i32);
        let (dx, dy) = shown_offset(tick, counter, fraction);
        let shown = (camera.0 + dx, camera.1 + dy);
        if crate::state().log_camera {
            eprintln!("gorky17: shake: tick {tick} fraction {fraction:.3} counter {counter} offset {dx},{dy}");
        }
        s.counter = counter;
        s.flag = rd8(NO_CLAMP);
        s.shown = Some((shown, camera));
        wr32(SHAKE, 0);
        wr8(NO_CLAMP, 1);
        wr32(CAMERA_X, shown.0 as u32);
        wr32(CAMERA_Y, shown.1 as u32);
    }
    SHAKE_STATE.with(|c| c.set(s));
}

/// After `draw_screen` (camera.rs, before the camera's own): puts back what `before_draw`
/// changed. True: the camera was moved back (its projection is to be built again).
pub fn after_draw() -> bool {
    let mut s = SHAKE_STATE.with(Cell::get);
    let Some((shown, camera)) = s.shown.take() else { return false };
    SHAKE_STATE.with(|c| c.set(s));
    // A shake started while drawing (not seen) wins over ours.
    if rd32(SHAKE) == 0 {
        wr32(SHAKE, s.counter);
    }
    wr8(NO_CLAMP, s.flag);
    if (rd32(CAMERA_X) as i32, rd32(CAMERA_Y) as i32) == shown {
        wr32(CAMERA_X, camera.0 as u32);
        wr32(CAMERA_Y, camera.1 as u32);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{offset, shown_offset};

    #[test]
    fn offsets_stay_in_the_original_range() {
        for tick in 0..2000 {
            let (x, y) = offset(tick, 50);
            assert!((0..6).contains(&x) && (0..6).contains(&y));
            let (x, y) = offset(tick, 10);
            assert!((0..4).contains(&x) && (0..4).contains(&y));
        }
    }

    #[test]
    fn offsets_change_from_tick_to_tick() {
        let moves = (0..300).filter(|&t| offset(t, 50) != offset(t + 1, 49)).count();
        assert!(moves > 200, "{moves}");
    }

    #[test]
    fn blends_from_the_last_tick() {
        assert_eq!(shown_offset(100, 30, 0.0), offset(99, 31));
        assert_eq!(shown_offset(100, 30, 1.0), offset(100, 30));
    }
}
