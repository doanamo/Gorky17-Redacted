//! The guest CPU and guest memory, as the recompiled C sees them (Source/Native/include/guest.h).
//!
//! `Cpu` is a copy of guest.h's struct. `check_layout` compares it with the C compiler's layout
//! (native.o's rt_cpu_layout) at startup, so the two can't drift apart silently.

use std::ffi::c_void;

/// The six arithmetic flags (guest.h `Flags`).
#[repr(C)]
pub struct Flags {
    pub cf: u32,
    pub pf: u32,
    pub af: u32,
    pub zf: u32,
    pub sf: u32,
    pub of: u32,
}

/// x87 and MMX state (guest.h `Fpu`).
#[repr(C)]
pub struct Fpu {
    pub st: [f64; 8],
    pub top: u32,
    pub full: u32,
    pub control: u16,
    pub status: u16,
    pub mm: [u64; 8],
}

/// One thread's registers (guest.h `Cpu`). In C each register is a union with its 16- and 8-bit
/// parts; here only the 32-bit view is needed.
#[repr(C)]
pub struct Cpu {
    pub eax: u32,
    pub ecx: u32,
    pub edx: u32,
    pub ebx: u32,
    pub esp: u32,
    pub ebp: u32,
    pub esi: u32,
    pub edi: u32,
    pub flags: Flags,
    pub df: u32,
    pub eflags_other: u32,
    pub fpu: Fpu,
    pub fs_base: u32,
    pub resume: *mut c_void,
}

unsafe extern "C-unwind" {
    fn rt_cpu_layout(out: *mut u32);
}

/// Stops the program if this copy of the struct doesn't match the C compiler's.
pub fn check_layout() {
    let mut c = [0u32; 8];
    unsafe { rt_cpu_layout(c.as_mut_ptr()) };
    let rust = [
        size_of::<Cpu>(),
        std::mem::offset_of!(Cpu, esp),
        std::mem::offset_of!(Cpu, flags),
        std::mem::offset_of!(Cpu, df),
        std::mem::offset_of!(Cpu, fpu),
        std::mem::offset_of!(Cpu, fs_base),
        std::mem::offset_of!(Cpu, resume),
        size_of::<Fpu>(),
    ];
    let rust: Vec<u32> = rust.iter().map(|&v| v as u32).collect();
    if rust != c {
        eprintln!("Cpu struct differs between guest.h and cpu.rs: C {c:?}, Rust {rust:?}");
        std::process::exit(3);
    }
}

/// Start of the 4 GB guest memory; the recompiled code reads it as `mem` (guest.h).
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static mut mem: *mut u8 = std::ptr::null_mut();

/// Guest memory access. The whole 4 GB is reserved; only 0x0-0xffff stops the program, like a
/// null pointer on Windows (memory_guard.c).
pub fn base() -> *mut u8 {
    unsafe { mem }
}
pub fn rd8(a: u32) -> u8 {
    unsafe { *base().add(a as usize) }
}
pub fn wr8(a: u32, v: u8) {
    unsafe { *base().add(a as usize) = v }
}
pub fn rd16(a: u32) -> u16 {
    unsafe { (base().add(a as usize) as *const u16).read_unaligned() }
}
pub fn wr16(a: u32, v: u16) {
    unsafe { (base().add(a as usize) as *mut u16).write_unaligned(v) }
}
pub fn rd32(a: u32) -> u32 {
    unsafe { (base().add(a as usize) as *const u32).read_unaligned() }
}
pub fn wr32(a: u32, v: u32) {
    unsafe { (base().add(a as usize) as *mut u32).write_unaligned(v) }
}
pub fn fill(a: u32, n: u32, v: u8) {
    unsafe { std::ptr::write_bytes(base().add(a as usize), v, n as usize) }
}
pub fn copy(dst: u32, src: u32, n: u32) {
    unsafe { std::ptr::copy(base().add(src as usize), base().add(dst as usize), n as usize) }
}
/// Copies host bytes into guest memory.
pub fn write_bytes(a: u32, bytes: &[u8]) {
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), base().add(a as usize), bytes.len()) }
}
/// A zero-terminated string in guest memory (bytes, as the game uses Windows-1252).
pub fn read_cstr(a: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut p = a;
    loop {
        let b = rd8(p);
        if b == 0 {
            return out;
        }
        out.push(b);
        p = p.wrapping_add(1);
    }
}

/// Stack helpers, like guest.h's push32/pop32.
pub fn push32(c: &mut Cpu, v: u32) {
    c.esp = c.esp.wrapping_sub(4);
    wr32(c.esp, v);
}

/// The n-th argument of a Windows function (stdcall: right after the return address).
pub fn arg(c: &Cpu, n: u32) -> u32 {
    rd32(c.esp + 4 + 4 * n)
}

/// Returns from a stdcall Windows function: result in eax, the callee removes its arguments.
pub fn stdcall_return(c: &mut Cpu, args: u32, value: u32) {
    c.eax = value;
    c.esp += 4 + 4 * args;
}
