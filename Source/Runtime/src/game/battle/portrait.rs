//! portrait.rs: the battle panel marks hero portraits as the inventory screen does: bars across
//! the portrait when the hero has a turn record in the battle, and the portrait greyed when its
//! action points are also below the limit.
//!
//! The inventory screen's draw (`f_0042ed90`) gives a hero's portrait to `draw_portrait`
//! (`f_0047d6e0`: rectangle, sprite, state) with state 3 (the diagonal bars) instead of 2 when
//! a battle is running, the hero has a turn record and its action points left, less what its
//! next action costs, are below the limit. The battle panel's draw (`f_004b1d50`) never makes
//! that test.
//!
//! **The hooks:**
//! - `draw_portrait`, called by the panel with its own portrait rectangles (one per party
//!   place): when the state is 2 and the same test holds for that place's hero, the original
//!   runs with state 3, so the game's own code draws the mark.
//! - `draw_sprite_frame`: the panel draws, after each portrait, the strip under it (frame 2 of
//!   its sprite set, 2 pixels right of the portrait and 50 below its top). For a hero the
//!   inventory marks (a battle is running and the hero has a turn record) the inventory screen's
//!   bars (frame 3 of
//!   inventory.spr: bars across the portrait and a gold frame) are drawn there too, at the
//!   portrait's x + 1, y + 1. The inventory screen loads its sprite set only while it is open,
//!   so we load our own reference to it the way `inventory_open` (`f_0042dce0`) does.

use bridge::Flow;
use bridge::battle::{ACTION_POINT_LIMIT, BATTLE_RUNNING};
use bridge::heroes::{Hero, PARTY, PORTRAIT_ACTED, PORTRAIT_NORMAL, draw_portrait};
use bridge::inventory::INVENTORY_SPRITES_FILE;
use bridge::panel::{PANEL_SPRITES, PORTRAIT_RECTS};
use bridge::program::game_file_path;
use bridge::sprites::{Rect, SPRITE_LIBRARY, SpriteSet, draw_sprite_frame, load_sprite_set};
use std::sync::Mutex;

/// `game_file_path`'s kind for inventory.spr, as `inventory_open` passes it.
const SPRITE_FILE_KIND: u32 = 1;
/// The frame of inventory.spr with the bars, and where it sits relative to the portrait.
const BARS_FRAME: u32 = 3;
const BARS_DX: i32 = 1;
const BARS_DY: i32 = 1;
/// The panel's strip under a portrait: its frame and where it sits relative to the portrait.
const STRIP_FRAME: u32 = 2;
const STRIP_DX: i32 = 2;
const STRIP_DY: i32 = 50;

/// Our own reference to inventory.spr (None until first needed).
static INVENTORY_SPRITES: Mutex<Option<SpriteSet>> = Mutex::new(None);

/// The party place whose panel portrait is `rect`'s, if any.
fn place_of(rect: Option<Rect>) -> Option<u32> {
    (0..PARTY.count().get()).find(|&i| Some(PORTRAIT_RECTS.rect(i)) == rect)
}

/// The hero at a party place, when the inventory would mark its portrait: a battle is running
/// and the hero has a turn record.
fn marked_hero(place: u32) -> Option<Hero> {
    if BATTLE_RUNNING.get() == 0 {
        return None;
    }
    PARTY.hero(place).get().filter(|hero| hero.turn_record().get() != 0)
}

/// Hook on `draw_portrait`: a panel portrait the inventory would grey is drawn with its bars.
pub fn draw(rect: Option<Rect>, sprite: Option<SpriteSet>, state: u32) -> Flow {
    if state != PORTRAIT_NORMAL || !crate::state().turn_marks {
        return Flow::RunOriginal;
    }
    let Some(hero) = place_of(rect).and_then(marked_hero) else {
        return Flow::RunOriginal;
    };
    let points = hero.action_points().get().map_or(0, |p| p.get()) as f32;
    if points - hero.action_cost().get() >= ACTION_POINT_LIMIT.get() {
        return Flow::RunOriginal;
    }
    draw_portrait::original(rect, sprite, PORTRAIT_ACTED);
    Flow::Done(())
}

/// Part of the hook on `draw_sprite_frame`: after the panel's strip under a marked hero's
/// portrait, draws the inventory screen's bars across the portrait. The call itself goes on.
pub fn bars(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) {
    if frame != STRIP_FRAME || part.is_none() || PANEL_SPRITES.get() != Some(set) || BATTLE_RUNNING.get() == 0 || !crate::state().turn_marks {
        return;
    }
    let strip_of = |i: u32| {
        let r = PORTRAIT_RECTS.rect(i);
        x == r.left().get().wrapping_add(STRIP_DX) && y == r.top().get().wrapping_add(STRIP_DY)
    };
    let Some(place) = (0..PARTY.count().get()).find(|&i| strip_of(i)) else {
        return;
    };
    if marked_hero(place).is_none() {
        return;
    }
    let loaded = *INVENTORY_SPRITES.lock().unwrap();
    let sheet = loaded.or_else(|| {
        let sheet = load_sprite_set(SPRITE_LIBRARY, game_file_path(SPRITE_FILE_KIND, INVENTORY_SPRITES_FILE));
        *INVENTORY_SPRITES.lock().unwrap() = sheet;
        sheet
    });
    if let Some(sheet) = sheet {
        let r = PORTRAIT_RECTS.rect(place);
        draw_sprite_frame(sheet, r.left().get().wrapping_add(BARS_DX), r.top().get().wrapping_add(BARS_DY), BARS_FRAME, None);
    }
}
