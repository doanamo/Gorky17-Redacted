//! attack_preview.rs: while aiming, every unit the hit at the mouse's tile would cover shows the
//! damage it would take and the chance to hit (an addition; the original shows only the
//! crosshair, whose frame gives the tile's range efficiency in tenths).
//!
//! **The game's attack** (`attack_start`, then the weapon's `weapon_attack_roll` and, at each
//! impact, `weapon_hit` and the target's `fighter_take_hit`):
//! - **Range efficiency:** each tile the weapon reaches has a share of the weapon's damage, 100%
//!   at its best range (`ReachTile`). The hit's base is efficiency × damage / 100. The roll gets
//!   it from the weapon's area method (`Item::area`, through `weapon_targets`), which classes
//!   that reach anywhere (the air strikes: Missile, Thunderbolt) have their own of; they list no
//!   reach tiles, so the preview asks the method too (`Item::hit_efficiency`).
//! - **Miss:** only weapons that can miss (`Item::can_miss`, 7 of the 72 weapon classes) roll:
//!   the chance c = accuracy + exposure × (100 − accuracy) / 10 (the attacker's accuracy and the
//!   target's exposure, truncated), halved when the attacker is enraged; the attack misses when
//!   a roll of 0-100 is above c, so it hits (c + 1) / 101 of the time. Every attack misses a unit
//!   of kind 0x12 unless the attacker stands on tile 10, 18.
//! - **Damage roll** (not for attack kinds 9 and 0x12, which do the base): with s the attacker's
//!   weapon skill (`fighter_weapon_skill`: 10 × its level with the weapon, an enemy 100) and r a
//!   roll of 0-100, y = s / 100 ± (r / 100)^8 (the sign another roll), kept within 0-1, and the
//!   damage is (1 + y) / 2 × base. The eighth power keeps most rolls next to s: half within 0.4%,
//!   rolls 0-80 (four in five) within ±0.168. A hero's hit of more than 3 can then be critical
//!   (1.2 times; two rolls below its critical chance) and an enraged attacker's hit is doubled.
//! - **The target** (`fighter_take_hit`): +2 when hit from the side (more than 0.2375 π off its
//!   facing) and +4 from behind (more than 0.7125 π), not for kind 5; nothing when immune to the
//!   weapon's damage type; a hero's armour subtracted (its own or its armour item's, the higher);
//!   an enemy's armour class (0-2) lets through 100 minus the weapon's light, medium or heavy
//!   share; half while defending, 1.5 times while frozen.
//! - **Several units:** one roll (miss and damage) for the whole attack, the miss with the first
//!   unit's exposure; every unit the hit covers (the weapon's area around the target tile:
//!   grenades, flame throwers) then takes that damage through its own `fighter_take_hit`.
//!   Some weapons deal no damage (only a state) or only when their state takes hold.
//! - Each further impact of the same attack varies by −17, −10, +10 or +17%.
//!
//! **The preview** works the same out for each unit the hit covers (the aiming mode's area
//! tiles) when the mouse's tile is in reach: the damage range is that of rolls 0-80 (four hits in
//! five land in it), without critical hits, the further impacts' variation and the weapons that
//! deal damage only with a state. Only what
//! the player knows of an enemy counts (the bestiary, `bestiary_known`: the icons under its
//! name): an immunity once a hit has shown it, the armour class once known; until then the range
//! is without armour and marked "?". A hero's armour and immunities always count.
//!
//! **Shown** on each covered unit's card (unit_cards.rs), left of its info: the damage in red,
//! the hit chance, then the attacker's level with the weapon ("Lv.3", as the item tooltip). The
//! hovered unit gets a card without them when the hit does not cover it.
//! `--no-unit-cards` turns it off with the cards.

use super::unit_cards::{self, Row};
use crate::game::items::item_tooltip::LEVEL_TEXT;
use crate::game::texts;
use bridge::battle::{
    AimMode, BESTIARY, BESTIARY_ARMOUR, BattleMode, GRID, IMMUNITY_FIRE, Unit, aim_mode_draw, bestiary_known,
    fighter_weapon_skill, tile_at,
};
use bridge::canvas::get_string;
use bridge::heroes::{ACTIVE_HERO, item_level_for_hero};
use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::items::{DAMAGE_TYPES, Item};
use bridge::{Flow, GuestValue, Var};
use super::uzi_burst;
use super::flammable_fire;
use super::weapon_levels::{self, UNROLLED_KINDS};
use std::f64::consts::PI;
use std::sync::Mutex;

