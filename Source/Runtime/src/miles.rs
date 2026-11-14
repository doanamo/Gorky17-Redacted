//! Miles Sound System (MSS32.DLL): the game's sound library. **Until R4: no sound.**
//!
//! The game uses Miles' "quick" API only: 8 functions (Source/Runtime/RESULTS.md, "Miles Sound
//! System, until R4"). `f_0040fa10` starts it with `AIL_quick_startup(1, 0, 44100, 16, 2)`
//! (digital sound at 44.1 kHz, 16 bits, stereo; no MIDI) and keeps the result in its sound flag
//! 0x54c47c. When it fails, the game logs "Miles initialization failure" and loads no sounds:
//! `AIL_quick_load_mem` is only called while the flag is set, and every other function takes a
//! sound handle that only `AIL_quick_load_mem` gives.
//!
//! **Decided** (PROJECT.md, decision log 2026-11-14): until R4, `AIL_quick_startup` fails, so the
//! game runs silently on its own path. The other seven have no stand-in on purpose: if one is
//! ever called, the run stops with its name. R4 replaces this file with real sound.

use crate::cpu::{Cpu, stdcall_return};

/// Runs the MSS32.DLL function `name`. False if it isn't one of these.
pub fn call(c: &mut Cpu, name: &str) -> bool {
    match name {
        "MSS32.DLL!_AIL_quick_startup@20" => {
            // (digital, MIDI, rate, bits, channels): 0 = failed.
            eprintln!("gorky17: sound: Miles Sound System not available yet (R4): the game runs silently");
            stdcall_return(c, 5, 0);
            true
        }
        _ => false,
    }
}
