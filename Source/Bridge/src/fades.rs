//! The screen copy and the fades drawn from it.

use bridge_macros::game_function;

/// Draws the location once, copies it (f_004815a0) and presents darker copies (f_00481810) for a given time, until a key or click.
#[game_function(0x0041_ef60, untyped, guess)]
pub fn fade_out_location();

/// One row of the fade: the copy's row darkened by the level, with the second picture 614400 bytes in.
#[game_function(0x0048_0e40, untyped, guess)]
pub fn fade_row();

/// Allocates the screen copy buffer 0x6b4c64 (0x258040 bytes: four 640 pictures and 64; grows with the frame, a width patch), aligned to 32.
#[game_function(0x0048_1220, untyped, sure)]
pub fn screen_copy_alloc();

/// Frees the screen copy buffer 0x6b4c64.
#[game_function(0x0048_1260, untyped, sure)]
pub fn screen_copy_free();

/// Copies the locked screen (at most 640 x 480, rows of 1280 bytes) into the copy buffer (the squeeze transition's picture).
#[game_function(0x0048_1280, untyped, guess)]
pub fn screen_copy();

/// Copies the screen into the copy buffer and prepares the second picture 614400 bytes in (f_00480c70), for fading (change_location).
#[game_function(0x0048_1360, untyped, guess)]
pub fn screen_copy_for_fade();

/// The same as screen_copy_for_fade (fade_out_location's).
#[game_function(0x0048_15a0, untyped, guess)]
pub fn screen_copy_for_fade_2();

/// (level, ...) draws the copy darkened by the level into the locked screen, at most 640 x 480 (fade_row; with MMX the row code at 0x480f90 through the pointer 0x6b4c60).
#[game_function(0x0048_1810, untyped, guess)]
pub fn fade_draw();
