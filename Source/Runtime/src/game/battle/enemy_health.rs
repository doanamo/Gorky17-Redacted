//! enemy_health.rs: enemies start a battle with more (or less) health. Every enemy's health and
//! maximum are multiplied by `--enemy-health` (default 1.3), a boss's by `--boss-health`
//! (default 1.0, the original's); `--original-enemy-health` keeps both at 1.0.
//!
//! **The original:** a fighter's health and maximum are its script variables `hp` and `max_hp`
//! (`Character::health`, `max_health`), set by its template (`ft_*.ss`, included in the init of
//! its `.ftr` or `.hro`) when the battle's level is loaded. Saving is not offered during a battle,
//! so a battle always starts from these values.
//!
//! **Bosses:** the game marks its boss fights itself: their level's init sets the level variable
//! `bossmonsterLevel` (`Level::boss_battle`; the game plays boss music for them). In such a
//! battle the bosses are the enemies with the highest maximum health (one monster, or both
//! Incubi); the others are minions and are scaled as any enemy. The last battle
//! (`05__lab_thelastbattle`) is not marked, so its monster, the fighter `schizo` (Mutated
//! Dobrovsky), is a boss by name.
//!
//! **The hooks:** `entry` on `level_init` notes that a level is being made; its objects follow,
//! and the location's next tick (`debug_keys_update`) comes once they all are and the scripts'
//! inits have run. That tick, in a battle, scales every fighter of the level that is not in the
//! party, in play or not yet (one enabled later in the battle counts too), once. Prints
//! `gorky17: enemy health: NAME A/MAX -> B/MAX'` for each, `(boss)` after a boss's name.
//!
//! **Characters who join later** keep their object: the Medusa of the corner battle (her
//! `medusa.hro` is that battle's) joins the party in the observatory, with the health she ended
//! the battle with. So a `replace` hook on `victory_start` gives every scaled character of the
//! heroes' class (a `.hro`) still in the level its own maximum back, and its health divided by
//! the factor (at most that maximum). Prints `gorky17: enemy health: NAME back to A/MAX`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bridge::battle::{BATTLE_RUNNING, BattleMode};
use bridge::characters::Character;
use bridge::heroes::PARTY;
use bridge::program::CURRENT_LEVEL;
use bridge::world::WorldObject;
use bridge::{Flow, Place, Var, place};

/// A level was made since the last tick: its battle (if it is one) is not scaled yet.
static NEW_LEVEL: AtomicBool = AtomicBool::new(false);

/// The most enemies one battle scales (the largest has 9). A fixed array, not a Vec: the
/// fighters' methods are game code, which an exception may leave by longjmp.
const MOST: usize = 32;

/// An enemy: the fighter, its health and maximum.
type Enemy = (Character, Var<i32>, Var<i32>);

/// A scaled character of the heroes' class: where it is, its own maximum and the factor.
type Scaled = (Place, i32, f32);

/// The scaled characters of the heroes' class in this battle, to put back at its victory.
static SCALED: Mutex<[Option<Scaled>; MOST]> = Mutex::new([None; MOST]);

/// Entry hook on `level_init`: a level is being made.
pub fn level_made() {
    NEW_LEVEL.store(true, Ordering::Relaxed);
}

/// In the location's tick: the first tick of a new battle scales its enemies.
pub fn tick() {
    if NEW_LEVEL.swap(false, Ordering::Relaxed) && BATTLE_RUNNING.get() != 0 {
        scale(crate::state().enemy_health, crate::state().boss_health);
    }
}

