//! The Windows layer's door: every call the generated C makes to an address that is not a
//! recompiled function ends here (`rt_dispatch_external`). Windows functions are reached through
//! placeholder addresses (`IMPORT_BASE` + their number); the bridge decodes such a call into a
//! `WinCall` (its name, its arguments, how it returns) and hands it to the runtime's handler
//! (`install`), which does the function's work. The other external addresses are the bridge's
//! own business: Windows' exception record handler, the program returning from its entry point,
//! code the game copied into .data or generated at run time (native.o runs those as C).
//!
//! The generated C's other calls into our code go through here too: `rt_fatal` (a crash the
//! original would have) and `rt_frame_extra` (the width patches, widescreen).

use crate::machine::{self, Cpu, rd32};
use crate::value::{GuestValue, Handle, TOKEN, Var};
use crate::Caller;
use std::num::NonZeroU32;
use std::ffi::{CStr, c_char};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, OnceLock, RwLock};

pub mod com;
pub mod directshow;
pub mod directx;
pub mod errors;
pub mod kernel32;
pub mod memory;
pub mod miles;
pub mod registry;
pub mod types;
pub mod user32;

/// The exe's instance handle: its load address (the loader maps it at its preferred base).
pub const INSTANCE: u32 = 0x0040_0000;
/// Windows functions are reached through placeholder addresses: IMPORT_BASE + their number
/// (`placeholder`). A call to one ends in rt_dispatch_external, which looks the name up.
pub const IMPORT_BASE: u32 = 0xffff_0000;
/// guest.h RT_NESTED_HANDLER: the handler address of Windows' own exception record.
const RT_NESTED_HANDLER: u32 = 0xfffe_fff0;
/// Return address given to the entry point: reaching it means the program returned.
const PROGRAM_RETURNED: u32 = 0xfffe_0000;
/// Return address pushed for a thread's start function; its `ret` only pops it (like
/// CALLBACK_RETURN), and rt_run_thread returns.
const THREAD_RETURN: u32 = 0xfffe_0020;

unsafe extern "C-unwind" {
    /// native.o: Windows' exception functions, and the handler of Windows' own record.
    fn rt_RaiseException(c: *mut Cpu);
    fn rt_RtlUnwind(c: *mut Cpu);
    fn rt_nested_handler(c: *mut Cpu);
    /// native.o (copied_code.c): code the game copied into .data and patched; runs the
    /// hand-written C for it and returns 1 if `addr` is one of the buffers.
    fn rt_copied_code(c: *mut Cpu, addr: u32) -> i32;
    /// native.o (generated_code.c): code the game generated at run time (pixel converters).
    fn rt_generated_code(c: *mut Cpu, addr: u32) -> i32;
    fn rt_generated_code_describe(addr: u32, out: *mut u8, size: i32) -> i32;
    /// Before the converter runs: the 8-bit colours of the pixels it narrows to RGB 565 (0 for
    /// any other converter), and the row's destination.
    fn rt_generated_code_wide(c: *mut Cpu, addr: u32, destination: *mut u32, wide: *mut u32, capacity: u32) -> i32;
    /// native.o (threads.c): runs a thread's start function; 1 if it ended with ExitThread.
    fn rt_run_thread(c: *mut Cpu, start: u32) -> i32;
    /// native.o (threads.c): back to rt_run_thread of the calling thread.
    fn rt_exit_thread() -> !;
}

/// A game thread's memory: its stack (`limit` up to `top`, growing down) and its data block
/// (TIB, behind fs:[0]).
#[derive(Clone, Copy)]
pub struct ThreadMemory {
    pub stack_limit: u32,
    pub stack_top: u32,
    pub tib: u32,
}

/// A game thread's registers at its start, as Windows sets them up: the data block filled in
/// (fs:[0] heads the exception handler chain, empty: -1; fs:[4] and fs:[8] the stack's top and
/// limit; fs:[0x18] the block itself), the stack pointer at the top, and the FPU at Windows'
/// default (round to nearest, 53-bit precision, exceptions masked).
fn thread_registers(memory: ThreadMemory) -> Cpu {
    // SAFETY: Cpu is plain data (registers, flags, FPU); all zero is a valid state.
    let mut c: Cpu = unsafe { std::mem::zeroed() };
    c.fs_base = memory.tib;
    machine::wr32(memory.tib, 0xffff_ffff);
    machine::wr32(memory.tib + 4, memory.stack_top);
    machine::wr32(memory.tib + 8, memory.stack_limit);
    machine::wr32(memory.tib + 0x18, memory.tib);
    c.esp = memory.stack_top;
    c.fpu.control = 0x27f;
    c
}

