//! bare_screen.rs: Space hides the whole interface, not only the panel, for pictures of the
//! game without any.
//!
//! **The original:** `game_keys_update` (`f_0045a870`) flips the "panel shown" byte
//! (`battle::PANEL_SHOWN`) on Space, and only the panel's draw looks at it: the cursor, the
//! brackets around the active hero, the battle's squares (move range, the enemies' reach), the
//! frame of the square under the mouse and the marks at the active hero's square (orange), the
//! facing arrows, the info at the mouse, tooltips, the state labels over
//! characters and the battle's messages (damage numbers, turn texts) are all still drawn. Out of
//! battle, over an object the player can use, the walk mode's draw shows a cursor of another
//! sprite set and the object's name, and the active areas (places to examine or use, exits)
//! pulse their arrows (`active_area_draw`); a click on the ground leaves a ring
//! where the party goes (`walk_target_draw`).
//!
//! **The change:** while the byte is 0 those draws are skipped (each hook asks `hidden`), the
//! walk mode's whole draw too (all of it is interface). They
//! only draw, so the game's state is the same. The cursor (`platform/mac/cursor.rs`, the Mac's
//! and the game's) and the tooltips go only inside the location's mode draw
//! (`location_mode_draw`: the walk and the battle modes), so the screens drawn elsewhere keep
//! them; the state label goes, the flame of a burning character stays (an effect, not the
//! interface). The port's own cards on units go too. Everything comes back with Space, and
//! with the panel (`hud_restore.rs`). `--no-space-hides-interface`: Space hides only the panel.

use bridge::battle::PANEL_SHOWN;
use std::cell::Cell;

thread_local! {
    /// True during `location_mode_draw`.
    static MODE_DRAW: Cell<bool> = const { Cell::new(false) };
    /// True during a character's status draw (its label is drawn as menu text).
    static STATUS_DRAW: Cell<bool> = const { Cell::new(false) };
}

/// True while Space has hidden the interface.
pub fn hidden() -> bool {
    !crate::state().space_hides_panel_only && !PANEL_SHOWN.get()
}

/// True when the cursor and tooltips drawn now are left out: hidden, inside the mode draw.
pub fn cursor_hidden() -> bool {
    hidden() && MODE_DRAW.with(|m| m.get())
}

/// True when the menu text drawn now is a status label to leave out.
pub fn label_hidden() -> bool {
    hidden() && STATUS_DRAW.with(|s| s.get())
}

/// Runs the location's mode draw, marked for `cursor_hidden`.
pub fn mode_draw<R>(draw: impl FnOnce() -> R) -> R {
    MODE_DRAW.with(|m| m.set(true));
    let result = draw();
    MODE_DRAW.with(|m| m.set(false));
    result
}

/// Runs a character's status draw, marked for `label_hidden`.
pub fn status_draw<R>(draw: impl FnOnce() -> R) -> R {
    STATUS_DRAW.with(|s| s.set(true));
    let result = draw();
    STATUS_DRAW.with(|s| s.set(false));
    result
}
