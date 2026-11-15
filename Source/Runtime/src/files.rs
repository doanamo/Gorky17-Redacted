//! The game's files: its Windows paths mapped to the Mac's files (decision log, 2026-11-14).
//!
//! Two folders, looked at in this order:
//!   1. `Saves/` (project root): everything the game writes (saves, settings, profiles), so
//!      what it wrote wins over the original;
//!   2. `Game/`: the original game, opened for reading only, never written.
//! The game's current folder is its install folder, so `dat\Common\lang.dat` and
//! `C:\GORKY17\dat\Common\lang.dat` both mean `dat/Common/lang.dat` in those folders. Like on
//! Windows, upper and lower case don't matter.
//!
//! Writing always goes to `Saves/`:
//! - a new file is created there, with any missing folders on its way (the game expects its
//!   `SaveGame` folder to exist, as the installer would have made it);
//! - an original file from `Game/` opened for writing is first copied to `Saves/`, and the copy
//!   is changed ("copy on write"); from then on the copy is the file;
//! - deleting works only on files in `Saves/`: an original can't be deleted (access denied, with
//!   a warning). Only the developer tool at 0x40ff70 deletes files.

use crate::cpu::{Cpu, arg, fill, rd32, read_cstr, stdcall_return, wr32, write_bytes};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The game's install folder as Windows paths name it (what GetModuleFileNameA reports).
pub const INSTALL_FOLDER: &str = "C:\\GORKY17\\";

const INVALID_HANDLE_VALUE: u32 = 0xffff_ffff;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NO_MORE_FILES: u32 = 18;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_FILE_EXISTS: u32 = 80;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_ALREADY_EXISTS: u32 = 183;
const GENERIC_WRITE: u32 = 0x4000_0000;
/// CreateFileA's creation modes.
const CREATE_NEW: u32 = 1;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const OPEN_ALWAYS: u32 = 4;
const TRUNCATE_EXISTING: u32 = 5;
const PAGE_READONLY: u32 = 2;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x20;
/// Handles: open files from FILE_HANDLES, folder searches from FIND_HANDLES, file mappings
/// from MAPPING_HANDLES (index * 4).
const FILE_HANDLES: u32 = 0x0001_0000;
const FIND_HANDLES: u32 = 0x0002_0000;
const MAPPING_HANDLES: u32 = 0x0003_0000;

/// A folder entry as FindFirstFileA reports it: name, is a folder, size, last-write time (FILETIME).
type Entry = (String, bool, u64, u64);

pub struct Files {
    /// Searched in this order: Saves/, then Game/.
    folders: Vec<PathBuf>,
    open: Vec<Option<File>>,
    /// One folder search: the matching entries and the next one to return.
    finds: Vec<Option<(Vec<Entry>, usize)>>,
    /// File mappings: the file handle they map.
    mappings: Vec<Option<u32>>,
    /// File names (lowercase, without folder) CreateFileA reports as not found: the start-up
    /// videos with --skip-intro-videos (main.rs), so the game skips them the way it skips the
    /// ones GOG's version lacks.
    pub hidden: Vec<&'static str>,
}

/// The start-up videos (game_init, f_0040fa10), in the order they play; the new game's
/// cutscene (introkon.asf) is not one of them.
pub const INTRO_VIDEOS: [&str; 3] = ["topware.asf", "logo.asf", "intro.asf"];

