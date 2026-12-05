//! record.rs: writes the battle being fought as a replay folder (RUNTIME.md, "Battle replays"):
//! `replay.txt` (the header, each turn's line, the actions), `base/` (the state at the battle's
//! start, one file per kind of object), `turns/NNN-side.txt` (each turn's snapshot, as what
//! differs from the base: snapshot.rs), `start.sav` and `start.sav.dat` (the game's own
//! `battle.sav`, saved as the battle was entered), `picture.bmp` (the first frame shown in the
//! first heroes' turn once the location has faded in), `Settings.ini` (every setting in force)
//! and `RunReplay.sh` (starts the game at a turn the player picks, to play on from there or
//! watch the replay play on to its end).
//!
//! Every line is written and flushed at once, and each snapshot is written whole (a temporary
//! file renamed), so a replay is complete up to the moment the game stopped, even after a crash.
//! The newest replays are kept (the `keep-replays` setting, 0 for all, the new one counted);
//! older ones are deleted when a new one starts, before anything is written into it, except one
//! written to in the last hour. Several games can record into one folder at once (`claim`).

use super::format::{word, Action, Line, Point, Side};
use super::snapshot;
use bridge::heroes::Hero;
use bridge::items::Item;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A replay written to within this long is never pruned: another game may be recording it.
const RECENT: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// The replay being written.
struct Recorder {
    dir: PathBuf,
    file: File,
    /// The party's items as last noted: name to (owner, place, count, deleted).
    items: BTreeMap<String, ItemState>,
    /// Each hero's hand and armour as last noted.
    holding: BTreeMap<String, (Option<String>, Option<String>)>,
    /// The state at the battle's start (`base/`), which every turn file is a delta of.
    base: Option<snapshot::Snapshot>,
    /// `picture.bmp` is written (at the first heroes' turn).
    pictured: bool,
}

/// The battle's picture in a replay folder: the first frame shown in the first heroes' turn once
/// the location has faded in, at the game's size (640×480, wider in widescreen), to tell the
/// battle at a glance.
const PICTURE: &str = "picture.bmp";

#[derive(Clone, PartialEq)]
struct ItemState {
    owner: String,
    place: u32,
    count: Option<u32>,
    deleted: bool,
}

static RECORDER: Mutex<Option<Recorder>> = Mutex::new(None);

/// The folder of the replay being written, if any.
pub fn current_dir() -> Option<PathBuf> {
    RECORDER.lock().unwrap().as_ref().map(|r| r.dir.clone())
}

/// The folder of the replay being written, without waiting for the recorder (a crash report).
pub fn crash_dir() -> Option<PathBuf> {
    RECORDER.try_lock().ok()?.as_ref().map(|r| r.dir.clone())
}

/// Starts a replay of the battle `level` that just started; `saved`: the game saved
/// `battle.sav` as it was entered (else it began as a new game, `--level`).
pub fn begin(level: &str, saved: bool) {
    let Some(config) = super::config() else { return };
    let date = crate::platform::clock::mac_local_time();
    let text = |d: &crate::platform::clock::Date| format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", d.year, d.month, d.day, d.hour, d.minute, d.second);
    let stamp = text(&date);
    // The build: when it was built and from which commit (Build.txt beside the program, written
    // by BuildGame.sh).
    let info = std::env::current_exe().ok().and_then(|e| std::fs::read_to_string(e.with_file_name("Build.txt")).ok()).unwrap_or_default();
    let field = |key: &str| {
        info.lines().find_map(|l| l.strip_prefix(key)).map(str::trim).filter(|v| !v.is_empty()).unwrap_or("unknown").to_string()
    };
    let (built, commit) = (field("built "), field("commit "));
    let minute = format!("{:04}-{:02}-{:02}_{:02}-{:02}", date.year, date.month, date.day, date.hour, date.minute);
    let made = claim(&config.folder, &minute, &mut random_tag).and_then(|dir| {
        std::fs::create_dir(dir.join("turns"))?;
        std::fs::create_dir(dir.join(snapshot::BASE_DIR))?;
        Ok(dir)
    });
    let dir = match made {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("gorky17: replay: cannot make a replay folder in {}: {e}", config.folder.display());
            return;
        }
    };
    prune(&config.folder, config.keep, RECENT);
    let mut entered = if saved { "save" } else { "new-game" };
    if saved {
        let copied = ["sav", "sav.dat"].iter().all(|ext| {
            crate::state().files.host_path(&format!("SaveGame\\battle.{ext}")).is_some_and(|from| std::fs::copy(from, dir.join(format!("start.{ext}"))).is_ok())
        });
        if !copied {
            eprintln!("gorky17: replay: no battle.sav to copy; the replay starts as a new game");
            entered = "new-game";
        }
    }
    let _ = std::fs::write(dir.join("Settings.ini"), crate::effective_settings());
    write_play_script(&dir, &crate::port_folder());
    let Ok(file) = File::create(dir.join("replay.txt")) else {
        eprintln!("gorky17: replay: cannot write {}", dir.join("replay.txt").display());
        return;
    };
    eprintln!("gorky17: replay: recording {}", dir.display());
    *RECORDER.lock().unwrap() = Some(Recorder { dir, file, items: BTreeMap::new(), holding: BTreeMap::new(), base: None, pictured: false });
    write("# Gorky 17 battle replay (RUNTIME.md, \"Battle replays\"; Source/Verify/Repro/ReplayBattle.sh plays it)");
    for (key, value) in [("version", "1".to_string()), ("level", word(level)), ("entered", entered.into()), ("recorded", stamp), ("built", built), ("commit", commit)] {
        write(&Line::Header(key.into(), value).to_string());
    }
}

