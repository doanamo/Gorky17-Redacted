//! The loading screen's spinner stays up for at least two full turns and until the location can be
//! shown, and is upscaled as the rest of the interface.
//!
//! The game draws a loading animation from a second thread (`loading_animation_thread`,
//! `f_00410f50`: one frame every 20 ms, frame number = a counter modulo the animation's frame
//! count) and takes it down as soon as the loading is done
//! (`stop_loading_animation`, `f_004110a0`). On a fast Mac that is so soon that the spinner
//! flashes by. And the loading is not over then: the rest of a save, and the location's first
//! frames, which make its textures and shaders, took a second or two more on a black screen.
//!
//! **Held** (`hold`): `stop_loading_animation` lets the game stop its thread, but the window goes on
//! turning the spinner from the same frame, on the presenter's thread (`display::hold`), so it turns
//! however busy the game's thread is. The frames the game draws meanwhile are not shown. It ends
//! after the first of the location's frames drawn in less than `SLOW` (`after_draw`), at the
//! earliest when the spinner has made two full turns since `start_loading_animation`. After each
//! slow frame the game's clock starts anew (`RESTART_CLOCK`, as the game does after its loading):
//! no tick runs unseen to make up for it. Another screen, a video or another loading ends it too.
//!
//! **Deterministic runs** hold nothing (their clock stands still while a frame is drawn):
//! `stop_loading_animation` waits, letting the game's thread run, until the counter has moved on by
//! two times the frame count. It uses `Sleep` (threads.rs), so that takes virtual time only.
//!
//! **Upscaled** (`upscale-interface`): the thread draws straight onto the screen (the primary
//! surface), whose pictures the window can only magnify. The hook on `draw_sprite_frame` notes the
//! frame drawn there (`drawn`), and the primary's Unlock hands it to the window with the screen's
//! picture (`shown`), which draws it over the game's pixels, upscaled by MetalFX. The frames are
//! opaque boxes (black around the spinner), so nothing of the pixels under them shows.