/// Runs the program on the first game thread: its entry point, called as Windows calls it. The
/// program normally ends with ExitProcess, or by returning (then the process exits with its
/// result); this returns only if the entry point returned some other way, with eax.
pub fn run_program(entry: u32, memory: ThreadMemory) -> u32 {
    let mut c = thread_registers(memory);
    machine::push32(&mut c, PROGRAM_RETURNED);
    machine::enter(&mut c);
    // SAFETY: the registers live on this frame for the whole run.
    unsafe { machine::dispatch(&mut c, entry) };
    c.eax
}

/// How a game thread ended (`run_thread`).
pub struct ThreadEnd {
    /// It called ExitThread (otherwise its start function returned).
    pub exit_thread: bool,
    /// Its exit code (ExitThread's argument, or what the start function returned).
    pub code: u32,
}

/// Runs a game thread's start function (stdcall, one parameter) on this host thread, until it
/// returns or calls ExitThread (`WinCall::exit_thread`).
pub fn run_thread(start: u32, parameter: u32, memory: ThreadMemory) -> ThreadEnd {
    let mut c = thread_registers(memory);
    machine::push32(&mut c, parameter);
    machine::push32(&mut c, THREAD_RETURN);
    machine::enter(&mut c);
    // SAFETY: the registers live on this frame for the whole run; ExitThread longjmps back into
    // rt_run_thread, below this frame.
    let how = unsafe { rt_run_thread(&mut c, start) };
    ThreadEnd { exit_thread: how == 1, code: c.eax }
}

/// What the runtime does for the Windows layer (`install`, once at startup).
pub struct Handlers {
    /// Does a Windows function's work: true when it did (and returned with `WinCall::ret`),
    /// false when it has no stand-in (the program stops).
    pub call: fn(&mut WinCall) -> bool,
    /// Runs before every Windows function, Windows' exception functions too: another game
    /// thread whose sleep is over may take the turn (threads.rs, `switch_point`).
    pub before: fn(),
    /// The frame's width beyond 640 (widescreen.rs), for the width patches.
    pub frame_extra: fn() -> u32,
    /// `--trace`: Windows' exception functions and the first call of each copied or generated
    /// code address are logged (the runtime logs the other Windows functions).
    pub trace: fn() -> bool,
    /// A row the game's pixel converters narrow from 8 bits a channel to RGB 565 (a JPEG's rows,
    /// a texture's palette entries): its destination address and each pixel's 8-bit colour
    /// (0x00RRGGBB), given before the converter writes it (full_colour.rs).
    pub wide_row: fn(u32, &[u32]),
}

static HANDLERS: OnceLock<Handlers> = OnceLock::new();

/// Puts the runtime's handlers in place, once at startup.
pub fn install(handlers: Handlers) {
    if HANDLERS.set(handlers).is_err() {
        eprintln!("gorky17: fatal: the Windows layer's handlers installed twice");
        std::process::exit(3);
    }
}

fn handlers() -> &'static Handlers {
    HANDLERS.get().unwrap_or_else(|| {
        eprintln!("gorky17: fatal: a call into the Windows layer before its handlers are installed");
        std::process::exit(3);
    })
}

/// The Windows function names with a placeholder: the exe's imports first, then any made at run
/// time (GetProcAddress, COM methods, callbacks of our own). Made at startup and now and then
/// after; read on every call to a Windows function, hence a read-write lock.
struct Names {
    /// By placeholder (index = address - IMPORT_BASE).
    list: Vec<&'static str>,
    /// Each name's index in `list`.
    index: HashMap<&'static str, u32>,
}

static NAMES: LazyLock<RwLock<Names>> = LazyLock::new(|| RwLock::new(Names { list: Vec::new(), index: HashMap::new() }));

