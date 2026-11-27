//! Game threads: CreateThread, ExitThread and Sleep.
//!
//! The game starts a second thread for the loading screen's animation (0x410f50, started by
//! 0x410ef0): every 20 ms it draws the next picture straight onto the screen, until the main
//! thread sets a flag. The two threads share no locks, only flags and Sleep (the game imports
//! no other thread function).
//!
//! **One thread at a time.** Each game thread runs on a host thread of its own, but only the
//! one whose turn it is runs; the others wait here. The turn changes only inside Windows
//! functions: at `Sleep`, and at any Windows call once another thread's sleep is over
//! (`switch_point`). So no two threads ever touch guest memory or the runtime's state at once,
//! and in deterministic runs (clock.rs) the switches fall on the same calls every time.
//!
//! **Time slices:** like Windows, a thread that got the turn keeps it for at least a slice
//! (SLICE, 20 ms of clock time) unless it sleeps; otherwise two due threads would hand the turn
//! back and forth at every Windows call.
//!
//! **Who runs next:** the thread that has waited longest past its wake-up time; if none is due
//! yet, the clock moves on (really or virtually) to the earliest wake-up. Sleep(0) gives the
//! turn to any other thread that is due; in deterministic runs it also moves the clock on by one
//! step (clock.rs, STEP), so a thread that waits in a Sleep(0) loop lets virtual time pass, as
//! real time passes while it spins.

use bridge::raw::{Cpu, arg, push32, stdcall_return, wr32};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

unsafe extern "C-unwind" {
    /// native.o (threads.c): runs a thread's start function; 1 if it ended with ExitThread.
    fn rt_run_thread(c: *mut Cpu, start: u32) -> i32;
    /// native.o (threads.c): back to rt_run_thread of the calling thread.
    fn rt_exit_thread() -> !;
}

/// Host stack of every game thread (the game's code runs on it as C), like the first one's.
const HOST_STACK: usize = 64 << 20;
/// Thread handles (CreateThread): THREAD_HANDLES + 4 * thread number.
const THREAD_HANDLES: u32 = 0x0000_7000;
/// The least time a thread keeps the turn before another due thread gets it (switch_point).
const SLICE: Duration = Duration::from_millis(20);
/// Windows' default stack size, for CreateThread with 0.
const DEFAULT_STACK: u32 = 1 << 20;
/// Return address pushed for a thread's start function; its `ret` only pops it (like
/// main.rs CALLBACK_RETURN), and rt_run_thread returns.
const THREAD_RETURN: u32 = 0xfffe_0020;

struct Thread {
    /// When it may run again (time since the start, clock.rs).
    wake: Duration,
    alive: bool,
}

struct Scheduler {
    /// The thread whose turn it is. Thread 0 is the first one (WinMain's).
    current: usize,
    /// When it got the turn (time since the start, clock.rs).
    since: Duration,
    threads: Vec<Thread>,
}

static SCHEDULER: Mutex<Scheduler> = Mutex::new(Scheduler { current: 0, since: Duration::ZERO, threads: Vec::new() });
static TURN: Condvar = Condvar::new();
/// Threads alive besides the first: while 0, `switch_point` costs nothing.
static OTHERS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// This host thread's game thread number.
    static ME: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn scheduler() -> std::sync::MutexGuard<'static, Scheduler> {
    let mut s = SCHEDULER.lock().unwrap_or_else(|e| e.into_inner());
    if s.threads.is_empty() {
        s.threads.push(Thread { wake: Duration::ZERO, alive: true });
    }
    s
}

/// Gives the turn to the next thread (see the module comment) and returns when it is this
/// thread's turn again. The caller has set its own wake-up time (or ended).
fn reschedule(mut s: std::sync::MutexGuard<'static, Scheduler>) {
    let me = ME.with(|m| m.get());
    let n = s.threads.len();
    // The others in turn after me, then me: among equal wake-ups the others go first.
    let next = (1..=n)
        .map(|k| (me + k) % n)
        .filter(|&i| s.threads[i].alive)
        .min_by_key(|&i| s.threads[i].wake)
        .expect("no thread alive");
    let clock = &mut crate::state().clock;
    let wake = s.threads[next].wake;
    clock.wait_until(wake);
    if next != me {
        if crate::state().trace {
            eprintln!("  thread {me} -> thread {next} at {} ms", clock.now().as_millis());
        }
        s.current = next;
        s.since = clock.now();
        TURN.notify_all();
    }
    while s.current != me || !s.threads[me].alive {
        if !s.threads[me].alive {
            return; // ended: ExitThread goes on to leave the host thread
        }
        s = TURN.wait(s).unwrap_or_else(|e| e.into_inner());
    }
}

