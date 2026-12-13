//! screen_rects.rs: what the game places by a character's screen rectangle drawn where the
//! character is drawn: the brackets around the active hero and the status over a character (the
//! flame over a burning one and the label of its states).
//!
//! The game works a character's screen rectangle out only on a tick: the location's tick
//! (`debug_keys_update`, f_004201d0) calls every object's screen-rectangle method, for characters
//! `character_screen_rect` (f_0042a930), which projects the model and its attachments with the
//! tick's position and camera. Two draws place screen sprites by it: the corner brackets
//! (`selection_brackets_draw`, f_0045b920, in the interface pass) and the character's status in
//! the late pass (`character_status_draw`, f_004dc700: the "Flame" sprite as big as the rectangle,
//! at its nearest depth, and the label over its top). Once the characters and the camera were
//! drawn between ticks (characters.rs, camera.rs), these stood still between ticks while the
//! world moved under them, and jumped 30 times a second (up to a tick ahead of a walking hero, a
//! whole tick's scroll off while the camera pans).
//!
//! **How:** when they are drawn, the rectangle is worked out again by the game's own function from
//! what this drawing shows (the blended position, camera and projection), the draw runs with it,
//! and the tick's rectangle and depth (which the function sets too) are put back, so the game's
//! decisions see the original's state. Only inside a drawing that blends something
//! (`ui_mouse::drawing`) or one whose frame and camera are not the tick's (the original's look
//! drawn alongside, a tick after a switch of the look: `original_look::redraw_rects`), and for
//! the status only while it shows something. The late pass is moved
//! between whole pixels with the rest of the world (camera.rs), so the status follows the camera
//! exactly; the interface pass is not, so the brackets stay up to a pixel off while the camera
//! moves. `--no-smooth-brackets` and `--no-smooth-status` turn each off (the original). With
//! `--log-camera` a line per draw: the tick's rectangle and the one drawn.
//! While Space has hidden the interface (bare_screen.rs) the brackets are not drawn.

use bridge::Flow;
use bridge::battle::selection_brackets_draw;
use bridge::characters::{Character, character_screen_rect, character_status_draw};
use bridge::heroes::ACTIVE_HERO;

/// The fields `character_screen_rect` writes: the rectangle and the nearest depth.
#[derive(Clone, Copy)]
struct ScreenRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    depth: f32,
}

impl ScreenRect {
    fn of(character: Character) -> Self {
        ScreenRect {
            left: character.screen_left().get(),
            top: character.screen_top().get(),
            right: character.screen_right().get(),
            bottom: character.screen_bottom().get(),
            depth: character.screen_depth().get(),
        }
    }
    fn put_back(self, character: Character) {
        character.screen_left().set(self.left);
        character.screen_top().set(self.top);
        character.screen_right().set(self.right);
        character.screen_bottom().set(self.bottom);
        character.screen_depth().set(self.depth);
    }
}

/// Runs `draw` with the character's screen rectangle as this drawing shows it, then puts the
/// tick's back; `name` is for the log.
fn with_drawn_rect(character: Character, name: &str, draw: impl FnOnce()) {
    let tick = ScreenRect::of(character);
    character_screen_rect(character);
    if crate::state().log_camera {
        let shown = ScreenRect::of(character);
        eprintln!(
            "gorky17: {name}: tick {},{},{},{} shown {},{},{},{}",
            tick.left, tick.top, tick.right, tick.bottom, shown.left, shown.top, shown.right, shown.bottom
        );
    }
    draw();
    tick.put_back(character);
}

/// Hook on `selection_brackets_draw`: draws the brackets at the rectangle this drawing shows.
pub fn brackets() -> Flow {
    if crate::game::battle::bare_screen::hidden() {
        return Flow::Done(());
    }
    let again = crate::render::original_look::redraw_rects();
    if !again && (crate::state().tick_brackets || !crate::game::motion::ui_mouse::drawing()) {
        return Flow::RunOriginal;
    }
    let Some(hero) = ACTIVE_HERO.get().map(|hero| hero.character()).filter(|c| c.has_character_screen_rect()) else {
        return Flow::RunOriginal;
    };
    with_drawn_rect(hero, "brackets", selection_brackets_draw::original);
    Flow::Done(())
}

/// True when the character's status draw shows something placed by its rectangle: the flame or
/// a state of the label (frozen included, for status_label.rs).
fn shows_status(c: Character) -> bool {
    [c.burning(), c.frozen(), c.poisoned(), c.poisoned_too(), c.flammable(), c.tranquilized(), c.enraged()].iter().any(|v| v.get() != 0)
}

/// Around `character_status_draw` (`draw`: the hook's own, status_label.rs): the status drawn at
/// the rectangle this drawing shows.
pub fn status(this: Character, draw: impl FnOnce(Character) -> Flow) -> Flow {
    let again = crate::render::original_look::redraw_rects();
    if (!again && (crate::state().tick_status || !crate::game::motion::ui_mouse::drawing())) || !this.has_character_screen_rect() || !shows_status(this) {
        return draw(this);
    }
    with_drawn_rect(this, "status", || {
        if let Flow::RunOriginal = draw(this) {
            character_status_draw::original(this);
        }
    });
    Flow::Done(())
}