/// The highest roll of 0-100 the damage range covers (rolls 0-80: four hits in five).
const RANGE_ROLL: f64 = 80.0;
/// The fighting kind every attack misses, and the tile an attacker hits it from.
const UNHITTABLE_KIND: i32 = 0x12;
const UNHITTABLE_FROM: (i32, i32) = (10, 18);
/// The fighting kind that gets no side or back bonus.
const NO_SIDE_BONUS_KIND: i32 = 5;
/// How far off the target's facing (in π) a hit counts as from the side or from behind, and the
/// damage each adds.
const SIDE: (f64, i32) = (0.2375, 2);
const BEHIND: (f64, i32) = (0.7125, 4);

/// The colours of the card's rows: damage, hit chance, weapon level.
const DAMAGE_COLOUR: (u32, u32, u32) = (0xf0, 0x30, 0x30);
const HIT_COLOUR: (u32, u32, u32) = (0xff, 0xff, 0xff);
const LEVEL_COLOUR: (u32, u32, u32) = (0xf0, 0xd0, 0x30);

/// How the target's armour counts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Armour {
    /// Not known to the player: left out.
    Unknown,
    /// A hero's: subtracted from each hit.
    Subtracted(i32),
    /// An enemy's class: the share of the damage it stops, in percent (0 for class 3 and up).
    Stops(i32),
}

/// What the target does to a hit.
#[derive(Clone, Copy, Debug)]
struct Target {
    /// The side or back bonus.
    bonus: i32,
    immune: bool,
    armour: Armour,
    defending: bool,
    frozen: bool,
}

/// The attack's numbers before the target.
#[derive(Clone, Copy, Debug)]
struct Attack {
    /// Range efficiency × damage / 100.
    base: i32,
    /// The attacker's weapon skill in percent; None when the damage is not rolled.
    skill: Option<i32>,
    enraged: bool,
    /// The share of the rolled damage a hero's weapon level past 10 gives, in twentieths
    /// (weapon_levels.rs).
    share: Option<i32>,
}

/// The damage of a roll that puts y off the skill by `off` (`weapon_attack_roll`).
fn rolled(base: i32, skill: i32, off: f64) -> i32 {
    let y = (off + skill.clamp(0, 100) as f64 * 0.01).clamp(0.0, 1.0);
    ((y + 1.0) * base as f64 * 0.5) as i32
}

/// The damage before the target, lowest and highest over the rolls the range covers.
fn attack_range(attack: Attack) -> (i32, i32) {
    let (low, high) = match attack.skill {
        Some(skill) => {
            let off = (RANGE_ROLL / 100.0).powi(8);
            (rolled(attack.base, skill, -off), rolled(attack.base, skill, off))
        }
        None => (attack.base, attack.base),
    };
    let finish = |d: i32| {
        let d = if attack.enraged { d + d } else { d };
        attack.share.map_or(d, |share| weapon_levels::scaled(d, share))
    };
    (finish(low), finish(high))
}

/// What a hit of `damage` does to the target (`fighter_take_hit`).
fn take_hit(damage: i32, target: Target) -> i32 {
    let mut d = damage.max(0);
    if d > 0 {
        d += target.bonus;
    }
    if target.immune {
        return 0;
    }
    d = match target.armour {
        Armour::Unknown => d,
        Armour::Subtracted(a) => (d - a).max(0),
        Armour::Stops(stops) => (100 - stops) * d / 100,
    };
    if target.defending {
        d = (d as f64 * 0.5) as i32;
    }
    if target.frozen {
        d = (d as f64 * 1.5) as i32;
    }
    d
}

/// The chance to hit in percent, from the roll's limit c (a hit when a roll of 0-100 is at most c).
fn hit_percent(limit: i32) -> i32 {
    ((limit.clamp(-1, 100) + 1) as f64 * 100.0 / 101.0).round() as i32
}

