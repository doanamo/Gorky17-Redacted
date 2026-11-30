//! aim_ahead.rs: part of the simultaneous enemy moves (enemy_moves.rs). An enemy whose ranged
//! attack has to wait for an earlier one turns to its target and aims while it waits, its attack
//! animation held just before the shot; when its own attack plays, the shot comes almost at once.
//!
//! **The original** (`RUNTIME.md`, "Aiming ahead"): an enemy's attack is queued at its plan's
//! commit: the two waits (`ACTION_WAIT_BEFORE_ATTACK`, `ACTION_WAIT_SHOWING_TARGET`),
//! `ACTION_ATTACK_BEGIN`, the turn to the target (`ACTION_TURN`), the animation (`ACTION_PLAY`,
//! done at once, the animation playing on), an `ACTION_WAIT` of the weapon's ticks, then the hit
//! (`ACTION_CALL`). The hit is timed by that wait, not by the animation's frames.
//!
//! **Here:** when enemy_moves holds such an attack at its first wait (`begin`), its turn and its
//! animation step are moved ahead of the waits, so they play now. The animation is held (each
//! animation player's `held`, which the game itself sets on frozen units) `LEAD` frames before
//! the last of its sounds at or before the hit, the shot, or the hit itself when no sound comes
//! first. When its turn comes, the two waits play as before (the camera goes to the attack, the
//! reach and the hit area show); then the wait to the hit is cut by the frames the animation has
//! played, and the hold ends, so the hit lands on the same frame as in the original.

use super::enemy_moves::pending;
use bridge::Flow;
use bridge::battle::{ACTION_TURN, ACTION_WAIT_BEFORE_ATTACK, ACTION_WAIT_SHOWING_TARGET, Unit};
use bridge::characters::{ACTION_ATTACK_BEGIN, ACTION_CALL, ACTION_PLAY, ACTION_QUEUE_LENGTH, ACTION_WAIT, Character};
use bridge::models::Animation;
use std::sync::Mutex;

/// How many frames before its shot an aiming enemy's animation is held.
const LEAD: i32 = 2;

/// The most steps from an attack's first wait to its animation (the two waits, the attack's
/// begin and the turn).
const STEPS_TO_PLAY: u32 = 4;

/// An enemy aiming ahead.
struct Aim {
    character: Character,
    /// Where its animation step (`ACTION_PLAY`) and its wait to the hit are in its queue.
    play: u32,
    wait: u32,
    /// The animation it holds, its first frame and the frame it is held at (once its animation
    /// step has played).
    hold: Option<(Animation, i32, i32)>,
}

static AIMS: Mutex<Vec<Aim>> = Mutex::new(Vec::new());

/// The queue place `steps` after `index`.
fn after(index: u32, steps: u32) -> u32 {
    (index + steps) % ACTION_QUEUE_LENGTH
}

/// At an attack's first wait (`start`), which the turn holds: moves its turn and animation step
/// ahead of the waits so the enemy aims now. Returns where the first wait is then, or None when
/// the steps are not the usual ones (the attack then plays as the original).
pub fn begin(character: Character, start: u32) -> Option<u32> {
    let kind = |index: u32| character.queued(index).kind().get();
    let play = (1..=STEPS_TO_PLAY).map(|k| after(start, k)).find(|&index| kind(index) == ACTION_PLAY)?;
    let wait = after(play, 1);
    if kind(wait) != ACTION_WAIT || character.queued(wait).count().get() < 1 {
        return None;
    }
    // The hit follows the wait (after the muzzle flash's effect, say).
    if !(1..=3).map(|k| after(wait, k)).any(|index| kind(index) == ACTION_CALL) {
        return None;
    }
    let before: Vec<u32> = (0..).map(|k| after(start, k)).take_while(|&index| index != play).collect();
    let allowed = [ACTION_WAIT_BEFORE_ATTACK, ACTION_WAIT_SHOWING_TARGET, ACTION_ATTACK_BEGIN, ACTION_TURN];
    if kind(start) != ACTION_WAIT_BEFORE_ATTACK || !before.iter().all(|&index| allowed.contains(&kind(index))) {
        return None;
    }
    // Move the turn (if any), then the animation step, to the front, keeping the others' order.
    let mut front = start;
    let turn = before.iter().copied().find(|&index| kind(index) == ACTION_TURN);
    for step in turn.into_iter().chain([play]) {
        let mut at = step;
        while at != front {
            let previous = (at + ACTION_QUEUE_LENGTH - 1) % ACTION_QUEUE_LENGTH;
            character.swap_queued(previous, at);
            at = previous;
        }
        front = after(front, 1);
    }
    let play = after(start, if turn.is_some() { 1 } else { 0 });
    AIMS.lock().unwrap().push(Aim { character, play, wait, hold: None });
    Some(front)
}