use bridge::program::{CURRENT_SCREEN, RESTART_CLOCK, SCREEN_LOCATION};
use bridge::location::{LOADING_ANIMATION, LOADING_COUNTER, LOADING_DRAWING, LOADING_FRAMES, LOADING_SPRITES, LOADING_THREAD_ALIVE};
use bridge::Flow;
use bridge::sprites::{SPRITE_CLIP, SPRITE_TARGET, SpriteSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::render::fonts::Shown;
use crate::render::pictures::{Picture, plain};

/// The game's time between two frames of the animation.
const STEP: Duration = Duration::from_millis(20);
/// A frame of the location that takes longer than this is still loading.
const SLOW: Duration = Duration::from_millis(50);
/// At most this many of its frames are held back (a window that draws slowly all the time).
const MOST_HELD: u32 = 8;
/// How many full turns of the animation to show at least.
const TURNS: u32 = 2;
/// The longest the wait may take, in loop passes of 20 ms (10 s), in case the thread cannot run.
const MAX_PASSES: u32 = 500;

/// The counter when the animation was started.
static START: AtomicU32 = AtomicU32::new(0);

/// `start_loading_animation` has been called. Always lets the original run.
pub fn start() -> Flow {
    end("another loading");
    crate::render::upscale_model::loading_begins();
    START.store(LOADING_COUNTER.get(), Ordering::Relaxed);
    Flow::RunOriginal
}

/// `stop_loading_animation` has been called: waits for the location's finer pictures, then holds the spinner, or waits
/// for two full turns, then lets the original run.
pub fn stop() -> Flow {
    // The game's own thread still turns the spinner.
    if LOADING_THREAD_ALIVE.get() && !crate::state().clock.is_deterministic() {
        crate::render::upscale_model::ahead::wait(|| {
            LOADING_DRAWING.set(true);
            crate::platform::threads::sleep(20);
        });
    }
    let flow = hold_or_turn();
    // Otherwise once the spinner is gone (`end`).
    if !held() {
        crate::render::upscale_model::loading_ends();
    }
    flow
}

fn hold_or_turn() -> Flow {
    if !crate::state().full_loading_spinner {
        return Flow::RunOriginal;
    }
    let frames = LOADING_FRAMES.get();
    if !LOADING_THREAD_ALIVE.get() || LOADING_ANIMATION.get() == 0 || frames == 0 || frames > 10_000 {
        return Flow::RunOriginal;
    }
    let target = START.load(Ordering::Relaxed).wrapping_add(TURNS * frames);
    if !crate::state().clock.is_deterministic() {
        hold(frames, STEP * (target.wrapping_sub(LOADING_COUNTER.get()) as i32).max(0) as u32);
        return Flow::RunOriginal;
    }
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

/// The spinner held after the game stopped its own.
struct Held {
    since: Instant,
    /// When it has made its two full turns.
    turned: Instant,
    /// The location's frames drawn meanwhile, and when the one being drawn started.
    draws: u32,
    drawing: Option<Instant>,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

/// Whether the window still shows the spinner instead of the game's frames.
pub fn held() -> bool {
    HELD.lock().unwrap().is_some()
}

/// Has the window go on with the spinner of `frames` frames, for `left` at least.
fn hold(frames: u32, left: Duration) {
    use crate::platform::mac::display::{HEIGHT, HeldPicture, WIDTH, hold, last_picture};
    let s = crate::state();
    let upscaled = s.upscale_interface && s.direct3d && !crate::render::original_look::live();
    let base = last_picture().filter(|p| p.len() == WIDTH * HEIGHT).unwrap_or_else(|| vec![0; WIDTH * HEIGHT]);
    let Some(first) = crate::platform::mac::cursor::guest_frame(LOADING_SPRITES, 0) else { return };
    // Where the game's thread draws it: its first frame in the middle of the 640 frame.
    let (x, y) = (WIDTH.saturating_sub(first.width) / 2, HEIGHT.saturating_sub(first.height) / 2);
    let pictures = (0..frames)
        .filter_map(|frame| {
            let f = crate::platform::mac::cursor::guest_frame(LOADING_SPRITES, frame)?;
            let mut picture = base.clone();
            for row in 0..f.height.min(HEIGHT - y) {
                for column in 0..f.width.min(WIDTH - x) {
                    picture[(y + row) * WIDTH + x + column] = f.pixels[row * f.width + column].unwrap_or(0);
                }
            }
            let shown = upscaled.then(|| {
                let part = [0, 0, f.width as i32, f.height as i32];
                let clip = [0, 0, WIDTH as i32 - 1, HEIGHT as i32 - 1];
                Arc::new(Shown::picture(Picture::new(Some(plain(&f)), part, (x as i32, y as i32), clip, [1.0; 4])))
            });
            Some(HeldPicture { picture, shown })
        })
        .collect();
    hold(pictures, (LOADING_COUNTER.get() % frames) as usize, STEP);
    let now = Instant::now();
    *HELD.lock().unwrap() = Some(Held { since: now, turned: now + left, draws: 0, drawing: None });
}

/// Ends the hold, if there is one: the window shows the game's next frame.
pub fn end(why: &str) {
    let Some(held) = HELD.lock().unwrap().take() else { return };
    crate::render::upscale_model::loading_ends();
    let shown = crate::platform::mac::display::release();
    if crate::state().trace_game {
        let (count, longest) = shown.unwrap_or_default();
        eprintln!("  loading: spinner held for {} ms, {count} pictures, {} ms between two at most, {} frames drawn: {why}", held.since.elapsed().as_millis(), longest.as_millis(), held.draws);
    }
}

/// Before `draw_screen`.
pub fn before_draw() {
    if let Some(held) = HELD.lock().unwrap().as_mut() {
        held.drawing = Some(Instant::now());
    }
}

/// After `draw_screen`: ends the hold once the location draws as it will go on.
pub fn after_draw() {
    if !held() {
        return;
    }
    if CURRENT_SCREEN.get() != SCREEN_LOCATION {
        return end("another screen");
    }
    let (slow, last, left) = {
        let mut held = HELD.lock().unwrap();
        let Some(held) = held.as_mut() else { return };
        held.draws += 1;
        let slow = held.drawing.take().is_some_and(|began| began.elapsed() > SLOW);
        (slow, held.draws >= MOST_HELD, held.turned.saturating_duration_since(Instant::now()))
    };
    if slow {
        RESTART_CLOCK.set(true);
        if !last {
            return;
        }
    }
    if !left.is_zero() {
        crate::platform::threads::sleep(left.as_millis() as u32);
        RESTART_CLOCK.set(true);
    }
    end("the location is ready");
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
