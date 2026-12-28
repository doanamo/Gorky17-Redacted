//! stun_gun_recharge.rs: the Stun Gun recharges for 8 turns after a shot instead of 4, so most
//! battles see one shot of it and the darts, which do the same but are used up, have a use.
//!
//! **The original** (`Runtime/Interface.md`, "States and the status label"): firing sets the
//! weapon's count of turns, each start of the enemies' turn takes one, and it can fire again at
//! 0: fired in turn 1, it is ready in turn 5. The count is on the weapon, so handing it to
//! another hero doesn't help. It is cleared whenever the player gets control back, so every
//! battle starts with a charged one.
//!
//! **The hook** (`replace` on `stun_gun_fired`, which only the Stun Gun's class has): sets the
//! count to `--stun-gun-recharge TURNS` (4: the original). The panel and the item list show it as
//! they show the original's count.

use bridge::items::{Item, stun_gun_fired};
use bridge::{Flow, place};

/// Hook on `stun_gun_fired`: the original, then the count set to the setting's.
pub fn fired(gun: Item) -> Flow<()> {
    stun_gun_fired::original(gun);
    let turns = crate::state().stun_gun_recharge;
    let original = gun.recharge().get();
    if turns != original {
        gun.recharge().set(turns);
        eprintln!("gorky17: stun gun recharge: {} ({:x}): {original} -> {turns} turns", gun.object().name_text(), place(gun));
    }
    Flow::Done(())
}
