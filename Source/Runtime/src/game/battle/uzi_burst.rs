//! uzi_burst.rs: the Uzi's burst hurts a large enemy once for each of its tiles the burst covers.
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
//! target's tiles), each unit's hit (`fighter_take_hit`) gets the rolled damage once for every
//! tile of the hit's area it stands on, as one blow with one number. The aiming cards show the
//! same (attack_preview.rs). Prints `gorky17: uzi burst: NAME on N tiles, DAMAGE each`.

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

/// Before `fighter_take_hit`: the damage the unit takes, the hit's own once for each tile of the
/// Uzi's impact it stands on.
pub fn damage(unit: Unit, damage: i32, weapon: Option<Item>) -> i32 {
    let count = match (&*impact(), weapon) {
        (Some((noted, tiles)), Some(weapon)) if *noted == place(weapon) && damage > 0 => tiles_on(unit, tiles.iter().copied()),
        _ => return damage,
    };
    if count > 1 {
        eprintln!("gorky17: uzi burst: {} on {count} tiles, {damage} each", unit.object().name_text());
    }
    damage * count
}
