//! The screen copy and the fades drawn from it.

use bridge_macros::game_function;
use crate::Var;

/// Whether the game may use MMX (set at start from the CPU's features).
pub const MMX_ON: Var<bool> = Var::at(0x0065_9114);

/// Draws the location once, copies it (f_004815a0) and presents darker copies (f_00481810) for a given time, until a key or click.
#[game_function(0x0041_ef60, untyped, guess)]
pub fn fade_out_location();

/// Starts the location's fade from FADE_LEVEL toward `target` (0 the picture, 1 black) by `step` a tick; the load slot's click sets the level to 1 and fades in to 0 by -0.05, which load_game then makes -0.1, so the loaded location appears out of black in ten ticks.
#[game_function(0x0042_00b0, cdecl, guess)]
pub fn fade_to(target: f32, step: f32);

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
#[game_function(0x0048_1280, cdecl, guess, hook = replace)]
pub fn screen_copy() -> u32;

/// Copies the screen into the copy buffer and prepares the second picture 614400 bytes in (f_00480c70), for fading (change_location).
#[game_function(0x0048_1360, cdecl, guess, hook = replace)]
pub fn screen_copy_for_fade(first: u32) -> u32;

/// The same as screen_copy_for_fade (fade_out_location's).
#[game_function(0x0048_15a0, cdecl, guess, hook = replace)]
pub fn screen_copy_for_fade_2(first: u32) -> u32;

/// (level, ...) draws the copy darkened by the level into the locked screen, at most 640 x 480 (fade_row; with MMX the row code at 0x480f90 through the pointer 0x6b4c60).
#[game_function(0x0048_1810, cdecl, guess, hook = replace)]
pub fn fade_draw(level: u32, second: u32) -> u32;

/// The location fade's level: how dark the screen is drawn (0 the picture, 1 black).
pub const FADE_LEVEL: Var<f32> = Var::at(0x0059_2850);

/// The level the location fade moves toward (f_00420110 steps FADE_LEVEL by the step at 0x592858 each tick until it gets there).
pub const FADE_TARGET: Var<f32> = Var::at(0x0059_2854);
