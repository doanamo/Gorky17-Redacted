//! status_label.rs: "frozen" in the label over a frozen character, as the label shows the other
//! states (a fix: the original has no text for it).
//!
//! **The original:** freezing weapons freeze a fighter for 2 turns (`fighter_start_state`,
//! f_004900f0, the character's `frozen` count): it can neither move nor attack. The label over a
//! character (`character_status_draw`, f_004dc700) joins the texts of the states it has
//! (string.tab 526-530: tranquilized, poisoned, flammable, enraged) with " + " and draws the line
//! once with `draw_menu_text`; it never looks at `frozen`, and neither the English nor the Polish
//! string.tab has a text for it (the other releases not seen).
//!
//! **The change:** while the game draws a frozen character's label (its status draw, hooked), our
//! `draw_menu_text` hook draws the game's line with " + " and the frozen text added. When frozen
//! is the character's only state the game draws no line, so we draw the frozen text alone as the
//! game draws its line: in the status font at half scale, centred on the character's screen
//! rectangle at the label's height and colour, additive without depth writes, and not while the
//! character is away. The text is `texts::FROZEN` in the release's language (text_localization.txt).
//! `--no-frozen-label` turns this off.

use crate::game::texts;
use bridge::characters::{Character, STATUS_FONT, STATUS_LABEL_COLOUR, STATUS_LABEL_RAISE, STATUS_LABEL_SEPARATOR, character_status_draw};
use bridge::canvas::draw_menu_text;
use bridge::renderer::{BLEND_ADD, pop_blend_mode, pop_depth_write, push_blend_mode, push_depth_write, set_blend_mode, set_depth_write};
use bridge::{Flow, GameStr, with_game_str};
use std::sync::atomic::{AtomicBool, Ordering};

/// The scale the game draws the status label at.
const LABEL_SCALE: f32 = 0.5;

/// True while the game draws a frozen character's status (set and cleared on the game thread).
static DRAWING_FROZEN: AtomicBool = AtomicBool::new(false);
/// True once the game drew that character's label line (with the frozen text added).
static LINE_DRAWN: AtomicBool = AtomicBool::new(false);

/// `character_status_draw`'s hook: a frozen character's label gets the frozen text.
pub fn status_draw(this: Character) -> Flow<()> {
    if crate::state().original_status_label || this.frozen().get() <= 0 {
        return Flow::RunOriginal;
    }
    DRAWING_FROZEN.store(true, Ordering::Relaxed);
    LINE_DRAWN.store(false, Ordering::Relaxed);
    character_status_draw::original(this);
    DRAWING_FROZEN.store(false, Ordering::Relaxed);
    if !LINE_DRAWN.load(Ordering::Relaxed) && this.away().get() == 0 {
        draw_alone(this);
    }
    Flow::Done(())
}

/// For `draw_menu_text`'s hook: during a frozen character's status draw, the game's label line
/// with the frozen text added (None for any other text).
pub fn line_with_frozen(text: GameStr) -> Option<Vec<u8>> {
    if !DRAWING_FROZEN.load(Ordering::Relaxed) {
        return None;
    }
    LINE_DRAWN.store(true, Ordering::Relaxed);
    let mut line = text.to_bytes();
    line.extend(STATUS_LABEL_SEPARATOR.to_bytes());
    line.extend(crate::state().texts.get(texts::FROZEN));
    Some(line)
}

/// The frozen text as the only state, drawn where and as the game draws its label line.
fn draw_alone(this: Character) {
    let Some(font) = STATUS_FONT.get() else { return };
    let left = this.screen_left().get();
    let x = ((this.screen_right().get() - left) as f64 * 0.5 + left as f64) as f32;
    let y = (this.screen_top().get() + STATUS_LABEL_RAISE.get()) as f32;
    // The colour's bytes are red, green, blue; draw_menu_text takes 0x00RRGGBB.
    let [red, green, blue, _] = STATUS_LABEL_COLOUR.get().to_le_bytes();
    let colour = u32::from_be_bytes([0, red, green, blue]);
    push_blend_mode();
    push_depth_write();
    set_depth_write(0);
    set_blend_mode(BLEND_ADD);
    with_game_str(crate::state().texts.get(texts::FROZEN), |text| draw_menu_text(font, x, y, text, LABEL_SCALE, colour, 0));
    pop_depth_write();
    pop_blend_mode();
}
