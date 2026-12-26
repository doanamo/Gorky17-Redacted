//! The game's files: its Windows paths mapped to the Mac's files.
//!
//! Two folders, looked at in this order:
//!   1. `Saves/` (project root): everything the game writes, so what it wrote wins over the
//!      original. The game's saves folder, `SaveGame\`, is `Saves/` itself, so the saves lie
//!      in it; its other files keep their paths (`game.log`, `dat\...`). A `Saves/SaveGame/`
//!      of older builds is emptied into `Saves/` at start (`move_old_saves`);
//!   2. `Game/`: the original game, opened for reading only, never written.
//! The game's current folder is its install folder, so `dat\Common\lang.dat` and
//! `C:\GORKY17\dat\Common\lang.dat` both mean `dat/Common/lang.dat` in those folders. Like on
//! Windows, upper and lower case don't matter.
//!
//! A save is one zip archive in `Saves/` (`3 - Lab.sav`, `battle.sav`; the crate `save_file`),
//! which the game sees as its loose files (`SaveGame\3.sav`, `3.sav.dat`, `3.bmp`): a file of a
//! save opens as that part of its archive, held in memory, and a file of a save written goes
//! into the archive as it is closed (`Files::store`; the game writes a save's `.sav` first, which
//! starts the archive anew). A save's loose files (the original game's) are read as they are
//! until the game writes that save; they are packed at start (`save_file::convert_loose`).
//!
//! Writing always goes to `Saves/`:
//! - a new file is created there, with any missing folders on its way (the game expects its
//!   `SaveGame` folder to exist, as the installer would have made it);
//! - an original file from `Game/` opened for writing is first copied to `Saves/`, and the copy
//!   is changed ("copy on write"); from then on the copy is the file;
//! - deleting works only on files in `Saves/`: an original can't be deleted (access denied, with
//!   a warning). Only a developer tool of the game deletes files.
//!
//! The game's hard-disk cache of location sprite packs, the r-files `dat\r1.dat` to `r7.dat`, is
//! never written nor read from the game folder: once a location starts loading
//! (`show_sprite_pack`), `dat\r1.dat` reads as that location's `sprite.dat` followed by the 300
//! bytes that name it, so the game finds the pack already cached and maps it; the other r-files
//! are missing (`SpritePack`, `open_cache`).

use bridge::windows::errors::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER,
    ERROR_NO_MORE_FILES, ERROR_NOT_ENOUGH_MEMORY, ERROR_PATH_NOT_FOUND,
};
use bridge::windows::kernel32::{
    CREATE_ALWAYS, CREATE_NEW, FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_DIRECTORY, GENERIC_WRITE, INVALID_HANDLE_VALUE, OPEN_ALWAYS,
    OPEN_EXISTING, PAGE_READONLY, TRUNCATE_EXISTING,
};
use bridge::Var;
use bridge::windows::types::{FIND_DATA_SIZE, FindData, MAX_PATH};
use bridge::windows::{Buffer, WinCall};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use save_file::{Part, Stored};
use std::path::{Path, PathBuf};

/// The game's install folder as Windows paths name it (what GetModuleFileNameA reports).
pub const INSTALL_FOLDER: &str = "C:\\GORKY17\\";

/// The game's saves folder (`SaveGame\%d.sav`), which is `Saves/` itself.
const SAVES_FOLDER: &str = "SaveGame";

/// Moves the saves an older build kept in `saves/SaveGame/` up into `saves/`, before the game
/// runs. A name that is taken in `saves/` stays where it is, with a warning.
pub fn move_old_saves(saves: &Path) {
    let Some(old) = std::fs::read_dir(saves).ok().and_then(|d| d.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(SAVES_FOLDER))) else { return };
    let old = old.path();
    for e in std::fs::read_dir(&old).into_iter().flatten().flatten() {
        let target = saves.join(e.file_name());
        let result = if target.exists() { Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "the name is taken")) } else { std::fs::rename(e.path(), &target) };
        if let Err(err) = result {
            eprintln!("gorky17: warning: cannot move {} to {}: {err}", e.path().display(), saves.display());
        }
    }
    if std::fs::remove_dir(&old).is_ok() {
        eprintln!("gorky17: the saves in {} moved to {}", old.display(), saves.display());
    }
}

/// Handles: open files from FILE_HANDLES, folder searches from FIND_HANDLES, file mappings
/// from MAPPING_HANDLES (index * 4).
const FILE_HANDLES: u32 = 0x0001_0000;
const FIND_HANDLES: u32 = 0x0002_0000;
const MAPPING_HANDLES: u32 = 0x0003_0000;
/// How many handle numbers each kind of handle has.
const HANDLE_RANGE: u32 = 1 << 16;

/// A folder entry as FindFirstFileA reports it: name, is a folder, size, last-write time (FILETIME).
type Entry = (String, bool, u64, u64);

/// The location whose sprite pack the r-files show: the name the game gives the pack in its
/// cache (`dat\01_port\sprite.kdt`) and the pack's path (`C:\GORKY17\dat\01_port\sprite.dat`).
pub struct SpritePack {
    pub cache_name: Vec<u8>,
    pub path: String,
}

/// How many bytes end an r-file: the name of the pack it holds, then zeros.
const CACHE_NAME_SIZE: usize = 300;

/// An open file: a file of the Mac's, the r-file that shows a sprite pack (read only), or a
/// file of a save (a part of its archive).
enum OpenFile {
    Disk(File),
    /// The pack's file (none before the first location), its size, the bytes that follow it
    /// (the cache name) and the position.
    Pack { file: Option<File>, size: u64, tail: Vec<u8>, position: u64 },
    /// The save's name as the game gives it ("3", "battle"), the part, its contents and the
    /// position; `write`: opened for writing, so the contents go into the archive on closing.
    Member { save: String, part: Part, data: Vec<u8>, position: u64, write: bool },
}

impl OpenFile {
    fn len(&self) -> std::io::Result<u64> {
        match self {
            OpenFile::Disk(file) => Ok(file.metadata()?.len()),
            OpenFile::Pack { size, tail, .. } => Ok(size + tail.len() as u64),
            OpenFile::Member { data, .. } => Ok(data.len() as u64),
        }
    }

    fn set_len(&mut self, len: u64) -> std::io::Result<()> {
        match self {
            OpenFile::Disk(file) => file.set_len(len),
            OpenFile::Member { data, write: true, .. } => {
                data.resize(len as usize, 0);
                Ok(())
            }
            OpenFile::Pack { .. } | OpenFile::Member { .. } => Err(std::io::ErrorKind::PermissionDenied.into()),
        }
    }
}