/// Called at every Windows call: lets another thread run if its sleep is over and this one has
/// had its slice.
pub fn switch_point() {
    if OTHERS.load(Ordering::Relaxed) == 0 {
        return;
    }
    let mut s = scheduler();
    let me = ME.with(|m| m.get());
    let now = crate::state().clock.now();
    if now >= s.since + SLICE && s.threads.iter().enumerate().any(|(i, t)| i != me && t.alive && t.wake <= now) {
        s.threads[me].wake = now;
        reschedule(s);
    }
}

/// Sleep(ms).
pub fn sleep(ms: u32) {
    let clock = &mut crate::state().clock;
    let pause = if ms == 0 && clock.is_deterministic() { crate::clock::STEP } else { Duration::from_millis(ms as u64) };
    let mut s = scheduler();
    let me = ME.with(|m| m.get());
    s.threads[me].wake = clock.now() + pause;
    if ms == 0 && !clock.is_deterministic() {
        std::thread::yield_now();
    }
    reschedule(s);
}

/// CreateThread: a guest stack and data block, and a host thread that waits for its turn.
fn create(start: u32, param: u32, stack_size: u32) -> u32 {
    let k = &mut crate::state().k32;
    let size = if stack_size == 0 { DEFAULT_STACK } else { stack_size.next_multiple_of(0x1_0000) };
    let stack = k.regions.reserve(None, size).expect("no guest memory for a thread's stack");
    let tib = k.regions.reserve(None, 0x1000).expect("no guest memory for a thread's data block");
    let mut s = scheduler();
    let number = s.threads.len();
    let now = crate::state().clock.now();
    s.threads.push(Thread { wake: now, alive: true });
    OTHERS.fetch_add(1, Ordering::Relaxed);
    drop(s);
    if crate::state().trace {
        eprintln!("  thread {number} created: start {start:#x}, parameter {param:#x}, stack {stack:#x}-{:#x}, data block {tib:#x}", stack + size);
    }
    std::thread::Builder::new()
        .name(format!("game thread {number}"))
        .stack_size(HOST_STACK)
        .spawn(move || run(number, start, param, stack, size, tib))
        .expect("cannot start a host thread");
    THREAD_HANDLES + 4 * number as u32
}

/// A game thread's host thread: waits for its first turn, runs the start function, ends.
fn run(number: usize, start: u32, param: u32, stack: u32, size: u32, tib: u32) {
    ME.with(|m| m.set(number));
    let mut s = scheduler();
    while s.current != number {
        s = TURN.wait(s).unwrap_or_else(|e| e.into_inner());
    }
    drop(s);
    // Registers, data block (as loader.rs sets up the first thread's) and stack.
    let mut c: Cpu = unsafe { std::mem::zeroed() };
    c.fs_base = tib;
    wr32(tib, 0xffff_ffff);
    wr32(tib + 4, stack + size);
    wr32(tib + 8, stack);
    wr32(tib + 0x18, tib);
    c.esp = stack + size;
    c.fpu.control = 0x27f;
    push32(&mut c, param);
    push32(&mut c, THREAD_RETURN);
    let how = unsafe { rt_run_thread(&mut c, start) };
    if crate::state().trace {
        eprintln!("  thread {number} ended ({}, exit code {:#x})", if how == 1 { "ExitThread" } else { "returned" }, c.eax);
    }
    end(number, stack, tib);
}

/// Marks the thread ended and gives the turn on; its host thread then finishes. Its stack and
/// data block are given back, as Windows frees a thread's stack when it ends (the game never
/// closes the thread's handle, but on Windows that keeps only the handle; ours is only a number).
fn end(number: usize, stack: u32, tib: u32) {
    let regions = &mut crate::state().k32.regions;
    regions.release(stack);
    regions.release(tib);
    let mut s = scheduler();
    s.threads[number].alive = false;
    OTHERS.fetch_sub(1, Ordering::Relaxed);
    reschedule(s);
}

/// Runs the thread function `name`. False if it isn't one of these. ExitThread doesn't return.
pub fn call(c: &mut Cpu, name: &str) -> bool {
    match name {
        "KERNEL32.DLL!Sleep" => {
            sleep(arg(c, 0));
            stdcall_return(c, 1, 0);
        }
        "KERNEL32.DLL!CreateThread" => {
            // (security, stack size, start, parameter, flags, thread id out)
            let (stack_size, start, param, flags, id_out) = (arg(c, 1), arg(c, 2), arg(c, 3), arg(c, 4), arg(c, 5));
            if flags != 0 {
                crate::fatal(c, start, &format!("CreateThread with flags {flags:#x} (not supported yet)"));
            }
            let handle = create(start, param, stack_size);
            if id_out != 0 {
                wr32(id_out, (handle - THREAD_HANDLES) / 4 + 1);
            }
            stdcall_return(c, 6, handle);
        }
        "KERNEL32.DLL!ExitThread" => {
            c.eax = arg(c, 0);
            unsafe { rt_exit_thread() };
        }
        _ => return false,
    }
    true
}