impl Files {
    pub fn new(game: PathBuf, saves: PathBuf) -> Files {
        Files { folders: vec![saves, game], open: Vec::new(), finds: Vec::new(), mappings: Vec::new(), hidden: Vec::new() }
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

    /// A file or folder, looked up in Saves/ first, then Game/.
    fn locate(&self, windows_path: &str) -> Option<PathBuf> {
        let parts = Self::parts(windows_path)?;
        self.folders.iter().find_map(|f| Self::find_in(f, &parts))
    }

    /// The Mac path of an existing game file (Saves/ first, then Game/), for code that opens
    /// files itself (FFmpeg for the videos, amstream.rs). Read only.
    pub fn host_path(&self, windows_path: &str) -> Option<PathBuf> {
        self.locate(windows_path).filter(|p| p.is_file())
    }

    /// Where `parts` goes in Saves/: existing folders and files matched without regard to
    /// case, the rest spelled as the game spells it.
    fn saves_path(&self, parts: &[String]) -> PathBuf {
        let mut path = self.folders[0].clone();
        for part in parts {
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
        self.open.push(Some(file));
        Ok(FILE_HANDLES + 4 * (self.open.len() as u32 - 1))
    }

    /// DeleteFileA: only files in Saves/; an original in Game/ can't be deleted.
    pub fn delete(&mut self, windows_path: &str) -> Result<(), u32> {
        let parts = Self::parts(windows_path).ok_or(ERROR_PATH_NOT_FOUND)?;
        if let Some(p) = Self::find_in(&self.folders[0], &parts).filter(|p| p.is_file()) {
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
        if self.folders.iter().any(|f| Self::find_in(f, &parts).is_some()) {
            return Err(ERROR_ALREADY_EXISTS);
        }
        let parent = &parts[..parts.len() - 1];
        if !self.folders.iter().any(|f| Self::find_in(f, parent).is_some_and(|p| p.is_dir())) {
            return Err(ERROR_PATH_NOT_FOUND);
        }
        std::fs::create_dir_all(self.saves_path(&parts)).map_err(|_| ERROR_ACCESS_DENIED)
    }

    fn file(&mut self, handle: u32) -> Option<&mut File> {
        let i = handle.checked_sub(FILE_HANDLES)? / 4;
        self.open.get_mut(i as usize)?.as_mut()
    }
}

/// Runs the file function `function` (a KERNEL32 name). False if it isn't one of these.
pub fn call(c: &mut Cpu, function: &str, last_error: &mut u32) -> bool {
    let f = &mut crate::state().files;
    match function {
        "CreateFileA" => {
            // (name, access, share, security, creation, flags, template)
            let name = String::from_utf8_lossy(&read_cstr(arg(c, 0))).into_owned();
            let (write, disposition) = (arg(c, 1) & GENERIC_WRITE != 0, arg(c, 4));
            let file_name = name.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
            let hidden = !write && f.hidden.contains(&file_name.as_str());
            let opened = if hidden { Err(ERROR_FILE_NOT_FOUND) } else { f.open(&name, write, disposition) };
            let result = opened.unwrap_or_else(|e| {
                *last_error = e;
                INVALID_HANDLE_VALUE
            });
            if crate::state().trace {
                let what = match (result == INVALID_HANDLE_VALUE, *last_error) {
                    (true, ERROR_FILE_NOT_FOUND) if hidden => "not found (hidden: --skip-intro-videos)".to_string(),
                    (true, ERROR_FILE_NOT_FOUND) => "not found".to_string(),
                    (true, e) => format!("error {e}"),
                    (false, _) if write => "opened for writing".to_string(),
                    (false, _) => "opened".to_string(),
                };
                eprintln!("  CreateFileA(\"{name}\") -> {what}");
            }
            stdcall_return(c, 7, result);
        }
        "ReadFile" => {
            // (handle, buffer, bytes to read, bytes read, overlapped)
            let (handle, buffer, wanted, read_out) = (arg(c, 0), arg(c, 1), arg(c, 2), arg(c, 3));
            let Some(file) = f.file(handle) else {
                *last_error = ERROR_INVALID_HANDLE;
                stdcall_return(c, 5, 0);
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
            write_bytes(buffer, &data[..got]);
            drop(data);
            if read_out != 0 {
                wr32(read_out, got as u32);
            }
            stdcall_return(c, 5, 1);
        }
        "WriteFile" => {
            // (handle, buffer, bytes to write, bytes written, overlapped)
            let (handle, buffer, n, written_out) = (arg(c, 0), arg(c, 1), arg(c, 2), arg(c, 3));
            let data: Vec<u8> = (0..n).map(|i| crate::cpu::rd8(buffer + i)).collect();
            let ok = f.file(handle).is_some_and(|file| file.write_all(&data).is_ok());
            drop(data);
            if written_out != 0 {
                wr32(written_out, if ok { n } else { 0 });
            }
            if !ok {
                *last_error = ERROR_ACCESS_DENIED; // a read-only handle, or the disk failed
            }
            stdcall_return(c, 5, ok as u32);
        }
        "SetEndOfFile" => {
            // The file ends at the current position.
            let ok = f.file(arg(c, 0)).is_some_and(|file| file.stream_position().and_then(|p| file.set_len(p)).is_ok());
            if !ok {
                *last_error = ERROR_INVALID_HANDLE;
            }
            stdcall_return(c, 1, ok as u32);
        }
        "FlushFileBuffers" => {
            // Writes go straight to macOS (no buffer of ours), so there's nothing to flush.
            let ok = f.file(arg(c, 0)).is_some();
            stdcall_return(c, 1, ok as u32);
        }
        "DeleteFileA" => {
            let name = String::from_utf8_lossy(&read_cstr(arg(c, 0))).into_owned();
            let result = f.delete(&name);
            if let Err(e) = result {
                *last_error = e;
            }
            stdcall_return(c, 1, result.is_ok() as u32);
        }
        "CreateDirectoryA" => {
            // (name, security)
            let name = String::from_utf8_lossy(&read_cstr(arg(c, 0))).into_owned();
            let result = f.create_folder(&name);
            if let Err(e) = result {
                *last_error = e;
            }
            stdcall_return(c, 2, result.is_ok() as u32);
        }
        "SetFileAttributesA" => {
            // (name, attributes): Mac files have no read-only/hidden/archive flags of Windows'
            // kind; succeeds for an existing file and changes nothing.
            let name = String::from_utf8_lossy(&read_cstr(arg(c, 0))).into_owned();
            let ok = f.locate(&name).is_some();
            if !ok {
                *last_error = ERROR_FILE_NOT_FOUND;
            }
            stdcall_return(c, 2, ok as u32);
        }
        "SetFilePointer" => {
            // (handle, low 32 bits, address of the high 32 bits or 0, from: 0 start, 1 current, 2 end)
            let (handle, low, high_ptr, method) = (arg(c, 0), arg(c, 1), arg(c, 2), arg(c, 3));
            let distance = if high_ptr != 0 { ((rd32(high_ptr) as u64) << 32 | low as u64) as i64 } else { low as i32 as i64 };
            let from = match method {
                0 => SeekFrom::Start(distance as u64),
                1 => SeekFrom::Current(distance),
                _ => SeekFrom::End(distance),
            };
            let result = match f.file(handle).map(|file| file.seek(from)) {
                Some(Ok(pos)) => {
                    if high_ptr != 0 {
                        wr32(high_ptr, (pos >> 32) as u32);
                    }
                    pos as u32
                }
                _ => {
                    *last_error = ERROR_INVALID_HANDLE;
                    0xffff_ffff
                }
            };
            stdcall_return(c, 4, result);
        }
        "GetFileSize" => {
            // (handle, address of the high 32 bits or 0)
            let (handle, high_ptr) = (arg(c, 0), arg(c, 1));
            let size = f.file(handle).and_then(|file| file.metadata().ok()).map(|m| m.len());
            let result = match size {
                Some(size) => {
                    if high_ptr != 0 {
                        wr32(high_ptr, (size >> 32) as u32);
                    }
                    size as u32
                }
                None => {
                    *last_error = ERROR_INVALID_HANDLE;
                    0xffff_ffff
                }
            };
            stdcall_return(c, 2, result);
        }
        "CreateFileMappingA" => {
            // (file, security, protection, size high, size low, name): read-only mappings only.
            let (handle, protection) = (arg(c, 0), arg(c, 2));
            let result = if f.file(handle).is_some() && protection == PAGE_READONLY {
                f.mappings.push(Some(handle));
                MAPPING_HANDLES + 4 * (f.mappings.len() as u32 - 1)
            } else {
                eprintln!("gorky17: CreateFileMappingA({handle:#x}, protection {protection:#x}): only read-only mappings of open files");
                *last_error = ERROR_ACCESS_DENIED;
                0
            };
            stdcall_return(c, 6, result);
        }
        "MapViewOfFile" => {
            // (mapping, access, offset high, offset low, bytes or 0 = to the end): the file's
            // contents copied into a new region of guest memory. For a read-only view that's
            // what the game sees on Windows too.
            let (mapping, offset, wanted) = (arg(c, 0), (arg(c, 2) as u64) << 32 | arg(c, 3) as u64, arg(c, 4));
            let i = mapping.wrapping_sub(MAPPING_HANDLES) / 4;
            let file_handle = f.mappings.get(i as usize).copied().flatten();
            let data = file_handle.and_then(|h| f.file(h)).and_then(|file| {
                let size = file.metadata().ok()?.len();
                let n = if wanted == 0 { size.saturating_sub(offset) } else { wanted as u64 };
                let mut data = vec![0u8; n as usize];
                file.seek(SeekFrom::Start(offset)).ok()?;
                file.read_exact(&mut data).ok()?;
                Some(data)
            });
            let result = match data {
                Some(data) => match crate::state().k32.regions.reserve(None, data.len() as u32) {
                    Some(view) => {
                        write_bytes(view, &data);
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
            stdcall_return(c, 5, result);
        }
        "UnmapViewOfFile" => {
            // The view's region is released (zeroed, its address space reused).
            let ok = crate::state().k32.regions.release(arg(c, 0));
            stdcall_return(c, 1, ok as u32)
        }
        "CloseHandle" => {
            let handle = arg(c, 0);
            if (MAPPING_HANDLES..MAPPING_HANDLES + 0x1_0000).contains(&handle) {
                let i = (handle - MAPPING_HANDLES) / 4;
                let ok = f.mappings.get_mut(i as usize).and_then(|m| m.take()).is_some();
                stdcall_return(c, 1, ok as u32);
                return true;
            }
            let i = handle.wrapping_sub(FILE_HANDLES) / 4;
            let ok = handle >= FILE_HANDLES && f.open.get_mut(i as usize).and_then(|slot| slot.take()).is_some();
            if !ok {
                *last_error = ERROR_INVALID_HANDLE;
            }
            stdcall_return(c, 1, ok as u32);
        }
        "GetFileType" => {
            // The C runtime checks every handle it opens: a disk file (1) for ours; the standard
            // handles (a windowed program on Windows 98 has none) are unknown (0).
            let handle = arg(c, 0);
            stdcall_return(c, 1, if f.file(handle).is_some() { 1 } else { 0 });
        }
        "GetFileAttributesA" => {
            let name = String::from_utf8_lossy(&read_cstr(arg(c, 0))).into_owned();
            let result = match f.locate(&name) {
                Some(p) if p.is_dir() => FILE_ATTRIBUTE_DIRECTORY,
                Some(_) => FILE_ATTRIBUTE_ARCHIVE,
                None => {
                    *last_error = ERROR_FILE_NOT_FOUND;
                    0xffff_ffff
                }
            };
            stdcall_return(c, 1, result);
        }
        "FindFirstFileA" => {
            // (pattern, WIN32_FIND_DATAA): the folder's entries matching the last part.
            let pattern = String::from_utf8_lossy(&read_cstr(arg(c, 0))).into_owned();
            let data = arg(c, 1);
            let (folder, wildcard) = match pattern.rfind(['\\', '/']) {
                Some(i) => (&pattern[..i], &pattern[i + 1..]),
                None => ("", pattern.as_str()),
            };
            // The folder's entries from Saves/ and Game/ (Saves/ wins for the same name), plus
            // "." and "..", which Windows lists in every folder but the drive's root.
            let parts = Files::parts(folder);
            let mut entries: Vec<Entry> = Vec::new();
            let mut found_folder = false;
            for root in &f.folders {
                let Some(dir) = parts.as_ref().and_then(|p| Files::find_in(root, p)).filter(|d| d.is_dir()) else { continue };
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
                stdcall_return(c, 2, INVALID_HANDLE_VALUE);
                return true;
            }
            write_find_data(data, &entries[0]);
            f.finds.push(Some((entries, 1)));
            stdcall_return(c, 2, FIND_HANDLES + 4 * (f.finds.len() as u32 - 1));
        }
        "FindNextFileA" => {
            let (handle, data) = (arg(c, 0), arg(c, 1));
            let i = handle.wrapping_sub(FIND_HANDLES) / 4;
            let next = f.finds.get_mut(i as usize).and_then(|s| s.as_mut()).and_then(|(entries, next)| {
                let e = entries.get(*next).cloned();
                *next += 1;
                e
            });
            match next {
                Some(e) => {
                    write_find_data(data, &e);
                    stdcall_return(c, 2, 1);
                }
                None => {
                    *last_error = ERROR_NO_MORE_FILES;
                    stdcall_return(c, 2, 0);
                }
            }
        }
        "FindClose" => {
            let i = arg(c, 0).wrapping_sub(FIND_HANDLES) / 4;
            let ok = f.finds.get_mut(i as usize).and_then(|s| s.take()).is_some();
            stdcall_return(c, 1, ok as u32);
        }
        "CompareFileTime" => {
            // (FILETIME*, FILETIME*): -1, 0 or 1. The load and save menus sort the saves by time.
            let time = |a: u32| (crate::cpu::rd32(a.wrapping_add(4)) as u64) << 32 | crate::cpu::rd32(a) as u64;
            let order = time(arg(c, 0)).cmp(&time(arg(c, 1))) as i32;
            stdcall_return(c, 2, order as u32);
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
    fill(data, 320, 0);
    wr32(data, if *is_dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_ARCHIVE });
    for at in [4, 12, 20] {
        wr32(data + at, *time as u32);
        wr32(data + at + 4, (*time >> 32) as u32);
    }
    wr32(data + 28, (size >> 32) as u32);
    wr32(data + 32, *size as u32);
    let bytes = name.as_bytes();
    write_bytes(data + 44, &bytes[..bytes.len().min(259)]);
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
        let h = f.open("SaveGame\\1.sav", true, CREATE_ALWAYS).unwrap();
        f.file(h).unwrap().write_all(b"saved").unwrap();
        assert_eq!(std::fs::read(saves.join("SaveGame/1.sav")).unwrap(), b"saved");
        assert!(!game.join("SaveGame").exists());
        // Found again, in any case, with the full Windows path too.
        let again = f.open("C:\\GORKY17\\savegame\\1.SAV", false, OPEN_EXISTING).unwrap();
        assert_eq!(contents(&mut f, again), "saved");
        assert_eq!(f.open("SaveGame\\1.sav", true, CREATE_NEW), Err(ERROR_FILE_EXISTS));
        assert_eq!(f.open("SaveGame\\2.sav", false, OPEN_EXISTING), Err(ERROR_FILE_NOT_FOUND));
        assert_eq!(f.open("D:\\elsewhere.txt", true, CREATE_ALWAYS), Err(ERROR_PATH_NOT_FOUND));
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
    fn file_times_are_windows_filetimes() {
        assert_eq!(filetime(std::time::UNIX_EPOCH), 116_444_736_000_000_000);
        let one_second = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1);
        assert_eq!(filetime(one_second), 116_444_736_010_000_000);
    }
}