impl Read for OpenFile {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            OpenFile::Disk(file) => file.read(buf),
            OpenFile::Pack { file, size, tail, position } => {
                let n = if let Some(file) = file.as_mut().filter(|_| *position < *size) {
                    let n = buf.len().min((*size - *position) as usize);
                    file.seek(SeekFrom::Start(*position))?;
                    file.read(&mut buf[..n])?
                } else {
                    let rest = tail.get((*position - *size) as usize..).unwrap_or_default();
                    let n = buf.len().min(rest.len());
                    buf[..n].copy_from_slice(&rest[..n]);
                    n
                };
                *position += n as u64;
                Ok(n)
            }
            OpenFile::Member { data, position, .. } => {
                let rest = data.get(*position as usize..).unwrap_or_default();
                let n = buf.len().min(rest.len());
                buf[..n].copy_from_slice(&rest[..n]);
                *position += n as u64;
                Ok(n)
            }
        }
    }
}

impl Write for OpenFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            OpenFile::Disk(file) => file.write(buf),
            OpenFile::Member { data, position, write: true, .. } => {
                // Past the end, the gap fills with zeros (as a file's does).
                let (at, end) = (*position as usize, *position as usize + buf.len());
                if data.len() < end {
                    data.resize(end, 0);
                }
                data[at..end].copy_from_slice(buf);
                *position = end as u64;
                Ok(buf.len())
            }
            OpenFile::Pack { .. } | OpenFile::Member { .. } => Err(std::io::ErrorKind::PermissionDenied.into()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            OpenFile::Disk(file) => file.flush(),
            OpenFile::Pack { .. } | OpenFile::Member { .. } => Ok(()),
        }
    }
}

impl Seek for OpenFile {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        let len = self.len()?;
        match self {
            OpenFile::Disk(file) => file.seek(from),
            OpenFile::Pack { position, .. } | OpenFile::Member { position, .. } => {
                let to = match from {
                    SeekFrom::Start(p) => Some(p),
                    SeekFrom::Current(d) => position.checked_add_signed(d),
                    SeekFrom::End(d) => len.checked_add_signed(d),
                };
                *position = to.ok_or(std::io::ErrorKind::InvalidInput)?;
                Ok(*position)
            }
        }
    }
}

/// The number of an r-file (`dat\r1.dat` to `r7.dat`, any case), if `parts` names one.
fn cache_slot(parts: &[String]) -> Option<u8> {
    let [folder, name] = parts else { return None };
    let name = name.to_ascii_lowercase();
    let digit = name.strip_prefix('r')?.strip_suffix(".dat")?.parse().ok()?;
    (folder.eq_ignore_ascii_case("dat") && (1..=7).contains(&digit)).then_some(digit)
}

pub struct Files {
    /// Searched in this order: Saves/, then Game/.
    folders: Vec<PathBuf>,
    open: Vec<Option<OpenFile>>,
    /// One folder search: the matching entries and the next one to return.
    finds: Vec<Option<(Vec<Entry>, usize)>>,
    /// File mappings: the file handle they map.
    mappings: Vec<Option<u32>>,
    /// File names (lowercase, without folder) CreateFileA reports as not found: the start-up
    /// videos with --skip-intro-videos or --skip-videos (main.rs), so the game skips them the
    /// way it skips the ones GOG's version lacks.
    pub hidden: Vec<&'static str>,
    /// The sprite pack `dat\r1.dat` shows: the one of the location loading or last loaded.
    sprite_pack: Option<SpritePack>,
}

/// The start-up videos (game_init, f_0040fa10), in the order they play; the new game's
/// cutscene (introkon.asf) is not one of them.
pub const INTRO_VIDEOS: [&str; 3] = ["topware.asf", "logo.asf", "intro.asf"];

impl Files {
    pub fn new(game: PathBuf, saves: PathBuf) -> Files {
        Files { folders: vec![saves, game], open: Vec::new(), finds: Vec::new(), mappings: Vec::new(), hidden: Vec::new(), sprite_pack: None }
    }

    /// A location starts loading (location_data_load): from now on the r-files show its
    /// sprite pack.
    pub fn show_sprite_pack(&mut self, pack: SpritePack) {
        self.sprite_pack = Some(pack);
    }

    /// Opening the r-file `slot` for reading: `dat\r1.dat` is the sprite pack, the others are
    /// missing. Before the first location (or with the pack's file missing) `dat\r1.dat` is only
    /// its 300 zero bytes, an r-file holding nothing: the game folder's r-files are never read.
    fn open_cache(&self, slot: u8) -> Result<OpenFile, u32> {
        if slot != 1 {
            return Err(ERROR_FILE_NOT_FOUND);
        }
        let pack = self.sprite_pack.as_ref();
        let file = pack.and_then(|pack| self.locate(&pack.path)).filter(|p| p.is_file()).and_then(|p| File::open(p).ok());
        let size = file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
        let mut tail = pack.filter(|_| file.is_some()).map(|pack| pack.cache_name.clone()).unwrap_or_default();
        tail.truncate(CACHE_NAME_SIZE - 1);
        tail.resize(CACHE_NAME_SIZE, 0);
        Ok(OpenFile::Pack { file, size, tail, position: 0 })
    }

