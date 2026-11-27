//! What Windows does when it starts a program: reserve memory, map the exe, connect its imports,
//! set up the first thread (its data block behind fs:[0] and its stack), then call the entry
//! point.
//!
//! Guest memory layout (all inside the 4 GB block):
//!   0x00000000-0x00010000  no access, like Windows: a touch stops the program (memory_guard.c)
//!   0x00200000-0x00300000  the main thread's stack (1 MB, Windows' default), growing down
//!   0x00400000-            the exe (headers and sections, at its preferred base)
//!   0x10000000-0x40000000  the heap (HeapAlloc), see heap.rs
//!   0x40000000-0x7ff00000  VirtualAlloc regions and mapped file views, see virtual_memory.rs
//!   0x7ffde000             the thread's data block (TIB): fs:[0] etc.
//!   0xffff0000 + n         placeholder addresses of Windows functions (never real memory)

use bridge::raw::{rd16, rd32, read_cstr, write_bytes, wr32};
use std::ffi::c_void;

pub const STACK_LIMIT: u32 = 0x0020_0000;
pub const STACK_TOP: u32 = 0x0030_0000;
pub const TIB: u32 = 0x7ffd_e000;
/// Windows functions are reached through placeholder addresses: IMPORT_BASE + their index in
/// `Image::imports`. A call to one ends in rt_dispatch_external, which looks the name up.
pub const IMPORT_BASE: u32 = 0xffff_0000;

/// The exe after loading: its entry point and every Windows function it imports, as
/// "KERNEL32.DLL!GetVersion" (index = placeholder - IMPORT_BASE).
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
}
const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_PRIVATE: i32 = 0x0002;
const MAP_ANON: i32 = 0x1000;

/// Reserves the 4 GB guest memory. macOS only hands out pages when they are first touched.
/// The lowest 64 KB then become inaccessible, as on Windows, so guest null pointers crash.
pub fn reserve_memory() {
    let p = unsafe { mmap(std::ptr::null_mut(), 1usize << 32, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0) };
    if p as isize == -1 {
        eprintln!("cannot reserve 4 GB of guest memory");
        std::process::exit(3);
    }
    unsafe {
        bridge::raw::mem = p as *mut u8;
        rt_guard_low_memory();
    }
}

/// Maps the exe like Windows: headers and every section at image base + its address, then the
/// import table filled with placeholder addresses.
pub fn load(path: &str) -> Image {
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
            wr32(table + 4 * i, IMPORT_BASE + imports.len() as u32);
            imports.push(format!("{dll}!{name}"));
            i += 1;
        }
        dir += 20;
    }
    Image { base, entry, imports }
}

/// The main thread's data block: fs:[0] heads the exception handler chain (empty: -1),
/// fs:[4] and fs:[8] are the stack's top and limit, fs:[0x18] points to the block itself.
pub fn setup_thread(c: &mut bridge::raw::Cpu) {
    c.fs_base = TIB;
    wr32(TIB, 0xffff_ffff);
    wr32(TIB + 4, STACK_TOP);
    wr32(TIB + 8, STACK_LIMIT);
    wr32(TIB + 0x18, TIB);
    c.esp = STACK_TOP;
    c.fpu.control = 0x27f; // Windows' default: round to nearest, 53-bit precision, exceptions masked
}
