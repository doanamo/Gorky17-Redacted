//! The Saves tab's list: the game's saves in `Saves/` (`RUNTIME.md`, "The launcher"), the quick
//! save on top and the load menu's slots newest first, each with its picture; Load starts the
//! game straight into one (`--load`, with the intro videos skipped).
//!
//! The game names its saves by slot only (`N.sav` and `N.sav.dat`, with the load menu's picture
//! `N.bmp`): slots 1 to 30 are the save menu's, 31 the quick save (F5). The battle autosave
//! (`battle.sav`, written as a battle is entered) is left out: the game's load menu never shows
//! it. A save is text, each byte XORed with its offset times 0x65 (the low 8 bits; the game's
//! save stream, f_00471e50); its first line is the name typed for it, its second the chapter
//! (`04_city`), as the load menu reads them. When and by which build it was saved the save
//! doesn't say: the game writes that into `N.sav.txt` beside it (save_info.rs). A save without
//! one (written by an older build) shows how long ago its file was written.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The quick save's slot (quick_save.rs).
const QUICK_SLOT: u32 = 31;

/// A save of the list.
pub struct Save {
    /// The save's name for `--load`: the slot's number.
    pub name: String,
    /// What the list calls it: "Slot 3", "Quick save".
    pub label: String,
    /// When it was written (its `.sav`).
    pub written: SystemTime,
    /// Its picture: the screen as it was saved (`N.wide.bmp`, the game's size, wider in
    /// widescreen), or for a save from before the port wrote that, the load menu's (`N.bmp`,
    /// 213×160). It may have neither.
    pub picture: PathBuf,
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
    /// The save's files: the save, its `.dat`, its pictures and its information.
    pub fn files(&self, folder: &Path) -> [PathBuf; 5] {
        let name = &self.name;
        [format!("{name}.sav"), format!("{name}.sav.dat"), format!("{name}.bmp"), format!("{name}.wide.bmp"), format!("{name}.sav.txt")].map(|f| folder.join(f))
    }
}

/// Deletes `save`'s files from `folder` (those it has).
pub fn delete(folder: &Path, save: &Save) -> Result<(), String> {
    for file in save.files(folder) {
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", file.display())),
            _ => {}
        }
    }
    Ok(())
}

/// The saves in `folder`: the quick save, then the others newest first.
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
                _ => return None,
            };
            let written = entry.metadata().and_then(|m| m.modified()).ok()?;
            let info = std::fs::read_to_string(folder.join(format!("{name}.sav.txt"))).unwrap_or_default();
            let field = |key: &str| info.lines().find_map(|l| l.strip_prefix(key)).map(|v| v.trim().to_string()).unwrap_or_default();
            let (typed, chapter) = header(&folder.join(&file));
            Some(Save {
                name: name.to_string(),
                label,
                written,
                picture: Some(folder.join(format!("{name}.wide.bmp"))).filter(|wide| wide.exists()).unwrap_or_else(|| folder.join(format!("{name}.bmp"))),
                // The quick save's name is the game's own text for it ("quick save" in the
                // release's language), not the player's: the list calls it Quick save alone.
                typed: if name == QUICK_SLOT.to_string() { String::new() } else { typed },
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

/// A save's first two lines, decoded: the name typed for it and its chapter (empty when the
/// file can't be read).
fn header(path: &Path) -> (String, String) {
    use std::io::Read;
    let mut start = [0u8; 256];
    let Ok(read) = std::fs::File::open(path).and_then(|mut f| f.read(&mut start)) else { return Default::default() };
    let text: Vec<u8> = start[..read].iter().enumerate().map(|(i, b)| b ^ (i as u8).wrapping_mul(0x65)).collect();
    let mut lines = text.split(|&b| b == b'\n').map(|l| windows_1250(l.strip_suffix(b"\r").unwrap_or(l)).trim().to_string());
    (lines.next().unwrap_or_default(), lines.next().unwrap_or_default())
}

/// Text in Windows-1250, the code page of the game's Polish release and its fonts (other
/// releases' letters beyond ASCII may show wrong).
fn windows_1250(bytes: &[u8]) -> String {
    const HIGH: &str = "€?‚?„…†‡?‰Š‹ŚŤŽŹ?‘’“”•–—?™š›śťžź\u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
    bytes.iter().map(|&b| if b < 0x80 { b as char } else { HIGH.chars().nth(b as usize - 0x80).unwrap_or('?') }).collect()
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
        for name in ["2.sav", "31.sav", "battle.sav", "replay.sav", "40.sav", "2.sav.dat", "2.bmp", "2.wide.bmp", "31.bmp"] {
            std::fs::write(folder.join(name), b"").unwrap();
        }
        // A save's start as the game encodes it: "Łódź\r\n04_city\r\n" (Windows-1250).
        let plain = b"\xa3\xf3d\x9f\r\n04_city\r\n[04_city_tenement]\r\n";
        let encoded: Vec<u8> = plain.iter().enumerate().map(|(i, b)| b ^ (i as u8).wrapping_mul(0x65)).collect();
        std::fs::write(folder.join("2.sav"), &encoded).unwrap();
        let set = |name: &str, ago: u64| {
            let file = std::fs::File::options().write(true).open(folder.join(name)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
        };
        set("2.sav", 10);
        set("31.sav", 30);
        set("battle.sav", 20);
        let saves = list(&folder);
        let labels: Vec<&str> = saves.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["Quick save", "Slot 2"]);
        assert_eq!(saves[1].name, "2");
        // The wide picture when there is one, else the load menu's.
        assert_eq!((saves[0].picture.clone(), saves[1].picture.clone()), (folder.join("31.bmp"), folder.join("2.wide.bmp")));
        assert_eq!((saves[1].typed.as_str(), saves[1].chapter.as_str()), ("Łódź", "04_city"));
        std::fs::write(folder.join("31.sav.txt"), "# comment\nsaved 2026-12-05 21-30-19\nbuilt 2026-12-05 21-29-52\ncommit e9c52c0d00\nport-version 0.1\n").unwrap();
        let quick = &list(&folder)[0];
        assert_eq!((quick.label.as_str(), quick.typed.as_str(), quick.saved.as_str(), quick.built.as_str(), quick.commit.as_str(), quick.version.as_str()), ("Quick save", "", "2026-12-05 21-30-19", "2026-12-05 21-29-52", "e9c52c0d00", "0.1"));
        // Deleting takes every file of the save and leaves the others.
        delete(&folder, &list(&folder)[1]).unwrap();
        let mut left: Vec<String> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["31.bmp", "31.sav", "31.sav.txt", "40.sav", "battle.sav", "replay.sav"]);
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