    /// The path relative to the install folder, as parts: `C:\GORKY17\dat\x.dat` and
    /// `dat\x.dat` give ["dat", "x.dat"]. None for paths outside the install folder.
    fn parts(windows_path: &str) -> Option<Vec<String>> {
        let p = windows_path.replace('/', "\\");
        let relative = if p.len() >= 2 && p.as_bytes()[1] == b':' {
            let upper = p.to_uppercase();
            upper.strip_prefix(INSTALL_FOLDER).map(|_| p[INSTALL_FOLDER.len()..].to_string())?
        } else {
            p.trim_start_matches(".\\").to_string()
        };
        let mut parts: Vec<String> = Vec::new();
        for part in relative.split('\\') {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                _ => parts.push(part.to_string()),
            }
        }
        Some(parts)
    }

    /// The Mac path of `parts` inside `folder`, matching each name without regard to case.
    fn find_in(folder: &Path, parts: &[String]) -> Option<PathBuf> {
        let mut path = folder.to_path_buf();
        for part in parts {
            let exact = path.join(part);
            if exact.exists() {
                path = exact;
                continue;
            }
            let entry = std::fs::read_dir(&path).ok()?.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(part))?;
            path = entry.path();
        }
        Some(path)
    }

    /// `parts` as the folder at index `i` of `folders` holds them: in Saves/ (0) without the
    /// saves folder's name, which is Saves/ itself.
    fn in_folder(i: usize, parts: &[String]) -> &[String] {
        match parts.first() {
            Some(first) if i == 0 && first.eq_ignore_ascii_case(SAVES_FOLDER) => &parts[1..],
            _ => parts,
        }
    }

    /// `parts` in the folder at index `i` of `folders` (see `in_folder`, `find_in`).
    fn find(&self, i: usize, parts: &[String]) -> Option<PathBuf> {
        Self::find_in(&self.folders[i], Self::in_folder(i, parts))
    }

    /// A file or folder, looked up in Saves/ first, then Game/.
    fn locate(&self, windows_path: &str) -> Option<PathBuf> {
        let parts = Self::parts(windows_path)?;
        (0..self.folders.len()).find_map(|i| self.find(i, &parts))
    }

    /// The saves folder (Saves/, or --saves): where the game's saves lie.
    pub fn saves_folder(&self) -> &Path {
        &self.folders[0]
    }

    /// The Mac path of an existing game file (Saves/ first, then Game/), for code that opens
    /// files itself (FFmpeg for the videos, amstream.rs). Read only. Not for a save's files:
    /// `save` finds those.
    pub fn host_path(&self, windows_path: &str) -> Option<PathBuf> {
        self.locate(windows_path).filter(|p| p.is_file())
    }

    /// Whether `name` is a location or a battle: a folder of `dat\` (its name alone, in any case)
    /// with the sprites every one of them has.
    pub fn location_exists(&self, name: &str) -> bool {
        !name.contains(['\\', '/', ':']) && self.host_path(&format!("dat\\{name}\\sprite.dat")).is_some()
    }

    /// The save `name` (as the game names it: "3", "battle"), and where it lies.
    pub fn save(&self, name: &str) -> Option<Stored> {
        save_file::find(self.saves_folder(), name)
    }

    /// The save and the part `parts` names, if it is a file of a save in the saves folder
    /// (`SaveGame\3.sav.dat`: "3", Data).
    fn save_part(parts: &[String]) -> Option<(&str, Part)> {
        let [folder, file] = parts else { return None };
        folder.eq_ignore_ascii_case(SAVES_FOLDER).then(|| Part::split(file)).flatten()
    }

    /// Opens a part of the save `save` (its archive, or none yet): the contents in memory, as
    /// `open` would open a file.
    fn open_part(&mut self, save: &str, part: Part, stored: Option<Stored>, write: bool, disposition: u32) -> Result<OpenFile, u32> {
        let current = match &stored {
            Some(stored) => stored.read(part).map_err(|e| {
                eprintln!("gorky17: warning: cannot read {}: {e}", stored.path().display());
                ERROR_ACCESS_DENIED
            })?,
            None => None,
        };
        let empty = match disposition {
            CREATE_NEW if current.is_some() => return Err(ERROR_FILE_EXISTS),
            OPEN_EXISTING | TRUNCATE_EXISTING if current.is_none() => return Err(ERROR_FILE_NOT_FOUND),
            CREATE_NEW | CREATE_ALWAYS | TRUNCATE_EXISTING => true,
            OPEN_EXISTING | OPEN_ALWAYS => current.is_none(),
            _ => return Err(ERROR_INVALID_PARAMETER),
        };
        let data = if empty { Vec::new() } else { current.unwrap_or_default() };
        Ok(OpenFile::Member { save: save.to_string(), part, data, position: 0, write })
    }

    /// Puts `data` into the save `save`'s archive as `part`, and names the archive after the
    /// save (`save_file::archive_name`). A `.sav` starts the archive anew: the game writes it
    /// first, then the save's other files. The archive is written whole (a temporary file
    /// renamed); one of another name it replaces is deleted.
    pub fn store(&self, save: &str, part: Part, data: Vec<u8>) -> std::io::Result<()> {
        let folder = self.saves_folder();
        let old = match self.save(save) {
            Some(Stored::Archive(path)) => Some(path),
            _ => None,
        };
        let mut archive = match (&old, part) {
            (Some(path), Part::Data | Part::Picture | Part::Screen | Part::Info) => save_file::Archive::read(path)?,
            _ => save_file::Archive::default(),
        };
        archive.set(save, part, data);
        let path = folder.join(save_file::archive_name(save, archive.get(Part::Save).unwrap_or_default()));
        std::fs::create_dir_all(folder)?;
        archive.write(&path, std::time::SystemTime::now())?;
        match old {
            Some(old) if old != path => std::fs::remove_file(old),
            _ => Ok(()),
        }
    }

    /// Where `parts` goes in Saves/: existing folders and files matched without regard to
    /// case, the rest spelled as the game spells it.
    fn saves_path(&self, parts: &[String]) -> PathBuf {
        let mut path = self.folders[0].clone();
        for part in Self::in_folder(0, parts) {
            let existing = std::fs::read_dir(&path).ok().and_then(|d| {
                d.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(part)).map(|e| e.path())
            });
            path = existing.unwrap_or_else(|| path.join(part));
        }
        path
    }

    /// CreateFileA: opens or creates a file (`disposition`: CREATE_NEW ... TRUNCATE_EXISTING).
    /// Reading only: the file as found (Saves/, then Game/). Writing: always a file in Saves/.
    /// Returns the handle, or the Windows error code.
    pub fn open(&mut self, windows_path: &str, write: bool, disposition: u32) -> Result<u32, u32> {
        let parts = Self::parts(windows_path).ok_or(ERROR_PATH_NOT_FOUND)?;
        if let Some(slot) = cache_slot(&parts).filter(|_| !write) {
            self.open.push(Some(self.open_cache(slot)?));
            return Ok(FILE_HANDLES + 4 * (self.open.len() as u32 - 1));
        }
        if let Some((save, part)) = Self::save_part(&parts) {
            let stored = self.save(save);
            // A save of the game's loose files is read as it is, and only written anew: as the
            // game writes its .sav, the loose files move to Backup/ and an archive starts.
            let loose = match &stored {
                Some(Stored::Loose(_)) if write && part == Part::Save => {
                    let files = stored.as_ref().map(Stored::files).unwrap_or_default();
                    match save_file::backup(self.saves_folder(), &files) {
                        Ok(to) => eprintln!("gorky17: save {save}: its loose files moved to {}", to.display()),
                        Err(e) => eprintln!("gorky17: warning: save {save}: cannot move its loose files to Backup/: {e}"),
                    }
                    false
                }
                Some(Stored::Loose(_)) => true,
                _ => false,
            };
            if !loose {
                let file = self.open_part(&save.to_string(), part, stored.filter(|s| matches!(s, Stored::Archive(_))), write, disposition)?;
                self.open.push(Some(file));
                return Ok(FILE_HANDLES + 4 * (self.open.len() as u32 - 1));
            }
        }
        let found = self.locate(windows_path).filter(|p| p.is_file());
        if found.as_ref().is_some_and(|_| disposition == CREATE_NEW) {
            return Err(ERROR_FILE_EXISTS);
        }
        if found.is_none() && matches!(disposition, OPEN_EXISTING | TRUNCATE_EXISTING) {
            return Err(ERROR_FILE_NOT_FOUND);
        }
        // Does the file start empty?
        let empty = match disposition {
            CREATE_NEW | CREATE_ALWAYS | TRUNCATE_EXISTING => true,
            OPEN_EXISTING | OPEN_ALWAYS => found.is_none(),
            _ => return Err(ERROR_INVALID_PARAMETER),
        };
        let file = if !write && !empty {
            File::open(found.unwrap()).map_err(|_| ERROR_ACCESS_DENIED)?
        } else {
            let target = self.saves_path(&parts);
            let io = || -> std::io::Result<File> {
                std::fs::create_dir_all(target.parent().unwrap())?;
                if !empty && found.as_ref() != Some(&target) {
                    std::fs::copy(found.as_ref().unwrap(), &target)?; // copy on write
                }
                OpenOptions::new().read(true).write(true).create(true).truncate(empty).open(&target)
            };
            io().map_err(|e| {
                eprintln!("gorky17: warning: cannot write {}: {e}", target.display());
                ERROR_ACCESS_DENIED
            })?
        };
        self.open.push(Some(OpenFile::Disk(file)));
        Ok(FILE_HANDLES + 4 * (self.open.len() as u32 - 1))
    }

    /// DeleteFileA: only files in Saves/; an original in Game/ can't be deleted.
    pub fn delete(&mut self, windows_path: &str) -> Result<(), u32> {
        let parts = Self::parts(windows_path).ok_or(ERROR_PATH_NOT_FOUND)?;
        if let Some(p) = self.find(0, &parts).filter(|p| p.is_file()) {
            return std::fs::remove_file(p).map_err(|_| ERROR_ACCESS_DENIED);
        }
        if self.locate(windows_path).is_some_and(|p| p.is_file()) {
            eprintln!("gorky17: warning: DeleteFileA(\"{windows_path}\"): an original game file, not deleted");
            return Err(ERROR_ACCESS_DENIED);
        }
        Err(ERROR_FILE_NOT_FOUND)
    }

    /// CreateDirectoryA: a new folder in Saves/. Fails if the name exists (in either folder)
    /// or its parent doesn't.
    pub fn create_folder(&mut self, windows_path: &str) -> Result<(), u32> {
        let parts = Self::parts(windows_path).filter(|p| !p.is_empty()).ok_or(ERROR_PATH_NOT_FOUND)?;
        if (0..self.folders.len()).any(|i| self.find(i, &parts).is_some()) {
            return Err(ERROR_ALREADY_EXISTS);
        }
        let parent = &parts[..parts.len() - 1];
        if !(0..self.folders.len()).any(|i| self.find(i, parent).is_some_and(|p| p.is_dir())) {
            return Err(ERROR_PATH_NOT_FOUND);
        }
        std::fs::create_dir_all(self.saves_path(&parts)).map_err(|_| ERROR_ACCESS_DENIED)
    }

    /// CloseHandle on a file: a file of a save written goes into its archive (`store`). False
    /// for no open file.
    fn close(&mut self, handle: u32) -> bool {
        let i = handle.wrapping_sub(FILE_HANDLES) / 4;
        let closed = if handle >= FILE_HANDLES { self.open.get_mut(i as usize).and_then(|slot| slot.take()) } else { None };
        if let Some(OpenFile::Member { save, part, data, write: true, .. }) = &closed {
            if let Err(e) = self.store(save, *part, data.clone()) {
                eprintln!("gorky17: warning: cannot write save {save}'s {}: {e}", part.suffix());
            }
        }
        closed.is_some()
    }

    fn file(&mut self, handle: u32) -> Option<&mut OpenFile> {
        let i = handle.checked_sub(FILE_HANDLES)? / 4;
        self.open.get_mut(i as usize)?.as_mut()
    }
}

