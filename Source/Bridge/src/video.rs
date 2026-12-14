//! The videos (the DirectShow ASF player).

use bridge_macros::game_function;
use crate::{Caller, GameStr};

/// Creates DirectShow's multimedia stream (CoCreateInstance) for a video.
#[game_function(0x0043_6940, untyped, sure)]
pub fn create_video_stream();

/// The only video player: plays an ASF file into a DirectDraw surface until its end or a key (key_pressed with Escape, Space and 0x80, from `VIDEO_KEY_CHECKS`).
#[game_function(0x0043_6ae0, untyped, sure)]
pub fn play_video();

/// The AVIFile video player; dead code (never called).
#[game_function(0x0045_d240, untyped, sure)]
pub fn play_avi_file();

/// Picks a video (.avi -> .asf), stops Miles around it, calls play_video.
#[game_function(0x0045_d620, cdecl, sure, hook = replace)]
pub fn play_video_file(name: Option<GameStr>, second: u32, third: u32, fourth: u32) -> u32;

/// Where play_video returns to after its three key_pressed calls (keys 0x0e, 0x20, 0x80).
pub const VIDEO_KEY_CHECKS: [Caller; 3] = [Caller(0x0043_6d74), Caller(0x0043_6d82), Caller(0x0043_6d93)];
/// Where play_video returns to after starting the game's clock (start_ticks), right before it takes the time its picture loop (and the opening cinematic's caption, 2 to 8 seconds in) counts from.
pub const VIDEO_CLOCK_START: Caller = Caller(0x0043_6d4d);
/// Where game_init returns to after each of its six play_video_file calls (the start-up videos).
pub const STARTUP_VIDEOS: [Caller; 6] =
    [Caller(0x0040_fd10), Caller(0x0040_fd25), Caller(0x0040_fd3a), Caller(0x0040_fd50), Caller(0x0040_fd6c), Caller(0x0040_fd82)];
