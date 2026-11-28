//! Which input skips a video.
//!
//! The game's player, `play_video` (`f_00436ae0`), stops a video when `key_pressed`
//! (`f_00404250`) finds key 0x0e (Escape), 0x20 (Space) or 0x80 in the keys pressed this tick
//! (0x80: set by `f_00404350` when either of two keys is, like a key with a left and a right one;
//! not yet identified). Mouse buttons pressed are kept until the game clears them (`f_00404990`;
//! not during a video).
//! The start-up sequence, `game_init` (`f_0040fa10`), plays its videos through `play_video_file`
//! (`f_0045d620`) and jumps past all the rest as soon as one returns "skipped".
//!
//! The port's rules (`--original-video-skip` keeps the game's):
//! - **Start-up videos** (before the main menu): any key or mouse button skips the one playing
//!   and all the rest, straight to the main menu (as the game's own skip does, with more keys).
//! - **In-game cinematics** (the new game's opening and the others): Escape only, so a stray
//!   key doesn't throw away a cutscene.

use bridge::input::{KEY_ESCAPE, KEYS_PRESSED, MOUSE_CLICKED, MOUSE_PRESSED};
use bridge::video::{STARTUP_VIDEOS, VIDEO_KEY_CHECKS, play_video_file as game_play_video_file};
use bridge::{Flow, GameStr, caller};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// --original-video-skip: the game's own rules.
pub static ORIGINAL_VIDEO_SKIP: AtomicBool = AtomicBool::new(false);

const NONE: u8 = 0;
const STARTUP: u8 = 1;
const IN_GAME: u8 = 2;
/// Which kind of video plays now.
static PLAYING: AtomicU8 = AtomicU8::new(NONE);

/// Hook on `play_video_file`: plays the video as the game would, with our skip keys; a skipped
/// video returns "skipped", so `game_init` jumps past the rest of the start-up videos.
pub fn play_video_file(name: Option<GameStr>, second: u32, third: u32, fourth: u32) -> Flow<u32> {
    if ORIGINAL_VIDEO_SKIP.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    let startup = STARTUP_VIDEOS.contains(&caller());
    if startup {
        clear_mouse();
    }
    PLAYING.store(if startup { STARTUP } else { IN_GAME }, Ordering::Relaxed);
    let skipped = game_play_video_file::original(name, second, third, fourth);
    PLAYING.store(NONE, Ordering::Relaxed);
    if skipped != 0 {
        eprintln!("gorky17: video skipped ({})", if startup { "start-up: any input skips all the rest" } else { "in-game: Escape" });
    }
    if startup {
        // The click that skipped it must not reach the main menu.
        clear_mouse();
    }
    Flow::Done(skipped)
}

/// Hook on `key_pressed`: only its three calls in `play_video` while one of our videos plays
/// are answered here; every other call runs the original.
pub fn key_pressed(key: u32) -> Flow<u32> {
    let playing = PLAYING.load(Ordering::Relaxed);
    if playing == NONE || !VIDEO_KEY_CHECKS.contains(&caller()) {
        return Flow::RunOriginal;
    }
    let pressed = match playing {
        // Any key (the first check stands for all three) or mouse button.
        STARTUP => key == KEY_ESCAPE && (KEYS_PRESSED.any() || MOUSE_PRESSED.get() != 0),
        // Escape only.
        _ => key == KEY_ESCAPE && KEYS_PRESSED.has(KEY_ESCAPE),
    };
    Flow::Done(pressed as u32)
}

fn clear_mouse() {
    MOUSE_PRESSED.set(0);
    MOUSE_CLICKED.set(0);
}
