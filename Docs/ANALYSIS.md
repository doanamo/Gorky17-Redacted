# The exe: analysis results

What the static analysis of `gorky17.exe` (in the game folder chosen in the launcher) found. Decisions in force are in `PROJECT.md` and `DECISIONS.md`. Every number here is checked by `Tools/Analysis/Scripts/RebuildAnalysis.sh` and `RunReports.sh` (see "Reproducing the analysis").

## The game and its exe

- **Game data:** one language per release (the installed one can vary; the tests do not depend on it). A GOG install has 526 files (648 MB, installer leftovers included). The English and Polish GOG releases have the same paths and the same `gorky17.exe`. The language lives in `dat/common/lang.dat` (dialogues, strings), `voice.dat` (speech), `sprite.dat`, `avi/autro.asf` and `manual.pdf`. `dat/` has one folder per location (`sprite.dat`, `other.dat`); `avi/` has 15 `.asf` cutscenes. Also included: Miles Sound System DLLs and GOG's DirectDraw wrapper (`ddraw.dll`, `dxcfg.*`, not original). Content: `DATAMINE.md`.
- **`gorky17.exe`:** PE32, i386, MSVC C++ with the C runtime and libjpeg 6b linked statically; no packer. `.text` ≈1.0 MB at 0x401000 (file offset = address − 0x400000). It uses C++ exceptions (no RTTI). 149 imports: KERNEL32, USER32, GDI32, DDRAW (+ COM), Miles' 8 "quick" functions, DirectShow (videos), ADVAPI32 (registry). Source paths such as `D:\Pro\Work\Gorky17\Core\Rdzen.cpp` help name modules (some are Polish).

## Tools

- **Ghidra 12.2** headless (JDK 25): function discovery, jump tables, cross-references, decompiler. Scripts in `Tools/Analysis/Ghidra/Scripts/`.
- **Rust analyzer** `Tools/Analysis/Analyzer/` (`iced-x86`): independent cross-check, instruction inventory, code-copy study.
- **Python scripts** in `Tools/Analysis/Scripts/` (shared PE reader `ReadPE32.py`).
- Read-only: nothing in the game folder changes. Output goes to `Tools/Analysis/Output/` (JSON exports, `Decompiled/*.c`, `Logs/`).

## Code map

**8,351 functions; every byte of `.text` is classified.** `.text` is 1,077,248 bytes; code ends at 0x507442, the rest is section padding.

| What | Share |
|---|---|
| Code inside functions (956,492 bytes) | **88.8%** |
| Decoded code outside functions (4 KB) | 0.4% |
| Dead code (undecoded, unreachable) | ~5% |
| Alignment padding and section tail | ~5% |
| Small tables inside `.text` | ~0% |

**Parts** (the linker puts the libraries after the program; `FindRuntimeBoundary.py`: from 0x4f6163 to the end exactly 1 call goes back into earlier code, the runtime's `entry` calling the game's `WinMain` at 0x4012a0; from 0x4e4ce0 only 2):

| Part | Addresses | Functions | Bytes |
|---|---|---|---|
| Game code (incl. its exception pieces) | 0x401000–0x4e4cdf | 7,451 | 832,873 |
| libjpeg 6b (strings "Copyright (C) 1998, Thomas G. Lane", "6b  27-Mar-1998"; calls no Windows functions) | 0x4e4ce0–0x4f6162 | 176 | 70,142 |
| MSVC C runtime | 0x4f6163–0x507441 | 724 | 53,477 |

All three are translated like game code (`DECISIONS.md`), so the C runtime and libjpeg keep their exact behaviour (`rand()` sequences, `printf` formatting, `qsort` order, decoding).

**Ghidra's default auto-analysis** finds 5,206 functions (959,105 bytes decoded, 783,065 inside functions, 113,563 undefined); 552 `Unwind@…` and 29 `Catch@…` exception pieces, 42 C runtime functions recognized by name, 135 thunks. The rest are created by our scripts (see "How code is reached").