/// The roll's limit of an attack that can miss: accuracy and exposure, halved when enraged.
fn miss_limit(accuracy: f32, exposure: i32, enraged: bool) -> i32 {
    let accuracy = accuracy as f64;
    let c = (exposure as f64 * (100.0 - accuracy) * 0.1 + accuracy) as i32;
    if enraged { (c as f64 * 0.5) as i32 } else { c }
}

/// The side or back bonus of a hit from `from` at a target at `at` facing `facing` (radians).
fn side_bonus(from: (f32, f32), at: (f32, f32), facing: f32) -> i32 {
    let (dx, dy) = ((from.0 - at.0) as f64, (from.1 - at.1) as f64);
    let angle = dy.atan2(dx);
    let r = (angle - facing as f64).abs() % (2.0 * PI);
    let off = r.min(2.0 * PI - r);
    if off >= PI * BEHIND.0 {
        BEHIND.1
    } else if off >= PI * SIDE.0 {
        SIDE.1
    } else {
        0
    }
}

/// A value behind one of the game's pointers (0 when the pointer is not set).
fn value<T: GuestValue + Default>(field: Var<Option<Var<T>>>) -> T {
    field.get_checked().map_or_else(T::default, Var::get)
}

/// What the preview shows for one unit: the damage range, whether the armour is left out, the
/// hit chance.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Preview {
    low: i32,
    high: i32,
    armour_unknown: bool,
    hit: i32,
}

/// The units the hit covers, in the order the game lists them (`weapon_targets`: the mode's area
/// tiles, each unit once), without units away.
pub(super) fn covered(mode: AimMode) -> Vec<Unit> {
    let Some(grid) = GRID.get() else { return Vec::new() };
    let mut units: Vec<Unit> = Vec::new();
    for i in 0..mode.area_count().get().clamp(0, 1000) as u32 {
        let tile = mode.area(i);
        if let Some(unit) = grid.cell(tile.x().get() as i32, tile.y().get() as i32).and_then(|c| c.battle_unit())
            && !units.contains(&unit)
        {
            units.push(unit);
        }
    }
    units.retain(|u| u.away().get() == 0);
    units
}

/// How the target's armour and immunity count for this weapon, as far as the player knows.
fn known_defence(target: Unit, weapon: Item) -> (bool, Armour) {
    let armour_item = target.armour().get();
    let item_value = armour_item.map_or(0, |a| value(a.armour_value()));
    let bonus = value(target.armour_bonus());
    // Being flammable takes the immunity to fire away (flammable_fire.rs).
    let unprotected = flammable_fire::unprotected(target);
    let slot = DAMAGE_TYPES.iter().position(|&t| t == value(weapon.kind())).filter(|&s| !(unprotected && s as u32 + 1 == IMMUNITY_FIRE));
    if target.object().is_hero() {
        let immune = slot.zip(armour_item).is_some_and(|(s, a)| value(a.immune(s as u32)) != 0);
        return (immune, Armour::Subtracted(bonus.max(item_value)));
    }
    // The game's own answer: a stun the enemy resists (stun_resistance.rs) still takes its damage.
    let immune = slot.is_some_and(|s| bestiary_known::original(BESTIARY, target, s as u32 + 1) != 0);
    let class = bestiary_known(BESTIARY, target, BESTIARY_ARMOUR);
    if class < 0 {
        return (immune, Armour::Unknown);
    }
    let stops = match class.max(bonus).max(item_value) {
        0 => value(weapon.light_armour_stops()),
        1 => value(weapon.medium_armour_stops()),
        2 => value(weapon.heavy_armour_stops()),
        _ => 0,
    };
    (immune, Armour::Stops(stops))
}

/// A unit's place on the battle ground (None while its pointers are not set).
fn place(unit: Unit) -> Option<(f32, f32)> {
    let c = unit.character();
    c.x().get_checked().zip(c.y().get_checked()).map(|(x, y)| (x.get(), y.get()))
}

