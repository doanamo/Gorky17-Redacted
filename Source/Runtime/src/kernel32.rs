//! KERNEL32 stand-ins: just enough of Windows 98 for the C runtime's startup and the static
//! initializers to reach WinMain (milestone M7). Each behaves like Windows 98 where the game can
//! tell (e.g. the "W" functions don't exist there, so the C runtime falls back to "A" ones).
//! These are a stepping stone: in the long run the game uses macOS directly (decision log).
//!
//! All are stdcall: arguments on the guest stack, the function removes them (`stdcall_return`).

use crate::cpu::{Cpu, arg, fill, rd16, read_cstr, stdcall_return, wr16, wr32, write_bytes};
use crate::heap::Heap;
use crate::loader;
use crate::virtual_memory::Regions;

/// GetVersion on Windows 98: version 4.10 in the low word, bit 31 set (not Windows NT).
const VERSION_WINDOWS_98: u32 = 0xc000_0a04;
/// Module handles: the exe's is its base address; KERNEL32's is where Windows 98 loads it.
const KERNEL32_HANDLE: u32 = 0xbff7_0000;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const INVALID_HANDLE_VALUE: u32 = 0xffff_ffff;
const HEAP_ZERO_MEMORY: u32 = 8;
const HEAP_REALLOC_IN_PLACE_ONLY: u32 = 0x10;
/// The heap's guest memory (the 4 GB layout is in loader.rs).
const HEAP_START: u32 = 0x1000_0000;
const HEAP_END: u32 = 0x4000_0000;
/// VirtualAlloc regions and mapped file views (virtual_memory.rs), up to below the thread's data block.
const REGIONS_START: u32 = 0x4000_0000;
const REGIONS_END: u32 = 0x7ff0_0000;
const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_DECOMMIT: u32 = 0x4000;
const MEM_RELEASE: u32 = 0x8000;
const ERROR_INVALID_ADDRESS: u32 = 487;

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
        Kernel32 { heap: Heap::new(HEAP_START, HEAP_END), regions: Regions::new(REGIONS_START, REGIONS_END), last_error: 0, command_line: 0, environment: 0, unhandled_filter: 0 }
    }

    /// A zero-terminated string in guest memory, made once (owned by the runtime, never freed).
    fn string(&mut self, bytes: &[u8]) -> u32 {
        let p = self.heap.alloc(0, bytes.len() as u32 + 2, true).expect("guest heap full");
        write_bytes(p, bytes);
        p
    }
}

