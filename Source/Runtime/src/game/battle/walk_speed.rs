//! walk_speed.rs: characters can walk faster in a battle, and step quicker anywhere.
//!
//! A character moves by its walk's speed each tick (`Character::walk_speed`, set as its walking
//! animation starts) while the animation goes on by a frame. While it walks in a battle, the
//! speed is raised for the one call of its tick (`character_update`) and the animation gets as
//! many frames more, so the feet, the footsteps' sounds and stride.rs keep to the ground. The
//! frames of quicker steps (feet.rs) are added here too, in and out of battle.
//! turn_speed.rs turns a walking character as much faster: a walk ends however far its turn has
//! come, so with less time it would leave the character facing another way.
//!
//! Out of battle the original's speed stays: cutscenes are timed by it.
//! `--walk-speed PERCENT` sets the share of the original's speed (default 100, the original).

use bridge::battle::BATTLE_RUNNING;
use bridge::characters::Character;
use bridge::{Flow, program};
use std::sync::Mutex;

/// The walking characters: the tick of their last frame and what is due of the next one more.
static DUE: Mutex<Vec<(Character, u32, f32)>> = Mutex::new(Vec::new());

/// How many times the original's speed characters walk at now.
pub fn share() -> f32 {
    if BATTLE_RUNNING.get() == 0 { 1.0 } else { crate::state().walk_speed as f32 / 100.0 }
}

/// Around `character_update` (`update`: the hook's own part).
pub fn character_update(this: Character, update: impl FnOnce(Character) -> Flow) -> Flow {
    let share = share();
    let frames = share * crate::game::motion::stride::cadence(this);
    if frames == 1.0 || this.walk_playing().get() == 0 {
        return update(this);
    }
    for _ in 0..frames_more(this, program::TICKS.get(), frames - 1.0) {
        this.tick_animations();
    }
    let speed = this.walk_speed().get();
    let raised = speed * share;
    this.walk_speed().set(raised);
    if let Flow::RunOriginal = update(this) {
        bridge::characters::character_update::original(this);
    }
    // A walking animation started in this tick has set the speed anew.
    if this.walk_speed().get().to_bits() == raised.to_bits() {
        this.walk_speed().set(speed);
    }
    Flow::Done(())
}

/// How many frames more the character's animation gets on this tick, `more` a tick on average.
fn frames_more(this: Character, tick: u32, more: f32) -> u32 {
    let mut due = DUE.lock().unwrap();
    due.retain(|d| tick.wrapping_sub(d.1) <= 1);
    let last = due.iter().position(|d| d.0 == this).map_or(0.0, |at| due.swap_remove(at).2);
    let now = last + more;
    due.push((this, tick, now.fract()));
    now as u32
}