/// The previews for the fighters (heroes and enemies, not obstacles) the hit at the mouse's tile
/// covers (none off the weapon's reach).
fn previews(mode: AimMode) -> Vec<(Unit, Preview)> {
    let (Some(attacker), Some(weapon)) = (ACTIVE_HERO.get().map(|h| h.as_unit()), mode.weapon().get()) else { return Vec::new() };
    let (x, y) = tile_at(MOUSE_X.get(), MOUSE_Y.get());
    // The weapon's own answer, as the roll gets it: the aiming mode's reach tiles hold it too, but
    // weapons that reach anywhere (the air strikes) list none.
    let from = (attacker.grid_x().get(), attacker.grid_y().get());
    let Some(efficiency) = weapon.hit_efficiency(from, (x, y)) else { return Vec::new() };
    let units = covered(mode);
    let Some(&first) = units.first() else { return Vec::new() };
    let enraged = attacker.enraged().get() > 0;
    let skill = (!UNROLLED_KINDS.contains(&value(weapon.attack_kind()))).then(|| fighter_weapon_skill(attacker, weapon.id().get()));
    let share = weapon_levels::damage_share(attacker, weapon);
    let (low, high) = attack_range(Attack { base: efficiency * value(weapon.damage()) / 100, skill, enraged, share });
    // One roll decides a miss for every unit hit, with the first one's exposure.
    let unhittable = units.iter().any(|&u| value(u.kind()) == UNHITTABLE_KIND);
    let limit = if unhittable && (attacker.grid_x().get(), attacker.grid_y().get()) != UNHITTABLE_FROM {
        -1
    } else if weapon.can_miss() != 0 {
        miss_limit(value(attacker.accuracy()), value(first.exposed()), enraged)
    } else {
        100
    };
    let from = place(attacker);
    // The Uzi's burst hits a unit once for each tile of the hit it stands on (uzi_burst.rs).
    let counts_tiles = uzi_burst::counts_tiles(weapon);
    let area: Vec<(i32, i32)> = (0..mode.area_count().get().clamp(0, 1000) as u32).map(|i| mode.area(i)).map(|t| (t.x().get() as i32, t.y().get() as i32)).collect();
    // Obstacles (barrels, breakable crates) are hit too and count above, but get no preview.
    units
        .into_iter()
        .filter(|u| u.object().is_fighter())
        .map(|target| {
            let bonus = match (from, place(target), target.character().angle().get_checked()) {
                (Some(from), Some(at), Some(facing)) if value(target.kind()) != NO_SIDE_BONUS_KIND => side_bonus(from, at, facing.get()),
                _ => 0,
            };
            let (immune, armour) = known_defence(target, weapon);
            let defence = Target { bonus, immune, armour, defending: target.defending().get() != 0, frozen: target.frozen().get() != 0 };
            let tiles = if counts_tiles { uzi_burst::tiles_on(target, area.iter().copied()) } else { 1 };
            let preview =
                Preview { low: tiles * take_hit(uzi_burst::each(low, tiles), defence), high: tiles * take_hit(uzi_burst::each(high, tiles), defence), armour_unknown: armour == Armour::Unknown, hit: hit_percent(limit) };
            (target, preview)
        })
        .collect()
}

/// The rows of a unit's card: the damage, the hit chance, the attacker's level with the weapon.
fn rows(preview: &Preview, level: i32) -> Vec<Row> {
    let texts = &crate::state().texts;
    let mut damage = if preview.low == preview.high { preview.low.to_string() } else { format!("{}-{}", preview.low, preview.high) }.into_bytes();
    if preview.armour_unknown {
        damage.push(b'?');
    }
    damage.push(b' ');
    damage.extend(texts.get(texts::ATTACK_DAMAGE));
    let mut hit = format!("{}% ", preview.hit).into_bytes();
    hit.extend(texts.get(texts::ATTACK_HIT));
    let mut rows = vec![Row::new(damage, DAMAGE_COLOUR), Row::new(hit, HIT_COLOUR)];
    if level > 0 {
        // As the item tooltip's level: "Lv.3".
        rows.push(Row::new([get_string(LEVEL_TEXT).to_bytes(), level.to_string().into_bytes()].concat(), LEVEL_COLOUR));
    }
    rows
}

/// The last previews --trace-game printed (each new set is printed once).
static TRACED: Mutex<Vec<Preview>> = Mutex::new(Vec::new());

/// `aim_draw`'s previews, kept here while the game draws the aiming mode: a game exception may
/// jump over that hook, which holds nothing to drop meanwhile (Recompiler Design section 15).
static PREVIEWS: Mutex<Vec<(Unit, Preview)>> = Mutex::new(Vec::new());

