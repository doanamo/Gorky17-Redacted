//! Guest memory as Windows lays it out for the program: the 4 GB block reserved, the exe mapped
//! like Windows maps it, the first thread's stack and data block, and fresh pages for memory
//! given back.
//!
//! Guest memory layout (all inside the 4 GB block):
//!   0x00000000-0x00010000  no access, like Windows: a touch stops the program (memory_guard.c)
//!   0x00200000-0x00300000  the main thread's stack (1 MB, Windows' default), growing down
//!   0x00400000-            the exe (headers and sections, at its preferred base)
//!   0x10000000-0x40000000  the heap (HeapAlloc, the runtime's heap.rs)
//!   0x40000000-0x7ff00000  VirtualAlloc regions and mapped file views (virtual_memory.rs)
//!   0x7ffde000             the main thread's data block (TIB): fs:[0] etc.
//!   0xffff0000 + n         placeholder addresses of Windows functions (never real memory)

use super::{Buffer, ThreadMemory, placeholder};
use crate::machine::{self, rd16, rd32, read_cstr, wr32, write_bytes};
use std::ffi::c_void;

/// Whether the `size` bytes from `address` are all memory the game may touch (IsBadReadPtr and
/// the like): from 64 KB to below 2 GB, a 32-bit program's memory on Windows, all of it readable
/// and writable here. No bytes are always fine.
pub fn accessible(address: u32, size: u32) -> bool {
    use crate::value::{END_POINTER, MIN_POINTER};
    size == 0 || (address >= MIN_POINTER && u64::from(address) + u64::from(size) <= u64::from(END_POINTER))
}

/// The main thread's stack and data block.
pub const MAIN_THREAD: ThreadMemory = ThreadMemory { stack_limit: 0x0020_0000, stack_top: 0x0030_0000, tib: 0x7ffd_e000 };

/// The exe after loading: its entry point and every Windows function it imports, as
/// "KERNEL32.DLL!GetVersion" (each reached through its placeholder).
pub struct Image {
    pub base: u32,
    pub entry: u32,
    pub imports: Vec<String>,
}

unsafe extern "C" {
    fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut c_void;
    /// native.o (memory_guard.c): guest addresses 0x0-0xffff become inaccessible, and a touch
    /// there is reported with the guest address and the function.
    fn rt_guard_low_memory();
    /// native.o (memory_guard.c): what the fault handler calls before the program ends.
    fn rt_set_fault_report(report: extern "C" fn(i32, *const std::ffi::c_char));
}

/// Gives the fault handler `report`, called before the program ends with 1 for a guest memory
/// fault or 0 for a crash of native code, and its line (a C string): the runtime's crash report.
pub fn set_fault_report(report: extern "C" fn(i32, *const std::ffi::c_char)) {
    // SAFETY: stores a function pointer; the handler only calls it.
    unsafe { rt_set_fault_report(report) }
}
const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_PRIVATE: i32 = 0x0002;
const MAP_FIXED: i32 = 0x0010;
const MAP_ANON: i32 = 0x1000;
/// macOS' page size on Apple Silicon: the unit in which pages can be replaced.
const HOST_PAGE: u32 = 0x4000;

/// Reserves the 4 GB guest memory. macOS only hands out pages when they are first touched.
/// The lowest 64 KB then become inaccessible, as on Windows, so guest null pointers crash.
/// Once at startup (the runtime's unit tests: once per test program).
pub fn reserve() {
    // Past the 4 GB, one more host page: a word read or written at the last addresses (a 32-bit
    // value at 0xffff_fffe) stays inside the mapping. Longer runs are cut at 4 GB (`Buffer`).
    let size = (1usize << 32) + HOST_PAGE as usize;
    let p = unsafe { mmap(std::ptr::null_mut(), size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0) };
    if p as isize == -1 {
        eprintln!("cannot reserve 4 GB of guest memory");
        std::process::exit(3);
    }
    // SAFETY: done once, before any game thread or guest memory access.
    unsafe {
        machine::mem = p as *mut u8;
        rt_guard_low_memory();
    }
}

