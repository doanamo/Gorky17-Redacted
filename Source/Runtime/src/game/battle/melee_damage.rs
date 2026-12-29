//! melee_damage.rs: no melee weapon has more damage than the Pistol (15), so that a weapon that
//! never misses and needs no ammo doesn't outdo the guns, and the Axe stays the strongest of
//! them: Axe 15, Baseball Bat and Crowbar 12, Bayonet 10. `--no-balanced-melee-damage` brings the
//! original's damage back.
//!
//! **The original** (`Runtime/Attacks.md`, "Melee weapons and the Pistol"): of the melee weapons
//! the game gives, only the Axe (20) has more than the Pistol; the Baseball Bat and the Crowbar
//! have as much and the Bayonet less (10).
//!
//! **The hooks:** a weapon's damage is a script variable of its object, which saves keep, so
//! changing the template alone would leave an Axe from an older save as it was. Once
//! `change_location` (every location and battle entered) or `load_game` is through and the
//! objects are there with their variables, every weapon of [`CHANGED`] gets its damage: the
//! port's, or the original's with the switch off, so a save made with the port's goes back too.
//! The inventory, the aiming cards and the damage roll all read that variable. (`level_init`
//! would not do: a loaded save does not run it, nor does entering the port.) Prints
//! `gorky17: melee damage: NAME OLD -> NEW` for each one changed.

use bridge::items::{AXE, BASEBALL_BAT, CROWBAR, Item};
use bridge::world::objects;

/// The melee weapons whose damage changes: item id, the original's damage, the port's.
const CHANGED: [(u32, i32, i32); 3] = [(AXE, 20, 15), (BASEBALL_BAT, 15, 12), (CROWBAR, 15, 12)];

/// Sets the damage of every weapon among the location's objects that [`CHANGED`] names.
pub fn set_all() {
    let balanced = crate::state().balanced_melee_damage;
    for item in objects(100_000).filter_map(|object| object.as_item()) {
        set(item, balanced);
    }
}

fn set(item: Item, balanced: bool) {
    let Some(wanted) = damage_for(item.id().get(), balanced) else { return };
    let Some(damage) = item.damage().get_checked() else { return };
    let old = damage.get();
    if old != wanted {
        damage.set(wanted);
        eprintln!("gorky17: melee damage: {} {old} -> {wanted}", item.object().name_text());
    }
}

/// The damage a weapon with this item id gets, or None when it keeps its own.
fn damage_for(id: u32, balanced: bool) -> Option<i32> {
    let &(_, original, port) = CHANGED.iter().find(|(changed, ..)| *changed == id)?;
    Some(if balanced { port } else { original })
}

#[cfg(test)]
mod tests {
    use super::{CHANGED, damage_for};
    use bridge::items::{AXE, BASEBALL_BAT, CROWBAR, STUN_GUN};

    /// The Pistol's damage (`cw_pistol.s`).
    const PISTOL: i32 = 15;

    #[test]
    fn no_melee_weapon_beats_the_pistol_and_the_axe_beats_the_rest() {
        assert!(CHANGED.iter().all(|&(_, original, port)| port < original && port <= PISTOL));
        assert!(damage_for(AXE, true) > damage_for(BASEBALL_BAT, true));
        assert!(damage_for(AXE, true) > damage_for(CROWBAR, true));
        assert_eq!(damage_for(AXE, true), Some(15));
        assert_eq!(damage_for(AXE, false), Some(20));
        assert_eq!(damage_for(STUN_GUN, true), None);
    }
}
