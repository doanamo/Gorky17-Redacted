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
//! tells `line_read` what it read. Ovitz's scream must not hold the scene as `DIALOG_DISPLAY` does:
//! he would hang in the air until it is over. It starts as the planks break, the scene goes on to
//! his short fall and fades out, and what is left of it is heard in the dark, before the battle. Each prints `gorky17: restored line: …`. Off:
//! `--no-restored-dialogue-lines`. Repro: `Source/Verify/Repro/ReproRestoredLines.sh`.

use bridge::canvas::GameFile;
use bridge::dialogue::{SCRIPTLET_DIALOGUE, dialogue_page_show, dialogue_page_visible};
use bridge::program::TICKS;
use bridge::{Flow, GameStr};
use std::sync::{Mutex, MutexGuard};

/// The game's ticks a second.
const TICKS_A_SECOND: f64 = 30.0;

/// What is added to a scene.
#[derive(Clone, Copy)]
enum Added {
    /// A command, given to the scene as a line of its file.
    Command(&'static str),
    /// A page of the dialogue shown while the scene goes on.
    Show(i32),
    /// The wait for the rest of that page's speech.
    Wait,
    /// The page hidden.
    Hide,
}
use Added::{Command, Hide, Show, Wait};

/// What a scene gets, each group after the file's line it follows (found once in it).
struct Scene {
    name: &'static str,
    additions: &'static [(&'static str, &'static [Added])],
}

const SCENES: [Scene; 3] = [
    Scene {
        name: "port-deska",
        additions: &[
            ("ANIMATION(\"Ovitz\",\"pickup_end\")", &[Command("DIALOG_DISPLAY(6)")]),
            ("IMPULSEOBJECT(\"deski1\")", &[Show(7)]),
            ("ACTOR_GOINDOWN(\"Ovitz\",-30,650)", &[Command("FADE_OUT"), Wait, Hide]),
            // As the game's own scenes do that fade out before a battle.
            ("LOADLEVEL(\"01__port_bulldozer2\")", &[Command("FADE_IN")]),
        ],
    },
    Scene { name: "port-out bt", additions: &[("//DIALOG_DISPLAY(8)", &[Command("DIALOG_DISPLAY(8)"), Command("DELAY(30)")])] },
    Scene { name: "lab-bt_again", additions: &[("//DIALOG_DISPLAY(21)", &[Command("DIALOG_DISPLAY(20)"), Command("DIALOG_DISPLAY(21)")])] },
];

/// The scene that runs, if it gets lines, what its file gives next, and the tick the page shown
/// meanwhile started at.
struct Playing {
    scene: Option<&'static Scene>,
    next: Option<(GameFile, &'static [Added])>,
    shown_at: u32,
}

static PLAYING: Mutex<Playing> = Mutex::new(Playing { scene: None, next: None, shown_at: 0 });

fn state() -> MutexGuard<'static, Playing> {
    PLAYING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hook on `start_scriptlet`, which ends the scene before: the one that starts.
pub fn scene_started(name: GameStr) -> Flow {
    let name = name.to_bytes().to_ascii_lowercase();
    let name = name.strip_suffix(b".scr").unwrap_or(&name);
    let on = crate::state().restored_dialogue_lines;
    *state() = Playing { scene: SCENES.iter().find(|scene| on && scene.name.as_bytes() == name), next: None, shown_at: 0 };
    Flow::RunOriginal
}

/// True while a scene that gets lines is the last one started.
pub fn playing() -> bool {
    state().scene.is_some()
}

/// What waits next for `file`, taken from the list.
fn take_next(file: GameFile) -> Option<(&'static str, Added)> {
    let mut playing = state();
    let (_, added) = playing.next.filter(|&(of, _)| of == file)?;
    let (&first, rest) = added.split_first()?;
    playing.next = (!rest.is_empty()).then_some((file, rest));
    Some((playing.scene?.name, first))
}

/// The command `file` gives instead of its next line, if one waits; what is no command is done on
/// the way. The game's functions run without the lock: they may read files.
pub fn next_command(file: GameFile) -> Option<String> {
    while let Some((scene, added)) = take_next(file) {
        match added {
            Command(command) => {
                eprintln!("gorky17: restored line: {scene}: {command}");
                return Some(command.to_string());
            }
            Show(page) => {
                dialogue_page_show(page);
                dialogue_page_visible(1);
                state().shown_at = TICKS.get();
                eprintln!("gorky17: restored line: {scene}: page {page} as the scene goes on, speech {:.1} s", SCRIPTLET_DIALOGUE.speech_seconds().get());
            }
            Wait => {
                let speech = (SCRIPTLET_DIALOGUE.speech_seconds().get() * TICKS_A_SECOND).ceil() as u32;
                let gone = TICKS.get().wrapping_sub(state().shown_at);
                eprintln!("gorky17: restored line: {scene}: {gone} of its {speech} ticks gone");
                if gone < speech {
                    return Some(format!("DELAY({})", speech - gone));
                }
            }
            Hide => dialogue_page_visible(0),
        }
    }
    None
}

/// `line` was read from `file`: what follows it waits for the next read.
pub fn line_read(file: GameFile, line: &[u8]) {
    let mut playing = state();
    let Some(scene) = playing.scene else { return };
    if let Some(&(_, added)) = scene.additions.iter().find(|(after, _)| after.as_bytes() == line.trim_ascii()) {
        playing.next = Some((file, added));
    }
}