/// The placeholder address for the Windows function `name` ("KERNEL32.DLL!GetVersion"), made
/// the first time; a call to it reaches the runtime's handler as a `WinCall` of that name.
pub fn placeholder(name: &str) -> u32 {
    if let Some(&index) = NAMES.read().unwrap().index.get(name) {
        return IMPORT_BASE + index;
    }
    let mut names = NAMES.write().unwrap();
    let names = &mut *names;
    let index = *names.index.entry(Box::leak(name.to_string().into_boxed_str())).or_insert_with_key(|name| {
        names.list.push(name);
        names.list.len() as u32 - 1
    });
    IMPORT_BASE + index
}

/// Every Windows function name with a placeholder, in placeholder order.
pub fn names() -> Vec<&'static str> {
    NAMES.read().unwrap().list.clone()
}

fn name_of(address: u32) -> Option<&'static str> {
    let index = address.checked_sub(IMPORT_BASE)? as usize;
    NAMES.read().unwrap().list.get(index).copied()
}

/// A call of a Windows function, at its start: its arguments on the stack above the return
/// address (all the game's imports are stdcall: the function removes them).
pub struct WinCall {
    cpu: *mut Cpu,
    name: &'static str,
}

impl WinCall {
    /// "KERNEL32.DLL!GetVersion" (COM methods: "DDRAW.DLL!IDirectDraw4::CreateSurface").
    pub fn name(&self) -> &'static str {
        self.name
    }
    /// Argument `n` (0 = the first; a COM method's `this` is the first).
    pub fn arg(&self, n: u32) -> u32 {
        rd32(self.cpu().esp + 4 + 4 * n)
    }
    /// Where it was called from.
    pub fn caller(&self) -> Caller {
        Caller(rd32(self.cpu().esp))
    }
    /// Returns from the function as stdcall: `value` in eax, the return address and `args`
    /// arguments removed.
    pub fn ret(&mut self, args: u32, value: u32) {
        machine::stdcall_return(self.cpu_mut(), args, value);
    }
    /// Returns from a cdecl function with no result (the caller removes the arguments; eax is
    /// left as it is).
    pub fn ret_cdecl_void(&mut self) {
        self.cpu_mut().esp += 4;
    }
    /// What the function returned (eax), once it has.
    pub fn result(&self) -> u32 {
        self.cpu().eax
    }
    /// ExitThread: ends the calling game thread with `code` (`run_thread` returns).
    pub fn exit_thread(&mut self, code: u32) -> ! {
        self.cpu_mut().eax = code;
        // SAFETY: the thread was started by run_thread, whose rt_run_thread is below on this
        // host thread's stack; nothing between needs cleanup.
        unsafe { rt_exit_thread() }
    }
    /// Calls a game function (stdcall: a window procedure, an enumeration callback) from inside
    /// this Windows function, as Windows does; returns its result.
    pub fn callback(&mut self, function: u32, args: &[u32]) -> u32 {
        machine::call_guest(self.cpu_mut(), function, args)
    }
    /// Puts `words` on the game's stack below this call (a structure Windows passes to a
    /// callback, as CREATESTRUCT for WM_CREATE) and runs `f` with its address; the stack is
    /// given back afterwards (`value::with_stack_bytes`: this call's registers are the thread's).
    pub fn with_stack_words<R>(&mut self, words: &[u32], f: impl FnOnce(&mut Self, u32) -> R) -> R {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        crate::value::with_stack_bytes(&bytes, |address| f(self, address.get()))
    }
    /// Stops the program at this call (registers and stack printed), for what the original would
    /// crash on or what we don't support.
    pub fn fatal(&self, what: &str) -> ! {
        fatal_at(self.cpu(), self.caller().0, what)
    }
    /// As `fatal`, naming another address (a function the call was given).
    pub fn fatal_at(&self, address: u32, what: &str) -> ! {
        fatal_at(self.cpu(), address, what)
    }
    fn cpu(&self) -> &Cpu {
        // SAFETY: the game thread's registers, alive for the whole call (rt_dispatch_external).
        unsafe { &*self.cpu }
    }
    fn cpu_mut(&mut self) -> &mut Cpu {
        // SAFETY: as above; the WinCall is the only user while the handler runs.
        unsafe { &mut *self.cpu }
    }
}

thread_local! {
    /// Copied code addresses already traced (once each).
    static TRACED_COPIES: std::cell::RefCell<HashSet<u32>> = Default::default();
    /// Generated code already traced (once per address and kind: the line).
    static TRACED_GENERATED: std::cell::RefCell<HashSet<String>> = Default::default();
}

