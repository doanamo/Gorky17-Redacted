//! The MSVC C and C++ runtime linked into the game.

use bridge_macros::game_function;
use crate::GameStr;

/// Frees a block of operator_new (cdecl, pointer); the game over mode's exits free its picture buffer with it.
#[game_function(0x0040_28c0, cdecl, guess)]
pub fn operator_delete(block: u32);

/// Allocates a block of the game's heap (cdecl, size); objects and strings are made with it.
#[game_function(0x0040_2950, cdecl, guess)]
pub fn operator_new(size: u32) -> u32;

/// The C library's fopen (path, mode): a FILE pointer, 0 if it does not open.
#[game_function(0x004f_6883, cdecl, guess)]
pub fn fopen(path: GameStr, mode: GameStr) -> u32;

/// The C library's fclose.
#[game_function(0x004f_6896, cdecl, guess)]
pub fn fclose(file: u32) -> i32;

/// A block of `bytes` from the game's heap (operator_new), all zero; None if the heap has none.
pub(crate) fn allocate(bytes: u32) -> Option<std::num::NonZeroU32> {
    let at = std::num::NonZeroU32::new(operator_new(bytes))?;
    crate::machine::fill(at.get(), bytes, 0);
    Some(at)
}
