//! bomb_damage.rs: the Time Bomb's item says what its blast deals: 40 damage, the same through
//! every armour. The blast itself stays as in the original. `--no-real-bomb-damage` brings the
//! original's numbers back.
//!
//! **The original** (`Runtime/Attacks.md`, "The Time Bomb's two weapons"): the item
//! (`cw_time_bomb.s`) has 80 damage, of which medium armour stops 15% and heavy 20%, but only
//! places the bomb. What goes off is another weapon (`wp_timebomb_explode.s`) with 40 damage
//! that no armour stops, so the item's numbers are shown and never dealt.
//!
//! **The hooks:** as in hero_weapon_damage.rs, the numbers are script variables of the item's object,
//! which saves keep, so they are set on every Time Bomb once `change_location` or `load_game` is
//! through: the blast's, or the original's with the switch off. The inventory's item box, the
//! tooltip, the badge and the aiming cards all read them. Prints
//! `gorky17: bomb damage: NAME OLD -> NEW` for each one changed.

use bridge::items::{Item, TIME_BOMB};
use bridge::world::objects;

/// What a weapon's item says of its hit.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    damage: i32,
    /// The percentages that light, medium and heavy armour stop.
    armour_stops: [i32; 3],
}

/// The item's own numbers (`cw_time_bomb.s`).
const ORIGINAL: Shown = Shown { damage: 80, armour_stops: [0, 15, 20] };

/// The blast's (`wp_timebomb_explode.s`, which leaves the armour percentages at 0).
const BLAST: Shown = Shown { damage: 40, armour_stops: [0, 0, 0] };

/// Sets the numbers of every Time Bomb among the location's objects.
pub fn set_all() {
    let wanted = if crate::state().real_bomb_damage { BLAST } else { ORIGINAL };
    for item in objects(100_000).filter_map(|object| object.as_item()).filter(|item| item.id().get() == TIME_BOMB) {
        set(item, wanted);
    }
}

fn set(item: Item, wanted: Shown) {
    let (Some(damage), Some(light), Some(medium), Some(heavy)) = (
        item.damage().get_checked(),
        item.light_armour_stops().get_checked(),
        item.medium_armour_stops().get_checked(),
        item.heavy_armour_stops().get_checked(),
    ) else {
        return;
    };
    let old = Shown { damage: damage.get(), armour_stops: [light.get(), medium.get(), heavy.get()] };
    if old == wanted {
        return;
    }
    damage.set(wanted.damage);
    for (stops, percent) in [light, medium, heavy].into_iter().zip(wanted.armour_stops) {
        stops.set(percent);
    }
    eprintln!("gorky17: bomb damage: {} {} -> {}", item.object().name_text(), old.damage, wanted.damage);
}
