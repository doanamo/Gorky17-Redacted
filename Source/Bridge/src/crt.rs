//! The MSVC C and C++ runtime linked into the game.

use bridge_macros::{game_function, game_struct};
use crate::GameStr;

/// A block of the game's heap (operator_new).
#[game_struct]
pub struct HeapBlock {}

/// Frees a block of operator_new (cdecl, pointer); the game over mode's exits free its picture buffer with it.
#[game_function(0x0040_28c0, cdecl, guess)]
pub fn operator_delete(block: Option<HeapBlock>);

/// Allocates a block of the game's heap (cdecl, size); objects and strings are made with it.
#[game_function(0x0040_2950, cdecl, guess)]
pub fn operator_new(size: u32) -> Option<HeapBlock>;

/// The C library's fopen (path, mode): a FILE pointer, 0 if it does not open.
#[game_function(0x004f_6883, cdecl, guess)]
pub fn fopen(path: GameStr, mode: GameStr) -> u32;

/// The C library's fclose.
#[game_function(0x004f_6896, cdecl, guess)]
pub fn fclose(file: u32) -> i32;

/// The C library's rand (0-0x7fff, the MSVC formula); hooked (enemy_moves.rs: a counter-attack roll decided ahead).
#[game_function(0x004f_8119, cdecl, sure, hook = replace)]
pub fn rand() -> i32;

/// rand's seed (the C runtime's single-threaded holdrand): each call sets it to
/// seed × 214013 + 2531011 and returns its bits 16-30. The whole state of the game's random
/// numbers.
pub const RAND_SEED: crate::Var<u32> = crate::Var::at(0x0053_0050);

/// The C++ runtime's CallCatchBlock: runs a catch block inside an SEH __try/__except whose filter (0x4f9f96) takes a rethrow (`throw;`) from the block, and whose __except block (0x4f9f30) then returns continuation 0 so the exception goes on outward; the port cannot enter that block yet (RECOMPILER.md, "Exceptions").
#[game_function(0x004f_9e8a, untyped, guess)]
pub fn call_catch_block();

/// A block of `bytes` from the game's heap (operator_new), all zero; None if the heap has none.
pub(crate) fn allocate(bytes: u32) -> Option<std::num::NonZeroU32> {
    let at = operator_new(bytes)?.0;
    crate::machine::fill(at.get(), bytes, 0);
    Some(at)
}
