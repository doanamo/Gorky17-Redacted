//! Testing and looking into the game: studies that print or save what the running game does
//! (`studies`, `texture_study`, `depth_study`, `pacing`), the frame rate overlay, item repairs for repros
//! (`save_repair`), battle replays (`battle_replay`), the `weaken`, `hurt` and `control` console commands,
//! dialogues that move on by themselves (`dialogue_skip`), what input scripts can wait for
//! (`script_events`) and the light picture of background runs (`light_picture`).

pub mod studies;
// Unsafe: Metal (objc2 bindings).
#[allow(unsafe_code)]
pub mod texture_study;
// Unsafe: Metal (objc2 bindings).
#[allow(unsafe_code)]
pub mod depth_study;
pub mod pacing;
// Unsafe: getrusage for the process's CPU time.
#[allow(unsafe_code)]
pub mod fps_overlay;
pub mod save_repair;
pub mod battle_replay;
pub mod weaken;
pub mod hurt;
pub mod control;
pub mod dialogue_skip;
pub mod script_events;
pub mod light_picture;

/// The player's copy of the game, for the unit tests that read its files: the folder
/// TestRuntime.sh gives in GORKY_GAME_FOLDER (the one chosen in the launcher), else the project's
/// `Game/`.
#[cfg(test)]
pub fn game_folder() -> std::path::PathBuf {
    std::env::var_os("GORKY_GAME_FOLDER").map_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Game"), Into::into)
}
