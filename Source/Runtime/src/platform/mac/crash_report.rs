//! Crash reports: when the program stops on an error of its own (a panic, a guest memory fault,
//! a fatal stop of the recompiled code), it writes `Crashes/<date>_<time>.txt` in the saves
//! folder: what happened, the native stack, the build, the command line, the battle (and its
//! replay) and the last lines it printed. So does a crash of our own native code (a bad host
//! pointer, an illegal instruction, an abort: memory_guard.c), which then ends as usual, with
//! macOS' own report in ~/Library/Logs/DiagnosticReports too.
//!
//! The last lines: stderr is a pipe whose reader thread passes every byte on to the real stderr
//! and keeps the last `TAIL` bytes. Before a report and at exit, stderr is put back, so the
//! reader reaches the pipe's end and has passed on everything printed (`finish_output`).

use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};

/// How much of the output the report keeps (about the last few hundred lines).
const TAIL: usize = 48 * 1024;

/// How long a report waits for the reader to pass on what is still in the pipe.
const DRAIN_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

static FOLDER: OnceLock<PathBuf> = OnceLock::new();
/// The real stderr, while stderr is the pipe (-1 before and after).
static REAL_STDERR: AtomicI32 = AtomicI32::new(-1);
static OUTPUT: Mutex<VecDeque<u8>> = Mutex::new(VecDeque::new());
/// The reader has reached the pipe's end.
static DRAINED: AtomicBool = AtomicBool::new(false);
/// A report was written (one per run: a panic in a report must not write another).
static REPORTED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn pipe(fds: *mut c_int) -> c_int;
    fn dup(fd: c_int) -> c_int;
    fn dup2(from: c_int, to: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, len: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, len: usize) -> isize;
    fn atexit(f: extern "C" fn()) -> c_int;
}

/// Starts the reports into `saves`/Crashes: the output's tail and the fault and fatal handlers'
/// reports. Panics are reported by the panic hook (window.rs) through `panic`.
pub fn start(saves: &std::path::Path) {
    FOLDER.set(saves.join("Crashes")).ok();
    capture_output();
    bridge::windows::memory::set_fault_report(fault);
    bridge::windows::FATAL_REPORT.set(fatal).ok();
}

/// Makes stderr a pipe read by a thread that passes it on and keeps its tail; nothing changes
/// when the pipe or the thread cannot be made.
fn capture_output() {
    let mut fds = [0 as c_int; 2];
    // SAFETY: plain file descriptor calls on descriptors this function owns.
    unsafe {
        if pipe(fds.as_mut_ptr()) != 0 {
            return;
        }
        let real = dup(2);
        if real < 0 {
            close(fds[0]);
            close(fds[1]);
            return;
        }
        let (reader, writer) = (fds[0], fds[1]);
        let started = std::thread::Builder::new().name("output".into()).spawn(move || pass_on(reader, real));
        if started.is_err() || dup2(writer, 2) < 0 {
            close(reader);
            close(writer);
            close(real);
            return;
        }
        close(writer);
        REAL_STDERR.store(real, SeqCst);
        atexit(at_exit);
    }
}

