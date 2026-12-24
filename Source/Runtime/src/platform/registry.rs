//! The Windows registry (ADVAPI32: RegCreateKeyExA, RegQueryValueExA, RegSetValueExA,
//! RegCloseKey), kept in a readable text file, `Saves/Registry.ini`, with the port's own
//! remembered state (the window). The player's settings are elsewhere (settings.rs).
//!
//! The game keeps its settings in two keys (Runtime/Platform.md, "The registry"):
//! - `HKEY_LOCAL_MACHINE\Software\Metropolis\G17`: what the installer wrote: `src` (the install
//!   folder: without it the game stops with "Game not installed!") and `dst`; the game itself
//!   adds `rlist`.
//! - `HKEY_CURRENT_USER\Software\Metropolis\G17`: the player's options (gamma, volumes, shadows,
//!   the display mode `rmode`, ...), all written by the game.
//!
//! How it's done here:
//! - Until the game writes anything, the registry holds what GOG's installer writes
//!   (Game/goggame-*.script): both keys, `src` and `dst` set to the install folder; they are
//!   added to a file that lacks them. A `Registry.reg` (REGEDIT4) of older builds beside the
//!   file is read when the file is missing: it is renamed `Registry.reg.imported` when the
//!   file is first written.
//! - Each key is an INI section: the game's two as `[Game]` and `[Install]`, ours as `[Window]`,
//!   any other by its full name. Values are `name = 123` (a DWORD, signed), `name = "text"` (a
//!   string of printable ASCII, the quotes' insides as they are) or `name = hex:01,02` (anything
//!   else; `hex(7):` for other types). A name with spaces at its ends or `=` in it is quoted as
//!   in .reg files, `@` is the key's default value.
//! - The file is written whole, with comments, whenever the game closes a key it changed (the
//!   game opens a key, sets its values, closes it), so settings survive a crash, and when the
//!   window's settings change. Never at start: a run that changes nothing writes nothing.
//! - Key and value names don't care about case, as on Windows.

use bridge::windows::errors::{ERROR_FILE_NOT_FOUND, ERROR_INVALID_HANDLE, ERROR_MORE_DATA, ERROR_SUCCESS};
use bridge::windows::registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_BINARY, REG_CREATED_NEW_KEY, REG_DWORD, REG_OPENED_EXISTING_KEY, REG_SZ};
use bridge::Var;
use bridge::windows::WinCall;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

const ROOTS: [(u32, &str); 2] = [(HKEY_CURRENT_USER, "HKEY_CURRENT_USER"), (HKEY_LOCAL_MACHINE, "HKEY_LOCAL_MACHINE")];
/// Handles of opened keys: KEY_HANDLES + 4 * index (apart from files.rs' handles).
const KEY_HANDLES: u32 = 0x0004_0000;

/// The game's key, as GOG's installer names it.
const GAME_KEY: &str = "SOFTWARE\\Metropolis\\G17";

/// Our own settings (not the game's): the window's size, kept under a key of its own in the
/// game's, which the game never touches (it uses only the four functions above, by name).
const PORT_KEY: &str = "HKEY_CURRENT_USER\\SOFTWARE\\Metropolis\\G17\\Mac";

/// The keys with a section name of their own, in the file's order: (section, key, comment).
const SECTIONS: [(&str, &str, &str); 3] = [
    ("Window", PORT_KEY, "The window as the last run left it: width and position in points, fullscreen 1 or 0 (kept by the port)"),
    ("Game", "HKEY_CURRENT_USER\\SOFTWARE\\Metropolis\\G17", "The game's own options, from its Options menu (its registry key HKEY_CURRENT_USER\\Software\\Metropolis\\G17)"),
    ("Install", "HKEY_LOCAL_MACHINE\\SOFTWARE\\Metropolis\\G17", "What GOG's installer writes (HKEY_LOCAL_MACHINE\\Software\\Metropolis\\G17): src is the game's folder as the game sees it"),
];

/// Comments for the game's values whose meaning is known.
const VALUE_NOTES: [(&str, &str); 7] = [
    ("gamma", "Brightness (gamma)"),
    ("sound", "Sound effects on (1) or off (0); music and speech go on"),
    ("mvolume", "Effects volume, 0-100"),
    ("cvolume", "Music volume, 0-100"),
    ("vvolume", "Speech volume, 0-100"),
    ("rmode", "The driver dialog's last choice (preselected there)"),
    ("src", "Without it the game says \"Game not installed!\"; videos are read from its avi folder"),
];

