//! aim_ahead.rs: part of the simultaneous enemy moves (enemy_moves.rs). An enemy's attack winds
//! up while its reach and target show, not after them, and the target shows until the hit. An
//! enemy whose gun attack has to wait for an earlier one turns to its target and aims while it
//! waits, its attack animation held just before the shot; when its own attack plays, the shot
//! comes almost at once.
//!
//! **The original** (`Runtime/EnemyTurns.md`, "Aiming ahead"): an enemy's attack is queued at its plan's
//! commit: the two waits (`ACTION_WAIT_BEFORE_ATTACK`, `ACTION_WAIT_SHOWING_TARGET`),
//! `ACTION_ATTACK_BEGIN`, the turn to the target (`ACTION_TURN`), the animation (`ACTION_PLAY`,
//! done at once, the animation blending in and playing on), an `ACTION_WAIT` of the weapon's
//! ticks, then the muzzle flash (`ACTION_EFFECT`) and the hit (`ACTION_CALL`). The hit is timed by
//! that wait, counted from the animation's start, and lands on the gunshot in the animation.
//! Garcia's and the Fang's attacks have two waits in a row; the Fang's has no flash, and its hit
//! launches its rocket. The Invisible's has two steps done at once between the animation and the
//! wait: one makes it opaque (`fighter_set_opacity`), one starts its fade-in (`ACTION_DRAW_STATE`).
//!
//! **Here** (`begin`, from enemy_moves at an attack's first wait): its turn and its animation
//! step (with the Invisible's fade-in after it) are moved ahead of the waits, so they play now,
//! and the ticks the animation runs are counted: the Invisible appears and attacks while its
//! target shows. The waits to the hit are then cut to the ticks the animation has still to run, so the
//! flash and the hit come on the same frame as in the original, and the attack's reach and hit
//! area show until the hit (`winding_up`).
//! - An attack whose turn has come winds up during its waits, which end by the hit (cut each
//!   tick to the ticks left before it): the target shows for the wind-up, and the waits add no
//!   time of their own.
//! - A gun attack (`GUN_ATTACK_KINDS`) held at its first wait for an earlier attack aims while it
//!   waits, held (each animation player's `held`, which the game itself sets on frozen units,
//!   drawn in the pose of its frame) `LEAD` ticks before the hit's. When its turn comes, the two
//!   waits play in full (the camera goes to the attack, the reach and the hit area show), then
//!   the hold ends and it fires. Other attacks are not held ahead: Jet Elmer's rockets, fired
//!   from the body, do not look right held.
//! - An enemy that acts twice (the Incubus) whose earlier attack's animation still plays when its
//!   second attack's animation step comes has it started again (`restart_animation`).
//!
//! An attack whose steps are not the usual ones plays as the original.

use super::enemy_moves::pending;
use bridge::Flow;
use bridge::battle::{ACTION_TURN, ACTION_WAIT_BEFORE_ATTACK, ACTION_WAIT_SHOWING_TARGET, Unit};
use bridge::characters::{ACTION_ATTACK_BEGIN, ACTION_CALL, ACTION_DRAW_STATE, ACTION_PLAY, ACTION_QUEUE_LENGTH, ACTION_WAIT, Character};
use bridge::models::{Animation, AnimationPlayer};
use std::sync::Mutex;

/// How many ticks before its hit an aiming enemy's animation is held.
const LEAD: i32 = 2;

/// The most steps from an attack's first wait to its animation (the two waits, the attack's
/// begin and the turn).
const STEPS_TO_PLAY: u32 = 4;

/// An enemy winding up its attack.
struct Aim {
    unit: Unit,
    character: Character,
    /// Held at its first wait for an earlier attack: it aims ahead, and its waits play in full
    /// once its turn comes. Otherwise its attack plays now and its waits end by the hit.
    held: bool,
    /// Its first wait to the hit has started: nothing is held or cut any more.
    shot: bool,
    /// Where its animation step (`ACTION_PLAY`) and its first wait to the hit are in its queue,
    /// and how many waits in a row lead to the hit.
    play: u32,
    wait: u32,
    waits: u32,
    /// Once its animation step has played: the animation, the waits' ticks to the hit and the
    /// ticks the animation has run (the blend into it included; not while held).
    animation: Option<Animation>,
    /// The animation of the same enemy's earlier attack this turn (an enemy that acts twice).
    earlier: Option<Animation>,
    hit: i32,
    ran: i32,
}

impl Aim {
    /// Where its last wait to the hit is in its queue.
    fn last_wait(&self) -> u32 {
        after(self.wait, self.waits - 1)
    }
}

static AIMS: Mutex<Vec<Aim>> = Mutex::new(Vec::new());

