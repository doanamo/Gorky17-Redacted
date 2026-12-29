//! The screen copy and the fades drawn from it.

use bridge_macros::game_function;
use crate::{Caller, Var};

/// Whether the game may use MMX (set at start from the CPU's features).
pub const MMX_ON: Var<bool> = Var::at(0x0065_9114);

/// Draws the location once, copies it (screen_copy_for_red_fade) and fades the copy to red (fade_draw) over the given number of 30ths of a second, until a key or click; game_over_update's.
#[game_function(0x0041_ef60, untyped, sure)]
pub fn fade_out_location();

/// Starts the location's fade from FADE_LEVEL toward `target` (0 the picture, 1 black) by `step` a tick; the load slot's click sets the level to 1 and fades in to 0 by -0.05, which load_game then makes -0.1, so the loaded location appears out of black in ten ticks.
#[game_function(0x0042_00b0, cdecl, guess)]
pub fn fade_to(target: f32, step: f32);

/// Turns a row of the copy grey, by its colours' brightness (to, from, pixels).
#[game_function(0x0048_0c70, untyped, sure)]
pub fn grey_row();

/// Turns a row of the copy red: grey_row's brightness in the red channel alone (to, from, pixels).
#[game_function(0x0048_0d70, untyped, sure)]
pub fn red_row();

/// One row of the fade: a row of one of the copy's pictures mixed with that of the next, 614400 bytes in.
#[game_function(0x0048_0e40, untyped, guess)]
pub fn fade_row();

/// Allocates the screen copy buffer 0x6b4c64 (0x258040 bytes: four 640 pictures and 64; grows with the frame, a width patch), aligned to 32.
#[game_function(0x0048_1220, untyped, sure)]
pub fn screen_copy_alloc();

/// Frees the screen copy buffer 0x6b4c64.
#[game_function(0x0048_1260, cdecl, sure, hook = entry)]
pub fn screen_copy_free();

/// Copies the locked screen (at most 640 x 480, rows of 1280 bytes) into the copy buffer (the squeeze transition's picture).
#[game_function(0x0048_1280, cdecl, guess, hook = replace)]
pub fn screen_copy() -> u32;

/// Copies the screen into the copy buffer's four pictures, for fading (change_location): 0 into the first, and in grey into the second (grey_row); 1 into the fourth, and in grey into the third; 2 into the third alone.
#[game_function(0x0048_1360, cdecl, guess, hook = replace)]
pub fn screen_copy_for_fade(which: u32) -> u32;

/// The same as screen_copy_for_fade, but in red (red_row) where that is grey: the game over's fade (fade_out_location).
#[game_function(0x0048_15a0, cdecl, sure, hook = replace)]
pub fn screen_copy_for_red_fade(which: u32) -> u32;

/// Fills one of the copy buffer's four pictures with a colour (-1: white).
#[game_function(0x0048_17e0, cdecl, sure, hook = replace)]
pub fn screen_copy_fill(picture: u32, colour: u32) -> u32;

/// Draws two neighbouring pictures of the copy buffer mixed into the locked screen, at most 640 x 480: `share` of 256 of picture `first`, the rest of the next (fade_row; with MMX the row code at 0x480f90 through the pointer 0x6b4c60).
#[game_function(0x0048_1810, cdecl, guess, hook = replace)]
pub fn fade_draw(first: u32, share: u32) -> u32;

/// The location fade's level: how dark the screen is drawn (0 the picture, 1 black).
pub const FADE_LEVEL: Var<f32> = Var::at(0x0059_2850);

/// The level the location fade moves toward (f_00420110 steps FADE_LEVEL by the step at 0x592858 each tick until it gets there).
pub const FADE_TARGET: Var<f32> = Var::at(0x0059_2854);

/// How many ticks the fade from a battle to the location takes (the tuning variable `flash2`; change_location makes 0 into 20 right before it).
pub const BATTLE_FADE_TICKS: Var<i32> = Var::at(0x0059_27ac);
/// change_location's screen_copy_for_fade of the location a battle leads back to; next it reads BATTLE_FADE_TICKS and fades, then frees the copies.
pub const COPY_AFTER_BATTLE: Caller = Caller(0x0041_fdb7);

/// The screen copy buffer (screen_copy_alloc).
const SCREEN_COPY: Var<u32> = Var::at(0x006b_4c64);

/// change_location's squeeze: where it stretches a row of the copy (stretch_row), and where it copies
/// the stretched row's left and right part to the screen (copy_pixels_16).
pub const SQUEEZE_STRETCH: Caller = Caller(0x0041_f53e);
pub const SQUEEZE_LEFT: Caller = Caller(0x0041_f558);
pub const SQUEEZE_RIGHT: Caller = Caller(0x0041_f582);

/// How many pixels after the start of the screen copy `place` is (stretch_row's `from`).
pub fn copied_pixel(place: u32) -> u32 {
    place.wrapping_sub(SCREEN_COPY.get()) / 2
}