/// From enemy_moves' hook on `unit_action_start`, for a step of an aiming enemy: its animation
/// step (noting the frame to hold at) or its wait to the hit (cut by what the animation has
/// played; the hold ends). None for any other step.
pub fn action_start(unit: Unit, next: u32) -> Option<Flow<()>> {
    let character = unit.character();
    let playing = {
        let aims = AIMS.lock().unwrap();
        let aim = aims.iter().find(|aim| aim.character == character && (aim.play == next || aim.wait == next))?;
        aim.play == next
    };
    if playing {
        bridge::battle::unit_action_start::original(unit);
        let mut aims = AIMS.lock().unwrap();
        let aim = aims.iter_mut().find(|aim| aim.character == character)?;
        let wait = character.queued(aim.wait).count().get();
        aim.hold = character.animation().animation().get().map(|animation| {
            let (first, last) = (animation.first_frame().get(), animation.last_frame().get());
            let hit = first + wait;
            let shot = animation
                .sounds()
                .get()
                .and_then(|sounds| (0..animation.sound_count().get().clamp(0, 64) as u32).map(|i| sounds.sound(i).frame().get()).filter(|f| (first..=hit).contains(f)).max())
                .unwrap_or(hit);
            (animation, first, (shot - LEAD).clamp(first, last))
        });
        if let Some((_, first, hold)) = aim.hold {
            eprintln!("gorky17: aim ahead: {} aims, held at frame {} of its animation, the hit at {wait}", unit.object().name_text(), hold - first);
        }
        return Some(Flow::Done(()));
    }
    let aim = {
        let mut aims = AIMS.lock().unwrap();
        let at = aims.iter().position(|aim| aim.character == character)?;
        aims.remove(at)
    };
    let player = character.animation();
    // The animation it held still plays (nothing replaced it): the hit comes as many ticks after
    // the frame it shows as in the original.
    if let Some((_, first, _)) = aim.hold.filter(|&(animation, _, _)| player.animation().get() == Some(animation)) {
        let wait = character.queued(aim.wait);
        let played = player.frame().get() - first;
        let left = (wait.count().get() - played).max(1);
        eprintln!("gorky17: aim ahead: {} shoots, {left} ticks to the hit instead of {}", unit.object().name_text(), wait.count().get());
        wait.count().set(left);
    }
    release(character);
    Some(Flow::RunOriginal)
}

/// Ends a character's hold (the body's as `fighter_update` sets it: held only while frozen).
fn release(character: Character) {
    character.animation().held().set(u32::from(character.frozen().get() != 0));
    for i in 0..4 {
        let attachment = character.attachment(i);
        if attachment.animated() {
            attachment.animation().held().set(0);
        }
    }
}

/// Hook on `character_update`: holds an aiming enemy's animation once it has come to its frame.
pub fn character_update(this: Character) -> Flow<()> {
    let mut aims = AIMS.lock().unwrap();
    if aims.is_empty() {
        return Flow::RunOriginal;
    }
    let Some(at) = aims.iter().position(|aim| aim.character == this) else { return Flow::RunOriginal };
    // Its queue has gone (a death): nothing to hold.
    if !pending(this, aims[at].wait) {
        aims.remove(at);
        release(this);
        return Flow::RunOriginal;
    }
    if let Some((animation, _, hold)) = aims[at].hold {
        let player = this.animation();
        if player.animation().get() == Some(animation) && player.frame().get() >= hold {
            player.held().set(1);
            for i in 0..4 {
                let attachment = this.attachment(i);
                if attachment.animated() {
                    attachment.animation().held().set(1);
                }
            }
        }
    }
    Flow::RunOriginal
}

/// The enemies' turn has ended or the battle changed: no one aims on.
pub fn clear() {
    for aim in AIMS.lock().unwrap().drain(..) {
        release(aim.character);
    }
}
