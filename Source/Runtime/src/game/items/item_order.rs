//! item_order.rs: the battle panel's item list and the inventory screen's bag list their items
//! by group: weapons, ammo, one-use strikes and bombs, throwables, the Decoy, melee weapons, the
//! Matches, utility items, healing items. Inside a
//! group the highest damage comes first (the healing items: the most health points); ammo
//! follows the order of the weapons that fire it.
//!
//! **The original** fills both lists from the location's object list, one entry per item id,
//! and orders them only roughly: the item list (`item_list_fill_and_sort` `f_004b1510`) each
//! weapon followed by its ammo, then the other ammo, then the rest; the inventory screen
//! (`inventory_bag_fill` `f_0042f370`, one tab at a time: 0 weapons and ammo, 1 healing items
//! and armour, 2 the rest) the same for tab 0 and nothing for the others. Within each part the
//! order is the object list's, about the order the items were made or picked up, so the same
//! weapons stand in a different order for each hero.
//!
//! **Here** both are replaced (hooks.rs): the original fills and orders the list, then its
//! entries (the item list's entry pointers; the bag's items with their counts, side by side) are
//! sorted again, stably, so entries with the same group and value keep the game's order. The
//! groups come from the weapon's class (`classType`, the item's attack kind) and kind number:
//! - weapons: whatever a weapon is that is not below: guns, the throwers and the Stun Gun
//!   (charges);
//! - ammo: kind `KIND_AMMO`: first the ammo of the weapon in the hero's hand, then in the order
//!   of the weapons that fire it, then ammo for no weapon the hero has;
//! - strikes: `STRIKE_CLASSES` (Missile, Thunderbolt, Energy Generator, Time Bomb) and the
//!   Explosives (by item id: they share their class with the Grenade);
//! - throwables: `THROWN_CLASSES` (grenades, Molotov, bottles, Throwing Knife);
//! - the Decoy: `DECOY_CLASS`;
//! - melee: `MELEE_CLASS` (Axe, Bat, Bayonet, Crowbar, ...);
//! - the Matches: `MATCHES_CLASS`;
//! - utility: everything else (vests, the key, ...);
//! - healing: kind `KIND_PLAIN` (the antidotes too), by the health points they give.
//!
//! `--no-sorted-items` keeps the game's order.

use crate::game::items::item_tooltip::weapon_damage;
use crate::state;
use bridge::heroes::{ACTIVE_HERO, Hero};
use bridge::inventory::{INVENTORY_BAG, INVENTORY_BAG_COUNT, INVENTORY_BAG_COUNTS, INVENTORY_HERO, inventory_bag_fill};
use bridge::items::{EXPLOSIVES, Item, KIND_AMMO, KIND_PLAIN};
use bridge::panel::{ITEM_LIST, ItemList, ItemListEntry, item_list_fill_and_sort};
use bridge::Flow;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// A hash of the order last printed (--trace-game).
static LAST: AtomicU64 = AtomicU64::new(0);

/// The groups, in the order they are listed.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Group {
    Weapon,
    Ammo,
    Strike,
    Throwable,
    Decoy,
    Melee,
    Matches,
    Utility,
    Healing,
}

/// The hero weapon classes that are thrown and used up: Grenade and Explosives (11), Throwing
/// Knife (12), Molotov Cocktail (15), Petrol and Vodka Bottle (20), Stun Grenade (22), Combat Gas
/// Grenade (23).
const THROWN_CLASSES: [i32; 6] = [11, 12, 15, 20, 22, 23];

/// The hero weapon classes used up in one big hit: the strikes called in on a tile (8: Missile,
/// Thunderbolt, Energy Generator) and the Time Bomb (9).
const STRIKE_CLASSES: [i32; 2] = [8, 9];

/// The Decoy's class (placed on a tile, it draws the enemies).
pub(crate) const DECOY_CLASS: i32 = 18;

/// The Matches' class (no damage: they set a target alight).
const MATCHES_CLASS: i32 = 21;

/// The hero weapon class that hits only the tile next to the hero: Axe, Baseball Bat, Bayonet,
/// Crowbar and the cut Hammer, Knuckle Duster and Stiletto.
const MELEE_CLASS: i32 = 10;


/// What the order needs to know of one entry.
#[derive(Clone, Copy, Debug)]
struct Entry {
    group: Group,
    /// Its item id.
    id: u32,
    /// Its damage (a weapon) or health points (a healing item).
    value: Option<i32>,
    /// The item id of the ammo it fires (a weapon).
    ammo: Option<u32>,
}