/// The animation of each enemy's last attack this turn, which may still play when an enemy that
/// acts twice starts its second (`restart_animation`).
static ATTACKED: Mutex<Vec<(Character, Animation)>> = Mutex::new(Vec::new());

/// The queue place `steps` after `index`.
fn after(index: u32, steps: u32) -> u32 {
    (index + steps) % ACTION_QUEUE_LENGTH
}

/// Whether the step at `index` comes with the animation step: done at once, it makes the
/// Invisible opaque or starts its fade-in.
fn with_play(character: Character, index: u32) -> bool {
    let step = character.queued(index);
    step.sets_opacity() || step.kind().get() == ACTION_DRAW_STATE
}

/// The places of an attack's turn (if any), animation step and first wait to the hit, and the
/// number of waits in a row, from its first wait (`start`), when its steps are the usual ones: the
/// waits, the attack's begin and the turn, the animation (and the Invisible's fade-in), one or
/// more waits, then the hit within three steps (after the muzzle flash's effect).
fn usual_steps(character: Character, start: u32) -> Option<(Option<u32>, u32, u32, u32)> {
    let kind = |index: u32| character.queued(index).kind().get();
    let play = (1..=STEPS_TO_PLAY).map(|k| after(start, k)).find(|&index| kind(index) == ACTION_PLAY)?;
    let extra = (1..=2).take_while(|&k| with_play(character, after(play, k))).count() as u32;
    let wait = after(play, 1 + extra);
    let waits = (0..STEPS_TO_PLAY).take_while(|&k| kind(after(wait, k)) == ACTION_WAIT).count() as u32;
    if waits == 0 || (0..waits).any(|k| character.queued(after(wait, k)).count().get() < 1) {
        return None;
    }
    let last = after(wait, waits - 1);
    if !(1..=3).map(|k| after(last, k)).any(|index| kind(index) == ACTION_CALL) {
        return None;
    }
    let before: Vec<u32> = (0..).map(|k| after(start, k)).take_while(|&index| index != play).collect();
    let allowed = [ACTION_WAIT_BEFORE_ATTACK, ACTION_WAIT_SHOWING_TARGET, ACTION_ATTACK_BEGIN, ACTION_TURN];
    if kind(start) != ACTION_WAIT_BEFORE_ATTACK || !before.iter().all(|&index| allowed.contains(&kind(index))) {
        return None;
    }
    let turn = before.iter().copied().find(|&index| kind(index) == ACTION_TURN);
    Some((turn, play, wait, waits))
}

/// At an attack's first wait (`start`): moves its turn and animation step (and the steps that come
/// with it) ahead of the waits so the enemy winds up now, `held` while the turn holds the attack for an earlier one (a gun
/// attack: it aims ahead). Returns where the first wait is then, or None when the steps are not
/// the usual ones (the attack then plays as the original).
pub fn begin(unit: Unit, start: u32, held: bool) -> Option<u32> {
    let character = unit.character();
    let (turn, play, wait, waits) = usual_steps(character, start)?;
    // Move the turn (if any), then the animation step and the steps that come with it, to the
    // front, keeping the others' order.
    let extra = (1..=2).map(|k| after(play, k)).take_while(|&index| index != wait);
    let mut front = start;
    for step in turn.into_iter().chain([play]).chain(extra) {
        let mut at = step;
        while at != front {
            let previous = (at + ACTION_QUEUE_LENGTH - 1) % ACTION_QUEUE_LENGTH;
            character.swap_queued(previous, at);
            at = previous;
        }
        front = after(front, 1);
    }
    let play = after(start, u32::from(turn.is_some()));
    let mut aims = AIMS.lock().unwrap();
    // An earlier attack's (an enemy that acts twice) is over; its animation may still play.
    let earlier = ATTACKED.lock().unwrap().iter().find(|(c, _)| *c == character).map(|&(_, animation)| animation);
    aims.retain(|aim| aim.character != character);
    aims.push(Aim { unit, character, held, shot: false, play, wait, waits, animation: None, earlier, hit: 0, ran: 0 });
    Some(front)
}

