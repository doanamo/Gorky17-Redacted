//! claw_lift.rs: a character held up in an attack (the Cutter Pill's claw, the Hornet's sting)
//! goes up and down with what holds it.
//!
//! **The original** (`Runtime/Motion.md`, "A held character"): the hold's weight goes from 0 to 1 over
//! the 10 ticks after the grab step and back over the 10 after the release step, whatever the
//! holder's arm does meanwhile. The Cutter Pill's arm is up before its victim starts to rise, and
//! the victim is back on the ground before the arm starts to come down; the Hornet's victim is
//! pressed into the ground by the sting, then put down while the sting still rises.
//!
//! **Here** the held one's height above its place is the claw's (`LIFT_HEIGHT`): it leaves the
//! ground as the claw passes the height it grips at, comes down with it and is never pushed below
//! the ground. Sideways it moves to the claw over the same stretch. The attack's steps are moved
//! so the hold spans that (`GRABS`): the grab and the release change place within the attack,
//! while its hit and its end stay where they were.
//!
//! `--no-fix-claw-lift` turns this off. With `--log-camera` (a study) a line per hold and drawing.

use bridge::Flow;
use bridge::characters::{
    ACTION_CALL, ACTION_DRAW_STATE, ACTION_END_STATE, ACTION_QUEUE_LENGTH, ACTION_WAIT, Character, DRAW_HOLDING, DRAW_RELEASING, character_draw,
};

/// The claw's height (world units) above the height it grips at from which the held one is wholly
/// on it. Below what both claws keep up while they hold (the Cutter Pill's 20, the Hornet's peak
/// 30).
const LIFT_HEIGHT: f32 = 15.0;

/// An attacker that holds its target up.
struct Grab {
    /// The attacker's number (`WorldObject::id`).
    attacker: u32,
    /// Ticks the grab step comes later (earlier when negative): just before the claw starts to
    /// lift, at frame 503 of the Cutter Pill's animation, and once the Hornet's sting is in, at 298.
    grab: i32,
    /// Ticks the release step comes later: the hold ends 10 ticks after it, as the claw is down
    /// again (frame 595 of the Cutter Pill's animation, 346 of the Hornet's).
    release: i32,
}

const GRABS: [Grab; 2] = [Grab { attacker: 0x69, grab: -5, release: 14 }, Grab { attacker: 0x80, grab: 4, release: 10 }];

/// The steps of an attack with a hold, from the wait after its animation step: the grab, the hit
/// and the release, a wait before each and after the last.
const STEPS: [u32; 7] = [ACTION_WAIT, ACTION_DRAW_STATE, ACTION_WAIT, ACTION_CALL, ACTION_WAIT, ACTION_END_STATE, ACTION_WAIT];

/// The waits before the grab, the hit and the release and after it, with the grab and the release
/// moved; None when a wait would be left with nothing.
fn moved(waits: [i32; 4], grab: i32, release: i32) -> Option<[i32; 4]> {
    let [to_grab, to_hit, to_release, after] = waits;
    let waits = [to_grab + grab, to_hit - grab, to_release + release, after - release];
    waits.iter().all(|&ticks| ticks >= 1).then_some(waits)
}

/// After `attack_start` has queued an attack's steps, from `first` to `end` (not included): moves
/// the grab and the release of one that holds its target.
pub fn attack_queued(attacker: Character, first: u32, end: u32) {
    if !crate::state().claw_lift {
        return;
    }
    let id = attacker.object().id().get();
    let Some(grab) = GRABS.iter().find(|grab| grab.attacker == id) else { return };
    let step = |index: u32| attacker.queued(index % ACTION_QUEUE_LENGTH);
    let count = (end + ACTION_QUEUE_LENGTH - first) % ACTION_QUEUE_LENGTH;
    let Some(start) = (first..(first + count + 1).saturating_sub(STEPS.len() as u32)).find(|&start| {
        STEPS.iter().zip(start..).all(|(&kind, index)| step(index).kind().get() == kind) && step(start + 1).count().get() == DRAW_HOLDING as i32
    }) else {
        return;
    };
    let waits = [0, 2, 4, 6].map(|k| step(start + k).count());
    let Some(new) = moved(waits.map(|wait| wait.get()), grab.grab, grab.release) else { return };
    for (wait, ticks) in waits.into_iter().zip(new) {
        wait.set(ticks);
    }
}

/// The share of the way to the claw the held one is drawn at, by the claw's height above the
/// height it grips at.
fn share(height: f32) -> f32 {
    (height / LIFT_HEIGHT).clamp(0.0, 1.0)
}

/// From `character_draw`'s hook: a holder's drawing works out where it holds its target; here with
/// the whole weight, then the target's draw offset is scaled by the claw's height.
pub fn draw(this: Character) -> Flow<()> {
    let state = this.draw_state().get();
    if !crate::state().claw_lift || (state != DRAW_HOLDING && state != DRAW_RELEASING) || this.hold_attachment().get() < 0 {
        return Flow::RunOriginal;
    }
    let Some(held) = this.held().get_checked() else { return Flow::RunOriginal };
    let offset = [held.draw_offset_x(), held.draw_offset_y(), held.draw_offset_z()];
    let before = offset.map(|v| v.get());
    let weight = this.hold_weight().get();
    this.hold_weight().set(1.0);
    offset.iter().for_each(|v| v.set(0.0));
    character_draw::original(this);
    this.hold_weight().set(weight);
    let whole = offset.map(|v| v.get());
    // Not drawn (hidden): the target stays where it was drawn last.
    let drawn = whole != [0.0; 3];
    let share = share(whole[2]);
    if crate::state().log_camera && drawn {
        eprintln!(
            "gorky17: claw lift: {} frame {} step {state} claw {:.1} above the grip, {} drawn {:.1} up, {:.2} of the way",
            this.object().name_text(), this.animation().frame().get(), whole[2], held.object().name_text(), whole[2] * share, share
        );
    }
    for i in 0..3 {
        offset[i].set(if drawn { whole[i] * share } else { before[i] });
    }
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::{moved, share};

    #[test]
    fn moves_the_grab_and_the_release_only() {
        // The Cutter Pill's and the Hornet's shipped delays.
        for (waits, grab, release) in [([37, 15, 50, 80], -5, 14), ([40, 5, 30, 30], 4, 10)] {
            let new = moved(waits, grab, release).unwrap();
            assert_eq!(new[0] + new[1], waits[0] + waits[1], "the hit stays");
            assert_eq!(new.iter().sum::<i32>(), waits.iter().sum::<i32>(), "the end stays");
        }
        assert_eq!(moved([40, 4, 30, 30], 4, 10), None);
    }

    #[test]
    fn the_held_one_follows_the_claw_up_from_the_ground() {
        assert_eq!(share(-8.0), 0.0);
        assert_eq!(share(7.5), 0.5);
        assert_eq!(share(30.0), 1.0);
    }
}
