//! KERNEL32 stand-ins: just enough of Windows 98 for the C runtime's startup and the static
//! initializers to reach WinMain (milestone M7). Each behaves like Windows 98 where the game can
//! tell (e.g. the "W" functions don't exist there, so the C runtime falls back to "A" ones).
//! These are a stepping stone: in the long run the game uses macOS directly.
//!
//! All are stdcall: arguments on the guest stack, the function removes them (`stdcall_return`).

use bridge::windows::errors::{ERROR_CALL_NOT_IMPLEMENTED, ERROR_INVALID_ADDRESS};
use bridge::windows::kernel32::{
    HEAP_REALLOC_IN_PLACE_ONLY, HEAP_ZERO_MEMORY, INVALID_HANDLE_VALUE, LCMAP_LOWERCASE, LCMAP_UPPERCASE, MEM_COMMIT, MEM_DECOMMIT,
    MEM_RELEASE, MEM_RESERVE,
};
use bridge::windows::types::{CPINFO_SIZE, CpInfo, STARTUPINFO_SIZE, StartupInfo};
use bridge::windows::{Buffer, memory, read_str, read_wide_str};
use bridge::windows::WinCall;
use crate::platform::heap::Heap;
use crate::platform::virtual_memory::Regions;

/// GetVersion on Windows 98: version 4.10 in the low word, bit 31 set (not Windows NT).
const VERSION_WINDOWS_98: u32 = 0xc000_0a04;
/// Module handles: the exe's is its base address; KERNEL32's is where Windows 98 loads it.
const KERNEL32_HANDLE: u32 = 0xbff7_0000;
/// The heap's guest memory (the 4 GB layout is in bridge::windows::memory).
const HEAPS_START: u32 = 0x1000_0000;
const HEAPS_END: u32 = 0x4000_0000;
/// VirtualAlloc regions and mapped file views (virtual_memory.rs), up to below the thread's data block.
const REGIONS_START: u32 = 0x4000_0000;
const REGIONS_END: u32 = 0x7ff0_0000;

pub struct Kernel32 {
    pub heap: Heap,
    pub regions: Regions,
    last_error: u32,
    command_line: u32,
    environment: u32,
    /// SetUnhandledExceptionFilter: kept for when unhandled exceptions are handled like Windows.
    unhandled_filter: u32,
}

impl Kernel32 {
    pub fn new() -> Kernel32 {
        Kernel32 { heap: Heap::new(HEAPS_START, HEAPS_END), regions: Regions::new(REGIONS_START, REGIONS_END), last_error: 0, command_line: 0, environment: 0, unhandled_filter: 0 }
    }

    /// A zero-terminated string in guest memory, made once (owned by the runtime, never freed).
    fn string(&mut self, bytes: &[u8]) -> u32 {
        let p = self.heap.alloc(0, bytes.len() as u32 + 2, true).expect("guest heap full");
        if let Some(b) = Buffer::at(p, bytes.len() as u32) {
            b.write(bytes);
        }
        p
    }
}

