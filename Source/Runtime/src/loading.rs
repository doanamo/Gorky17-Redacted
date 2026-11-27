//! The loading screen's spinner stays up for at least two full turns.
//!
//! The game draws a loading animation from a second thread (`loading_animation_thread`,
//! `f_00410f50`: one frame every 20 ms, frame number = a counter at 0x54c794 modulo the
//! animation's frame count at 0x54c530) and takes it down as soon as the loading is done
//! (`stop_loading_animation`, `f_004110a0`). On a fast Mac that is so soon that the spinner
//! flashes by. Two replacement hooks (Source/Native/hooks.txt) fix that:
//! - `start_loading_animation` (`f_00410ef0`) notes the counter;
//! - `stop_loading_animation` waits, letting the thread run, until the counter has moved on by
//!   two times the frame count (two full turns), then lets the original stop the thread.
//!
//! The wait is fake in the sense that loading is already done; only the picture is kept. It uses
//! `Sleep` (threads.rs), so in deterministic runs it takes virtual time, no real time.

use bridge::raw::{rd8, rd32, wr8};
use std::sync::atomic::{AtomicU32, Ordering};

/// The animation's frame counter (the thread adds one every 20 ms).
const COUNTER: u32 = 0x0054_c794;
/// Number of frames of the loaded animation (0 if none).
const FRAMES: u32 = 0x0054_c530;
/// The loaded animation (0 if none).
const ANIMATION: u32 = 0x0054_c528;
/// "The thread is alive".
const ALIVE: u32 = 0x0054_c790;
/// "Drawing enabled".
const DRAWING: u32 = 0x0054_c78b;
/// How many full turns of the animation to show at least.
const TURNS: u32 = 2;
/// The longest the wait may take, in loop passes of 20 ms (10 s), in case the thread cannot run.
const MAX_PASSES: u32 = 500;

/// The counter when the animation was started.
static START: AtomicU32 = AtomicU32::new(0);

/// `start_loading_animation` has been called. Always lets the original run.
pub fn start() -> bool {
    START.store(rd32(COUNTER), Ordering::Relaxed);
    false
}

/// `stop_loading_animation` has been called: waits for two full turns, then lets the original run.
pub fn stop() -> bool {
    let frames = rd32(FRAMES);
    if rd8(ALIVE) == 0 || rd32(ANIMATION) == 0 || frames == 0 || frames > 10_000 {
        return false;
    }
    let target = START.load(Ordering::Relaxed).wrapping_add(TURNS * frames);
    let mut passes = 0;
    if crate::state().trace {
        eprintln!("  loading animation: {frames} frames, counter {} -> {target}, drawing {}", rd32(COUNTER), rd8(DRAWING));
    }
    // Draw while we wait (the loading functions may have left drawing off); the original
    // function switches it off again.
    wr8(DRAWING, 1);
    while (target.wrapping_sub(rd32(COUNTER)) as i32) > 0 && rd8(ALIVE) != 0 && passes < MAX_PASSES {
        crate::threads::sleep(20);
        passes += 1;
    }
    false
}