/// The file that older builds kept the registry in, read when the file is missing.
const OLD_FILE: &str = "Registry.reg";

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
    /// An older build's `Registry.reg`, imported when `file` is missing.
    old_file: PathBuf,
    keys: Vec<Key>,
    /// Opened keys: the index into `keys`.
    open: Vec<Option<usize>>,
    changed: bool,
    /// Lines of the file that couldn't be read, for the tests.
    pub warnings: u32,
}

impl Registry {
    /// The registry kept in `file`: read from it if it exists, else from an older build's
    /// `Registry.reg` beside it, with what the installer writes added where they lack it
    /// (`install_folder`, a Windows path, as `src` and `dst`).
    pub fn new(file: PathBuf, install_folder: &str) -> Registry {
        let old_file = file.with_file_name(OLD_FILE);
        let mut r = Registry { file, old_file, keys: Vec::new(), open: Vec::new(), changed: false, warnings: 0 };
        if let Ok(text) = std::fs::read(&r.file) {
            r.parse(&text);
        } else if let Ok(text) = std::fs::read(&r.old_file) {
            r.parse_reg(&text);
        }
        // What the installer writes, where the file lacks it (a new file, or one edited by hand).
        let folder = install_folder.trim_end_matches('\\').as_bytes();
        let machine = r.key_index(&format!("HKEY_LOCAL_MACHINE\\{GAME_KEY}"), true).unwrap();
        for name in ["dst", "src"] {
            if !r.keys[machine].values.iter().any(|v| v.0.eq_ignore_ascii_case(name)) {
                r.keys[machine].values.push((name.to_string(), REG_SZ, [folder, b"\0"].concat()));
            }
        }
        r.key_index(&format!("HKEY_CURRENT_USER\\{GAME_KEY}"), true);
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

    /// The file: a header, then the keys, ours and the game's first.
    fn to_text(&self) -> String {
        let mut out = String::from(
            "; Gorky 17 for macOS: what the game remembers (its registry) and the port's window\n\
             ;\n\
             ; The game writes this file whenever these change; edit it only while the game is\n\
             ; closed (comments of your own are not kept). The port's settings are in Settings.ini beside it.\n",
        );
        let mut order: Vec<usize> = SECTIONS.iter().filter_map(|s| self.keys.iter().position(|k| k.name.eq_ignore_ascii_case(s.1))).collect();
        let rest: Vec<usize> = (0..self.keys.len()).filter(|i| !order.contains(i)).collect();
        order.extend(rest);
        for i in order {
            let key = &self.keys[i];
            match SECTIONS.iter().find(|s| key.name.eq_ignore_ascii_case(s.1)) {
                Some((section, _, about)) => out.push_str(&format!("\n[{section}]\n; {about}\n")),
                None => out.push_str(&format!("\n[{}]\n", key.name)),
            }
            for (name, kind, data) in &key.values {
                if let Some((_, note)) = VALUE_NOTES.iter().find(|n| n.0.eq_ignore_ascii_case(name)) {
                    out.push_str(&format!("; {note}\n"));
                }
                out.push_str(&format!("{} = {}\n", write_name(name), write_value(*kind, data)));
            }
        }
        out
    }

    /// Reads the file (the lines `to_text` writes; a line it can't read is a warning). Comments
    /// start with `;` or `#`.
    fn parse(&mut self, text: &[u8]) {
        let mut section = None;
        for line in String::from_utf8_lossy(text).lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            let problem = if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let name = name.trim();
                let key = SECTIONS.iter().find(|s| s.0.eq_ignore_ascii_case(name)).map(|s| s.1).or(name.starts_with("HKEY_").then_some(name));
                section = key.map(|key| self.key_index(key, true).unwrap());
                section.is_none().then(|| format!("no section [{name}]"))
            } else {
                match (section, read_name(line)) {
                    (_, None) => Some("expected name = value".to_string()),
                    (None, _) => Some("in no known section".to_string()),
                    (Some(k), Some((name, value))) => match read_value(value) {
                        Some((kind, data)) => {
                            let values = &mut self.keys[k].values;
                            values.retain(|v| !v.0.eq_ignore_ascii_case(&name));
                            values.push((name, kind, data));
                            None
                        }
                        None => Some(format!("cannot read the value {value:?}")),
                    },
                }
            };
            if let Some(problem) = problem {
                self.warnings += 1;
                eprintln!("gorky17: warning: {}: {problem}: {line:?}", self.file.display());
            }
        }
    }

    /// Reads an older build's REGEDIT4 file.
    fn parse_reg(&mut self, text: &[u8]) {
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
            match (key, parse_reg_value(line)) {
                (Some(k), Some(v)) => self.keys[k].values.push(v),
                _ => {
                    self.warnings += 1;
                    eprintln!("gorky17: warning: {OLD_FILE}: cannot read the line {:?}", String::from_utf8_lossy(line));
                }
            }
        }
    }

    /// Writes the file whole.
    fn save(&mut self) {
        let result = (|| {
            if let Some(folder) = self.file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            // A new file, then renamed over the old one: a crash never leaves half a file.
            let new = self.file.with_extension("ini.new");
            std::fs::write(&new, self.to_text())?;
            std::fs::rename(&new, &self.file)
        })();
        match result {
            Ok(()) => {
                self.changed = false;
                let old = &self.old_file;
                if old.is_file() {
                    if let Err(e) = std::fs::rename(old, old.with_extension("reg.imported")) {
                        eprintln!("gorky17: warning: cannot rename {}: {e}", old.display());
                    }
                }
            }
            Err(e) => eprintln!("gorky17: warning: cannot write {}: {e}", self.file.display()),
        }
    }
}

