//! empty_chests.rs: a chest that is open and empty no longer pulses as if it held something.
//!
//! **The original:** `item_draw` (f_004adb20) draws an item on the ground with its alpha pulsing
//! with the clock (a highlight) while its script's `visible` is set and a hero stands near (the
//! item's tick looks every 10 ticks). A chest's `class_init` sets `visible` and nothing clears it,
//! so an open, empty chest pulses like one still to search.
//!
//! **How:** for an open, empty chest (`Item::is_empty_open_chest`) the game's draw runs with the
//! hero-near flag cleared, which draws it steady, and the flag is put back after. Should a game
//! exception jump over the hook, the item's tick sets the flag again within 10 ticks.
//! `--no-steady-empty-chests` turns this off (the original).

use super::lying_weapons;
use bridge::Flow;
use bridge::items::{Item, item_draw};

/// Hook on `item_draw`: an open, empty chest drawn without the pulse, a gun on its side.
pub fn draw(item: Item) -> Flow {
    let near = item.hero_near().get();
    if crate::state().pulsing_empty_chests || near == 0 || !item.is_empty_open_chest() {
        lying_weapons::draw(item);
        return Flow::Done(());
    }
    item.hero_near().set(0);
    item_draw::original(item);
    item.hero_near().set(near);
    Flow::Done(())
}