/// Every call to an address that isn't a recompiled function: Windows functions (placeholders),
/// Windows' own exception record, code the game copied into .data, code it generated at run
/// time, or something unknown (fatal).
#[unsafe(no_mangle)]
pub extern "C-unwind" fn rt_dispatch_external(c: *mut Cpu, addr: u32) {
    machine::enter(c);
    // SAFETY: the generated C passes the game thread's registers.
    let cpu = unsafe { &mut *c };
    if addr == RT_NESTED_HANDLER {
        unsafe { rt_nested_handler(c) };
        return;
    }
    if addr == PROGRAM_RETURNED {
        eprintln!("gorky17: the program returned from its entry point (eax = {:#x})", cpu.eax);
        std::process::exit(cpu.eax as i32);
    }
    let trace = (handlers().trace)();
    // Copied code: the C may stop the program (rt_fatal) if the copy changed unexpectedly.
    // The Software Renderer calls its copied span code for every line it draws, so only the
    // first call of each address is traced.
    if unsafe { rt_copied_code(c, addr) } != 0 {
        if trace && TRACED_COPIES.with(|t| t.borrow_mut().insert(addr)) {
            eprintln!("call copied code {addr:#x} (hand-written C; first call, later ones not traced)");
        }
        return;
    }
    let Some(name) = name_of(addr) else {
        // Code generated at run time (pixel converters): the C reads its parameters from the
        // bytes. Traced once per address and kind (a stack buffer may hold different converters).
        if trace {
            let mut text = [0u8; 400];
            let n = unsafe { rt_generated_code_describe(addr, text.as_mut_ptr(), text.len() as i32) };
            if n > 0 {
                let text = String::from_utf8_lossy(&text[..(n as usize).min(text.len() - 1)]).to_string();
                let line = format!("call generated code {addr:#x} ({text}; hand-written C; first call, later ones not traced)");
                if TRACED_GENERATED.with(|t| t.borrow_mut().insert(line.clone())) {
                    eprintln!("{line}");
                }
            }
        }
        // The widest row the game converts is a background JPEG's (1640 pixels); more is cut.
        let mut wide = [0u32; 4096];
        let mut destination = 0u32;
        // SAFETY: `wide` holds `capacity` values; the C reads the converter and its arguments.
        let n = unsafe { rt_generated_code_wide(c, addr, &mut destination, wide.as_mut_ptr(), wide.len() as u32) };
        if n > 0 {
            (handlers().wide_row)(destination, &wide[..n as usize]);
        }
        if unsafe { rt_generated_code(c, addr) } != 0 {
            return;
        }
        fatal_at(cpu, addr, "call to an address that is neither game code nor a Windows function");
    };
    // Windows' exception functions are native.o's (it may longjmp from here, over this
    // function: nothing here needs cleanup).
    (handlers().before)();
    match name {
        "KERNEL32.DLL!RaiseException" => {
            trace_call(trace, name, rd32(cpu.esp));
            unsafe { rt_RaiseException(c) };
            return;
        }
        "KERNEL32.DLL!RtlUnwind" => {
            trace_call(trace, name, rd32(cpu.esp));
            unsafe { rt_RtlUnwind(c) };
            return;
        }
        _ => {}
    }
    let mut call = WinCall { cpu: c, name };
    if !(handlers().call)(&mut call) {
        call.fatal(&format!("Windows function not implemented yet: {name}"));
    }
}

/// `--trace`'s line for a Windows function that does not return here.
fn trace_call(trace: bool, name: &str, from: u32) {
    if trace {
        eprintln!("call {name} from {from:#x}");
    }
}

/// The frame's width beyond 640, for the instructions the hooks file's `width` lines name
/// (widescreen.rs).
#[unsafe(no_mangle)]
pub extern "C" fn rt_frame_extra() -> u32 {
    (handlers().frame_extra)()
}

/// guest.h rt_fatal: something the original program would crash on, or a gap of ours.
#[unsafe(no_mangle)]
pub extern "C-unwind" fn rt_fatal(c: *mut Cpu, addr: u32, what: *const c_char) -> ! {
    // SAFETY: the C passes its registers and a C string.
    let what = unsafe { CStr::from_ptr(what) }.to_string_lossy();
    fatal_at(unsafe { &*c }, addr, &what)
}

