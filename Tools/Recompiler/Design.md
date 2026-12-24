# Recompiler design (Phase 2)

*Status: **approved 2026-11-13**. Revised 2026-11-14: the generated code is **plain C**; exceptions use `setjmp`/`longjmp` (section 9). Nothing is implemented yet.*

The recompiler reads `gorky17.exe` plus the Phase 1 analysis and writes **plain C source code** (functions, structs, `goto`) that does exactly what the x86 code did. It is not meant to be readable. clang compiles it to native arm64. Windows functions (imports, DirectDraw/Direct3D, Miles, DirectShow) are provided by the **runtime in Rust** (Phase 3).

```
gorky17.exe + Tools/Analysis/Output/*.json ──► Recompiler (Rust) ──► Build/Generated/*.c   ──► clang ─┐
                                                                                               ├──► one native Mac app
                                            Runtime (Rust: Windows APIs, Metal, audio, video) ─┘
```

Because we ship prebuilt binaries (decided 2026-11-13), the recompiler runs only on our machines. Users never need Ghidra, Rust or clang.

---

## 1. Principles
1. **Faithful first, fast later.** The generated code behaves exactly like the x86 code, including its stack, flags and memory layout. Optimizations come only after the game runs correctly.
2. **The game's memory looks exactly like on Windows.** Same addresses, same layout, 32-bit pointers. Then every pointer the game stores, compares or does arithmetic on stays valid.
3. **One uniform way to call anything.** Recompiled functions, Windows functions, COM methods and callbacks are all reached through guest addresses, so indirect calls need no special cases.
4. **Debuggable, not pretty.** The output isn't meant to be read like source code, but one C function per x86 function, named after its address (`f_004012a0`), with the original instructions as comments, keeps debugging possible.

## 2. Memory: one 4 GB block (the "guest" memory)
- At startup the runtime reserves **4 GB of address space** (one `mmap`, not yet backed by RAM). Guest address `a` lives at host address `mem + a`.
- The exe's sections are copied to their original addresses: image base 0x400000, `.text` 0x401000, `.rdata` 0x508000, `.data` 0x51b000, … (Phase 1, Known facts).
- Every memory access in generated code goes through macros:
  ```c
  #define M32(a) (*(g32 *)(mem + (uint32_t)(a)))   // likewise M8, M16, M64, MF32 (float), MF64 (double)
  ```
  `g32` is `uint32_t` with clang's `aligned(1)` and `may_alias` attributes, so unaligned access and reading the same bytes as different types are legal C (`Source/Native/include/guest.h`).
  x86 and arm64 are both little-endian, and arm64 handles unaligned access, so this is a plain load or store.
- The **heap** (`HeapAlloc`, `VirtualAlloc`), **thread stacks** and **per-thread data** (`fs:[0]`) are all allocated by the runtime *inside* guest memory.
- Fits the WebAssembly option: a WebAssembly memory is also one 32-bit space.

## 3. CPU state and calling convention
- One struct per thread holds the x86 registers:
  ```c
  typedef struct Cpu {
      uint32_t eax, ecx, edx, ebx, esp, ebp, esi, edi;   // as unions with ax/al/ah... (guest.h)
      Flags flags;                                        // only for functions that pass flags, see 4
      uint32_t df;                                        // direction flag
      Fpu fpu;                                            // x87 state, see 6
      uint32_t fs_base;                                   // per-thread data block (fs:[0])
  } Cpu;
  ```
  The real definition is in `Source/Native/include/guest.h`.
- **Every recompiled function has the same C signature:** `void f_00401234(Cpu *c);`.
- **Arguments stay on the guest stack, exactly as on x86.** A `call` pushes a real return address onto the guest stack (`esp -= 4; M32(esp) = 0x401239;`) and calls the C function; `ret 8` pops it and adds 8 to `esp`.
  - This handles cdecl, stdcall, `this` in `ecx` and variable arguments without knowing any function's signature.
  - It matters because Ghidra's calling conventions are mostly "unknown" (Phase 1, step 2), and the C runtime's exception code reads return addresses from the stack.