/// Runs the stand-in for `name` ("KERNEL32.DLL!GetVersion"). False if there is none yet.
pub fn call(c: &mut Cpu, name: &str) -> bool {
    let Some(function) = name.strip_prefix("KERNEL32.DLL!") else { return false };
    // Files and folders: files.rs (Saves/ first, then Game/, read-only).
    if crate::files::call(c, function, &mut crate::state().k32.last_error) {
        return true;
    }
    let k = &mut crate::state().k32;
    match function {
        // ---- Process and module information ----
        "GetVersion" => stdcall_return(c, 0, VERSION_WINDOWS_98),
        "GetCommandLineA" => {
            // Just the program name: the game takes no arguments (decision log).
            if k.command_line == 0 {
                k.command_line = k.string(b"gorky17.exe");
            }
            stdcall_return(c, 0, k.command_line)
        }
        "GetStartupInfoA" => {
            // STARTUPINFOA (68 bytes): all zero except its size; no flags, no handles given.
            let info = arg(c, 0);
            fill(info, 68, 0);
            wr32(info, 68);
            stdcall_return(c, 1, 0)
        }
        "GetModuleHandleA" => {
            let name = arg(c, 0);
            let handle = if name == 0 {
                0x0040_0000 // the exe itself
            } else {
                let n = String::from_utf8_lossy(&read_cstr(name)).to_uppercase();
                module_handle(&n)
            };
            stdcall_return(c, 1, handle)
        }
        "GetModuleFileNameA" => {
            // The exe in the install folder that files.rs maps to Game/.
            let (buf, size) = (arg(c, 1), arg(c, 2));
            let path = format!("{}gorky17.exe", crate::files::INSTALL_FOLDER).into_bytes();
            let n = (path.len() as u32).min(size.saturating_sub(1));
            write_bytes(buf, &path[..n as usize]);
            crate::cpu::wr8(buf + n, 0);
            stdcall_return(c, 3, n)
        }
        "GetProcAddress" => {
            // Functions the game looks up at run time get placeholders like imports do;
            // ones Windows 98 doesn't have (or name ordinals) give NULL. Other DLLs give NULL
            // for now: the game then uses its imported fallbacks (DirectDrawEnumerateA instead
            // of DirectDrawEnumerateExA, 0x438200).
            let (module, name) = (arg(c, 0), arg(c, 1));
            let wanted = if name < 0x10000 { None } else { Some(String::from_utf8_lossy(&read_cstr(name)).into_owned()) };
            let result = match (module, wanted) {
                (KERNEL32_HANDLE, Some(f)) if f == "IsProcessorFeaturePresent" => 0, // not on Windows 98
                (KERNEL32_HANDLE, Some(f)) => placeholder(&format!("KERNEL32.DLL!{f}")),
                _ => 0,
            };
            stdcall_return(c, 2, result)
        }
        "ExitProcess" => {
            eprintln!("gorky17: ExitProcess({})", arg(c, 0));
            std::process::exit(arg(c, 0) as i32);
        }

        // ---- Memory: the heap (heap.rs); failures return 0 (NULL), as on Windows ----
        "HeapCreate" => {
            let handle = k.heap.create();
            stdcall_return(c, 3, handle)
        }
        "HeapDestroy" => {
            let ok = k.heap.destroy(arg(c, 0));
            stdcall_return(c, 1, ok as u32)
        }
        "HeapAlloc" => {
            // (heap, flags, size)
            let p = k.heap.alloc(arg(c, 0), arg(c, 2), arg(c, 1) & HEAP_ZERO_MEMORY != 0);
            stdcall_return(c, 3, p.unwrap_or(0))
        }
        "HeapFree" => {
            let ok = k.heap.free(arg(c, 2));
            stdcall_return(c, 3, ok as u32)
        }
        "HeapSize" => {
            let size = k.heap.size(arg(c, 2));
            stdcall_return(c, 3, size.unwrap_or(0xffff_ffff)) // Windows: -1 on failure
        }
        "HeapReAlloc" => {
            // (heap, flags, block, size)
            let flags = arg(c, 1);
            let p = k.heap.realloc(arg(c, 2), arg(c, 3), flags & HEAP_ZERO_MEMORY != 0, flags & HEAP_REALLOC_IN_PLACE_ONLY != 0);
            stdcall_return(c, 4, p.unwrap_or(0))
        }
        "VirtualAlloc" => {
            // (address or 0, size, MEM_RESERVE and/or MEM_COMMIT, protection): reserving makes a
            // region (at the address, if given); committing pages of a region needs no work, as
            // uncommitted memory is always zero. Committing without an address reserves too.
            let (address, size, kind) = (arg(c, 0), arg(c, 1), arg(c, 2));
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
            stdcall_return(c, 4, p.unwrap_or(0))
        }
        "VirtualFree" => {
            // (address, size, MEM_DECOMMIT or MEM_RELEASE): the pages become zero again.
            let (address, size, kind) = (arg(c, 0), arg(c, 1), arg(c, 2));
            let ok = match kind {
                MEM_DECOMMIT => k.regions.decommit(address, size),
                MEM_RELEASE if size == 0 => k.regions.release(address),
                _ => false,
            };
            if !ok {
                k.last_error = ERROR_INVALID_ADDRESS;
            }
            stdcall_return(c, 3, ok as u32)
        }

        // ---- Environment and text ----
        "GetEnvironmentStrings" => {
            // An empty environment: just the final terminator.
            if k.environment == 0 {
                k.environment = k.string(b"\0");
            }
            stdcall_return(c, 0, k.environment)
        }
        "FreeEnvironmentStringsA" => stdcall_return(c, 1, 1),
        // Windows 98 has no Unicode versions of these: they fail, and the C runtime falls back
        // to the "A" versions.
        "GetEnvironmentStringsW" => not_on_windows_98(c, k, 0),
        "FreeEnvironmentStringsW" => not_on_windows_98(c, k, 1),
        "GetStringTypeW" => not_on_windows_98(c, k, 4),
        "LCMapStringW" => not_on_windows_98(c, k, 6),
        "GetStringTypeA" => {
            // (locale, info type, source, length, types): one CT_CTYPE1 word per byte.
            let (src, len, out) = (arg(c, 2), arg(c, 3) as i32, arg(c, 4));
            let n = if len < 0 { read_cstr(src).len() as u32 + 1 } else { len as u32 };
            for i in 0..n {
                wr16(out + 2 * i, ctype1(crate::cpu::rd8(src + i)));
            }
            stdcall_return(c, 5, 1)
        }
        "LCMapStringA" => {
            // (locale, flags, source, length, destination, size): upper or lower case.
            let (flags, src, len, dst, size) = (arg(c, 1), arg(c, 2), arg(c, 3) as i32, arg(c, 4), arg(c, 5));
            let n = if len < 0 { read_cstr(src).len() as u32 + 1 } else { len as u32 };
            let result = if size == 0 {
                n
            } else if n > size {
                0
            } else {
                for i in 0..n {
                    let b = crate::cpu::rd8(src + i);
                    let mapped = match flags & 0x300 {
                        LCMAP_LOWERCASE => to_lower(b),
                        LCMAP_UPPERCASE => to_upper(b),
                        _ => b,
                    };
                    crate::cpu::wr8(dst + i, mapped);
                }
                n
            };
            stdcall_return(c, 6, result)
        }
        "GetACP" => stdcall_return(c, 0, 1252), // Windows-1252, Western European
        "GetCPInfo" => {
            // CPINFO: one byte per character, '?' as default, no lead bytes.
            let info = arg(c, 1);
            fill(info, 20, 0);
            wr32(info, 1);
            wr16(info + 4, b'?' as u16);
            stdcall_return(c, 2, 1)
        }
        "MultiByteToWideChar" => {
            // (code page, flags, source, length, destination, size): bytes to UTF-16 units.
            // Treated as Latin-1 for now (Windows-1252 differs only in 0x80-0x9f).
            let (src, len, dst, size) = (arg(c, 2), arg(c, 3) as i32, arg(c, 4), arg(c, 5));
            let n = if len < 0 { read_cstr(src).len() as u32 + 1 } else { len as u32 };
            let result = if size == 0 {
                n
            } else if n > size {
                0
            } else {
                for i in 0..n {
                    wr16(dst + 2 * i, crate::cpu::rd8(src + i) as u16);
                }
                n
            };
            stdcall_return(c, 6, result)
        }
        "WideCharToMultiByte" => {
            // (code page, flags, source, length, destination, size, default char, used default)
            let (src, len, dst, size) = (arg(c, 2), arg(c, 3) as i32, arg(c, 4), arg(c, 5));
            let n = if len < 0 {
                let mut i = 0;
                while rd16(src + 2 * i) != 0 {
                    i += 1;
                }
                i + 1
            } else {
                len as u32
            };
            let result = if size == 0 {
                n
            } else if n > size {
                0
            } else {
                for i in 0..n {
                    let ch = rd16(src + 2 * i);
                    crate::cpu::wr8(dst + i, if ch < 0x100 { ch as u8 } else { b'?' });
                }
                n
            };
            stdcall_return(c, 8, result)
        }

        // ---- Standard handles: a windowed program on Windows 98 has none ----
        "GetStdHandle" => stdcall_return(c, 1, INVALID_HANDLE_VALUE),
        "SetHandleCount" => {
            let n = arg(c, 0);
            stdcall_return(c, 1, n)
        }

        // ---- Time: clock.rs ----

        // ---- Errors ----
        "SetUnhandledExceptionFilter" => {
            let previous = k.unhandled_filter;
            k.unhandled_filter = arg(c, 0);
            stdcall_return(c, 1, previous)
        }
        // The game's own debug messages: printed, so we see what it reports.
        "OutputDebugStringA" => {
            let text = String::from_utf8_lossy(&crate::cpu::read_cstr(arg(c, 0))).trim_end().to_string();
            eprintln!("gorky17: game says: {text}");
            stdcall_return(c, 1, 0)
        }
        "GetLastError" => stdcall_return(c, 0, k.last_error),
        "SetLastError" => {
            k.last_error = arg(c, 0);
            stdcall_return(c, 1, 0)
        }
        _ => return false,
    }
    true
}

