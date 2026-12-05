//! The Saves tab's list: the game's saves in `Saves/` (`RUNTIME.md`, "The launcher"), newest
//! first, each with its picture; Load starts the game straight into one (`--load`, with the intro
//! videos skipped).
//!
//! The game names its saves by slot only (`N.sav` and `N.sav.dat`, with the load menu's picture
//! `N.bmp`): slots 1 to 30 are the save menu's, 31 the quick save (F5), and `battle.sav` the
//! autosave the game writes as a battle is entered. The name the player typed is inside the
//! save's encoded data, so the list shows the slot and how long ago it was saved.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The quick save's slot (quick_save.rs).
const QUICK_SLOT: u32 = 31;

/// A save of the list.
pub struct Save {
    /// The save's name for `--load`: the slot's number, or `battle`.
    pub name: String,
    /// What the list calls it: "Slot 3", "Quick save", "Battle autosave".
    pub label: String,
    /// When it was written (its `.sav`).
    pub written: SystemTime,
    /// Its picture (`N.bmp`, 213×160), when it has one.
    pub picture: PathBuf,
}

/// The saves in `folder`, newest first.
pub fn list(folder: &Path) -> Vec<Save> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut saves: Vec<Save> = entries
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name().to_string_lossy().into_owned();
            let name = file.strip_suffix(".sav")?;
            let label = match name.parse::<u32>() {
                Ok(QUICK_SLOT) => "Quick save".to_string(),
                Ok(n) if (1..QUICK_SLOT).contains(&n) => format!("Slot {n}"),
                _ if name == "battle" => "Battle autosave".to_string(),
                _ => return None,
            };
            let written = entry.metadata().and_then(|m| m.modified()).ok()?;
            Some(Save { name: name.to_string(), label, written, picture: folder.join(format!("{name}.bmp")) })
        })
        .collect();
    saves.sort_by(|a, b| b.written.cmp(&a.written));
    saves
}

/// How long ago `time` was, in words: "just now", "5 minutes ago", "3 hours ago", "2 days ago".
pub fn age(time: SystemTime, now: SystemTime) -> String {
    let seconds = now.duration_since(time).map_or(0, |d| d.as_secs());
    let (n, unit) = match seconds {
        0..60 => return "just now".to_string(),
        60..3600 => (seconds / 60, "minute"),
        3600..86400 => (seconds / 3600, "hour"),
        _ => (seconds / 86400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn lists_the_slots_newest_first() {
        let folder = std::env::temp_dir().join(format!("launcher_saves_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["2.sav", "31.sav", "battle.sav", "replay.sav", "40.sav", "2.sav.dat", "2.bmp"] {
            std::fs::write(folder.join(name), b"").unwrap();
        }
        let set = |name: &str, ago: u64| {
            let file = std::fs::File::options().write(true).open(folder.join(name)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
        };
        set("2.sav", 30);
        set("31.sav", 10);
        set("battle.sav", 20);
        let saves = list(&folder);
        let labels: Vec<&str> = saves.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["Quick save", "Battle autosave", "Slot 2"]);
        assert_eq!(saves[2].name, "2");
        assert_eq!(saves[2].picture, folder.join("2.bmp"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn says_how_long_ago() {
        let now = SystemTime::now();
        let ago = |s: u64| age(now - Duration::from_secs(s), now);
        assert_eq!(ago(5), "just now");
        assert_eq!(ago(60), "1 minute ago");
        assert_eq!(ago(7200), "2 hours ago");
        assert_eq!(ago(3 * 86400 + 5), "3 days ago");
    }
}
