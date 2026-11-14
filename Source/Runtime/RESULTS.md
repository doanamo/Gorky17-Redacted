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
