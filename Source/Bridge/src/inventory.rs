//! The inventory screen (screen 2).

use bridge_macros::{game_function, game_struct};
use crate::{GameStr, Var};
use crate::heroes::Hero;
use crate::items::Item;
use crate::panel::{PortraitRects, ScrollWidget};
use crate::sprites::{Rect, SpriteSet};
use crate::value::fixed;

/// The file name of the inventory screen's sprite set, "inventory.spr" (frame 3: the bars across
/// a portrait of a hero who has acted).
pub const INVENTORY_SPRITES_FILE: GameStr = GameStr(fixed(0x0051_f5cc));

/// The inventory screen's portrait rectangles.
pub const INVENTORY_PORTRAIT_RECTS: PortraitRects = PortraitRects(fixed(0x0051_f458));

/// The item held on the mouse in the inventory screen. `inventory_update` sets it when an item
/// is picked up (and the item's place to 0); every way of putting it down clears it.
pub const HELD_ITEM: Var<Option<Item>> = Var::at(0x005a_5c18);

/// The hero whose inventory the screen shows.
pub const INVENTORY_HERO: Var<Option<Hero>> = Var::at(0x005a_5c08);

/// The items in the shown hero's bag, one per stack (`INVENTORY_BAG_COUNT` of them; the screen
/// shows `BAG_CELLS` from the scroll bar's position on).
pub const INVENTORY_BAG: Var<Option<BagItems>> = Var::at(0x005a_5bac);
/// How many entries `INVENTORY_BAG` has.
pub const INVENTORY_BAG_COUNT: Var<i32> = Var::at(0x005a_5bb8);
/// How many of each `INVENTORY_BAG` entry the hero has (ammo: the rounds), in the same order.
pub const INVENTORY_BAG_COUNTS: Var<Option<BagCounts>> = Var::at(0x005a_5b94);

/// The bag entries' counts.
#[game_struct]
pub struct BagCounts {
    #[at(0x0)]
    count: [i32],
}

/// The bag's items.
#[game_struct]
pub struct BagItems {
    #[at(0x0)]
    item: [Option<Item>],
}

/// The bag's scroll bar (its position: the first entry shown; bag_rows.rs makes it a row).
pub const INVENTORY_SCROLL: ScrollWidget = ScrollWidget(fixed(0x005a_5bc0));

/// The bag's cells: two columns of eight, 70 x 46 pixels each, the first column from the top,
/// then the second (bag_rows.rs puts them in row order).
#[game_struct]
pub struct BagCells {
    /// The rectangle of the shown entry `index`.
    #[at(0x0, stride = 16)]
    rect: [Rect],
}

/// The bag's cell rectangles.
pub const BAG_CELLS: BagCells = BagCells(fixed(0x0051_f4c8));
/// How many bag cells the screen has.
pub const BAG_CELL_COUNT: u32 = 16;

/// The rectangle of the hand slot (the weapon; 77 x 47 pixels).
pub const HAND_SLOT: Rect = Rect(fixed(0x0051_f408));

/// Closes the inventory screen (Exit, Escape); does not put back an item held on the mouse (HELD_ITEM, the original's bug); hooked (inventory_close.rs).
#[game_function(0x0042_dd70, cdecl, sure, hook = replace)]
pub fn inventory_close();

/// The inventory screen's tick (screen 2): its widgets, the dragged item, tooltips.
#[game_function(0x0042_dec0, untyped, sure)]
pub fn inventory_update();

/// The inventory screen's item box: name, then ammo count, or Max Damage and the light/medium/heavy armor percentages (100 - [[item+0x1a84/88/8c]]) of a weapon, or the flags of a kind 0x14/0x1e item; its draw calls it each frame after the portraits; hooked (give_counts.rs).
#[game_function(0x0042_e790, cdecl, sure, hook = replace)]
pub fn item_description_draw();

/// Fills `INVENTORY_BAG` and `INVENTORY_BAG_COUNTS` with the shown hero's bag items of one tab (0: weapons and ammo with a count, 1: kinds 0x14 and 0x1e, 2: the rest; one entry per id, counted); tab 0 is then ordered each weapon followed by its ammo, then the rest, each in the location's object order; hooked (item_order.rs).
#[game_function(0x0042_f370, cdecl, sure, hook = replace)]
pub fn inventory_bag_fill(tab: i32);

/// The count dialog ("GiveMan.spr"): how many of a stack to give, asked when it is dropped on
/// another hero's portrait in the inventory or given from the battle panel.
#[game_struct]
pub struct CountDialog {
    /// Its sprite set (frame 0 the panel, 1 to 4 its buttons pressed: -, +, Accept, Cancel).
    #[at(0x4)]
    sprites: Option<SpriteSet>,
    /// How many there are to give (the most the count takes), and the count, from 1 at the start.
    #[at(0x8)]
    owned: i32,
    #[at(0xc)]
    count: i32,
    /// Opened by the inventory screen; else it is the current mode, over the location.
    #[at(0x10)]
    from_inventory: bool,
    /// The item given.
    #[at(0x14)]
    item: Option<Item>,
    /// The hero who gives it and the one who gets it.
    #[at(0x18)]
    giver: Option<Hero>,
    #[at(0x1c)]
    receiver: Option<Hero>,
    /// The button the mouse went down on and the one it is over (-1: none).
    #[at(0x2c)]
    pressed: i32,
    #[at(0x30)]
    hovered: i32,
}

/// Opens the count dialog (thiscall: the giving hero, the hero it goes to, the item, whether from the inventory): makes it the current mode unless from the inventory, counts what the hero has and starts at 1; the first time it moves the table of its buttons' and texts' places to 260, 140.
#[game_function(0x004b_2fb0, untyped, sure)]
pub fn count_dialog_open();

/// The count dialog's update (its vtable +4 as the mode; `inventory_update` calls it): a button acts when the mouse is let go over the one it went down on, Escape or a right click cancels; 2 when it closed, else 0; hooked (count_dialog.rs).
#[game_function(0x004b_3110, thiscall, sure, hook = replace)]
pub fn count_dialog_update(this: CountDialog) -> u32;

/// Closes the count dialog: the mode before becomes current again (not from the inventory), and its sprite set is let go.
#[game_function(0x004b_3280, thiscall, sure)]
pub fn count_dialog_close(this: CountDialog);

/// Draws the count dialog (the item's picture and name, the count between - and +, Accept and Cancel), after the battle panel when it was opened from there; the inventory screen draws it over its hand slot; hooked (count_dialog.rs; fonts.rs: its text ignores the item pictures under it).
#[game_function(0x004b_3330, thiscall, sure, hook = replace)]
pub fn count_dialog_draw(this: CountDialog);

/// The count dialog's confirm (item dragged onto another hero's portrait in the inventory): moves the chosen number of an ammo stack from the source hero's stack to the destination hero's (both found by find_owner_item_stack; nothing happens if either is missing); an emptied stack that is the equipped item goes back to the bag, never deleted; other items change owner; then closes the dialog.
#[game_function(0x004b_3630, thiscall, sure)]
pub fn item_count_transfer(this: CountDialog);
