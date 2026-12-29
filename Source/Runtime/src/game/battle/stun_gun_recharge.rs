//! stun_gun_recharge.rs: the free stuns recharge for 8 turns instead of 4, the Stun Gun after a
//! shot and Medusa after her stun attack (her Short Attack), so most battles see one
//! of each and the darts, which do the same but are used up, have a use.
//!
//! **The original** (`Runtime/Interface.md`, "States and the status label"): firing sets the
//! weapon's count of turns, each start of the enemies' turn takes one, and it can fire again at
//! 0: fired in turn 1, it is ready in turn 5. The count is on the weapon, so handing the Stun Gun
//! to another hero doesn't help. It is cleared whenever the player gets control back, so every
//! battle starts with a charged one.
//!
//! **The hooks** (`replace` on `stun_gun_fired` and `medusa_stun_fired`, each only its own
//! class's): set the count to `--stun-gun-recharge TURNS` and `--medusa-stun-recharge TURNS` (4:
//! the original). The panel and the item list show it as they show the original's count.
//! The crazed Medusa the party fights has the same attack, but prefers her other one.

use bridge::items::{Item, medusa_stun_fired, stun_gun_fired};
use bridge::{Flow, place};

/// Hook on `stun_gun_fired`: the original, then the count set to the setting's.
pub fn fired(gun: Item) -> Flow<()> {
    stun_gun_fired::original(gun);
    set_recharge(gun, "stun gun", crate::state().stun_gun_recharge);
    Flow::Done(())
}

/// Hook on `medusa_stun_fired`: the original, then the count set to the setting's.
pub fn medusa_fired(attack: Item) -> Flow<()> {
    medusa_stun_fired::original(attack);
    set_recharge(attack, "medusa stun", crate::state().medusa_stun_recharge);
    Flow::Done(())
}

/// Sets the count of a `weapon` that has just fired, and logs it when that changes it.
fn set_recharge(weapon: Item, what: &str, turns: i32) {
    let original = weapon.recharge().get();
    if turns != original {
        weapon.recharge().set(turns);
        eprintln!("gorky17: {what} recharge: {} ({:x}): {original} -> {turns} turns", weapon.object().name_text(), place(weapon));
    }
}
