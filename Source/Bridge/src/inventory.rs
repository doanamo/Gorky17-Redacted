//! The inventory screen (screen 2).

use bridge_macros::game_function;
use crate::{GameStr, Var};
use crate::items::Item;
use crate::value::fixed;

/// The file name of the inventory screen's sprite set, "inventory.spr" (frame 3: the bars across
/// a portrait of a hero who has acted).
pub const INVENTORY_SPRITES_FILE: GameStr = GameStr(fixed(0x0051_f5cc));

/// The item held on the mouse in the inventory screen. `inventory_update` sets it when an item
/// is picked up (and the item's place to 0); every way of putting it down clears it.
pub const HELD_ITEM: Var<Option<Item>> = Var::at(0x005a_5c18);

/// Closes the inventory screen (Exit, Escape); does not put back an item held on the mouse (HELD_ITEM, the original's bug); hooked (inventory_close.rs).
#[game_function(0x0042_dd70, cdecl, sure, hook = replace)]
pub fn inventory_close();

/// The inventory screen's tick (screen 2): its widgets, the dragged item, tooltips.
#[game_function(0x0042_dec0, untyped, sure)]
pub fn inventory_update();

/// The inventory screen's item box: name, then ammo count, or Max Damage and the light/medium/heavy armor percentages (100 - [[item+0x1a84/88/8c]]) of a weapon, or the flags of a kind 0x14/0x1e item.
#[game_function(0x0042_e790, untyped, sure)]
pub fn item_description_draw();

/// The count dialog's confirm (item dragged onto another hero's portrait in the inventory): moves the chosen number of an ammo stack from the source hero's stack to the destination hero's (both found by find_owner_item_stack; nothing happens if either is missing); an emptied stack that is the equipped item goes back to the bag, never deleted; other items change owner.
#[game_function(0x004b_3630, untyped, guess)]
pub fn item_count_transfer();