/// Runs the file function `function` (a KERNEL32 name). False if it isn't one of these.
pub fn call(c: &mut WinCall, function: &str, last_error: &mut u32) -> bool {
    let f = &mut crate::state().files;
    match function {
        "CreateFileA" => {
            // (name, access, share, security, creation, flags, template)
            let name = String::from_utf8_lossy(&c.arg_str(0).unwrap_or_default()).into_owned();
            let (write, disposition) = (c.arg(1) & GENERIC_WRITE != 0, c.arg(4));
            let file_name = name.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
            let hidden = !write && f.hidden.contains(&file_name.as_str());
            let opened = if hidden { Err(ERROR_FILE_NOT_FOUND) } else { f.open(&name, write, disposition) };
            let result = opened.unwrap_or_else(|e| {
                *last_error = e;
                INVALID_HANDLE_VALUE
            });
            if crate::state().trace {
                let what = match (result == INVALID_HANDLE_VALUE, *last_error) {
                    (true, ERROR_FILE_NOT_FOUND) if hidden => "not found (hidden: --skip-intro-videos or --skip-videos)".to_string(),
                    (true, ERROR_FILE_NOT_FOUND) => "not found".to_string(),
                    (true, e) => format!("error {e}"),
                    (false, _) if write => "opened for writing".to_string(),
                    (false, _) => match f.file(result) {
                        Some(OpenFile::Pack { file: None, .. }) => "opened: no sprite pack".to_string(),
                        Some(OpenFile::Pack { tail, .. }) => format!("opened: the sprite pack {}", String::from_utf8_lossy(tail.split(|&b| b == 0).next().unwrap_or_default())),
                        _ => "opened".to_string(),
                    },
                };
                eprintln!("  CreateFileA(\"{name}\") -> {what}");
            }
            c.ret(7, result);
        }
        "ReadFile" => {
            // (handle, buffer, bytes to read, bytes read, overlapped)
            let (handle, wanted) = (c.arg(0), c.arg(2));
            let Some(file) = f.file(handle) else {
                *last_error = ERROR_INVALID_HANDLE;
                c.ret(5, 0);
                return true;
            };
            let mut data = vec![0u8; wanted as usize];
            let mut got = 0;
            while got < data.len() {
                match file.read(&mut data[got..]) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => got += n,
                }
            }
            if let Some(buffer) = c.arg_buffer(1, got as u32) {
                buffer.write(&data[..got]);
            }
            drop(data);
            c.set_out(3, got as u32);
            c.ret(5, 1);
        }
        "WriteFile" => {
            // (handle, buffer, bytes to write, bytes written, overlapped)
            let (handle, n) = (c.arg(0), c.arg(2));
            let data = c.arg_buffer(1, n).map(|b| b.read()).unwrap_or_default();
            let ok = f.file(handle).is_some_and(|file| file.write_all(&data).is_ok());
            drop(data);
            c.set_out(3, if ok { n } else { 0 });
            if !ok {
                *last_error = ERROR_ACCESS_DENIED; // a read-only handle, or the disk failed
            }
            c.ret(5, ok as u32);
        }
        "SetEndOfFile" => {
            // The file ends at the current position.
            let ok = f.file(c.arg(0)).is_some_and(|file| file.stream_position().and_then(|p| file.set_len(p)).is_ok());
            if !ok {
                *last_error = ERROR_INVALID_HANDLE;
            }
            c.ret(1, ok as u32);
        }
        "FlushFileBuffers" => {
            // Writes go straight to macOS (no buffer of ours), so there's nothing to flush.
            let ok = f.file(c.arg(0)).is_some();
            c.ret(1, ok as u32);
        }
        "DeleteFileA" => {
            let name = String::from_utf8_lossy(&c.arg_str(0).unwrap_or_default()).into_owned();
            let result = f.delete(&name);
            if let Err(e) = result {
                *last_error = e;
            }
            c.ret(1, result.is_ok() as u32);
        }
        "CreateDirectoryA" => {
            // (name, security)
            let name = String::from_utf8_lossy(&c.arg_str(0).unwrap_or_default()).into_owned();
            let result = f.create_folder(&name);
            if let Err(e) = result {
                *last_error = e;
            }
            c.ret(2, result.is_ok() as u32);
        }
        "SetFileAttributesA" => {
            // (name, attributes): Mac files have no read-only/hidden/archive flags of Windows'
            // kind; succeeds for an existing file and changes nothing.
            let name = String::from_utf8_lossy(&c.arg_str(0).unwrap_or_default()).into_owned();
            let ok = f.locate(&name).is_some();
            if !ok {
                *last_error = ERROR_FILE_NOT_FOUND;
            }
            c.ret(2, ok as u32);
        }
        "SetFilePointer" => {
            // (handle, low 32 bits, address of the high 32 bits or 0, from: 0 start, 1 current, 2 end)
            let (handle, low, high, method) = (c.arg(0), c.arg(1), c.arg_at::<Var<u32>>(2), c.arg(3));
            let distance = match high {
                Some(high) => ((high.get() as u64) << 32 | low as u64) as i64,
                None => low as i32 as i64,
            };
            let from = match method {
                0 => SeekFrom::Start(distance as u64),
                1 => SeekFrom::Current(distance),
                _ => SeekFrom::End(distance),
            };
            let result = match f.file(handle).map(|file| file.seek(from)) {
                Some(Ok(pos)) => {
                    if let Some(high) = high {
                        high.set((pos >> 32) as u32);
                    }
                    pos as u32
                }
                _ => {
                    *last_error = ERROR_INVALID_HANDLE;
                    0xffff_ffff
                }
            };
            c.ret(4, result);
        }
        "GetFileSize" => {
            // (handle, address of the high 32 bits or 0)
            let handle = c.arg(0);
            let size = f.file(handle).and_then(|file| file.len().ok());
            let result = match size {
                Some(size) => {
                    c.set_out(1, (size >> 32) as u32);
                    size as u32
                }
                None => {
                    *last_error = ERROR_INVALID_HANDLE;
                    0xffff_ffff
                }
            };
            c.ret(2, result);
        }
        "CreateFileMappingA" => {
            // (file, security, protection, size high, size low, name): read-only mappings only.
            let (handle, protection) = (c.arg(0), c.arg(2));
            let result = if f.file(handle).is_some() && protection == PAGE_READONLY {
                f.mappings.push(Some(handle));
                MAPPING_HANDLES + 4 * (f.mappings.len() as u32 - 1)
            } else {
                eprintln!("gorky17: CreateFileMappingA({handle:#x}, protection {protection:#x}): only read-only mappings of open files");
                *last_error = ERROR_ACCESS_DENIED;
                0
            };
            c.ret(6, result);
        }
        "MapViewOfFile" => {
            // (mapping, access, offset high, offset low, bytes or 0 = to the end): the file's
            // contents copied into a new region of guest memory. For a read-only view that's
            // what the game sees on Windows too.
            let (mapping, offset, wanted) = (c.arg(0), (c.arg(2) as u64) << 32 | c.arg(3) as u64, c.arg(4));
            let i = mapping.wrapping_sub(MAPPING_HANDLES) / 4;
            let file_handle = f.mappings.get(i as usize).copied().flatten();
            let data = file_handle.and_then(|h| f.file(h)).and_then(|file| {
                let size = file.len().ok()?;
                let n = if wanted == 0 { size.saturating_sub(offset) } else { wanted as u64 };
                let mut data = vec![0u8; n as usize];
                file.seek(SeekFrom::Start(offset)).ok()?;
                file.read_exact(&mut data).ok()?;
                Some(data)
            });
            let result = match data {
                Some(data) => match crate::state().k32.regions.reserve(None, data.len() as u32) {
                    Some(view) => {
                        if let Some(b) = Buffer::at(view, data.len() as u32) {
                            b.write(&data);
                        }
                        view
                    }
                    None => {
                        *last_error = ERROR_NOT_ENOUGH_MEMORY;
                        0
                    }
                },
                None => {
                    *last_error = ERROR_ACCESS_DENIED;
                    0
                }
            };
            c.ret(5, result);
        }
        "UnmapViewOfFile" => {
            // The view's region is released (zeroed, its address space reused).
            let ok = crate::state().k32.regions.release(c.arg(0));
            c.ret(1, ok as u32)
        }
        "CloseHandle" => {
            let handle = c.arg(0);
            if (MAPPING_HANDLES..MAPPING_HANDLES + HANDLE_RANGE).contains(&handle) {
                let i = (handle - MAPPING_HANDLES) / 4;
                let ok = f.mappings.get_mut(i as usize).and_then(|m| m.take()).is_some();
                c.ret(1, ok as u32);
                return true;
            }
            let ok = f.close(handle);
            if !ok {
                *last_error = ERROR_INVALID_HANDLE;
            }
            c.ret(1, ok as u32);
        }
        "GetFileType" => {
            // The C runtime checks every handle it opens: a disk file (1) for ours; the standard
            // handles (a windowed program on Windows 98 has none) are unknown (0).
            let handle = c.arg(0);
            c.ret(1, if f.file(handle).is_some() { 1 } else { 0 });
        }
        "GetFileAttributesA" => {
            let name = String::from_utf8_lossy(&c.arg_str(0).unwrap_or_default()).into_owned();
            let parts = Files::parts(&name).unwrap_or_default();
            let in_archive = Files::save_part(&parts).and_then(|(save, part)| match f.save(save)? {
                Stored::Archive(path) => save_file::Archive::read_part(&path, part).ok().flatten(),
                Stored::Loose(_) => None,
            });
            let result = match f.locate(&name) {
                _ if in_archive.is_some() => FILE_ATTRIBUTE_ARCHIVE,
                Some(p) if p.is_dir() => FILE_ATTRIBUTE_DIRECTORY,
                Some(_) => FILE_ATTRIBUTE_ARCHIVE,
                None => {
                    *last_error = ERROR_FILE_NOT_FOUND;
                    0xffff_ffff
                }
            };
            c.ret(1, result);
        }
        "FindFirstFileA" => {
            // (pattern, WIN32_FIND_DATAA): the folder's entries matching the last part.
            let pattern = String::from_utf8_lossy(&c.arg_str(0).unwrap_or_default()).into_owned();
            let data = c.arg(1);
            let (folder, wildcard) = match pattern.rfind(['\\', '/']) {
                Some(i) => (&pattern[..i], &pattern[i + 1..]),
                None => ("", pattern.as_str()),
            };
            // The folder's entries from Saves/ and Game/ (Saves/ wins for the same name), plus
            // "." and "..", which Windows lists in every folder but the drive's root.
            let parts = Files::parts(folder);
            let mut entries: Vec<Entry> = Vec::new();
            let mut found_folder = false;
            for i in 0..f.folders.len() {
                let Some(dir) = parts.as_ref().and_then(|p| f.find(i, p)).filter(|d| d.is_dir()) else { continue };
                found_folder = true;
                for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') || entries.iter().any(|e| e.0.eq_ignore_ascii_case(&name)) {
                        continue; // Mac hidden files (.DS_Store) aren't the game's
                    }
                    let meta = e.metadata().ok();
                    let time = meta.as_ref().and_then(|m| m.modified().ok()).map_or(0, filetime);
                    entries.push((name, meta.as_ref().is_some_and(|m| m.is_dir()), meta.map_or(0, |m| m.len()), time));
                }
            }
            // The saves folder also lists each archive's save under the game's name (`3.sav`), with
            // the archive's size and time: the game finds its newest save by that time.
            if parts.as_ref().and_then(|p| p.first()).is_some_and(|first| first.eq_ignore_ascii_case(SAVES_FOLDER)) && parts.as_ref().is_some_and(|p| p.len() == 1) {
                for (save, stored) in save_file::list(f.saves_folder()) {
                    let name = format!("{save}.sav");
                    let Stored::Archive(path) = stored else { continue };
                    let Ok(meta) = std::fs::metadata(&path) else { continue };
                    if !entries.iter().any(|e| e.0.eq_ignore_ascii_case(&name)) {
                        entries.push((name, false, meta.len(), meta.modified().map_or(0, filetime)));
                    }
                }
            }
            if found_folder {
                entries.insert(0, ("..".to_string(), true, 0, 0));
                entries.insert(0, (".".to_string(), true, 0, 0));
            }
            entries.retain(|e| wildcard_match(wildcard, &e.0));
            if crate::state().trace {
                eprintln!("  FindFirstFileA(\"{pattern}\") -> {} entries", entries.len());
            }
            if entries.is_empty() {
                *last_error = if found_folder { ERROR_FILE_NOT_FOUND } else { ERROR_PATH_NOT_FOUND };
                c.ret(2, INVALID_HANDLE_VALUE);
                return true;
            }
            write_find_data(data, &entries[0]);
            f.finds.push(Some((entries, 1)));
            c.ret(2, FIND_HANDLES + 4 * (f.finds.len() as u32 - 1));
        }
        "FindNextFileA" => {
            let (handle, data) = (c.arg(0), c.arg(1));
            let i = handle.wrapping_sub(FIND_HANDLES) / 4;
            let next = f.finds.get_mut(i as usize).and_then(|s| s.as_mut()).and_then(|(entries, next)| {
                let e = entries.get(*next).cloned();
                *next += 1;
                e
            });
            match next {
                Some(e) => {
                    write_find_data(data, &e);
                    c.ret(2, 1);
                }
                None => {
                    *last_error = ERROR_NO_MORE_FILES;
                    c.ret(2, 0);
                }
            }
        }
        "FindClose" => {
            let i = c.arg(0).wrapping_sub(FIND_HANDLES) / 4;
            let ok = f.finds.get_mut(i as usize).and_then(|s| s.take()).is_some();
            c.ret(1, ok as u32);
        }
        "CompareFileTime" => {
            // (FILETIME*, FILETIME*): -1, 0 or 1. The load and save menus sort the saves by time.
            let time = |n: u32| c.arg_at::<Var<u64>>(n).map_or(0, |t| t.get());
            let order = time(0).cmp(&time(1)) as i32;
            c.ret(2, order as u32);
        }
        _ => return false,
    }
    true
}

