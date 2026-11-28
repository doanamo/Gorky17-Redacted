//! Dialogues.

use bridge_macros::{game_function, game_struct};

/// The dialogue mode.
#[game_struct]
pub struct DialogueMode {
    /// The box's x (centred on the 640 screen when the dialogue loads).
    #[at(0x2b0)]
    x: i32,
}

/// Reads a dialogue (thiscall, six arguments, ret 18h): its lines, speakers and speech; centres the box on the 640 screen, x = (280h - width) / 2 (+0x2b0; moved per frame by the draws' hooks), y from 0x64f27c (+0x2b4).
#[game_function(0x0045_8910, untyped, guess)]
pub fn dialogue_load();

/// The dialogue mode's draw (vtable 0x508df8): the battle panel, then the box, the speaker's portrait, name and wrapped lines (395 wide) from x, y at +0x2b0, +0x2b4.
#[game_function(0x0045_9b40, thiscall, guess, hook = replace)]
pub fn dialogue_draw(this: DialogueMode);

/// The dialogue mode's second draw (vtable 0x508df8, slot 4): the box's rectangle (f_0040c7d0) at x, y (+0x2b0, +0x2b4), the box's width (0x64f264) and colour.
#[game_function(0x0045_9e60, thiscall, guess, hook = replace)]
pub fn dialogue_box_draw(this: DialogueMode);