/// From enemy_moves' hook on `unit_action_start`, for a step of an enemy winding up: its
/// animation step (noting the animation and the ticks to its hit) or its first wait to the hit
/// (the waits cut to the ticks the animation has still to run; a hold ends). None for any other
/// step.
pub fn action_start(unit: Unit, next: u32) -> Option<Flow<()>> {
    let character = unit.character();
    let playing = {
        let aims = AIMS.lock().unwrap();
        let aim = aims.iter().find(|aim| aim.character == character && !aim.shot && (aim.play == next || aim.wait == next))?;
        (aim.play == next).then_some(aim.earlier)
    };
    if let Some(earlier) = playing {
        restart_animation(character, earlier);
        bridge::battle::unit_action_start::original(unit);
        let mut aims = AIMS.lock().unwrap();
        let aim = aims.iter_mut().find(|aim| aim.character == character)?;
        aim.animation = character.animation().animation().get();
        let mut attacked = ATTACKED.lock().unwrap();
        attacked.retain(|(c, _)| *c != character);
        attacked.extend(aim.animation.map(|animation| (character, animation)));
        aim.hit = (0..aim.waits).map(|k| character.queued(after(aim.wait, k)).count().get()).sum();
        // The animation's first tick comes later in this `character_update`.
        aim.ran = 1;
        if aim.held {
            eprintln!("gorky17: aim ahead: {} aims, to be held {LEAD} ticks before its hit at {}", unit.object().name_text(), aim.hit);
        } else {
            eprintln!("gorky17: aim ahead: {} winds up during its waits, its hit at {}", unit.object().name_text(), aim.hit);
        }
        return Some(Flow::Done(()));
    }
    {
        let mut aims = AIMS.lock().unwrap();
        let aim = aims.iter_mut().find(|aim| aim.character == character)?;
        aim.shot = true;
        // The animation still plays (nothing replaced it): the hit comes after as many of its
        // ticks as in the original, the first wait taking the ticks left and any later one 1.
        if aim.animation.is_some() && character.animation().animation().get() == aim.animation {
            let later = aim.waits as i32 - 1;
            let left = (aim.hit - aim.ran).max(1 + later);
            eprintln!("gorky17: aim ahead: {} attacks, {left} ticks to the hit instead of {}", unit.object().name_text(), aim.hit);
            character.queued(aim.wait).count().set(left - later);
            for k in 1..aim.waits {
                character.queued(after(aim.wait, k)).count().set(1);
            }
        }
    }
    release(character);
    Some(Flow::RunOriginal)
}

/// Before an attack's animation step: an enemy that acts twice (the Incubus) can start its second
/// attack while the animation of its first still plays, the turn's pauses being cut, and the
/// game's step leaves the animation that plays to go on (`animation_player_set`). The players are
/// made to forget it, so the step starts it again, blended in from the pose of the moment, as
/// after the original's pauses: otherwise the second attack's hit comes in the first's
/// follow-through (the Incubus's mine held where its flung hands are, far off) and the throw
/// starts from the idle stance that follows.
fn restart_animation(character: Character, earlier: Option<Animation>) {
    let body = character.animation();
    if earlier.is_none() || body.animation().get() != earlier {
        return;
    }
    eprintln!("gorky17: aim ahead: {}'s earlier attack animation still plays (frame {}), started again", character.object().name_text(), body.frame().get());
    body.animation().set(None);
    for i in 0..4 {
        let attachment = character.attachment(i);
        if attachment.animated() {
            attachment.animation().animation().set(None);
        }
    }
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

/// Whether an enemy is winding up an attack: from its turn and animation step to its hit. Its
/// attack's reach and hit area show meanwhile, once its turn has come (enemy_moves.rs).
pub fn winding_up(character: Character) -> bool {
    AIMS.lock().unwrap().iter().any(|aim| aim.character == character && pending(character, aim.last_wait()))
}

/// Hook on `character_update`: counts the animation ticks of an enemy winding up, ends the waits
/// of an attack under way by its hit, and holds the animation `LEAD` ticks before its hit.
pub fn character_update(this: Character) -> Flow<()> {
    let mut aims = AIMS.lock().unwrap();
    if aims.is_empty() {
        return Flow::RunOriginal;
    }
    let Some(at) = aims.iter().position(|aim| aim.character == this) else { return Flow::RunOriginal };
    // Its queue has gone (a death): nothing to hold.
    if !pending(this, aims[at].last_wait()) {
        aims.remove(at);
        release(this);
        return Flow::RunOriginal;
    }
    let aim = &mut aims[at];
    if aim.shot || aim.animation.is_none() || this.animation().animation().get() != aim.animation {
        return Flow::RunOriginal;
    }
    // An attack under way: its waits, showing its target, end by its hit.
    if !aim.held {
        let kind = aim.unit.action().get().map_or(0, |action| action.kind().get());
        let left = (aim.hit - LEAD - aim.ran).max(0);
        if (kind == ACTION_WAIT_BEFORE_ATTACK || kind == ACTION_WAIT_SHOWING_TARGET) && aim.unit.action_wait().get() > left {
            aim.unit.action_wait().set(left);
        }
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

/// The enemies' turn has ended or the battle changed: no one winds up on.
pub fn clear() {
    ATTACKED.lock().unwrap().clear();
    for aim in AIMS.lock().unwrap().drain(..) {
        release(aim.character);
    }
}
