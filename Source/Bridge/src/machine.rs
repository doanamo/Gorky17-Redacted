//! The guest CPU and guest memory, as the recompiled C sees them (Source/Native/include/guest.h),
//! and calls into game code. The rest of the bridge builds its named items on these; the runtime
//! reaches them only through `raw`, which goes away once every module is ported.
//!
//! `Cpu` is a copy of guest.h's struct. `check_layout` compares it with the C compiler's layout
//! (native.o's rt_cpu_layout) at startup, so the two can't drift apart silently.

use std::cell::Cell;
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
    /// Generated (dispatch.c): call whatever lives at a guest address.
    pub fn dispatch(c: *mut Cpu, addr: u32);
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
        eprintln!("Cpu struct differs between guest.h and machine.rs: C {c:?}, Rust {rust:?}");
        std::process::exit(3);
    }
}

/// Start of the 4 GB guest memory; the recompiled code reads it as `mem` (guest.h).
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)] // the C name the recompiled code links against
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

/// Return address pushed when the runtime calls game code (a window procedure, a callback):
/// the game's `ret` only pops it.
pub const CALLBACK_RETURN: u32 = 0xfffe_0010;

/// Calls game code from inside a Windows function or a raw hook: the arguments pushed right to
/// left, then CALLBACK_RETURN; returns eax. The stack pointer is put back afterwards, whether the
/// callee removed its arguments (stdcall) or not.
/// Recompiler Design section 15: the caller holds nothing that needs cleanup meanwhile.
pub fn call_guest(c: &mut Cpu, addr: u32, args: &[u32]) -> u32 {
    let saved_esp = c.esp;
    for &a in args.iter().rev() {
        push32(c, a);
    }
    push32(c, CALLBACK_RETURN);
    unsafe { dispatch(c, addr) };
    c.esp = saved_esp;
    c.eax
}

thread_local! {
    /// The registers of the game thread running on this thread: the bridge's own calls into
    /// game code use them. Every entry from the C (hooks, Windows functions) sets it. Each game
    /// thread keeps one `Cpu` for its whole life, so it never needs putting back, even when a
    /// game exception jumps over the entry.
    static CURRENT: Cell<*mut Cpu> = const { Cell::new(std::ptr::null_mut()) };
}

/// Notes the registers of the game thread that has just called into Rust.
pub fn enter(c: *mut Cpu) {
    CURRENT.with(|current| current.set(c));
}

/// The current game thread's registers. The bridge only touches them through this raw pointer
/// and never holds a reference across a call into game code: the callee may enter Rust again
/// and use the same registers (hooks, Windows functions).
pub(crate) fn current() -> *mut Cpu {
    let c = CURRENT.with(|current| current.get());
    if c.is_null() {
        eprintln!("gorky17: fatal: the bridge was used outside a game thread");
        std::process::exit(2);
    }
    c
}

/// Takes the top of the current game thread's x87 stack off (a float result), as `fstp` does.
pub(crate) fn pop_st0() -> f64 {
    let c = current();
    // SAFETY: the bridge's registers of this game thread; no reference is held across a call.
    unsafe {
        let fpu = &mut (*c).fpu;
        let top = fpu.top & 7;
        let value = fpu.st[top as usize];
        fpu.full &= !(1u32 << top);
        fpu.top = (top + 1) & 7;
        value
    }
}

/// Puts a float result on the current game thread's x87 stack, as `fld` does.
pub(crate) fn push_st0(value: f64) {
    let c = current();
    // SAFETY: as `pop_st0`.
    unsafe {
        let fpu = &mut (*c).fpu;
        let top = fpu.top.wrapping_sub(1) & 7;
        fpu.st[top as usize] = value;
        fpu.full |= 1u32 << top;
        fpu.top = top;
    }
}

/// Calls game code at `addr` on the current game thread: `ecx`/`edx` set for the register
/// conventions, the stack arguments pushed as `call_guest` does. Returns eax.
pub(crate) fn call(addr: u32, ecx: Option<u32>, edx: Option<u32>, stack: &[u32]) -> u32 {
    let c = current();
    unsafe {
        if let Some(v) = ecx {
            (*c).ecx = v;
        }
        if let Some(v) = edx {
            (*c).edx = v;
        }
        let saved_esp = (*c).esp;
        for &a in stack.iter().rev() {
            (*c).esp = (*c).esp.wrapping_sub(4);
            wr32((*c).esp, a);
        }
        (*c).esp = (*c).esp.wrapping_sub(4);
        wr32((*c).esp, CALLBACK_RETURN);
        dispatch(c, addr);
        (*c).esp = saved_esp;
        (*c).eax
    }
}
