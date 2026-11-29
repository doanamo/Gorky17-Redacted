//! turn_speed.rs: characters turn round faster in a battle.
//!
//! **The original** (`RUNTIME.md`, "Turning"): a character turns at its script's rotSpeed, a
//! fixed angle each tick (0.1 or 0.18 radians in the hotel entrance's battle), so a half turn
//! takes 0.6 to 1 s. A turn on the spot (action 0x12) is queued before every attack,
//! among others; the walk (0x11) also turns toward each next square as it goes. Both step the
//! angle through `character_turn_step` (f_00424d30) once a tick.
//!
//! **The hook** (`replace` on `character_turn_step`): while a battle runs, the character's turn
//! speed is scaled to the share for the one call of the original, then put back, so the step
//! (and its snap to the target once within a step) works as it does, only with a larger step.
//! The model's turning animation is the game's. `--turn-speed
//! PERCENT` sets the share (default 150), `--original-enemy-pauses` (the switch of the battle's
//! shorter waits) keeps the original speed. Each turn on the spot logs `turn speed: …`.

use bridge::Flow;
use bridge::battle::{self, ACTION_TURN};
use bridge::characters::{self, Character};
use std::sync::Mutex;

/// The character and target of the last turn on the spot logged.
static LOGGED: Mutex<Option<(Character, u32)>> = Mutex::new(None);

/// Hook on `character_turn_step`: one tick of the character's turn, faster in a battle.
pub fn step(this: Character) -> Flow<u32> {
    let share = crate::state().turn_speed;
    if share == 100 || battle::BATTLE_RUNNING.get() == 0 {
        return Flow::RunOriginal;
    }
    let speed = this.turn_speed().get();
    let faster = speed * share as f32 / 100.0;
    if this.action().get().is_some_and(|action| action.kind().get() == ACTION_TURN) {
        let turn = Some((this, this.turn_target().get().to_bits()));
        let mut logged = LOGGED.lock().unwrap();
        if *logged != turn {
            *logged = turn;
            eprintln!("gorky17: turn speed: {} -> {} radians a tick", speed.abs(), faster.abs());
        }
    }
    this.turn_speed().set(faster);
    let done = characters::character_turn_step::original(this);
    this.turn_speed().set(speed);
    Flow::Done(done)
}