/// Runs the stand-in for `name` ("KERNEL32.DLL!GetVersion"). False if there is none yet.
pub fn call(c: &mut WinCall, name: &str) -> bool {
    let Some(function) = name.strip_prefix("KERNEL32.DLL!") else { return false };
    // Files and folders: files.rs (Saves/ first, then Game/, read-only).
    if crate::platform::files::call(c, function, &mut crate::state().k32.last_error) {
        return true;
    }
    let k = &mut crate::state().k32;
    match function {
        // ---- Process and module information ----
        "GetVersion" => c.ret(0, VERSION_WINDOWS_98),
        "IsBadReadPtr" | "IsBadWritePtr" => {
            // (pointer, size): nonzero when part of it may not be touched. The C runtime checks
            // a caught exception's object with these before copying it into the catch.
            let bad = !memory::accessible(c.arg(0), c.arg(1));
            c.ret(2, u32::from(bad))
        }
        "IsBadCodePtr" => {
            // (function): nonzero when it is not in the game's memory.
            let bad = !memory::accessible(c.arg(0), 1);
            c.ret(1, u32::from(bad))
        }
        "GetCommandLineA" => {
            // Just the program name: the game takes no arguments.
            if k.command_line == 0 {
                k.command_line = k.string(b"gorky17.exe");
            }
            c.ret(0, k.command_line)
        }
        "GetStartupInfoA" => {
            // STARTUPINFOA: all zero except its size; no flags, no handles given.
            if let Some(b) = c.arg_buffer(0, STARTUPINFO_SIZE) {
                b.fill(0);
            }
            if let Some(info) = c.arg_at::<StartupInfo>(0) {
                info.size().set(STARTUPINFO_SIZE);
            }
            c.ret(1, 0)
        }
        "GetModuleHandleA" => {
            let handle = match c.arg_str(0) {
                None => bridge::windows::INSTANCE, // the exe itself
                Some(name) => module_handle(&String::from_utf8_lossy(&name).to_uppercase()),
            };
            c.ret(1, handle)
        }
        "GetModuleFileNameA" => {
            // The exe in the install folder that files.rs maps to Game/.
            let path = format!("{}gorky17.exe", crate::platform::files::INSTALL_FOLDER).into_bytes();
            let n = c.arg_buffer(1, c.arg(2)).map_or(0, |b| b.write_str(&path));
            c.ret(3, n)
        }
        "GetProcAddress" => {
            // Functions the game looks up at run time get placeholders like imports do;
            // ones Windows 98 doesn't have (or name ordinals) give NULL. Other DLLs give NULL
            // for now: the game then uses its imported fallbacks (DirectDrawEnumerateA instead
            // of DirectDrawEnumerateExA).
            let (module, name) = (c.arg(0), c.arg(1));
            let wanted = if name < 0x10000 { None } else { Some(String::from_utf8_lossy(&read_str(name)).into_owned()) };
            let result = match (module, wanted) {
                (KERNEL32_HANDLE, Some(f)) if f == "IsProcessorFeaturePresent" => 0, // not on Windows 98
                (KERNEL32_HANDLE, Some(f)) => placeholder(&format!("KERNEL32.DLL!{f}")),
                _ => 0,
            };
            c.ret(2, result)
        }
        "ExitProcess" => {
            eprintln!("gorky17: ExitProcess({})", c.arg(0));
            std::process::exit(c.arg(0) as i32);
        }

        // ---- Memory: the heap (heap.rs); failures return 0 (NULL), as on Windows ----
        "HeapCreate" => {
            let handle = k.heap.create();
            c.ret(3, handle)
        }
        "HeapDestroy" => {
            let ok = k.heap.destroy(c.arg(0));
            c.ret(1, ok as u32)
        }
        "HeapAlloc" => {
            // (heap, flags, size)
            let p = k.heap.alloc(c.arg(0), c.arg(2), c.arg(1) & HEAP_ZERO_MEMORY != 0);
            c.ret(3, p.unwrap_or(0))
        }
        "HeapFree" => {
            let ok = k.heap.free(c.arg(2));
            c.ret(3, ok as u32)
        }
        "HeapSize" => {
            let size = k.heap.size(c.arg(2));
            c.ret(3, size.unwrap_or(0xffff_ffff)) // Windows: -1 on failure
        }
        "HeapReAlloc" => {
            // (heap, flags, block, size)
            let flags = c.arg(1);
            let p = k.heap.realloc(c.arg(2), c.arg(3), flags & HEAP_ZERO_MEMORY != 0, flags & HEAP_REALLOC_IN_PLACE_ONLY != 0);
            c.ret(4, p.unwrap_or(0))
        }
        "VirtualAlloc" => {
            // (address or 0, size, MEM_RESERVE and/or MEM_COMMIT, protection): reserving makes a
            // region (at the address, if given); committing pages of a region needs no work, as
            // uncommitted memory is always zero. Committing without an address reserves too.
            let (address, size, kind) = (c.arg(0), c.arg(1), c.arg(2));
            let p = if kind & MEM_RESERVE != 0 || address == 0 {
                k.regions.reserve((address != 0).then_some(address), size)
            } else if kind & MEM_COMMIT != 0 {
                k.regions.commit(address, size)
            } else {
                None
            };
            if p.is_none() {
                k.last_error = ERROR_INVALID_ADDRESS;
            }
            c.ret(4, p.unwrap_or(0))
        }
        "VirtualFree" => {
            // (address, size, MEM_DECOMMIT or MEM_RELEASE): the pages become zero again.
            let (address, size, kind) = (c.arg(0), c.arg(1), c.arg(2));
            let ok = match kind {
                MEM_DECOMMIT => k.regions.decommit(address, size),
                MEM_RELEASE if size == 0 => k.regions.release(address),
                _ => false,
            };
            if !ok {
                k.last_error = ERROR_INVALID_ADDRESS;
            }
            c.ret(3, ok as u32)
        }

        // ---- Environment and text ----
        "GetEnvironmentStrings" => {
            // An empty environment: just the final terminator.
            if k.environment == 0 {
                k.environment = k.string(b"\0");
            }
            c.ret(0, k.environment)
        }
        "FreeEnvironmentStringsA" => c.ret(1, 1),
        // Windows 98 has no Unicode versions of these: they fail, and the C runtime falls back
        // to the "A" versions.
        "GetEnvironmentStringsW" => not_on_windows_98(c, k, 0),
        "FreeEnvironmentStringsW" => not_on_windows_98(c, k, 1),
        "GetStringTypeW" => not_on_windows_98(c, k, 4),
        "LCMapStringW" => not_on_windows_98(c, k, 6),
        "GetStringTypeA" => {
            // (locale, info type, source, length, types): one CT_CTYPE1 word per byte.
            let source = source_bytes(c.arg(2), c.arg(3) as i32);
            let types: Vec<u16> = source.iter().map(|&b| ctype1(b)).collect();
            if let Some(out) = c.arg_buffer(4, 2 * types.len() as u32) {
                out.write_words(&types);
            }
            c.ret(5, 1)
        }
        "LCMapStringA" => {
            // (locale, flags, source, length, destination, size): upper or lower case.
            let (flags, size) = (c.arg(1), c.arg(5));
            let source = source_bytes(c.arg(2), c.arg(3) as i32);
            let n = source.len() as u32;
            let result = if size == 0 {
                n
            } else if n > size {
                0
            } else {
                let mapped: Vec<u8> = source
                    .iter()
                    .map(|&b| match flags & 0x300 {
                        LCMAP_LOWERCASE => to_lower(b),
                        LCMAP_UPPERCASE => to_upper(b),
                        _ => b,
                    })
                    .collect();
                if let Some(out) = c.arg_buffer(4, n) {
                    out.write(&mapped);
                }
                n
            };
            c.ret(6, result)
        }
        "GetACP" => c.ret(0, 1252), // Windows-1252, Western European
        "GetCPInfo" => {
            // CPINFO: one byte per character, '?' as default, no lead bytes.
            if let Some(b) = c.arg_buffer(1, CPINFO_SIZE) {
                b.fill(0);
            }
            if let Some(info) = c.arg_at::<CpInfo>(1) {
                info.max_char_size().set(1);
                info.default_char().set(b'?' as u16);
            }
            c.ret(2, 1)
        }
        "MultiByteToWideChar" => {
            // (code page, flags, source, length, destination, size): bytes to UTF-16 units.
            // Treated as Latin-1 for now (Windows-1252 differs only in 0x80-0x9f).
            let size = c.arg(5);
            let source = source_bytes(c.arg(2), c.arg(3) as i32);
            let n = source.len() as u32;
            let result = if size == 0 {
                n
            } else if n > size {
                0
            } else {
                let units: Vec<u16> = source.iter().map(|&b| b as u16).collect();
                if let Some(out) = c.arg_buffer(4, 2 * n) {
                    out.write_words(&units);
                }
                n
            };
            c.ret(6, result)
        }
        "WideCharToMultiByte" => {
            // (code page, flags, source, length, destination, size, default char, used default)
            let (src, len, size) = (c.arg(2), c.arg(3) as i32, c.arg(5));
            let source = if len < 0 {
                let mut units = read_wide_str(src);
                units.push(0);
                units
            } else {
                Buffer::at(src, 2 * len as u32).map(|b| b.words()).unwrap_or_default()
            };
            let n = source.len() as u32;
            let result = if size == 0 {
                n
            } else if n > size {
                0
            } else {
                let bytes: Vec<u8> = source.iter().map(|&ch| if ch < 0x100 { ch as u8 } else { b'?' }).collect();
                if let Some(out) = c.arg_buffer(4, n) {
                    out.write(&bytes);
                }
                n
            };
            c.ret(8, result)
        }

        // ---- Standard handles: a windowed program on Windows 98 has none ----
        "GetStdHandle" => c.ret(1, INVALID_HANDLE_VALUE),
        "SetHandleCount" => {
            let n = c.arg(0);
            c.ret(1, n)
        }

        // ---- Time: clock.rs ----

        // ---- Errors ----
        "SetUnhandledExceptionFilter" => {
            let previous = k.unhandled_filter;
            k.unhandled_filter = c.arg(0);
            c.ret(1, previous)
        }
        // The game's own debug messages: printed, so we see what it reports.
        "OutputDebugStringA" => {
            let text = String::from_utf8_lossy(&c.arg_str(0).unwrap_or_default()).trim_end().to_string();
            eprintln!("gorky17: game says: {text}");
            c.ret(1, 0)
        }
        "GetLastError" => c.ret(0, k.last_error),
        "SetLastError" => {
            k.last_error = c.arg(0);
            c.ret(1, 0)
        }
        _ => return false,
    }
    true
}


