//! guard_stance.rs: a hero on guard crouches down and stands up with the model's own animations,
//! and a hit doesn't throw it from the crouch at once.
//!
//! **The original** (`Runtime/Motion.md`, "The guard's crouch"): `hero_defend` and
//! `hero_turn_reset` queue the animations "defend_start" and "defend_end", but no hero's script
//! registers a name for them, so the models' crouching down and standing up (`DOWN`, `UP`) never
//! play. The guard's loop is chosen twice in a row as it starts, which cuts its blend short: the
//! hero is crouched at once. A hit starts at once too, from the crouch to standing.
//!
//! **How:** where the game picks the next animation (`character_pick_animation`), a defending
//! hero that isn't crouched yet gets the way down first, one crouched but no longer defending
//! the way up, and either plays to its end unless the game plays something else (a walk, an
//! attack). The steps the battle waits for stay the game's. A hit from the crouch is blended in
//! over `HIT_BLEND` ticks (`play`), its sound still at once.
//!
//! Off: `--no-guard-transitions`.

use bridge::Flow;
use bridge::battle::{BATTLE_RUNNING, Unit};
use bridge::characters::{Character, GUARD_ANIMATIONS, character_play_animation};
use bridge::models::{Animation, AnimationPlayer, BLEND_INTO_NEW, Pose};

/// The clips of crouching down, of being crouched and of standing up: most heroes', then the
/// Medusa's (MacFadden's loop is the last frame of his way down).
const DOWN: [&[u8]; 2] = [b"def_start", b"def_down"];
const CROUCHED: [&[u8]; 2] = [b"def_loop", b"crouch_still"];
const UP: [&[u8]; 2] = [b"def_end", b"def_up"];

/// The ticks a hit takes to blend in from the crouch.
const HIT_BLEND: f32 = 5.0;

fn enabled() -> bool {
    crate::state().guard_transitions && BATTLE_RUNNING.get() != 0
}

fn is(animation: Option<Animation>, names: &[&[u8]]) -> bool {
    animation.is_some_and(|animation| {
        let name = animation.name().to_bytes();
        names.iter().any(|n| name.eq_ignore_ascii_case(n))
    })
}

/// Hook on `character_pick_animation`.
pub fn pick(this: Character) -> Flow<()> {
    if !enabled() || this.keeps_animation() {
        return Flow::RunOriginal;
    }
    let Some(unit) = Unit::of(this.object()) else { return Flow::RunOriginal };
    let guarding = unit.defending().get() != 0 && this.animation_names().get() == GUARD_ANIMATIONS;
    let player = this.animation();
    let playing = player.animation().get();
    let (way, done) = if guarding { (DOWN, is(playing, &CROUCHED)) } else { (UP, !is(playing, &CROUCHED) && !is(playing, &DOWN) && !is(playing, &UP)) };
    if done {
        return Flow::RunOriginal;
    }
    if is(playing, &way) {
        // On its way, or there: the game goes on with the loop or an idle animation.
        return if player.blending().get() == 0 { Flow::RunOriginal } else { Flow::Done(()) };
    }
    // A model without the clip goes straight on, as the original.
    if way.iter().any(|name| this.play_once(name)) { Flow::Done(()) } else { Flow::RunOriginal }
}

/// Hook on `character_play_animation`: what starts at once from the crouch (a hit) is blended in.
/// The first frame's sounds play now; the blend's end plays that frame again, silently.
pub fn play(this: Character, name: bridge::GameStr, backwards: u32, times: u32, silent: u32) -> Flow<()> {
    let from = this.animation().animation().get();
    let crouched = [CROUCHED, DOWN, UP].iter().any(|names| is(from, names));
    if !enabled() || !crouched || this.at_once().get() == 0 || silent != 0 || Unit::of(this.object()).is_none() {
        return Flow::RunOriginal;
    }
    let before: Vec<Option<Pose>> = parts(this).map(shown).collect();
    character_play_animation::original(this, name, backwards, times, silent);
    if this.animation().animation().get() == from {
        return Flow::Done(());
    }
    this.tick_animations();
    for (player, pose) in parts(this).zip(before) {
        let first = player.animation().get().and_then(|now| player.set().get()?.frame(now.first_frame().get()));
        if pose.is_none() || first.is_none() || backwards != 0 {
            continue;
        }
        player.from_pose().set(pose);
        player.next_pose().set(first);
        player.blend_start().set(0.0);
        player.blend_step().set(1.0 / HIT_BLEND);
        player.blending().set(BLEND_INTO_NEW);
        player.silent().set(SILENT_BLEND);
    }
    Flow::Done(())
}

/// The pose a player shows: in a blend the one last drawn, else its frame's.
fn shown(player: AnimationPlayer) -> Option<Pose> {
    if player.blending().get() == BLEND_INTO_NEW { player.pose().get() } else { player.set().get()?.frame(player.frame().get()) }
}

/// Before `character_update`: a hit that has blended in is no longer silent.
pub fn character_tick(this: Character) {
    if this.animation().silent().get() == SILENT_BLEND && this.animation().blending().get() != BLEND_INTO_NEW {
        parts(this).for_each(|player| player.silent().set(0));
    }
}

/// What this module silences an animation player with (the game sets 0 or 1).
const SILENT_BLEND: u32 = 2;

/// The animation players of the body and of its animated attachments.
fn parts(this: Character) -> impl Iterator<Item = AnimationPlayer> {
    let attachments = (0..4).map(move |i| this.attachment(i)).filter(|a| a.animated()).map(|a| a.animation());
    std::iter::once(this.animation()).chain(attachments)
}
