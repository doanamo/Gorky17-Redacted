//! Gorky 17's saves as the port keeps them: one zip archive per save, shared by the runtime
//! (which shows the archive's files to the game as its loose ones, `platform/files.rs`) and the
//! launcher (its Saves tab).
//!
//! **The original game** keeps a save as loose files in its `SaveGame` folder, named after the
//! save: `N.sav` and `N.sav.dat` (the game's state; slots 1-30 are the save menu's) and the load
//! menu's picture `N.bmp`; the battle autosave is `battle.sav` and `battle.sav.dat` (no picture).
//! The port adds `N.wide.bmp` (the screen as it was saved) and `N.sav.txt` (when, and by which
//! build).
//!
//! **The port** keeps all of a save's files in one zip archive in `Saves/`, named after the save
//! and the name typed for it: `3 - Lab.sav`; the quick save (the port's slot 31) is `quick.sav`,
//! the battle autosave `battle.sav`. The archive holds the files under the game's own names, so
//! unpacked into the original game's `SaveGame` folder it is a save the original loads. An
//! archive is told from the game's own `.sav` by its first bytes (a zip's `PK\3\4`; the game's
//! save is text, which can't start so). Loose saves (the original's, or an older build's) are
//! packed as the game starts, their files moved to `Saves/Backup` (`convert_loose`); until then
//! both are read.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The quick save's slot (the runtime's quick_save.rs).
pub const QUICK_SLOT: u32 = 31;
/// The quick save's archive name without `.sav`: it has no number, as the battle autosave.
const QUICK_NAME: &str = "quick";
/// Where `convert_loose` moves the loose files it packed, inside the saves folder.
pub const BACKUP_FOLDER: &str = "Backup";
/// The longest name typed for a save that goes into its archive's name (in characters).
const NAME_LENGTH: usize = 60;

/// One of a save's files, by how its name ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    /// `N.sav`: the game's state, its first line the name typed for it.
    Save,
    /// `N.sav.dat`: more of the game's state.
    Data,
    /// `N.bmp`: the load menu's picture, 213×160.
    Picture,
    /// `N.wide.bmp`: the screen as it was saved, at the game's size (the port's).
    Screen,
    /// `N.sav.txt`: when and by which build it was saved (the port's).
    Info,
}

impl Part {
    pub const ALL: [Part; 5] = [Part::Save, Part::Data, Part::Picture, Part::Screen, Part::Info];

    pub fn suffix(self) -> &'static str {
        match self {
            Part::Save => ".sav",
            Part::Data => ".sav.dat",
            Part::Picture => ".bmp",
            Part::Screen => ".wide.bmp",
            Part::Info => ".sav.txt",
        }
    }

    /// The save and the part a file name gives, case ignored: `3.sav.dat` is ("3", Data). The
    /// longest ending wins: `3.wide.bmp` is 3's Screen, not the Picture of a save `3.wide`.
    pub fn split(file: &str) -> Option<(&str, Part)> {
        [Part::Screen, Part::Data, Part::Info, Part::Save, Part::Picture].into_iter().find_map(|part| {
            let cut = file.len().checked_sub(part.suffix().len()).filter(|&cut| cut > 0 && file.is_char_boundary(cut))?;
            file[cut..].eq_ignore_ascii_case(part.suffix()).then(|| (&file[..cut], part))
        })
    }
}

/// The save an archive's file name holds, as the game names it: `3 - Lab.sav` is "3",
/// `quick.sav` "31", `battle.sav` "battle". None for a name that is no `.sav`.
pub fn name_of(file: &str) -> Option<&str> {
    let (stem, Part::Save) = Part::split(file)? else { return None };
    if stem.eq_ignore_ascii_case(QUICK_NAME) {
        return Some("31");
    }
    Some(match stem.split_once(" - ") {
        Some((slot, _)) if !slot.is_empty() && slot.bytes().all(|b| b.is_ascii_digit()) => slot,
        _ => stem,
    })
}

