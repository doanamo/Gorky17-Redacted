//! The MSVC C and C++ runtime linked into the game.

use bridge_macros::game_function;

/// Frees a block of operator_new (cdecl, pointer); the game over mode's exits free its picture buffer with it.
#[game_function(0x0040_28c0, cdecl, guess)]
pub fn operator_delete(block: u32);

/// Allocates a block of the game's heap (cdecl, size); objects and strings are made with it.
#[game_function(0x0040_2950, cdecl, guess)]
pub fn operator_new(size: u32) -> u32;
