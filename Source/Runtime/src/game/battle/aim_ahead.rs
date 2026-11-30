//! aim_ahead.rs: part of the simultaneous enemy moves (enemy_moves.rs). An enemy whose gun attack
//! has to wait for an earlier one turns to its target and aims while it waits, its attack
//! animation held just before the shot; when its own attack plays, the shot comes almost at once.
//! Every enemy gun attack of the turn fires on its shot's sound, with its muzzle flash and hit.
//!
//! **The original** (`RUNTIME.md`, "Aiming ahead"): an enemy's attack is queued at its plan's
//! commit: the two waits (`ACTION_WAIT_BEFORE_ATTACK`, `ACTION_WAIT_SHOWING_TARGET`),
//! `ACTION_ATTACK_BEGIN`, the turn to the target (`ACTION_TURN`), the animation (`ACTION_PLAY`,
//! done at once, the animation playing on), an `ACTION_WAIT` of the weapon's ticks, then the
//! muzzle flash (`ACTION_EFFECT`) and the hit (`ACTION_CALL`). The hit is timed by that wait, not
//! by the animation's frames, and for every gun it comes 9 to 11 ticks after the shot's sound.
//!
//! **Here** (gun attacks only, `GUN_ATTACK_KINDS`): when enemy_moves holds such an attack at its
//! first wait (`begin`), its turn and its animation step are moved ahead of the waits, so they
//! play now, and the animation is held (each animation player's `held`, which the game itself
//! sets on frozen units) `LEAD` frames before the shot: the last gunshot sound at or before the
//! hit (`is_shot`). When its turn comes, the two waits play as before (the camera goes to the
//! attack, the reach and the hit area show); then the wait to the hit is cut to the frames left
//! to the shot and the hold ends. An attack that need not wait (`time_shot`) gets the same cut
//! wait, so its flash and hit come on its shot's sound too.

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

/// What the gunshot sounds' file names contain ("rifle_new.wav", "PISTOLET.WAV", "ggun1.wav",
/// "sshot2.wav", "si_shoot.wav", "karabin.wav"); the others are aims, reloads, shell casings
/// ("gluski.wav", "LUSKA2.WAV"), steps and voices.
const SHOT_SOUNDS: [&str; 6] = ["shot", "shoot", "pistol", "gun", "rifle", "karabin"];

/// An enemy gun attack under way: aiming ahead (held) or only timed to its shot.
struct Aim {
    character: Character,
    /// Where its animation step (`ACTION_PLAY`) and its wait to the hit are in its queue.
    play: u32,
    wait: u32,
    /// Its animation is held before the shot while it waits.
    held: bool,
    /// Once its animation step has played: the animation, its shot's frame and the frame it is
    /// held at.
    shot: Option<(Animation, i32, i32)>,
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
    AIMS.lock().unwrap().push(Aim { character, play, wait, held: true, shot: None });
    Some(front)
}

/// At a gun attack's first wait (`start`), let through at once: its wait to the hit is cut to
/// end on its shot's sound.
pub fn time_shot(character: Character, start: u32) {
    if let Some((_, play, wait)) = usual_steps(character, start) {
        AIMS.lock().unwrap().push(Aim { character, play, wait, held: false, shot: None });
    }
}

/// A gunshot's sound, by its file name.
fn is_shot(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SHOT_SOUNDS.iter().any(|shot| name.contains(shot))
}

/// The frame of an animation's shot: the last gunshot sound at or before `hit` (a frame), else
/// the first after it, else the hit.
fn shot_frame(animation: Animation, hit: i32) -> i32 {
    let shots: Vec<i32> = animation
        .sounds()
        .get()
        .map(|sounds| (0..animation.sound_count().get().clamp(0, 64) as u32).map(|i| sounds.sound(i)).filter(|sound| is_shot(&sound.name())).map(|sound| sound.frame().get()).collect())
        .unwrap_or_default();
    shots.iter().copied().filter(|&f| f <= hit).max().or_else(|| shots.iter().copied().filter(|&f| f > hit).min()).unwrap_or(hit)
}

/// From enemy_moves' hook on `unit_action_start`, for a step of a gun attack under way: its
/// animation step (noting its shot's frame) or its wait to the hit (cut to end on the shot; the
/// hold ends). None for any other step.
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
        aim.shot = character.animation().animation().get().map(|animation| {
            let (first, last) = (animation.first_frame().get(), animation.last_frame().get());
            let shot = shot_frame(animation, first + wait);
            (animation, shot, (shot - LEAD).clamp(first, last))
        });
        if let (true, Some((animation, _, hold))) = (aim.held, aim.shot) {
            eprintln!("gorky17: aim ahead: {} aims, held at frame {} of its animation, the hit at {wait}", unit.object().name_text(), hold - animation.first_frame().get());
        }
        return Some(Flow::Done(()));
    }
    let aim = {
        let mut aims = AIMS.lock().unwrap();
        let at = aims.iter().position(|aim| aim.character == character)?;
        aims.remove(at)
    };
    let player = character.animation();
    // The animation still plays (nothing replaced it): the flash and the hit come on its shot.
    if let Some((_, shot, _)) = aim.shot.filter(|&(animation, _, _)| player.animation().get() == Some(animation)) {
        let wait = character.queued(aim.wait);
        let left = (shot - player.frame().get()).max(1);
        eprintln!("gorky17: aim ahead: {} shoots, {left} ticks to the shot instead of {}", unit.object().name_text(), wait.count().get());
        wait.count().set(left);
    }
    if aim.held {
        release(character);
    }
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
        let aim = aims.remove(at);
        if aim.held {
            release(this);
        }
        return Flow::RunOriginal;
    }
    if let (true, Some((animation, _, hold))) = (aims[at].held, aims[at].shot) {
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
        if aim.held {
            release(aim.character);
        }
    }
}