fn scale(enemy_scale: f32, boss_scale: f32) {
    if enemy_scale == 1.0 && boss_scale == 1.0 {
        return;
    }
    let Some(level) = CURRENT_LEVEL.get() else { return };
    let boss_battle = level.boss_battle().get_checked().is_some_and(|v| v.get() != 0);
    let mut enemies: [Option<Enemy>; MOST] = [None; MOST];
    let mut count = 0;
    for object in bridge::world::objects(10_000) {
        if count == MOST || !object.is_fighter() || in_party(object) {
            continue;
        }
        let Some(fighter) = object.as_character() else { continue };
        if let (Some(health), Some(max)) = (fighter.health().get_checked(), fighter.max_health().get_checked()) {
            enemies[count] = Some((fighter, health, max));
            count += 1;
        }
    }
    let strongest = enemies.iter().flatten().map(|(_, _, max)| max.get()).max().unwrap_or(0);
    let mut joiners: [Option<Scaled>; MOST] = [None; MOST];
    for (i, &(fighter, health, max)) in enemies.iter().flatten().enumerate() {
        let object = fighter.object();
        let (old_health, old_max) = (health.get(), max.get());
        if old_max <= 0 {
            continue;
        }
        let boss = (boss_battle && old_max == strongest) || object.is_named(b"schizo");
        let factor = if boss { boss_scale } else { enemy_scale };
        let (new_health, new_max) = (scaled(old_health, factor), scaled(old_max, factor));
        health.set(new_health);
        max.set(new_max);
        if object.is_hero_class() {
            joiners[i] = Some((place(object), old_max, factor));
        }
        let what = if boss { " (boss)" } else { "" };
        eprintln!("gorky17: enemy health: {}{what} {old_health}/{old_max} -> {new_health}/{new_max}", object.name_text());
    }
    *SCALED.lock().unwrap_or_else(|e| e.into_inner()) = joiners;
}

/// Hook on `victory_start`: the scaled characters of the heroes' class get their own health back.
pub fn won(_mode: BattleMode) -> Flow {
    let joiners = std::mem::replace(&mut *SCALED.lock().unwrap_or_else(|e| e.into_inner()), [None; MOST]);
    for object in bridge::world::objects(10_000) {
        let Some(&(_, own_max, factor)) = joiners.iter().flatten().find(|(at, ..)| *at == place(object)) else { continue };
        if !object.is_hero_class() {
            continue;
        }
        let Some(fighter) = object.as_character() else { continue };
        let (Some(health), Some(max)) = (fighter.health().get_checked(), fighter.max_health().get_checked()) else { continue };
        let back = unscaled(health.get(), factor, own_max);
        health.set(back);
        max.set(own_max);
        eprintln!("gorky17: enemy health: {} back to {back}/{own_max}", object.name_text());
    }
    Flow::RunOriginal
}

/// Whether the object is one of the party's heroes (`PARTY`): the player's side. A character
/// from a `.hro` file is of the heroes' class before it joins too (Medusa, the Singing Mutant,
/// Lamare), so neither the class nor `is_hero` tells the sides apart.
fn in_party(object: WorldObject) -> bool {
    (0..PARTY.count().get().min(8)).any(|i| PARTY.hero(i).get().is_some_and(|hero| place(hero) == place(object)))
}

/// A health value times the factor, rounded to a whole number, then up to the next multiple
/// of 10 (78 is 80, 130 stays 130); a factor of 1 leaves it as it is.
fn scaled(value: i32, factor: f32) -> i32 {
    if factor == 1.0 || value <= 0 {
        return value;
    }
    let whole = ((value as f32 * factor).round() as i32).max(1);
    (whole + 9) / 10 * 10
}

/// A scaled health value divided by the factor again: rounded, at least 1 (a living
/// character), at most its own maximum; 0 stays 0.
fn unscaled(value: i32, factor: f32, own_max: i32) -> i32 {
    if value <= 0 {
        return value;
    }
    ((value as f32 / factor).round() as i32).clamp(1, own_max)
}

#[cfg(test)]
mod tests {
    use super::{scaled, unscaled};

    #[test]
    fn rounds_up_to_tens_when_scaled() {
        assert_eq!(scaled(60, 1.3), 80);
        assert_eq!(scaled(25, 1.3), 40);
        assert_eq!(scaled(100, 1.3), 130);
        assert_eq!(scaled(30, 1.3), 40);
        assert_eq!(scaled(1, 0.1), 10);
        assert_eq!(scaled(75, 1.0), 75);
        assert_eq!(scaled(0, 1.3), 0);
    }

    #[test]
    fn puts_back() {
        assert_eq!(unscaled(160, 1.3, 120), 120);
        assert_eq!(unscaled(100, 1.3, 120), 77);
        assert_eq!(unscaled(1, 1.3, 120), 1);
        assert_eq!(unscaled(0, 1.3, 120), 0);
        assert_eq!(unscaled(50, 0.5, 60), 60);
    }
}
