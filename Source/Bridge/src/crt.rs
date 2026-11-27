//! The MSVC C and C++ runtime linked into the game.

game_functions! {
    /// Frees a block of operator_new (cdecl, pointer); the game over mode's exits free its picture buffer with it.
    guess 0x0040_28c0 untyped operator_delete;
    /// Allocates a block of the game's heap (cdecl, size); objects and strings are made with it.
    guess 0x0040_2950 untyped operator_new;
}
