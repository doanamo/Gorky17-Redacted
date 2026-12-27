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
//! target's tiles), a unit that stands on several tiles of the hit's area takes (`fighter_take_hit`)
//! `SHARE` of the rolled damage, and the same again for each further tile, spread over the burst:
//! the first hit as it starts, the last as the muzzle's flash ends, a third halfway. The time comes
//! from the wait the game queues for the attacker after the shot. Each later hit is an impact of its own from the
//! location's tick, with its own side or back bonus, armour, rage, damage number and experience; its
//! target list (`weapon_targets`) is cut to that unit, and it doesn't count as another use of the
//! weapon (`hero_weapon_hit`). They stop when one takes the unit out. Texts that would cover an
//! earlier one go a line below it (double_hit.rs), the delayed experience texts too. A unit on one
//! tile takes the rolled damage as before. The aiming cards show the hits' sum (attack_preview.rs).
//! Prints `gorky17: uzi burst: NAME on N tiles, N hits of DAMAGE over T ticks`, and
//! `gorky17: uzi burst: hit I of N` at each later one.

use std::sync::Mutex;

use bridge::battle::{GRID, ScreenMessage, TargetList, Unit, weapon_hit, weapon_targets};
use bridge::characters::ACTION_WAIT;
use bridge::items::{BURST_GUN_KIND, Item};
use bridge::{Flow, Var, place};

use super::double_hit;

/// An Uzi's impact: the weapon and `weapon_hit`'s arguments.
#[derive(Clone, Copy)]
struct Shot {
    weapon: Item,
    attacker: u32,
    from: (i32, i32),
    to: (i32, i32),
}

/// The hits still to come of a burst at a unit on several tiles. Only one unit can be: the burst
/// covers three.
#[derive(Clone, Copy)]
struct Burst {
    shot: Shot,
    unit: Unit,
    damage: i32,
    /// All its hits, and those landed.
    count: i32,
    landed: i32,
    /// The wait the game queued after the shot, and the ticks since it began.
    length: i32,
    ticks: i32,
}

struct State {
    /// The impact under way and the tiles its hit covers.
    impact: Option<(Shot, Vec<(i32, i32)>)>,
    burst: Option<Burst>,
    /// The unit a later hit is landing on.
    landing: Option<Unit>,
    /// The ticks left in which new texts are kept off earlier ones, and the texts up last tick.
    spacing: Option<(i32, Vec<ScreenMessage>)>,
}

static STATE: Mutex<State> = Mutex::new(State { impact: None, burst: None, landing: None, spacing: None });

/// Never held while the game's code runs, which comes back here through the hooks.
fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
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
pub fn begin(weapon: Item, attacker: u32, from: (i32, i32), to: (i32, i32)) -> bool {
    if !counts_tiles(weapon) {
        return false;
    }
    finish();
    let tiles = weapon.hit_tiles(from, to);
    state().impact = Some((Shot { weapon, attacker, from, to }, tiles));
    true
}

/// After the impact `begin` noted.
pub fn over() {
    let mut state = state();
    state.impact = None;
    let Some(length) = state.burst.map(|b| b.length) else { return };
    state.spacing = Some((length + EXPERIENCE_TEXT_DELAY, double_hit::messages_up()));
    drop(state);
    if length == 0 {
        finish();
    }
}

/// The share of the rolled damage, in percent, each hit of a burst that covers a unit on several
/// tiles deals.
const SHARE: i32 = 80;

/// The damage of each hit when a unit takes `damage` on `count` tiles.
pub fn each(damage: i32, count: i32) -> i32 {
    if count > 1 && damage > 0 { (damage * SHARE / 100).max(1) } else { damage }
}

/// How far into the wait the last hit lands, in percent: the muzzle flashes for its first half,
/// then the gun comes down.
const LAST_HIT_AT: i32 = 45;

/// The game floats an impact's experience 40 ticks after it; a few more to see it there.
const EXPERIENCE_TEXT_DELAY: i32 = 50;

/// The tick of a burst with a wait of `length` ticks at which hit `index` (from 0) of `count` lands.
fn lands_at(index: i32, count: i32, length: i32) -> i32 {
    if count > 1 { index * length * LAST_HIT_AT / (100 * (count - 1)) } else { 0 }
}