- Generated code keeps the general registers and the x87 stack in local variables inside a function and writes them back around calls (`Docs/RECOMPILER.md`).

## 4. Flags
x86 instructions set flags (zero, sign, carry, overflow…), but most flags are overwritten before anything reads them.

**Implemented (2026-11-14), simpler than first proposed:** each C function keeps the six flags in a **local variable** `Flags f`, set by small inline helpers in `guest.h` (`c->eax = add32(&f, c->eax, 5);`, conditions `if (CC_L(f)) goto …`). Because `f` is local, clang's optimizer does the liveness analysis itself: it deletes every flag computation that nothing reads and turns `test ecx,3; je` into `tst; b.eq` (two arm64 instructions). No own liveness analysis and no lazy flags needed.
- **Assumption, checked by the recompiler:** flags don't pass between functions. The recompiler finds the exceptions automatically: functions that read flags at entry ("take") and functions whose callers read flags right after the call ("return"). Only around those do flags go through `c->flags`. In this game: `0x4f894d` takes flags; `__fload_withFB` (`0x4feed5`) and `0x4fef18` return them (hand-written x87 math helpers of the C runtime). No indirect call is followed by a flag read.
- The helpers are tested against **real x86 instructions** under Rosetta (`Source/Native/tests/test_flags.c`, section 11).
- Earlier proposal, kept as a fallback if this ever becomes too slow to compile: own liveness analysis, direct conditions, lazy flags.

