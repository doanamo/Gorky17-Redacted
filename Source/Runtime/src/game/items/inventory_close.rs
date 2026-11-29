//! inventory_close.rs: an item held on the mouse goes back to the bag when the inventory screen
//! closes, instead of vanishing (an original-game bug).
//!
//! **The original:** `inventory_update` (`f_0042dec0`) picks an item up by remembering it at
//! `HELD_ITEM` and setting its place to 0. Every way of
//! putting it down sets the place again: a drop in the bag or on a slot, on another hero's
//! portrait, or a right click (place: the bag, `HELD_ITEM` cleared). But Escape closes the screen
//! through `inventory_close` (`f_0042dd70`), which never looks at `HELD_ITEM`: the item keeps its
//! owner with place 0, is in no list and not in the world, and is gone after the next location
//! change.
//!
//! **The hook** (`replace` on `inventory_close`, always letting the original run): first does
//! what the right click does with a held item. `--no-return-held-item` turns it off.

use bridge::Flow;
use bridge::inventory::HELD_ITEM;

/// Hook on `inventory_close`: the original always runs.
pub fn close() -> Flow {
    if crate::state().original_inventory {
        return Flow::RunOriginal;
    }
    if let Some(item) = HELD_ITEM.get() {
        item.put_in_bag();
        HELD_ITEM.set(None);
        eprintln!("gorky17: inventory: closed with an item held, put back in the bag");
    }
    Flow::RunOriginal
}