/// Maps the exe like Windows: headers and every section at image base + its address, then the
/// import table filled with placeholder addresses. Checks the C's `Cpu` layout first.
pub fn load(path: &str) -> Image {
    machine::check_layout();
    let file = std::fs::read(path).unwrap_or_else(|e| {
        eprintln!("cannot read {path}: {e}");
        std::process::exit(3);
    });
    let u16_at = |o: usize| u16::from_le_bytes([file[o], file[o + 1]]) as usize;
    let u32_at = |o: usize| u32::from_le_bytes(file[o..o + 4].try_into().unwrap());
    let pe = u32_at(0x3c) as usize;
    let opt = pe + 24;
    let base = u32_at(opt + 28);
    let entry = base + u32_at(opt + 16);
    let headers = u32_at(opt + 60) as usize;
    write_bytes(base, &file[..headers]);
    let first = opt + u16_at(pe + 20);
    for i in 0..u16_at(pe + 6) {
        let s = first + 40 * i;
        let (va, raw_size, raw_offset) = (u32_at(s + 12), u32_at(s + 16) as usize, u32_at(s + 20) as usize);
        write_bytes(base + va, &file[raw_offset..raw_offset + raw_size]);
    }

    // Imports: one descriptor per DLL (20 bytes, until the name is 0); the import address table
    // (what the code calls through) gets the placeholders.
    let mut imports = Vec::new();
    let mut dir = base + rd32(base + pe as u32 + 24 + 96 + 8);
    while rd32(dir + 12) != 0 {
        let dll = String::from_utf8_lossy(&read_cstr(base + rd32(dir + 12))).to_uppercase();
        let names = if rd32(dir) != 0 { rd32(dir) } else { rd32(dir + 16) };
        let table = base + rd32(dir + 16);
        let mut i = 0;
        loop {
            let entry = rd32(base + names + 4 * i);
            if entry == 0 {
                break;
            }
            let name = if entry & 0x8000_0000 != 0 {
                format!("#{}", entry & 0xffff)
            } else {
                let _hint = rd16(base + entry);
                String::from_utf8_lossy(&read_cstr(base + entry + 2)).into_owned()
            };
            let name = format!("{dll}!{name}");
            wr32(table + 4 * i, placeholder(&name));
            imports.push(name);
            i += 1;
        }
        dir += 20;
    }
    Image { base, entry, imports }
}

/// Resets memory to zero, as Windows gives back decommitted pages: whole macOS pages get fresh
/// pages (their RAM goes back to macOS), the parts before and after are cleared.
pub fn reset(memory: Buffer) {
    let (addr, end) = (memory.address(), memory.address() + memory.len());
    let inner_start = addr.checked_next_multiple_of(HOST_PAGE).unwrap_or(end).min(end);
    let inner_end = end & !(HOST_PAGE - 1);
    if inner_end > inner_start {
        // SAFETY: inside the reserved block; nothing holds a reference into these pages.
        let host = unsafe { machine::base().add(inner_start as usize) } as *mut c_void;
        let len = (inner_end - inner_start) as usize;
        let p = unsafe { mmap(host, len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON | MAP_FIXED, -1, 0) };
        if p != host {
            eprintln!("gorky17: cannot reset guest memory at {inner_start:#x}");
            std::process::exit(3);
        }
        machine::fill(addr, inner_start - addr, 0);
        machine::fill(inner_end, end - inner_end, 0);
    } else {
        memory.fill(0);
    }
}

/// True if the macOS page holding `address` has RAM behind it (tests of `reset`).
pub fn in_ram(address: u32) -> bool {
    unsafe extern "C" {
        fn mincore(addr: *const c_void, len: usize, vec: *mut u8) -> i32;
    }
    let page = address & !(HOST_PAGE - 1);
    let mut v = 0u8;
    // SAFETY: one host page inside the reserved block, one result byte.
    let r = unsafe { mincore(machine::base().add(page as usize) as *const c_void, HOST_PAGE as usize, &mut v) };
    r == 0 && v & 1 != 0
}
