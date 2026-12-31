//! speaker_name.rs: the speaker's name in a dialogue clear of the portrait.
//!
//! **Original:** the dialogue mode's draw (`dialogue_draw`) puts the speaker's name 70 pixels
//! from the box's left edge, but the portrait there is 86 wide, so the name's first letters lie
//! on it.
//!
//! **The change:** the name (`draw_text`, called from `SPEAKER_NAME`) is drawn `SHIFT` further
//! right. The lines, 110 pixels from the edge, and the box stay the game's.
//! `--no-speaker-name-beside-portrait` keeps the original's place, and so do the original looks.

use bridge::canvas::draw_text;
use bridge::dialogue::SPEAKER_NAME;
use bridge::{Flow, GameStr};

/// How much further right the name is: 8 pixels past the portrait.
const SHIFT: i32 = 24;

/// Part of the hook on `draw_text`: the speaker's name moved; every other text, and the name
/// with `--no-speaker-name-beside-portrait`, is left to the rest of the hook.
pub fn draw(font: u32, x: i32, y: i32, text: GameStr, colour: u32, shadow: bool) -> Flow {
    if crate::state().original_speaker_name || bridge::caller() != SPEAKER_NAME {
        return Flow::RunOriginal;
    }
    draw_text::original(font, x + SHIFT, y, text, colour, shadow);
    Flow::Done(())
}
