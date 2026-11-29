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
//! **Only the battle's own fighters:** the characters met earlier (the party, and those met but
//! not in it, such as Kozov, BT or Slavsky in the museum) are carried from location to location
//! with their health, and stay in every battle's object list, disabled when not in the party.
//! They are not the battle's enemies: scaling them would raise their health again in every battle
//! and could make one of them the battle's strongest, taking a boss's place. When `level_init`
//! starts, the list holds only what is carried (those characters and the items in the bags; the
//! last location's own objects are gone), so the fighters in it then are the ones left out.
//!
//! **The hooks:** `entry` on `level_init` notes that a level is being made and which fighters are
//! carried; the level's objects follow, and the location's next tick (`debug_keys_update`) comes
//! once they all are and the scripts' inits have run. That tick, in a battle, scales every
//! fighter the level made, in play or not yet (one enabled later in the battle counts too), once.
//! Prints `gorky17: enemy health: NAME A/MAX -> B/MAX'` for each, `(boss)` after a boss's name.
//!
//! **Medusa keeps her health** in both her battles: beside the party in the corner battle (her
//! `medusa.hro`, the object that later joins in the observatory, with the health she ends the
//! battle with) and against it in her crazed fight (`03md_medusa1`, a `.ftr`).
//!
//! **The museum terminal** (`03mm_monitor`, a `.hro` locked in place amid the party in
//! `03__museum_monitor`, of a class of its own: `WorldObject::as_terminal`) is what the party
//! protects there: the enemies go for it. It gets no scale; it starts with `TERMINAL_HEALTH`
//! instead of its 75, to stand the enemies' extra health and harder hits (`enemy_damage.rs`),
//! unless `--original-enemy-health`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bridge::battle::BATTLE_RUNNING;
use bridge::characters::Character;
use bridge::program::CURRENT_LEVEL;
use bridge::world::WorldObject;
use bridge::{Place, Var, place};

/// A level was made since the last tick: its battle (if it is one) is not scaled yet.
static NEW_LEVEL: AtomicBool = AtomicBool::new(false);

/// The most enemies one battle scales (the largest has 9). A fixed array, not a Vec: the
/// fighters' methods are game code, which an exception may leave by longjmp.
const MOST: usize = 32;

/// An enemy: the fighter, its health and maximum.
type Enemy = (Character, Var<i32>, Var<i32>);

/// The most carried fighters noted (every hero and character met in a playthrough is fewer).
const CARRIED_MOST: usize = 32;

/// The fighters already in the object list when the level being made started: carried from the
/// last location, so not the battle's own.
static CARRIED: Mutex<[Option<Place>; CARRIED_MOST]> = Mutex::new([None; CARRIED_MOST]);

/// Medusa's objects: the corner battle's `.hro` and the crazed fight's `.ftr`.
const MEDUSA: [&[u8]; 2] = [b"medusa", b"03md_medusa1"];

/// The health and maximum the museum terminal starts its battle with.
const TERMINAL_HEALTH: i32 = 150;

/// Entry hook on `level_init`: a level is being made; the fighters in the list now are carried.
pub fn level_made() {
    NEW_LEVEL.store(true, Ordering::Relaxed);
    let mut carried = [None; CARRIED_MOST];
    for (slot, object) in carried.iter_mut().zip(bridge::world::objects(10_000).filter(|o| o.is_fighter())) {
        *slot = Some(place(object));
    }
    *CARRIED.lock().unwrap_or_else(|e| e.into_inner()) = carried;
}

/// In the location's tick: the first tick of a new battle scales its enemies.
pub fn tick() {
    if NEW_LEVEL.swap(false, Ordering::Relaxed) && BATTLE_RUNNING.get() != 0 {
        let state = crate::state();
        scale(state.enemy_health, state.boss_health, state.terminal_health);
    }
}

fn scale(enemy_scale: f32, boss_scale: f32, terminal_health: bool) {
    if enemy_scale == 1.0 && boss_scale == 1.0 && !terminal_health {
        return;
    }
    let Some(level) = CURRENT_LEVEL.get() else { return };
    let boss_battle = level.boss_battle().get_checked().is_some_and(|v| v.get() != 0);
    let mut enemies: [Option<Enemy>; MOST] = [None; MOST];
    let mut count = 0;
    for object in bridge::world::objects(10_000) {
        if let Some(terminal) = object.as_terminal() {
            if terminal_health {
                strengthen_terminal(terminal);
            }
            continue;
        }
        if count == MOST || !object.is_fighter() || is_carried(object) || MEDUSA.iter().any(|name| object.is_named(name)) {
            continue;
        }
        let Some(fighter) = object.as_character() else { continue };
        if let (Some(health), Some(max)) = (fighter.health().get_checked(), fighter.max_health().get_checked()) {
            enemies[count] = Some((fighter, health, max));
            count += 1;
        }
    }
    let strongest = enemies.iter().flatten().map(|(_, _, max)| max.get()).max().unwrap_or(0);
    for &(fighter, health, max) in enemies.iter().flatten() {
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
        let what = if boss { " (boss)" } else { "" };
        eprintln!("gorky17: enemy health: {}{what} {old_health}/{old_max} -> {new_health}/{new_max}", object.name_text());
    }
}

/// Gives the museum terminal `TERMINAL_HEALTH` as its maximum, and its health in proportion
/// (full at the battle's start).
fn strengthen_terminal(terminal: Character) {
    let (Some(health), Some(max)) = (terminal.health().get_checked(), terminal.max_health().get_checked()) else { return };
    let (old_health, old_max) = (health.get(), max.get());
    if old_max <= 0 {
        return;
    }
    let new_health = (old_health.max(0) as i64 * TERMINAL_HEALTH as i64 / old_max as i64) as i32;
    health.set(new_health);
    max.set(TERMINAL_HEALTH);
    eprintln!("gorky17: enemy health: {} (protected) {old_health}/{old_max} -> {new_health}/{TERMINAL_HEALTH}", terminal.object().name_text());
}

/// Whether the object was carried into this level (`CARRIED`): a character met earlier, not one
/// of the battle's own fighters.
fn is_carried(object: WorldObject) -> bool {
    CARRIED.lock().unwrap_or_else(|e| e.into_inner()).contains(&Some(place(object)))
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

#[cfg(test)]
mod tests {
    use super::scaled;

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
}