/// The reader: every byte to the real stderr, the last `TAIL` kept, until the pipe's end.
fn pass_on(reader: c_int, real: c_int) {
    let mut buffer = [0u8; 8192];
    loop {
        // SAFETY: reads into the buffer, writes from it.
        let n = unsafe { read(reader, buffer.as_mut_ptr().cast(), buffer.len()) };
        if n <= 0 {
            if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        let bytes = &buffer[..n as usize];
        let mut left = bytes;
        while !left.is_empty() {
            // SAFETY: writes the bytes still to be passed on.
            let w = unsafe { write(real, left.as_ptr().cast(), left.len()) };
            if w <= 0 {
                break;
            }
            left = &left[w as usize..];
        }
        if let Ok(mut tail) = OUTPUT.lock() {
            tail.extend(bytes);
            let over = tail.len().saturating_sub(TAIL);
            tail.drain(..over);
        }
    }
    // SAFETY: the reader's own descriptors; the real stderr stays open as fd 2 (`finish_output`).
    unsafe {
        close(reader);
        close(real);
    }
    DRAINED.store(true, SeqCst);
}

extern "C" fn at_exit() {
    crate::render::upscale_model::game_ends();
    finish_output();
}

/// Puts the real stderr back and waits (a little) for the reader to pass on what is left in the
/// pipe; later output goes straight to stderr.
fn finish_output() {
    let real = REAL_STDERR.swap(-1, SeqCst);
    if real < 0 {
        return;
    }
    // SAFETY: stderr becomes the real one again, which closes the pipe's last writer; the reader
    // closes its own copy of the real one once it has passed everything on.
    unsafe { dup2(real, 2) };
    let start = std::time::Instant::now();
    while !DRAINED.load(SeqCst) && start.elapsed() < DRAIN_WAIT {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The panic hook's report: the panic's message and place, and the stack where it happened.
pub fn panic(info: &std::panic::PanicHookInfo) {
    let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
    let what = format!("panic on the {thread} thread (the program exits with code 101):\n{info}");
    report(&what);
}

/// The fault handler's report (memory_guard.c), with its line: a guest memory fault, or a crash
/// of our own native code (a bad host pointer, an illegal instruction, an abort).
extern "C" fn fault(guest: i32, line: *const c_char) {
    // SAFETY: the handler passes its zero-terminated line.
    let line = unsafe { CStr::from_ptr(line) }.to_string_lossy();
    let what = if guest != 0 {
        "guest memory fault (the program exits with code 2)"
    } else {
        "crash of native code (the system ends the program, and macOS writes its own report too)"
    };
    report(&format!("{what}:\n{}", line.trim_end()));
}

/// Reads native address 0, outside guest memory (`--crash-test native`): a crash of our own code.
pub fn read_host_null() -> u32 {
    // SAFETY: none: it crashes on purpose.
    unsafe { std::ptr::read_volatile(std::hint::black_box(std::ptr::null::<u32>())) }
}

/// A fatal stop's report (bridge rt_fatal), with its lines.
fn fatal(text: &str) {
    report(&format!("fatal stop of the recompiled code (the program exits with code 2):\n{text}"));
}

/// Writes the report for `what`, once, and names it on stderr.
fn report(what: &str) {
    if REPORTED.swap(true, SeqCst) {
        return;
    }
    let stack = std::backtrace::Backtrace::force_capture();
    finish_output();
    let Some(folder) = FOLDER.get() else { return };
    let text = report_text(what, &stack.to_string(), &context(), &tail());
    let d = crate::platform::clock::mac_local_time();
    let name = format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}.txt", d.year, d.month, d.day, d.hour, d.minute, d.second);
    let path = folder.join(name);
    match std::fs::create_dir_all(folder).and_then(|_| std::fs::write(&path, text)) {
        Ok(()) => eprintln!("gorky17: crash report: {}", path.display()),
        Err(e) => eprintln!("gorky17: cannot write a crash report in {}: {e}", folder.display()),
    }
}

/// The output's last lines (the first, cut, line left out).
fn tail() -> String {
    let bytes: Vec<u8> = OUTPUT.lock().map(|t| t.iter().copied().collect()).unwrap_or_default();
    let full = bytes.len() >= TAIL;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    match (full, text.find('\n')) {
        (true, Some(i)) => text[i + 1..].to_string(),
        _ => text,
    }
}

/// The program's build (Build.txt beside it), command line and what it was doing.
fn context() -> String {
    let build = std::env::current_exe().ok().and_then(|e| std::fs::read_to_string(e.with_file_name("Build.txt")).ok()).unwrap_or_else(|| "unknown\n".into());
    let args: Vec<String> = std::env::args().collect();
    format!("build:\n{}command line: {}\n{}", indent(&build), args.join(" "), crate::testing::battle_replay::crash_context())
}

fn indent(text: &str) -> String {
    text.lines().map(|l| format!("  {l}\n")).collect()
}

fn report_text(what: &str, stack: &str, context: &str, output: &str) -> String {
    format!(
        "# Gorky 17 crash report\n\n{what}\n\n{context}\n## Stack (native; recompiled game functions are f_<address>)\n\n{stack}\n## The last output\n\n{output}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_holds_what_happened_its_stack_and_output() {
        let text = report_text("panic on the game thread:\nboom", "0: f_00401000\n", "build:\n  commit abc\n", "gorky17: last line\n");
        assert!(text.starts_with("# Gorky 17 crash report\n\npanic on the game thread:\nboom\n\nbuild:\n  commit abc\n"));
        assert!(text.contains("## Stack (native; recompiled game functions are f_<address>)\n\n0: f_00401000\n"));
        assert!(text.ends_with("## The last output\n\ngorky17: last line\n"));
    }
}
