//! Which input skips a video.
//!
//! The game's player, `play_video` (`f_00436ae0`), stops a video when `key_pressed`
//! (`f_00404250`) finds key 0x0e (Escape), 0x20 (Space) or 0x80 in the keys pressed this tick
//! (0x80: set by `f_00404350` when either of two keys is, like a key with a left and a right one;
//! not yet identified).
//! The start-up sequence, `game_init` (`f_0040fa10`), plays its videos through `play_video_file`
//! (`f_0045d620`) and jumps past all the rest as soon as one returns "skipped".
//!
//! The port's rules (`--original-video-skip` keeps the game's):
//! - **Start-up videos** (before the main menu): any key or mouse button skips the one playing
//!   and all the rest, straight to the main menu (as the game's own skip does, with more keys).
//! - **In-game cinematics** (the new game's opening and the others): Escape only, so a stray
//!   key doesn't throw away a cutscene.

use crate::cpu::{rd32, rd8, wr32, Cpu};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

pub const PLAY_VIDEO_FILE: u32 = 0x0045_d620;
pub const KEY_PRESSED: u32 = 0x0040_4250;

/// --original-video-skip: the game's own rules.
pub static ORIGINAL_VIDEO_SKIP: AtomicBool = AtomicBool::new(false);

/// Where `game_init` returns to after each of its six `play_video_file` calls.
const STARTUP_CALLS: [u32; 6] = [0x0040_fd10, 0x0040_fd25, 0x0040_fd3a, 0x0040_fd50, 0x0040_fd6c, 0x0040_fd82];
/// Where `play_video` returns to after its three `key_pressed` calls (keys 0x0e, 0x20, 0x80).
const PLAYER_KEY_CHECKS: [u32; 3] = [0x0043_6d74, 0x0043_6d82, 0x0043_6d93];
/// The game's key numbers: Escape (scan code 1, `init_key_names`).
const KEY_ESCAPE: u32 = 0x0e;
/// The keys pressed this tick: a bitmap of 256 key numbers (`game_tick` clears it each tick).
const KEYS_PRESSED: u32 = 0x0053_5724;
/// Mouse buttons pressed (bits 1 left, 2 right, 4 middle) since the game last cleared them
/// (`f_00404990`; not during a video), and the same for "clicked" (`mouse_button_pressed`).
const MOUSE_PRESSED: u32 = 0x0053_58d8;
const MOUSE_CLICKED: u32 = 0x0053_58dc;

const NONE: u8 = 0;
const STARTUP: u8 = 1;
const IN_GAME: u8 = 2;
/// Which kind of video plays now.
static PLAYING: AtomicU8 = AtomicU8::new(NONE);
/// Set while our own call of `play_video_file` runs (its hook lets it through).
static CALLING: AtomicBool = AtomicBool::new(false);

/// `play_video_file` (replace hook): plays the video as the game would, with our skip keys; a
/// skipped video returns "skipped", so `game_init` jumps past the rest of the start-up videos.
pub fn play_video_file(c: &mut Cpu) -> bool {
    if CALLING.load(Ordering::Relaxed) || ORIGINAL_VIDEO_SKIP.load(Ordering::Relaxed) {
        return false;
    }
    let startup = STARTUP_CALLS.contains(&rd32(c.esp));
    // cdecl: four stack arguments, left for the caller to pop.
    let args = [rd32(c.esp + 4), rd32(c.esp + 8), rd32(c.esp + 12), rd32(c.esp + 16)];
    if startup {
        clear_mouse();
    }
    PLAYING.store(if startup { STARTUP } else { IN_GAME }, Ordering::Relaxed);
    CALLING.store(true, Ordering::Relaxed);
    let skipped = crate::call_guest(c, PLAY_VIDEO_FILE, &args);
    CALLING.store(false, Ordering::Relaxed);
    PLAYING.store(NONE, Ordering::Relaxed);
    if skipped != 0 {
        eprintln!("gorky17: video skipped ({})", if startup { "start-up: any input skips all the rest" } else { "in-game: Escape" });
    }
    if startup {
        // The click that skipped it must not reach the main menu.
        clear_mouse();
    }
    c.eax = skipped;
    c.esp += 4;
    true
}

/// `key_pressed` (replace hook): only its three calls in `play_video` while one of our videos
/// plays are answered here; every other call runs the original.
pub fn key_pressed(c: &mut Cpu) -> bool {
    let playing = PLAYING.load(Ordering::Relaxed);
    if playing == NONE || !PLAYER_KEY_CHECKS.contains(&rd32(c.esp)) {
        return false;
    }
    let key = rd32(c.esp + 4);
    let pressed = match playing {
        // Any key (the first check stands for all three) or mouse button.
        STARTUP => key == KEY_ESCAPE && (any_key() || rd32(MOUSE_PRESSED) != 0),
        // Escape only.
        _ => key == KEY_ESCAPE && key_bit(KEY_ESCAPE),
    };
    c.eax = pressed as u32;
    c.esp += 4;
    true
}

fn key_bit(key: u32) -> bool {
    rd8(KEYS_PRESSED + key / 8) & (1 << (key % 8)) != 0
}

fn any_key() -> bool {
    (0..32).any(|i| rd8(KEYS_PRESSED + i) != 0)
}

fn clear_mouse() {
    wr32(MOUSE_PRESSED, 0);
    wr32(MOUSE_CLICKED, 0);
}
