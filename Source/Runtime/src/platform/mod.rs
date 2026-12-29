//! The platform: the Windows stand-ins, the parts of Windows 98 and DirectX the game imports
//! (KERNEL32, USER32 and GDI32, the registry, DDRAW, AMSTREAM, MSS32, OLE32), and what they run
//! on (`mac`: the window, the display, sound, video decoding). The bridge decodes each Windows
//! call into a `WinCall` (`bridge::windows`); `call` hands it to the stand-ins in turn.

pub mod mac;
pub mod kernel32;
pub mod heap;
pub mod free_ranges;
pub mod virtual_memory;
pub mod threads;
pub mod files;
pub mod registry;
// Unsafe: localtime_r for the local time zone's offset.
#[allow(unsafe_code)]
pub mod clock;
pub mod ole32;
pub mod user32;
pub mod dialog;
pub mod input;
pub mod keys;
pub mod ddraw;
pub mod amstream;
pub mod miles;

/// A Windows function, called by the game (bridge::windows): the stand-in modules in turn, then
/// the trace line.
pub fn call(call: &mut bridge::windows::WinCall) -> bool {
    let (name, from) = (call.name(), call.caller());
    // ExitThread jumps back to the thread's start (threads.c), over this function.
    if name == "KERNEL32.DLL!ExitThread" {
        trace_call(name, from, None);
    }
    // The main menu's "continue" (cdecl, one argument the caller removes).
    if name == crate::game::menus::continue_game::CALLBACK {
        trace_call(name, from, None);
        crate::game::menus::continue_game::clicked();
        call.ret_cdecl_void();
        return true;
    }
    let c = &mut *call;
    let done = clock::call(c, name)
        || crate::testing::fps_overlay::call(c, name)
        || crate::testing::weaken::call(c, name)
        || crate::testing::hurt::call(c, name)
        || crate::testing::control::call(c, name)
        || threads::call(c)
        || kernel32::call(c, name)
        || registry::call(c, name)
        || user32::call(c, name)
        || ddraw::call(c, name)
        || miles::call(c, name)
        || ole32::call(c, name)
        || amstream::call(c, name);
    if !done {
        return false;
    }
    trace_call(name, from, Some(call.result()));
    true
}

/// Prints a line of `--trace` with one write. `eprintln!` makes a system call for every piece of
/// the line, which for the calls traced thousands of times a second costs more than the game.
/// Unbuffered, so the lines stay in order with every other message and none is lost in a crash.
fn trace_line(line: std::fmt::Arguments) {
    use std::io::Write;
    // As with a closed stderr elsewhere, nothing can be done about a failed write.
    let _ = std::io::stderr().write_all(format!("{line}\n").as_bytes());
}

fn trace_call(name: &str, from: bridge::Caller, result: Option<u32>) {
    if crate::state().trace {
        match result {
            Some(r) => trace_line(format_args!("call {name} from {from:#x} -> {r:#x}")),
            None => trace_line(format_args!("call {name} from {from:#x}")),
        }
    }
}
