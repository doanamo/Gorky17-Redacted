//! Where the launcher finds things and how it starts the game. The launcher runs from the
//! project's folders: the program it starts is the `Game` beside it (`Build/`, where
//! Build.sh puts both), the root is the folder holding `Saves/` and `Replays/` (the
//! project's), and the game runs from the root, as `RunGame.sh` starts it (the runtime takes the
//! current folder as its root when no exe is given).

use settings::release;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The project's root: the current folder when it is the project's (it has `RunGame.sh`), else
/// the parent of the launcher's own folder (`Build/..`), else the current folder.
pub fn root() -> PathBuf {
    let current = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if current.join("RunGame.sh").exists() {
        return current;
    }
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent()?.parent().map(Path::to_path_buf));
    beside.filter(|p| p.join("RunGame.sh").exists()).unwrap_or(current)
}

/// The game's program: `Game` beside the launcher.
pub fn program() -> PathBuf {
    let name = format!("Game{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(&name))).unwrap_or_else(|| PathBuf::from(name))
}

/// The game program's build, from `Build.txt` beside it (Source/Build.sh writes it): when it
/// was built, from which commit and the port's version ("2026-12-05 18-00-46", "ec91529b5e",
/// "0.1"; the version empty in a Build.txt written before it was noted).
pub fn build(program: &Path) -> Option<(String, String, String)> {
    let text = std::fs::read_to_string(program.with_file_name("Build.txt")).ok()?;
    let field = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)).map(str::trim).filter(|v| !v.is_empty());
    Some((field("built ")?.to_string(), field("commit ")?.to_string(), field("port-version ").unwrap_or_default().to_string()))
}

/// The commit line the launcher shows for a build: "Commit ec91529b5e v0.1" (no version when
/// none was noted).
pub fn commit_label(commit: &str, version: &str) -> String {
    if version.is_empty() { format!("Commit {commit}") } else { format!("Commit {commit} v{version}") }
}

/// A folder setting's value as the runtime takes it: from the root, or a full path; an empty
/// path while none is chosen.
pub fn folder(root: &Path, value: &str) -> PathBuf {
    if value.is_empty() { PathBuf::new() } else { root.join(value) }
}

/// Whether `folder` holds the game: its `gorky17.exe` (no more is checked; releases differ by
/// store and language). Ok: a note for the player, with the game's language; Err: what is wrong.
pub fn check_game(folder: &Path) -> Result<String, String> {
    if folder.as_os_str().is_empty() {
        return Err("Choose the installed game's folder (Browse…), or extract the game from GOG's installer.".into());
    }
    if !folder.is_dir() {
        return Err(format!("Choose the game's folder: {} is not a folder.", folder.display()));
    }
    if !folder.join("gorky17.exe").is_file() {
        return Err(format!("No gorky17.exe in {}: choose the folder of the installed game.", folder.display()));
    }
    Ok(match release::language(folder) {
        Some(code) => format!("Found {} game in {}", release::language_name(&code), folder.display()),
        None => format!("Found game of unknown language in {}", folder.display()),
    })
}

/// Whether `folder` holds GOG's soundtrack: at least one `.mp3` (the runtime takes GOG's names
/// and players' own, soundtrack.rs; the game plays its own music for any it lacks).
pub fn check_soundtrack(folder: &Path) -> Result<String, String> {
    if folder.as_os_str().is_empty() {
        return Err("No soundtrack folder chosen: the game plays its own music. Choose GOG's soundtrack (Browse…) to hear it instead.".into());
    }
    let Ok(files) = std::fs::read_dir(folder) else {
        return Err(format!("Choose the soundtrack's folder: {} is not a folder. Without it the game plays its own music.", folder.display()));
    };
    let count = files.flatten().filter(|f| f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3"))).count();
    match count {
        0 => Err(format!("No music files (.mp3) in {}. Without them the game plays its own music.", folder.display())),
        n => Ok(format!("Found {n} music files in {}", folder.display())),
    }
}

/// Opens `folder` in the system's file manager (Finder, Explorer, the desktop's own on Linux).
pub fn open_folder(folder: &Path) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    Command::new(program).arg(folder).spawn().map(|_| ()).map_err(|e| format!("Cannot open {}: {e}", folder.display()))
}