/// The archive's file name for the save `name` (the game's: "3", "battle") with the game's
/// save `save`: a slot with the name typed for it (`3 - Lab.sav`, or `3.sav` without one), the
/// quick save `quick.sav`, any other the game's name (`battle.sav`).
pub fn archive_name(name: &str, save: &[u8]) -> String {
    match name.parse::<u32>() {
        Ok(QUICK_SLOT) => format!("{QUICK_NAME}.sav"),
        Ok(_) => match file_safe(&header(save).0) {
            typed if typed.is_empty() => format!("{name}.sav"),
            typed => format!("{name} - {typed}.sav"),
        },
        Err(_) => format!("{name}.sav"),
    }
}

/// `text` as part of a file name every system takes: no characters Windows forbids (`<>:"/\|?*`,
/// control characters: `_` instead), no dot or space at the end, at most NAME_LENGTH characters.
fn file_safe(text: &str) -> String {
    let safe: String = text.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).take(NAME_LENGTH).collect();
    safe.trim().trim_end_matches(['.', ' ']).to_string()
}

/// A save's first two lines, decoded: the name typed for it and its chapter (`04_city`), as the
/// load menu reads them. The game's save is text with each byte XORed with the low 8 bits of its
/// offset × 0x65 (its save stream, f_00471e50).
pub fn header(save: &[u8]) -> (String, String) {
    let text: Vec<u8> = save.iter().take(256).enumerate().map(|(i, b)| b ^ (i as u8).wrapping_mul(0x65)).collect();
    let mut lines = text.split(|&b| b == b'\n').map(|l| windows_1250(l.strip_suffix(b"\r").unwrap_or(l)).trim().to_string());
    (lines.next().unwrap_or_default(), lines.next().unwrap_or_default())
}

/// Text in Windows-1250, the code page of the game's Polish release and its fonts (other
/// releases' letters beyond ASCII may show wrong).
fn windows_1250(bytes: &[u8]) -> String {
    const HIGH: &str = "€?‚?„…†‡?‰Š‹ŚŤŽŹ?‘’“”•–—?™š›śťžź\u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
    bytes.iter().map(|&b| if b < 0x80 { b as char } else { HIGH.chars().nth(b as usize - 0x80).unwrap_or('?') }).collect()
}

/// Whether the file is an archive (else the game's own `.sav`).
pub fn is_archive(path: &Path) -> bool {
    use std::io::Read;
    let mut start = [0u8; 4];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut start)).is_ok() && (start == *b"PK\x03\x04" || start == *b"PK\x05\x06")
}

/// Where a save lies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stored {
    /// In one archive.
    Archive(PathBuf),
    /// As the game's loose files: the path of its `.sav`, the other files beside it.
    Loose(PathBuf),
}

impl Stored {
    /// The archive, or the loose `.sav`.
    pub fn path(&self) -> &Path {
        match self {
            Stored::Archive(path) | Stored::Loose(path) => path,
        }
    }

    /// When it was written: its archive's or its `.sav`'s time.
    pub fn written(&self) -> io::Result<SystemTime> {
        std::fs::metadata(self.path())?.modified()
    }

    /// The part's bytes; None when the save has no such part.
    pub fn read(&self, part: Part) -> io::Result<Option<Vec<u8>>> {
        match self {
            Stored::Archive(path) => Archive::read_part(path, part),
            Stored::Loose(save) => loose_part(save, part).map(std::fs::read).transpose(),
        }
    }

    /// The whole save as an archive: its own, or one of the loose files (under their names).
    pub fn load(&self) -> io::Result<Archive> {
        match self {
            Stored::Archive(path) => Archive::read(path),
            Stored::Loose(_) => {
                let files = self.files().into_iter().map(|file| Ok((file.file_name().unwrap_or_default().to_string_lossy().into_owned(), std::fs::read(&file)?)));
                Ok(Archive { files: files.collect::<io::Result<_>>()? })
            }
        }
    }

    /// Every file it takes: the archive, or the loose files it has.
    pub fn files(&self) -> Vec<PathBuf> {
        match self {
            Stored::Archive(path) => vec![path.clone()],
            Stored::Loose(save) => Part::ALL.into_iter().filter_map(|part| loose_part(save, part)).collect(),
        }
    }
}

/// The loose file of `part` beside the loose `.sav` `save`, if there is one.
fn loose_part(save: &Path, part: Part) -> Option<PathBuf> {
    let (name, Part::Save) = Part::split(save.file_name()?.to_str()?)? else { return None };
    find_file(save.parent()?, &format!("{name}{}", part.suffix()))
}