/// Makes a new replay folder in `folder` named `<minute>_<tag>` (`2026-11-30_10-39_K3F9X2AB`),
/// with a new tag while the name is taken. Several games may record into one folder at once (a
/// worktree's build shares the main checkout's `Replays/`): creating the folder is the claim,
/// which the system grants to exactly one of them, so two battles never share a folder.
fn claim(folder: &Path, minute: &str, tag: &mut dyn FnMut() -> String) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let mut tries = 0;
    loop {
        let dir = folder.join(format!("{minute}_{}", tag()));
        tries += 1;
        match std::fs::create_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < 100 => {}
            made => return made.map(|_| dir),
        }
    }
}

/// Eight random characters (A-Z, 0-9) for a replay folder's name, from the system's randomness
/// (each `RandomState` has keys of its own), never the game's `rand`.
fn random_tag() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    hasher.write_u32(std::process::id());
    let mut bits = hasher.finish();
    (0..8)
        .map(|_| {
            let c = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"[(bits % 36) as usize];
            bits /= 36;
            c as char
        })
        .collect()
}

/// The replay's script that starts the game at a turn the player picks and hands the battle over
/// (`run_replay.sh`).
const RUN_SCRIPT: &str = "RunReplay.sh";

/// Writes `RunReplay.sh` into the replay folder `dir`; `checkout`: the folder holding the recording
/// program's game, whose `ReplayBattle.sh` the script runs while it is there.
fn write_play_script(dir: &Path, checkout: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let text = include_str!("run_replay.sh").replace("__RECORDED_BY__", &shell_quoted(&checkout.to_string_lossy()));
    let path = dir.join(RUN_SCRIPT);
    if let Err(e) = std::fs::write(&path, text).and_then(|_| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))) {
        eprintln!("gorky17: replay: cannot write {}: {e}", path.display());
    }
}

/// `text` as one word for the shell, in single quotes.
fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// When a replay folder was last written: its own time (made, files added) or its log's.
fn last_written(dir: &Path) -> Option<std::time::SystemTime> {
    let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    time(dir).into_iter().chain(time(&dir.join("replay.txt"))).max()
}

/// Deletes the oldest replays beyond `keep` (folders named by their date; 0 keeps all), except
/// those written within `recent`: another game may still be recording one.
fn prune(folder: &Path, keep: usize, recent: std::time::Duration) {
    if keep == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().chars().take(4).all(|c| c.is_ascii_digit())))
        .collect();
    dirs.sort();
    let extra = dirs.len().saturating_sub(keep);
    for old in &dirs[..extra] {
        let in_use = last_written(old).and_then(|t| t.elapsed().ok()).is_none_or(|age| age < recent);
        if !in_use {
            let _ = std::fs::remove_dir_all(old);
        }
    }
}

