//! The Windows registry (ADVAPI32: RegCreateKeyExA, RegQueryValueExA, RegSetValueExA,
//! RegCloseKey), kept in a text file in `Saves/`: `Saves/Registry.reg`.
//!
//! The game keeps its settings in two keys (Source/Runtime/RESULTS.md, "The registry"):
//! - `HKEY_LOCAL_MACHINE\Software\Metropolis\G17`: what the installer wrote: `src` (the install
//!   folder: without it the game stops with "Game not installed!") and `dst`; the game itself
//!   adds `rlist`.
//! - `HKEY_CURRENT_USER\Software\Metropolis\G17`: the player's options (gamma, volumes, shadows,
//!   the display mode `rmode`, ...), all written by the game.
//!
//! How it's done here:
//! - Until the game writes anything, the registry holds what GOG's installer writes
//!   (Game/goggame-*.script): both keys, `src` and `dst` set to the install folder.
//! - The file is in Windows' own `.reg` format (REGEDIT4), so it can be read and edited by hand:
//!   `"name"="text"`, `"name"=dword:00000001`, `"name"=hex:01,02`.
//! - It's written whenever the game closes a key it changed (the game opens a key, sets its
//!   values, closes it), so settings survive a crash.
//! - Key and value names don't care about case, as on Windows.

use crate::cpu::{Cpu, arg, rd32, read_cstr, stdcall_return, wr32, write_bytes};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

const HKEY_CURRENT_USER: u32 = 0x8000_0001;
const HKEY_LOCAL_MACHINE: u32 = 0x8000_0002;
const ROOTS: [(u32, &str); 2] = [(HKEY_CURRENT_USER, "HKEY_CURRENT_USER"), (HKEY_LOCAL_MACHINE, "HKEY_LOCAL_MACHINE")];
/// Handles of opened keys: KEY_HANDLES + 4 * index (apart from files.rs' handles).
const KEY_HANDLES: u32 = 0x0004_0000;

const ERROR_SUCCESS: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_MORE_DATA: u32 = 234;
const REG_CREATED_NEW_KEY: u32 = 1;
const REG_OPENED_EXISTING_KEY: u32 = 2;
pub const REG_SZ: u32 = 1;
pub const REG_BINARY: u32 = 3;
pub const REG_DWORD: u32 = 4;

/// The game's key, as GOG's installer names it.
const GAME_KEY: &str = "SOFTWARE\\Metropolis\\G17";

/// Our own settings (not the game's): the window's size, kept in the same file under a key of
/// its own in the game's, which the game never touches (it uses only the four functions above,
/// by name).
const PORT_KEY: &str = "HKEY_CURRENT_USER\\SOFTWARE\\Metropolis\\G17\\Mac";

/// The one registry, shared by the game thread (the ADVAPI32 calls) and the window's thread
/// (our settings), so each writes the whole file with the other's values in it.
static SHARED: OnceLock<Mutex<Registry>> = OnceLock::new();

/// Starts the registry kept in `file` (see `Registry::new`); before the game runs.
pub fn start(file: PathBuf, install_folder: &str) {
    SHARED.set(Mutex::new(Registry::new(file, install_folder))).ok();
}

fn shared() -> MutexGuard<'static, Registry> {
    SHARED.get().expect("registry not started").lock().unwrap_or_else(|e| e.into_inner())
}

/// Our setting `name` (a number), if it is there.
pub fn port_setting(name: &str) -> Option<u32> {
    let r = SHARED.get()?.lock().ok()?;
    let key = r.keys.iter().find(|k| k.name.eq_ignore_ascii_case(PORT_KEY))?;
    let (_, kind, data) = key.values.iter().find(|v| v.0.eq_ignore_ascii_case(name))?;
    (*kind == REG_DWORD && data.len() == 4).then(|| u32::from_le_bytes(data[..4].try_into().unwrap()))
}

/// Sets our settings (name, number) and writes the file once.
pub fn set_port_settings(settings: &[(&str, u32)]) {
    let Some(shared) = SHARED.get() else { return };
    let mut r = shared.lock().unwrap_or_else(|e| e.into_inner());
    let k = r.key_index(PORT_KEY, true).unwrap();
    for &(name, value) in settings {
        let data = value.to_le_bytes().to_vec();
        match r.keys[k].values.iter_mut().find(|v| v.0.eq_ignore_ascii_case(name)) {
            Some(v) => (v.1, v.2) = (REG_DWORD, data),
            None => r.keys[k].values.push((name.to_string(), REG_DWORD, data)),
        }
    }
    r.save();
}

