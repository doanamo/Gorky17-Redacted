//! health_repair.rs: puts back the health of characters whose health a save carries raised by
//! the enemies' extra health (`enemy_health.rs`) of builds that also scaled characters who were
//! not enemies.
//!
//! **What those builds did:** every character the party has met is one object for the whole
//! game, carried from location to location with its health and in every battle's object list
//! (Kozov, BT and Slavsky in the museum, not in the party), and saved with it. Those builds
//! scaled every fighter not in the party, so such a character's health grew by the factor in
//! every battle (BT: 100 to 670 after seven), and an ally who joins afterwards (Hutchens, scaled
//! in the factory entrance's battle) joined with the raised health.
//!
//! **The repair:** those builds multiplied by 1.3 and rounded up to tens (`enemy_health::scaled`),
//! so a raised maximum lies on the chain its file's `max_hp` makes (`bt.hro`: 100, 130, 170, 230,
//! 300, 390, 510, 670). A character from a `.hro` file (`WorldObject::as_hero`) whose maximum is
//! on its file value's chain, above the start, gets the file value back, and its health in
//! proportion (rounded up, never above the maximum). Experience tells nothing here: characters
//! who travelled with the party for a while (BT, Slavsky) have some, and levelling does not raise
//! the maximum (a party in the museum with thousands of points each is at its files' values).
//! A maximum off the chain (raised some other way) is left as it is.
//! The files are read once, the `.hro` entries of every location's `other.dat` (an archive: the
//! file count at the start, then from byte 32 one entry of 128 bytes per file: offset, size,
//! time, name), Saves/ before Game/ as the game reads them (`Files::host_path`).
//!
//! **When:** the location's first tick after a level is made (`level_init`) and after a save has
//! loaded (`load_game` replaced: the flag is set once it returns; a tick runs while it loads,
//! when the save's objects are not all there yet), before `enemy_health.rs` scales a battle. Prints `gorky17: health repair: NAME A/MAX -> B/MAX`.

use std::io::{Read, Seek, SeekFrom};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// A level was made or a save loaded since the last tick: its characters are not checked yet.
static PENDING: AtomicBool = AtomicBool::new(false);

/// The factor those builds scaled by (`--enemy-health`'s default).
const RAISE: f32 = 1.3;

/// The size of an archive's header and of each of its entries.
const HEADER: u64 = 32;
const ENTRY: usize = 128;

/// Entry hook on `level_init` and `load_game`: check the characters on the next tick.
pub fn check_next_tick() {
    PENDING.store(true, Ordering::Relaxed);
}

/// In the location's tick, before `enemy_health::tick`.
pub fn tick() {
    if PENDING.swap(false, Ordering::Relaxed) {
        repair();
    }
}

fn repair() {
    let maxima = file_maxima();
    for object in bridge::world::objects(10_000) {
        if !object.is_fighter() {
            continue;
        }
        if object.as_hero().is_none() {
            continue;
        }
        let (Some(character), Some(name)) = (object.as_character(), object.name()) else { continue };
        let Some(&(_, file_max)) = maxima.iter().find(|(file, _)| name.eq_ignore_ascii_case(file.as_bytes())) else { continue };
        let (Some(health), Some(max)) = (character.health().get_checked(), character.max_health().get_checked()) else { continue };
        let (old_health, old_max) = (health.get(), max.get());
        if !raised_from(old_max, file_max) {
            continue;
        }
        let new_health = in_proportion(old_health, old_max, file_max);
        health.set(new_health);
        max.set(file_max);
        eprintln!("gorky17: health repair: {} {old_health}/{old_max} -> {new_health}/{file_max}", object.name_text());
    }
}

/// Whether `max` is `file_max` scaled one or more times the way those builds scaled.
fn raised_from(max: i32, file_max: i32) -> bool {
    let mut value = file_max;
    while value > 0 && value < max {
        value = super::enemy_health::scaled(value, RAISE);
        if value == max {
            return true;
        }
    }
    false
}

/// Health `health` of `max` as health of `new_max`, rounded up, from 0 to `new_max`.
fn in_proportion(health: i32, max: i32, new_max: i32) -> i32 {
    if health <= 0 || max <= 0 {
        return 0;
    }
    let scaled = (health as i64 * new_max as i64 + max as i64 - 1) / max as i64;
    (scaled as i32).clamp(1, new_max)
}

