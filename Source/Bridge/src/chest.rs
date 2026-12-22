//! The chest window: the items of a chest or a body, which the active hero takes.

use bridge_macros::{game_function, game_struct};
use crate::items::Item;
use crate::world::WorldObject;

/// The chest window.
#[game_struct]
pub struct ChestWindow {
    /// Above 0 while the window is busy (the take does nothing then).
    #[at(0x64)]
    busy: i32,
    /// The number of rows.
    #[at(0x84)]
    row_count: i32,
    /// The rows, 0x40 bytes each.
    #[at(0x88, stride = 0x40)]
    row: [ChestRow],
}

/// One row of the chest window: one sort of item, with its items.
#[game_struct]
pub struct ChestRow {
    /// The row can be taken.
    #[at(0x4)]
    available: bool,
    /// The player picked the row.
    #[at(0x5)]
    picked: bool,
    /// The number of items in the row.
    #[at(0x8)]
    item_count: u32,
    /// The row's items.
    #[at(0x10)]
    item: [Option<Item>],
}

/// (chest, busy): opens the chest window on an open chest that holds something (script `funcID` 7, `cnt_itm` above 0; the object menu calls it instead of opening itself, each time the player looks into the chest): makes it the current window, fills a row for each of the chest script's `itm_1`, `itm_2`... (its items found by their names; ammo shown by its rounds; at most 12 items fit a row) and places it beside the hero; hooked (dynamic_loot.rs).
#[game_function(0x0045_64b0, thiscall, sure, hook = replace)]
pub fn chest_window_open(this: ChestWindow, chest: WorldObject, busy: u32);

/// The chest window's Take All / Take Selected (script "invgive", "takeitems1"): for each picked item, an ammo stack (kind 10) is added to the active hero's own stack of that item id (find_owner_item_stack) and the chest's item is then always flagged deleted, so the count is lost if the hero has no such stack; any other item gets SetOwner (set_item_owner).
#[game_function(0x0045_70c0, fastcall, sure, hook = replace)]
pub fn chest_take_items(window: ChestWindow) -> u32;