struct Key {
    /// The full name as first written: `HKEY_CURRENT_USER\Software\Metropolis\G17`.
    name: String,
    /// (name, type, data). "" is the key's default value.
    values: Vec<(String, u32, Vec<u8>)>,
}

pub struct Registry {
    file: PathBuf,
    keys: Vec<Key>,
    /// Opened keys: the index into `keys`.
    open: Vec<Option<usize>>,
    changed: bool,
    /// Lines of the file that couldn't be read, for the tests.
    pub warnings: u32,
}

impl Registry {
    /// The registry kept in `file`: read from it if it exists, else what the installer writes,
    /// with `install_folder` (a Windows path) as `src` and `dst`.
    pub fn new(file: PathBuf, install_folder: &str) -> Registry {
        let mut r = Registry { file, keys: Vec::new(), open: Vec::new(), changed: false, warnings: 0 };
        match std::fs::read(&r.file) {
            Ok(text) => r.parse(&text),
            Err(_) => {
                let folder = install_folder.trim_end_matches('\\').as_bytes();
                let machine = r.key_index(&format!("HKEY_LOCAL_MACHINE\\{GAME_KEY}"), true).unwrap();
                for name in ["dst", "src"] {
                    r.keys[machine].values.push((name.to_string(), REG_SZ, [folder, b"\0"].concat()));
                }
                r.key_index(&format!("HKEY_CURRENT_USER\\{GAME_KEY}"), true);
            }
        }
        r
    }

    /// The key named `name` (full name, any case); created if `create`.
    fn key_index(&mut self, name: &str, create: bool) -> Option<usize> {
        let name = name.trim_end_matches('\\');
        if let Some(i) = self.keys.iter().position(|k| k.name.eq_ignore_ascii_case(name)) {
            return Some(i);
        }
        if !create {
            return None;
        }
        self.keys.push(Key { name: name.to_string(), values: Vec::new() });
        Some(self.keys.len() - 1)
    }

    /// RegCreateKeyExA: opens (or creates) `sub` under the open key or root `parent`.
    /// Returns the new handle and whether the key was created.
    pub fn create_key(&mut self, parent: u32, sub: &str) -> Option<(u32, bool)> {
        let parent_name = match ROOTS.iter().find(|r| r.0 == parent) {
            Some(r) => r.1.to_string(),
            None => self.keys[self.opened(parent)?].name.clone(),
        };
        let name = if sub.is_empty() { parent_name } else { format!("{parent_name}\\{}", sub.trim_matches('\\')) };
        let existed = self.key_index(&name, false).is_some();
        let i = self.key_index(&name, true)?;
        if !existed {
            self.changed = true;
        }
        self.open.push(Some(i));
        Some((KEY_HANDLES + 4 * (self.open.len() as u32 - 1), !existed))
    }

    fn opened(&self, handle: u32) -> Option<usize> {
        let i = handle.checked_sub(KEY_HANDLES)? / 4;
        *self.open.get(i as usize)?
    }

    /// RegCloseKey: writes the file if anything changed. False for an unknown handle.
    pub fn close_key(&mut self, handle: u32) -> bool {
        let Some(slot) = handle.checked_sub(KEY_HANDLES).and_then(|i| self.open.get_mut(i as usize / 4)) else { return false };
        if slot.take().is_none() {
            return false;
        }
        if self.changed {
            self.save();
        }
        true
    }

    /// RegSetValueExA. False for an unknown handle.
    pub fn set_value(&mut self, handle: u32, name: &str, kind: u32, data: &[u8]) -> bool {
        let Some(k) = self.opened(handle) else { return false };
        let values = &mut self.keys[k].values;
        match values.iter_mut().find(|v| v.0.eq_ignore_ascii_case(name)) {
            Some(v) => (v.1, v.2) = (kind, data.to_vec()),
            None => values.push((name.to_string(), kind, data.to_vec())),
        }
        self.changed = true;
        true
    }

    /// RegQueryValueExA: the value's type and data. Err(error code) if there is none.
    pub fn query_value(&self, handle: u32, name: &str) -> Result<(u32, &[u8]), u32> {
        let k = self.opened(handle).ok_or(ERROR_INVALID_HANDLE)?;
        let v = self.keys[k].values.iter().find(|v| v.0.eq_ignore_ascii_case(name)).ok_or(ERROR_FILE_NOT_FOUND)?;
        Ok((v.1, &v.2))
    }

