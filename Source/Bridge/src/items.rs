//! Items: in a hero's bag or hands, in a chest, on the ground. An item is a world object
//! (`WorldObject::as_item`).

use bridge_macros::{game_function, game_struct};
use crate::{GameStr, Var};
use crate::world::WorldObject;

/// An item object.
#[game_struct]
pub struct Item {
    /// Its item id (the same for every item of one sort, such as one ammo type).
    #[at(0x58)]
    id: u32,
    /// Where it is: points at a place number (`PLACE_BAG`, ...); 0 while held on the mouse.
    #[at(0x344)]
    place: Option<Var<u32>>,
    /// Points at its kind number (`KIND_AMMO`, ...). Several items share one kind number.
    #[at(0x368)]
    kind: Option<Var<u32>>,
}

/// The place number of a hero's bag.
pub const PLACE_BAG: u32 = 1;
/// The kind number of ammo: the item keeps a count, and taking more adds to a stack.
pub const KIND_AMMO: u32 = 10;
/// A kind number of plain items, which are given with `set_item_owner` and keep their object.
pub const KIND_PLAIN: u32 = 0x14;

/// Anything below this is not a guest pointer (the first 64 KB are never mapped).
const MIN_POINTER: u32 = 0x1_0000;

impl Item {
    /// The item as a world object.
    pub fn object(self) -> WorldObject {
        WorldObject(self.0)
    }
    /// Its kind number, or 0 when its kind pointer is not a real pointer.
    pub fn kind_number(self) -> u32 {
        use crate::value::sealed::Address;
        // Read as a plain number: a broken kind pointer must not be followed.
        let pointer = crate::machine::rd32(self.kind().address(crate::value::TOKEN).get());
        if pointer < MIN_POINTER { 0 } else { crate::machine::rd32(pointer) }
    }
    /// Puts it in its owner's bag (what a right click on the held item does).
    pub fn put_in_bag(self) {
        if let Some(place) = self.place().get() {
            place.set(PLACE_BAG);
        }
    }
}

/// (user, target hero, item): a healing item (kind 0x14) applied by hero_apply_healing_item, then out of the user's hand and marked deleted (+0x60); 1 if used.
#[game_function(0x0047_b900, untyped, sure)]
pub fn use_healing_item();

/// (hero, item): true for ammo (kind 10) or when another item with the same id and owner exists; the give modes open the count dialog then.
#[game_function(0x0047_d810, untyped, sure)]
pub fn hero_has_more_of_item();

/// The item object with a given item id (+0x58) owned by a given hero name (+0x354), searching the global item list; null if none.
#[game_function(0x0047_d880, cdecl, sure)]
pub fn find_owner_item_stack(id: u32, owner: GameStr) -> Option<Item>;

/// Reads the item's script variable "Owner" into +0x354 (a default name if it has none).
#[game_function(0x004a_d240, untyped, sure)]
pub fn item_owner_from_script();

/// Sets the item's script variable "Owner" (arg: the new owner's name), then item_owner_from_script; the give and SetOwner use it.
#[game_function(0x004a_dad0, untyped, sure)]
pub fn set_item_owner();

/// Draws an item lying on the ground (vtable +0x50 of class 0x50b540; only when its place +0x344 is 0): position through the pointers at +0x330/+0x334/+0x338, angle +0x340, scale +0x33c.
#[game_function(0x004a_db20, untyped, guess)]
pub fn item_draw();

/// Thiscall on an item, (place): 1 bag, 0xb hand, 0xd armour; 0 runs a branch that also changes the owner (not studied).
#[game_function(0x004a_dd00, untyped, sure)]
pub fn item_set_place();
