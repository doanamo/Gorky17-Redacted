//! item_badges.rs: a weapon's picture shows its damage at its upper left, in red, and the hero's
//! level with it at its lower right, in yellow ("Lv.1"), in the inventory screen (the hand slot
//! and the bag), on the battle panel (the weapon in hand) and in the item list (a deliberate
//! addition: the original shows both only in the tooltip and the item box).
//!
//! **The original** draws an item's picture with `draw_portrait` (`f_0047d6e0`, the frame
//! behind it) and `fit_sprite_in_rect` (`f_0047d7b0`, the picture) in a rectangle of its own
//! tables: the inventory screen's draw (`f_0042ed90`) in the hand slot and the 16 bag cells (the
//! bag's entries from its scroll bar's position on), the battle panel's draw
//! (`battle_panel_draw` `f_004b1d50`) in the weapon slot (the active hero's weapon in hand; with
//! no weapon the panel's own empty picture, a different sprite set). The corners the badges use
//! are free: the bag shows a stack's count at the upper right, the panel and the item list the
//! ammo or charges at the lower left (the list its counts at the upper right).
//!
//! **Here** the hook on `fit_sprite_in_rect` draws the badges after the picture when the
//! rectangle is one of those slots and the sprite set is that slot's item's, so they land in the
//! picture the game is drawing into (the panel's, moved or scaled in a wide frame) and under what
//! the game draws later (the panel's "can't use" mark, the dragged item, the tooltip). The item
//! list (item_list.rs) is our own code and calls `draw` itself. The numbers are the tooltip's
//! (item_tooltip.rs): the damage of a weapon the item box shows stats for, the level text the
//! game's tooltip shows (string 0x241, "Lv." in English, "Poz." in Polish). A damage of 0 is not
//! shown.

use crate::game::items::item_tooltip::{damage_colour, level_text, weapon_damage};
use bridge::canvas::{draw_text, text_width};
use bridge::heroes::{ACTIVE_HERO, Hero};
use bridge::inventory::{BAG_CELL_COUNT, BAG_CELLS, HAND_SLOT, INVENTORY_BAG, INVENTORY_BAG_COUNT, INVENTORY_HERO, INVENTORY_SCROLL};
use bridge::items::Item;
use bridge::panel::WEAPON_SLOT;
use bridge::sprites::{Rect, SpriteSet};
use bridge::with_game_str;
use std::sync::atomic::{AtomicBool, Ordering};

/// `--original-item-badges`: item pictures without the damage and level.
pub static ORIGINAL_ITEM_BADGES: AtomicBool = AtomicBool::new(false);

/// The badges' font (the small one of the ammo and charges numbers).
const FONT: u32 = 2;
/// Where the damage is, from the rectangle's left and top: its left edge over the middle of the
/// ammo or charges icon at the lower left (the battery frame drawn at 3, its pixels 4 to 18).
const DAMAGE_X: i32 = 8;
const DAMAGE_Y: i32 = 7;
/// Where the level is: its right edge this far from the rectangle's right, and at the height
/// of the ammo or charges number (drawn at the rectangle's top + 43 on the panel and in the
/// item list), higher in a smaller rectangle (the inventory's cells, 46 and 47 high) so it
/// stays inside.
const LEVEL_X: i32 = 4;
const LEVEL_DY: i32 = 43;
const LEVEL_BOTTOM: i32 = 10;
/// The game's text tag for its yellow (the tooltip's level).
const YELLOW: &[u8] = b"<yellow>";

/// Draws the badges of `item` (as `hero` has it) in the rectangle left, top, right, bottom.
pub fn draw(item: Item, hero: Option<Hero>, left: i32, top: i32, right: i32, bottom: i32) {
    if ORIGINAL_ITEM_BADGES.load(Ordering::Relaxed) {
        return;
    }
    if let Some(damage) = weapon_damage(item).filter(|&d| d > 0) {
        with_game_str(damage.to_string().as_bytes(), |text| draw_text(FONT, left + DAMAGE_X, top + DAMAGE_Y, text, damage_colour(), true));
    }
    if let Some(level) = hero.and_then(|hero| level_text(item, hero)) {
        let width = with_game_str(&level, |text| text_width(FONT, text));
        let drawn = [YELLOW, level.as_slice()].concat();
        let (x, y) = (right - LEVEL_X - width, (top + LEVEL_DY).min(bottom - LEVEL_BOTTOM));
        with_game_str(&drawn, |text| draw_text(FONT, x, y, text, 0, true));
    }
}

/// The item and its hero shown in `rect`, when it is one of the game's item slots.
fn slot_item(rect: Rect) -> Option<(Item, Option<Hero>)> {
    if rect == WEAPON_SLOT {
        let hero = ACTIVE_HERO.get()?;
        return Some((hero.hand().get()?, Some(hero)));
    }
    if rect == HAND_SLOT {
        let hero = INVENTORY_HERO.get()?;
        return Some((hero.hand().get()?, Some(hero)));
    }
    let cell = (0..BAG_CELL_COUNT).find(|&i| BAG_CELLS.rect(i) == rect)?;
    let index = INVENTORY_SCROLL.position().get() + cell as i32;
    if index < 0 || index >= INVENTORY_BAG_COUNT.get() {
        return None;
    }
    let item = INVENTORY_BAG.get()?.item(index as u32).get()?;
    Some((item, INVENTORY_HERO.get()))
}

/// After `fit_sprite_in_rect` drew `sprite` in `rect`: the badges, when the rectangle is an item
/// slot showing that item's picture.
pub fn after_fit(rect: Rect, sprite: Option<SpriteSet>) {
    if ORIGINAL_ITEM_BADGES.load(Ordering::Relaxed) {
        return;
    }
    let Some((item, hero)) = slot_item(rect) else { return };
    if sprite.is_none() || item.sprite().get() != sprite {
        return;
    }
    draw(item, hero, rect.left().get(), rect.top().get(), rect.right().get(), rect.bottom().get());
}
