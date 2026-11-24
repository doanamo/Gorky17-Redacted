//! console.rs: the game's developer console opens with F11 or the ` ~ key, without the rest of
//! the developer mode (the user asked for it).
//!
//! **The original:** `console_keys_update` (`f_00417d20`, from `screen_update` every tick) runs
//! only while the debug flag 0x54c466 is set, which only the command-line switch `anch760722`
//! does (`game_init` `f_0040fa10`). Then game key 0x0b (F11) or 0x60 (` ~) opens and closes the
//! console; while it is open it takes the typed keys (Enter runs a command or sets a tuning
//! variable) and the screen's own update does not run (`DATAMINE.md`, "The developer console").
//! The same flag also arms the developer keys (single letters, F5-F7, - and =, a game log
//! file), which would fire by accident in normal play, so the flag itself stays off.
//!
//! **The hook** (`replace` on `console_keys_update`): sets the flag only while the original
//! runs, then puts it back. `--original-console` turns it off (no console, as in the original).

use crate::call_guest;
use crate::cpu::{Cpu, rd8, wr8};
use std::sync::atomic::{AtomicBool, Ordering};

/// `console_keys_update` (fastcall, this = the console in ecx, no stack arguments).
pub const CONSOLE_KEYS_UPDATE: u32 = 0x0041_7d20;
/// The game's debug flag (the switch anch760722).
const DEBUG_FLAG: u32 = 0x0054_c466;

/// Set while our call to the original runs, so the hook lets it through.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Hook on `console_keys_update`: runs the original with the debug flag set.
pub fn keys_update(c: &mut Cpu) -> bool {
    if RUNNING.load(Ordering::Relaxed) || crate::state().original_console {
        return false;
    }
    let this = c.ecx;
    let saved = rd8(DEBUG_FLAG);
    wr8(DEBUG_FLAG, 1);
    RUNNING.store(true, Ordering::Relaxed);
    c.ecx = this;
    call_guest(c, CONSOLE_KEYS_UPDATE, &[]);
    RUNNING.store(false, Ordering::Relaxed);
    wr8(DEBUG_FLAG, saved);
    c.esp += 4; // pops the return address; the function has no stack arguments
    true
}
