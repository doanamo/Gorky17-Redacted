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
//! **Hand slots** (the inventory's and the panel's) also get the count the bag shows for a stack
//! (the game shows none there): the item in the hand plus the bag's items of the same id (the
//! bag never holds the hand's item), so a thrown weapon shows the throws left.
//!
//! **Here** the hook on `fit_sprite_in_rect` draws the badges after the picture when the
//! rectangle is one of those slots and the sprite set is that slot's item's, so they land in the
//! picture the game is drawing into (the panel's, moved or scaled in a wide frame) and under what
//! the game draws later (the panel's "can't use" mark, the dragged item, the tooltip). The item
//! list (item_list.rs) is our own code and calls `draw` itself. The numbers are the tooltip's
//! (item_tooltip.rs): the damage of a weapon the item box shows stats for, the level text the
//! game's tooltip shows (string 0x241, "Lv." in English, "Poz." in Polish). A damage of 0 is not
//! shown, nor the Decoy's: its template sets `max_damage = 20`, but its hit only places the decoy
//! and deals no damage (`Runtime/EnemyAI.md`, the Decoy).

use crate::game::items::item_list::number_colour;
use crate::game::items::item_order::DECOY_CLASS;
use crate::game::items::item_tooltip::{damage_colour, level_text, weapon_damage};
use bridge::canvas::{draw_text, text_width};
use bridge::{Flow, GameStr};
use bridge::heroes::{ACTIVE_HERO, Hero};
use bridge::inventory::{BAG_CELL_COUNT, BAG_CELLS, HAND_SLOT, INVENTORY_BAG, INVENTORY_BAG_COUNT, INVENTORY_HERO};
use bridge::items::{Item, KIND_AMMO, PLACE_BAG};
use bridge::world::{self, WorldObject};
use bridge::panel::WEAPON_SLOT;
use bridge::sprites::{Rect, SpriteSet};
use bridge::with_game_str;
use std::sync::atomic::{AtomicBool, Ordering};

/// `--no-item-badges`: item pictures without the damage and level.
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
/// A hand slot's count: the font and place of the item list's stack counts (from the right and
/// the top), which clear the panel slot's right edge with two digits.
const COUNT_FONT: u32 = 3;
const COUNT_DX: i32 = 14;
const COUNT_DY: i32 = 7;
/// A guard against a broken object list.
const MAX_OBJECTS: usize = 100_000;
/// The game's text tag for its yellow (the tooltip's level).
const YELLOW: &[u8] = b"<yellow>";

/// Draws the badges of `item` (as `hero` has it) in the rectangle left, top, right, bottom.
pub fn draw(item: Item, hero: Option<Hero>, left: i32, top: i32, right: i32, bottom: i32) {
    if ORIGINAL_ITEM_BADGES.load(Ordering::Relaxed) {
        return;
    }
    let decoy = item.attack_kind().get_checked().is_some_and(|k| k.get() == DECOY_CLASS);
    if let Some(damage) = weapon_damage(item).filter(|&d| d > 0 && !decoy) {
        with_game_str(damage.to_string().as_bytes(), |text| draw_text(FONT, left + DAMAGE_X, top + DAMAGE_Y, text, damage_colour(), true));
    }
    if let Some(level) = hero.and_then(|hero| level_text(item, hero)) {
        let width = with_game_str(&level, |text| text_width(FONT, text));
        let drawn = [YELLOW, level.as_slice()].concat();
        let (x, y) = (right - LEVEL_X - width, (top + LEVEL_DY).min(bottom - LEVEL_BOTTOM));
        with_game_str(&drawn, |text| draw_text(FONT, x, y, text, 0, true));
    }
}

/// Draws stack count `count` (its digits) as "x13", the digits where the game puts them (their
/// left edge at `x`) and the x before them, so a count reads apart from the ammo, charges,
/// damage and level numbers; the game's plain digits with `--no-item-badges`.
pub fn draw_count(x: i32, y: i32, count: &[u8], colour: u32) {
    if ORIGINAL_ITEM_BADGES.load(Ordering::Relaxed) {
        with_game_str(count, |text| draw_text::original(COUNT_FONT, x, y, text, colour, true));
        return;
    }
    let marked = [b"x", count].concat();
    let shift = with_game_str(&marked, |text| text_width(COUNT_FONT, text)) - with_game_str(count, |text| text_width(COUNT_FONT, text));
    with_game_str(&marked, |text| draw_text::original(COUNT_FONT, x - shift, y, text, colour, true));
}

/// Where a hero's count has its right edge and top, from the portrait's middle: in the portrait's
/// top right corner.
const HERO_COUNT: (i32, i32) = (17, -21);

/// Draws how many of an item a hero has, on the hero's portrait with its middle at `x`, `y`;
/// nothing for none.
pub fn draw_hero_count(x: i32, y: i32, count: i32) {
    if count == 0 {
        return;
    }
    let digits = count.to_string();
    let width = with_game_str(digits.as_bytes(), |text| text_width(COUNT_FONT, text));
    draw_count(x + HERO_COUNT.0 - width, y + HERO_COUNT.1, digits.as_bytes(), number_colour());
}

