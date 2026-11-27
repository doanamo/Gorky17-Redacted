//! The videos (the DirectShow ASF player).

use bridge_macros::game_function;

/// Creates DirectShow's multimedia stream (CoCreateInstance) for a video.
#[game_function(0x0043_6940, untyped, sure)]
pub fn create_video_stream();

/// The only video player: plays an ASF file into a DirectDraw surface until its end or a key.
#[game_function(0x0043_6ae0, untyped, sure)]
pub fn play_video();

/// The AVIFile video player; dead code (never called).
#[game_function(0x0045_d240, untyped, sure)]
pub fn play_avi_file();

/// Picks a video (.avi -> .asf), stops Miles around it, calls play_video.
#[game_function(0x0045_d620, untyped, sure)]
pub fn play_video_file();