/// Starts the game from `root`, in full screen or a window, with `options` (a save to load).
pub fn start(program: &Path, root: &Path, fullscreen: bool, options: &[&str]) -> Result<(), String> {
    if !program.exists() {
        return Err(format!("{} is missing: build the game first (Source/Build.sh)", program.display()));
    }
    let mut command = Command::new(program);
    command.current_dir(root).args(options);
    // The window remembers whether it was in full screen (Registry.ini); the launcher's choice
    // goes there, or on the command line before the game has written the file.
    if !set_fullscreen(root, fullscreen) && fullscreen {
        command.arg("--fullscreen");
    }
    spawn_logged(command, program, &root.join("Saves/Logs"))
}

/// Starts `command` with its output (stdout and stderr: every `gorky17:` line, a panic's message,
/// a guest fault's) written to `Game.txt` in `logs`, the last run's kept as `Game-previous.txt`,
/// and a last line saying how the game ended (its exit code or signal), so a game that stops
/// leaves its reason behind even when the launcher has no terminal or has closed. Without the
/// folder the output goes where the launcher's does.
pub fn spawn_logged(mut command: Command, program: &Path, logs: &Path) -> Result<(), String> {
    let path = logs.join("Game.txt");
    let log = std::fs::create_dir_all(logs).ok().and_then(|_| {
        if path.exists() {
            let _ = std::fs::rename(&path, logs.join("Game-previous.txt"));
        }
        std::fs::File::create(&path).ok()
    });
    if let Some(out) = log.as_ref().and_then(|l| l.try_clone().ok()) {
        command.stdout(out);
    }
    if let Some(err) = log.as_ref().and_then(|l| l.try_clone().ok()) {
        command.stderr(err);
    }
    let mut child = command.spawn().map_err(|e| format!("{}: {e}", program.display()))?;
    // The waiting thread ends with the game; it doesn't keep the launcher open (the launcher
    // closing ends it, and the game goes on).
    std::thread::spawn(move || {
        let ended = match child.wait() {
            Ok(status) => ended_text(status),
            Err(e) => format!("cannot wait for the game: {e}"),
        };
        if let Some(mut log) = log {
            use std::io::Write;
            // One write for the whole line: `writeln!` on the unbuffered file writes its parts
            // one by one, and a reader could see the line without its end.
            let _ = log.write_all(format!("launcher: the game ended: {ended}\n").as_bytes());
        }
    });
    Ok(())
}

/// How a game process ended, for its log: its exit code, or the signal that stopped it.
pub fn ended_text(status: std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return format!("signal {signal}");
        }
    }
    status.code().map_or_else(|| status.to_string(), |c| format!("exit code {c}"))
}

/// The game's `Saves/Registry.ini`, where the window's state is (the runtime's platform/registry.rs).
fn registry(root: &Path) -> PathBuf {
    root.join("Saves/Registry.ini")
}

/// Whether the last run ended in full screen (`[Window]`'s `fullscreen = 1`).
pub fn fullscreen(root: &Path) -> bool {
    std::fs::read_to_string(registry(root)).is_ok_and(|text| value(&text, "Window", "fullscreen").is_some_and(|(_, v)| v == "1"))
}

/// The volume the game plays its effects at, 0 to 1: its options' `mvolume` (a number, or one as
/// text), 0 with `sound` off; full before the game has written them.
pub fn effects_volume(root: &Path) -> f32 {
    std::fs::read_to_string(registry(root)).map_or(1.0, |text| volume(&text))
}

fn volume(text: &str) -> f32 {
    let option = |name: &str| value(text, "Game", name)?.1.trim_matches('"').parse::<f32>().ok();
    if option("sound") == Some(0.0) { 0.0 } else { option("mvolume").map_or(1.0, |v| (v / 100.0).clamp(0.0, 1.0)) }
}

/// The line `wanted` of the section `section`: (its index, its value).
fn value(text: &str, section: &str, wanted: &str) -> Option<(usize, String)> {
    let mut inside = false;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line.trim_matches(['[', ']']) == section;
        } else if inside && let Some((name, value)) = line.split_once('=') {
            if name.trim() == wanted {
                return Some((i, value.trim().to_string()));
            }
        }
    }
    None
}

