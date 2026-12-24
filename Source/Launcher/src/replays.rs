//! The battle replays in `Replays/` (the runtime's testing/battle_replay; Runtime/Testing.md, "Battle
//! replays"): listed newest first with their picture, and started at a turn as the replay's own
//! `RunReplay.sh` does through `Source/Verify/Repro/ReplayBattle.sh`, in Rust so that it runs
//! on any system: the replay is copied into a work folder of its own (the player's replay is only
//! read) and the game started at that turn with the replay's settings and saves of its own.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// One replay folder.
pub struct Replay {
    pub folder: PathBuf,
    /// The location or battle (`05__lab_generatorentrance`).
    pub level: String,
    /// When it was recorded, as `replay.txt` says (`2026-12-05 03-40-06`).
    pub recorded: String,
    /// The build that recorded it, as `replay.txt` says: when it was built and from which commit
    /// (empty in a replay recorded before builds were noted).
    pub built: String,
    pub commit: String,
    /// The port's version that recorded it (empty in a replay recorded before it was noted).
    pub version: String,
    /// Whether the battle began a new game (`--level` starts it).
    new_game: bool,
    /// The turn boundaries recorded, in play order.
    pub turns: Vec<Turn>,
    /// When `replay.txt` was last written: the newest first.
    written: SystemTime,
}

/// A turn boundary a replay can start at.
#[derive(Clone, PartialEq)]
pub struct Turn {
    /// Its point as the game's `--replay-from` takes it: `start`, `2h`, `1e`.
    pub point: String,
    /// For people: "Start", "Turn 2, heroes".
    pub label: String,
}

/// The replays in `folder`, newest first.
pub fn list(folder: &Path) -> Vec<Replay> {
    let mut out: Vec<Replay> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| read(&e.path())).collect();
    out.sort_by(|a, b| b.written.cmp(&a.written));
    out
}

/// The replay in `folder`, if it is one.
fn read(folder: &Path) -> Option<Replay> {
    let log = folder.join("replay.txt");
    let text = std::fs::read_to_string(&log).ok()?;
    let written = std::fs::metadata(&log).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
    let field = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)).map(|v| v.trim().trim_matches('"').to_string());
    let turns = text.lines().filter_map(|l| turn(l.strip_prefix("turn ")?)).collect();
    Some(Replay {
        folder: folder.to_path_buf(),
        level: field("level ")?,
        recorded: field("recorded ").unwrap_or_default(),
        built: field("built ").unwrap_or_default(),
        commit: field("commit ").unwrap_or_default(),
        version: field("port-version ").unwrap_or_default(),
        new_game: text.lines().any(|l| l.trim() == "entered new-game"),
        turns,
        written,
    })
}

/// A `turn` line's boundary: `start …`, `2 heroes …`, `1 enemies …`.
fn turn(line: &str) -> Option<Turn> {
    let mut words = line.split_whitespace();
    let first = words.next()?;
    if first == "start" {
        return Some(Turn { point: "start".into(), label: "Start".into() });
    }
    let n: u32 = first.parse().ok()?;
    let (code, side) = match words.next()? {
        "heroes" => ('h', "heroes"),
        "enemies" => ('e', "enemies"),
        _ => return None,
    };
    Some(Turn { point: format!("{n}{code}"), label: format!("Turn {n}, {side}") })
}

/// A replay's picture: width, height and RGBA pixels.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// How to go on from the turn.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    /// The turn's state is restored and the battle handed over at once.
    Play,
    /// The replay plays itself on from the turn to its end; a battle still going on is then yours.
    Watch,
}

/// The `picture.bmp` the game saved with the replay (the battle at a glance), as RGBA.
pub fn picture(replay: &Replay) -> Option<Picture> {
    bmp(&replay.folder.join("picture.bmp"))
}

/// A 24-bit BMP file (rows bottom-up or top-down: the replays' pictures, the saves'), as RGBA.
pub fn bmp(path: &Path) -> Option<Picture> {
    bmp_data(&std::fs::read(path).ok()?)
}

/// The same for a BMP file's bytes.
pub fn bmp_data(data: &[u8]) -> Option<Picture> {
    let u32_at = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    if data.get(..2)? != b"BM" || u16::from_le_bytes(data.get(28..30)?.try_into().ok()?) != 24 {
        return None;
    }
    let (start, width) = (u32_at(10)? as usize, u32_at(18)? as usize);
    let raw_height = u32_at(22)? as i32;
    let height = raw_height.unsigned_abs() as usize;
    let stride = (width * 3).div_ceil(4) * 4;
    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        let row = if raw_height > 0 { height - 1 - y } else { y };
        let line = data.get(start + row * stride..start + row * stride + width * 3)?;
        for p in line.chunks(3) {
            rgba.extend([p[2], p[1], p[0], 255]);
        }
    }
    Some(Picture { width, height, rgba })
}

/// Starts the game `program` at `turn` of `replay`, from the project's `root`, with the game's
/// files in `game`. The replay is copied into `Build/LauncherReplay` first (its game records
/// there too, as a replay of its own); dialogues move on by themselves and videos are skipped.
pub fn start(program: &Path, root: &Path, game: &Path, replay: &Replay, turn: &Turn, mode: Mode) -> Result<(), String> {
    let work = root.join("Build/LauncherReplay");
    let copy = work.join("Replay");
    if work.exists() {
        std::fs::remove_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    }
    copy_folder(&replay.folder, &copy).map_err(|e| format!("copying the replay: {e}"))?;
    std::fs::create_dir_all(work.join("Saves")).map_err(|e| e.to_string())?;
    let mut command = Command::new(program);
    command.current_dir(root).args(["--skip-videos", "--skip-dialogues"]);
    command.arg("--saves").arg(work.join("Saves")).arg("--replay").arg(&copy).arg("--settings").arg(copy.join("Settings.ini"));
    command.arg("--game-folder").arg(game);
    if replay.new_game {
        command.args(["--level", &replay.level]);
    }
    command.args(["--replay-from", &turn.point]);
    if mode == Mode::Play {
        command.args(["--replay-to", &turn.point]);
    }
    command.args(["--replay-then", "play"]);
    crate::game::spawn_logged(command, program, &work.join("Saves/Logs"))
}

/// Copies the folder `from` (files and folders in it) to `to`.
fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_replay() {
        let folder = std::env::temp_dir().join(format!("launcher-replay-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let text = "# Gorky 17 battle replay\nversion 1\nlevel 05__lab_generatorentrance\nentered new-game\nrecorded 2026-12-05 03-40-06\nbuilt 2026-12-05 03-30-00\ncommit 0123456789\nport-version 0.1\nturn start seed 0x1 snapshot turns/000-start.txt\nturn 1 heroes seed 0x1 snapshot x\nwalk sullivan 7 11\nturn 1 enemies seed 0x2 snapshot y\n";
        std::fs::write(folder.join("replay.txt"), text).unwrap();
        let replay = read(&folder).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!((replay.level.as_str(), replay.recorded.as_str(), replay.new_game), ("05__lab_generatorentrance", "2026-12-05 03-40-06", true));
        assert_eq!((replay.built.as_str(), replay.commit.as_str(), replay.version.as_str()), ("2026-12-05 03-30-00", "0123456789", "0.1"));
        let points: Vec<_> = replay.turns.iter().map(|t| t.point.as_str()).collect();
        assert_eq!(points, ["start", "1h", "1e"]);
        assert_eq!(replay.turns[2].label, "Turn 1, enemies");
    }
}
