//! portrait.rs: in a battle, a hero's portrait is greyed whenever the hero is out of moves (its
//! action points left don't reach a step), and the battle panel marks a hero who has acted with
//! bars across the portrait, as the inventory screen does.
//!
//! The inventory screen's draw (`f_0042ed90`) gives a hero's portrait to `draw_portrait`
//! (`f_0047d6e0`: rectangle, sprite, state) with state 3 (the greyed frame) instead of 2 when a
//! battle is running, the hero has acted this turn and its action points left, less those spent,
//! are below the limit. Walking spends points but doesn't count as acting, so a hero who only
//! walked stays coloured there with no move left. The battle panel's draw (`f_004b1d50`) greys
//! only a hero who can't act for the whole turn.
//!
//! **The hooks:**
//! - `draw_portrait`, called by either screen with its own portrait rectangles (one per party
//!   place): when the state is 2 and that place's hero is out of moves, the original runs with
//!   state 3, so the game's own code draws the greyed frame.
//! - `draw_sprite_frame`: the panel draws, after each portrait, the strip under it (frame 2 of
//!   its sprite set, 2 pixels right of the portrait and 50 below its top). For a hero who has
//!   acted the inventory screen's bars (frame 3 of
//!   inventory.spr: bars across the portrait and a gold frame) are drawn there too, at the
//!   portrait's x + 1, y + 1. The inventory screen loads its sprite set only while it is open,
//!   so we load our own reference to it the way `inventory_open` (`f_0042dce0`) does.

use bridge::Flow;
use bridge::battle::{ACTION_POINT_LIMIT, BATTLE_RUNNING};
use bridge::heroes::{Hero, PARTY, PORTRAIT_GREYED, PORTRAIT_NORMAL, draw_portrait};
use bridge::inventory::{INVENTORY_PORTRAIT_RECTS, INVENTORY_SPRITES_FILE};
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

/// The hero whose portrait on the battle panel or the inventory screen is `rect`'s, if any.
fn hero_of(rect: Option<Rect>) -> Option<Hero> {
    let rect = rect?;
    let place = (0..PARTY.count().get()).find(|&i| PORTRAIT_RECTS.rect(i) == rect || INVENTORY_PORTRAIT_RECTS.rect(i) == rect)?;
    PARTY.hero(place).get()
}

/// Whether the hero's action points left don't reach a step.
fn out_of_moves(hero: Hero) -> bool {
    let points = hero.action_points().get().map_or(0, |p| p.get()) as f32;
    points - hero.action_cost().get() < ACTION_POINT_LIMIT.get()
}

/// Hook on `draw_portrait`: in a battle, the portrait of a hero out of moves is drawn greyed.
pub fn draw(rect: Option<Rect>, sprite: Option<SpriteSet>, state: u32) -> Flow {
    if state != PORTRAIT_NORMAL || BATTLE_RUNNING.get() == 0 || !crate::state().turn_marks {
        return Flow::RunOriginal;
    }
    if !hero_of(rect).is_some_and(out_of_moves) {
        return Flow::RunOriginal;
    }
    draw_portrait::original(rect, sprite, PORTRAIT_GREYED);
    Flow::Done(())
}

/// inventory.spr, by our own reference: loaded at the first need and kept.
pub fn inventory_sprites() -> Option<SpriteSet> {
    let loaded = *INVENTORY_SPRITES.lock().unwrap();
    loaded.or_else(|| {
        let sheet = load_sprite_set(SPRITE_LIBRARY, game_file_path(SPRITE_FILE_KIND, INVENTORY_SPRITES_FILE));
        *INVENTORY_SPRITES.lock().unwrap() = sheet;
        sheet
    })
}

/// The party place whose strip under the portrait the panel draws with this `draw_sprite_frame`, if
/// it is one: the portrait is drawn by then.
pub fn strip_place(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) -> Option<u32> {
    if frame != STRIP_FRAME || part.is_none() || PANEL_SPRITES.get() != Some(set) {
        return None;
    }
    (0..PARTY.count().get()).find(|&i| {
        let r = PORTRAIT_RECTS.rect(i);
        x == r.left().get().wrapping_add(STRIP_DX) && y == r.top().get().wrapping_add(STRIP_DY)
    })
}

/// Part of the hook on `draw_sprite_frame`: with the panel's strip under the portrait (`place`)
/// of a hero who has acted, draws the inventory screen's bars across the portrait. The call itself goes on.
pub fn bars(place: u32) {
    if BATTLE_RUNNING.get() == 0 || !crate::state().turn_marks {
        return;
    }
    if !PARTY.hero(place).get().is_some_and(|hero| hero.turn_record().get() != 0) {
        return;
    }
    if let Some(sheet) = inventory_sprites() {
        let r = PORTRAIT_RECTS.rect(place);
        draw_sprite_frame(sheet, r.left().get().wrapping_add(BARS_DX), r.top().get().wrapping_add(BARS_DY), BARS_FRAME, None);
    }
}
