//! Testing and looking into the game: studies that print or save what the running game does
//! (`studies`, `texture_study`, `pacing`), the frame rate overlay, item repairs for repros
//! (`save_repair`) and the `weaken` console command.

pub mod studies;
// Unsafe: Metal (objc2 bindings).
#[allow(unsafe_code)]
pub mod texture_study;
pub mod pacing;
// Unsafe: getrusage for the process's CPU time.
#[allow(unsafe_code)]
pub mod fps_overlay;
pub mod save_repair;
pub mod weaken;