/// Windows-1252 letters outside ASCII: À-Þ (except ×) are upper case, ß-ÿ (except ÷) lower
/// case, plus Š Œ Ž Ÿ / š œ ž at 0x8a-0x9f.
fn is_upper(b: u8) -> bool {
    b.is_ascii_uppercase() || (0xc0..=0xde).contains(&b) && b != 0xd7 || matches!(b, 0x8a | 0x8c | 0x8e | 0x9f)
}
fn is_lower(b: u8) -> bool {
    b.is_ascii_lowercase() || (0xdf..=0xff).contains(&b) && b != 0xf7 || matches!(b, 0x9a | 0x9c | 0x9e)
}
fn to_upper(b: u8) -> u8 {
    match b {
        b'a'..=b'z' => b - 32,
        0xe0..=0xfe if b != 0xf7 => b - 32,
        0x9a | 0x9c | 0x9e => b - 16,
        0xff => 0x9f,
        _ => b,
    }
}
fn to_lower(b: u8) -> u8 {
    match b {
        b'A'..=b'Z' => b + 32,
        0xc0..=0xde if b != 0xd7 => b + 32,
        0x8a | 0x8c | 0x8e => b + 16,
        0x9f => 0xff,
        _ => b,
    }
}

/// CT_CTYPE1 character class of a Windows-1252 byte (GetStringTypeA): upper 1, lower 2,
/// digit 4, space 8, punctuation 0x10, control 0x20, blank 0x40, hex digit 0x80, alpha 0x100.
fn ctype1(b: u8) -> u16 {
    let mut t = 0;
    if is_upper(b) {
        t |= 0x1 | 0x100;
    }
    if is_lower(b) {
        t |= 0x2 | 0x100;
    }
    if b.is_ascii_digit() {
        t |= 0x4;
    }
    if matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | 0xa0) {
        t |= 0x8;
    }
    if matches!(b, b' ' | b'\t' | 0xa0) {
        t |= 0x40;
    }
    if b < 0x20 || b == 0x7f {
        t |= 0x20;
    }
    if b.is_ascii_hexdigit() {
        t |= 0x80;
    }
    let undefined = matches!(b, 0x81 | 0x8d | 0x8f | 0x90 | 0x9d);
    if t & (0x100 | 0x4 | 0x8 | 0x20) == 0 && b > 0x20 && !undefined {
        t |= 0x10; // everything else visible is punctuation
    }
    t
}

