# Runtime results (Phase 3)

What each Phase 3 milestone found, in detail. `PROJECT.md` has the summary. Every number here is checked by `Source/Runtime/TestRuntime.sh`. The M7 results (reaching `WinMain`) are in `Tools/Recompiler/RESULTS.md`.

## R0 Foundations

### Guest null pointers crash (2026-11-14)
**Problem.** The 4 GB guest memory was one `mmap`, readable and writable everywhere. A game bug that read guest address 0 got zeros and carried on. On Windows the same bug stops the program, because Windows never maps the lowest 64 KB. Such a bug would have shown up much later as strange game behaviour, with no clue where it came from.

**What was done.** `Source/Native/src/memory_guard.c` (hand-written C, called once by `loader.rs` right after the reservation):
- `mprotect` makes guest addresses 0x0–0xffff inaccessible (4 pages of 16 KB on Apple Silicon).
- A signal handler for SIGBUS and SIGSEGV (macOS reports a protected page as SIGBUS) runs on its own stack. If the faulting address lies inside guest memory, it prints one line and exits with code 2, like `rt_fatal`:
  `gorky17: fatal: guest read at guest address 0x00000010 (null pointer) in null_read+0xc (native pc …)`.
  - **Read or write** comes from the arm64 exception syndrome (data abort, bit 6 "WnR").
  - **The function** comes from `dladdr` on the native PC. A recompiled function is named after its guest address (`f_0040a710+0x3c`), so the report points straight at the game code.
- A fault outside guest memory is a crash of our own code: the handler restores the default and the program crashes as usual (SIGSEGV, exit code 139, with the macOS crash report).

**Why C:** the handler needs the exact layout of macOS's crash information (`siginfo_t`, `ucontext_t`, the arm64 registers and syndrome), which the C headers give. In Rust it would be copied by hand.

**Checks** (`TestRuntime.sh`, a test program `Source/Native/tests/test_memory_guard.c` that touches guest memory through `guest.h`'s macros, one access per run):
- a read at 0x10 stops with the report above (exit code 2);
- a write at 0xffff, the last guarded byte, stops with "guest write";
- a read at 0x10000, the first free address, works;
- a native null pointer (not guest memory) is the system's crash: exit code 139;
- the program exports all **8,439** game functions, which `dladdr` needs to name them.
- The game's startup touches nothing below 0x10000: it still reaches `WinMain` and stops at `USER32.DLL!LoadCursorA`, as before.

**Not covered:** there is no registers dump in the report (the handler doesn't know where the guest `Cpu` is). The guest code address is not printed either. The native function name gives the guest function, but not the instruction.

### The game's second thread: what it does and how it talks to the main thread (2026-11-14)
Study: `Tools/Analysis/Scripts/ThreadStudy.py` (raw bytes and the call graph), log `Logs/ThreadStudy.txt`, 10 checks in `RunReports.sh`.

**The whole surface is tiny.** `CreateThread` 1 call (in `f_00410ef0`), `ExitThread` 1 (in the thread body `f_00410f50`), `Sleep` 4, all inside these two and the waiter `f_004110a0`; no other code in the game calls `Sleep`. **No** synchronization function at all (critical sections, events, mutexes, `WaitFor…`, TLS, `Interlocked…`): the statically linked C runtime is the single-threaded one, and the two threads talk only through plain bytes.

**The protocol** (from the generated C of the three functions):

| Address | Meaning | Written by |
|---|---|---|
| `0x54c790` | the thread is alive | the thread: 1 at its start, 0 before `ExitThread` |
| `0x54c78d` | stop request | the main thread: cleared before `CreateThread`, set by the waiter |
| `0x54c78b` | drawing enabled | the main thread: cleared by the creator and the waiter; 5 times cleared and 5 times set again in 3 loading functions (`f_0041cc70`, `f_0041d720`, `f_0041dca0`) |
| `0x54c78c` | busy drawing a frame | only the thread body |
| `0x54c794` | frame counter | the thread, once per loop |

- **The thread** (`f_00410f50`, 64 KB stack): while no stop is requested, if drawing is enabled, an animation is loaded (`0x54c528`) and the game's window is in front (`GetForegroundWindow` = `[0x535880]`), it sets busy, draws one frame of the animation centred on the 640×480 screen (`f_004080c0`, `f_0040be30`, `f_0041b920`, `f_004081c0`: 11 functions in all through direct calls; their DirectDraw calls are COM methods, which the call graph doesn't follow), clears busy, then `Sleep(20)`. On a stop request it clears "alive" and calls `ExitThread`. Started from `f_0041f090` and stopped from there and from 0x41fe1b: a **loading animation** (inferred from this pattern; not yet seen running).
- **Creator** `f_00410ef0`: waits (`Sleep(0)` loop) until an old thread is gone, then `CreateThread`. The handle is thrown away.
- **Waiter** `f_004110a0`: disables drawing, requests the stop, then `Sleep(0)` until busy is clear and the thread is gone.
- **Pausing the animation:** the loading functions clear "drawing enabled", call `f_0041cc00` (12 call sites in 2 functions) to make sure no frame is half drawn, do their work, and set it again.

**A hang in the original game.** `f_0041cc00` reads the busy byte **once**. If it is set, it jumps to itself forever (`0x41cc09: jmp 0x41cc09`): the compiler turned `while (busy) {}` on a plain variable into an endless loop. On Windows the game freezes whenever the main thread gets there while the thread is in the middle of a frame (a short window, so it was rare). This is exactly the risk of two real threads sharing plain variables (PROJECT.md, open question on threads).

**Decision (2026-11-14, user):** the thread runs like on Windows, as a real second thread, and is reconsidered in the Phase 5 rewrite. It is the loading screen shown between scene changes and before combat. What the runtime needs for it: a `Cpu`, a data block (`fs:[0]`) and a 64 KB guest stack per thread (the exception C already keeps its resume points and handler chain per `Cpu`); a lock around the Rust runtime's state (`static mut STATE` is single-thread today); the window and screen updated only from the main thread. Built when the game first calls `CreateThread`.
