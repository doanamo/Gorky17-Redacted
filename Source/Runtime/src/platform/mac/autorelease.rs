//! The autorelease pools of our own threads. Apple's frameworks hand out objects (command
//! encoders, the layer's drawables) with a reference that is given back only when the thread's
//! autorelease pool ends. The main thread's run loop ends one at every turn; a thread we start
//! has none and keeps everything until it exits: memory, and for every frame the window really
//! shows a shared event, of which the whole Mac has 65,535 (`Runtime/FramePacing.md`, "Pools
//! on our threads"). So each thread that calls Metal again and again needs a pool: the
//! presenter one for each frame and the video denoise one for each picture (display.rs,
//! `autoreleasepool`), the game thread `next_frame`.

use std::cell::Cell;
use std::ffi::c_void;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

thread_local! {
    /// This thread's pool since its last `next_frame`; null before the first.
    static POOL: Cell<*mut c_void> = const { Cell::new(std::ptr::null_mut()) };
}

/// `Flip` (the thread that draws the game's frames): ends the pool of the frame drawn and starts the
/// next one's. The game's own code runs in between, so no closure can hold the pool. Never call
/// it from inside `autoreleasepool`: pools end in the reverse order they were made.
pub fn next_frame() {
    POOL.with(|pool| {
        // SAFETY: the pool popped is the one this thread pushed at its last call, and nothing
        // else on it leaves a pool open; our code holds its objects by references of its own (`Retained`).
        unsafe {
            if !pool.get().is_null() {
                objc_autoreleasePoolPop(pool.get());
            }
            pool.set(objc_autoreleasePoolPush());
        }
    });
}
