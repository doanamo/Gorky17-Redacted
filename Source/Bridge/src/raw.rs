//! The machine level, for the runtime modules not yet ported to the bridge's named items
//! (Docs/TODO.md). New code never uses it: game data and functions get a declaration in their
//! area module instead. This module goes away once nothing uses it.

use crate::function::{Flow, Function, Hook};
use crate::value::{Handle, TOKEN};
pub use crate::machine::{
    CALLBACK_RETURN, Cpu, Flags, Fpu, arg, base, call_guest, check_layout, copy, enter, fill, mem, push32, rd8, rd16, rd32,
    read_cstr, stdcall_return, wr8, wr16, wr32, write_bytes,
};

/// A replace hook that works on the registers: `handler` returns true when it did the
/// function's work (and returned from it: eax set, return address and arguments popped).
pub fn replace(function: Function, handler: impl Fn(&mut Cpu) -> bool + Send + Sync + 'static) -> Hook {
    Hook::replace_raw(function, Box::new(move |c: *mut Cpu| handler(unsafe { &mut *c })))
}

/// The registers of a Windows function call, for modules not yet ported.
pub fn cpu(call: &mut crate::windows::WinCall) -> &mut Cpu {
    call.raw_cpu()
}

/// The function's entry address, for raw code that compares or calls it.
pub fn address(function: Function) -> u32 {
    function.address()
}

/// From a raw hook: runs a typed hook (made by a declaration's `replace`) on these registers,
/// as the function's hook would; true when it did the function's work. For a function whose one
/// hook still has unported raw parts: keep the typed hook in a static, made once.
pub fn run(hook: &Hook, c: &mut Cpu) -> bool {
    hook.run(c)
}

/// A handle's guest address, for raw code working with ported modules.
pub fn address_of<H: Handle>(handle: H) -> u32 {
    handle.address(TOKEN).get()
}

/// The handle at a guest address (None for 0), for raw code working with ported modules.
pub fn handle<H: Handle>(address: u32) -> Option<H> {
    std::num::NonZeroU32::new(address).map(|a| H::from_address(a, TOKEN))
}

/// From inside a typed hook: hands the call to a raw handler, on the registers as they were at
/// the function's entry.
pub fn legacy<T>(handler: fn(&mut Cpu) -> bool) -> Flow<T> {
    Flow::Raw(handler)
}

/// Runs game code at `address` on these registers (the program's entry point, a new thread).
pub fn dispatch(c: &mut Cpu, address: u32) {
    crate::machine::enter(c);
    unsafe { crate::machine::dispatch(c, address) }
}
