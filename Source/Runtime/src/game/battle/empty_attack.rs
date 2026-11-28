//! empty_attack.rs: while aiming, a click whose hit would cover no unit does nothing; the aim
//! stays (an addition: the original attacks any tile in reach, so a misplaced click or the
//! wrong weapon spends the hero's action on empty ground).
//!
//! **The game's aim** (`aim_mode_update`, `f_00452520`): a left click hands the tile under the
//! mouse to `attack_start`, which starts the attack whenever the weapon reaches the tile, a unit
//! there or not; the mode then ends. Each update the mode lists the tiles a hit at the mouse's
//! tile covers (its area tiles, the weapon's area method), the same tiles the attack then hits.
//!
//! **The check** runs after aim.rs's (a click on the battle panel cancels first): on a left click,
//! when no unit stands on any area tile (a fighter of either side or an obstacle such as a
//! barrel; attack_preview.rs `covered`), the press is cleared before the original runs,
//! so it acts as without a click. A blast that covers a unit anywhere in it (a grenade beside an
//! enemy) still goes off. Off the weapon's reach the game would refuse anyway.
//!
//! **Kept:** weapons whose use on an empty tile is the point: PLACED_CLASSES.
//! `--original-empty-attacks` turns it off.

use super::attack_preview;
use crate::state;
use bridge::battle::{BattleMode, tile_at};
use bridge::input::{LEFT_BUTTON, MOUSE_PRESSED, MOUSE_X, MOUSE_Y};
use bridge::Flow;

/// The hero weapon classes (`classType`, the weapon's attack kind) used on an empty tile on
/// purpose: the Time Bomb (9: placed on an empty tile next to the hero; its blast is the 8 tiles
/// around it), the Napalm Launcher (16: sets its 3×3 area on fire for later turns) and the Decoy
/// (18: placed on its tile, which must be empty; the cut `cw_distractor.s` too).
const PLACED_CLASSES: [i32; 3] = [9, 16, 18];

/// Hook on `aim_mode_update`, after aim.rs: the original, without the click when it would hit
/// nothing.
pub fn update(mode: BattleMode) -> Flow<u32> {
    if state().original_empty_attacks || MOUSE_PRESSED.get() & LEFT_BUTTON == 0 {
        return Flow::RunOriginal;
    }
    let aim = mode.as_aim_mode();
    let Some(weapon) = aim.weapon().get() else { return Flow::RunOriginal };
    let class = weapon.attack_kind().get_checked().map_or(0, |k| k.get());
    if PLACED_CLASSES.contains(&class) || !attack_preview::covered(aim).is_empty() {
        return Flow::RunOriginal;
    }
    if state().trace {
        let (x, y) = tile_at(MOUSE_X.get(), MOUSE_Y.get());
        eprintln!("gorky17: empty attack: nothing to hit at {x},{y} (weapon class {class:#x}), the click ignored");
    }
    // The press is gone for this frame, so nothing else acts on it either.
    MOUSE_PRESSED.set(MOUSE_PRESSED.get() & !LEFT_BUTTON);
    Flow::RunOriginal
}
