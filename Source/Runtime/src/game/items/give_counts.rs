//! give_counts.rs: while an item is held on the mouse in the inventory screen, or one is being given
//! from the battle panel (the give button, then an item: in and out of battle), the portraits show
//! how many of it each hero has, small in their top right corner; a hero with none has no number.
//!
//! **The original** shows no counts there: the inventory screen only the shown hero's, on the bag's
//! cells, the give modes only the item at the mouse.
//!
//! **The hooks:** in the inventory the numbers are drawn before the item's description
//! (`item_description_draw`), which the screen draws each frame after its portraits and their marks
//! and before the held item; on the panel with the strip under each portrait (`portrait.rs`,
//! `strip_place`). The count dialog (count_dialog.rs) has its own numbers on its portraits.
//!
//! `--no-new-item-transfer` turns it off, with the count dialog's new look; the original's looks don't have it.

use crate::game::items::item_badges;
use crate::state;
use bridge::Flow;
use bridge::battle::{BATTLE_GIVE_ITEM_MODE, CURRENT_MODE, GIVE_ITEM_MODE};
use bridge::heroes::PARTY;
use bridge::inventory::{HELD_ITEM, INVENTORY_PORTRAIT_RECTS};
use bridge::items::Item;
use bridge::panel::PORTRAIT_RECTS;
use bridge::sprites::Rect;
use std::sync::Mutex;

/// The numbers drawn last, by party place (--trace-game prints each change).
static DRAWN: Mutex<[i32; 8]> = Mutex::new([0; 8]);

fn enabled() -> bool {
    state().new_item_transfer && !crate::render::original_look::drawing()
}

/// The item being given from the battle panel.
fn given() -> Option<Item> {
    match CURRENT_MODE.get()? {
        mode if mode == GIVE_ITEM_MODE => mode.as_give_item_mode().item().get(),
        mode if mode == BATTLE_GIVE_ITEM_MODE => mode.as_battle_give_item_mode().item().get(),
        _ => None,
    }
}

/// Draws how many of `item` the hero at party place `place` has on the portrait in `rect`.
fn draw(item: Item, place: u32, rect: Rect) {
    let Some(hero) = PARTY.hero(place).get() else { return };
    let count = item_badges::owned(item, hero);
    let middle = |from: i32, to: i32| (from + to) / 2;
    item_badges::draw_hero_count(middle(rect.left().get(), rect.right().get()), middle(rect.top().get(), rect.bottom().get()), count);
    if state().trace_game
        && let Some(drawn) = DRAWN.lock().unwrap().get_mut(place as usize)
        && std::mem::replace(drawn, count) != count
    {
        eprintln!("gorky17: give counts: place {place} has {count} of item {:#x}", item.id().get());
    }
}

/// Hook on `item_description_draw`: the inventory's portraits, while an item is held on the mouse.
pub fn inventory() -> Flow {
    if enabled()
        && let Some(item) = HELD_ITEM.get()
    {
        for place in 0..PARTY.count().get() {
            draw(item, place, INVENTORY_PORTRAIT_RECTS.rect(place));
        }
    }
    Flow::RunOriginal
}

/// Part of the hook on `draw_sprite_frame`: the panel's portrait of party place `place`, while an
/// item is being given.
pub fn panel(place: u32) {
    if enabled()
        && let Some(item) = given()
    {
        draw(item, place, PORTRAIT_RECTS.rect(place));
    }
}
