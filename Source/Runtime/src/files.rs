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
//! Writing isn't connected yet: opening for writing is refused (and logged) until the game
//! first needs it; it will create the file in `Saves/`.

use crate::cpu::{Cpu, arg, fill, rd32, read_cstr, stdcall_return, wr32, write_bytes};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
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
const GENERIC_WRITE: u32 = 0x4000_0000;
const PAGE_READONLY: u32 = 2;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x20;
/// Handles: open files from FILE_HANDLES, folder searches from FIND_HANDLES, file mappings
/// from MAPPING_HANDLES (index * 4).
const FILE_HANDLES: u32 = 0x0001_0000;
const FIND_HANDLES: u32 = 0x0002_0000;
const MAPPING_HANDLES: u32 = 0x0003_0000;

pub struct Files {
    /// Searched in this order: Saves/, then Game/.
    folders: Vec<PathBuf>,
    open: Vec<Option<File>>,
    /// One folder search: the matching entries (name, is folder, size) and the next one to return.
    finds: Vec<Option<(Vec<(String, bool, u64)>, usize)>>,
    /// File mappings: the file handle they map.
    mappings: Vec<Option<u32>>,
}

impl Files {
    pub fn new(game: PathBuf, saves: PathBuf) -> Files {
        Files { folders: vec![saves, game], open: Vec::new(), finds: Vec::new(), mappings: Vec::new() }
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
            let access = arg(c, 1);
            if access & GENERIC_WRITE != 0 {
                eprintln!("gorky17: CreateFileA(\"{name}\") for writing: refused (writing to Saves/ comes later)");
                *last_error = ERROR_ACCESS_DENIED;
                stdcall_return(c, 7, INVALID_HANDLE_VALUE);
                return true;
            }
            let opened = f.locate(&name).filter(|p| p.is_file()).and_then(|p| File::open(p).ok());
            let result = match opened {
                Some(file) => {
                    f.open.push(Some(file));
                    FILE_HANDLES + 4 * (f.open.len() as u32 - 1)
                }
                None => {
                    *last_error = ERROR_FILE_NOT_FOUND;
                    INVALID_HANDLE_VALUE
                }
            };
            if crate::state().trace {
                eprintln!("  CreateFileA(\"{name}\") -> {}", if result == INVALID_HANDLE_VALUE { "not found" } else { "opened" });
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
            let mut entries: Vec<(String, bool, u64)> = Vec::new();
            let mut found_folder = false;
            for root in &f.folders {
                let Some(dir) = parts.as_ref().and_then(|p| Files::find_in(root, p)).filter(|d| d.is_dir()) else { continue };
                found_folder = true;
                for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') || entries.iter().any(|(n, _, _)| n.eq_ignore_ascii_case(&name)) {
                        continue; // Mac hidden files (.DS_Store) aren't the game's
                    }
                    let meta = e.metadata().ok();
                    entries.push((name, meta.as_ref().is_some_and(|m| m.is_dir()), meta.map_or(0, |m| m.len())));
                }
            }
            if found_folder {
                entries.insert(0, ("..".to_string(), true, 0));
                entries.insert(0, (".".to_string(), true, 0));
            }
            entries.retain(|(n, _, _)| wildcard_match(wildcard, n));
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
        _ => return false,
    }
    true
}

/// WIN32_FIND_DATAA (320 bytes): attributes, three times (left 0), size high/low, name.
fn write_find_data(data: u32, (name, is_dir, size): &(String, bool, u64)) {
    fill(data, 320, 0);
    wr32(data, if *is_dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_ARCHIVE });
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
