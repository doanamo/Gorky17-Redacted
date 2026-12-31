//! empty_attack.rs: while aiming, a click whose hit would reach no enemy or obstacle (empty
//! ground, or only the party) does nothing but the game's "refused" sound; the aim stays (an
//! addition: the original attacks any tile in reach, so a misplaced click or the wrong weapon
//! spends the hero's action on empty ground or on a hero).
//!
//! **The game's aim** (`aim_mode_update`, `f_00452520`): a left click hands the tile under the
//! mouse to `attack_start`, which starts the attack whenever the weapon reaches the tile, a unit
//! there or not; the mode then ends. Each update the mode lists the tiles a hit at the mouse's
//! tile covers (its area tiles, the weapon's area method), the same tiles the attack then hits.
//!
//! **The check** runs after aim.rs's (a click on the battle panel cancels first): on a left click,
//! when no enemy and no obstacle (a barrel, a crate) stands on any area tile (attack_preview.rs
//! `covered`; heroes, the museum terminal, which the party protects, and a time bomb the hit does
//! nothing to, time_bombs.rs, do not count), the press
//! is cleared before the original runs, so it acts as without a click, and `battle_noammo`
//! plays as `attack_start` plays it for a tile out of reach. A blast that reaches an enemy
//! anywhere in it still goes off, heroes in it or not (the preview shows their cards). A tile off
//! the weapon's reach is left to the game, which refuses it with its own message and the sound.
//!
//! **Kept:** weapons whose use on an empty tile is the point: PLACED_CLASSES. The Decoy's click
//! is refused the other way round: on a tile in its reach where it cannot be placed
//! (`decoy_room`), which the original uses it up on for nothing.
//! `--no-refuse-empty-attacks` turns off the empty and party-only checks, `--no-weaker-decoy` the
//! Decoy's; each works without the other.

use super::{attack_preview, time_bombs};
use crate::state;
use bridge::battle::{BattleMode, GRID, Unit, tile_at};
use bridge::heroes::ACTIVE_HERO;
use bridge::input::{LEFT_BUTTON, MOUSE_PRESSED, MOUSE_X, MOUSE_Y};
use bridge::sound::{INTERFACE_SOUND_PLACE, NO_AMMO_SOUND, sound_slot_play};
use bridge::Flow;

/// The hero weapon classes (`classType`, the weapon's attack kind) used on an empty tile on
/// purpose: the Time Bomb (9: placed on an empty tile next to the hero; its blast is the 8 tiles
/// around it), the Napalm Launcher (16: sets its 3×3 area on fire for later turns) and the Decoy
/// (18: placed on its tile, which must be empty; the cut `cw_distractor.s` too).
const PLACED_CLASSES: [i32; 3] = [9, 16, 18];

/// The Decoy's class. Its hit (`f_004bdb40`) places the decoy only on floor a unit can stand on
/// with no unit there (away or not), and uses the item up either way.
const DECOY_CLASS: i32 = 18;

/// Whether the Decoy can be placed on the tile (x, y), as its hit checks it.
fn decoy_room((x, y): (i32, i32)) -> bool {
    GRID.get().and_then(|g| g.cell(x, y)).is_some_and(|c| c.floor && c.unit.is_none())
}

/// Whether a hit is refused, from whether each unit it covers is no target: when it covers
/// nothing else. One enemy or obstacle among them is enough, heroes hit with it or not.
fn refused(mut spared: impl Iterator<Item = bool>) -> bool {
    spared.all(|s| s)
}

/// Hook on `aim_mode_update`, after aim.rs: the original, without the click when it would hit
/// no enemy or obstacle, or waste the Decoy.
pub fn update(mode: BattleMode) -> Flow<u32> {
    let (empty_checked, decoy_checked) = (!state().original_empty_attacks, !state().original_decoy);
    if !(empty_checked || decoy_checked) || MOUSE_PRESSED.get() & LEFT_BUTTON == 0 {
        return Flow::RunOriginal;
    }
    let aim = mode.as_aim_mode();
    let Some(weapon) = aim.weapon().get() else { return Flow::RunOriginal };
    let class = weapon.attack_kind().get_checked().map_or(0, |k| k.get());
    // Off the weapon's reach the game refuses the click itself, with its message and the sound.
    let (x, y) = tile_at(MOUSE_X.get(), MOUSE_Y.get());
    let hero = ACTIVE_HERO.get().map(|h| h.as_unit());
    let from = hero.map_or((-1, -1), |h| (h.grid_x().get(), h.grid_y().get()));
    if weapon.hit_efficiency(from, (x, y)).is_none() {
        return Flow::RunOriginal;
    }
    let units = attack_preview::covered(aim);
    // Heroes and the museum terminal are the party's, and a bomb the hit does nothing to is no
    // target either (time_bombs.rs); anything else (an enemy, a barrel) is one.
    let spared = |u: &Unit| u.object().is_hero() || u.object().as_terminal().is_some() || time_bombs::unharmed(*u, weapon);
    let no_room = decoy_checked && class == DECOY_CLASS && !decoy_room((x, y));
    let no_target = empty_checked && !PLACED_CLASSES.contains(&class) && refused(units.iter().map(spared));
    if !no_room && !no_target {
        return Flow::RunOriginal;
    }
    if state().trace_game {
        let what = if no_room {
            "no room for the decoy"
        } else if units.is_empty() {
            "nothing to hit"
        } else if units.iter().any(|&u| time_bombs::unharmed(u, weapon)) {
            "only a time bomb it does nothing to"
        } else {
            "only the party to hit"
        };
        eprintln!("gorky17: empty attack: {what} at {x},{y} (weapon class {class:#x}), the click ignored");
    }
    // The press is gone for this frame, so nothing else acts on it either.
    MOUSE_PRESSED.set(MOUSE_PRESSED.get() & !LEFT_BUTTON);
    sound_slot_play(NO_AMMO_SOUND, INTERFACE_SOUND_PLACE, 1.0);
    Flow::RunOriginal
}

#[cfg(test)]
mod tests {
    use super::refused;

    #[test]
    fn a_hit_needs_an_enemy_or_obstacle() {
        assert!(refused([].into_iter()));
        assert!(refused([true, true].into_iter()));
        assert!(!refused([false].into_iter()));
        // A sacrifice: an enemy hit together with heroes still goes.
        assert!(!refused([true, false, true].into_iter()));
    }
}