/// For `fighter_take_hit`: the damage the hit does. When it is the Uzi's impact and the unit
/// stands on several of its tiles, a weaker one, and the others are noted to come.
pub fn damage(unit: Unit, damage: i32, weapon: Option<Item>, attacker: Option<Unit>) -> i32 {
    let mut state = state();
    let (shot, count) = match (&state.impact, weapon) {
        (Some((shot, tiles)), Some(weapon)) if place(shot.weapon) == place(weapon) && damage > 0 => (*shot, tiles_on(unit, tiles.iter().copied())),
        _ => return damage,
    };
    if count < 2 {
        return damage;
    }
    let each = each(damage, count);
    let length = attacker.map_or(0, wait_after_shot);
    eprintln!("gorky17: uzi burst: {} on {count} tiles, {count} hits of {each} over {length} ticks", unit.object().name_text());
    state.burst = Some(Burst { shot, unit, damage: each, count, landed: 1, length, ticks: 0 });
    each
}

/// The ticks the attacker's next step waits, which the game queues after the shot (the
/// muzzle's flash and the gun coming down); 0 when that is not what comes next.
fn wait_after_shot(attacker: Unit) -> i32 {
    let character = attacker.character();
    let next = character.queued(character.queue_read().get());
    if next.kind().get() == ACTION_WAIT { next.count().get().max(0) } else { 0 }
}

/// In the location's tick: a hit whose time has come, and new texts off the earlier ones.
pub fn tick() {
    let due = {
        let mut state = state();
        state.burst.as_mut().is_some_and(|b| {
            b.ticks += 1;
            b.ticks >= lands_at(b.landed, b.count, b.length)
        })
    };
    if due {
        land_next();
    }
    let mut state = state();
    if let Some((left, before)) = &mut state.spacing {
        double_hit::lower_new(before);
        *before = double_hit::messages_up();
        *left -= 1;
        if *left <= 0 {
            state.spacing = None;
        }
    }
}

/// A level is being made: what is left of a burst from the last one is dropped.
pub fn level_made() {
    let mut state = state();
    (state.burst, state.spacing) = (None, None);
}

/// Lands what is left of a burst at once.
fn finish() {
    while state().burst.is_some() {
        land_next();
    }
}

/// The burst's next hit: an impact on its unit alone.
fn land_next() {
    let burst = {
        let mut state = state();
        let Some(mut burst) = state.burst.take() else { return };
        if burst.unit.away().get() != 0 {
            return;
        }
        burst.landed += 1;
        if burst.landed < burst.count {
            state.burst = Some(burst);
        }
        state.landing = Some(burst.unit);
        burst
    };
    eprintln!("gorky17: uzi burst: hit {} of {}", burst.landed, burst.count);
    let Shot { weapon, attacker, from, to } = burst.shot;
    weapon.rolled_damage().set(burst.damage);
    double_hit::below_earlier(|| weapon_hit::original(weapon, attacker, from.0, from.1, to.0, to.1, 1));
    state().landing = None;
}

/// True while a later hit lands: the weapon was used once.
pub fn landing() -> bool {
    state().landing.is_some()
}

/// Hook on `weapon_targets`: a later hit reaches its unit alone, not what else stood in the burst.
pub fn targets(weapon: Item, from: (i32, i32), to: (i32, i32), units: Option<TargetList>, count: Option<Var<i32>>) -> Flow<i32> {
    let Some(unit) = state().landing else { return Flow::RunOriginal };
    let efficiency = weapon_targets::original(weapon, from.0, from.1, to.0, to.1, units, count);
    if let (Some(units), Some(count)) = (units, count) {
        units.keep_only(count, unit);
    }
    Flow::Done(efficiency)
}

#[cfg(test)]
mod tests {
    use super::{each, lands_at};

    #[test]
    fn weakens_only_the_hits_of_several() {
        assert_eq!(each(25, 1), 25);
        assert_eq!(each(25, 2), 20);
        assert_eq!(each(1, 3), 1);
        assert_eq!(each(0, 3), 0);
    }

    #[test]
    fn spreads_the_hits_over_the_burst() {
        assert_eq!([0, 1, 2].map(|i| lands_at(i, 3, 80)), [0, 18, 36]);
        assert_eq!([0, 1].map(|i| lands_at(i, 2, 80)), [0, 36]);
    }
}
