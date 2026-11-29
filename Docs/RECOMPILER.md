# The recompiler

How the x86 code of `gorky17.exe` becomes C, and the hand-written C it relies on. The design (memory model, CPU state, flags, control flow, x87, exceptions, threads) is in `Tools/Recompiler/Design.md`; this file holds facts of the current implementation the code doesn't show. Checks: `Tools/Recompiler/TestRecompiler.sh`, `Source/Native/TestCopiedCode.sh`, `Source/Verify/TestRuntime.sh`.

## Commands, inputs and outputs
- **Code:** `Tools/Recompiler/src/` (Rust, iced-x86); the PE reader and switch-table logic are shared with the analyzer. Commands: `translate` (named functions), `generate` (whole program plus `dispatch.c`; `BuildGame.sh` runs it with `Source/Native/hooks.txt`), `report` (coverage and the x87/MMX forms the game uses), `snippets` (test cases given as machine-code bytes; refuses bytes that don't decode to the named form).
- **Inputs:** `Functions.json` (Ghidra's functions and ranges) and `Exceptions.json` (`Tools/Analysis/Scripts/ExportExceptions.py`: try blocks, catch handlers, the continuation jump at 0x4f62ae, FuncInfo cleanup actions).
- **Output:** one C function per x86 function, each original instruction as a comment. Unsupported input stops with the address and instruction.
- **Coverage:** every instruction of every function translates (`report` shows 0 untranslated).

## Guest memory and CPU state (`Source/Native/include/guest.h`)
- Guest memory accesses use types with clang's `aligned(1)` and `may_alias`: the game does unaligned reads and reads the same bytes as different types, which plain C pointer casts forbid.
- Rust's copy of the CPU struct is checked at startup against the C compiler's layout.

## Instructions
- **Flags:** computed per function; clang removes unused flag work (Design section 4).
- **`pushfd`/`popfd`** keep bits 18 (AC) and 21 (ID), so the game's `cpuid` test (flip bit 21) succeeds.
- **String instructions** follow x86 exactly: direction flag, count 0 does nothing (flags included), `repe`/`repne` stop on ZF after decrementing `ecx`, elements copied one at a time (overlap behaves like x86). 16-bit addresses, segment overrides and odd prefixes are refused; the game has none.
- **x87** (83 forms; `report` lists them): `fld`/`fstp m80` and `fnsave`/`frstor` convert to/from 80-bit (exact for every double); transcendental instructions use the C math library. **Not emulated:** exception flags (status bits 0–7), the precision setting, partial `fprem` (always complete). Values are `double`, not 80-bit; with Windows' default control word (53-bit precision) this matches the real x87 bit for bit.
- **MMX:** only the forms the game uses (`report`). MMX instructions set the x87 top to 0 and mark all registers full, as Intel specifies. The game uses MMX for 8-byte copies and the cross-fade (0x480f90).
- **`cpuid`** reports an Intel Pentium II (family 6 model 5, "GenuineIntel"; FPU, MMX, FXSR, no SSE). The game's detection (0x4707a0, "Examining CPU type") stores Pentium II or newer at 0x659110, MMX at 0x659114, SSE at 0x659118; SSE is tested with `xorps` in a `try` block, which is unreachable here and becomes an empty statement.

## Control flow
- **Inside a function:** `goto` labels. A Ghidra body may include code before the entry (`strchr`: 0x4f6fb0–0x4f6fb4 before 0x4f6fc0), so a function starts with a jump to the entry.
- **Calls:** jumps to another function's entry are tail calls; indirect calls and `jmp [import]` go through dispatch; falling out of a function or returning from a no-return call is fatal.
- **Shared code:** a jump into the middle of another function is followed and the code **copied** into the jumping function (e.g. `strstr` into `strchr`, C++ catch code sharing blocks with its parent).
- **Calls into the middle of a function** (`call $+5` in the C runtime's exception code) get a function at that address.
- **Switch tables:** a C `switch` on the target *address*; any other address is fatal. Most tables get their length from the bound check before the jump; targets outside Ghidra's ranges are decoded and copied like shared code (this resolves 0x4b18ca, which Ghidra didn't). The `memcpy`/`memmove` tables, whose index doesn't start at 0, take every nearby entry that points into the function as a case.
- **Dispatch:** a sorted table of every function; anything else goes to the runtime, which tries the copied routines (below), then the pixel converters the game assembles at run time (hand-written in `Source/Native/src/generated_code.c`; tested in `TestRuntime.sh`), then Windows functions by name.
- **Code reached only through pointers** (Design section 5): Ghidra makes no functions of it, so every 32-bit immediate and aligned data word pointing into code no decoded function covers becomes a function. Excluded: catch continuations, padding, values landing mid-instruction (0x480047 is a 16-bit table entry in dead code), words inside runs of ≥ 4 text-like words. Examples: 0x406250 (an empty `ret` pushed as a function pointer by array destructor helpers and `atexit`), `_except_handler3` 0x4f8a04, `__try`/`__except` filters, C runtime float hooks, exception stubs without `push -1`, small vtables in `.rdata`, the 20 routines copied into `.data`. Labels used as numbers (`RtlUnwind`'s return address, `_CallSETranslator`) need nothing.

## Exceptions (`Source/Native/src/exceptions.c`)
- **Throw to catch:** `_CxxThrowException`, `__CxxFrameHandler` and `call_catch_block` (`f_004f9e8a`, which runs each catch block) are the game's recompiled C runtime; `RaiseException` and `RtlUnwind` are ours. While a handler runs, a record of Windows' own sits on top of the `fs:[0]` chain, and the C runtime depends on it (Design section 9). A catch that copies the thrown object checks it first with `IsBadReadPtr`, `IsBadWritePtr` and `IsBadCodePtr` (ours answer bad outside 64 KB to 2 GB).
- **Continuations:** the catch funclet returns the continuation (decoded from the funclets; some only the C runtime jumps to, e.g. 0x403e2b, 0x40fdc0) and `_JumpToContinuation` jumps there. The recompiler turns that jump into `rt_continue`, which tells the bridge (`rt_continuing`: the log and the runtime frames left, `RUNTIME.md`, "The bridge and the hooks") and `_longjmp`s to the catching function's resume point.
- **SEH `__except` blocks have no continuation**, so a rethrow from a catch block (`throw;`) stops the port. That is left so (`PROJECT.md`, "Decisions in force"): the game throws only on errors in its data, and none of the runtime tests' runs throws once. `call_catch_block` runs the catch block inside the C runtime's own `__try`/`__except` (scope table 0x513008), whose filter (0x4f9f26) takes a rethrow. `_except_handler3` (0x4f8a04, code Ghidra made no function of) then unwinds, sets ebp to the frame's and calls the `__except` block (`call [scope entry + 8]` at 0x4f8a87). On Windows that call never returns: the block (0x4f9f30) resets esp from `[ebp-0x18]` and returns continuation 0 from `call_catch_block`, so the exception goes on outward. The generated C returns into `_except_handler3` instead, which reads a scope table from a frame that is gone (a guest read at 4). Seen with `--level no_such_place`: the sprite read error is caught and passed on.

## Hooks and width patches
- **Hooked functions** are the bridge's declarations with `hook = entry` or `hook = replace` (`Source/Bridge/src`); `generate` reads them with `Source/Bridge/declared_hooks.rs`, the same scanner the bridge's build script uses for its startup check, so the calls and the hooks come from one list. A hooked address that isn't a function entry stops `generate` (exit 2).
- **Width patches** are `Source/Native/hooks.txt`: one line each, the instruction's address, `width`, the literal, an optional multiplier, a name. A bad line, an address that isn't an instruction, or a literal not found in the instruction stops `generate` (exit 2).
- **`replace`:** the runtime may do the work instead, or decline and run the original.
- **`width`:** the instruction's immediate gets the frame's extra width added (optionally scaled), so fixed screen widths and edges follow the frame. Which patches exist and why: `RUNTIME.md` (widescreen sections).

## Code the game copies into `.data`
In `Source/Native/src/copied_code.c` and `copied_spans.c`. The game copies 20 routines from `.text` into `.data` buffers, patches them and calls the copies (study: `analyzer code-copies`, `ANALYSIS.md`). The port runs them as hand-written C; a safety check stops the program if a copy differs from what the C expects.
- **Color depth** (8/16/32-bit): per step, add a 2×2 block of packed values from two rows and turn the sums into pixels through the tables at 0x53d2e4…; arguments in `ecx`/`edx`.
- **Cross-fade** (0x480f90): cdecl, 5 arguments (destination, source, pixel count, weight A, weight B). Image A at source + the patched offset (0x96000 = one 640×480 screen); patched shift direction comes from the ModRM byte (any other value stops the program); 4 pixels per step, loaded before writing; `emms` only if a step ran. The caller has a non-MMX fallback at 0x481904.
- **Span routines** (16, software 3D renderer): textured and lit, unlit with color key, darkening, flat, translucent, additive; each with or without z test, z write and stipple. Deltas are divided like `cdq; idiv`; a light accumulator's low 11 bits count pixels. Only the real patch spots of 0x43be40 are accepted, so the game bug at 0x43d506 (another routine's patcher applied to it) stops the program with a message.

## Before `WinMain`
The C runtime's startup runs from the entry point 0x4f6676, then the static initializers, then `WinMain` (0x4012a0). The initializers already read files (`adjust.kdt`, `dat\Common\lang.dat`; `adjust.dat`, looked for first, doesn't exist). The C runtime reaches `GetACP` through its own pointer table. Its `open` asks `GetFileType` about each handle and closes it unless it's a disk file. Loader and Windows stand-ins: `RUNTIME.md`.

## Tests
- **`Tools/Recompiler/TestRecompiler.sh`:** generated code against the whole game with a minimal PE loader (switches, `strstr`, dispatch, stack pointer after calls); the game's library and memory functions vs. the Mac's; CPU detection; a throw through `Cache::get` 0x410bb0; known answers for MMX and `fldl2e` from Intel's manual; coverage, refusals, width patches, planted bugs in `exceptions.c`.
  - **Against real x86 under Rosetta:** flag helpers, string instructions, every x87/MMX form the game uses (translated by `snippets`). Rosetta is not installed on this Mac (removed by the macOS 27.2.1 update), so these are skipped and reported as skipped. Rosetta leaves the x87 top unchanged on MMX instructions (Intel says 0), so MMX cases don't compare the top.
- **`Source/Native/TestCopiedCode.sh`:** for several sets of patch values a patched exe is translated by the recompiler as the reference, and the C must leave the same memory and kept registers; a changed copy and the 0x43d506 bug path stop.
- Most test groups check themselves with planted bugs that must fail exactly the affected cases.