/// The file `name` in `folder`, case ignored.
fn find_file(folder: &Path, name: &str) -> Option<PathBuf> {
    let exact = folder.join(name);
    if exact.is_file() {
        return Some(exact);
    }
    std::fs::read_dir(folder).ok()?.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name)).map(|e| e.path()).filter(|p| p.is_file())
}

/// The saves in `folder`, by the game's name ("3", "battle", in the order of the names), and
/// where each lies. A name with both loose files and an archive is the loose save (the game
/// reads it); with several archives, the newest.
pub fn list(folder: &Path) -> Vec<(String, Stored)> {
    scan(folder, None)
}

/// The save `name` in `folder` (case ignored), as `list` picks it.
pub fn find(folder: &Path, name: &str) -> Option<Stored> {
    scan(folder, Some(name)).pop().map(|(_, stored)| stored)
}

/// `list`, or only the save `wanted`, opening only the files that may hold it.
fn scan(folder: &Path, wanted: Option<&str>) -> Vec<(String, Stored)> {
    let mut saves: Vec<(String, Stored, SystemTime)> = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let (Some(name), false) = (name_of(&file), file.starts_with('.')) else { continue };
        let Some((stem, _)) = Part::split(&file) else { continue };
        if wanted.is_some_and(|w| !w.eq_ignore_ascii_case(name) && !w.eq_ignore_ascii_case(stem)) {
            continue;
        }
        let path = entry.path();
        let Ok(time) = entry.metadata().and_then(|m| if m.is_file() { m.modified() } else { Err(io::ErrorKind::IsADirectory.into()) }) else { continue };
        let (name, stored) = if is_archive(&path) { (name, Stored::Archive(path)) } else { (stem, Stored::Loose(path)) };
        if wanted.is_some_and(|w| !w.eq_ignore_ascii_case(name)) {
            continue;
        }
        let rank = |s: &Stored, t: SystemTime| (matches!(s, Stored::Loose(_)), t);
        match saves.iter_mut().find(|s| s.0.eq_ignore_ascii_case(name)) {
            Some(s) if rank(&stored, time) > rank(&s.1, s.2) => *s = (name.to_string(), stored, time),
            Some(_) => {}
            None => saves.push((name.to_string(), stored, time)),
        }
    }
    saves.sort_by(|a, b| a.0.cmp(&b.0));
    saves.into_iter().map(|(name, stored, _)| (name, stored)).collect()
}

/// Packs each loose save in `folder` (the original game's, or one of an older build) into an
/// archive with its files' time, and moves the loose files to `Backup/` (`backup`), where the
/// original game can still take them. An archive of the same save that is newer stays, and the
/// loose files only move; one that is older moves to `Backup/` too. Returns what it did, a line
/// per save.
pub fn convert_loose(folder: &Path) -> Vec<String> {
    let mut report = Vec::new();
    for (name, stored) in list(folder) {
        let Stored::Loose(save) = &stored else { continue };
        let result = (|| -> io::Result<String> {
            let time = stored.written()?;
            let older: Vec<PathBuf> = std::fs::read_dir(folder)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.file_name().and_then(|f| name_of(f.to_str()?)).is_some_and(|n| n.eq_ignore_ascii_case(&name)) && is_archive(p))
                .collect();
            if let Some(newer) = older.iter().find(|p| std::fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|t| t > time)) {
                let to = backup(folder, &stored.files())?;
                return Ok(format!("save {name}: the archive {} is newer; the loose files moved to {}", newer.display(), to.display()));
            }
            let archive = stored.load()?;
            let target = folder.join(archive_name(&name, archive.get(Part::Save).unwrap_or_default()));
            let temporary = archive.write_temporary(&target, time)?;
            let to = backup(folder, &[stored.files(), older].concat()).inspect_err(|_| {
                let _ = std::fs::remove_file(&temporary);
            })?;
            std::fs::rename(&temporary, &target)?;
            Ok(format!("save {name}: {} packed into {}; the loose files moved to {}", save.display(), target.display(), to.display()))
        })();
        report.push(result.unwrap_or_else(|e| format!("save {name}: cannot pack {}: {e}", save.display())));
    }
    report
}

