//! The machine level, for the runtime modules not yet ported to the bridge's named items
//! (Docs/TODO.md). New code never uses it: game data and functions get a declaration in their
//! area module instead. This module goes away once nothing uses it.

use crate::function::{Flow, Function, Hook};
pub use crate::machine::{
    CALLBACK_RETURN, Cpu, Flags, Fpu, arg, base, call_guest, check_layout, copy, enter, fill, mem, push32, rd8, rd16, rd32,
    read_cstr, stdcall_return, wr8, wr16, wr32, write_bytes,
};

/// A replace hook that works on the registers: `handler` returns true when it did the
/// function's work (and returned from it: eax set, return address and arguments popped).
pub fn replace(function: Function, handler: impl Fn(&mut Cpu) -> bool + Send + Sync + 'static) -> Hook {
    Hook::replace_raw(function, Box::new(move |c: *mut Cpu| handler(unsafe { &mut *c })))
}

/// The function's entry address, for raw code that compares or calls it.
pub fn address(function: Function) -> u32 {
    function.address()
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