/// Appends a line and flushes it.
fn write(line: &str) {
    if let Some(r) = RECORDER.lock().unwrap().as_mut() {
        let _ = writeln!(r.file, "{line}");
        let _ = r.file.flush();
    }
}

/// A line for reading only (the enemies' plans, hits), indented.
pub fn info(text: &str) {
    write(&format!("  {text}"));
}

/// A turn boundary: its snapshot file and its line; the item state noted afresh (a restore may
/// have changed it).
pub fn turn(point: Point) {
    let Some(dir) = current_dir() else { return };
    // The Mac's clock, not the game's (reading those moves the virtual clock): the cost for the log.
    let started = std::time::Instant::now();
    let now = snapshot::capture(point);
    let seed = bridge::crt::RAND_SEED.get();
    // The first snapshot (the battle's start) is the base, written whole; every turn file is
    // what differs from it. No game code runs while the recorder is held.
    let text = {
        let mut recorder = RECORDER.lock().unwrap();
        let Some(r) = recorder.as_mut() else { return };
        let base = r.base.get_or_insert_with(|| {
            for (file, text) in now.base_files() {
                write_whole(&dir.join(snapshot::BASE_DIR).join(file), &text);
            }
            now.clone()
        });
        snapshot::delta(base, &now).text(&format!("turn {point}, what differs from the battle's start (base/)"), Some(base))
    };
    write_whole(&dir.join(point.file()), &text);
    let picture = point.side == Side::Heroes && RECORDER.lock().unwrap().as_mut().is_some_and(|r| !std::mem::replace(&mut r.pictured, true));
    if picture {
        write_picture(&dir);
    }
    let (items, holding) = (party_items(), party_holding());
    if let Some(r) = RECORDER.lock().unwrap().as_mut() {
        r.items = items;
        r.holding = holding;
    }
    write(&Line::Turn { point, seed }.to_string());
    let took = started.elapsed();
    eprintln!("gorky17: replay: turn {point} (frame {}; turn file {} bytes in {:.1} ms)", crate::state().ddraw.frames, text.len(), took.as_secs_f64() * 1000.0);
}

/// The replay's `picture.bmp`: the next frame shown, as the window shows it (ddraw.rs saves it
/// when it is flipped onto the screen).
fn write_picture(dir: &Path) {
    crate::platform::ddraw::save_next_frame(dir.join(PICTURE));
}

/// Writes a file whole: a temporary file renamed, so a crash never leaves half of it.
fn write_whole(path: &Path, text: &str) {
    let temporary = path.with_extension("tmp");
    if std::fs::write(&temporary, text).and_then(|_| std::fs::rename(&temporary, path)).is_err() {
        eprintln!("gorky17: replay: cannot write {}", path.display());
    }
}

/// An action, with the seed before it.
pub fn action(action: Action, seed: Option<u32>) {
    write(&Line::Act { action, seed }.to_string());
}

/// The battle's end; the replay is finished.
pub fn over(how: &str) {
    write(&Line::Over(how.into()).to_string());
    if let Some(r) = RECORDER.lock().unwrap().take() {
        eprintln!("gorky17: replay: saved {}", r.dir.display());
    }
}

/// The heroes of the party.
fn party() -> Vec<Hero> {
    super::party()
}

fn item_state(item: Item) -> ItemState {
    ItemState {
        owner: item.owner().get_checked().map(|o| o.to_string_lossy()).unwrap_or_default(),
        place: item.place().get().map_or(0, |p| p.get()),
        count: item.count().get_checked().map(|c| c.get()),
        deleted: item.deleted().get() != 0,
    }
}

/// The items owned by the party's heroes, by name.
fn party_items() -> BTreeMap<String, ItemState> {
    let names: Vec<String> = party().iter().map(|h| h.name_text().to_lowercase()).collect();
    super::whole_objects()
        .filter_map(|o| o.as_item())
        .filter_map(|item| {
            let state = item_state(item);
            names.contains(&state.owner.to_lowercase()).then(|| (item.object().name_text(), state))
        })
        .collect()
}