/// Moves `files` together into `folder`'s `Backup/`, or where a name is taken there, into the
/// first of `Backup/2/`, `Backup/3/` … free for all of them. Returns that folder.
pub fn backup(folder: &Path, files: &[PathBuf]) -> io::Result<PathBuf> {
    let base = folder.join(BACKUP_FOLDER);
    let mut to = base.clone();
    let mut n = 1;
    while files.iter().any(|f| f.file_name().is_some_and(|name| to.join(name).exists())) {
        n += 1;
        to = base.join(n.to_string());
    }
    std::fs::create_dir_all(&to)?;
    for file in files {
        std::fs::rename(file, to.join(file.file_name().unwrap_or_default()))?;
    }
    Ok(to)
}

/// A zip archive's files: their names and contents.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Archive {
    pub files: Vec<(String, Vec<u8>)>,
}

/// A file in an archive: its name, how it is packed, its CRC-32 and size, and its packed bytes.
struct Entry<'a> {
    name: String,
    method: u16,
    crc: u32,
    size: usize,
    body: &'a [u8],
}

impl Entry<'_> {
    /// Its contents, unpacked and checked.
    fn contents(&self) -> io::Result<Vec<u8>> {
        let data = match self.method {
            0 => self.body.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(self.body, self.size).map_err(|e| bad(&format!("{}: {e:?}", self.name)))?,
            m => return Err(bad(&format!("{}: compression method {m}, not stored or deflate", self.name))),
        };
        if data.len() != self.size || crc32(&data) != self.crc {
            return Err(bad(&format!("{}: damaged", self.name)));
        }
        Ok(data)
    }

    /// The part of a save it is (by its name without folders), unless the system that packed it
    /// added it (macOS's `__MACOSX/` and `._` files, folders).
    fn part(&self) -> Option<Part> {
        let leaf = self.name.rsplit(['/', '\\']).next()?;
        if self.name.starts_with("__MACOSX/") || leaf.starts_with("._") {
            return None;
        }
        Part::split(leaf).map(|(_, part)| part)
    }
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("not a readable save archive: {what}"))
}

impl Archive {
    /// The archive in the file `path`.
    pub fn read(path: &Path) -> io::Result<Archive> {
        Archive::parse(&std::fs::read(path)?)
    }

    /// Only the part `part` of the archive in `path` (the others aren't unpacked).
    pub fn read_part(path: &Path, part: Part) -> io::Result<Option<Vec<u8>>> {
        let bytes = std::fs::read(path)?;
        entries(&bytes)?.iter().find(|e| e.part() == Some(part)).map(Entry::contents).transpose()
    }

    /// The archive in `bytes`: its files, stored or deflated (as any zip tool packs them).
    pub fn parse(bytes: &[u8]) -> io::Result<Archive> {
        let files = entries(bytes)?.iter().filter(|e| e.part().is_some()).map(|e| Ok((e.name.clone(), e.contents()?))).collect::<io::Result<_>>()?;
        Ok(Archive { files })
    }

    fn index(&self, part: Part) -> Option<usize> {
        self.files.iter().position(|(name, _)| Part::split(name.rsplit(['/', '\\']).next().unwrap_or(name)).is_some_and(|(_, p)| p == part))
    }

    /// The part's contents.
    pub fn get(&self, part: Part) -> Option<&[u8]> {
        self.index(part).map(|i| self.files[i].1.as_slice())
    }

    /// Puts in the part's contents: over the file it had, or as a new file `<name><suffix>`.
    pub fn set(&mut self, name: &str, part: Part, data: Vec<u8>) {
        match self.index(part) {
            Some(i) => self.files[i].1 = data,
            None => self.files.push((format!("{name}{}", part.suffix()), data)),
        }
    }

