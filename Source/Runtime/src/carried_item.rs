//! carried_item.rs: whether the game is carrying an item at the mouse (a give or use mode).
//!
//! In the modes that give or use an item, out of battle and in a battle (aim.rs lists them), the
//! game draws the item at the mouse with a soft shadow under it. The shadow darkens the picture by
//! reading the pixels under it: the only drawing of the location's interface pass that reads the
//! picture (`StudyLockReads.sh`). direct3d.rs skips that pass's read-back (`lock`, the write-only
//! interface Lock), so memory holds the background without the 3D picture and the GPU's
//! shadows: the shadow came out as the unlit background, bright pixels under the item in dark
//! places. While an item is carried, that Lock reads the picture back.
//!
//! The mode is the object at `CURRENT_MODE`; its vtable tells which one. The item is at +0x68 out
//! of battle and +0x6c in a battle (0 while the give mode waits for an item from the list).

use crate::cpu::rd32;

/// The current mode's object.
const CURRENT_MODE: u32 = 0x0065_1cbc;

/// The give and use modes' vtables (in .rdata; slot 1 is the update) and where each keeps its item.
const CARRYING_MODES: [(u32, u32); 4] = [
    (0x0050_8bc0, 0x68), // give_item_mode_update f_00450770
    (0x0050_8be0, 0x68), // use_item_mode_update f_00450af0
    (0x0050_8cd0, 0x6c), // battle_give_item_mode_update f_004536e0
    (0x0050_8cf0, 0x6c), // battle_use_item_mode_update f_00453ce0
];

/// An item is carried at the mouse: the current mode gives or uses one.
pub fn carried() -> bool {
    let mode = rd32(CURRENT_MODE);
    if mode == 0 {
        return false;
    }
    let vtable = rd32(mode);
    CARRYING_MODES.iter().any(|&(v, item)| v == vtable && rd32(mode + item) != 0)
}
