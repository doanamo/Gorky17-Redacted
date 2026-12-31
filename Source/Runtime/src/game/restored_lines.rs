//! Recorded lines the game leaves out of its cutscenes are heard again: five of them, in the
//! dialogue files (text) and voice.dat (speech) of the English and the Polish release.
//!
//! A cutscene is a scriptlet, a text file of commands which `start_scriptlet` opens by its name.
//! The runner reads the next line from it (`game_file_read_line`) when the last command is done,
//! and skips comments. `DIALOG_DISPLAY(n)` shows page n of the scene's dialogue and waits until it
//! is over. The left out pages have no such command, or one made a comment:
//! - `port-deska`, 6 and 7: Ovitz on the plank finds the shotgun, and screams as it breaks (the
//!   dialogue's own notes: "Ovitz finds a unknown item", then after the scream "ovitz falling
//!   down");
//! - `port-out bt`, 8: Dobrovsky, who has just run away, screams out of sight; Ovitz's next line
//!   ("Poor bastard…") answers it, and so does Sullivan's first in the laboratory ("We heard your
//!   screams?");
//! - `lab-bt_again`, 20 and 21: Dobrovsky's reason to be believed and Sullivan's answer, to which
//!   Ovitz's next line ("Yes. I almost believe you also.") belongs.
//!
//! So the runner gets the missing commands as lines of the file: `start_scriptlet`'s hook notes the
//! scene, and the hook on `game_file_read_line` (texts.rs) asks `next_command` before it reads and
//! tells `line_read` what it read. Each line given prints `gorky17: restored line: …`. Off:
//! `--no-restored-dialogue-lines`. Repro: `Source/Verify/Repro/ReproRestoredLines.sh`.

use bridge::canvas::GameFile;
use bridge::{Flow, GameStr};
use std::sync::Mutex;

/// Commands to add to a scene, each group after the file's line it follows (found once in it).
struct Scene {
    name: &'static str,
    additions: &'static [(&'static str, &'static [&'static str])],
}

const SCENES: [Scene; 3] = [
    Scene {
        name: "port-deska",
        additions: &[
            ("ANIMATION(\"Ovitz\",\"pickup_end\")", &["DIALOG_DISPLAY(6)"]),
            ("ANIMATION(\"Ovitz\",\"jo_hit\")", &["DIALOG_DISPLAY(7)"]),
        ],
    },
    Scene { name: "port-out bt", additions: &[("//DIALOG_DISPLAY(8)", &["DIALOG_DISPLAY(8)", "DELAY(30)"])] },
    Scene { name: "lab-bt_again", additions: &[("//DIALOG_DISPLAY(21)", &["DIALOG_DISPLAY(20)", "DIALOG_DISPLAY(21)"])] },
];

/// The scene that runs, if it gets lines, and the commands its file gives next.
struct Playing {
    scene: Option<&'static Scene>,
    next: Option<(GameFile, &'static [&'static str])>,
}

static PLAYING: Mutex<Playing> = Mutex::new(Playing { scene: None, next: None });

/// Hook on `start_scriptlet`, which ends the scene before: the one that starts.
pub fn scene_started(name: GameStr) -> Flow {
    let name = name.to_bytes().to_ascii_lowercase();
    let name = name.strip_suffix(b".scr").unwrap_or(&name);
    let on = crate::state().restored_dialogue_lines;
    let mut playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
    *playing = Playing { scene: SCENES.iter().find(|scene| on && scene.name.as_bytes() == name), next: None };
    Flow::RunOriginal
}

/// True while a scene that gets lines is the last one started.
pub fn playing() -> bool {
    PLAYING.lock().unwrap_or_else(|e| e.into_inner()).scene.is_some()
}

/// The command `file` gives instead of its next line, if it has one waiting.
pub fn next_command(file: GameFile) -> Option<&'static str> {
    let mut playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
    let (_, commands) = playing.next.filter(|&(of, _)| of == file)?;
    let (&command, rest) = commands.split_first()?;
    playing.next = (!rest.is_empty()).then_some((file, rest));
    let scene = playing.scene.map_or("", |scene| scene.name);
    eprintln!("gorky17: restored line: {scene}: {command}");
    Some(command)
}

/// `line` was read from `file`: the commands that follow it wait for the next read.
pub fn line_read(file: GameFile, line: &[u8]) {
    let mut playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(scene) = playing.scene else { return };
    if let Some(&(_, commands)) = scene.additions.iter().find(|(after, _)| after.as_bytes() == line.trim_ascii()) {
        playing.next = Some((file, commands));
    }
}