/// Stops the program on the current game thread: what happened at `addr`, the registers and
/// the top of the stack.
pub fn fatal(addr: u32, what: &str) -> ! {
    // SAFETY: the current game thread's registers, only read.
    fatal_at(unsafe { &*machine::current() }, addr, what)
}

/// Reads guest address 0x10, which faults as a game's null pointer would (`--crash-test fault`,
/// the runtime's crash report test).
pub fn read_null() -> u32 {
    rd32(0x10)
}

/// What the runtime does with a fatal stop's lines before the program ends (its crash report).
pub static FATAL_REPORT: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

fn fatal_at(c: &Cpu, addr: u32, what: &str) -> ! {
    // The top of the stack: for a bad call, the first word is the caller's return address.
    let words: Vec<String> = (0..8).map(|i| format!("{:08x}", rd32(c.esp.wrapping_add(4 * i)))).collect();
    let text = format!(
        "gorky17: fatal at {addr:#x}: {what}\n  eax={:08x} ecx={:08x} edx={:08x} ebx={:08x} esp={:08x} ebp={:08x} esi={:08x} edi={:08x}\n  stack: {}",
        c.eax,
        c.ecx,
        c.edx,
        c.ebx,
        c.esp,
        c.ebp,
        c.esi,
        c.edi,
        words.join(" ")
    );
    eprintln!("{text}");
    if let Some(report) = FATAL_REPORT.get() {
        report(&text);
    }
    std::process::exit(2);
}

/// Windows data in guest memory: what a Windows function is given (pointer arguments: out
/// values, structures, buffers, strings) and the memory the stand-ins hand out themselves (heap
/// blocks, surfaces, file views). Windows structures are declared in `types` and `directx` as
/// `#[game_struct]`s; one value behind a pointer is a `Var`.
///
/// Only these types are made from, and turned back into, plain addresses: Windows passes
/// pointers as numbers. The game's own objects stay handles the runtime gets from the bridge's
/// declarations, never from a number.
pub trait WindowsData: Handle {}
impl<T: GuestValue> WindowsData for Var<T> {}

/// The Windows data `H` at a Windows pointer (an argument, or one the stand-ins keep); None for
/// null.
pub fn at<H: WindowsData>(address: u32) -> Option<H> {
    NonZeroU32::new(address).map(|a| H::from_address(a, TOKEN))
}

/// The address of Windows data, to hand a Windows pointer back to the game (a result, an out
/// value) or to reach the bytes around it.
pub fn address_of<H: WindowsData>(data: H) -> u32 {
    data.address(TOKEN).get()
}

/// A zero-terminated string at a Windows pointer (bytes: the game uses Windows-1252).
pub fn read_str(address: u32) -> Vec<u8> {
    machine::read_cstr(address)
}

/// A zero-terminated UTF-16 string at a Windows pointer, without the zero.
pub fn read_wide_str(address: u32) -> Vec<u16> {
    let mut out = Vec::new();
    let mut p = address;
    loop {
        let unit = machine::rd16(p);
        if unit == 0 {
            return out;
        }
        out.push(unit);
        p = p.wrapping_add(2);
    }
}

impl WinCall {
    /// Pointer argument `n` as the Windows data `H`; None for null.
    pub fn arg_at<H: WindowsData>(&self, n: u32) -> Option<H> {
        at(self.arg(n))
    }
    /// String argument `n`; None for null.
    pub fn arg_str(&self, n: u32) -> Option<Vec<u8>> {
        let address = self.arg(n);
        (address != 0).then(|| read_str(address))
    }
    /// Writes `value` through pointer argument `n` (an out value), unless it is null; true if
    /// it was written.
    pub fn set_out<T: GuestValue>(&self, n: u32, value: T) -> bool {
        match self.arg_at::<Var<T>>(n) {
            Some(out) => {
                out.set(value);
                true
            }
            None => false,
        }
    }
    /// Buffer argument `n`, `len` bytes long; None for null.
    pub fn arg_buffer(&self, n: u32, len: u32) -> Option<Buffer> {
        Buffer::at(self.arg(n), len)
    }
}

/// A run of bytes in guest memory (a buffer, a string's room, pixels): what Windows functions
/// read and write byte by byte.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Buffer {
    address: NonZeroU32,
    len: u32,
}