/// The group and values of an item.
fn entry(item: Item) -> Entry {
    let kind = item.kind().get_checked().map_or(0, |k| k.get());
    let id = item.id().get();
    let (group, value) = if kind == KIND_AMMO {
        (Group::Ammo, None)
    } else if kind == KIND_PLAIN {
        (Group::Healing, item.healing().get_checked().map(|h| h.get()))
    } else if let Some(damage) = weapon_damage(item) {
        let class = item.attack_kind().get_checked().map_or(0, |k| k.get());
        let group = if STRIKE_CLASSES.contains(&class) || id == EXPLOSIVES {
            Group::Strike
        } else if THROWN_CLASSES.contains(&class) {
            Group::Throwable
        } else if class == DECOY_CLASS {
            Group::Decoy
        } else if class == MELEE_CLASS {
            Group::Melee
        } else if class == MATCHES_CLASS {
            Group::Matches
        } else {
            Group::Weapon
        };
        (group, Some(damage))
    } else {
        (Group::Utility, None)
    };
    Entry { group, id, value, ammo: if group == Group::Weapon { item.ammo_id() } else { None } }
}

/// The item id of the ammo the weapon in the hero's hand fires.
fn hand_ammo(hero: Option<Hero>) -> Option<u32> {
    hero?.hand().get()?.ammo_id()
}

/// The new order of `entries`, with `hand_ammo` the ammo of the weapon in the hand: the index of
/// the entry for each place.
fn order(entries: &[Entry], hand_ammo: Option<u32>) -> Vec<usize> {
    // The higher the value the earlier; entries without one come last in their group.
    let by_value = |e: &Entry| e.value.map_or(i64::MAX, |v| -(v as i64));
    let mut weapons: Vec<&Entry> = entries.iter().filter(|e| e.group == Group::Weapon).collect();
    weapons.sort_by_key(|e| by_value(e));
    let key = |e: &Entry| match e.group {
        Group::Ammo if hand_ammo == Some(e.id) => -1,
        Group::Ammo => weapons.iter().position(|w| w.ammo == Some(e.id)).map_or(i64::MAX, |p| p as i64),
        _ => by_value(e),
    };
    let mut places: Vec<usize> = (0..entries.len()).collect();
    places.sort_by_key(|&i| (entries[i].group, key(&entries[i])));
    places
}

/// Prints the list's item ids in their order when it differs from the last one printed
/// (--trace-game).
fn trace(list: &str, entries: &[Entry], places: &[usize]) {
    if !state().trace_game {
        return;
    }
    let ids: Vec<String> = places.iter().map(|&i| entries[i].id.to_string()).collect();
    let text = format!("{list}: {}", ids.join(" "));
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    if LAST.swap(hash, Ordering::Relaxed) != hash {
        eprintln!("gorky17: item order: {text}");
    }
}

/// The new order of entries described by `infos` (the game's own with `--no-sorted-items`),
/// printed with --trace-game; None when nothing is to change.
fn places(list: &str, infos: &[Entry], hero: Option<Hero>) -> Option<Vec<usize>> {
    let original = state().original_item_order;
    if original && !state().trace_game {
        return None;
    }
    let places = if original { (0..infos.len()).collect() } else { order(infos, hand_ammo(hero)) };
    trace(list, infos, &places);
    (!original).then_some(places)
}

/// The game's own order of the item list's entries and of the bag's items with their counts,
/// as last filled (for the original's look, `as_original`).
static LIST_ORDER: Mutex<Vec<Option<ItemListEntry>>> = Mutex::new(Vec::new());
static BAG_ORDER: Mutex<Vec<(Option<Item>, i32)>> = Mutex::new(Vec::new());

/// Whether `now` holds the same entries as `game` (in any order).
fn same_entries<T: PartialEq>(game: &[T], now: &[T]) -> bool {
    game.len() == now.len() && game.iter().all(|g| now.contains(g))
}

/// Runs `draw` with the item list and the bag in the game's own order (when they still hold the
/// entries they were filled with), then puts the new order back unless `draw` filled them again:
/// for the original's look, its drawing and, in the window, its tick.
pub fn as_original(draw: impl FnOnce()) {
    if state().original_item_order {
        return draw();
    }
    let list = ITEM_LIST.entries().get().map(|e| (e, ITEM_LIST.count().get().max(0) as u32));
    let list_now: Vec<_> = list.map_or(Vec::new(), |(e, n)| (0..n).map(|i| e.entry(i).get()).collect());
    let list_game = LIST_ORDER.lock().unwrap().clone();
    let list = list.filter(|_| list_game != list_now && same_entries(&list_game, &list_now));
    let bag = INVENTORY_BAG.get().zip(INVENTORY_BAG_COUNTS.get());
    let n = INVENTORY_BAG_COUNT.get().max(0) as u32;
    let bag_now: Vec<_> = bag.map_or(Vec::new(), |(items, counts)| (0..n).map(|i| (items.item(i).get(), counts.count(i).get())).collect());
    let bag_game = BAG_ORDER.lock().unwrap().clone();
    let bag = bag.filter(|_| bag_game != bag_now && same_entries(&bag_game, &bag_now));
    let set_list = |order: &[Option<ItemListEntry>]| {
        if let Some((entries, _)) = list {
            order.iter().enumerate().for_each(|(i, e)| entries.entry(i as u32).set(*e));
        }
    };
    let set_bag = |order: &[(Option<Item>, i32)]| {
        if let Some((items, counts)) = bag {
            for (i, (item, count)) in order.iter().enumerate() {
                items.item(i as u32).set(*item);
                counts.count(i as u32).set(*count);
            }
        }
    };
    set_list(&list_game);
    set_bag(&bag_game);
    draw();
    // A list or bag filled again meanwhile (a tick's click) stays as filled.
    let list_after: Vec<_> = list.map_or(Vec::new(), |(e, n)| (0..n).map(|i| e.entry(i).get()).collect());
    if list.is_some() && list_after == list_game {
        set_list(&list_now);
    }
    let bag_after: Vec<_> = bag.map_or(Vec::new(), |(items, counts)| (0..n).map(|i| (items.item(i).get(), counts.count(i).get())).collect());
    if bag.is_some() && INVENTORY_BAG_COUNT.get().max(0) as u32 == n && bag_after == bag_game {
        set_bag(&bag_now);
    }
}