/// Where the inventory screen's draw sets a bag cell's stack count (`COUNT_FONT`): its left
/// edge this far from the cell's right, `COUNT_DY` below its top.
const BAG_COUNT_DX: i32 = 10;

/// Hook on `draw_text`: the bag's stack counts (`BAG_COUNT_DX`), drawn by `draw_count`.
pub fn text(font: u32, x: i32, y: i32, text: GameStr, colour: u32, shadow: bool) -> Flow {
    let count = font == COUNT_FONT
        && shadow
        && (0..BAG_CELL_COUNT).map(|i| BAG_CELLS.rect(i)).any(|r| x == r.right().get() - BAG_COUNT_DX && y == r.top().get() + COUNT_DY);
    let digits = if count { text.to_bytes() } else { Vec::new() };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return Flow::RunOriginal;
    }
    draw_count(x, y, &digits, colour);
    Flow::Done(())
}

/// How many an item stands for: its count for ammo, else 1.
fn amount(item: Item) -> i32 {
    if item.kind_number() == KIND_AMMO { item.count().get().map_or(0, |c| c.get() as i32) } else { 1 }
}

/// The items of the same id as `item` that `hero` owns.
fn owned_items(item: Item, hero: Hero) -> impl Iterator<Item = Item> {
    let name = hero.name().map(|n| n.to_bytes());
    let id = item.id().get();
    // Only an item has an owner name: ask first (other objects have junk there).
    world::objects(MAX_OBJECTS)
        .filter_map(WorldObject::as_item)
        .filter(move |i| i.id().get() == id)
        .filter(move |i| name.as_ref().is_some_and(|name| i.owner().get_checked().is_some_and(|owner| owner.eq_ignore_ascii_case(name))))
}

/// How many of `item`'s sort `hero` has, counted as the count dialog counts the giving hero's.
pub fn owned(item: Item, hero: Hero) -> i32 {
    owned_items(item, hero).map(amount).sum()
}

/// How many of a hand item's sort its hero has: the one in the hand and those in the bag with
/// the same item id (for ammo, the counts), as `item_list_fill_and_sort` counts the bag's.
fn hand_count(item: Item, hero: Hero) -> i32 {
    let in_bag = |i: &Item| *i != item && i.place().get().is_some_and(|p| p.get() == PLACE_BAG);
    amount(item) + owned_items(item, hero).filter(in_bag).map(amount).sum::<i32>()
}

/// The count of a hand slot's item, where the bag shows a stack's count (font 3 at its upper
/// right): for ammo, or when the hero has more than one.
fn draw_hand_count(item: Item, hero: Hero, top: i32, right: i32) {
    let count = hand_count(item, hero);
    if item.kind_number() != KIND_AMMO && count < 2 {
        return;
    }
    draw_count(right - COUNT_DX, top + COUNT_DY, count.to_string().as_bytes(), number_colour());
}

/// The item and its hero shown in `rect`, when it is one of the game's item slots, and whether
/// it is a hand slot.
fn slot_item(rect: Rect) -> Option<(Item, Option<Hero>, bool)> {
    if rect == WEAPON_SLOT {
        let hero = ACTIVE_HERO.get()?;
        return Some((hero.hand().get()?, Some(hero), true));
    }
    if rect == HAND_SLOT {
        let hero = INVENTORY_HERO.get()?;
        return Some((hero.hand().get()?, Some(hero), true));
    }
    let cell = (0..BAG_CELL_COUNT).find(|&i| BAG_CELLS.rect(i) == rect)?;
    let index = super::bag_rows::first_entry() + cell as i32;
    if index < 0 || index >= INVENTORY_BAG_COUNT.get() {
        return None;
    }
    let item = INVENTORY_BAG.get()?.item(index as u32).get()?;
    Some((item, INVENTORY_HERO.get(), false))
}

/// After `fit_sprite_in_rect` drew `sprite` in `rect`: the badges, when the rectangle is an item
/// slot showing that item's picture.
pub fn after_fit(rect: Rect, sprite: Option<SpriteSet>) {
    let Some((item, hero, hand)) = slot_item(rect) else { return };
    // The bag's count, drawn next, and the badges stay inside the picture.
    crate::render::fonts::keep_inside(rect.left().get(), rect.top().get(), rect.right().get(), rect.bottom().get());
    if ORIGINAL_ITEM_BADGES.load(Ordering::Relaxed) {
        return;
    }
    if sprite.is_none() || item.sprite().get() != sprite {
        return;
    }
    let (top, right) = (rect.top().get(), rect.right().get());
    draw(item, hero, rect.left().get(), top, right, rect.bottom().get());
    if let (true, Some(hero)) = (hand, hero) {
        draw_hand_count(item, hero, top, right);
    }
}
