//! The loading screen's spinner stays up for at least two full turns, and is upscaled as the rest
//! of the interface.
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
//!
//! **Upscaled** (`upscale-interface`): the thread draws straight onto the screen (the primary
//! surface), whose pictures the window can only magnify. The hook on `draw_sprite_frame` notes the
//! frame drawn there (`drawn`), and the primary's Unlock hands it to the window with the screen's
//! picture (`shown`), which draws it over the game's pixels, upscaled by MetalFX. The frames are
//! opaque boxes (black around the spinner), so nothing of the pixels under them shows.

use bridge::location::{LOADING_ANIMATION, LOADING_COUNTER, LOADING_DRAWING, LOADING_FRAMES, LOADING_SPRITES, LOADING_THREAD_ALIVE};
use bridge::Flow;
use bridge::sprites::{SPRITE_CLIP, SPRITE_TARGET, SpriteSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::render::fonts::Shown;
use crate::render::pictures::{Picture, plain};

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

/// The spinner's frame drawn onto the screen since its last Unlock.
static DRAWN: Mutex<Option<Picture>> = Mutex::new(None);

/// Part of the hook on `draw_sprite_frame`: notes the spinner's frame when it is drawn onto the
/// screen itself (the squeeze before a battle draws the same frames into the back buffer, whose
/// picture is upscaled whole). The game draws it all the same.
pub fn drawn(set: SpriteSet, x: i32, y: i32, frame: u32) {
    let s = crate::state();
    if set != LOADING_SPRITES || !s.upscale_interface || !s.direct3d || crate::render::original_look::live() {
        return;
    }
    if !SPRITE_TARGET.start().is_some_and(|start| s.ddraw.on_screen(start.address())) {
        return;
    }
    let Some(f) = crate::platform::mac::cursor::guest_frame(set, frame) else { return };
    let part = [0, 0, f.width as i32, f.height as i32];
    let clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get()];
    *DRAWN.lock().unwrap() = Some(Picture::new(Some(plain(&f)), part, (x, y), clip, [1.0; 4]));
}

/// The spinner's frame for the window to draw over the screen's picture handed over now (the
/// primary's Unlock); None when none was drawn onto it.
pub fn shown() -> Option<Arc<Shown>> {
    Some(Arc::new(Shown::picture(DRAWN.lock().unwrap().take()?)))
}