/// Hook replacing `item_list_fill_and_sort`: the original, then its entries in the new order.
pub fn fill_item_list(list: ItemList) -> Flow<()> {
    item_list_fill_and_sort::original(list);
    let Some(entries) = list.entries().get() else { return Flow::Done(()) };
    let count = list.count().get().max(0) as u32;
    let old: Vec<_> = (0..count).map(|i| entries.entry(i).get()).collect();
    *LIST_ORDER.lock().unwrap() = old.clone();
    let infos: Option<Vec<_>> = old.iter().map(|e| e.and_then(|e| e.item().get()).map(entry)).collect();
    if let Some(places) = infos.and_then(|infos| places("item list", &infos, ACTIVE_HERO.get())) {
        for (place, from) in places.into_iter().enumerate() {
            entries.entry(place as u32).set(old[from]);
        }
    }
    Flow::Done(())
}

/// Hook replacing `inventory_bag_fill`: the original, then the bag's items and their counts in
/// the new order.
pub fn fill_bag(tab: i32) -> Flow<()> {
    inventory_bag_fill::original(tab);
    let (Some(items), Some(counts)) = (INVENTORY_BAG.get(), INVENTORY_BAG_COUNTS.get()) else { return Flow::Done(()) };
    let n = INVENTORY_BAG_COUNT.get().max(0) as u32;
    let old: Vec<_> = (0..n).map(|i| (items.item(i).get(), counts.count(i).get())).collect();
    *BAG_ORDER.lock().unwrap() = old.clone();
    let infos: Option<Vec<_>> = old.iter().map(|(item, _)| item.map(entry)).collect();
    if let Some(places) = infos.and_then(|infos| places(&format!("bag tab {tab}"), &infos, INVENTORY_HERO.get())) {
        for (place, from) in places.into_iter().enumerate() {
            items.item(place as u32).set(old[from].0);
            counts.count(place as u32).set(old[from].1);
        }
    }
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(group: Group, id: u32, value: Option<i32>, ammo: Option<u32>) -> Entry {
        Entry { group, id, value, ammo }
    }

    #[test]
    fn groups_then_damage_with_ammo_after_its_weapon() {
        let entries = [
            e(Group::Healing, 71, Some(35), None),   // 0 bandage
            e(Group::Ammo, 79, None, None),          // 1 pistol ammo
            e(Group::Melee, 43, Some(10), None),     // 2 bayonet
            e(Group::Weapon, 49, Some(15), Some(79)), // 3 pistol
            e(Group::Ammo, 84, None, None),          // 4 flares (no weapon)
            e(Group::Weapon, 98, Some(25), Some(99)), // 5 rifle
            e(Group::Throwable, 35, Some(30), None), // 6 grenade
            e(Group::Ammo, 99, None, None),          // 7 rifle ammo
            e(Group::Strike, 1040, Some(200), None), // 8 missile
            e(Group::Healing, 1048, Some(80), None), // 9 medical kit
            e(Group::Utility, 1041, None, None),     // 10 vest
            e(Group::Weapon, 52, Some(0), None),     // 11 stun gun
            e(Group::Melee, 42, Some(20), None),     // 12 axe
            e(Group::Matches, 80, Some(0), None),    // 13 matches
        ];
        assert_eq!(order(&entries, None), vec![5, 3, 11, 7, 1, 4, 8, 6, 12, 2, 13, 10, 9, 0]);
        // With the pistol's ammo for the weapon in the hand, it comes first.
        assert_eq!(order(&entries, Some(79)), vec![5, 3, 11, 1, 7, 4, 8, 6, 12, 2, 13, 10, 9, 0]);
    }

    #[test]
    fn equal_entries_keep_their_order() {
        let entries = [e(Group::Utility, 1053, None, None), e(Group::Utility, 82, None, None), e(Group::Utility, 75, None, None)];
        assert_eq!(order(&entries, None), vec![0, 1, 2]);
    }
}