/// Writes the window's full screen state into Registry.ini, changing only its line; false when
/// the file or the line isn't there yet.
fn set_fullscreen(root: &Path, on: bool) -> bool {
    let path = registry(root);
    let Ok(text) = std::fs::read_to_string(&path) else { return false };
    let Some((index, value)) = value(&text, "Window", "fullscreen") else { return false };
    let wanted = if on { "1" } else { "0" };
    if value == wanted {
        return true;
    }
    let mut lines: Vec<&str> = text.lines().collect();
    let line = format!("fullscreen = {wanted}");
    lines[index] = &line;
    let mut out = lines.join("\n");
    out.push('\n');
    std::fs::write(&path, out).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_the_folders() {
        let folder = std::env::temp_dir().join(format!("launcher-folders-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert!(check_game(&folder.join("missing")).is_err() && check_game(&folder).is_err());
        assert!(check_soundtrack(&folder).is_err());
        assert!(check_game(&super::folder(Path::new("/root"), "")).is_err() && check_soundtrack(&super::folder(Path::new("/root"), "")).is_err());
        assert_eq!(super::folder(Path::new("/root"), "Game"), Path::new("/root/Game"));
        std::fs::write(folder.join("gorky17.exe"), b"").unwrap();
        std::fs::write(folder.join("01 Start Menu Theme.MP3"), b"").unwrap();
        let (game, music) = (check_game(&folder), check_soundtrack(&folder));
        std::fs::write(folder.join(release::GOG_INFO), b"{\"languages\": [\"pl-PL\"]}").unwrap();
        let polish = check_game(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(game.unwrap().starts_with("Found game of unknown language in "));
        assert!(polish.unwrap().starts_with("Found Polish game in "));
        assert!(music.unwrap().starts_with("Found 1 music files"));
    }

    #[test]
    fn labels_the_commit() {
        assert_eq!(commit_label("ec91529b5e", "0.1"), "Commit ec91529b5e v0.1");
        assert_eq!(commit_label("ec91529b5e", ""), "Commit ec91529b5e");
    }

    #[test]
    fn finds_the_window_line() {
        let text = "[Game]\nfullscreen = 0\n\n[Window]\n; a comment\nwidth = 1132\nfullscreen = 1\n";
        assert_eq!(value(text, "Window", "fullscreen"), Some((6, "1".into())));
        assert_eq!(value("[Window]\nwidth = 3\n", "Window", "fullscreen"), None);
    }

    #[test]
    fn reads_the_effects_volume() {
        assert_eq!(volume("[Game]\nsound = 1\nmvolume = \"40\"\n"), 0.4);
        assert_eq!(volume("[Game]\nmvolume = 70\n"), 0.7);
        assert_eq!(volume("[Game]\nsound = 0\nmvolume = 70\n"), 0.0);
        assert_eq!(volume("[Window]\nmvolume = 3\n"), 1.0);
    }

    #[cfg(unix)]
    #[test]
    fn logs_the_game_and_how_it_ended() {
        let logs = std::env::temp_dir().join(format!("launcher-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&logs);
        let run = |script: &str| {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script]);
            spawn_logged(command, Path::new("/bin/sh"), &logs).unwrap();
            // The waiting thread writes the last line once the process has ended.
            for _ in 0..500 {
                let text = std::fs::read_to_string(logs.join("Game.txt")).unwrap_or_default();
                if text.contains("launcher: the game ended") && text.ends_with('\n') {
                    return text;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("no end line in the log");
        };
        let first = run("echo out; echo err >&2; exit 101");
        let second = run("kill -SEGV $$");
        let previous = std::fs::read_to_string(logs.join("Game-previous.txt")).unwrap();
        std::fs::remove_dir_all(&logs).unwrap();
        assert_eq!(first, "out\nerr\nlauncher: the game ended: exit code 101\n");
        assert_eq!(previous, first);
        assert_eq!(second, "launcher: the game ended: signal 11\n");
    }
}