    /// The archive as a zip file (each file deflated, or stored when that is smaller), its files
    /// dated `time`.
    pub fn to_bytes(&self, time: SystemTime) -> Vec<u8> {
        let (dos_time, dos_date) = dos_time(time);
        // The extended timestamp (0x5455: the modification time in Unix seconds), which unzip
        // tools take over the MS-DOS time, as that names no time zone.
        let mut extra = Vec::new();
        extra.extend(0x5455u16.to_le_bytes());
        extra.extend(5u16.to_le_bytes());
        extra.push(1); // the modification time follows
        extra.extend((time.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as u32).to_le_bytes());
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for (name, data) in &self.files {
            let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
            let (method, body): (u16, &[u8]) = if packed.len() < data.len() { (8, &packed) } else { (0, data) };
            let offset = out.len() as u32;
            // Bit 11: the name is UTF-8 (only needed beyond ASCII).
            let flags: u16 = if name.is_ascii() { 0 } else { 1 << 11 };
            let common = |to: &mut Vec<u8>| {
                for v in [flags, method, dos_time, dos_date] {
                    to.extend(v.to_le_bytes());
                }
                for v in [crc32(data), body.len() as u32, data.len() as u32] {
                    to.extend(v.to_le_bytes());
                }
                to.extend((name.len() as u16).to_le_bytes());
                to.extend((extra.len() as u16).to_le_bytes());
            };
            out.extend(0x0403_4b50u32.to_le_bytes());
            out.extend(20u16.to_le_bytes()); // version needed: 2.0
            common(&mut out);
            out.extend(name.as_bytes());
            out.extend(&extra);
            out.extend(body);
            central.extend(0x0201_4b50u32.to_le_bytes());
            central.extend(20u16.to_le_bytes()); // made by: 2.0
            central.extend(20u16.to_le_bytes());
            common(&mut central);
            for v in [0u16, 0, 0] {
                central.extend(v.to_le_bytes()); // comment, disk, internal attributes
            }
            central.extend(0u32.to_le_bytes()); // external attributes
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
            central.extend(&extra);
        }
        let (central_at, count) = (out.len() as u32, self.files.len() as u16);
        out.extend(&central);
        out.extend(0x0605_4b50u32.to_le_bytes());
        for v in [0u16, 0, count, count] {
            out.extend(v.to_le_bytes());
        }
        out.extend((central.len() as u32).to_le_bytes());
        out.extend(central_at.to_le_bytes());
        out.extend(0u16.to_le_bytes()); // no comment
        out
    }

    /// Writes the archive to `path` whole (a temporary file renamed), with the file time `time`.
    pub fn write(&self, path: &Path, time: SystemTime) -> io::Result<()> {
        let temporary = self.write_temporary(path, time)?;
        std::fs::rename(&temporary, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&temporary);
        })
    }

    /// Writes the archive beside `path` as `<path>.tmp`, with the file time `time`, and returns
    /// that path, for the caller to rename.
    fn write_temporary(&self, path: &Path, time: SystemTime) -> io::Result<PathBuf> {
        let mut temporary = path.as_os_str().to_owned();
        temporary.push(".tmp");
        let temporary = PathBuf::from(temporary);
        let written = std::fs::write(&temporary, self.to_bytes(time)).and_then(|_| std::fs::File::options().write(true).open(&temporary)?.set_modified(time));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&temporary);
            return Err(e);
        }
        Ok(temporary)
    }
}

/// The files of the zip archive `bytes`, from its central directory.
fn entries(bytes: &[u8]) -> io::Result<Vec<Entry<'_>>> {
    let u16_at = |at: usize| bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or_else(|| bad("cut short"));
    let u32_at = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(|| bad("cut short"));
    // The end record: the last one, within its 22 bytes and a comment of at most 65535.
    let last = bytes.len().checked_sub(22).ok_or_else(|| bad("too short"))?;
    let end = (last.saturating_sub(0xffff)..=last).rev().find(|&i| bytes[i..i + 4] == *b"PK\x05\x06").ok_or_else(|| bad("no end record"))?;
    let mut at = u32_at(end + 16)?;
    let mut files = Vec::new();
    for _ in 0..u16_at(end + 10)? {
        if u32_at(at)? != 0x0201_4b50 {
            return Err(bad("broken central directory"));
        }
        let (flags, method, crc, packed, size) = (u16_at(at + 8)?, u16_at(at + 10)? as u16, u32_at(at + 16)? as u32, u32_at(at + 20)?, u32_at(at + 24)?);
        let (name_length, skip, local) = (u16_at(at + 28)?, u16_at(at + 30)? + u16_at(at + 32)?, u32_at(at + 42)?);
        let name = String::from_utf8_lossy(bytes.get(at + 46..at + 46 + name_length).ok_or_else(|| bad("cut short"))?).into_owned();
        at += 46 + name_length + skip;
        if flags & 1 != 0 {
            return Err(bad(&format!("{name}: encrypted")));
        }
        if u32_at(local)? != 0x0403_4b50 {
            return Err(bad(&format!("{name}: no local header")));
        }
        let start = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
        let body = bytes.get(start..start + packed).ok_or_else(|| bad(&format!("{name}: cut short")))?;
        if !name.ends_with('/') {
            files.push(Entry { name, method, crc, size, body });
        }
    }
    Ok(files)
}

