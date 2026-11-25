# The exe: analysis results

What the static analysis of `Game/gorky17.exe` found: the code map, how code is reached, the instructions, the Windows surface, rendering, exceptions and the code the game copies into `.data`. Decisions in force are in `PROJECT.md`. Every number here is checked by `Tools/Analysis/Scripts/RebuildAnalysis.sh` and `Tools/Analysis/Scripts/RunReports.sh` (see "Reproducing the analysis").

## Tools

- **Ghidra 12.2** (headless `analyzeHeadless`, JDK 25 from Homebrew): function discovery, jump tables, cross-references, decompiler output. Project in `Tools/Analysis/Output/GhidraProject/`; our Java scripts in `Tools/Analysis/Ghidra/Scripts/`.
- **Rust analyzer** `Tools/Analysis/Analyzer/` (`iced-x86` 1.22, `serde_json`): independent cross-check, instruction inventory, code-copy study. Build output in `Tools/Analysis/Analyzer/target/` (git-ignored).
- **Python scripts** in `Tools/Analysis/Scripts/`, reading the raw exe through the shared PE reader `ReadPE32.py` plus the JSON exports.
- Read-only: nothing in `Game/` changes. Output goes to `Tools/Analysis/Output/` (exports `Functions.json`, `VTables.json`, `CallGraph.json`, `Undefined.json`, `Orphans.json`, `CrossCheck.json`, `Instructions.json`, `Exceptions.json`, `Decompiled/*.c`; logs in `Logs/`).

## Code map

**8,351 functions; every byte of `.text` is classified.** `.text` is 1,077,248 bytes; code ends at 0x507442, the rest is section padding.

| What | Share |
|---|---|
| Code inside functions (956,492 bytes) | **88.8%** |
| Decoded code outside functions (4 KB) | 0.4% |
| Dead code (undecoded, unreachable) | ~5% |
| Alignment padding and section tail | ~5% |
| Small tables inside `.text` (e.g. an index table at 0x43f7a8) | ~0% |

**Parts** (the linker puts the libraries after the program; found by `FindRuntimeBoundary.py`: from 0x4f6163 to the end exactly 1 call goes back into earlier code, the runtime's `entry` calling FUN_004012a0, the game's `WinMain`; from 0x4e4ce0 only 2):

| Part | Addresses | Functions | Bytes |
|---|---|---|---|
| Game code (incl. its exception pieces) | 0x401000–0x4e4cdf | 7,451 | 832,873 |
| libjpeg 6b (strings "Copyright (C) 1998, Thomas G. Lane", "6b  27-Mar-1998"; calls no Windows functions) | 0x4e4ce0–0x4f6162 | 176 | 70,142 |
| MSVC C runtime | 0x4f6163–0x507441 | 724 | 53,477 |

All three are translated like game code (`PROJECT.md`): translated, the C runtime and libjpeg keep their exact behaviour (`rand()` sequences, `printf` formatting, `qsort` order, decoding) on the game's 32-bit memory and structures.

**Ghidra's default auto-analysis** finds 5,206 functions (959,105 bytes decoded, 783,065 inside functions, 113,563 undefined); 552 `Unwind@…` and 29 `Catch@…` exception pieces, 42 C runtime functions recognized by name, 135 thunks. The rest of the functions are created by our scripts (see "How code is reached").

**Padding:** MSVC starts each function on a 16-byte boundary and fills the gap with `90` (NOP): 6,960 runs (54.8 KB), 6,945 ending exactly on a 16-byte boundary. Also 440 runs of `CC` (4.6 KB), mostly library code. Padding classified by `ClassifyUndefined.py`: 53,508 bytes.

**Undefined bytes** (111,816 after function discovery; `ExportUndefined.java` → `Undefined.json`, `ClassifyUndefined.py` → `UndefinedClassified.json`): only 8 of 7,376 ranges have any reference into them.

