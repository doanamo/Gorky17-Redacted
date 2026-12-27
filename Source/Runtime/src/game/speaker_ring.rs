//! speaker_ring.rs: no ring under the character who speaks.
//!
//! **Original:** while a dialogue's line has a speaker who stands in the location, the dialogue
//! mode's second draw (`dialogue_box_draw`) puts a pulsing green ring on the ground under the
//! speaker, in cutscenes and battles alike, before it draws the box.
//!
//! **The change:** the ring's draw (`ground_disc_draw`, called from `SPEAKER_RING`) is skipped;
//! it only draws, so the game's state is the same. The walk target's ring, drawn by the same
//! function, stays. `--no-hide-speaker-ring` shows the ring (the original), and so do the
//! original looks.

use bridge::Flow;

/// Replacement hook for `ground_disc_draw`: nothing for the speaker's ring, the original for
/// every other disc and with `--no-hide-speaker-ring`.
pub fn draw() -> Flow {
    if bridge::caller() == bridge::dialogue::SPEAKER_RING && !crate::state().speaker_ring {
        return Flow::Done(());
    }
    Flow::RunOriginal
}
