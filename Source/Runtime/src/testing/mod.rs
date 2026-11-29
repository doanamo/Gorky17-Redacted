//! Testing and looking into the game: studies that print or save what the running game does
//! (`studies`, `texture_study`, `pacing`), the frame rate overlay, item repairs for repros
//! (`save_repair`), battle replays (`battle_replay`) and the `weaken` and `hurt` console
//! commands.

pub mod studies;
// Unsafe: Metal (objc2 bindings).
#[allow(unsafe_code)]
pub mod texture_study;
pub mod pacing;
// Unsafe: getrusage for the process's CPU time.
#[allow(unsafe_code)]
pub mod fps_overlay;
pub mod save_repair;
pub mod battle_replay;
pub mod weaken;
pub mod hurt;
