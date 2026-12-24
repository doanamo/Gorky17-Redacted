//! weapon_levels.rs: a hero's weapon levels go on past 10 to 20, and the damage goes on rising
//! with them as it does to 10: 5% of the weapon's damage a level, 125% at level 15 and 150% at 20.
//! Off: `--no-higher-weapon-levels`.
//!
//! **The original** (`Runtime/Attacks.md`, "Weapon levels"): each hit a hero lands with a weapon counts
//! in its weapon list (`hero_weapon_hit`), and the level goes up when the count reaches the
//! game's table, 28 hits for level 10, the cap. The damage roll centres on (1 + level / 10) / 2
//! of the weapon's damage, 55% at level 1 to 100% at 10, a straight line, and caps there: the
//! skill at 100 and the roll's result at 1.
//!
//! **The hooks:**
//! - `hero_weapon_hit`: from level 10 on, the hit count goes on to the levels of
//!   [`HITS_PAST_TEN`] (the original's step, one more hit about every two levels); below 10 the
//!   original runs. The count is the original's, never reset, so a weapon that reached 10 with
//!   more hits than level 11 needs goes up one level a hit until it has caught up. Returning 1
//!   gives the original's level-up message.
//! - `weapon_attack_roll`: for a hero's attack with a weapon past level 10, the original's
//!   rolled damage is multiplied by (10 + level) / 20 ([`damage_share`], [`scaled`]), rounded:
//!   the line continued, every weapon by its own damage. It is the same as lifting both caps to
//!   the level: the roll keeps its shape around the higher centre, bad rolls included, and
//!   critical hits and rage, multipliers too, come out the same. A miss and a hit of no damage
//!   stay; the attack kinds the roll leaves alone get nothing. The inventory keeps the weapon's
//!   own damage.
//! - The attack preview's cards scale their range the same way (`attack_preview.rs`).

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

/// The share of the rolled damage a weapon level past 10 gives, in twentieths: 10 + the level
/// (21 at 11, 25 at 15, 30 at 20); None at 10 or below.
fn share_for_level(level: i32) -> Option<i32> {
    (level > ORIGINAL_CAP).then(|| ORIGINAL_CAP + level.min(CAP))
}

/// The rolled damage times a share in twentieths, rounded; a miss (below 0) and 0 stay.
pub fn scaled(damage: i32, share: i32) -> i32 {
    if damage > 0 { (damage * share + 10) / 20 } else { damage }
}

/// The share of the rolled damage the attacker's level with the weapon gives, in twentieths
/// ([`share_for_level`]): None for an enemy, a hero at level 10 or below, the attack kinds the
/// roll leaves alone or with the switch off.
pub fn damage_share(attacker: Unit, weapon: Item) -> Option<i32> {
    if !crate::state().weapon_levels {
        return None;
    }
    let kind = weapon.attack_kind().get_checked().map_or(0, |k| k.get());
    if UNROLLED_KINDS.contains(&kind) {
        return None;
    }
    let hero = attacker.object().as_hero()?;
    share_for_level(item_level_for_hero(hero, weapon.id().get()))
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

/// Hook on `weapon_attack_roll`: the original's rolled damage times a hero's share past level 10.
pub fn roll(weapon: Item, attacker: Option<Unit>, x: i32, y: i32, to_x: i32, to_y: i32) -> Flow<u32> {
    let Some(share) = attacker.and_then(|a| damage_share(a, weapon)) else { return Flow::RunOriginal };
    let result = weapon_attack_roll::original(weapon, attacker, x, y, to_x, to_y);
    let rolled = weapon.rolled_damage().get();
    let damage = scaled(rolled, share);
    weapon.rolled_damage().set(damage);
    if crate::state().trace_game {
        eprintln!("gorky17: weapon level: rolled {rolled} x {share}/20 = {damage}");
    }
    Flow::Done(result)
}

#[cfg(test)]
mod tests {
    use super::{CAP, after_hit, scaled, share_for_level};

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
    fn five_percent_a_level_past_ten() {
        assert_eq!(share_for_level(1), None);
        assert_eq!(share_for_level(10), None);
        assert_eq!(share_for_level(11), Some(21));
        assert_eq!(share_for_level(15), Some(25));
        assert_eq!(share_for_level(20), Some(30));
        assert_eq!(share_for_level(25), Some(30));
        // The Rifle's 25 at level 15 and 20; a miss and no damage stay.
        assert_eq!(scaled(25, 25), 31);
        assert_eq!(scaled(25, 30), 38);
        assert_eq!(scaled(-1, 30), -1);
        assert_eq!(scaled(0, 30), 0);
    }
}
