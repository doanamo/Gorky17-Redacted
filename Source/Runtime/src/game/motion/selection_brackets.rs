//! selection_brackets.rs: the brackets around the active hero placed where the hero is drawn.
//!
//! The four corner brackets (`selection_brackets_draw`, f_0045b920, called by the modes' draws
//! at the end of `location_frame`) are sprites at the active hero's screen rectangle. The game
//! works that rectangle out only on a tick: the location's tick (`debug_keys_update`,
//! f_004201d0) calls every object's screen-rectangle method, for characters
//! `character_screen_rect` (f_0042a930), which projects the model and its attachments with the
//! tick's position and camera. Once the characters and the camera were drawn between ticks
//! (characters.rs, camera.rs), the brackets ran up to a tick ahead of the walking hero and jumped
//! 30 times a second.
//!
//! **How:** when the brackets are drawn, the rectangle is worked out again by the game's own
//! function from what this drawing shows (the blended position, camera and projection), the
//! brackets drawn there, and the tick's rectangle and depth (which the function sets too) put
//! back, so the game's decisions see the original's state. Only inside a drawing that blends
//! something (`ui_mouse::drawing`). `--no-smooth-brackets` turns this off (the original).
//! With `--log-camera` a line per drawing: the tick's rectangle and the one drawn.

use bridge::Flow;
use bridge::battle::selection_brackets_draw;
use bridge::characters::character_screen_rect;
use bridge::heroes::{ACTIVE_HERO, Hero};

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
    fn of(hero: Hero) -> Self {
        ScreenRect {
            left: hero.screen_left().get(),
            top: hero.screen_top().get(),
            right: hero.screen_right().get(),
            bottom: hero.screen_bottom().get(),
            depth: hero.screen_depth().get(),
        }
    }
    fn put_back(self, hero: Hero) {
        hero.screen_left().set(self.left);
        hero.screen_top().set(self.top);
        hero.screen_right().set(self.right);
        hero.screen_bottom().set(self.bottom);
        hero.screen_depth().set(self.depth);
    }
}

/// Hook on `selection_brackets_draw`: draws the brackets at the rectangle this drawing shows.
pub fn draw() -> Flow {
    if crate::state().tick_brackets || !crate::game::motion::ui_mouse::drawing() {
        return Flow::RunOriginal;
    }
    let Some(hero) = ACTIVE_HERO.get().filter(|hero| hero.has_character_screen_rect()) else {
        return Flow::RunOriginal;
    };
    let tick = ScreenRect::of(hero);
    character_screen_rect(hero);
    if crate::state().log_camera {
        let shown = ScreenRect::of(hero);
        eprintln!(
            "gorky17: brackets: tick {},{},{},{} shown {},{},{},{}",
            tick.left, tick.top, tick.right, tick.bottom, shown.left, shown.top, shown.right, shown.bottom
        );
    }
    selection_brackets_draw::original();
    tick.put_back(hero);
    Flow::Done(())
}