/// A Unicode function Windows 98 doesn't implement: returns 0 and sets the error code.
/// A string argument as a Windows function with a length takes it: `len` bytes, or when `len`
/// is negative up to and with its terminating zero.
fn source_bytes(address: u32, len: i32) -> Vec<u8> {
    if len < 0 {
        let mut bytes = read_str(address);
        bytes.push(0);
        bytes
    } else {
        Buffer::at(address, len as u32).map(|b| b.read()).unwrap_or_default()
    }
}

fn not_on_windows_98(c: &mut WinCall, k: &mut Kernel32, args: u32) {
    k.last_error = ERROR_CALL_NOT_IMPLEMENTED;
    c.ret(args, 0)
}

/// Module handles of the other DLLs the exe imports (KERNEL32 has its Windows 98 address):
/// OTHER_MODULES + MODULE_STEP * their place in the import list.
const MODULE_STEP: u32 = 1 << 16;
const OTHER_MODULES: u32 = 0x7000_0000;

/// GetModuleHandleA: every DLL the exe imports is loaded when it starts, as on Windows, so
/// each has a handle ("ddraw", "DDRAW.DLL"); anything else isn't loaded (0).
fn module_handle(name: &str) -> u32 {
    let wanted = name.strip_suffix(".DLL").unwrap_or(name);
    if wanted == "KERNEL32" {
        return KERNEL32_HANDLE;
    }
    let mut dlls: Vec<&str> = Vec::new();
    for n in bridge::windows::names() {
        let dll = n.split('!').next().unwrap_or("");
        if !dlls.contains(&dll) {
            dlls.push(dll);
        }
    }
    let found = dlls.iter().position(|d| d.strip_suffix(".DLL").unwrap_or(d) == wanted);
    found.map_or(0, |i| OTHER_MODULES + MODULE_STEP * i as u32)
}

/// A placeholder address for a Windows function found at run time (GetProcAddress).
pub fn placeholder(name: &str) -> u32 {
    bridge::windows::placeholder(name)
}
