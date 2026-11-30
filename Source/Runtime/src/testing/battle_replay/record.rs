//! record.rs: writes the battle being fought as a replay folder (RUNTIME.md, "Battle replays"):
//! `replay.txt` (the header, each turn's line, the actions), `base/` (the state at the battle's
//! start, one file per kind of object), `turns/NNN-side.txt` (each turn's snapshot, as what
//! differs from the base: snapshot.rs), `start.sav` and `start.sav.dat` (the game's own
//! `battle.sav`, saved as the battle was entered) and `Settings.ini` (every setting in force).
//!
//! Every line is written and flushed at once, and each snapshot is written whole (a temporary
//! file renamed), so a replay is complete up to the moment the game stopped, even after a crash.
//! The newest `KEEP` replays are kept; older ones are deleted when a new one starts.

use super::format::{word, Action, Line, Point};
use super::snapshot;
use bridge::heroes::Hero;
use bridge::items::Item;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// How many replays are kept in the folder.
const KEEP: usize = 30;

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
}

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

/// Starts a replay of the battle `level` that just started; `saved`: the game saved
/// `battle.sav` as it was entered (else it began as a new game, `--level`).
pub fn begin(level: &str, saved: bool) {
    let Some(config) = super::config() else { return };
    let date = crate::platform::clock::mac_local_time();
    let stamp = format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", date.year, date.month, date.day, date.hour, date.minute, date.second);
    let mut dir = config.folder.join(format!("{stamp} {level}"));
    for n in 2.. {
        if !dir.exists() {
            break;
        }
        dir = config.folder.join(format!("{stamp} {level} {n}"));
    }
    if let Err(e) = std::fs::create_dir_all(dir.join("turns")).and_then(|_| std::fs::create_dir_all(dir.join(snapshot::BASE_DIR))) {
        eprintln!("gorky17: replay: cannot make {}: {e}", dir.display());
        return;
    }
    prune(&config.folder);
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
    let Ok(file) = File::create(dir.join("replay.txt")) else {
        eprintln!("gorky17: replay: cannot write {}", dir.join("replay.txt").display());
        return;
    };
    eprintln!("gorky17: replay: recording {}", dir.display());
    *RECORDER.lock().unwrap() = Some(Recorder { dir, file, items: BTreeMap::new(), holding: BTreeMap::new(), base: None });
    write("# Gorky 17 battle replay (RUNTIME.md, \"Battle replays\"; Source/Verify/Repro/ReplayBattle.sh plays it)");
    for (key, value) in [("version", "1".to_string()), ("level", word(level)), ("entered", entered.into()), ("recorded", stamp)] {
        write(&Line::Header(key.into(), value).to_string());
    }
}

/// Deletes the oldest replays beyond `KEEP` (folders named by their date).
fn prune(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().chars().take(4).all(|c| c.is_ascii_digit())))
        .collect();
    dirs.sort();
    let extra = dirs.len().saturating_sub(KEEP);
    for old in &dirs[..extra] {
        let _ = std::fs::remove_dir_all(old);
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
    let (items, holding) = (party_items(), party_holding());
    if let Some(r) = RECORDER.lock().unwrap().as_mut() {
        r.items = items;
        r.holding = holding;
    }
    write(&Line::Turn { point, seed }.to_string());
    let took = started.elapsed();
    eprintln!("gorky17: replay: turn {point} (frame {}; turn file {} bytes in {:.1} ms)", crate::state().ddraw.frames, text.len(), took.as_secs_f64() * 1000.0);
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
