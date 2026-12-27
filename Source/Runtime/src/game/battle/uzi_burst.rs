//! uzi_burst.rs: the Uzi's burst hits a large enemy once for each of its tiles the burst covers.
//! Off: `--no-uzi-hits-each-tile`.
//!
//! **The original** (`Runtime/Attacks.md`, "The Uzi's burst"): the Uzi fires along the four
//! straight lines only and its hit covers three tiles side by side, the target's and the two
//! beside it across the line of fire. The one impact (`weapon_hit`) lists each unit on those tiles
//! once and deals each the rolled damage, the rifle's, so the burst pays only against several
//! enemies standing abreast: a large enemy that fills two or three of the tiles takes what one
//! rifle shot does.
//!
//! **The hooks:** while the Uzi's impact runs (`weapon_hit`, which names the attacker's and the
//! target's tiles), a unit that stands on several tiles of the hit's area is hit
//! (`fighter_take_hit`) once for each of them, with `SHARE` of the rolled damage: every hit has
//! its own side or back bonus, armour, rage and damage number (each a line below the last, as
//! double_hit.rs's second blow), and they stop when one takes the unit out. A unit on one tile
//! takes the rolled damage as before. The aiming cards show the hits' sum (attack_preview.rs).
//! Prints `gorky17: uzi burst: NAME on N tiles, N hits of DAMAGE`.

use std::sync::Mutex;

use bridge::battle::{GRID, Unit};
use bridge::items::{BURST_GUN_KIND, Item};
use bridge::{Place, Var, place};

/// The impact under way: the weapon and the tiles its hit covers.
static IMPACT: Mutex<Option<(Place, Vec<(i32, i32)>)>> = Mutex::new(None);

fn impact() -> std::sync::MutexGuard<'static, Option<(Place, Vec<(i32, i32)>)>> {
    IMPACT.lock().unwrap_or_else(|e| e.into_inner())
}

/// True for a weapon whose hit counts each tile: the Uzi, unless turned off.
pub fn counts_tiles(weapon: Item) -> bool {
    crate::state().uzi_hits_each_tile && weapon.attack_kind().get_checked().map(Var::get) == Some(BURST_GUN_KIND)
}

/// How many of the tiles the unit stands on (a large enemy's grid tiles all name it), at least 1.
pub fn tiles_on(unit: Unit, tiles: impl Iterator<Item = (i32, i32)>) -> i32 {
    let Some(grid) = GRID.get() else { return 1 };
    (tiles.filter(|&(x, y)| grid.cell(x, y).and_then(|c| c.battle_unit()) == Some(unit)).count() as i32).max(1)
}

/// Before `weapon_hit`: notes the tiles an Uzi's impact covers; true when it did, and `over` is
/// then due after the impact.
pub fn begin(weapon: Item, from: (i32, i32), to: (i32, i32)) -> bool {
    let tiles = counts_tiles(weapon).then(|| weapon.hit_tiles(from, to));
    let noted = tiles.is_some();
    *impact() = tiles.map(|tiles| (place(weapon), tiles));
    noted
}

/// After the impact `begin` noted.
pub fn over() {
    *impact() = None;
}

/// The share of the rolled damage, in percent, each hit of a burst that covers a unit on several
/// tiles deals.
const SHARE: i32 = 80;

/// The damage of each hit when a unit takes `damage` on `count` tiles.
pub fn each(damage: i32, count: i32) -> i32 {
    if count > 1 && damage > 0 { (damage * SHARE / 100).max(1) } else { damage }
}

/// For `fighter_take_hit`: when the hit is the Uzi's impact and the unit stands on several of its
/// tiles, how many hits it takes instead and the damage of each.
pub fn hits(unit: Unit, damage: i32, weapon: Option<Item>) -> Option<(i32, i32)> {
    let count = match (&*impact(), weapon) {
        (Some((noted, tiles)), Some(weapon)) if *noted == place(weapon) && damage > 0 => tiles_on(unit, tiles.iter().copied()),
        _ => return None,
    };
    (count > 1).then(|| (count, each(damage, count)))
}

/// The unit takes `count` hits of `each` through `hit` (`fighter_take_hit` with the hooks' other
/// work), until one takes it out; each later hit's number goes below the earlier ones. Returns
/// the first hit's answer that is not 0, as one hit's.
pub fn land(unit: Unit, count: i32, each: i32, hit: impl Fn(i32) -> u32) -> u32 {
    eprintln!("gorky17: uzi burst: {} on {count} tiles, {count} hits of {each}", unit.object().name_text());
    let mut result = hit(each);
    for _ in 1..count {
        if unit.away().get() != 0 {
            break;
        }
        let next = super::double_hit::below_earlier(|| hit(each));
        if result == 0 {
            result = next;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::each;

    #[test]
    fn weakens_only_the_hits_of_several() {
        assert_eq!(each(25, 1), 25);
        assert_eq!(each(25, 2), 20);
        assert_eq!(each(1, 3), 1);
        assert_eq!(each(0, 3), 0);
    }
}