/// Each hero's hand and armour, by the hero's name.
fn party_holding() -> BTreeMap<String, (Option<String>, Option<String>)> {
    let name = |i: Option<Item>| i.filter(|i| i.object().has_class()).map(|i| i.object().name_text());
    party().into_iter().map(|h| (h.object().name_text(), (name(h.hand().get_checked()), name(h.armour().get_checked())))).collect()
}

/// Notes the changes to the party's items since the last note, as item lines (giving, the
/// inventory screen, using up): called before each action and at each turn's end.
pub fn items_changed() {
    if RECORDER.lock().unwrap().is_none() || !super::tracker().in_battle {
        return;
    }
    let (items, holding) = (party_items(), party_holding());
    // Items that left the party (given away, removed) keep their last line's object: read again.
    let gone: Vec<String> = RECORDER.lock().unwrap().as_ref().map_or_else(Vec::new, |r| r.items.keys().filter(|k| !items.contains_key(*k)).cloned().collect());
    let mut lines = Vec::new();
    {
        let guard = RECORDER.lock().unwrap();
        let Some(r) = guard.as_ref() else { return };
        for (name, state) in &items {
            if r.items.get(name) != Some(state) {
                lines.push(Action::Item { name: name.clone(), owner: state.owner.clone(), place: state.place, count: state.count, deleted: state.deleted });
            }
        }
        for name in &gone {
            let old = &r.items[name];
            lines.push(Action::Item { name: name.clone(), owner: old.owner.clone(), place: old.place, count: old.count, deleted: true });
        }
        for (hero, (hand, armour)) in &holding {
            let old = r.holding.get(hero);
            if old.map(|o| &o.0) != Some(hand) {
                lines.push(Action::Hand { hero: hero.clone(), item: hand.clone() });
            }
            if old.map(|o| &o.1) != Some(armour) {
                lines.push(Action::Armour { hero: hero.clone(), item: armour.clone() });
            }
        }
    }
    // An item no longer owned by the party: its real state, if it still exists (given to
    // someone outside the party, or deleted).
    let lines: Vec<Action> = lines
        .into_iter()
        .map(|a| match a {
            Action::Item { name, deleted: true, .. } if gone.contains(&name) => {
                match super::whole_objects().find(|o| o.name_text() == name).and_then(|o| o.as_item()) {
                    Some(item) => {
                        let s = item_state(item);
                        Action::Item { name, owner: s.owner, place: s.place, count: s.count, deleted: s.deleted }
                    }
                    None => Action::Item { name, owner: String::new(), place: 0, count: None, deleted: true },
                }
            }
            other => other,
        })
        .collect();
    if let Some(r) = RECORDER.lock().unwrap().as_mut() {
        r.items = items;
        r.holding = holding;
    }
    for line in lines {
        action(line, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// An empty folder of the test's own in the system's temporary folder.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gorky17-replay-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn games_claiming_in_one_minute_get_folders_of_their_own() {
        let folder = scratch("claim");
        let claims: Vec<_> = (0..8)
            .map(|_| {
                let folder = folder.clone();
                std::thread::spawn(move || claim(&folder, "2026-11-30_10-39", &mut random_tag).unwrap())
            })
            .collect();
        let mut dirs: Vec<String> = claims.into_iter().map(|t| t.join().unwrap().file_name().unwrap().to_string_lossy().into_owned()).collect();
        dirs.sort();
        dirs.dedup();
        assert_eq!(dirs.len(), 8);
        for dir in &dirs {
            let tag = dir.strip_prefix("2026-11-30_10-39_").unwrap();
            assert!(tag.len() == 8 && tag.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()), "{dir}");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_taken_name_is_tried_again_with_a_new_tag() {
        let folder = scratch("retry");
        std::fs::create_dir(folder.join("2026-11-30_10-39_AAAAAAAA")).unwrap();
        let mut tags = ["AAAAAAAA", "AAAAAAAA", "BBBBBBBB"].into_iter().map(String::from);
        let dir = claim(&folder, "2026-11-30_10-39", &mut || tags.next().unwrap()).unwrap();
        assert_eq!(dir.file_name().unwrap(), "2026-11-30_10-39_BBBBBBBB");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn run_replay_lists_the_turns_in_order_and_starts_the_one_picked_to_play_or_watch() {
        let folder = scratch("play's");
        let checkout = folder.join("it's checkout");
        let stub = checkout.join("Source/Verify/Repro/ReplayBattle.sh");
        std::fs::create_dir_all(stub.parent().unwrap()).unwrap();
        std::fs::write(&stub, "#!/bin/bash\nprintf '<%s>' \"$@\"\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let dir = folder.join("Replays/2026-12-02_16-28_AAAAAAAA");
        std::fs::create_dir_all(dir.join("turns")).unwrap();
        std::fs::write(dir.join("replay.txt"), "version 1\nlevel 04__city_crossing\n").unwrap();
        for name in ["000-start", "001-enemies", "001-heroes", "002-heroes", "010-heroes", "009-enemies"] {
            std::fs::write(dir.join(format!("turns/{name}.txt")), "").unwrap();
        }
        std::fs::write(dir.join("turns/002-enemies.txt.tmp"), "").unwrap();
        write_play_script(&dir, &checkout);
        let run = |args: &[&str], input: &str| {
            let mut child = std::process::Command::new(dir.join(RUN_SCRIPT))
                .args(args)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
            let out = child.wait_with_output().unwrap();
            (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
        };
        let replay = dir.to_string_lossy();
        // The list: start, then each turn's heroes before its enemies; a wrong pick asks again,
        // and a pick may be written out or in capitals.
        // Then play (Enter, p) stops at the turn; watch (w) plays on to the replay's end.
        let (out, _) = run(&[], "0\n2 enemies\n1E\n\n");
        assert!(out.starts_with("Battle 04__city_crossing"), "{out}");
        let listed: Vec<&str> = out.lines().filter(|l| l.contains(" - ")).collect();
        assert_eq!(listed, ["start - battle start", "1h - 1 hero turn", "1e - 1 enemy turn", "2h - 2 hero turn", "9e - 9 enemy turn", "10h - 10 hero turn", "p - play on from there yourself", "w - watch the replay play on to its end (then play on, if the battle goes on)"]);
        assert_eq!(out.matches("no turn").count(), 2, "{out}");
        assert!(out.ends_with(&format!("<{replay}><--from><1e><--to><1e><--then><play><--skip-dialogues>")), "{out}");
        let (out, _) = run(&[], "9 enemies\nP\n");
        assert!(out.ends_with(&format!("<{replay}><--from><9e><--to><9e><--then><play><--skip-dialogues>")), "{out}");
        let (out, _) = run(&[], "start\nx\n W \n");
        assert_eq!(out.matches(": p or w").count(), 1, "{out}");
        assert!(out.ends_with(&format!("<{replay}><--from><start><--then><play><--skip-dialogues>")), "{out}");
        let (out, _) = run(&["last heroes", "--fullscreen"], "");
        assert_eq!(out, format!("<{replay}><--from><last heroes><--to><last heroes><--then><play><--skip-dialogues><--fullscreen>"));
        let (out, _) = run(&["2h", "watch", "--fullscreen"], "");
        assert_eq!(out, format!("<{replay}><--from><2h><--then><play><--skip-dialogues><--fullscreen>"));
        let (out, _) = run(&["2h", "play"], "");
        assert_eq!(out, format!("<{replay}><--from><2h><--to><2h><--then><play><--skip-dialogues>"));
        let (out, _) = run(&[], "");
        assert!(!out.contains('<'), "no pick, no game: {out}");
        let (out, _) = run(&[], "1h\n");
        assert!(!out.contains('<'), "no way to go on, no game: {out}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn pruning_spares_replays_written_lately() {
        let folder = scratch("prune");
        for name in ["2026-01-01 a", "2026-01-02 b", "2026-01-03 c", "notes"] {
            std::fs::create_dir(folder.join(name)).unwrap();
        }
        let left = || {
            let mut names: Vec<String> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names.join(",")
        };
        prune(&folder, 1, Duration::from_secs(3600));
        assert_eq!(left(), "2026-01-01 a,2026-01-02 b,2026-01-03 c,notes");
        prune(&folder, 0, Duration::ZERO);
        assert_eq!(left(), "2026-01-01 a,2026-01-02 b,2026-01-03 c,notes", "0 keeps every replay");
        prune(&folder, 1, Duration::ZERO);
        assert_eq!(left(), "2026-01-03 c,notes");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
