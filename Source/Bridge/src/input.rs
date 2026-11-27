//! The game's view of the keyboard and mouse.

use crate::Var;

/// The mouse buttons pressed since the last frame, as bits: `LEFT_BUTTON`, `RIGHT_BUTTON`
/// (what `mouse_button_pressed` tests).
pub const MOUSE_PRESSED: Var<u32> = Var::at(0x0053_58d8);
/// The left button's bit in `MOUSE_PRESSED`.
pub const LEFT_BUTTON: u32 = 1;
/// The right button's bit in `MOUSE_PRESSED`.
pub const RIGHT_BUTTON: u32 = 2;

game_functions! {
    /// Copies keyboard (0x100-0x105) and mouse (0x200-0x209) messages into the game's input queue while active; WM_ACTIVATEAPP pauses it.
    sure 0x0040_4110 untyped input_message_handler;
    /// True if the key with this game key number (by scan code, init_key_names: 0x0e Escape, 0x20 Space) was pressed this tick (bitmap 0x535724, cleared by game_tick).
    sure 0x0040_4250 untyped key_pressed;
    /// True if one of the mask's mouse buttons (1 left, 2 right; 0 any) was pressed since the last frame (MOUSE_PRESSED).
    guess 0x0040_4810 untyped mouse_button_pressed;
    /// Clears the mouse buttons pressed and clicked since the last clear (MOUSE_PRESSED, 0x5358dc); 0x404970 also clears those held.
    guess 0x0040_4990 untyped clear_mouse_presses;
    /// Sets up input: the key table (init_key_names), the message loop and input_message_handler.
    sure 0x0040_4be0 untyped init_input;
    /// Fills the key tables: names ("lshift", "kenter"...) and key numbers by scan code (+0x100 extended).
    sure 0x0040_4c10 untyped init_key_names;
}