| What | Bytes |
|---|---|
| Padding (`90`/`CC` only) | 53.5 KB (48%) |
| Undecoded code (e.g. 0x41a0f0, 0x43e8f0, 0x4c2b30 FPU method, 0x44e4a0, 0x4fdfa7 C runtime math) | ~55 KB (49%) |
| Section tail after 0x507442 | 3 KB |
| Small tables | 0.1 KB |

**The undecoded code is an unreachable island** (`DeadCodeCheck.py`): 402 of its 438 ranges (44 KB) are never called, jumped to, or stored anywhere; 16 are targets of relative `call`/`jmp`, but all 19 such call sites lie in undecoded code themselves; 20 small ranges (1.2 KB) have their address stored somewhere. Probable cause: unused functions the linker kept (hypothesis, not verified). The recompiler's run-time check for unknown jump targets catches anything the analysis got wrong.

**Orphan code left (4 KB in 33 ranges):** 0x4e41e5 (2.4 KB, the middle of a function reached by a jump at 0x4e4b17), 24 small data-referenced pieces (1.5 KB, e.g. 0x4b18d1, 0x45ea70, 0x4f8a04; some are `switch` cases of the C runtime's float-math jump tables 0x530000/0x530654, e.g. 0x4fddcd `fstp st(0); fld1; ret`), 6 tiny pieces after calls.

**Data inside code:** at 0x43f180 a table of `04` bytes decodes as a jump to 0x04040404. The recompiler must not translate such data as code.

## How code is reached

- **Direct calls:** `ExportCallGraph.java` → `CallGraph.json`, 21,434 call sites (383 to imports; calls through import thunks are resolved to the import).
- **Vtables** (`FindVTables.java` → `VTables.json`, 270 tables of code pointers in `.rdata`/`.data`): 231 vtables (2–67 entries, median 49), 21 unreferenced, 13 mixed, 5 switch-table-like. **No RTTI**, so vtables sit back to back; they are split at every slot that code refers to. 770 distinct vtable targets were orphan or undefined code; `CreateFunctions.java` makes functions there (target list `VTableTargets.txt`, from `MakeVTableTargets.py`).
- **Callbacks:** 944 instruction constants (917 `push`, 27 `mov`) pointing to unowned, 16-byte-aligned decoded code, e.g. 0x4863c0 pushed 53 times as an argument. Functions created there.
- **Startup table** (`.data` 0x51b000–0x51bf3f, ends at `0xffffffff`): 961 code pointers plus 15 null slots, run by the C runtime's `_initterm` (which skips nulls). Each entry is a small stub that constructs a global object and registers its destructor (e.g. 0x401960 `call 0x401970; jmp 0x401980`, or `jmp X` → `mov ecx, <object>; jmp <constructor>`). Example chain: table 0x51bd88 → thunk 0x4c91a0 → stub 0x4c91b0 (`mov ecx, 0x6d2070; jmp`) → constructor 0x4c91c0 (6,242 bytes). Functions for the 961 entries and the 1,621 addresses their stubs `call`/`jmp` to come from `MakeStartupTargets.py`.
- **Exception handler stubs:** 373, each `mov eax, <FuncInfo>; jmp 0x4f631b` (the shared C++ handler), one per function using exceptions, packed without alignment. Found from every `push -1; push <stub>` prologue (bytes `6A FF 68 <addr>`).
- **Tail calls:** Ghidra records `jmp <function>` as a call. When a stub was created before its tail-call target, Ghidra absorbed the target into the stub; `SplitTailCalls.java` splits the 5 such cases (stubs at 0x418d20, 0x458840, 0x4c91b0, 0x4cffd0, 0x4d0020; targets 0x418d30, 0x458850, 0x4c91c0, 0x4d0000, 0x4d0050) and the thunks 0x418d10 and 0x4c91a0 are re-created afterwards.
- **Switch tables:** 81 resolved by the analyzer (Ghidra resolves more). MSVC shapes in this exe: `cmp idx, N; ja default; jmp [idx*4 + table]`; the bound in a register (`mov ebp, 4; cmp eax, ebp`); two-level (`mov cl, byte [eax + bytetable]; jmp [ecx*4 + table]`, entries = max(byte table) + 1), also with the index from a stack variable (FUN_004dd39c, FUN_004e6290); a mask instead of a compare (`and edx, 3`); the compare on the variable the index came from (unoptimized library code). The optimizer moves unrelated instructions (e.g. FPU code) between `cmp` and `ja`. **Rule for the recompiler: use Ghidra's switch targets wherever our resolver has none.**
- **Shared code:** some functions (mostly C runtime assembly, e.g. `_strstr`, FUN_00500ac0) `jmp` into the middle of another function. Ghidra gives each byte one owner. **The recompiler must support jumps into the middle of functions.**
- **The 21 unreferenced vtable candidates** (`UnreferencedTables.py`): 14 two-entry tables (0x512fdc–0x5135b0) point only into the dead-code island (classes never constructed); 0x50f050 has one entry in dead code and one inside a function; 4 are pieces of the startup table; 2 (0x530000, 0x530654) are jump tables of the C runtime's float routines.

### Cross-check with iced-x86

The analyzer decodes each function from its entry, follows the code (stopping at `ret`, the no-return functions `__exit` and `__CxxThrowException@8`, and tail calls), resolves jump tables, and compares the bytes it reaches with Ghidra's ranges (`ExportFunctions.java` writes the `noReturn` flag).

- **8,334 of 8,351 functions match exactly**; bytes reached 956,478 of Ghidra's 956,492.
- **2 reach less:** the C runtime's hand-written `memcpy`/`memmove` (FUN_004f6a90, FUN_004f95d0, identical code, 7 small jump tables each, bounds set far away). Ghidra resolves them.
- **15 reach more:** 710 of their extra bytes are shared code.
- The jump-table resolver rebuilds the window before a jump from instructions already decoded forward (backward decoding can pick a misaligned window that swallows the real `cmp`), looks back up to 64 instructions, and repeats until nothing changes.

**The 45 unresolved indirect jumps are all explained** (the analyzer lists them):

| Kind | Count | Handling in the recompiler |
|---|---|---|
| Jump to a Windows import through the import table (`jmp [0x508xxx]`) | 11 | call the runtime's implementation |
| Virtual-method tail calls (`jmp [eax+0Ch]`…) | 9 | run-time dispatch table |
| `memcpy`/`memmove` jump tables | 18 | Ghidra's targets |
| `jmp eax`: 4 in the C runtime's exception unwinding, 1 a "call the hook if installed" stub at 0x493920–0x493949 (function pointers in globals 0x6b6a40…) | 5 | run-time dispatch table |
| C runtime float-math dispatch `jmp [ebx]` (tables 0x530000, 0x530654) | 2 | run-time dispatch table |

## Instructions

`analyzer inventory` (same walk as the cross-check, each reachable instruction counted once) → `Instructions.json`. **289,583 instructions, 128 mnemonics.**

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
- **CPU detection at 0x470770:** toggles EFLAGS bit 21 (`pushfd`/`popfd`) to see whether `cpuid` exists, runs `cpuid` (0x470812), executes `xorps xmm0, xmm0` in a `try` block (0x47092a) to test OS support for SSE. The runtime decides what the emulated `cpuid` reports.
- **MMX:** one routine around 0x41c3f2 (10 `movq`, 2 `emms`), plus the copied routine 0x480f90 (see "Code copied into `.data`").
- **Rare x87** (mostly C runtime math): `fsin`/`fcos`/`fptan`/`f2xm1`/`fyl2x`/`fxam`/`fldpi`, and `fnsave`/`frstor`/`fnstenv`/`fldenv`/`fnclex`. They need the exact x87 stack and status word; rounding modes matter for `__ftol`.
- Others: `xlatb` (3), `cmpsw` (2), `jecxz` (1), `seta` (1).
- **`.text` is never modified** (`CheckSelfModifying.py`): it is `CODE EXECUTE READ`, and `VirtualProtect`, `WriteProcessMemory` and `FlushInstructionCache` are not imported nor loaded at run time. The game does copy and patch 20 routines into `.data` (next section but one).

**The recompiler must handle:** all integer x86 with exact flags; the x87 FPU with register stack and control/status words; `rep` string instructions; `fs:[0]`; MMX moves; an emulated `cpuid`; indirect calls and jumps through a dispatch table with a run-time check that logs unknown targets; jumps into the middle of functions; tail calls; C++ exception unwinding.

## Imports and Windows surface

`SummarizeRegions.py`, by caller (calls made by the import thunks themselves not counted). **136 imported functions in use**, 13 of 149 never called directly.

- **Game only (80):** window, messages and dialogs (USER32); `DirectDrawCreate`, `DirectDrawEnumerateA`; all 8 Miles `AIL_quick_*`; AVI (`AVIStream*`, `ICLocate`, `ICSendMessage`, only from dead code); COM (`CoInitialize`, `CoCreateInstance`, `CoUninitialize`); registry; threads (`CreateThread`, `ExitThread`, `Sleep`); `QueryPerformanceCounter`/`Frequency`; file search (`FindFirstFileA`…), file mapping, `CreateDirectoryA`, `GetLocalTime`, `OutputDebugStringA`.
- **C runtime only (49):** heap (`HeapAlloc`…, `VirtualAlloc`), environment and command line, console/std handles, text conversion (`LCMapString*`, `CompareString*`, `GetStringType*`, `WideCharToMultiByte`), `ReadFile`/`WriteFile`/`SetFilePointer`, exception plumbing (`RtlUnwind`, `RaiseException`, `UnhandledExceptionFilter`), `ExitProcess`.
- **Both (7):** `CreateFileA`, `CloseHandle`, `DeleteFileA`, `GetModuleHandleA`, `LoadLibraryA`, `GetProcAddress`, `MultiByteToWideChar`.
- **Never called directly (13):** `GetOEMCP`, `GetACP`, `GlobalAlloc`, `GlobalFree`, `_lclose`, `_lwrite`, `OpenFile`, `SetCursorPos`, `GetFocus`, `DeleteObject`, `GetDIBits`, `CreateCompatibleBitmap`, `SelectObject`.

**Loaded at run time** (`ShowCallArguments.py`: disassembles the instructions before each call and resolves pushed data addresses to strings or GUIDs): `winmm.dll!timeGetTime` (the game clock's fallback when there is no performance counter), `user32.dll!MessageBoxA` (error boxes) plus `GetActiveWindow`/`GetLastActivePopup` (C runtime), `DDRAW.DLL!DirectDrawEnumerateExA` (if present, else the imported `DirectDrawEnumerateA`), `KERNEL32!IsProcessorFeaturePresent` (C runtime).

**COM:** one object type, `CoCreateInstance(CLSID_AMMultiMediaStream {49C47CE5-9BA4-11D0-8212-00C04FC32C45}, IID_IAMMultiMediaStream {BEBE595C-9A6F-11D0-8FDE-00C04FD9189D})`: DirectShow's multimedia streaming into a DirectDraw surface, for the 15 `.asf` cutscenes in `Game/avi/`.

**Video:** always the DirectShow/ASF player. FUN_0045d620 swaps `.avi` → `.asf` and calls FUN_00436ae0; it shuts Miles down around each video and restarts it at 44.1 kHz, 16-bit, stereo. The AVIFile player (FUN_0045d240, FUN_0045cfb0) is dead code; the `.avi` files it names don't exist in the GOG release. Decompiled: `Decompiled/Video.c`, `VideoPlay.c`.

**Sound:** the 8 Miles "quick" functions, 44.1 kHz, 16-bit, stereo.

**Files:** saves are `SaveGame\%d.sav`; folders are searched with `%s\*.*`.

Reading constants as GUIDs gives false positives (code bytes, import slots): restrict to data sections and known GUIDs.

## Rendering technology

`FindKnownGuids.py` matches every 16-byte value in the data sections against Ghidra's known GUIDs (`iids.txt`, `guids.txt`). The exe holds Microsoft's whole `dxguid.lib` table; 11 GUIDs are referenced by code:

| GUID | Used at | Meaning |
|---|---|---|
| `IDirectDraw4` | 0x43785c, 0x438296, 0x43f098 | DirectDraw of DirectX 6 |
| `IDirect3D3` | 0x4378e3, 0x4382c9 | Direct3D 6, by `QueryInterface` on the DirectDraw object |
| `IDirect3DTexture2` | 0x4097d4, 0x40cee2 | textures (`QueryInterface` on a surface) |
| `IDirect3DRGBDevice`, `IDirect3DRampDevice`, `IDirect3DRefDevice`, `IDirect3DNullDevice` | 0x40689f, 0x406836, 0x43861a, 0x438449, … | Microsoft's software devices, for device selection |
| `IDirectDrawGammaControl` | 0x407029 | brightness |
| `IAMMultiMediaStream`, `IDirectDrawMediaStream` | 0x43696c, 0x436bdb | video into a DirectDraw surface |

(`CDirect3DRMLight` at 0x4688c1 is probably a coincidental value; Retained Mode is not used.) Strings: "Software Renderer", "Texture located in %s memory", "rgb565", "rgb332", "MMX technology %s", "Select New Direct3D Driver"; registry keys `Software\Metropolis\Gorky17 Demo`, `Software\Metropolis\Odium Demo`.

**Rendering is DirectDraw + Direct3D 6 at 640×480, 16-bit color**, with the game's own software rasterizer as an alternative (decompiled: `Tools/Analysis/Ghidra/Scripts/Decompile.java` → `Decompiled/Renderer.c`):

- **FUN_00406700** builds the device list: only 640×480 modes with >8 and ≤16 bits per pixel; skips the Ramp device, flags the RGB software device; then copies an existing Direct3D device entry to **0x53d538** and names it "Software Renderer" (string 0x51ca28).
- **FUN_00438270** (per driver): `DirectDrawCreate`, `QueryInterface(IDirectDraw4)`, `QueryInterface(IDirect3D3)`, `GetCaps`, `EnumDevices` (callback FUN_00438400).
- **FUN_004378d0** (renderer setup): `QueryInterface(IDirect3D3)`, `FindDevice`; without hardware support textures go to system memory (`0x800`) instead of video memory (`0x4000`); then `EnumZBufferFormats`. One renderer class (0x170 bytes, constructor FUN_00437640); setup always creates Direct3D.
- **The mode flag:** FUN_00406e10 sets **0x54b150** = (chosen entry == 0x53d538) at 0x407004 (`cmp ecx, 0x53d538; sete al`).
- **Drawing splits on the flag** (`SoftwareRenderer.py`): 4 triangle functions read it and call the game's rasterizers `f_0043ca40` (textured, lit, translucent: splits a triangle into lines drawn by one of the span routines) and `f_0043e6e0` (flat). 3 also hold the Direct3D draw for flag 0: `f_0040a710` and `f_0040e780` call `DrawIndexedPrimitive` (`IDirect3DDevice3` method 0x74, triangle list), `f_0040c0d0` calls `DrawPrimitive` (0x70, triangle fan); 4 draw calls in all, vertex format from the global 0x51c9d0. The fourth, `f_0040d810`, has no Direct3D call; its other branch calls `f_0043e100` (not explained).
- **So:** flag 1 → the game draws triangles itself with the span routines (hand-written C in `copied_spans.c`); flag 0 → `DrawPrimitive`/`DrawIndexedPrimitive`, implemented on Metal (`RUNTIME.md`).

## C++ exceptions

`ExceptionUsage.py` reads the exe's own tables (ThrowInfo per `throw`; FuncInfo → try blocks → handlers per `catch`); decompiled in `Decompiled/Exceptions.c`. `ExportExceptions.py` writes `Exceptions.json` for the recompiler (373 FuncInfo tables, 549 cleanup actions, continuation jump 0x004f62ae).

- **35 throw sites:** 18 `Exception`, 11 `MeshTemplate::Exception` (all in the mesh loader FUN_0044d960), 6 rethrows. No other types.
- **The error functions** FUN_00401ca0 and FUN_00401f20 format a message, log it, call a reporting method on a global object, then throw `Exception`.
- **WinMain** (FUN_004012a0, called from the C runtime startup at 0x4f6676) has 2 `catch(Exception)` blocks that end the game cleanly (return 0); fatal errors land there after every destructor on the way has run.
- **25 functions have try blocks, 29 handlers, no `catch(...)`.** 21 handlers resume after their try block; 8 pass the error on (6 rethrow, 2 throw a new `Exception`). Examples: FUN_00410bb0 (named-resource cache) frees a half-built entry and carries on; FUN_0044d960 catches `MeshTemplate::Exception`, cleans up and continues.
- **Exceptions are real control flow:** execution continues in an older function after a `catch`, skipping call frames. Only the 25 functions with try blocks are continuation targets, so only they need the recompiler's resume wrapper (`RECOMPILER.md`).
- No RTTI; 552 unwind pieces; the handler chain is `fs:[0]`.

## Code copied into `.data`

`.text` is never written, but the game copies **20 routines** out of it into fixed, 32-byte-aligned buffers in `.data`, patches them and calls the copies through pointers. The port runs them as hand-written C (`copied_code.c`, `copied_spans.c`; `RECOMPILER.md`, "Code the game copies into `.data`"). Study: `analyzer code-copies` (`Tools/Analysis/Analyzer/src/code_copies.rs`, log `Logs/CodeCopies.txt`).

- **Who copies:** `f_0043b500` 16 routines (0x43b6c0…0x43c780, 190–526 bytes, pointers in 0x63e0a4…0x63e0e0); `f_0040cba0` one of 3 by color depth (0x40ca20 / 0x40caa0 / 0x40cb20, pointer 0x53d0e0, buffer 0x53d100, set up once by `f_0040cc30`); `f_00481090` the MMX routine 0x480f90 (249 bytes, pointer 0x6b4c60, buffer 0x6b4b40). 1,891 instructions in all.
- **What's patched:** all 20, 147 patches: 58 immediates and 73 displacements (shift counts, masks, pitches, sizes, table addresses), 12 ModRM bytes (0x480f90: each `psrlw`/`psllw mm, n` switches between right and left shift by the pixel format), and 4 on opcodes: at 0x43d506 the game applies 0x43bd00's patcher (`f_0043d880`) to the 0x43be40 copy and then runs it (`f_0043a550`). On Windows that would corrupt the copy: a game bug on a path that probably never runs (unconfirmed).
- **When:** the 16 table routines are patched right before each use by patcher functions (`f_0043d6a0`…`f_0043db00`, `f_0043c920`/`9e0`/`a10`) with per-call values (positions, sizes, colors), then passed as argument 4 to 8 drawing functions that `call [esp+N]` (`f_00438eb0`, `f_004393e0`, `f_00439840`, `f_00439ca0`, `f_00439fa0`, `f_0043a550`, `f_0043a9d0`, `f_0043ae50`). The other 4 are patched at setup and called directly (`call [0x53d0e0]` at 0x40d2e7, `call [0x6b4c60]` at 0x4818d8). The patched bytes are the routines' parameters: they specialize the 16-bit drawing routines (565 vs 555, clipping, sizes). The 16 table routines are the span loops of the Software Renderer's rasterizer.
- **Safe to move:** no routine has a relative jump or call that leaves it.
- Not explained: one "passed as argument 7" to `f_0043d790` (likely a push sequence across a branch).

## Reproducing the analysis

- **`Tools/Analysis/Scripts/RebuildAnalysis.sh [OutputDir]`** (default `Tools/Analysis/Output`; the folder must not already hold a Gorky17 project) re-imports the exe and replays every change to the Ghidra project in order, running each stage's read-only reports after it:
  1. Import + full auto-analysis (`PrintStats.java`, `PrintGaps.java`): the default-analysis numbers in "Code map".
  2. `FindVTables.java` → `VTables.json`; `ExportFunctions.java` → `Functions.json`: vtables and their 770 targets (94,672 of 176,040 orphan bytes start at vtable targets).
  3. `CreateFunctions.java` at vtable targets (769 created) and callbacks (944): 6,929 functions, 932,107 bytes inside, 28,191 orphan bytes.
  4. `ClassifyOrphans.java` → `Orphans.json`, `OrphanBreakdown.py`: startup code 19,249 bytes, exception stubs 3,640.
  5. `CreateFunctions.java` at startup entries, stub targets and exception stubs (`MakeStartupTargets.py`; 1,323 created, 5 skipped inside another function; it never creates a function inside an existing one): 8,346 functions, 4,048 orphan bytes.
  6. `ExportUndefined.java`, `ClassifyUndefined.py`, `DeadCodeCheck.py`: the undefined-bytes table and the dead-code island.
  7. `SplitTailCalls.java` and the thunk re-creation (`Step7Recreate.txt`), final `Functions.json` (8,351 functions, 956,492 bytes), `UnreferencedTables.py`.
- **`Tools/Analysis/Scripts/RunReports.sh [OutputDir]`** runs on the finished project: Ghidra exports (`CallGraph.json`, `Decompiled/*.c`), builds the analyzer if needed and runs the cross-check (`analyzer`), `FindRuntimeBoundary.py` and `SummarizeRegions.py` (parts, imports by caller), `analyzer inventory` and `CheckSelfModifying.py`, `ShowCallArguments.py` (run-time loading, COM), `FindKnownGuids.py` and `SoftwareRenderer.py` (rendering), `FindReferences.py` (AVI player), `ExceptionUsage.py` and `ExportExceptions.py`, `StartupPath.py`, `analyzer code-copies`. It also checks the studies behind `RUNTIME.md` and `DATAMINE.md` (threads, registry, clocks, window, device choice, sound, video, input, widescreen, game content).
- Both compare every documented number with a hard-coded expect (shared helper `Expect.sh`), print `ok` or `DIFF`, and exit 1 if anything differs. Everything generated goes into the output folder: the Ghidra project in `GhidraProject/`, logs in `Logs/`, the exports. To test without touching the default folder: `RebuildAnalysis.sh Tools/Analysis/Backup/RebuildTest`, then `RunReports.sh Tools/Analysis/Backup/RebuildTest`.
- **Lookup helpers:** `FindReferences.py` (who refers to an address), `PrintFunctionInfo.java`, `ReadValue.py`, `ReadVtable.py`, `FindString.py`, `ImportCallers.py`, `Callers.py`.
- Analyzer by hand:
  ```bash
  cargo build --release --manifest-path Tools/Analysis/Analyzer/Cargo.toml
  Tools/Analysis/Analyzer/target/release/analyzer Game/gorky17.exe Tools/Analysis/Output/Functions.json Tools/Analysis/Output/CrossCheck.json
  Tools/Analysis/Analyzer/target/release/analyzer inventory Game/gorky17.exe Tools/Analysis/Output/Functions.json Tools/Analysis/Output/Instructions.json
  ```