/// A value's name as the file writes it: as it is, unless it needs quotes (see the module's
/// comment); `@` for the default value.
fn write_name(name: &str) -> String {
    let plain = name.trim() == name && !name.starts_with(['"', ';', '#', '[', '@']) && !name.contains('=') && name.bytes().all(|b| (0x20..0x7f).contains(&b));
    match name {
        "" => "@".to_string(),
        _ if plain => name.to_string(),
        _ => String::from_utf8_lossy(&quote(name.as_bytes())).into_owned(),
    }
}

/// `name = value`: the name (unquoted, "" for `@`) and the value's text.
fn read_name(line: &str) -> Option<(String, &str)> {
    let (name, rest) = if line.starts_with('"') {
        let (name, rest) = unquote(line.as_bytes())?;
        (String::from_utf8_lossy(&name).into_owned(), std::str::from_utf8(rest).ok()?.trim_start().strip_prefix('=')?)
    } else {
        let (name, rest) = line.split_once('=')?;
        let name = name.trim();
        (if name == "@" { String::new() } else { name.to_string() }, rest)
    };
    (!name.is_empty() || line.starts_with('@')).then_some((name, rest.trim()))
}

/// A value's text in the file (see the module's comment).
fn write_value(kind: u32, data: &[u8]) -> String {
    let text = data.strip_suffix(b"\0").filter(|t| t.iter().all(|b| (0x20..0x7f).contains(b)));
    match (kind, text) {
        (REG_SZ, Some(t)) => format!("\"{}\"", String::from_utf8_lossy(t)),
        (REG_DWORD, _) if data.len() == 4 => i32::from_le_bytes(data[..4].try_into().unwrap()).to_string(),
        _ => {
            let prefix = if kind == REG_BINARY { "hex:".to_string() } else { format!("hex({kind:x}):") };
            prefix + &data.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(",")
        }
    }
}

/// A value's type and data from its text in the file.
fn read_value(text: &str) -> Option<(u32, Vec<u8>)> {
    if let Some(inside) = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        return Some((REG_SZ, [inside.as_bytes(), b"\0"].concat()));
    }
    if let Ok(n) = text.parse::<i64>() {
        let n = i32::try_from(n).ok().or_else(|| u32::try_from(n).ok().map(|n| n as i32))?;
        return Some((REG_DWORD, n.to_le_bytes().to_vec()));
    }
    read_hex(text)
}