**Padding:** MSVC starts each function on a 16-byte boundary, filled with `90` (NOP): 6,960 runs (54.8 KB), 6,945 ending exactly on a 16-byte boundary. Also 440 runs of `CC` (4.6 KB), mostly library code. 53,508 bytes in all.

**Undefined bytes** (111,816 after function discovery): only 8 of 7,376 ranges have any reference into them.

| What | Bytes |
|---|---|
| Padding (`90`/`CC` only) | 53.5 KB (48%) |
| Undecoded code | ~55 KB (49%) |
| Section tail after 0x507442 | 3 KB |
| Small tables | 0.1 KB |

**The undecoded code is an unreachable island** (`DeadCodeCheck.py`): 402 of its 438 ranges (44 KB) are never called, jumped to, or stored anywhere; 16 are targets of relative `call`/`jmp`, but all 19 such call sites lie in undecoded code themselves; 20 small ranges (1.2 KB) have their address stored somewhere. Probable cause: unused functions the linker kept (not verified). The recompiler's run-time check for unknown jump targets catches anything the analysis got wrong.

**Orphan code left (4 KB in 33 ranges):** the middle of a function reached by a jump (0x4e41e5, 2.4 KB), 24 small data-referenced pieces (1.5 KB, some are cases of the C runtime's float-math jump tables 0x530000/0x530654), 6 tiny pieces after calls.

**Data inside code:** at 0x43f180 a table of `04` bytes decodes as a jump to 0x04040404. The recompiler must not translate such data as code.

## How code is reached

- **Direct calls:** 21,434 call sites (383 to imports, calls through import thunks resolved to the import).
- **Vtables** (270 tables of code pointers in `.rdata`/`.data`): 231 vtables (2–67 entries, median 49), 21 unreferenced, 13 mixed, 5 switch-table-like. **No RTTI**, so vtables sit back to back; they are split at every slot that code refers to. 770 distinct vtable targets were orphan or undefined code; functions are created there.
- **Callbacks:** 944 instruction constants (917 `push`, 27 `mov`) pointing to unowned, 16-byte-aligned decoded code. Functions created there.
- **Startup table** (`.data` 0x51b000–0x51bf3f, ends at `0xffffffff`): 961 code pointers plus 15 null slots, run by the C runtime's `_initterm` (which skips nulls). Each entry is a small stub that constructs a global object and registers its destructor, often through a thunk and a `mov ecx, <object>; jmp <constructor>` stub. Functions for the 961 entries and the 1,621 addresses their stubs `call`/`jmp` to come from `MakeStartupTargets.py`.
- **Exception handler stubs:** 373, each `mov eax, <FuncInfo>; jmp 0x4f631b` (the shared C++ handler), one per function using exceptions, packed without alignment. Found from every `push -1; push <stub>` prologue.
- **Tail calls:** Ghidra records `jmp <function>` as a call. When a stub was created before its tail-call target, Ghidra absorbed the target into the stub; `SplitTailCalls.java` splits the 5 such cases and re-creates the 2 affected thunks.
- **Switch tables:** 81 resolved by the analyzer (Ghidra resolves more). MSVC shapes in this exe: `cmp idx, N; ja default; jmp [idx*4 + table]`; the bound in a register; two-level (byte table then jump table, entries = max(byte table) + 1), also with the index from a stack variable; a mask instead of a compare; the compare on the variable the index came from (unoptimized library code). The optimizer moves unrelated instructions (e.g. FPU code) between `cmp` and `ja`. **Rule for the recompiler: use Ghidra's switch targets wherever our resolver has none.**
- **Shared code:** some functions (mostly C runtime assembly, e.g. `_strstr`) `jmp` into the middle of another function. Ghidra gives each byte one owner. **The recompiler must support jumps into the middle of functions.**
- **The 21 unreferenced vtable candidates** (`UnreferencedTables.py`): 14 two-entry tables point only into the dead-code island (classes never constructed); 1 has one entry in dead code and one inside a function; 4 are pieces of the startup table; 2 (0x530000, 0x530654) are jump tables of the C runtime's float routines.

### Cross-check with iced-x86

The analyzer decodes each function from its entry, follows the code (stopping at `ret`, the no-return functions `__exit` and `__CxxThrowException@8`, and tail calls), resolves jump tables, and compares the bytes it reaches with Ghidra's ranges.

- **8,334 of 8,351 functions match exactly**; bytes reached 956,478 of Ghidra's 956,492.
- **2 reach less:** the C runtime's hand-written `memcpy`/`memmove` (identical code, 7 small jump tables each, bounds set far away). Ghidra resolves them.
- **15 reach more:** 710 of their extra bytes are shared code.
- The jump-table resolver rebuilds the window before a jump from instructions already decoded forward: backward decoding can pick a misaligned window that swallows the real `cmp`.

**The 45 unresolved indirect jumps are all explained** (the analyzer lists them):

| Kind | Count | Handling in the recompiler |
|---|---|---|
| Jump to a Windows import through the import table | 11 | call the runtime's implementation |
| Virtual-method tail calls (`jmp [eax+0Ch]`…) | 9 | run-time dispatch table |
| `memcpy`/`memmove` jump tables | 18 | Ghidra's targets |
| `jmp eax`: 4 in the C runtime's exception unwinding, 1 a "call the hook if installed" stub | 5 | run-time dispatch table |
| C runtime float-math dispatch `jmp [ebx]` (tables 0x530000, 0x530654) | 2 | run-time dispatch table |

## Instructions

`analyzer inventory` (each reachable instruction counted once). **289,583 instructions, 128 mnemonics.**

| CPU feature | Instructions |
|---|---|
| 386 integer | 255,590 |
| 8086/186 basics | 12,146 |
| x87 FPU (8087/287/387) | 21,831 (7.5%; iced's `FPU` class alone: 21,112) |
| MMX | 12 |
| `cpuid` | 3 |
| SSE | 1 |

- Most common: `mov` 32.7%, `push` 14.8%, `call` 7.2%, then `add`, `pop`, `lea`, `test`, `cmp`, `je`, `ret`, `jmp`, `fld` (2.1%).
- **Prefixes:** `rep` 942, `repne` 509; no `lock`.
- **`fs:` 1,395 times, all `fs:[0]`:** the exception-handler chain; one per-thread slot.
- **CPU detection at 0x470770:** toggles EFLAGS bit 21 to see whether `cpuid` exists, runs `cpuid`, executes `xorps xmm0, xmm0` in a `try` block to test OS support for SSE. The runtime decides what the emulated `cpuid` reports.
- **MMX:** one routine around 0x41c3f2, plus the copied routine 0x480f90 (see "Code copied into `.data`").
- **Rare x87** (mostly C runtime math): `fsin`/`fcos`/`fptan`/`f2xm1`/`fyl2x`/`fxam`/`fldpi`, and `fnsave`/`frstor`/`fnstenv`/`fldenv`/`fnclex`. They need the exact x87 stack and status word; rounding modes matter for `__ftol`.
- Others: `xlatb` (3), `cmpsw` (2), `jecxz` (1), `seta` (1).
- **`.text` is never modified** (`CheckSelfModifying.py`): it is `CODE EXECUTE READ`, and `VirtualProtect`, `WriteProcessMemory` and `FlushInstructionCache` are neither imported nor loaded at run time. The game does copy and patch 20 routines into `.data`.

**The recompiler must handle:** all integer x86 with exact flags; the x87 FPU with register stack and control/status words; `rep` string instructions; `fs:[0]`; MMX moves; an emulated `cpuid`; indirect calls and jumps through a dispatch table with a run-time check that logs unknown targets; jumps into the middle of functions; tail calls; C++ exception unwinding.

## Imports and Windows surface

`SummarizeRegions.py`, by caller. **136 imported functions in use**, 13 of 149 never called directly.

- **Game only (80):** window, messages and dialogs (USER32); `DirectDrawCreate`, `DirectDrawEnumerateA`; all 8 Miles `AIL_quick_*`; AVI (only from dead code); COM; registry; threads (`CreateThread`, `ExitThread`, `Sleep`); `QueryPerformanceCounter`/`Frequency`; file search, file mapping, `CreateDirectoryA`, `GetLocalTime`, `OutputDebugStringA`.
- **C runtime only (49):** heap, environment and command line, console/std handles, text conversion, `ReadFile`/`WriteFile`/`SetFilePointer`, exception plumbing (`RtlUnwind`, `RaiseException`, `UnhandledExceptionFilter`), `ExitProcess`.
- **Both (7):** `CreateFileA`, `CloseHandle`, `DeleteFileA`, `GetModuleHandleA`, `LoadLibraryA`, `GetProcAddress`, `MultiByteToWideChar`.
- **Never called directly (13):** `GetOEMCP`, `GetACP`, `GlobalAlloc`, `GlobalFree`, `_lclose`, `_lwrite`, `OpenFile`, `SetCursorPos`, `GetFocus`, `DeleteObject`, `GetDIBits`, `CreateCompatibleBitmap`, `SelectObject`.

**Loaded at run time** (`ShowCallArguments.py`): `winmm.dll!timeGetTime` (the game clock's fallback when there is no performance counter), `user32.dll!MessageBoxA` (error boxes) plus `GetActiveWindow`/`GetLastActivePopup` (C runtime), `DDRAW.DLL!DirectDrawEnumerateExA` (if present, else the imported `DirectDrawEnumerateA`), `KERNEL32!IsProcessorFeaturePresent` (C runtime).

**COM:** one object type, `CoCreateInstance(CLSID_AMMultiMediaStream, IID_IAMMultiMediaStream)`: DirectShow's multimedia streaming into a DirectDraw surface, for the 15 `.asf` cutscenes in the game's `avi/`.

**Video:** always the DirectShow/ASF player; the game swaps `.avi` → `.asf` in the name, shuts Miles down around each video and restarts it at 44.1 kHz, 16-bit, stereo. The AVIFile player is dead code; the `.avi` files it names don't exist in the GOG release. Decompiled: `Decompiled/Video.c`, `VideoPlay.c`.

**Sound:** the 8 Miles "quick" functions, 44.1 kHz, 16-bit, stereo.

**Files:** saves are `SaveGame\%d.sav`; folders are searched with `%s\*.*`.

Reading constants as GUIDs gives false positives (code bytes, import slots): restrict to data sections and known GUIDs.

## Rendering technology

`FindKnownGuids.py` matches every 16-byte value in the data sections against Ghidra's known GUIDs. The exe holds Microsoft's whole `dxguid.lib` table; 11 GUIDs are referenced by code:

| GUID | Meaning |
|---|---|
| `IDirectDraw4` | DirectDraw of DirectX 6 |
| `IDirect3D3` | Direct3D 6, by `QueryInterface` on the DirectDraw object |
| `IDirect3DTexture2` | textures (`QueryInterface` on a surface) |
| `IDirect3DRGBDevice`, `IDirect3DRampDevice`, `IDirect3DRefDevice`, `IDirect3DNullDevice` | Microsoft's software devices, for device selection |
| `IDirectDrawGammaControl` | brightness |
| `IAMMultiMediaStream`, `IDirectDrawMediaStream` | video into a DirectDraw surface |

(`CDirect3DRMLight` at 0x4688c1 is probably a coincidental value; Retained Mode is not used.) Registry keys `Software\Metropolis\Gorky17 Demo`, `Software\Metropolis\Odium Demo`.

**Rendering is DirectDraw + Direct3D 6 at 640×480, 16-bit color**, with the game's own software rasterizer as an alternative (decompiled: `Decompiled/Renderer.c`):

- **Device list:** only 640×480 modes with >8 and ≤16 bits per pixel; skips the Ramp device, flags the RGB software device; then copies an existing Direct3D device entry to **0x53d538** and names it "Software Renderer".
- **Setup always creates Direct3D**; without hardware support textures go to system memory instead of video memory. One renderer class.
- **The mode flag:** **0x54b150** = (chosen entry == 0x53d538).
- **Drawing splits on the flag** (`SoftwareRenderer.py`): 4 triangle functions read it and call the game's rasterizers (textured/lit/translucent, which splits a triangle into lines drawn by one of the span routines, and flat). 3 also hold the Direct3D draw for flag 0: 4 draw calls in all, `DrawIndexedPrimitive` (triangle list) and `DrawPrimitive` (triangle fan). The fourth has no Direct3D call; its other branch calls 0x43e100 (not explained).
- **So:** flag 1 → the game draws triangles itself with the span routines; flag 0 → `DrawPrimitive`/`DrawIndexedPrimitive`, implemented on Metal (`Runtime/Direct3D.md`).

## C++ exceptions

`ExceptionUsage.py` reads the exe's own tables (ThrowInfo per `throw`; FuncInfo → try blocks → handlers per `catch`); decompiled in `Decompiled/Exceptions.c`. `ExportExceptions.py` writes `Exceptions.json` for the recompiler (373 FuncInfo tables, 549 cleanup actions, continuation jump 0x004f62ae).

- **35 throw sites:** 18 `Exception`, 11 `MeshTemplate::Exception` (all in the mesh loader), 6 rethrows. No other types.
- **The error functions** format a message, log it, call a reporting method on a global object, then throw `Exception`.
- **WinMain** has 2 `catch(Exception)` blocks that end the game cleanly (return 0); fatal errors land there after every destructor on the way has run.
- **25 functions have try blocks, 29 handlers, no `catch(...)`.** 21 handlers resume after their try block; 8 pass the error on (6 rethrow, 2 throw a new `Exception`). E.g. the named-resource cache frees a half-built entry and carries on.
- **Exceptions are real control flow:** execution continues in an older function after a `catch`, skipping call frames. Only the 25 functions with try blocks are continuation targets, so only they need the recompiler's resume wrapper (`RECOMPILER.md`).
- No RTTI; 552 unwind pieces; the handler chain is `fs:[0]`.

## Code copied into `.data`

`.text` is never written, but the game copies **20 routines** out of it into fixed, 32-byte-aligned buffers in `.data`, patches them and calls the copies through pointers. The port runs them as hand-written C (`RECOMPILER.md`, "Code the game copies into `.data`"). Study: `analyzer code-copies` (log `Logs/CodeCopies.txt`).

- **Who copies:** one function copies 16 routines (0x43b6c0…0x43c780, 190–526 bytes); one copies one of 3 by color depth (0x40ca20 / 0x40caa0 / 0x40cb20, set up once); one copies the MMX routine 0x480f90 (249 bytes). 1,891 instructions in all.
- **What's patched:** all 20, 147 patches: 58 immediates and 73 displacements (shift counts, masks, pitches, sizes, table addresses), 12 ModRM bytes (0x480f90: each `psrlw`/`psllw mm, n` switches between right and left shift by the pixel format), and 4 on opcodes: at 0x43d506 the game applies 0x43bd00's patcher to the 0x43be40 copy and then runs it. On Windows that would corrupt the copy: a game bug on a path that probably never runs (unconfirmed).
- **When:** the 16 table routines are the span loops of the Software Renderer's rasterizer. They are patched right before each use with per-call values (positions, sizes, colors), then passed as an argument to 8 drawing functions that `call [esp+N]`. The other 4 are patched at setup and called directly. The patched bytes are the routines' parameters: they specialize the 16-bit drawing routines (565 vs 555, clipping, sizes).
- **Safe to move:** no routine has a relative jump or call that leaves it.
- Not explained: one "passed as argument 7" to 0x43d790 (likely a push sequence across a branch).

## Reproducing the analysis

- **`Tools/Analysis/Scripts/RebuildAnalysis.sh [OutputDir]`** (default `Tools/Analysis/Output`; the folder must not already hold a Gorky17 project) re-imports the exe and replays every change to the Ghidra project in order, running each stage's read-only reports after it:
  1. Import + full auto-analysis: the default-analysis numbers in "Code map".
  2. Vtables and their 770 targets (94,672 of 176,040 orphan bytes start at vtable targets).
  3. Functions at vtable targets (769 created) and callbacks (944): 6,929 functions, 932,107 bytes inside, 28,191 orphan bytes.
  4. Orphan breakdown: startup code 19,249 bytes, exception stubs 3,640.
  5. Functions at startup entries, stub targets and exception stubs (1,323 created, 5 skipped inside another function; a function is never created inside an existing one): 8,346 functions, 4,048 orphan bytes.
  6. The undefined-bytes table and the dead-code island.
  7. Tail-call splits and thunk re-creation, final `Functions.json` (8,351 functions, 956,492 bytes), unreferenced tables.
- **`Tools/Analysis/Scripts/RunReports.sh [OutputDir]`** runs on the finished project: Ghidra exports, the analyzer cross-check and inventory, and every study above. It also checks the studies behind `Docs/Runtime/` and `DATAMINE.md`.
- **`Tools/Analysis/Scripts/AnalysisData.sh update [OutputDir]`** then copies the recompiler's inputs (`Functions.json`, `Exceptions.json`) into the committed `Tools/Analysis/Data` and records the exe's SHA-256; the build and tests check the chosen exe against it (`AnalysisData.sh check`).
- Both compare every documented number with a hard-coded expect (`Expect.sh`), print `ok` or `DIFF`, and exit 1 if anything differs. To test without touching the default folder: `RebuildAnalysis.sh Tools/Analysis/Backup/RebuildTest`, then `RunReports.sh Tools/Analysis/Backup/RebuildTest`.
- **Any output folder works, also in a worktree:** Ghidra's headless analyzer refuses a project path with any element starting with `.` (`GhidraURL` checks every element of the absolute path with `NamingUtilities.checkName`, against path traversal and hidden folders; spaces are allowed). It checks the path as given and doesn't resolve links, so when the folder's path holds a `.` element (`.worktrees/`) or a space (which the checks' unquoted paths would split), both scripts reach it through a link in a new temporary folder (`output_dir` in `Expect.sh`). In a worktree the default folder is the link to the main checkout's `Tools/Analysis/Output`, so the scripts write there.
- **Lookup helpers:** `FindReferences.py` (who refers to an address), `PrintFunctionInfo.java`, `ReadValue.py`, `ReadVtable.py`, `FindString.py`, `ImportCallers.py`, `Callers.py`.
- **Analysis reproducibility:** `RebuildAnalysis.sh` and `RunReports.sh` regenerate the whole analysis and check every number documented here. A new analysis step needs a saved script added to one of them, with an `expect` for each number it documents. Before calling the step done, re-test it in a separate folder (both scripts with `Tools/Analysis/Backup/RebuildTest`). No conclusion may rest on an inline command. A change that alters `Functions.json` or `Exceptions.json` also commits them (`AnalysisData.sh update`): the build reads only `Tools/Analysis/Data`.

## How to run Ghidra here

General know-how: `Tools/Analysis/Ghidra/SKILL.md` (read it first). Gorky specifics:
```bash
export JAVA_HOME=/opt/homebrew/opt/openjdk@25/libexec/openjdk.jdk/Contents/Home
H=/opt/homebrew/opt/ghidra/libexec/support/analyzeHeadless
P="$(cd Tools/Analysis/Output/GhidraProject && pwd -P)"
"$H" "$P" Gorky17 -process gorky17.exe -noanalysis -readOnly \
  -scriptPath Tools/Analysis/Ghidra/Scripts -postScript MyScript.java > Tools/Analysis/Output/Logs/MyScript.out 2>&1
```
- Project `Gorky17` is in `Tools/Analysis/Output/GhidraProject/`, logs in `Tools/Analysis/Output/Logs/`. Quote `"$P"` (the path has a space); keep the other paths relative.
- **In a worktree**, run this from the worktree itself, with its own scripts. `$P` is the main checkout's project, which the worktree's `Tools/Analysis/Output` links to: Ghidra refuses the unresolved path because of an element such as `.worktrees` (`Path element starting with '.' is not permitted`). Don't switch to the main checkout for it. (`RunReports.sh` and `RebuildAnalysis.sh` handle this themselves.) The project is shared, so a worktree only reads it (`-readOnly`).
- Re-import via `RebuildAnalysis.sh` (ask before deleting the Ghidra project).