const LCMAP_LOWERCASE: u32 = 0x100;
const LCMAP_UPPERCASE: u32 = 0x200;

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
fn not_on_windows_98(c: &mut Cpu, k: &mut Kernel32, args: u32) {
    k.last_error = ERROR_CALL_NOT_IMPLEMENTED;
    stdcall_return(c, args, 0)
}

/// Module handles of the other DLLs the exe imports (KERNEL32 has its Windows 98 address):
/// OTHER_MODULES + 0x10000 * their place in the import list.
const OTHER_MODULES: u32 = 0x7000_0000;

/// GetModuleHandleA: every DLL the exe imports is loaded when it starts, as on Windows, so
/// each has a handle ("ddraw", "DDRAW.DLL"); anything else isn't loaded (0).
fn module_handle(name: &str) -> u32 {
    let wanted = name.strip_suffix(".DLL").unwrap_or(name);
    if wanted == "KERNEL32" {
        return KERNEL32_HANDLE;
    }
    let mut dlls: Vec<&str> = Vec::new();
    for n in &crate::state().names {
        let dll = n.split('!').next().unwrap_or("");
        if !dlls.contains(&dll) {
            dlls.push(dll);
        }
    }
    let found = dlls.iter().position(|d| d.strip_suffix(".DLL").unwrap_or(d) == wanted);
    found.map_or(0, |i| OTHER_MODULES + 0x1_0000 * i as u32)
}

/// A placeholder address for a Windows function found at run time (GetProcAddress).
pub fn placeholder(name: &str) -> u32 {
    let names = &mut crate::state().names;
    let index = names.iter().position(|n| n == name).unwrap_or_else(|| {
        names.push(name.to_string());
        names.len() - 1
    });
    loader::IMPORT_BASE + index as u32
}
