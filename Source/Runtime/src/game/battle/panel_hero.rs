//! panel_hero.rs: the battle panel's item list (the backpack button) stays open when the player
//! switches the active hero, showing the new hero's items, in walk mode and in combat.
//!
//! **The original:** `set_active_hero` (`f_0045acb0`) stores the new hero as the active one and
//! calls `panel_hero_changed` (`f_004b2c30`; its only caller). That function always closes the
//! item list. The two other popups follow the hero instead: if the stats popup or the weapon
//! skills popup is open and the hero is not the one the panel showed last, it opens it again for
//! the new hero. Then it calls `panel_ammo_refresh` (`f_004b2ca0`) at once and remembers the hero.
//! The list is exclusive with those two popups (opening it closes them), so while it is open
//! neither popup is, and the original's whole work is: close the list, refresh the ammo count,
//! remember the hero.
//!
//! **The hook** (`replace` on `panel_hero_changed`): when the list is open and no item from it is
//! waiting for a target, it does that work but keeps the list open, refilled for the new hero the
//! way the backpack button opens it (`item_list_open` `f_004b0ed0`: the active hero's items and
//! scroll position). Otherwise the original runs. `--original-item-list-switch` turns it off.

use bridge::Flow;
use bridge::heroes::Hero;
use bridge::panel::{ITEM_LIST, ITEM_LIST_OPEN, ITEM_PICKING, LAST_HERO, item_list_open, panel_ammo_refresh};

/// Hook on `panel_hero_changed`.
pub fn hero_changed(hero: Hero) -> Flow {
    if !ITEM_LIST_OPEN.get() || ITEM_PICKING.get() || crate::state().original_item_list_switch {
        return Flow::RunOriginal;
    }
    if LAST_HERO.get() != Some(hero) {
        item_list_open(ITEM_LIST);
        eprintln!("gorky17: item list: kept open for hero {hero:?}");
    }
    panel_ammo_refresh(true);
    LAST_HERO.set(Some(hero));
    Flow::Done(())
}
