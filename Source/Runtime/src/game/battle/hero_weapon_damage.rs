//! hero_weapon_damage.rs: some of the heroes' weapons deal other damage than the original's.
//!
//! - The melee weapons a little less, as they never miss and need no ammo: Axe 18, Baseball Bat
//!   14, Crowbar 12 (the Bayonet keeps its 10). The Axe stays well ahead of the others and above
//!   the Pistol (15), a weapon a hero can specialize in. Off: `--no-balanced-melee-damage`.
//! - The Petrol Bottle 10, twice the original's and the Vodka Bottle's 5. Off:
//!   `--no-stronger-petrol-bottle`.
//!
//! **The original** (`Runtime/Attacks.md`, "Melee weapons and the Pistol" and "The bottles"): of
//! the melee weapons the game gives, only the Axe (20) has more than the Pistol; the Baseball Bat
//! and the Crowbar have as much and the Bayonet less (10). The two bottles are the same weapon but
//! for what armour stops.
//!
//! **The hooks:** a weapon's damage is a script variable of its object, which saves keep, so
//! changing the template alone would leave an Axe from an older save as it was. Once
//! `change_location` (every location and battle entered) or `load_game` is through and the
//! objects are there with their variables, every weapon of [`CHANGED`] gets its damage: the
//! port's, or the original's with its switch off, so a save made with the port's goes back too.
//! The inventory, the aiming cards and the damage roll all read that variable. (`level_init`
//! would not do: a loaded save does not run it, nor does entering the port.) Prints
//! `gorky17: weapon damage: NAME OLD -> NEW` for each one changed.

use bridge::items::{AXE, BASEBALL_BAT, CROWBAR, Item, PETROL_BOTTLE};
use bridge::world::objects;

/// The switch a weapon's change belongs to.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Switch {
    /// `--no-balanced-melee-damage`.
    Melee,
    /// `--no-stronger-petrol-bottle`.
    Petrol,
}

impl Switch {
    fn is_on(self) -> bool {
        match self {
            Switch::Melee => crate::state().balanced_melee_damage,
            Switch::Petrol => crate::state().stronger_petrol_bottle,
        }
    }
}

/// The weapons whose damage changes: item id, the original's damage, the port's, its switch.
const CHANGED: [(u32, i32, i32, Switch); 4] = [
    (AXE, 20, 18, Switch::Melee),
    (BASEBALL_BAT, 15, 14, Switch::Melee),
    (CROWBAR, 15, 12, Switch::Melee),
    (PETROL_BOTTLE, 5, 10, Switch::Petrol),
];

/// Sets the damage of every weapon among the location's objects that [`CHANGED`] names.
pub fn set_all() {
    for item in objects(100_000).filter_map(|object| object.as_item()) {
        set(item);
    }
}

fn set(item: Item) {
    let Some(wanted) = damage_for(item.id().get(), Switch::is_on) else { return };
    let Some(damage) = item.damage().get_checked() else { return };
    let old = damage.get();
    if old != wanted {
        damage.set(wanted);
        eprintln!("gorky17: weapon damage: {} {old} -> {wanted}", item.object().name_text());
    }
}

/// The damage a weapon with this item id gets, by whether its switch is on, or None when it
/// keeps its own.
fn damage_for(id: u32, on: impl Fn(Switch) -> bool) -> Option<i32> {
    let &(_, original, port, switch) = CHANGED.iter().find(|(changed, ..)| *changed == id)?;
    Some(if on(switch) { port } else { original })
}

#[cfg(test)]
mod tests {
    use super::{CHANGED, Switch, damage_for};
    use bridge::items::{AXE, BASEBALL_BAT, CROWBAR, PETROL_BOTTLE, STUN_GUN};

    /// The Pistol's damage (`cw_pistol.s`).
    const PISTOL: i32 = 15;

    #[test]
    fn only_the_axe_beats_the_pistol() {
        let melee = || CHANGED.iter().filter(|(.., switch)| *switch == Switch::Melee);
        assert!(melee().all(|&(_, original, port, _)| port < original));
        assert!(melee().all(|&(id, _, port, _)| (port > PISTOL) == (id == AXE)));
        assert!(damage_for(BASEBALL_BAT, |_| true) > damage_for(CROWBAR, |_| true));
        assert_eq!(damage_for(AXE, |_| true), Some(18));
        assert_eq!(damage_for(AXE, |_| false), Some(20));
        assert_eq!(damage_for(STUN_GUN, |_| true), None);
    }

    #[test]
    fn each_switch_changes_its_own_weapons() {
        let petrol = |switch| switch == Switch::Petrol;
        assert_eq!(damage_for(PETROL_BOTTLE, petrol), Some(10));
        assert_eq!(damage_for(AXE, petrol), Some(20));
        assert_eq!(damage_for(PETROL_BOTTLE, |switch| switch == Switch::Melee), Some(5));
    }
}