/// The CRC-32 zip files check their contents with (the IEEE polynomial, reflected).
fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            table[i] = c;
            i += 1;
        }
        table
    };
    !data.iter().fold(!0u32, |c, &b| TABLE[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8))
}

/// `time` as a zip file's MS-DOS time and date. Those name no time zone: these are UTC, and the
/// extended timestamp beside them has the exact time.
fn dos_time(time: SystemTime) -> (u16, u16) {
    let seconds = time.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, second) = (seconds.div_euclid(86400), seconds.rem_euclid(86400));
    // The civil date of a day count (Howard Hinnant's days_from_civil, inverted).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as i64;
    if year < 1980 {
        return (0, 1 << 5 | 1); // 1980-01-01, the earliest a zip can say
    }
    let dos_time = (second / 3600) << 11 | (second % 3600 / 60) << 5 | (second % 60) / 2;
    let dos_date = (year - 1980).min(127) << 9 | month << 5 | day;
    (dos_time as u16, dos_date as u16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A save's start as the game encodes it: `plain`'s bytes XORed with their offset × 0x65.
    fn encoded(plain: &[u8]) -> Vec<u8> {
        plain.iter().enumerate().map(|(i, b)| b ^ (i as u8).wrapping_mul(0x65)).collect()
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("save_file_test_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    fn set_time(path: &Path, ago: u64) {
        std::fs::File::options().write(true).open(path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
    }

    #[test]
    fn parts_and_names() {
        assert_eq!(Part::split("3.sav.dat"), Some(("3", Part::Data)));
        assert_eq!(Part::split("3.WIDE.BMP"), Some(("3", Part::Screen)));
        assert_eq!(Part::split("battle.sav"), Some(("battle", Part::Save)));
        assert_eq!(Part::split(".sav"), None);
        assert_eq!((name_of("3 - Lab.sav"), name_of("quick.sav"), name_of("battle.sav"), name_of("3.sav"), name_of("3.bmp")), (Some("3"), Some("31"), Some("battle"), Some("3"), None));
        // "Łódź\r\n04_city" in Windows-1250, the Polish release's code page.
        let save = encoded(b"\xa3\xf3d\x9f\r\n04_city\r\n[04_city_tenement]\r\n");
        assert_eq!(header(&save), ("Łódź".to_string(), "04_city".to_string()));
        assert_eq!(archive_name("3", &save), "3 - Łódź.sav");
        assert_eq!(archive_name("31", &save), "quick.sav");
        assert_eq!(name_of("31 - quick.sav"), Some("31")); // as a slot's archive, too
        assert_eq!(archive_name("battle", &save), "battle.sav");
        assert_eq!(archive_name("4", &encoded(b"a/b: c?.\r\n")), "4 - a_b_ c_.sav");
        assert_eq!(archive_name("5", &encoded(b" \r\n")), "5.sav");
    }

    #[test]
    fn archives_round_trip_and_read_other_tools_zips() {
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_796_992_496); // 2026-12-11 12:34:56 UTC
        let mut archive = Archive::default();
        archive.set("3", Part::Save, encoded(b"Lab\r\n04_city\r\n"));
        archive.set("3", Part::Screen, vec![7; 100_000]);
        archive.set("3", Part::Info, b"saved now\n".to_vec());
        archive.set("3", Part::Info, b"saved later\n".to_vec());
        let bytes = archive.to_bytes(time);
        assert!(bytes.len() < 2000, "deflated: {} bytes", bytes.len());
        let back = Archive::parse(&bytes).unwrap();
        assert_eq!(back, archive);
        assert_eq!(back.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["3.sav", "3.wide.bmp", "3.sav.txt"]);
        assert_eq!(back.get(Part::Info), Some(&b"saved later\n"[..]));
        assert_eq!(dos_time(time), (0x645c, 0x5d8b));
        // A damaged byte is found.
        let mut damaged = bytes.clone();
        damaged[30 + "3.sav".len() + 9 + 2] ^= 1; // in the first file's contents
        assert!(Archive::parse(&damaged).is_err());
        // As Finder packs a folder: in a folder, with macOS's own files beside them.
        let finder = Archive { files: vec![("SaveGame/".into(), vec![]), ("SaveGame/3.sav".into(), b"x".to_vec()), ("__MACOSX/SaveGame/._3.sav".into(), b"y".to_vec())] };
        let read = Archive::parse(&finder.to_bytes(time)).unwrap();
        assert_eq!((read.files.len(), read.get(Part::Save)), (1, Some(&b"x"[..])));
    }

    #[test]
    fn lists_and_converts_loose_saves() {
        let folder = folder("convert");
        let save = encoded(b"Lab\r\n04_city\r\n");
        for (name, data) in [("2.sav", &save[..]), ("2.sav.dat", b"dat"), ("2.bmp", b"bmp"), ("2.wide.bmp", b"wide"), ("31.sav", &save[..]), ("31.sav.dat", b"q"), ("battle.sav", &save[..]), ("notes.txt", b"")] {
            std::fs::write(folder.join(name), data).unwrap();
        }
        set_time(&folder.join("2.sav"), 100);
        // Slot 5: an archive, and loose files of an older save, which the game would read first.
        let mut five = Archive::default();
        five.set("5", Part::Save, save.clone());
        five.write(&folder.join("5 - Lab.sav"), SystemTime::now() - Duration::from_secs(10)).unwrap();
        std::fs::write(folder.join("5.sav"), &save).unwrap();
        set_time(&folder.join("5.sav"), 50);
        let listed: Vec<(String, bool)> = list(&folder).into_iter().map(|(n, s)| (n, matches!(s, Stored::Archive(_)))).collect();
        assert_eq!(listed, [("2".into(), false), ("31".into(), false), ("5".into(), false), ("battle".into(), false)]);
        assert_eq!(find(&folder, "2").unwrap().read(Part::Screen).unwrap(), Some(b"wide".to_vec()));
        let report = convert_loose(&folder);
        assert_eq!(report.len(), 4, "{report:?}");
        assert_eq!(names(&folder), ["2 - Lab.sav", "5 - Lab.sav", "Backup", "battle.sav", "notes.txt", "quick.sav"]);
        assert_eq!(names(&folder.join("Backup")), ["2.bmp", "2.sav", "2.sav.dat", "2.wide.bmp", "31.sav", "31.sav.dat", "5.sav", "battle.sav"]);
        // The archive keeps the save's time and every file under the game's name.
        let two = find(&folder, "2").unwrap();
        assert_eq!(two, Stored::Archive(folder.join("2 - Lab.sav")));
        assert_eq!(two.written().unwrap(), std::fs::metadata(folder.join("Backup/2.sav")).unwrap().modified().unwrap());
        let archive = Archive::read(two.path()).unwrap();
        assert_eq!(archive.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["2.sav", "2.sav.dat", "2.bmp", "2.wide.bmp"]);
        assert_eq!(two.read(Part::Data).unwrap(), Some(b"dat".to_vec()));
        assert_eq!(two.read(Part::Info).unwrap(), None);
        // The newer archive of slot 5 stayed.
        assert_eq!(Archive::read(&folder.join("5 - Lab.sav")).unwrap(), five);
        // Loose files again of a save already backed up: they go to Backup/2.
        std::fs::write(folder.join("31.sav"), &save).unwrap();
        set_time(&folder.join("31.sav"), 0);
        convert_loose(&folder);
        assert_eq!(names(&folder.join("Backup/2")), ["31.sav", "quick.sav"]);
        assert_eq!(convert_loose(&folder), Vec::<String>::new());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