/// The `max_hp` of every `.hro` file that sets its own (lowercase name without `.hro`), read once.
fn file_maxima() -> &'static [(String, i32)] {
    static MAXIMA: OnceLock<Vec<(String, i32)>> = OnceLock::new();
    MAXIMA.get_or_init(|| {
        let files = &crate::state().files;
        let mut maxima = Vec::new();
        for location in files.folder_names("dat") {
            let Some(path) = files.host_path(&format!("dat\\{location}\\other.dat")) else { continue };
            let Ok(mut archive) = std::fs::File::open(&path) else { continue };
            for (name, text) in hro_files(&mut archive).unwrap_or_default() {
                if let Some(max) = script_number(&text, "max_hp") {
                    maxima.push((name, max));
                }
            }
        }
        maxima
    })
}

/// The `.hro` files in an `other.dat` archive: (lowercase name without folder or `.hro`, text).
fn hro_files(archive: &mut (impl Read + Seek)) -> std::io::Result<Vec<(String, String)>> {
    let mut count = [0u8; 4];
    archive.read_exact(&mut count)?;
    let count = u32::from_le_bytes(count) as usize;
    let mut entries = vec![0u8; count.min(10_000) * ENTRY];
    archive.seek(SeekFrom::Start(HEADER))?;
    archive.read_exact(&mut entries)?;
    let mut found = Vec::new();
    for entry in entries.chunks_exact(ENTRY) {
        let field = |at: usize| u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]);
        let (offset, size) = (field(0), field(4));
        let name_bytes = &entry[16..];
        let name = String::from_utf8_lossy(&name_bytes[..name_bytes.iter().position(|&b| b == 0).unwrap_or(name_bytes.len())]).to_lowercase();
        let Some(stem) = name.rsplit(['\\', '/']).next().and_then(|n| n.strip_suffix(".hro")) else { continue };
        if size == 0 || size > 1 << 20 {
            continue;
        }
        let mut text = vec![0u8; size as usize];
        archive.seek(SeekFrom::Start(offset as u64))?;
        archive.read_exact(&mut text)?;
        found.push((stem.to_string(), String::from_utf8_lossy(&text).into_owned()));
    }
    Ok(found)
}

/// The whole number a script sets `variable` to first (`max_hp = 100;`), if any.
fn script_number(text: &str, variable: &str) -> Option<i32> {
    let mut rest = text;
    while let Some(at) = rest.find(variable) {
        let before = rest[..at].chars().next_back();
        let after = rest[at + variable.len()..].trim_start();
        rest = &rest[at + variable.len()..];
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let Some(value) = after.strip_prefix('=') else { continue };
        let value = value.trim_start();
        let digits = value.find(|c: char| !c.is_ascii_digit()).unwrap_or(value.len());
        if let Ok(n) = value[..digits].parse() {
            return Some(n);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_script_number() {
        let text = "#include Fighter.s\n    hp = 100;\n    max_hp = 100;\n";
        assert_eq!(script_number(text, "max_hp"), Some(100));
        assert_eq!(script_number(text, "hp"), Some(100));
        assert_eq!(script_number("old_max_hp = 5; max_hp=95;", "max_hp"), Some(95));
        assert_eq!(script_number("#include ft_c_lamare.ss", "max_hp"), None);
    }

    #[test]
    fn finds_hro_files_in_an_archive() {
        let files = [("gamestart\\Ovitz.hro", "max_hp = 150;"), ("bt.wpn", "max_hp = 1;"), ("bt.hro", "max_hp = 100;")];
        let mut data = vec![0u8; HEADER as usize + ENTRY * files.len()];
        data[0..4].copy_from_slice(&(files.len() as u32).to_le_bytes());
        for (i, (name, text)) in files.iter().enumerate() {
            let entry = HEADER as usize + ENTRY * i;
            let offset = data.len() as u32;
            data[entry..entry + 4].copy_from_slice(&offset.to_le_bytes());
            data[entry + 4..entry + 8].copy_from_slice(&(text.len() as u32).to_le_bytes());
            data[entry + 16..entry + 16 + name.len()].copy_from_slice(name.as_bytes());
            data.extend_from_slice(text.as_bytes());
        }
        let found = hro_files(&mut std::io::Cursor::new(data)).unwrap();
        assert_eq!(found, [("ovitz".to_string(), "max_hp = 150;".to_string()), ("bt".to_string(), "max_hp = 100;".to_string())]);
    }

    #[test]
    fn only_a_scaled_maximum_is_raised() {
        assert!(raised_from(670, 100));
        assert!(raised_from(390, 95));
        assert!(raised_from(260, 150));
        assert!(raised_from(130, 100));
        assert!(!raised_from(100, 100));
        assert!(!raised_from(140, 100));
        assert!(!raised_from(90, 100));
    }

    #[test]
    fn health_in_proportion() {
        assert_eq!(in_proportion(490, 670, 100), 74);
        assert_eq!(in_proportion(670, 670, 100), 100);
        assert_eq!(in_proportion(1, 670, 100), 1);
        assert_eq!(in_proportion(0, 670, 100), 0);
    }
}
