//! missing_idles.rs: a character that has arrived stands, instead of walking on on the spot.
//!
//! **The original** (`Runtime/Motion.md`, "Steps on the spot after a walk"), for two reasons.
//! **Idle animations a model lacks:** once a walk, an attack or a hit is over,
//! `character_pick_animation` picks one of the idle animations the character's script registers.
//! Some of those names are no clip of the model (Jet Elmer's looks around are three of its five);
//! such a pick starts nothing, and the animation before goes on to its end: Jet Elmer walks on the
//! spot where it has arrived, for up to a second.
//!
//! **How:** after the game's own pick, a character that plays none of its idle animations gets the
//! first registered one its model has. The random number is drawn as before.
//!
//! **A turn after the walk or the attack:** the idle animation picked there is marked to be left
//! alone (`action_playing`). The turn plays its steps instead, but the mark stays, so the idle
//! animation isn't picked as the turn ends and the steps go on to their last frame. The Guard's
//! are its walk, over a second of it after a turn of two ticks.
//!
//! **How:** the mark is taken off as a turn starts its steps (`play`).
//!
//! Off: `--no-fix-missing-idles`.

use bridge::Flow;
use bridge::battle::ACTION_TURN;
use bridge::characters::{Character, character_pick_animation, character_play_animation};

/// Hook on `character_pick_animation`, after guard_stance.rs.
pub fn pick(this: Character) -> Flow<()> {
    if !crate::state().missing_idles || this.keeps_animation() {
        return Flow::RunOriginal;
    }
    character_pick_animation::original(this);
    let player = this.animation();
    let Some(set) = player.set().get_checked() else { return Flow::Done(()) };
    let playing = player.animation().get_checked();
    let known = || this.idles().filter_map(|idle| Some((idle.name(), set.named(idle.name())?)));
    if !known().any(|(_, animation)| Some(animation) == playing)
        && let Some((name, _)) = known().next()
    {
        character_play_animation(this, name, 0, 1, 0);
    }
    Flow::Done(())
}

/// Before `character_play_animation`: the steps of a turn replace an animation that was to be left
/// alone, and aren't to be themselves.
pub fn play(this: Character) {
    if crate::state().missing_idles && this.action().get_checked().is_some_and(|action| action.kind().get() == ACTION_TURN) {
        this.action_playing().set(0);
    }
}
