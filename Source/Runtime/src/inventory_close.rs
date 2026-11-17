//! inventory_close.rs: an item held on the mouse goes back to the bag when the inventory screen
//! closes, instead of vanishing (known bug 6 in PROJECT.md; a fix ahead of Phase 5b, the user
//! asked for it).
//!
//! **The original:** `inventory_update` (`f_0042dec0`) picks an item up by remembering it at
//! 0x5a5c18 and setting its place (the pointer at item+0x344) to 0 (0x42e33a). Every way of
//! putting it down sets the place again: a drop in the bag or on a slot, on another hero's
//! portrait, or a right click (0x42e6ba: place 1, 0x5a5c18 = 0). But Escape closes the screen
//! through `inventory_close` (`f_0042dd70`), which never looks at 0x5a5c18: the item keeps its
//! owner with place 0, is in no list and not in the world, and is gone after the next location
//! change.
//!
//! **The hook** (`replace` on `inventory_close`, always letting the original run): first does
//! what the right click does with a held item. `--original-inventory` turns it off.

use crate::cpu::{Cpu, rd32, wr32};

/// The item held on the mouse in the inventory screen (0 if none).
const HELD: u32 = 0x005a_5c18;
/// Item field: the pointer to its place (1 = the bag).
const PLACE: u32 = 0x344;

/// Hook on `inventory_close` (f_0042dd70): returns false, so the original always runs.
pub fn close(_c: &mut Cpu) -> bool {
    let item = rd32(HELD);
    if item == 0 || crate::state().original_inventory {
        return false;
    }
    wr32(rd32(item + PLACE), 1);
    wr32(HELD, 0);
    eprintln!("gorky17: inventory: closed with an item held, put back in the bag");
    false
}