/// Hook on `aim_mode_draw`: the original without the game's info beside the mouse, then a card on
/// each unit the hit covers with its preview, and one on the hovered unit when it is not covered.
pub fn aim_draw(mode: BattleMode) -> Flow {
    if crate::state().original_unit_info {
        return Flow::RunOriginal;
    }
    let aim = mode.as_aim_mode();
    let previews = previews(aim);
    if crate::state().trace_game {
        let shown: Vec<Preview> = previews.iter().map(|p| p.1).collect();
        if !shown.is_empty() && *TRACED.lock().unwrap() != shown {
            let line: Vec<String> = shown
                .iter()
                .map(|p| format!("{}-{}{} damage, {}% hit", p.low, p.high, if p.armour_unknown { "?" } else { "" }, p.hit))
                .collect();
            eprintln!("gorky17: attack preview: {}", line.join(" | "));
            *TRACED.lock().unwrap() = shown;
        }
    }
    *PREVIEWS.lock().unwrap() = previews;
    let hovered = unit_cards::capture_hover_info(|| aim_mode_draw::original(mode));
    let previews = std::mem::take(&mut *PREVIEWS.lock().unwrap());
    let level = match (ACTIVE_HERO.get(), aim.weapon().get()) {
        (Some(hero), Some(weapon)) if !previews.is_empty() => item_level_for_hero(hero, weapon.id().get()),
        _ => 0,
    };
    let mut cards: Vec<(Unit, Vec<Row>, Option<i32>)> = previews.iter().map(|(unit, p)| (*unit, rows(p, level), Some(p.high))).collect();
    if let Some(unit) = hovered
        && !cards.iter().any(|c| c.0 == unit)
    {
        cards.push((unit, Vec::new(), None));
    }
    unit_cards::draw_cards(cards);
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Target = Target { bonus: 0, immune: false, armour: Armour::Unknown, defending: false, frozen: false };

    #[test]
    fn damage_clusters_at_the_skill() {
        // A 20-damage weapon at full range: Lv.1, Lv.5 and Lv.10.
        assert_eq!(attack_range(Attack { base: 20, skill: Some(10), enraged: false, share: None }), (10, 12));
        assert_eq!(attack_range(Attack { base: 20, skill: Some(50), enraged: false, share: None }), (13, 16));
        assert_eq!(attack_range(Attack { base: 20, skill: Some(100), enraged: false, share: None }), (18, 20));
        assert_eq!(attack_range(Attack { base: 20, skill: None, enraged: true, share: None }), (40, 40));
        // Lv.15 (125%): the range times 25/20, rounded.
        assert_eq!(attack_range(Attack { base: 20, skill: Some(150), enraged: false, share: Some(25) }), (23, 25));
    }

    #[test]
    fn the_target_changes_the_hit() {
        assert_eq!(take_hit(20, Target { bonus: 4, ..PLAIN }), 24);
        assert_eq!(take_hit(20, Target { armour: Armour::Stops(30), ..PLAIN }), 14);
        assert_eq!(take_hit(5, Target { armour: Armour::Subtracted(8), ..PLAIN }), 0);
        assert_eq!(take_hit(21, Target { defending: true, frozen: true, ..PLAIN }), 15);
        assert_eq!(take_hit(0, Target { bonus: 4, ..PLAIN }), 0);
        assert_eq!(take_hit(20, Target { immune: true, ..PLAIN }), 0);
    }

    #[test]
    fn hit_chance() {
        assert_eq!(hit_percent(100), 100);
        assert_eq!(hit_percent(-1), 0);
        assert_eq!(hit_percent(miss_limit(60.0, 0, false)), 60);
        assert_eq!(miss_limit(60.0, 5, false), 80);
        assert_eq!(miss_limit(60.0, 5, true), 40);
    }

    #[test]
    fn side_and_back() {
        // The target at the origin faces +x (angle 0).
        assert_eq!(side_bonus((1.0, 0.0), (0.0, 0.0), 0.0), 0);
        assert_eq!(side_bonus((0.0, 1.0), (0.0, 0.0), 0.0), 2);
        assert_eq!(side_bonus((-1.0, 0.0), (0.0, 0.0), 0.0), 4);
        assert_eq!(side_bonus((-1.0, 0.1), (0.0, 0.0), 2.0 * PI as f32), 4);
    }
}
