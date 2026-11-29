//! weapon_levels.rs: a hero's weapon levels go on past 10 to 20, and each level past 10 adds 1
//! to the weapon's maximum damage in the roll. Off: `--original-weapon-levels`.
//!
//! **The original** (`RUNTIME.md`, "Weapon levels"): each hit a hero lands with a weapon counts
//! in its weapon list (`hero_weapon_hit`), and the level goes up when the count reaches the
//! game's table, 28 hits for level 10, the cap. The damage roll centres on 10 × the level in
//! percent and caps it at 100, so levels past 10 would add nothing there.
//!
//! **The hooks:**
//! - `hero_weapon_hit`: from level 10 on, the hit count goes on to the levels of
//!   [`HITS_PAST_TEN`] (the original's step, one more hit about every two levels); below 10 the
//!   original runs. The count is the original's, never reset, so a weapon that reached 10 with
//!   more hits than level 11 needs goes up one level a hit until it has caught up. Returning 1
//!   gives the original's level-up message.
//! - `weapon_attack_roll`: for a hero's attack with a weapon past level 10, the weapon's damage
//!   is 1 higher a level ([`damage_bonus`]) while the original rolls, and put back after it. The
//!   roll then works from the higher maximum as from any: range efficiency, the roll's spread
//!   (bad rolls included), critical hits and rage all apply to it. A weapon of no damage (the
//!   ones that only cause a state) and the attack kinds the roll leaves alone get none. The
//!   inventory, which shows the weapon's damage, never sees the change.
//! - The attack preview's cards work from the same higher damage (`attack_preview.rs`).

use bridge::Flow;
use bridge::battle::{Unit, weapon_attack_roll};
use bridge::heroes::{Hero, WeaponSkill, item_level_for_hero};
use bridge::items::Item;

/// The original's cap: the level its table stops at.
const ORIGINAL_CAP: i32 = 10;

/// The total hits that raise level 10 + i to 11 + i: 5, 6, 6, 7, 7, 8, 8, 9, 9 and 10 more hits
/// a level after the original's 28 for level 10.
const HITS_PAST_TEN: [i32; 10] = [33, 39, 45, 52, 59, 67, 75, 84, 93, 103];

/// The highest level.
pub const CAP: i32 = ORIGINAL_CAP + HITS_PAST_TEN.len() as i32;

/// The attack kinds whose damage the roll leaves alone (no weapon skill counts).
pub const UNROLLED_KINDS: [i32; 2] = [9, 0x12];

/// The level a hero with `level` and `hits` with a weapon reaches by one more hit (the hits
/// already counted), when the level is past the original's reach.
fn after_hit(level: i32, hits: i32) -> Option<i32> {
    let index = usize::try_from(level - ORIGINAL_CAP).ok()?;
    Some(match HITS_PAST_TEN.get(index) {
        Some(&needed) if hits >= needed => level + 1,
        _ => level,
    })
}

/// The extra damage of a weapon level: 1 for each level past 10.
fn bonus_for_level(level: i32) -> i32 {
    (level.min(CAP) - ORIGINAL_CAP).max(0)
}

/// What the attacker's levels with the weapon add to its maximum damage in the roll: 1 for each
/// of a hero's levels past 10; 0 for an enemy, a weapon of no damage, the attack kinds the roll
/// leaves alone or with the switch off.
pub fn damage_bonus(attacker: Unit, weapon: Item) -> i32 {
    if !crate::state().weapon_levels {
        return 0;
    }
    let kind = weapon.attack_kind().get_checked().map_or(0, |k| k.get());
    let damage = weapon.damage().get_checked().map_or(0, |d| d.get());
    if UNROLLED_KINDS.contains(&kind) || damage <= 0 {
        return 0;
    }
    match attacker.object().as_hero() {
        Some(hero) => bonus_for_level(item_level_for_hero(hero, weapon.id().get())),
        None => 0,
    }
}

/// The hero's weapon list entry for the weapon.
pub fn entry(hero: Hero, item_id: u32) -> Option<WeaponSkill> {
    let count = hero.weapon_skill_count().get().clamp(0, 50) as u32;
    (0..count).map(|i| hero.weapon_skill(i)).find(|e| e.item_id().get() == item_id)
}

/// Hook on `hero_weapon_hit`: from level 10 on, counts the hit and raises the level by
/// [`HITS_PAST_TEN`].
pub fn hit(hero: Hero, item_id: u32, _unused: u32) -> Flow<u32> {
    if !crate::state().weapon_levels || !hero.object().is_hero() {
        return Flow::RunOriginal;
    }
    let Some(entry) = entry(hero, item_id) else { return Flow::RunOriginal };
    let level = entry.level().get();
    if level < ORIGINAL_CAP {
        return Flow::RunOriginal;
    }
    let hits = entry.hits().get().saturating_add(1);
    entry.hits().set(hits);
    let Some(raised) = after_hit(level, hits) else { return Flow::Done(0) };
    if raised == level {
        return Flow::Done(0);
    }
    entry.level().set(raised);
    eprintln!("gorky17: weapon level: {} up to {raised} ({hits} hits)", hero.name_text());
    Flow::Done(1)
}

/// Hook on `weapon_attack_roll`: the original rolls with the weapon's damage raised by a hero's
/// levels past 10, put back after.
pub fn roll(weapon: Item, attacker: Option<Unit>, x: i32, y: i32, to_x: i32, to_y: i32) -> Flow<u32> {
    let bonus = attacker.map_or(0, |a| damage_bonus(a, weapon));
    let Some(damage) = weapon.damage().get_checked().filter(|_| bonus > 0) else { return Flow::RunOriginal };
    let own = damage.get();
    damage.set(own + bonus);
    let result = weapon_attack_roll::original(weapon, attacker, x, y, to_x, to_y);
    damage.set(own);
    if crate::state().trace {
        eprintln!("gorky17: weapon level: damage {own} + {bonus}, rolled {}", weapon.rolled_damage().get());
    }
    Flow::Done(result)
}

#[cfg(test)]
mod tests {
    use super::{CAP, after_hit, bonus_for_level};

    #[test]
    fn levels_past_ten_follow_the_table() {
        assert_eq!(after_hit(9, 28), None);
        assert_eq!(after_hit(10, 32), Some(10));
        assert_eq!(after_hit(10, 33), Some(11));
        assert_eq!(after_hit(11, 60), Some(12));
        assert_eq!(after_hit(19, 103), Some(20));
        assert_eq!(after_hit(CAP, 1000), Some(CAP));
    }

    #[test]
    fn one_damage_a_level_past_ten() {
        assert_eq!(bonus_for_level(1), 0);
        assert_eq!(bonus_for_level(10), 0);
        assert_eq!(bonus_for_level(11), 1);
        assert_eq!(bonus_for_level(20), 10);
        assert_eq!(bonus_for_level(25), 10);
    }
}
