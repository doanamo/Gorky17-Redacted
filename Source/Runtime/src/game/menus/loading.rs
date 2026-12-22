//! The loading screen's spinner stays up for at least two full turns.
//!
//! The game draws a loading animation from a second thread (`loading_animation_thread`,
//! `f_00410f50`: one frame every 20 ms, frame number = a counter modulo the animation's frame
//! count) and takes it down as soon as the loading is done
//! (`stop_loading_animation`, `f_004110a0`). On a fast Mac that is so soon that the spinner
//! flashes by. Two hooks fix that:
//! - `start_loading_animation` (`f_00410ef0`) notes the counter;
//! - `stop_loading_animation` waits, letting the thread run, until the counter has moved on by
//!   two times the frame count (two full turns), then lets the original stop the thread.
//!
//! The wait is fake in the sense that loading is already done; only the picture is kept. It uses
//! `Sleep` (threads.rs), so in deterministic runs it takes virtual time, no real time.

use bridge::location::{LOADING_ANIMATION, LOADING_COUNTER, LOADING_DRAWING, LOADING_FRAMES, LOADING_THREAD_ALIVE};
use bridge::Flow;
use std::sync::atomic::{AtomicU32, Ordering};

/// How many full turns of the animation to show at least.
const TURNS: u32 = 2;
/// The longest the wait may take, in loop passes of 20 ms (10 s), in case the thread cannot run.
const MAX_PASSES: u32 = 500;

/// The counter when the animation was started.
static START: AtomicU32 = AtomicU32::new(0);

/// `start_loading_animation` has been called. Always lets the original run.
pub fn start() -> Flow {
    START.store(LOADING_COUNTER.get(), Ordering::Relaxed);
    Flow::RunOriginal
}

/// `stop_loading_animation` has been called: waits for two full turns, then lets the original run.
pub fn stop() -> Flow {
    if !crate::state().full_loading_spinner {
        return Flow::RunOriginal;
    }
    let frames = LOADING_FRAMES.get();
    if !LOADING_THREAD_ALIVE.get() || LOADING_ANIMATION.get() == 0 || frames == 0 || frames > 10_000 {
        return Flow::RunOriginal;
    }
    let target = START.load(Ordering::Relaxed).wrapping_add(TURNS * frames);
    let mut passes = 0;
    if crate::state().trace_game {
        eprintln!("  loading animation: {frames} frames, counter {} -> {target}, drawing {}", LOADING_COUNTER.get(), LOADING_DRAWING.get() as u8);
    }
    // Draw while we wait (the loading functions may have left drawing off); the original
    // function switches it off again.
    LOADING_DRAWING.set(true);
    while (target.wrapping_sub(LOADING_COUNTER.get()) as i32) > 0 && LOADING_THREAD_ALIVE.get() && passes < MAX_PASSES {
        crate::platform::threads::sleep(20);
        passes += 1;
    }
    Flow::RunOriginal
}