## 5. Control flow
| x86 | Generated code |
|---|---|
| jumps inside a function | `goto L_00401234;` (C labels per block) |
| conditional jumps | `if (cond) goto …;` |
| direct `call` | push return address, `f_target(c);` |
| `ret` / `ret N` | pop return address, `esp += N`, `return;` |
| `switch` table (103 jumps) | the target is loaded from the table exactly like x86, then a C `switch` **on the target address**, each case `goto` its label; any other address → `rt_fatal`. Cases: the table entries, with the length from the bound check before the jump (81 jumps, the analyzer's `switch_targets`); for `memcpy`/`memmove`'s 22 hand-written tables (index not starting at 0) every entry around the table that points into the function (extra cases are harmless) |
| tail call: `jmp` to another function's start (Phase 1 steps 5, 7) | `f_target(c); return;` |
| **jump into the middle of another function** (shared code) | the shared code is **duplicated** into each function that jumps to it: decoding follows the code from the jump target until known code, another function's entry or an exit (15 functions, 370 copied instructions); switch targets outside Ghidra's ranges are added the same way |
| **call into the middle of a function** (2: the `call $+5` trick in the C runtime) | the recompiler adds a function at that address (`added` in the report) |
| **code reached only through pointers** (86 functions Ghidra never made: `push 0x406250` to the C runtime's array helpers, SEH handlers and filters, float hooks, small vtables, exception stubs, routines the game copies) | the recompiler adds a function for every 32-bit immediate and aligned data word that points into code no decoded function covers (`function::missing_code_pointers`, added 2026-11-14), except catch continuations, padding, numbers that land mid-instruction (the uncovered gap is decoded from its start) and words inside text (runs of ≥ 4 text-like words) |
| indirect `call`/`jmp` (vtables, callbacks, imports, unresolved: Phase 1 step 13) | `dispatch(c, target)`: see 5.1 |

### 5.1 Dispatch table
- **Implemented (M3):** the generated `dispatch.c` holds a table of every function (8,439 entries since pointer-only code is added) and `dispatch(c, addr)`, which finds and calls the C function (a hash table, `Docs/RECOMPILER.md`).
- Any other address goes to the runtime's `rt_dispatch_external(c, addr)`: code the game copied into `.data` (7.1), import and COM-method placeholders (see 8), or **a clear fatal message** naming the address for an unknown one. That's the run-time safety net from Phase 1: we add the address and recompile.
- Startup table entries, exception handler stubs and callbacks are all just entries in this table.

## 6. x87 floating point (7.5% of instructions, Phase 1 step 10)
- Emulated faithfully: 8 registers as a **stack with a top pointer**, plus the tag, status and control words.
- **Precision (decided: `double`):** x87 computes with 80-bit numbers; arm64 has only 64-bit `double`. Proposal: **use `double`**. The game stores values as 32- or 64-bit anyway; differences only show in rare edge cases. Real 80-bit emulation in software is possible but much slower.
- **Rounding control matters:** `fistp` and the C runtime's `__ftol` depend on the rounding mode set in the control word. The generated code honours it.
- `fsin`/`fcos`/`fptan`/`f2xm1`/`fyl2x`… map to the C math library. `fnsave`/`frstor`/`fnstenv`/`fldenv` convert to and from the 80-bit memory format.
- **Implemented (M4):** state in `c->fpu`, helpers `fpu_*` and `ST(i)` in `guest.h`; one rule per form in `instruction.rs` (83 forms in this game). Not emulated: exception flags, the precision setting, partial `fprem`. Tested form by form against the real x87 (`Source/Native/tests/test_fpu.c`, cases in `fpu_cases.h`, translated by `recompiler snippets`).
- **Speed, for later:** the stack lives in memory with a moving `top`. Within a function the stack depth is usually known at each instruction, so the recompiler could keep the registers in local variables (like the integer registers, section 3).

## 7. Other instructions
- **String instructions** (`rep movs/stos/scas/cmps`, 1,505 uses): **implemented (M4)** as helpers in `guest.h` (`rep_movs32(c)`, `repne_scas8(c, &f)`), one element at a time, honouring the direction flag; tested against the real instructions under Rosetta (`Source/Native/tests/test_string_instructions.c`).
- **MMX** (12 instructions in two copy loops, at 0x41c3f2 and 0x45ce8c): **implemented (M4)**: `movq` between memory and `c->fpu.mm[]`; like the real CPU, MMX instructions set the x87 top to 0 and mark all registers full, `emms` marks them empty. (Rosetta leaves the top unchanged, unlike Intel's manual; the tests don't compare it.) **Added 2026-11-14** for the cross-fade routine 0x480f90 (pointer-only code, 7.1): `movd`, `pand`, `por`, `paddw`, `pmullw`, `psrlw`/`psllw`/`psllq` by an immediate (lane helpers `mmx_*` in `guest.h`), and the x87 constant `fldl2e`; tested by known answers (11).
- **`cpuid`** (CPU detection at 0x4707a0): **implemented (M4)** as `cpuid(c)` in `guest.h`, which reports an Intel **Pentium II** (family 6 model 5: FPU, MMX, FXSR, **no SSE**). The game prints "Pentium II processor detected" and never runs its SSE test. The `pushfd`/`popfd` ID-bit test (0x470750) works because `popfd` keeps EFLAGS bits 18 and 21 (`c->eflags_other`); without that, the game would think it runs on a 486.
- **`xorps xmm0,xmm0`** (1, inside the SSE test): translated as an empty statement; it is unreachable with our `cpuid`, and no other instruction in the game uses SSE registers.
- **`fs:[0]`** (1,395 uses, all the exception chain): `M32(c->fs_base)`.

### 7.1 Code the game copies into `.data` and patches (found 2026-11-14)
- 20 routines are copied by the game out of `.text` into fixed buffers in `.data`, patched (147 patches: loop counts, offsets, base addresses, masks, shift directions, blend factors: really their parameters) and called there: 3 pixel converters for a locked surface (`f_0040cba0`), an MMX cross-fade (`f_00481090`) and the 16 span routines of the software 3D renderer (`f_0043b500`, re-patched before every draw). Study: `analyzer code-copies`.
- A static recompiler can't translate code that exists only at run time. **Decided (user): hand-written C** (`Source/Native/src/copied_code.c`, `copied_spans.c`), each routine reading its patched values from the copy in guest memory. `rt_copied_code` (asked first by `rt_dispatch_external`) runs the routine copied to a buffer after checking that every byte outside the known patch spots still equals the original (else a fatal message: catches the game bug at 0x43d506, which patches the wrong routine).
- Everything else: 128 mnemonics in total (Phase 1 step 10); each gets a C template with a test (see 11).

## 8. Windows functions, COM and callbacks
- **The import table in guest memory is filled with placeholder addresses**, e.g. 0xFFFF0000 + import number. Code that calls `[IAT entry]` reaches `dispatch()`, which recognizes the placeholder and calls the Rust function, e.g. `rt_CreateFileA(Cpu *c)`.
- The Rust function reads its arguments from the guest stack, sets `eax`, and pops its arguments if the Windows function is `stdcall`, exactly what the real one does.
- **COM objects** (DirectDraw, Direct3D 6, DirectShow): the runtime builds their **vtables in guest memory**, filled with placeholder addresses for its Rust methods. The game's `call [ecx + 0x1c]` then needs no special handling.
- **Callbacks** the game passes to Windows (window procedure, enumeration callbacks, thread functions): the runtime calls them with `dispatch()`, after pushing arguments on the guest stack.
- Logging lives in this layer: every call into the runtime can be logged. That's how we learn the exact DirectDraw/Direct3D methods used (Phase 1, open question).

## 9. Exceptions (C++ `throw`/`catch` and Windows SEH): the hardest part
Facts (Phase 1 steps 3, 10, 14): 35 `throw` sites, 29 `catch` blocks in 25 functions, 552 cleanup pieces, 373 handler stubs, the `fs:[0]` chain, and the C runtime's own unwinding code (`__CxxFrameHandler`, `RtlUnwind`, `jmp eax` continuations at 0x4f62ae…). Step 14: exceptions are **real control flow**. The error function throws after logging, WinMain catches to quit cleanly, and 21 of the 29 handlers resume and carry on (e.g. the mesh loader and a resource cache recover from failures).

**Decided (2026-11-14): let the translated MSVC runtime do almost all the work, and use `setjmp`/`longjmp` only as a "jump back to an older function" tool.**
- `throw` calls `RaiseException` (import). The **runtime** implements `RaiseException`/`RtlUnwind` like Windows: walk the guest `fs:[0]` chain and call each handler through `dispatch()`. The handlers are translated MSVC code: they find the right `catch` and run the cleanup pieces. The game's exceptions stay in guest memory, exactly as on Windows.
- **The one thing translated code can't do itself:** continue execution in a *different, older* function after a `catch`, leaving several host call frames at once. Host call chain at that moment:
  `WinMain → … → loader → … → error function → __CxxThrowException → RaiseException (Rust) → __CxxFrameHandler (translated) → continuation`
- **Only the 25 functions with try blocks** can be continuation targets (a continuation always lands in the function that owns the `catch`). Only they get a resume point; every other function stays plain:
  ```c
  void f_00412340(Cpu *c) {
      Resume r;                                   /* holds a jmp_buf and the guest frame address */
      uint32_t target = rt_resume_push(c, &r);    /* wraps _setjmp: 0 on entry, the target after a longjmp */
      switch (target) {
          case 0:        break;
          case 0x412455: goto L_00412455;         /* every possible continuation in this function */
          default:       fatal_unknown_continuation(c, target);
      }
      /* ... translated code, labels L_... ... */
      rt_resume_pop(c, &r);                       /* the function's single exit; the recompiler generates it */
  }
  ```
  (`rt_resume_push` must be a macro around `_setjmp`: `setjmp` only works when called in the function itself.)
- **The runtime** keeps the resume points as a per-thread stack. At a C runtime continuation site (`jmp eax` with a frame and a target), it finds the entry for that guest frame, drops every newer entry (those functions are being skipped), and calls `_longjmp(entry, target)`. `_setjmp`/`_longjmp` don't save the signal mask, which makes them faster on macOS.
- **Why this is safe here:**
  - C local variables changed after `setjmp` are unreliable after `longjmp`. Generated code keeps all CPU state in the `Cpu` struct and guest memory, never in locals across calls (the register and x87 locals are written back before every call, and functions with a resume point don't use them), and code after a continuation reloads everything from there.
  - Cost: one `_setjmp` per call of those 25 functions (mostly WinMain and loaders), nothing elsewhere.
  - WebAssembly: Emscripten supports `setjmp`/`longjmp`.
- **The catch: `longjmp` jumps over Rust functions** (`RaiseException`, and any Rust code that called back into generated code). See the rules in section 15.
- **Implemented (M5, 2026-11-14), all in C** (too low level for Rust):
  - **Analysis:** `Tools/Analysis/Scripts/ExportExceptions.py` writes `Exceptions.json`: the 25 functions with try blocks (found by the `push <handler stub>` in their prologue), their 29 catch funclets, and the C runtime's continuation jump (`jmp eax` at 0x4f62ae in `_JumpToContinuation`).
  - **Recompiler:** each catch funclet ends with `mov eax, <continuation>; ret`; the continuations (21, one per handler that resumes) are decoded as extra entry points of their function (Ghidra missed some: nothing but the C runtime jumps there). The **19** functions whose catches continue in them get the resume point shown above (the 6 others only rethrow); every exit drops it; a continuation that is a function of its own (0x410ce0) is called and returned from. The continuation jump becomes `rt_continue(c, c->eax)`. A function with a resume point must start with `push ebp; mov ebp, esp` (checked).
  - **Native C** (`Source/Native/src/exceptions.c`, built into `Build/Objects/native.o`): the resume stack (`Cpu.resume`) and `rt_continue`, which finds the catching function by its frame (`ebp + 4` = esp at entry) and `_longjmp`s there; Windows' `RaiseException` and `RtlUnwind` on the guest `fs:[0]` chain.
  - **Lesson (found by the test):** while a handler runs, Windows keeps a registration record of its own on top of the chain, and the C runtime depends on it (`_UnwindNestedFrames` re-links it after `RtlUnwind`; `_JumpToContinuation` removes exactly one record). Without it the catching function's record ended up pointing to itself. `RaiseException`/`RtlUnwind` now push it around every handler call; its handler (`RT_NESTED_HANDLER`, routed by the runtime like an import) lets the search go on. Windows' "nested exception" answer (skipping frames an outer search already visited) is not needed yet; watch rethrows.
- Fallbacks, if something unexpected shows up later:
  - C++ exceptions for just these 25 functions (the earlier design: zero cost until thrown, and allowed through `extern "C-unwind"` Rust functions).
  - A flag checked after every call (`if (c->unwinding) return;`): fully portable, but about 21,000 extra checks.

## 10. Threads
- The game calls `CreateThread` (purpose not known yet). Each guest thread becomes a real host thread with its own `Cpu`, guest stack and `fs:[0]` block. The memory is shared, as on Windows.
- The game imports **no synchronization functions** at all: no critical sections, mutexes, events, semaphores, `WaitForSingleObject`, `Interlocked…` or thread-local storage. The only thread functions are `CreateThread` and `ExitThread` (checked 2026-11-13). So the threads coordinate through plain shared variables and `Sleep`. We keep real threads unless that causes trouble; logging will show what the thread does.
- **Update 2026-11-14 (plan review):** one thread, created by `f_00410ef0`, body `f_00410f50`, probably a loading-screen animation. Recommended instead of freely running threads: only one runs at a time, switching at `Sleep`. Decided 2026-11-15 (`Runtime/Platform.md`, "The second thread and how threads run").

## 11. Testing
0. **Reference without downloads: Rosetta.** Apple's x86 translator is installed on this Mac. A test compiled for x86_64 runs the *real* instructions with inline assembly and compares them with our C helpers (`Source/Native/tests/test_flags.c`: 51 instruction/size combinations, about 20,700 cases each, all ok). It works for every integer instruction that exists in 64-bit mode; Unicorn may only be needed for x87 details and 32-bit-only instructions.
1. **Per-instruction tests against Unicorn: dropped 2026-11-14** (M6). The proposal was: run the generated code for an instruction against a **reference x86 emulator** with random inputs, and compare registers, flags and memory. Proposal: **Unicorn** (QEMU's CPU emulator, as a Rust crate). It needs a download, so ask before installing. Alternative: hand-written expected values (slower to write, less thorough).
2. **Function tests:** translated C runtime functions (`strlen`, `sprintf`, `qsort`, `__ftol`, libjpeg's decoder…) give the known results. Since M2: 9 functions compared with the Mac's C library on 20,000 random inputs each (`Source/Native/tests/test_library_functions.c`).
3. **Whole program:** everything compiles and links with a stub runtime, and the game reaches `WinMain`.
4. **Known answers** (since Rosetta is gone): instructions added later (MMX for the cross-fade, `fldl2e`) are checked against results worked out by hand from Intel's manual (`Source/Native/tests/known_answer_cases.h`, `test_known_answers.c`), with planted bugs that must be caught.
5. **Copied code** (`Source/Native/TestCopiedCode.sh`): the reference is the recompiler's translation of the original routine with the same patch values written into a copy of the exe (in the test's output folder); the hand-written C must leave the same memory, registers and stack for random inputs, over several sets of patch values.

## 12. Code layout
- `Tools/Recompiler/`: the tool, a Cargo project (Rust). It shares code with `Tools/Analysis/Analyzer/` through the analyzer's library (`src/lib.rs`: the PE reader so far; decoding walk and switch resolution move there when needed).
- `Source/Native/`: hand-written C that generated code compiles against: `include/guest.h` (CPU struct, memory macros), later C helpers (exception resume points, flag and x87 helpers), and C tests of the recompiler's output (`tests/`). Standard C naming (lowercase with underscores).
- `Source/Build.sh`: runs the recompiler and compiles its output. `Build/Generated/` (git-ignored, **never committed**: it's the game's code in another form): `functions.h` and the C files, 300 functions each by address (`code_000.c`… 28 files), later `dispatch.c`; `Build/Objects/`: compiled files combined into `game.o`.
- Custom code never goes into generated files. Overrides (our function instead of the original, kept as `orig_f_…`), hooks and readable names come from committed files the recompiler reads (2026-11-14). Width patches (an instruction's fixed screen width plus `rt_frame_extra()`, hooks file `width` lines) too (2026-11-18).
- Inputs: `gorky17.exe` (the game folder chosen in the launcher), `Tools/Analysis/Data/Functions.json` (entries, ranges, noReturn), Ghidra's switch targets (a new export), the startup table, the imports.

## 13. Milestones (small steps, each reported and checked)
| | Milestone | Done when |
|---|---|---|
| M1 ✓ | Skeleton: load exe + `Functions.json`, decode, emit code for **one simple function**, compile it with clang | done 2026-11-14: 3 functions compile and pass a C test (`TestRecompiler.sh`) |
| M2 ✓ | **All integer instructions** + flags; emit every function (no FPU yet: stubs) | done 2026-11-14: every integer instruction translates; the whole program generates and compiles (`TestRecompiler.sh`, 21 checks) |
| M3 ✓ | **Control flow**: blocks, calls, switches, tail calls, shared code, dispatch table | done 2026-11-14: no control-flow gaps left; switch tables, shared code and dispatch tested against the whole linked game (`TestRecompiler.sh`, 31 checks) |
| M4 ✓ | **x87 FPU**, MMX, string instructions, `cpuid` | done 2026-11-14: every instruction of all 8,353 functions translates; every x87/MMX form and string instruction matches the real CPU under Rosetta (`TestRecompiler.sh`, 56 checks) |
| M5 ✓ | **Exception prototype**: one `throw`/`catch` path works end to end with a minimal runtime | done 2026-11-14: the resource cache's catch (0x410bb0) cleans up and continues; `Source/Native/tests/test_exceptions.c` (`TestRecompiler.sh`, 64 checks) |
| ~~M6~~ | ~~Instruction tests against Unicorn for all 128 mnemonics~~ | **dropped 2026-11-14**: the Rosetta tests (flags, strings, x87/MMX) and the whole-game tests cover it; the game itself finds the rest |
| M7 ✓ | **Link with a stub runtime** (every import logs "not implemented") | done 2026-11-14: `Build/Game` starts, runs the C runtime's startup and the static initializers, and enters `WinMain` (`Source/Verify/TestRuntime.sh`) |
| + ✓ | **Pointer-only code and copied code** (after M7: the first exception reached 0x406250, in no function) | done 2026-11-14: 86 functions added, 0 instructions untranslated; the 20 copied routines run as hand-written C (`TestCopiedCode.sh`, 59 checks) |

Phase 3 (the real runtime) then makes `WinMain` run further, one Windows function at a time.

## 14. Decisions (2026-11-13)
1. Generated language: **plain C** (user's decision, 2026-11-14; first C++ in C style was chosen, then dropped). The code is generated, not meant to be read, and the only C++ feature it would use is exceptions, which `setjmp`/`longjmp` replace. A smaller toolchain: no C++ compiler mode or C++ runtime library. C++ classes for the game's vtables were rejected too. (Rust was considered: it would make the Phase 5 rewrite more direct, but has no `goto`.)
2. x87 precision: **64-bit `double`** (approved).
3. ~~Per-instruction tests against **Unicorn**~~ (approved 2026-11-13, dropped 2026-11-14 with M6).
4. Exceptions: the translated MSVC runtime does the work; **`setjmp`/`longjmp`** carry continuations into older functions, in the 25 functions with try blocks only (section 9). C++ exceptions stay as the fallback.
5. Folder: `Tools/Recompiler/` for the recompiler (Rust) and this design; generated code in `Build/Generated/` (approved).

## 15. Rules for Rust code that runs between generated functions
Applies to the Phase 3 runtime **and to every part re-implemented in Rust in Phase 5**. Since M5 the throw path itself (`RaiseException`, `RtlUnwind`, the handler loop, `rt_continue`) is C, so no Rust frame is jumped over there; the rules still apply to Rust code that calls generated code (callbacks, window procedures, Phase 5 rewrites), which a game exception can still jump over. The reason: a game exception can `longjmp` from deep inside the call chain to an older generated function, jumping over any Rust functions in between. Rust allows that only for functions that have nothing to clean up ("plain old frames").
1. **Know which Rust functions can be jumped over.** That's every Rust function that is on the call stack while generated code runs below it:
   - (Not `RaiseException`/`RtlUnwind` and the handler-calling loop: they are C since M5.)
   - Rust code that calls generated code: window procedures and other callbacks, `dispatch()`, and in Phase 5 any rewritten function that calls a not-yet-rewritten one.
   Rust functions that only do work and return (most Windows functions, Metal, audio) are never jumped over.
2. **Such functions hold nothing that needs cleanup while generated code runs:** no `Drop` values (`Vec`, `String`, `Box`, `Rc`, file handles), no held locks (`Mutex` guards, `RefCell` borrows). Keep their state in plain values, in guest memory, or in long-lived runtime structures. Finish or drop everything *before* calling into generated code.
3. **Use the `extern "C-unwind"` ABI** for Rust functions called from generated C, and for C functions Rust calls that may jump, so the compiler doesn't assume nothing can leave them early.
4. **A Rust function rewritten in Phase 5 that the game catches across** (it sits between a `throw` and its `catch`) either follows rule 2, or is rewritten together with its catching function, so the error becomes a normal Rust `Result` and no `longjmp` crosses it. The Step 14 list (`Tools/Analysis/Scripts/ExceptionUsage.py`) names the throwing and catching functions to watch.
5. **Never `panic!` across generated code.** A Rust panic must not unwind through C frames: abort with a clear message, or catch it with `catch_unwind` at the boundary.
6. **In the port**, the bridge (`Source/Bridge`) is where Rust meets the generated C: its own frames hold nothing, and the hooks it calls follow rule 2 (`Runtime/Platform.md`, "The bridge and the hooks").
7. **Test it:** M5's `test_exceptions` jumps over a C frame of the test (the "load method" standing in for runtime code that calls back into the game); add a test like it for each Rust function that may be jumped over.