    /// The registry as a REGEDIT4 file.
    fn to_text(&self) -> Vec<u8> {
        let mut out = b"REGEDIT4\r\n".to_vec();
        for k in &self.keys {
            out.extend_from_slice(format!("\r\n[{}]\r\n", k.name).as_bytes());
            for (name, kind, data) in &k.values {
                if name.is_empty() {
                    out.push(b'@');
                } else {
                    out.extend_from_slice(&quote(name.as_bytes()));
                }
                out.push(b'=');
                let text = data.strip_suffix(b"\0").filter(|t| !t.contains(&0));
                match (*kind, text) {
                    (REG_SZ, Some(t)) => out.extend_from_slice(&quote(t)),
                    (REG_DWORD, _) if data.len() == 4 => {
                        let d = u32::from_le_bytes(data[..4].try_into().unwrap());
                        out.extend_from_slice(format!("dword:{d:08x}").as_bytes());
                    }
                    _ => {
                        let prefix = if *kind == REG_BINARY { "hex:".to_string() } else { format!("hex({kind:x}):") };
                        let bytes: Vec<String> = data.iter().map(|b| format!("{b:02x}")).collect();
                        out.extend_from_slice((prefix + &bytes.join(",")).as_bytes());
                    }
                }
                out.extend_from_slice(b"\r\n");
            }
        }
        out
    }

    /// Reads a REGEDIT4 file (the lines `to_text` writes; a line it can't read is a warning).
    fn parse(&mut self, text: &[u8]) {
        let mut key = None;
        for line in text.split(|&b| b == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if line.is_empty() || line == b"REGEDIT4" || line.starts_with(b";") {
                continue;
            }
            if let Some(name) = line.strip_prefix(b"[").and_then(|l| l.strip_suffix(b"]")) {
                key = self.key_index(&String::from_utf8_lossy(name), true);
                continue;
            }
            match (key, parse_value(line)) {
                (Some(k), Some(v)) => self.keys[k].values.push(v),
                _ => {
                    self.warnings += 1;
                    eprintln!("gorky17: warning: {}: cannot read the line {:?}", self.file.display(), String::from_utf8_lossy(line));
                }
            }
        }
    }

    fn save(&mut self) {
        let result = (|| {
            if let Some(folder) = self.file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            // A new file, then renamed over the old one: a crash never leaves half a file.
            let new = self.file.with_extension("reg.new");
            std::fs::write(&new, self.to_text())?;
            std::fs::rename(&new, &self.file)
        })();
        match result {
            Ok(()) => self.changed = false,
            Err(e) => eprintln!("gorky17: warning: cannot write {}: {e}", self.file.display()),
        }
    }
}

/// `"text"`, with `\` and `"` escaped as in .reg files.
fn quote(text: &[u8]) -> Vec<u8> {
    let mut out = vec![b'"'];
    for &b in text {
        if b == b'\\' || b == b'"' {
            out.push(b'\\');
        }
        out.push(b);
    }
    out.push(b'"');
    out
}

/// A quoted string at the start of `s`: its text and the rest of `s` after it.
fn unquote(s: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let mut text = Vec::new();
    let mut i = 1;
    if s.first() != Some(&b'"') {
        return None;
    }
    while i < s.len() {
        match s[i] {
            b'\\' if i + 1 < s.len() => {
                text.push(s[i + 1]);
                i += 2;
            }
            b'"' => return Some((text, &s[i + 1..])),
            b => {
                text.push(b);
                i += 1;
            }
        }
    }
    None
}

/// One `name=value` line.
fn parse_value(line: &[u8]) -> Option<(String, u32, Vec<u8>)> {
    let (name, rest) = match line.strip_prefix(b"@") {
        Some(rest) => (Vec::new(), rest),
        None => unquote(line)?,
    };
    let value = rest.strip_prefix(b"=")?;
    let name = String::from_utf8_lossy(&name).into_owned();
    if value.starts_with(b"\"") {
        let (text, after) = unquote(value)?;
        return after.is_empty().then(|| (name, REG_SZ, [text.as_slice(), b"\0"].concat()));
    }
    let value = std::str::from_utf8(value).ok()?;
    if let Some(d) = value.strip_prefix("dword:") {
        return Some((name, REG_DWORD, u32::from_str_radix(d, 16).ok()?.to_le_bytes().to_vec()));
    }
    let (kind, bytes) = if let Some(b) = value.strip_prefix("hex:") {
        (REG_BINARY, b)
    } else {
        let (kind, b) = value.strip_prefix("hex(")?.split_once("):")?;
        (u32::from_str_radix(kind, 16).ok()?, b)
    };
    let data = if bytes.is_empty() { Some(Vec::new()) } else { bytes.split(',').map(|b| u8::from_str_radix(b.trim(), 16).ok()).collect() };
    Some((name, kind, data?))
}