/// A Mac file time as a Windows FILETIME: 100-nanosecond steps since 1601-01-01 (UTC).
fn filetime(t: std::time::SystemTime) -> u64 {
    let since_1970 = t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    since_1970.as_nanos() as u64 / 100 + 116_444_736_000_000_000
}

/// WIN32_FIND_DATAA (320 bytes): attributes, creation / last access / last write times (all
/// three the Mac's last-write time: the game compares last-write times to find the newest
/// save), size high/low, name.
fn write_find_data(data: u32, (name, is_dir, size, time): &Entry) {
    let (Some(all), Some(found)) = (Buffer::at(data, FIND_DATA_SIZE), bridge::windows::at::<FindData>(data)) else { return };
    all.fill(0);
    found.attributes().set(if *is_dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_ARCHIVE });
    found.creation_time().set(*time);
    found.last_access_time().set(*time);
    found.last_write_time().set(*time);
    found.size_high().set((size >> 32) as u32);
    found.size_low().set(*size as u32);
    if let Some(room) = Buffer::at(bridge::windows::address_of(found.file_name()), MAX_PATH) {
        room.write_str(name.as_bytes());
    }
}

/// Windows wildcards, without regard to case: `*` any run of characters, `?` one character.
/// "*.*" matches every name, also names without a dot (as on Windows).
fn wildcard_match(pattern: &str, name: &str) -> bool {
    if pattern == "*.*" || pattern == "*" {
        return true;
    }
    fn go(p: &[u8], n: &[u8]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some(b'*'), _) => go(&p[1..], n) || (!n.is_empty() && go(p, &n[1..])),
            (Some(b'?'), Some(_)) => go(&p[1..], &n[1..]),
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => go(&p[1..], &n[1..]),
            _ => false,
        }
    }
    go(pattern.as_bytes(), name.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game folder with one original file, and an empty Saves folder, for each test.
    fn folders(name: &str) -> (Files, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("gorky17_files_test_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (game, saves) = (root.join("Game"), root.join("Saves"));
        std::fs::create_dir_all(game.join("dat")).unwrap();
        std::fs::write(game.join("dat/Original.txt"), "original").unwrap();
        (Files::new(game.clone(), saves.clone()), game, saves)
    }

    fn contents(f: &mut Files, handle: u32) -> String {
        let file = f.file(handle).unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        let mut s = String::new();
        file.read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn new_files_go_to_saves_with_their_folders() {
        let (mut f, game, saves) = folders("new");
        let h = f.open("SaveGame\\game.log", true, CREATE_ALWAYS).unwrap();
        f.file(h).unwrap().write_all(b"logged").unwrap();
        assert_eq!(std::fs::read(saves.join("game.log")).unwrap(), b"logged"); // the saves folder is Saves/
        assert!(!game.join("SaveGame").exists());
        // Found again, in any case, with the full Windows path too.
        let again = f.open("C:\\GORKY17\\savegame\\GAME.LOG", false, OPEN_EXISTING).unwrap();
        assert_eq!(contents(&mut f, again), "logged");
        assert_eq!(f.open("SaveGame\\game.log", true, CREATE_NEW), Err(ERROR_FILE_EXISTS));
        assert_eq!(f.open("D:\\elsewhere.txt", true, CREATE_ALWAYS), Err(ERROR_PATH_NOT_FOUND));
        assert_eq!(f.create_folder("SaveGame"), Err(ERROR_ALREADY_EXISTS)); // it is Saves/
    }

    #[test]
    fn locations_are_the_folders_of_dat_with_sprites() {
        let (f, game, _) = folders("locations");
        std::fs::create_dir_all(game.join("dat/01_port")).unwrap();
        std::fs::write(game.join("dat/01_port/sprite.dat"), "sprites").unwrap();
        std::fs::create_dir_all(game.join("dat/Empty")).unwrap();
        assert!(f.location_exists("01_port") && f.location_exists("01_PORT"));
        for name in ["01_port_wybuch", "Empty", "Original.txt", "", "..", "01_port/", "..\\dat\\01_port"] {
            assert!(!f.location_exists(name), "{name}");
        }
    }

    /// The game's save `plain` as it encodes it (each byte XORed with its offset × 0x65).
    fn encoded(plain: &[u8]) -> Vec<u8> {
        plain.iter().enumerate().map(|(i, b)| b ^ (i as u8).wrapping_mul(0x65)).collect()
    }

    /// Writes `data` to the game's file `path` as the game does, and closes it.
    fn write_file(f: &mut Files, path: &str, data: &[u8]) {
        let h = f.open(path, true, CREATE_ALWAYS).unwrap();
        f.file(h).unwrap().write_all(data).unwrap();
        assert!(f.close(h));
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn saves_are_one_archive() {
        let (mut f, _, saves) = folders("archive");
        // A save as the game writes it: the .sav first, then its other files.
        write_file(&mut f, "SaveGame\\3.sav", &encoded(b"Lab\r\n04_city\r\n"));
        write_file(&mut f, "SaveGame\\3.sav.dat", b"data");
        write_file(&mut f, "SaveGame\\3.bmp", b"picture");
        f.store("3", Part::Info, b"saved now".to_vec()).unwrap();
        assert_eq!(names(&saves), ["3 - Lab.sav"]);
        let archive = save_file::Archive::read(&saves.join("3 - Lab.sav")).unwrap();
        assert_eq!(archive.files.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["3.sav", "3.sav.dat", "3.bmp", "3.sav.txt"]);
        // Read back as the game's files.
        let h = f.open("SaveGame\\3.sav.dat", false, OPEN_EXISTING).unwrap();
        assert_eq!((contents(&mut f, h), f.file(h).unwrap().len().unwrap()), ("data".to_string(), 4));
        assert!(f.file(h).unwrap().write_all(b"x").is_err()); // opened for reading
        assert_eq!(f.open("SaveGame\\3.wide.bmp", false, OPEN_EXISTING), Err(ERROR_FILE_NOT_FOUND));
        assert_eq!(f.open("SaveGame\\3.sav", true, CREATE_NEW), Err(ERROR_FILE_EXISTS));
        assert_eq!(f.open("SaveGame\\2.sav", false, OPEN_EXISTING), Err(ERROR_FILE_NOT_FOUND));
        // Saving the slot again starts the archive anew, named after the new name.
        write_file(&mut f, "SaveGame\\3.sav", &encoded(b"Port\r\n01_port\r\n"));
        assert_eq!(names(&saves), ["3 - Port.sav"]);
        assert_eq!(f.open("SaveGame\\3.bmp", false, OPEN_EXISTING), Err(ERROR_FILE_NOT_FOUND));
        // A part opened to change keeps what it had.
        write_file(&mut f, "SaveGame\\3.sav.dat", b"data");
        let h = f.open("SaveGame\\3.sav.dat", true, OPEN_EXISTING).unwrap();
        f.file(h).unwrap().seek(SeekFrom::End(0)).unwrap();
        f.file(h).unwrap().write_all(b"!").unwrap();
        f.close(h);
        assert_eq!(f.save("3").unwrap().read(Part::Data).unwrap(), Some(b"data!".to_vec()));
        // The quick save and the battle autosave.
        write_file(&mut f, "SaveGame\\31.sav", &encoded(b"quick save\r\n"));
        write_file(&mut f, "SaveGame\\battle.sav", &encoded(b"Bulldozer\r\n"));
        assert_eq!(names(&saves), ["3 - Port.sav", "battle.sav", "quick.sav"]);
    }

    #[test]
    fn loose_saves_are_read_until_written() {
        let (mut f, _, saves) = folders("loose");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("2.sav"), encoded(b"Old\r\n")).unwrap();
        std::fs::write(saves.join("2.bmp"), b"old picture").unwrap();
        let h = f.open("SaveGame\\2.bmp", false, OPEN_EXISTING).unwrap();
        assert_eq!(contents(&mut f, h), "old picture");
        write_file(&mut f, "SaveGame\\2.sav", &encoded(b"New\r\n"));
        assert_eq!(names(&saves), ["2 - New.sav", "Backup"]);
        assert_eq!(names(&saves.join("Backup")), ["2.bmp", "2.sav"]);
        assert_eq!(f.open("SaveGame\\2.bmp", false, OPEN_EXISTING), Err(ERROR_FILE_NOT_FOUND));
    }

    #[test]
    fn old_saves_move_up() {
        let (_, _, saves) = folders("old");
        std::fs::create_dir_all(saves.join("savegame")).unwrap();
        for name in ["1.sav", "1.bmp", "2.sav"] {
            std::fs::write(saves.join("savegame").join(name), name).unwrap();
        }
        std::fs::write(saves.join("2.sav"), "newer").unwrap(); // taken: stays behind
        move_old_saves(&saves);
        assert_eq!(std::fs::read_to_string(saves.join("1.sav")).unwrap(), "1.sav");
        assert!(saves.join("1.bmp").is_file());
        assert_eq!(std::fs::read_to_string(saves.join("2.sav")).unwrap(), "newer");
        assert!(saves.join("savegame/2.sav").is_file());
        std::fs::remove_file(saves.join("2.sav")).unwrap();
        move_old_saves(&saves);
        assert!(saves.join("2.sav").is_file() && !saves.join("savegame").exists());
    }

    #[test]
    fn originals_are_copied_before_they_change() {
        let (mut f, game, saves) = folders("copy");
        let h = f.open("dat\\original.txt", true, OPEN_EXISTING).unwrap();
        assert_eq!(contents(&mut f, h), "original"); // the copy starts as the original
        f.file(h).unwrap().write_all(b"!").unwrap();
        assert_eq!(std::fs::read_to_string(game.join("dat/Original.txt")).unwrap(), "original");
        assert_eq!(std::fs::read_to_string(saves.join("dat/Original.txt")).unwrap(), "original!");
        // Truncating starts empty, still without touching the original.
        let t = f.open("dat\\Original.txt", true, TRUNCATE_EXISTING).unwrap();
        assert_eq!(contents(&mut f, t), "");
        assert_eq!(std::fs::read_to_string(game.join("dat/Original.txt")).unwrap(), "original");
    }

    #[test]
    fn delete_and_folders() {
        let (mut f, game, saves) = folders("delete");
        assert_eq!(f.delete("dat\\Original.txt"), Err(ERROR_ACCESS_DENIED));
        assert!(game.join("dat/Original.txt").exists());
        f.open("dat\\Mine.txt", true, CREATE_NEW).unwrap();
        assert_eq!(f.delete("dat\\mine.txt"), Ok(()));
        assert_eq!(f.delete("dat\\mine.txt"), Err(ERROR_FILE_NOT_FOUND));
        assert_eq!(f.create_folder("dat"), Err(ERROR_ALREADY_EXISTS)); // exists in Game/
        assert_eq!(f.create_folder("dat\\new"), Ok(())); // parent only in Game/: fine
        assert!(saves.join("dat/new").is_dir());
        assert_eq!(f.create_folder("no\\such"), Err(ERROR_PATH_NOT_FOUND));
    }

    #[test]
    fn r_files_show_the_sprite_pack() {
        let (mut f, game, saves) = folders("pack");
        // Before the first location, the r-file holds nothing: only its zero name.
        let before = f.open("dat\\r1.dat", false, OPEN_EXISTING).unwrap();
        assert_eq!(f.file(before).unwrap().len().unwrap(), CACHE_NAME_SIZE as u64);
        std::fs::create_dir_all(game.join("dat/01_port")).unwrap();
        std::fs::write(game.join("dat/01_port/sprite.dat"), "sprites").unwrap();
        f.show_sprite_pack(SpritePack { cache_name: b"dat\\01_port\\sprite.kdt".to_vec(), path: "C:\\GORKY17\\dat\\01_port\\sprite.dat".into() });
        let h = f.open("DAT\\R1.DAT", false, OPEN_EXISTING).unwrap();
        let file = f.file(h).unwrap();
        assert_eq!(file.len().unwrap(), 7 + CACHE_NAME_SIZE as u64);
        // The cache name as the game reads it: from 300 bytes before the end.
        file.seek(SeekFrom::End(-(CACHE_NAME_SIZE as i64))).unwrap();
        let mut name = [0u8; 24];
        file.read_exact(&mut name).unwrap();
        assert_eq!(&name, b"dat\\01_port\\sprite.kdt\0\0");
        // The whole r-file, as a view maps it: the pack, then its name, across the boundary.
        file.seek(SeekFrom::Start(3)).unwrap();
        let mut all = Vec::new();
        file.read_to_end(&mut all).unwrap();
        assert_eq!((&all[..8], all.len()), (b"itesdat\\" as &[u8], 4 + CACHE_NAME_SIZE));
        assert_eq!(f.open("dat\\r2.dat", false, OPEN_EXISTING), Err(ERROR_FILE_NOT_FOUND));
        assert!(f.file(h).unwrap().write_all(b"x").is_err());
        assert!(!saves.join("dat").exists());
    }

    #[test]
    fn file_times_are_windows_filetimes() {
        assert_eq!(filetime(std::time::UNIX_EPOCH), 116_444_736_000_000_000);
        let one_second = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1);
        assert_eq!(filetime(one_second), 116_444_736_010_000_000);
    }
}
