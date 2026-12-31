//! The game's view of the keyboard and mouse.

use bridge_macros::{game_function, game_struct};
use crate::value::fixed;
use crate::Var;

/// The mouse buttons pressed since the last frame, as bits: `LEFT_BUTTON`, `RIGHT_BUTTON`
/// (what `mouse_button_pressed` tests).
pub const MOUSE_PRESSED: Var<u32> = Var::at(0x0053_58d8);
/// The mouse's x in the game's picture, in pixels.
pub const MOUSE_X: Var<i32> = Var::at(0x0053_58b4);
/// The mouse's y in the game's picture, in pixels.
pub const MOUSE_Y: Var<i32> = Var::at(0x0053_58b8);
/// The mouse buttons clicked since the game last cleared them (what `mouse_button_pressed` reports), as bits like `MOUSE_PRESSED`.
pub const MOUSE_CLICKED: Var<u32> = Var::at(0x0053_58dc);

/// The keys pressed this tick: a bitmap of the 256 game key numbers (`game_tick` clears it each tick).
#[game_struct]
pub struct KeyBitmap {
    #[at(0x0)]
    byte: [u8],
}

impl KeyBitmap {
    /// True when key number `key` is set.
    pub fn has(self, key: u32) -> bool {
        self.byte(key / 8).get() & (1 << (key % 8)) != 0
    }
    /// True when any key is set.
    pub fn any(self) -> bool {
        (0..32).any(|i| self.byte(i).get() != 0)
    }
}

pub const KEYS_PRESSED: KeyBitmap = KeyBitmap(fixed(0x0053_5724));
/// The game's key number of Escape (scan code 1, `init_key_names`).
pub const KEY_ESCAPE: u32 = 0x0e;
/// The left button's bit in `MOUSE_PRESSED`.
pub const LEFT_BUTTON: u32 = 1;
/// The right button's bit in `MOUSE_PRESSED`.
pub const RIGHT_BUTTON: u32 = 2;

/// Copies keyboard (0x100-0x105) and mouse (0x200-0x209) messages into the game's input queue while active; WM_ACTIVATEAPP pauses it.
#[game_function(0x0040_4110, untyped, sure)]
pub fn input_message_handler();

/// True if the key with this game key number (by scan code, init_key_names: 0x0e Escape, 0x20 Space) was pressed this tick (bitmap 0x535724, cleared by game_tick).
#[game_function(0x0040_4250, cdecl, sure, hook = replace)]
pub fn key_pressed(key: u32) -> u32;

/// The first game key number pressed this tick, 0 for none (key 0 is not looked at), looked for from the lowest up, or from the highest down with `from_lowest` 0.
#[game_function(0x0040_4270, cdecl, sure)]
pub fn any_key_pressed(from_lowest: u32) -> u32;

/// True if one of the mask's mouse buttons (0 any) is held down, or was pressed or clicked since the last clear.
#[game_function(0x0040_47c0, cdecl, sure)]
pub fn mouse_button_held(mask: u32) -> u32;

/// True if one of the mask's mouse buttons (1 left, 2 right; 0 any) was pressed since the last frame (MOUSE_PRESSED).
#[game_function(0x0040_4810, cdecl, guess)]
pub fn mouse_button_pressed(mask: u32) -> u32;

/// True if one of the mask's mouse buttons (0 any) is in MOUSE_CLICKED.
#[game_function(0x0040_4840, cdecl, sure)]
pub fn mouse_button_clicked(mask: u32) -> u32;

/// Clears the mouse buttons pressed and clicked since the last clear (MOUSE_PRESSED, 0x5358dc); 0x404970 also clears those held.
#[game_function(0x0040_4990, untyped, guess)]
pub fn clear_mouse_presses();

/// Sets up input: the key table (init_key_names), the message loop and input_message_handler.
#[game_function(0x0040_4be0, untyped, sure)]
pub fn init_input();

/// Fills the key tables: names ("lshift", "kenter"...) and key numbers by scan code (+0x100 extended).
#[game_function(0x0040_4c10, untyped, sure)]
pub fn init_key_names();
