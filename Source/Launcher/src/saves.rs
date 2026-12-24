//! The Saves tab's list: the game's saves in `Saves/` (`Runtime/Settings.md`, "The launcher"), the quick
//! save on top and the load menu's slots newest first, each with its picture; Load starts the
//! game straight into one (`--load`, with the intro videos skipped).
//!
//! The game names its saves by slot only: slots 1 to 30 are the save menu's, 31 the quick save
//! (F5). The port keeps each in one archive (`3 - Lab.sav`; the crate `save_file`), which also
//! holds when and by which build it was saved (`N.sav.txt`, save_info.rs) and the screen as it
//! was (`N.wide.bmp`); a save of the original game's loose files (`N.sav`, `N.sav.dat`, `N.bmp`)
//! is listed too, until the game starts and packs it. The battle autosave (`battle.sav`, written
//! as a battle is entered) is left out: the game's load menu never shows it. A save without its
//! information shows how long ago its file was written.

use save_file::{Part, QUICK_SLOT, Stored};
use std::path::Path;
use std::time::SystemTime;

/// A save of the list.
pub struct Save {
    /// The save's name for `--load`: the slot's number.
    pub name: String,
    /// What the list calls it: "Slot 3", "Quick save".
    pub label: String,
    /// Where it lies: its archive, or the game's loose files.
    pub stored: Stored,
    /// When it was written (its archive, or its `.sav`).
    pub written: SystemTime,
    /// The name typed for it (empty for the quick save, whose name is the game's own text) and
    /// its chapter, from the save's first two lines.
    pub typed: String,
    pub chapter: String,
    /// From its `N.sav.txt`: when it was saved (local time), the build that wrote it and its
    /// commit and version; empty without one (no version in saves written before it was noted).
    pub saved: String,
    pub built: String,
    pub commit: String,
    pub version: String,
}

impl Save {
    /// The file it is kept in (its archive, or its `.sav`), which also names its picture.
    pub fn file(&self) -> &Path {
        self.stored.path()
    }

    /// Its picture as a BMP file's bytes: the screen as it was saved (`N.wide.bmp`, the game's
    /// size, wider in widescreen), or for a save from before the port kept that, the load
    /// menu's (`N.bmp`, 213×160). It may have neither.
    pub fn picture(&self) -> Option<Vec<u8>> {
        [Part::Screen, Part::Picture].into_iter().find_map(|part| self.stored.read(part).ok().flatten())
    }
}

/// Deletes `save`'s files (its archive, or the loose files it has).
pub fn delete(save: &Save) -> Result<(), String> {
    for file in save.stored.files() {
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", file.display())),
            _ => {}
        }
    }
    Ok(())
}

/// The saves in `folder`: the quick save, then the others newest first.
pub fn list(folder: &Path) -> Vec<Save> {
    let mut saves: Vec<Save> = save_file::list(folder)
        .into_iter()
        .filter_map(|(name, stored)| {
            let label = match name.parse::<u32>() {
                Ok(QUICK_SLOT) => "Quick save".to_string(),
                Ok(n) if (1..QUICK_SLOT).contains(&n) => format!("Slot {n}"),
                _ => return None,
            };
            let written = stored.written().ok()?;
            let info = String::from_utf8(stored.read(Part::Info).ok().flatten().unwrap_or_default()).unwrap_or_default();
            let field = |key: &str| info.lines().find_map(|l| l.strip_prefix(key)).map(|v| v.trim().to_string()).unwrap_or_default();
            let (typed, chapter) = save_file::header(&stored.read(Part::Save).ok().flatten().unwrap_or_default());
            Some(Save {
                // The quick save's name is the game's own text for it ("quick save" in the
                // release's language), not the player's: the list calls it Quick save alone.
                typed: if name == QUICK_SLOT.to_string() { String::new() } else { typed },
                name,
                label,
                stored,
                written,
                chapter,
                saved: field("saved "),
                built: field("built "),
                commit: field("commit "),
                version: field("port-version "),
            })
        })
        .collect();
    // The quick save first, as the port's load menu shows it on top, then the newest first.
    let quick = QUICK_SLOT.to_string();
    saves.sort_by(|a, b| (b.name == quick).cmp(&(a.name == quick)).then(b.written.cmp(&a.written)));
    saves
}

/// The newest of `saves`, which Continue loads: the one the game's own Continue takes, by when it
/// was written, the quick save included, the lowest slot on a tie.
pub fn newest(saves: &[Save]) -> Option<&Save> {
    let slot = |save: &Save| save.name.parse::<u32>().unwrap_or(u32::MAX);
    saves.iter().max_by(|a, b| a.written.cmp(&b.written).then(slot(b).cmp(&slot(a))))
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
        // A save's start as the game encodes it: "Łódź\r\n04_city\r\n" (Windows-1250).
        let plain = b"\xa3\xf3d\x9f\r\n04_city\r\n[04_city_tenement]\r\n";
        let encoded: Vec<u8> = plain.iter().enumerate().map(|(i, b)| b ^ (i as u8).wrapping_mul(0x65)).collect();
        let ago = |seconds: u64| SystemTime::now() - Duration::from_secs(seconds);
        // Slot 2 in an archive, the quick save and slot 4 as the original's loose files.
        let mut two = save_file::Archive::default();
        two.set("2", Part::Save, encoded.clone());
        two.set("2", Part::Picture, b"small".to_vec());
        two.set("2", Part::Screen, b"wide".to_vec());
        two.write(&folder.join("2 - Łódź.sav"), ago(10)).unwrap();
        for name in ["31.sav", "31.bmp", "4.sav", "4.sav.dat", "battle.sav", "40.sav"] {
            std::fs::write(folder.join(name), b"").unwrap();
        }
        let set = |name: &str, ago: u64| {
            let file = std::fs::File::options().write(true).open(folder.join(name)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
        };
        set("31.sav", 30);
        set("4.sav", 20);
        set("battle.sav", 5);
        let saves = list(&folder);
        let labels: Vec<&str> = saves.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["Quick save", "Slot 2", "Slot 4"]);
        assert_eq!((saves[1].name.as_str(), saves[1].file()), ("2", folder.join("2 - Łódź.sav").as_path()));
        // Continue takes the newest, not the first listed, and nothing without saves.
        assert_eq!(newest(&saves).map(|s| s.name.as_str()), Some("2"));
        assert!(newest(&[]).is_none());
        // The wide picture when there is one, else the load menu's.
        assert_eq!((saves[0].picture(), saves[1].picture(), saves[2].picture()), (Some(Vec::new()), Some(b"wide".to_vec()), None));
        assert_eq!((saves[1].typed.as_str(), saves[1].chapter.as_str()), ("Łódź", "04_city"));
        two.set("2", Part::Info, b"# comment\nsaved 2026-12-05 21-30-19\nbuilt 2026-12-05 21-29-52\ncommit e9c52c0d00\nport-version 0.1\n".to_vec());
        two.write(&folder.join("2 - Łódź.sav"), ago(10)).unwrap();
        let slot = &list(&folder)[1];
        assert_eq!((slot.saved.as_str(), slot.built.as_str(), slot.commit.as_str(), slot.version.as_str()), ("2026-12-05 21-30-19", "2026-12-05 21-29-52", "e9c52c0d00", "0.1"));
        // Deleting takes every file of the save and leaves the others.
        let saves = list(&folder);
        delete(&saves[1]).unwrap();
        delete(&saves[2]).unwrap();
        let mut left: Vec<String> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["31.bmp", "31.sav", "40.sav", "battle.sav"]);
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