/// Runs the registry function `name` ("ADVAPI32.DLL!RegCloseKey"). False if it isn't one.
pub fn call(c: &mut Cpu, name: &str) -> bool {
    let Some(function) = name.strip_prefix("ADVAPI32.DLL!") else { return false };
    let mut guard = shared();
    let r = &mut *guard;
    let text = |a: u32| if a == 0 { String::new() } else { String::from_utf8_lossy(&read_cstr(a)).into_owned() };
    match function {
        "RegCreateKeyExA" => {
            // (parent, sub key, reserved, class, options, access, security, result, disposition)
            let (parent, sub, result, disposition) = (arg(c, 0), text(arg(c, 1)), arg(c, 7), arg(c, 8));
            let status = match r.create_key(parent, &sub) {
                Some((handle, created)) => {
                    wr32(result, handle);
                    if disposition != 0 {
                        wr32(disposition, if created { REG_CREATED_NEW_KEY } else { REG_OPENED_EXISTING_KEY });
                    }
                    ERROR_SUCCESS
                }
                None => ERROR_INVALID_HANDLE,
            };
            if crate::state().trace {
                eprintln!("  RegCreateKeyExA({parent:#x}, \"{sub}\") -> {status}");
            }
            stdcall_return(c, 9, status);
        }
        "RegCloseKey" => {
            let ok = r.close_key(arg(c, 0));
            stdcall_return(c, 1, if ok { ERROR_SUCCESS } else { ERROR_INVALID_HANDLE });
        }
        "RegSetValueExA" => {
            // (key, name, reserved, type, data, size)
            let (handle, name, kind, data, size) = (arg(c, 0), text(arg(c, 1)), arg(c, 3), arg(c, 4), arg(c, 5));
            let bytes: Vec<u8> = (0..size).map(|i| crate::cpu::rd8(data + i)).collect();
            let ok = r.set_value(handle, &name, kind, &bytes);
            drop(bytes);
            if crate::state().trace {
                eprintln!("  RegSetValueExA(\"{name}\", type {kind}, {size} bytes)");
            }
            stdcall_return(c, 6, if ok { ERROR_SUCCESS } else { ERROR_INVALID_HANDLE });
        }
        "RegQueryValueExA" => {
            // (key, name, reserved, type out, data out, size in/out): without a data buffer it
            // reports only the type and size; a buffer that is too small gets ERROR_MORE_DATA.
            let (handle, name, type_out, data_out, size_io) = (arg(c, 0), text(arg(c, 1)), arg(c, 3), arg(c, 4), arg(c, 5));
            let status = match r.query_value(handle, &name) {
                Ok((kind, data)) => {
                    if type_out != 0 {
                        wr32(type_out, kind);
                    }
                    let room = if size_io != 0 { rd32(size_io) } else { 0 };
                    let status = if data_out != 0 && (data.len() as u32) > room {
                        ERROR_MORE_DATA
                    } else {
                        if data_out != 0 {
                            write_bytes(data_out, data);
                        }
                        ERROR_SUCCESS
                    };
                    if size_io != 0 {
                        wr32(size_io, data.len() as u32);
                    }
                    status
                }
                Err(e) => e,
            };
            if crate::state().trace {
                eprintln!("  RegQueryValueExA(\"{name}\") -> {status}");
            }
            stdcall_return(c, 6, status);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gorky17_registry_test_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("Registry.reg")
    }

    #[test]
    fn our_own_setting_shares_the_file_with_the_games() {
        let f = file("port");
        start(f.clone(), "C:\\GORKY17\\");
        assert_eq!(port_setting("width"), None);
        set_port_settings(&[("width", 960), ("x", (-30i32) as u32)]);
        set_port_settings(&[("width", 1280)]); // replaced, not added
        assert_eq!(port_setting("Width"), Some(1280));
        assert_eq!(port_setting("x").map(|v| v as i32), Some(-30));
        // The game's own calls see and write the same registry; the file holds both.
        {
            let mut r = shared();
            let (k, _) = r.create_key(HKEY_CURRENT_USER, "Software\\Metropolis\\G17").unwrap();
            r.set_value(k, "shadow", REG_DWORD, &1u32.to_le_bytes());
            r.close_key(k);
        }
        let text = String::from_utf8(std::fs::read(&f).unwrap()).unwrap();
        assert!(text.contains("[HKEY_CURRENT_USER\\SOFTWARE\\Metropolis\\G17\\Mac]\r\n\"width\"=dword:00000500\r\n"), "{text}");
        assert!(text.contains("\"shadow\"=dword:00000001"), "{text}");
        assert_eq!(text.matches("dword:00000500").count(), 1);
    }

    #[test]
    fn starts_with_what_the_installer_writes() {
        let mut r = Registry::new(file("installer"), "C:\\GORKY17\\");
        let (k, _) = r.create_key(HKEY_LOCAL_MACHINE, "Software\\Metropolis\\G17").unwrap();
        assert_eq!(r.query_value(k, "SRC"), Ok((REG_SZ, &b"C:\\GORKY17\0"[..])));
        assert_eq!(r.query_value(k, "gamma"), Err(ERROR_FILE_NOT_FOUND));
        assert!(r.close_key(k));
        assert!(!r.file.exists()); // nothing changed: nothing written
    }

    #[test]
    fn values_survive_in_the_file() {
        let f = file("roundtrip");
        let mut r = Registry::new(f.clone(), "C:\\GORKY17\\");
        let (k, created) = r.create_key(HKEY_CURRENT_USER, "Software\\Metropolis\\G17").unwrap();
        assert!(!created); // the installer made it
        r.set_value(k, "shadow", REG_DWORD, &1u32.to_le_bytes());
        r.set_value(k, "gamma", REG_SZ, b"1.0\0");
        r.set_value(k, "rmode", REG_BINARY, &[0, 0x7f, 0xff]);
        r.set_value(k, "odd \"name\"", REG_SZ, b"a\\b\0");
        assert!(r.close_key(k));
        assert!(!r.close_key(k)); // not twice
        let text = String::from_utf8(std::fs::read(&f).unwrap()).unwrap();
        assert!(text.contains("\"shadow\"=dword:00000001\r\n"), "{text}");
        assert!(text.contains("\"rmode\"=hex:00,7f,ff\r\n"), "{text}");
        assert!(text.contains("\"src\"=\"C:\\\\GORKY17\"\r\n"), "{text}");

        let mut again = Registry::new(f, "unused");
        let (k, _) = again.create_key(HKEY_CURRENT_USER, "SOFTWARE\\metropolis\\g17").unwrap();
        assert_eq!(again.query_value(k, "Shadow"), Ok((REG_DWORD, &1u32.to_le_bytes()[..])));
        assert_eq!(again.query_value(k, "gamma"), Ok((REG_SZ, &b"1.0\0"[..])));
        assert_eq!(again.query_value(k, "rmode"), Ok((REG_BINARY, &[0, 0x7f, 0xff][..])));
        assert_eq!(again.query_value(k, "odd \"name\""), Ok((REG_SZ, &b"a\\b\0"[..])));
        assert_eq!(again.warnings, 0);
    }

    #[test]
    fn bad_handles_and_lines() {
        let f = file("bad");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, "REGEDIT4\r\n\r\n[HKEY_CURRENT_USER\\X]\r\n\"a\"=dword:zz\r\n\"b\"=hex(7):41,00\r\n").unwrap();
        let mut r = Registry::new(f, "C:\\GORKY17\\");
        assert_eq!(r.warnings, 1);
        let (k, _) = r.create_key(HKEY_CURRENT_USER, "X").unwrap();
        assert_eq!(r.query_value(k, "b"), Ok((7, &b"A\0"[..])));
        assert_eq!(r.query_value(0x1234, "b"), Err(ERROR_INVALID_HANDLE));
        assert_eq!(r.create_key(0x1234, "Y"), None);
        let (sub, created) = r.create_key(k, "Sub").unwrap(); // under an opened key
        assert!(created);
        assert_eq!(r.keys[r.opened(sub).unwrap()].name, "HKEY_CURRENT_USER\\X\\Sub");
    }
}
