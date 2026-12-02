//! aim_ahead.rs: part of the simultaneous enemy moves (enemy_moves.rs). An enemy whose gun attack
//! has to wait for an earlier one turns to its target and aims while it waits, its attack
//! animation held just before the shot; when its own attack plays, the shot comes almost at once.
//!
//! **The original** (`RUNTIME.md`, "Aiming ahead"): an enemy's attack is queued at its plan's
//! commit: the two waits (`ACTION_WAIT_BEFORE_ATTACK`, `ACTION_WAIT_SHOWING_TARGET`),
//! `ACTION_ATTACK_BEGIN`, the turn to the target (`ACTION_TURN`), the animation (`ACTION_PLAY`,
//! done at once, the animation blending in and playing on), an `ACTION_WAIT` of the weapon's
//! ticks, then the muzzle flash (`ACTION_EFFECT`) and the hit (`ACTION_CALL`). The hit is timed by
//! that wait, counted from the animation's start, and lands on the gunshot in the animation.
//!
//! **Here** (gun attacks only, `GUN_ATTACK_KINDS`): when enemy_moves holds such an attack at its
//! first wait (`begin`), its turn and its animation step are moved ahead of the waits, so they
//! play now. The ticks the animation runs are counted, and it is held (each animation player's
//! `held`, which the game itself sets on frozen units, drawn in the pose of its frame) `LEAD`
//! ticks before the hit's. When its
//! turn comes, the two waits play as before (the camera goes to the attack, the reach and the hit
//! area show); then the wait to the hit is cut to the ticks the animation has still to run and
//! the hold ends, so the flash and the hit come on the same frame as in the original. An attack
//! that need not wait plays as the original.

use super::enemy_moves::pending;
use bridge::Flow;
use bridge::battle::{ACTION_TURN, ACTION_WAIT_BEFORE_ATTACK, ACTION_WAIT_SHOWING_TARGET, Unit};
use bridge::characters::{ACTION_ATTACK_BEGIN, ACTION_CALL, ACTION_PLAY, ACTION_QUEUE_LENGTH, ACTION_WAIT, Character};
use bridge::models::{Animation, AnimationPlayer};
use std::sync::Mutex;

/// How many ticks before its hit an aiming enemy's animation is held.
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
    /// Once its animation step has played: the animation, the wait's ticks to the hit and the
    /// ticks the animation has run (the blend into it included; not while held).
    animation: Option<Animation>,
    hit: i32,
    ran: i32,
}

static AIMS: Mutex<Vec<Aim>> = Mutex::new(Vec::new());

/// The queue place `steps` after `index`.
fn after(index: u32, steps: u32) -> u32 {
    (index + steps) % ACTION_QUEUE_LENGTH
}

/// The places of an attack's turn (if any), animation step and wait to the hit, from its first
/// wait (`start`), when its steps are the usual ones: the waits, the attack's begin and the turn,
/// the animation, the wait, then the hit within three steps (after the muzzle flash's effect).
fn usual_steps(character: Character, start: u32) -> Option<(Option<u32>, u32, u32)> {
    let kind = |index: u32| character.queued(index).kind().get();
    let play = (1..=STEPS_TO_PLAY).map(|k| after(start, k)).find(|&index| kind(index) == ACTION_PLAY)?;
    let wait = after(play, 1);
    if kind(wait) != ACTION_WAIT || character.queued(wait).count().get() < 1 {
        return None;
    }
    if !(1..=3).map(|k| after(wait, k)).any(|index| kind(index) == ACTION_CALL) {
        return None;
    }
    let before: Vec<u32> = (0..).map(|k| after(start, k)).take_while(|&index| index != play).collect();
    let allowed = [ACTION_WAIT_BEFORE_ATTACK, ACTION_WAIT_SHOWING_TARGET, ACTION_ATTACK_BEGIN, ACTION_TURN];
    if kind(start) != ACTION_WAIT_BEFORE_ATTACK || !before.iter().all(|&index| allowed.contains(&kind(index))) {
        return None;
    }
    let turn = before.iter().copied().find(|&index| kind(index) == ACTION_TURN);
    Some((turn, play, wait))
}

/// At a gun attack's first wait (`start`), which the turn holds: moves its turn and animation
/// step ahead of the waits so the enemy aims now. Returns where the first wait is then, or None
/// when the steps are not the usual ones (the attack then plays as the original).
pub fn begin(character: Character, start: u32) -> Option<u32> {
    let (turn, play, wait) = usual_steps(character, start)?;
    // Move the turn (if any), then the animation step, to the front, keeping the others' order.
    let mut front = start;
    for step in turn.into_iter().chain([play]) {
        let mut at = step;
        while at != front {
            let previous = (at + ACTION_QUEUE_LENGTH - 1) % ACTION_QUEUE_LENGTH;
            character.swap_queued(previous, at);
            at = previous;
        }
        front = after(front, 1);
    }
    let play = after(start, u32::from(turn.is_some()));
    AIMS.lock().unwrap().push(Aim { character, play, wait, animation: None, hit: 0, ran: 0 });
    Some(front)
}

/// From enemy_moves' hook on `unit_action_start`, for a step of an aiming enemy: its animation
/// step (noting the animation and the ticks to its hit) or its wait to the hit (cut to the ticks
/// the animation has still to run; the hold ends). None for any other step.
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
        aim.animation = character.animation().animation().get();
        aim.hit = character.queued(aim.wait).count().get();
        // The animation's first tick comes later in this `character_update`.
        aim.ran = 1;
        eprintln!("gorky17: aim ahead: {} aims, to be held {LEAD} ticks before its hit at {}", unit.object().name_text(), aim.hit);
        return Some(Flow::Done(()));
    }
    let aim = {
        let mut aims = AIMS.lock().unwrap();
        let at = aims.iter().position(|aim| aim.character == character)?;
        aims.remove(at)
    };
    // The animation still plays (nothing replaced it): the hit comes after as many of its ticks
    // as in the original.
    if aim.animation.is_some() && character.animation().animation().get() == aim.animation {
        let left = (aim.hit - aim.ran).max(1);
        eprintln!("gorky17: aim ahead: {} shoots, {left} ticks to the hit instead of {}", unit.object().name_text(), aim.hit);
        character.queued(aim.wait).count().set(left);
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

/// Holds an animation player in the pose of its frame. The game's blend skips a held player, so
/// it would keep the pose of its last drawing: for an enemy off screen when it took aim, its
/// stance from before, until the hold ends just before the shot.
fn hold(player: AnimationPlayer) {
    player.held().set(1);
    player.pose().set(player.next_pose().get());
}

/// Hook on `character_update`: counts an aiming enemy's animation ticks and holds it `LEAD`
/// ticks before its hit.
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
    let aim = &mut aims[at];
    if aim.animation.is_none() || this.animation().animation().get() != aim.animation {
        return Flow::RunOriginal;
    }
    if aim.ran >= aim.hit - LEAD {
        hold(this.animation());
        for i in 0..4 {
            let attachment = this.attachment(i);
            if attachment.animated() {
                hold(attachment.animation());
            }
        }
    } else {
        aim.ran += 1;
    }
    Flow::RunOriginal
}

/// The enemies' turn has ended or the battle changed: no one aims on.
pub fn clear() {
    for aim in AIMS.lock().unwrap().drain(..) {
        release(aim.character);
    }
}