/// `hex:01,02` or `hex(7):41,00`: the type and the bytes.
fn read_hex(text: &str) -> Option<(u32, Vec<u8>)> {
    let (kind, bytes) = if let Some(b) = text.strip_prefix("hex:") {
        (REG_BINARY, b)
    } else {
        let (kind, b) = text.strip_prefix("hex(")?.split_once("):")?;
        (u32::from_str_radix(kind, 16).ok()?, b)
    };
    let data = if bytes.trim().is_empty() { Some(Vec::new()) } else { bytes.split(',').map(|b| u8::from_str_radix(b.trim(), 16).ok()).collect() };
    Some((kind, data?))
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

/// A quoted string at the start of `s` (escaped as `quote` does): its text and the rest of `s`.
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

/// One `"name"=value` line of a REGEDIT4 file.
fn parse_reg_value(line: &[u8]) -> Option<(String, u32, Vec<u8>)> {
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
    let (kind, data) = read_hex(value)?;
    Some((name, kind, data))
}

/// Runs the registry function `name` ("ADVAPI32.DLL!RegCloseKey"). False if it isn't one.
pub fn call(c: &mut WinCall, name: &str) -> bool {
    let Some(function) = name.strip_prefix("ADVAPI32.DLL!") else { return false };
    let mut guard = shared();
    let r = &mut *guard;
    let text = |n: u32| c.arg_str(n).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
    match function {
        "RegCreateKeyExA" => {
            // (parent, sub key, reserved, class, options, access, security, result, disposition)
            let (parent, sub) = (c.arg(0), text(1));
            let status = match r.create_key(parent, &sub) {
                Some((handle, created)) => {
                    c.set_out(7, handle);
                    c.set_out(8, if created { REG_CREATED_NEW_KEY } else { REG_OPENED_EXISTING_KEY });
                    ERROR_SUCCESS
                }
                None => ERROR_INVALID_HANDLE,
            };
            if crate::state().trace {
                eprintln!("  RegCreateKeyExA({parent:#x}, \"{sub}\") -> {status}");
            }
            c.ret(9, status);
        }
        "RegCloseKey" => {
            let ok = r.close_key(c.arg(0));
            c.ret(1, if ok { ERROR_SUCCESS } else { ERROR_INVALID_HANDLE });
        }
        "RegSetValueExA" => {
            // (key, name, reserved, type, data, size)
            let (handle, name, kind, size) = (c.arg(0), text(1), c.arg(3), c.arg(5));
            let bytes = c.arg_buffer(4, size).map(|b| b.read()).unwrap_or_default();
            let ok = r.set_value(handle, &name, kind, &bytes);
            drop(bytes);
            if crate::state().trace {
                eprintln!("  RegSetValueExA(\"{name}\", type {kind}, {size} bytes)");
            }
            c.ret(6, if ok { ERROR_SUCCESS } else { ERROR_INVALID_HANDLE });
        }
        "RegQueryValueExA" => {
            // (key, name, reserved, type out, data out, size in/out): without a data buffer it
            // reports only the type and size; a buffer that is too small gets ERROR_MORE_DATA.
            let (handle, name, size_io) = (c.arg(0), text(1), c.arg_at::<Var<u32>>(5));
            let status = match r.query_value(handle, &name) {
                Ok((kind, data)) => {
                    c.set_out(3, kind);
                    let room = size_io.map_or(0, |s| s.get());
                    let status = match c.arg_buffer(4, room) {
                        Some(_) if (data.len() as u32) > room => ERROR_MORE_DATA,
                        Some(out) => {
                            out.write(data);
                            ERROR_SUCCESS
                        }
                        None => ERROR_SUCCESS,
                    };
                    if let Some(s) = size_io {
                        s.set(data.len() as u32);
                    }
                    status
                }
                Err(e) => e,
            };
            if crate::state().trace {
                eprintln!("  RegQueryValueExA(\"{name}\") -> {status}");
            }
            c.ret(6, status);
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
        dir.join("Registry.ini")
    }

    fn read(f: &PathBuf) -> String {
        String::from_utf8(std::fs::read(f).unwrap()).unwrap()
    }

    #[test]
    fn our_own_setting_shares_the_file_with_the_games() {
        let f = file("port");
        start(f.clone(), "C:\\GORKY17\\");
        assert!(!f.exists()); // nothing written at start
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
        let text = read(&f);
        assert!(text.contains("\n[Window]\n; The window"), "{text}");
        assert!(text.contains("\nwidth = 1280\nx = -30\n"), "{text}");
        assert!(text.contains("\n[Game]\n; The game's own options"), "{text}");
        assert!(text.contains("\nshadow = 1\n"), "{text}");
        assert!(text.contains("\n[Install]\n; What GOG's installer writes"), "{text}");
        assert!(text.contains("\nsrc = \"C:\\GORKY17\"\n"), "{text}");
        assert_eq!(text.matches("width = ").count(), 1);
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
        r.set_value(k, "big", REG_DWORD, &0xffff_fff0u32.to_le_bytes());
        r.set_value(k, "gamma", REG_SZ, b"1.0\0");
        r.set_value(k, "mvolume", REG_SZ, b"100\0"); // a number as text stays text
        r.set_value(k, "rmode", REG_BINARY, &[0, 0x7f, 0xff]);
        r.set_value(k, "odd = \"name\"", REG_SZ, b"a\\b \"c\"\0");
        r.set_value(k, "", REG_SZ, b"default\0");
        r.set_value(k, "polish", REG_SZ, b"\xb3\0"); // not ASCII: hex
        assert!(r.close_key(k));
        assert!(!r.close_key(k)); // not twice
        let text = read(&f);
        assert!(text.contains("; Brightness (gamma)\ngamma = \"1.0\"\n"), "{text}");
        assert!(text.contains("\nshadow = 1\nbig = -16\n"), "{text}");
        assert!(text.contains("\nrmode = hex:00,7f,ff\n"), "{text}");
        assert!(text.contains("\n\"odd = \\\"name\\\"\" = \"a\\b \"c\"\"\n"), "{text}");
        assert!(text.contains("\n@ = \"default\"\n"), "{text}");
        assert!(text.contains("\npolish = hex(1):b3,00\n"), "{text}");
        assert!(text.contains("\nsrc = \"C:\\GORKY17\"\n"), "{text}");

        let mut again = Registry::new(f, "unused");
        let (k, _) = again.create_key(HKEY_CURRENT_USER, "SOFTWARE\\metropolis\\g17").unwrap();
        assert_eq!(again.query_value(k, "Shadow"), Ok((REG_DWORD, &1u32.to_le_bytes()[..])));
        assert_eq!(again.query_value(k, "big"), Ok((REG_DWORD, &0xffff_fff0u32.to_le_bytes()[..])));
        assert_eq!(again.query_value(k, "gamma"), Ok((REG_SZ, &b"1.0\0"[..])));
        assert_eq!(again.query_value(k, "mvolume"), Ok((REG_SZ, &b"100\0"[..])));
        assert_eq!(again.query_value(k, "rmode"), Ok((REG_BINARY, &[0, 0x7f, 0xff][..])));
        assert_eq!(again.query_value(k, "odd = \"name\""), Ok((REG_SZ, &b"a\\b \"c\"\0"[..])));
        assert_eq!(again.query_value(k, ""), Ok((REG_SZ, &b"default\0"[..])));
        assert_eq!(again.query_value(k, "polish"), Ok((1, &b"\xb3\0"[..])));
        assert_eq!(again.warnings, 0);
        assert_eq!(again.to_text(), text); // read back, written the same
    }

    #[test]
    fn missing_installer_values_and_bad_lines() {
        let f = file("edited");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, "[Game]\nshadow = 1\nbroken\nx = \"unclosed\n[Nowhere]\ny = 1\n").unwrap();
        let mut r = Registry::new(f, "C:\\GORKY17\\");
        assert_eq!(r.warnings, 4); // broken, x, [Nowhere] and its line
        let (k, _) = r.create_key(HKEY_LOCAL_MACHINE, "Software\\Metropolis\\G17").unwrap();
        assert_eq!(r.query_value(k, "src"), Ok((REG_SZ, &b"C:\\GORKY17\0"[..])));
        let (k, _) = r.create_key(HKEY_CURRENT_USER, "Software\\Metropolis\\G17").unwrap();
        assert_eq!(r.query_value(k, "shadow"), Ok((REG_DWORD, &1u32.to_le_bytes()[..])));
    }

    #[test]
    fn an_older_registry_file_is_imported() {
        let f = file("import");
        let old = f.with_file_name(OLD_FILE);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&old, "REGEDIT4\r\n\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\Metropolis\\G17]\r\n\"src\"=\"D:\\\\G17\"\r\n\r\n[HKEY_CURRENT_USER\\SOFTWARE\\Metropolis\\G17\\Mac]\r\n\"fullscreen\"=dword:00000001\r\n\"a\"=dword:zz\r\n\"b\"=hex(7):41,00\r\n").unwrap();
        let mut r = Registry::new(f.clone(), "C:\\GORKY17\\");
        assert_eq!(r.warnings, 1);
        r.save();
        let text = read(&f);
        assert!(text.contains("\n[Window]\n; The window as the last run left it: width and position in points, fullscreen 1 or 0 (kept by the port)\nfullscreen = 1\nb = hex(7):41,00\n"), "{text}");
        assert!(text.contains("\n[Install]\n"), "{text}");
        assert!(text.contains("\nsrc = \"D:\\G17\"\n"), "{text}");
        assert!(!old.exists() && old.with_extension("reg.imported").exists());
    }

    #[test]
    fn bad_handles() {
        let mut r = Registry::new(file("bad"), "C:\\GORKY17\\");
        let (k, _) = r.create_key(HKEY_CURRENT_USER, "X").unwrap();
        assert_eq!(r.query_value(0x1234, "b"), Err(ERROR_INVALID_HANDLE));
        assert_eq!(r.create_key(0x1234, "Y"), None);
        let (sub, created) = r.create_key(k, "Sub").unwrap(); // under an opened key
        assert!(created);
        assert_eq!(r.keys[r.opened(sub).unwrap()].name, "HKEY_CURRENT_USER\\X\\Sub");
        r.save();
        assert!(read(&r.file).contains("\n[HKEY_CURRENT_USER\\X\\Sub]\n"));
    }
}