impl Buffer {
    /// The `len` bytes at a Windows pointer, cut where guest memory ends (4 GB); None for null.
    pub fn at(address: u32, len: u32) -> Option<Buffer> {
        let room = (1u64 << 32) - address as u64;
        NonZeroU32::new(address).map(|address| Buffer { address, len: (len as u64).min(room) as u32 })
    }
    /// Its guest address, to hand back to the game.
    pub fn address(self) -> u32 {
        self.address.get()
    }
    pub fn len(self) -> u32 {
        self.len
    }
    pub fn is_empty(self) -> bool {
        self.len == 0
    }
    /// The `len` bytes from `offset` on (cut to this buffer).
    pub fn part(self, offset: u32, len: u32) -> Buffer {
        let offset = offset.min(self.len);
        Buffer { address: self.address.saturating_add(offset), len: len.min(self.len - offset) }
    }
    /// A copy of its bytes.
    pub fn read(self) -> Vec<u8> {
        self.with(|bytes| bytes.to_vec())
    }
    /// Runs `f` on its bytes, without a copy (pixels).
    pub fn with<R>(self, f: impl FnOnce(&[u8]) -> R) -> R {
        // SAFETY: guest memory is one mapped block of 4 GB (and a page), and a buffer never runs
        // past 4 GB (`at`, `part`); only this game thread touches it while `f` runs (threads.rs:
        // one thread at a time).
        f(unsafe { std::slice::from_raw_parts(machine::base().add(self.address.get() as usize), self.len as usize) })
    }
    /// Runs `f` on its bytes to change them in place (pixels).
    pub fn with_mut<R>(self, f: impl FnOnce(&mut [u8]) -> R) -> R {
        // SAFETY: as `with`; no other reference to these bytes is alive while `f` runs.
        f(unsafe { std::slice::from_raw_parts_mut(machine::base().add(self.address.get() as usize), self.len as usize) })
    }
    /// Writes `bytes` from its start (at most its length).
    pub fn write(self, bytes: &[u8]) {
        machine::write_bytes(self.address.get(), &bytes[..bytes.len().min(self.len as usize)]);
    }
    /// Sets every byte to `value`.
    pub fn fill(self, value: u8) {
        machine::fill(self.address.get(), self.len, value);
    }
    /// Copies its bytes over the start of `to` (as many as fit; they may overlap).
    pub fn copy_to(self, to: Buffer) {
        machine::copy(to.address.get(), self.address.get(), self.len.min(to.len));
    }
    /// Writes `text` and a terminating zero, cut to fit; the bytes written, without the zero.
    pub fn write_str(self, text: &[u8]) -> u32 {
        if self.len == 0 {
            return 0;
        }
        let n = text.len().min(self.len as usize - 1);
        machine::write_bytes(self.address.get(), &text[..n]);
        machine::wr8(self.address.get() + n as u32, 0);
        n as u32
    }
    /// Its bytes as 16-bit words (little-endian), as many whole ones as it holds.
    pub fn words(self) -> Vec<u16> {
        self.with(|b| b.chunks_exact(2).map(|w| u16::from_le_bytes([w[0], w[1]])).collect())
    }
    /// Writes 16-bit words from its start (as many as fit).
    pub fn write_words(self, words: &[u16]) {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        self.write(&bytes);
    }
    /// Its bytes as 32-bit values (little-endian), as many whole ones as it holds.
    pub fn dwords(self) -> Vec<u32> {
        self.with(|b| b.chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect())
    }
    /// Writes 32-bit values from its start (as many as fit).
    pub fn write_dwords(self, values: &[u32]) {
        let bytes: Vec<u8> = values.iter().flat_map(|w| w.to_le_bytes()).collect();
        self.write(&bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::Buffer;

    #[test]
    fn buffers_end_at_4_gb() {
        assert_eq!(Buffer::at(0, 16), None);
        assert_eq!(Buffer::at(0x1000, 16).map(|b| b.len()), Some(16));
        assert_eq!(Buffer::at(0xffff_fff0, 0x100).map(|b| b.len()), Some(0x10));
        assert_eq!(Buffer::at(0xffff_ffff, u32::MAX).map(|b| b.len()), Some(1));
        let b = Buffer::at(0xffff_fff0, 0x10).unwrap();
        assert_eq!((b.part(8, 100).address(), b.part(8, 100).len()), (0xffff_fff8, 8));
        assert_eq!(b.part(100, 4).len(), 0);
    }
}
