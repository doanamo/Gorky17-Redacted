# Analysis results (Phase 1)

The original analysis plan and the results of every step, with the Phase 1 summary at the end. The plan and the decisions in force are in `PROJECT.md`. Moved out of `PROJECT.md` on 2026-11-14, and from `Tools/Analysis/` to `Docs/` on 2026-11-23. The numbers here are checked by `Tools/Analysis/Scripts/RebuildAnalysis.sh` and `Tools/Analysis/Scripts/RunReports.sh`.

## Phase 1 analysis plan (historical: as written 2026-11-12)

*Kept as the record of what was planned. Later decisions differ in places: the C runtime is translated, not mapped to native functions (Step 9); the analyzer is in `Tools/Analysis/Analyzer/`; the Ghidra project is in `Tools/Analysis/Output/GhidraProject/`; there is no `REPORT.md` (the Phase 1 summary below is the report).*

**Goal:** a complete, machine-readable map of `gorky17.exe`. It must tell us whether static recompilation is feasible and give the recompiler its input. **Read-only:** all output goes to `Tools/Analysis/Ghidra/` and `Tools/Analysis/Output/`; nothing in `Game/` changes.

### Tools

| Tool | Role | Install (needs approval) |
|---|---|---|
| **Ghidra 12.2** (headless `analyzeHeadless`) | Main analysis: finding functions, resolving jump tables, cross-references, finding C runtime functions with its Function ID feature, decompiler output for reading | ✅ `brew install ghidra` (801 MB) |
| **JDK 25** | Required by Ghidra | ✅ installed automatically with Ghidra (389 MB) |
| **Rust / Cargo** | Our own tools | Already installed (1.99.1) |
| **`iced-x86` crate** | x86 decoder for our Rust analyzer (`Tools/Analysis/Scripts/analyzer/`), and later the recompiler's front end | Cargo downloads it from crates.io on the first build (a few MB of source, project-local) |
| Other small crates (`serde`, `serde_json`, `goblin` or `object` for PE parsing) | JSON output, reading the exe | Same: Cargo fetches them on build |
| Ghidra export scripts (Java) | Run inside Ghidra to export JSON | Our code in `Tools/Analysis/Scripts/` |

`iced-x86` is a Rust **library**, not a program. We don't install it with `cargo install`. We add it as a dependency of our own Cargo project, and Cargo downloads and compiles it into our analyzer.

*Not needed now:* Python packages, Wine (only later, as a reference for comparison) and IDA (commercial).

### Steps
1. **Import + auto-analysis.** Headless Ghidra import of `Game/gorky17.exe`, with the project stored in `Tools/Analysis/Ghidra/`, all standard analyzers on, and the MSVC Function ID databases enabled.
2. **Export** (`Tools/Analysis/Scripts/Export*.java` → `Tools/Analysis/Output/*.json`):
   - functions: entry address, size, the address ranges it covers, name or library match, calling convention
   - direct call graph + cross-references
   - jump tables (switch statements) and their targets
   - indirect call sites (`call reg` / `call [mem]`), split into vtable calls, function-pointer calls and imported calls
   - vtables: pointer arrays in `.rdata` whose entries are all function starts
   - which code uses each import
   - strings + the source-path assert sites, to name modules
3. **C runtime triage.** Mark the statically linked MSVC C runtime functions (Function ID matches, plus checks by hand). The recompiler will map these to native functions instead of translating them.
4. **Coverage + gaps.**
   - bytes in `.text` covered by functions vs. not covered
   - for each gap: padding, data, or code that wasn't found
   - fix code that wasn't found by hand or with a script
   - target: ≥99% of real code covered
5. **Independent cross-check.** Our Rust analyzer (`Tools/Analysis/Scripts/analyzer/`, using `iced-x86`): linear sweep + recursive descent from all known entries and vtable or function-pointer targets. Diff against Ghidra's JSON; investigate disagreements.
6. **API usage reports.**
   - **DirectDraw:** follow the object returned by `DirectDrawCreate` and list every method slot called on IDirectDraw, IDirectDrawSurface and IDirectDrawPalette
   - **COM:** the `CoCreateInstance` class and interface IDs
   - **Miles:** call sites
   - **AVI/VFW:** call sites
   - **Run-time loading:** `LoadLibraryA`/`GetProcAddress` and the strings passed to them
7. **Feasibility report** (`Tools/Analysis/Output/REPORT.md`, plus a summary here):
   - function count, coverage, unresolved indirect calls
   - x87 FPU usage and any unusual instructions (MMX? `rdtsc`? self-modifying code?)
   - the complete list of runtime APIs and COM methods we must implement
   - estimated Phase 2/3 effort and a go/no-go recommendation

**Done when:** `Tools/Analysis/Output/` holds the JSON exports and `REPORT.md`, the open questions above are answered or have a plan, and the Phase 1 checkboxes are ticked.

## Step 1 results (2026-11-12)
The run took 30 s with exit code 0. The project is in `Tools/Analysis/Ghidra/` (22 MB). Scripts: `Tools/Analysis/Ghidra/Scripts/PrintStats.java` and `Tools/Analysis/Ghidra/Scripts/PrintGaps.java`.

| Measure | Value |
|---|---|
| Functions found | **5,206**. Unnamed `FUN_…`: 4,581. Named: 625, but 581 of those are compiler-made exception pieces (`Unwind@…` 552, `Catch@…` 29); only **42 C runtime functions** were recognized by name, plus `entry` and `flsall`. 135 thunks. |
| `.text` size | 1,077,248 bytes (code ends at 0x507442; the rest is section padding) |
| Decoded as instructions | 959,105 bytes (89.0%) |
| Inside a function | 783,065 bytes (**72.7%**) |
| Undefined | 113,563 bytes (10.5%) |

**The gaps:**
- **Orphan code** (instructions outside any function): 176 KB in 3,250 ranges. The largest blocks begin with typical MSVC function openings:
  - C++ exception-handling setup: `mov eax, fs:[0]; push -1; push …`
  - methods that take `this` in `ecx` and reserve a large stack: `sub esp, N; push ebx; mov ebx, ecx`

  These are **real functions Ghidra decoded but didn't register**, most likely C++ methods only reached through vtables or other pointers.
- **Undefined bytes:** 113 KB in 7,361 ranges.
  - 7,004 of the ranges are under 16 bytes: padding between functions (`90`/`CC` bytes), harmless.
    - **Alignment padding confirmed:** `.text` has 6,960 runs of `90` (NOP; 54.8 KB), and 6,945 of them end exactly on a 16-byte boundary. Also 440 runs of `CC` (INT3; 4.6 KB), mostly aligned the same way, probably from library code.
    - MSVC starts each function on a 16-byte boundary and fills the space before it with NOPs.
  - 3 KB is the padding at the end of the section.
  - Some medium blocks are **functions never decoded at all**:
    - 0x43e8f0 starts with `sub esp, 0x1f8`.
    - 0x41a0e4 is 12 NOPs after a `ret`, then a method at **0x41a0f0** (`sub esp, 0xf8; push ebp; push esi; mov esi, ecx`) that Ghidra never reached.
- **Data inside code:** the decompiler hit "code" at 0x43f180 that jumps to 0x04040404. That's a table of `04` bytes being decoded as instructions. The recompiler must not translate data like this as code.
- Only 7 warnings, none blocking.

**What this means:** Ghidra's default analysis finds most of the code, but function boundaries are only about 73% complete. Getting to ≥99% needs the planned extra work:
- scanning C++ vtables for method entry points
- detecting function starts by their opening patterns
- separating data from code

That work is steps 2–5.

## Step 2 results: function and vtable export (2026-11-12)
Scripts: `Tools/Analysis/Ghidra/Scripts/ExportFunctions.java` and `Tools/Analysis/Ghidra/Scripts/FindVTables.java`. Both ran read-only.

**Outputs:**
- `Tools/Analysis/Output/Functions.json`: 5,206 functions, 1.0 MB.
- `Tools/Analysis/Output/VTables.json`: 270 tables of code pointers, 0.5 MB.

**Tables of code pointers found in `.rdata`/`.data`:**

| Kind | Tables | Meaning |
|---|---|---|
| vtable | **231** | Every entry points to a code start, and code refers to the table. 2–67 entries each; median 49. |
| unreferenced | 21 | Look like vtables, but no code reference was found |
| mixed | 13 | Some entries point inside functions |
| jumpTableLike | 5 | Most entries point inside functions (switch tables) |

- **The game has no RTTI, so its vtables sit back to back.** The first scan merged them into runs of up to 1,809 entries, with the same 4 base-class methods repeated 27 times in one run. Splitting at every slot code refers to gave the believable result above.
- **The vtables hold 9,386 entries:** 1,750 point to known functions, **7,620 to orphan code** and 16 to undefined bytes. That's 770 distinct orphan or undefined targets.

**What the vtables explain:**
- **Orphan code:** 748 of 3,250 ranges start at a vtable target. That's **94.7 KB of the 176 KB (53.8%)**. The theory is confirmed for about half of the orphan code.
- **Undefined bytes:** only 1.1%. The undecoded functions are reached some other way, or not at all.

**The rest of the gaps, by hand-checked examples:**
- **Callbacks:** 0x4863c0 appears 53 times as `push 0x4863c0` before a method call. It's a function address passed as an argument, and Ghidra doesn't make functions from pushed addresses.
- **Probably dead code:** 0x41a0f0 and 0x43e8f0 are found nowhere, neither as a 4-byte pointer nor as the target of a relative `call`/`jmp`. Most likely they're unused functions the linker kept. The recompiler can translate them anyway; it costs little.

## Step 3 results: creating functions at vtable and callback targets (2026-11-13)
**First change to the Ghidra project.**
- The project was backed up first with a plain copy to `Tools/Analysis/Backup/` (git-ignored). Restore by copying `Gorky17.gpr` + `Gorky17.rep` back.
- Script: `Tools/Analysis/Ghidra/Scripts/CreateFunctions.java`, reading `Tools/Analysis/Output/VTableTargets.txt` (770 addresses, made from `VTables.json`).

**What the script did:**
- **Vtable targets:** 770 addresses (768 on a 16-byte boundary) → **769 functions created**, 1 already existed. 16 had to be decoded first. 0 failures.
- **Callbacks:** instruction constants pointing to already-decoded, unowned code on a 16-byte boundary. Found **944** (917 `push`, 27 `mov`) → **944 functions created**.
- Because the run used no `-noanalysis`, Ghidra re-ran its full auto-analysis *before* the script. That second pass found **9** more functions by itself.
- **Correction (2026-11-13):** I first reported that "Ghidra merged or removed 146". That was wrong.
  - The script's before/after counts came from `getFunctionCount()`, which also includes the **147 external (imported) functions**. Our other counts don't include them.
  - Real internal counts: 5,206 → (+9 second pass) 5,215 → (+1,713 script) 6,928 → (+1 follow-up analysis) **6,929**.
  - A diff of `Functions.json` vs `FunctionsAfterStep3.json` confirms it: 0 functions gone, 1,723 new.
  - `CheckCreated.java` confirms that all 770 vtable targets and all constant targets are function starts now. One constant pointed inside `__global_unwind2`.

**Coverage before → after:**

| Measure | Step 1 | Now |
|---|---|---|
| Functions | 5,206 | **6,929** |
| `.text` inside functions | 72.7% | **86.5%** |
| Orphan code | 176 KB in 3,250 ranges | **28 KB** in 1,552 ranges (1,386 of them under 16 B) |
| Undefined | 113.6 KB | 112.1 KB (padding, data, dead code; mostly unchanged) |

**What's left:**
- **Orphan code:** the big blocks are now **pieces of existing functions** that Ghidra didn't attach to their owner. 0x4c91c0 (6 KB) is reached only by a jump/call at 0x4c91b5. 0x4e41e5 (2.4 KB) is the middle of a function, reached by a jump at 0x4e4b17. The many tiny ranges need a look.
- **Undefined:**
  - about 54 KB is alignment padding
  - 3 KB is section padding
  - the rest is probably dead code (0x41a0f0, 0x43e8f0) and data inside `.text`

## Step 4 results: what the remaining orphan code is (2026-11-13)
Scripts:
- `Tools/Analysis/Ghidra/Scripts/ClassifyOrphans.java` → `Tools/Analysis/Output/Orphans.json`: each orphan range classified by how execution reaches it.
- `Tools/Analysis/Ghidra/Scripts/PrintFunctionInfo.java`: a quick lookup of addresses.

Follow-ups were done in Python on the raw exe.

| What it is | Ranges | Bytes | Share |
|---|---|---|---|
| **Startup code for global C++ objects** | 1,052 | 19,249 | **68%** |
| **Exception handler stubs** | 364 | 3,640 | **13%** |
| Unexplained: reached only from other orphan code | 109 | 3,744 | 13% |
| Unexplained: referenced only from data | 24 | 1,511 | 5% |
| Real dead code after `throw` | 3 | 47 | 0% |

**Startup table:** `.data` 0x51b000–0x51bf3f holds **961 code pointers** with 15 empty slots. It ends at a `0xffffffff` value.
- This is MSVC's list of startup functions, run by the C runtime's `_initterm`, which skips null slots.
- Each entry is a tiny stub, e.g. 0x401960 `call 0x401970; jmp 0x401980` (construct the object, then register its destructor), or `jmp X` → `mov ecx, <global object>; jmp <constructor>`.
- The 6 KB block 0x4c91c0 is the constructor of the global object at 0x6d2070, reached this way.

**Exception handler stubs:** `mov eax, <exception table>; jmp 0x4f631b` (the shared C++ exception handler), one per function that uses exceptions.
- Function prologues `push` their address (`push -1; push <stub>; mov eax, fs:[0]`).
- They're packed together, not 16-byte aligned, so the callback rule in step 3 skipped them.

**Corrections found along the way:**
- FUN_00431020 (56 "after a call" hits) does return (`noReturn=false`). Ghidra records `jmp <function>` (a tail call) as a call, so the bytes after such a jump looked like code following a call. They're really the next stub.
- A first table walk stopped at the first empty slot and found only 5 + 589 entries. Allowing null slots found all 961.

**Still unexplained (19%, 5.3 KB):**
- 0x4e41e5 (2.4 KB), the middle of a function reached by a jump at 0x4e4b17
- small data-referenced pieces, e.g. 0x4b18d1, 0x45ea70, 0x4f8a04

## Step 5 results: functions for startup code and exception stubs (2026-11-13)
**Second change to the Ghidra project.**
- Backups, in plain copies: `Tools/Analysis/Backup/BeforeStep3/` (state after the first import) and `Tools/Analysis/Backup/BeforeStep5/` (state after step 3).
- Targets: `Tools/Analysis/Output/Step5Targets.txt`, 2,955 addresses made from the raw exe:
  - 961 startup-table entries plus 1,621 addresses their stubs `call`/`jmp` to
  - 373 exception handler stubs, from every `push -1; push <stub>` prologue (bytes `6A FF 68 <addr>`)
- `CreateFunctions.java` was improved:
  - it counts only functions inside the exe (no imports)
  - it **never creates a function inside an existing one**; those cases are skipped and listed
- Run with `-noanalysis`, so only our changes plus the follow-up analysis count.

**What the script did:** 1,323 created directly, 1,627 already existed, 5 skipped (inside another function), 0 failed. **+1,417 functions in total**; Ghidra created 94 more while working out the new functions' bodies. The before/after diff shows 0 gone.

| Measure | After step 3 | After step 5 |
|---|---|---|
| Functions | 6,929 | **8,346** |
| `.text` inside functions | 86.5% | **88.8%** |
| Orphan code | 28 KB | **4 KB** in 33 ranges (**99.6% of decoded code is now in functions**) |
| Undefined | 112.1 KB | 111.8 KB |

**Boundary issue found (to fix later):** the 6 KB constructor at 0x4c91c0 is now inside FUN_004c91b0.
- The script created the stub at 0x4c91b0 (`mov ecx, <object>; jmp 0x4c91c0`) first.
- Ghidra followed the tail-call `jmp` and absorbed the constructor into the stub.
- The same happened at 0x418d30, 0x458850, 0x4d0000 and 0x4d0050.
- The code is covered, so this doesn't affect coverage, but these five need splitting into stub + function for a correct function list.

**Orphan code left (4 KB):**
- 0x4e41e5 (2.4 KB, part of a function)
- 24 small data-referenced pieces (1.5 KB)
- 6 tiny pieces after calls

## Step 6 results: what the 112 KB of undefined bytes is (2026-11-13)
Read-only. Scripts:
- `Tools/Analysis/Ghidra/Scripts/ExportUndefined.java` → `Tools/Analysis/Output/Undefined.json`: every undefined range with the references into it
- `Tools/Analysis/Scripts/ClassifyUndefined.py` → `Tools/Analysis/Output/UndefinedClassified.json`: trims `90`/`CC` padding, then classifies the rest by its bytes

Only **8 of 7,376** undefined ranges have any reference into them.

| What it is | Bytes | Share |
|---|---|---|
| **Padding** (`90`/`CC` only, between functions) | 53.5 KB | **48%** |
| **Undecoded code** ("function-like" 37.5 KB + "other" 17.8 KB; the "other" examples are code too, e.g. 0x4c2b30 FPU method, 0x44e4a0 method, 0x4fdfa7 C runtime math) | ~55 KB | **49%** |
| Section tail (after the code ends at 0x507442) | 3 KB | 3% |
| Small tables / referenced bits (e.g. an index table at 0x43f7a8) | 0.1 KB | ~0% |

**The undecoded code is dead code: an unreachable island.**
- 402 of its 438 ranges (44 KB) are never called, never jumped to, and their address appears nowhere in the file.
- 16 ranges *are* targets of relative `call`/`jmp`, but **all 19 of those call sites are themselves in undecoded code**. Nothing in known code leads into the island.
- 20 small ranges (1.2 KB) have their address stored somewhere, possibly in the 21 "unreferenced" vtables (classes that are never constructed). Not checked yet.
- Probable cause: unused functions that the linker kept, e.g. methods of classes the game never uses. This is a hypothesis, not verified.

**Where Phase 1 coverage stands now:** every byte of `.text` is accounted for.
- **88.8%** is code inside 8,346 functions.
- **0.4%** (4 KB) is decoded code outside functions.
- **~5%** is dead code.
- **~5%** is padding and section tail.
- **~0%** is small tables.

**Decision for later:** the recompiler can either skip the dead code or translate it anyway (cheap). The run-time check for unknown jump targets (see the PROJECT plan) catches anything this analysis got wrong.

## Step 7 results: closing out function discovery (2026-11-13)
**Third change to the Ghidra project.** Backup first: `Tools/Analysis/Backup/BeforeStep7/`.

**The 5 absorbed tail-call targets were split** with the new `Tools/Analysis/Ghidra/Scripts/SplitTailCalls.java`: remove the stub's function, create the target first, re-create the stub.
- All 5 were startup stubs: `mov ecx, <global object>; jmp <constructor>` or `call <construct>; jmp <register destructor>`.
- Every stub is now 10 bytes, and the targets are their own functions: 0x418d30, 0x458850, **0x4c91c0 (6,242 B constructor)**, 0x4d0000, 0x4d0050.
- **Side effect:** removing a function also removed the **thunks** that only `jmp` to it. Two startup-table entries, 0x418d10 and 0x4c91a0, disappeared. They were re-created with `CreateFunctions.java` (`Tools/Analysis/Output/Step7Recreate.txt`).
- Final diff vs. step 5: **0 gone, 5 new**. **8,351 functions**, 88.8% of `.text` inside functions.
- Example of a full chain: startup table 0x51bd88 → thunk 0x4c91a0 (`jmp`) → stub 0x4c91b0 (`mov ecx, 0x6d2070; jmp`) → constructor 0x4c91c0.

**The 21 "unreferenced" vtable candidates:** none means missing code.
- **15** two-entry tables: never referenced anywhere in the file. **14** of them (0x512fdc–0x5135b0) point entirely into the dead-code island: vtables of classes the game never constructs. The 15th (0x50f050) has one entry in dead code and one inside a function (corrected 2026-11-13 by `UnreferencedTables.py`).
- **4** are pieces of the startup table, already handled (all entries are function starts).
- **2** (0x530000, 0x530654) are **jump tables of the C runtime's floating-point routines**. Their entries are `switch` cases (e.g. 0x4fddcd `fstp st(0); fld1; ret`) that make up part of the remaining 4 KB of orphan code. Left as is: the C runtime will be replaced natively.

**Function discovery is done** for now. The remaining doubts are covered by the planned run-time check for unknown jump targets.

---

## Step 8 results: independent cross-check with iced-x86 (2026-11-13)
Read-only. Tool: `Tools/Analysis/Analyzer/`, a Rust project using `iced-x86` 1.22 and `serde_json` (7 crates downloaded, ~19 MB in `~/.cargo/registry`; build output in `Tools/Analysis/Analyzer/target/`, git-ignored). `ExportFunctions.java` now also writes a `noReturn` flag; Ghidra knows 2 no-return functions (`__exit`, `__CxxThrowException@8`).
```bash
cargo build --release --manifest-path Tools/Analysis/Analyzer/Cargo.toml
Tools/Analysis/Analyzer/target/release/analyzer Game/gorky17.exe Tools/Analysis/Output/Functions.json Tools/Analysis/Output/CrossCheck.json
```
For each function, the analyzer decodes from the entry, follows the code (stopping at `ret`, no-return calls and tail calls into other functions), resolves `switch` jump tables, and compares the bytes it reaches with Ghidra's ranges. The run takes 0.3 s.

| | First run | Final |
|---|---|---|
| Functions matching Ghidra exactly | 8,314 | **8,332 (99.8%)** |
| We reach less | 23 | 4 |
| We reach more | 14 | 15 (710 of their 714 extra bytes are **shared code**) |
| Switch tables resolved | 46 | 79 |
| Bytes reached (Ghidra: 956,492) | 946,770 | 955,721 |

**Findings:**
- **Ghidra's function boundaries are confirmed** by an independent decoder for 99.8% of functions.
- **Shared code:** some functions, mostly C runtime assembly such as `_strstr` and FUN_00500ac0, `jmp` into the *middle* of another function to reuse its code. Ghidra gives each byte one owner and ends the function at such a jump. **The recompiler must support jumps into the middle of another function.**
- **MSVC switch shapes found in this exe**, all now handled:
  - `cmp idx, N; ja default; jmp [idx*4 + table]`
  - the bound in a register: `mov ebp, 4; cmp eax, ebp`
  - **two-level**: `mov cl, byte [eax + bytetable]; jmp [ecx*4 + table]`; entries = max(byte table) + 1
  - a mask instead of a compare: `and edx, 3`
  - the compare on the variable the index came from: `cmp dword [ebp-0x10], N` … `mov edx, [ebp-0x10]` (unoptimized library code)
- The optimizer **moves unrelated instructions** (here FPU code) between the `cmp` and the `ja`.

**Mistake caught along the way:** a version that guessed the instructions before a jump by decoding *backwards* sometimes picked a misaligned window. It decoded cleanly and lined up with the jump, but swallowed the real `cmp`. Exact matches went up while the total reached went *down*, which exposed it. The fix rebuilds the window from instructions already decoded *forward* (correct alignment), resolving jumps after each walk and repeating until nothing changes.

**Left open:** 4 functions with unusual switch shapes (two two-level switches, two C runtime routines); 47 indirect jumps unresolved, most in functions that Ghidra also didn't resolve further (those still match exactly). The recompiler's run-time check covers them.

---

## Step 9 results: C runtime and libraries (2026-11-13)
Read-only. Tools:
- `Tools/Analysis/Ghidra/Scripts/ExportCallGraph.java` → `Tools/Analysis/Output/CallGraph.json`: 21,434 call sites; calls through import thunks are resolved to the import
- `Tools/Analysis/Scripts/FindRuntimeBoundary.py`
- `Tools/Analysis/Scripts/SummarizeRegions.py`

**How the boundaries were found:** the linker puts libraries after the program's code. Game code calls a library, but the library almost never calls game code. For each possible boundary, count the calls from above it into code below it:
- **From 0x4f6163 to the end there is exactly 1**: the runtime's startup `entry` calling **FUN_004012a0, the game's `WinMain`**. That's where the C runtime starts.
- **From 0x4e4ce0 there are only 2**, the second being a call into FUN_00401010. That's another self-contained block. Its strings ("Bogus Huffman table definition", "Copyright (C) 1998, Thomas G. Lane", version "6b  27-Mar-1998") identify it as **libjpeg 6b**, the Independent JPEG Group library (open source). It calls no Windows functions.

| Part | Addresses | Functions | Bytes |
|---|---|---|---|
| Game code (incl. its exception pieces) | 0x401000–0x4e4cdf | 7,451 | 832,873 |
| libjpeg 6b | 0x4e4ce0–0x4f6162 | 176 | 70,142 |
| MSVC C runtime | 0x4f6163–0x507441 | 724 | 53,477 |

**Imported Windows functions, by caller** (calls made by the import thunks themselves are not counted):
- **Game only (80):**
  - window/messages/dialogs (USER32)
  - `DirectDrawCreate`, `DirectDrawEnumerateA`
  - all 8 Miles `AIL_quick_*`
  - AVI (`AVIStream*`, `ICLocate`, `ICSendMessage`)
  - COM (`CoInitialize`, `CoCreateInstance`, `CoUninitialize`)
  - registry
  - threads (`CreateThread`, `ExitThread`, `Sleep`)
  - timers (`QueryPerformanceCounter`/`Frequency`)
  - file search (`FindFirstFileA`…), file mapping, `CreateDirectoryA`, `GetLocalTime`, `OutputDebugStringA`
- **C runtime only (49):**
  - heap (`HeapAlloc`…, `VirtualAlloc`)
  - environment and command line
  - console/std handles
  - text conversion (`LCMapString*`, `CompareString*`, `GetStringType*`, `WideCharToMultiByte`)
  - `ReadFile`/`WriteFile`/`SetFilePointer`
  - exception plumbing (`RtlUnwind`, `RaiseException`, `UnhandledExceptionFilter`)
  - `ExitProcess`
- **Both (7):** `CreateFileA`, `CloseHandle`, `DeleteFileA`, `GetModuleHandleA`, `LoadLibraryA`, `GetProcAddress`, `MultiByteToWideChar`.
- **Never called directly (13 of 149):** `GetOEMCP`, `GetACP`, `GlobalAlloc`, `GlobalFree`, `_lclose`, `_lwrite`, `OpenFile`, `SetCursorPos`, `GetFocus`, `DeleteObject`, `GetDIBits`, `CreateCompatibleBitmap`, `SelectObject`. Probably dead code or use through pointers; the runtime can start with logging stubs for these.

**Decided (2026-11-13): translate the C runtime and libjpeg exactly like game code; don't replace them with macOS's C library or Rust for now.**
- They work on the game's 32-bit memory and data structures (heap blocks, `FILE` structs, libjpeg's structs). Native macOS code uses 64-bit pointers and its own layouts, so mixing the two is error-prone.
- Translated, they behave *exactly* like the original: `rand()` sequences, `printf` float formatting, `qsort` order, libjpeg decoding.
- They're small (123 KB together), and everything they need from the OS goes through the Windows functions the runtime implements anyway.
- Later (Phase 5), hot spots like `memcpy`/`memset`/`strlen`, or all of libjpeg, can be swapped for native or Rust versions working on the game's memory. We have libjpeg 6b's exact source.

So the runtime must implement **136 Windows functions** (80 + 49 + 7) plus the DirectDraw/COM methods, with stubs for the 13 unused ones.

---

## Step 10 results: instruction inventory (2026-11-13)
Read-only. `analyzer inventory` mode (same walk as the cross-check, every reachable instruction counted once):
```bash
Tools/Analysis/Analyzer/target/release/analyzer inventory Game/gorky17.exe Tools/Analysis/Output/Functions.json Tools/Analysis/Output/Instructions.json
```
**289,583 instructions, 128 different mnemonics: the translator's to-do list.** (Updated after step 13: the improved switch resolution reaches 232 more integer instructions than the first count of 289,351; FPU, MMX and prefix counts are unchanged.)

| CPU feature | Instructions |
|---|---|
| 386 integer | 255,590 |
| 8086/186 basics | 12,146 |
| **x87 FPU** (8087/287/387) | **21,831** (7.5%) |
| MMX | 12 |
| `cpuid` | 3 |
| SSE | 1 |

- Most common: `mov` 32.7%, `push` 14.8%, `call` 7.2%, `add`, `pop`, `lea`, `test`, `cmp`, `je`, `ret`, `jmp`, `fld` (2.1%).
- **Prefixes:** `rep` 942, `repne` 509 (string copies and `strlen`-style scans), no `lock`.
- **`fs:` 1,395 times, all `fs:[0]`:** the Windows exception-handler chain. The runtime needs one per-thread slot for it, nothing more.
- **CPU detection at 0x470770:**
  - flips EFLAGS bit 21 (`xor eax, 0x200000` with `pushfd`/`popfd`) to see whether `cpuid` exists
  - runs `cpuid` (0x470812)
  - executes `xorps xmm0, xmm0` inside a `try` block (0x47092a) to test OS support for SSE

  The runtime decides what our emulated `cpuid` reports.
- **MMX:** one small routine around 0x41c3f2 (10 `movq`, 2 `emms`), probably a fast copy. Easy to translate, or avoid by reporting "no MMX".
- **Rare x87 instructions** (mostly in the C runtime's math code): `fsin`/`fcos`/`fptan`/`f2xm1`/`fyl2x`/`fxam`/`fldpi`, and the FPU state instructions `fnsave`/`frstor`/`fnstenv`/`fldenv`/`fnclex`. They need exact handling of the x87 stack and status word.
- Others: `xlatb` (3), `cmpsw` (2), `jecxz` (1), `seta` (1).

**Translator requirements:** full 32-bit integer x86 with flags, the x87 FPU with its register stack and control/status words (rounding modes matter for `__ftol`), `rep` string instructions, `fs:[0]`, a handful of MMX moves, and an emulated `cpuid`. **No self-modifying code is possible through normal means** (in `.text`; *corrected 2026-11-14:* the game copies 20 routines into `.data`, patches and runs them there, see the open questions): `.text` is read-only (`CODE EXECUTE READ`), and `VirtualProtect`, `WriteProcessMemory` and `FlushInstructionCache` are not imported. Remaining caveat: the game could fetch such a function with `GetProcAddress` (checked in the API report).

---

## Step 11 results: API usage (2026-11-13)
Read-only. Tool: `Tools/Analysis/Scripts/ShowCallArguments.py`. It disassembles the instructions before each call to chosen imports and resolves pushed addresses in the data sections to strings or GUIDs.
- **Run-time loading:**
  - `winmm.dll!timeGetTime` (game clock)
  - `user32.dll!MessageBoxA` (error boxes, game and C runtime), plus `GetActiveWindow`/`GetLastActivePopup` (C runtime)
  - `DDRAW.DLL!DirectDrawEnumerateExA` (newer device enumeration, if present)
  - `KERNEL32!IsProcessorFeaturePresent` (C runtime)
  - Nothing that could modify code.
- **COM:** a single object type, `CoCreateInstance(CLSID_AMMultiMediaStream {49C47CE5-9BA4-11D0-8212-00C04FC32C45}, IID_IAMMultiMediaStream {BEBE595C-9A6F-11D0-8FDE-00C04FD9189D})`. That's DirectShow's multimedia streaming, which plays video into a DirectDraw surface. It matches the **15 `.asf` cutscenes** in `Game/avi/` (ASF = Windows Media container). Our runtime will decode them with FFmpeg or AVFoundation.
- **A second, AVI-based video player** (AVIFile API + `ICLocate`/`ICSendMessage` codecs) lives in a virtual method (FUN_0045d240, FUN_0045cfb0). The exe names `.avi` files that the GOG release doesn't have. Which player runs when is open.
- **Display:** a 640×480 window at startup (0x4013a7); the error text "brak trybu graficznego 640x480" (Polish: "no 640x480 graphics mode"). The color depth comes from a variable. Method-level DirectDraw usage will come from **logging in our runtime** (Phase 3).
- **Files:** saves are `SaveGame\%d.sav`; folders are searched with `%s\*.*` patterns.
- Reading constants as GUIDs gives false positives (code bytes, import-table slots). Restrict to data sections and use known GUIDs.

## Step 12 results: rendering technology (2026-11-13)
Read-only. Tool: `Tools/Analysis/Scripts/FindKnownGuids.py`. It matches every 16-byte value in the data sections against Ghidra's lists of known Windows GUIDs (`iids.txt`, `guids.txt`) and shows which ones code refers to.
- The exe contains Microsoft's **whole DirectX GUID table** (`dxguid.lib`: DirectDraw, Direct3D, Retained Mode, DirectInput, DirectPlay, DirectSound, DirectMusic…). Most of it is **never referenced**. Only the GUIDs that code uses matter:

| GUID | Used at | Meaning |
|---|---|---|
| `IDirectDraw4` | 0x43785c, 0x438296, 0x43f098 | DirectDraw of **DirectX 6** |
| `IDirect3D3` | 0x4378e3, 0x4382c9 | **Direct3D 6**: `QueryInterface` on the DirectDraw object (0x4378e3: `push &out; push IID; push obj; call [vtable+0]`) |
| `IDirect3DTexture2` | 0x4097d4, 0x40cee2 | Direct3D textures (`QueryInterface` on a surface) |
| `IDirect3DRGBDevice`, `IDirect3DRampDevice`, `IDirect3DRefDevice`, `IDirect3DNullDevice` | 0x40689f, 0x406836, 0x43861a, 0x438449, … | Microsoft's software 3D devices, probably for device selection |
| `IDirectDrawGammaControl` | 0x407029 | screen brightness |
| `IAMMultiMediaStream`, `IDirectDrawMediaStream` | 0x43696c, 0x436bdb | video playback into a DirectDraw surface |

(`CDirect3DRMLight` "used" at 0x4688c1 is probably a coincidental 4-byte value; Retained Mode isn't used elsewhere.)
- Game strings: **"Software Renderer"**, "Texture located in %s memory", pixel formats **"rgb565"** (16-bit) and "rgb332" (8-bit), "MMX technology %s", "Select New Direct3D Driver"; registry keys `Software\Metropolis\Gorky17 Demo` and `Software\Metropolis\Odium Demo` (Odium is the game's other title).
- **Conclusion:** rendering is **DirectDraw + Direct3D 6** (3D with textures, presumably the 3D characters over 2D backgrounds), with a **"Software Renderer" option**. Likely 16-bit color.
- **Is "Software Renderer" the game's own rasterizer? Step 12 said "most likely not". That was wrong: it is** (see the correction below). Checked with Ghidra's decompiler (`Tools/Analysis/Ghidra/Scripts/Decompile.java` → `Tools/Analysis/Output/Decompiled/Renderer.c`):
  - **FUN_00406700** builds the device list. It accepts only display modes of **640×480 with >8 and ≤16 bits per pixel** (so the game runs at **640×480, 16-bit color**), skips Direct3D's Ramp device, and flags Direct3D's RGB software device. After the loop it adds one more entry by **copying an existing Direct3D device entry** and renaming it "Software Renderer".
  - **FUN_00438270** (per graphics driver): `DirectDrawCreate`, `QueryInterface(IDirectDraw4)`, `QueryInterface(IDirect3D3)`, `GetCaps`, `EnumDevices` (callback FUN_00438400).
  - **FUN_004378d0** (renderer setup): `QueryInterface(IDirect3D3)`, then **`FindDevice`**. Without hardware support, textures go to system memory (`0x800`) instead of video memory (`0x4000`), which is the "Texture located in %s memory" message. Then `EnumZBufferFormats` (depth buffer).
  - There is **one renderer class** (0x170 bytes, constructor FUN_00437640), and it always sets up Direct3D.
  - **Conclusion:** "Software Renderer" is **Direct3D 6's own software rasterizer** (Microsoft's CPU device). The game makes the same Direct3D 6 calls in both modes, so choosing it doesn't let us skip Direct3D.
  - **Consequence for Phase 3:** the runtime must provide the **subset of Direct3D 6 the game uses**. **Decided: implement it on Metal (GPU) from the start**, not as our own CPU rasterizer.
- **Correction (2026-11-14): "Software Renderer" is the game's own rasterizer.** The setup code above is right, but it is only setup; Step 12 didn't follow the drawing code, which is where the modes split. Found while turning the copied span routines into C. Script: `Tools/Analysis/Scripts/SoftwareRenderer.py` (raw bytes + `Functions.json` + `CallGraph.json`; log `Logs/SoftwareRenderer.txt`; 7 checks in `RunReports.sh`):
  - The name "Software Renderer" (0x51ca28) is copied by FUN_00406700 into the extra device entry at **0x53d538**.
  - FUN_00406e10 sets the flag **0x54b150** = (chosen device entry == 0x53d538) at 0x407004 (`cmp ecx, 0x53d538; sete al`).
  - **4 triangle functions** call the game's rasterizers `f_0043ca40` (textured, lit, translucent…: it splits a triangle into lines and draws each with one of the span routines) and `f_0043e6e0` (flat-shaded). **All 4 read the flag; 3 of them also contain the Direct3D draw call** for the other mode: `f_0040a710` and `f_0040e780` call `DrawIndexedPrimitive` (method 0x74 of `IDirect3DDevice3`, triangle list), `f_0040c0d0` calls `DrawPrimitive` (method 0x70, triangle fan); 4 draw calls in all, each with the vertex format read from the global 0x51c9d0. The fourth, `f_0040d810`, has no Direct3D call; its other branch calls `f_0043e100` (open question).
  - **So:** flag 1 (Software Renderer) → the game draws triangles itself with the span routines, now hand-written C (`copied_spans.c`); flag 0 (any Direct3D device) → `DrawPrimitive`/`DrawIndexedPrimitive`.
  - **Consequences:** the Metal decision stands. The software path needs DirectDraw surfaces to draw into, but not Direct3D's drawing; that could give a first 3D picture before Metal, and a reference for comparing the Metal output.


## Step 13 results: closing the remaining gaps (2026-11-13)
**Which video player runs:** always the **DirectShow/ASF player**.
- FUN_0045d620 swaps `.avi` → `.asf` and calls FUN_00436ae0. It shuts Miles down around each video and restarts it at 44.1 kHz, 16-bit, stereo.
- The AVIFile player (FUN_0045d240) is dead code.
- Details: see the open questions. Decompiled code is in `Tools/Analysis/Output/Decompiled/Video.c` and `VideoPlay.c`.

**Switch resolution improved** (analyzer):
- It now looks back up to 64 instructions.
- It handles a two-level switch whose index comes from a stack variable (FUN_004dd39c, FUN_004e6290).

Result: **8,334 of 8,351 functions match Ghidra exactly; bytes reached 956,478 of 956,492.** The only 2 functions short are the C runtime's hand-written **`memcpy`/`memmove`** (FUN_004f6a90, FUN_004f95d0, identical code, 7 small jump tables each, bounds set far away). Ghidra resolves them. **Rule for the recompiler: use Ghidra's switch targets wherever our resolver has none.**

**All 45 remaining unresolved indirect jumps are explained** (the analyzer now lists them):

| Kind | Count | Handling in the recompiler |
|---|---|---|
| Jump to a Windows import through the import table (`jmp [0x508xxx]`) | 11 | call the runtime's implementation |
| Virtual-method tail calls (`jmp [eax+0Ch]`…) | 9 | run-time dispatch table |
| `memcpy`/`memmove` jump tables | 18 | Ghidra's targets |
| `jmp eax`: 4 in the C runtime's exception unwinding, 1 a "call the hook if installed" stub at 0x493920–0x493949 (function pointers in globals 0x6b6a40…) | 5 | run-time dispatch table |
| C runtime float-math dispatch `jmp [ebx]` (tables 0x530000, 0x530654) | 2 | run-time dispatch table |


## Step 14 results: how C++ exceptions are really used (2026-11-13)
Asked before choosing C or C++ for generated code: are exceptions real control flow, or just "catch and abort"? Script: `Tools/Analysis/Scripts/ExceptionUsage.py` (reads the exe's own exception tables: ThrowInfo for each `throw`, FuncInfo → try blocks → handlers for each `catch`); decompiled code in `Tools/Analysis/Output/Decompiled/Exceptions.c`.

- **35 throw sites:** 18 throw `Exception`, 11 throw `MeshTemplate::Exception` (all in the mesh loader FUN_0044d960), 6 are rethrows (`throw;`). No other types.
- **The game's error function** (FUN_00401ca0 and its twin FUN_00401f20, 8 + 40 calling functions): formats a message, writes it to the log, calls a reporting method on a global object, then **throws `Exception`**. So every "fatal" error is reported, then unwinds.
- **WinMain (FUN_004012a0, called from the C runtime startup at 0x4f6676) has 2 `catch(Exception)` blocks** that end the game cleanly (return 0). That is where fatal errors land, after every destructor on the way has run.
- **25 functions have try blocks, 29 catch handlers, no `catch(...)`.** **21 handlers resume** after their try block (real recovery), **8 pass the error on** (6 rethrow, 2 throw a new `Exception`). Examples of recovery:
  - FUN_00410bb0 (a named-resource cache): if creating an entry fails, frees the half-built entry and carries on.
  - FUN_0044d960 (mesh loader): `catch(MeshTemplate::Exception)` cleans up and continues.
- **Conclusion:** exceptions are real control flow, not just a crash path: execution must continue in an older function after a `catch`, skipping several call frames. Only the **25 functions with try blocks** can be continuation targets, so only they need the recompiler's resume wrapper (Design section 9).

## Code copied into `.data` (2026-11-14)

Found after Phase 1; it corrects Step 10's "no self-modifying code". The port runs these routines as hand-written C (`RECOMPILER.md`, "Pointer-only code and copied code results"). `.text` is never written, but the game copies **20 routines** out of it into fixed, 32-byte-aligned buffers in `.data` (which Windows 98 executes), **patches** them and calls the copies through pointers. Study: `analyzer code-copies` (`Tools/Analysis/Analyzer/src/code_copies.rs`, log `Logs/CodeCopies.txt`, 14 checks in `RunReports.sh`).
  - **Who copies:** `f_0043b500` 16 routines (0x43b6c0…0x43c780, 190–526 bytes, pointers in 0x63e0a4…0x63e0e0); `f_0040cba0` one of 3 by color depth (0x40ca20 / 0x40caa0 / 0x40cb20, pointer in 0x53d0e0, buffer 0x53d100, set up once by `f_0040cc30`); `f_00481090` the MMX routine 0x480f90 (249 bytes, pointer in 0x6b4c60, buffer 0x6b4b40).
  - **What's patched:** all 20, **147 patches**: 58 immediates and 73 displacements (constants and table addresses burned into instructions: shift counts, masks, pitches, sizes), 12 ModRM bytes (0x480f90: each `psrlw`/`psllw mm, n` is switched between right and left shift by the pixel format), and **4 that land on opcodes**: at 0x43d506 the game applies 0x43bd00's patcher (`f_0043d880`) to the 0x43be40 copy and then runs it (`f_0043a550`). On Windows that would corrupt the copy: a game bug on a path that probably never runs (unconfirmed).
  - **When:** the 16 table routines are patched right before each use by small patcher functions (`f_0043d6a0`…`f_0043db00`, `f_0043c920`/`9e0`/`a10`) with per-call values (positions, sizes, colors), then passed as argument 4 to 8 drawing functions that `call [esp+N]` (`f_00438eb0`, `f_004393e0`, `f_00439840`, `f_00439ca0`, `f_00439fa0`, `f_0043a550`, `f_0043a9d0`, `f_0043ae50`). The other 4 are patched at setup and called directly (`call [0x53d0e0]` at 0x40d2e7, `call [0x6b4c60]` at 0x4818d8). So the patched bytes are really the routines' **parameters**: this is how the game specializes its 16-bit drawing routines (565 vs 555 pixel formats, clipping, sizes). The 16 table routines are the span loops of the game's own triangle rasterizer, the "Software Renderer" (Step 12 correction).
  - **Safe to move:** no routine has a relative jump or call that leaves it (0).
  - Unexplained: one "passed as argument 7" to `f_0043d790` (likely a push sequence across a branch; doesn't change the picture).
  - **Decided: option B**, hand-written C. Options considered: (A) the recompiler translates each routine as a **template** whose patched bytes are read from the copy at run time (`M32(copy + 0x9a)` instead of a constant; a ModRM switch becomes an `if`), and the runtime runs the template when the game calls a buffer address; before running, it compares the copy's unpatched bytes with the original and stops with a message if anything else changed (catches the 4 opcode patches if that path ever runs). Patch offsets come from the study, kept as a committed list. (B) hand-written C for each of the 20 routines (1,891 instructions, some MMX) reading the same patched values: more work, easy to get wrong. (C) an x86 interpreter for the copies: rejected direction (no emulation).

## Phase 1 summary: go/no-go for the recompiler (2026-11-13)
**Verdict: go.** `gorky17.exe` is a good candidate for static recompilation.

**What we know:**
- **Code map:** 8,351 functions; every byte of `.text` classified.
  - 88.8% is code in functions, cross-checked by an independent decoder (99.8% identical boundaries).
  - ~5% is dead code, ~5% padding.
  - Parts: game 833 KB, libjpeg 6b 70 KB, MSVC C runtime 53 KB. All three get translated.
- **How code is reached:** direct calls, 231 vtables, 944 callbacks, a 961-entry startup table, 373 exception handler stubs, 79 resolved switch tables, shared code (jumps into the middle of functions), tail calls.
- **Instructions:** 289,583 reachable, 128 mnemonics. Almost all 386 integer code, plus x87 FPU (7.5%), a handful of MMX, a CPU check with `cpuid`. No self-modifying code in `.text` (but 20 routines are copied into `.data` and patched there: found 2026-11-14, see "Code copied into `.data`").
- **C++ features:** exceptions on (35 throw sites, 29 catch blocks, 552 unwind pieces, `fs:[0]` chain); no RTTI.
- **Windows surface:** 136 imported functions in use (80 by the game, 49 by the C runtime, 7 both; the AVIFile ones only by dead code), plus 4 loaded at run time. COM: DirectShow's multimedia stream (ASF cutscenes). **Graphics: DirectDraw + Direct3D 6 at 640×480, 16-bit.** Sound: 8 Miles "quick" functions, 44.1 kHz 16-bit stereo.

**What the recompiler (Phase 2) must handle:**
- all integer x86 with exact flags
- the x87 FPU incl. rounding/control words
- `rep` string instructions
- `fs:[0]`
- MMX moves and an emulated `cpuid`
- indirect calls and jumps through a dispatch table, with a run-time check that logs unknown targets
- jumps into the middle of functions
- tail calls
- C++ exception unwinding (in our runtime)

**Still open (none blocks Phase 2):** the exact DirectDraw/Direct3D 6 methods used (answer by logging in Phase 3). Answered since: 16-bit color, rendering = DirectDraw + Direct3D 6 (implemented on Metal), video = DirectShow/ASF only, every unresolved indirect jump explained (Steps 12–13).

**Rebuild:** `Tools/Analysis/Scripts/RebuildAnalysis.sh` rebuilds the Ghidra state; the read-only steps (8–11) are re-run with the commands in their sections.

## Notes on reproducing the analysis

- `RebuildAnalysis.sh` re-imports the exe and replays every step that changes the Ghidra project. **After each step it runs that stage's read-only reports** (some documented numbers describe intermediate states, e.g. step 4's orphan code after step 3).
- `RunReports.sh` builds the Rust analyzer if needed and re-runs every report of steps 8–14.
- Both compare each number with the value documented here and print `ok` or `DIFF` (shared helper `Tools/Analysis/Scripts/Expect.sh`). They exit with code 1 if anything differs.
- Both take one optional output folder (default `Tools/Analysis/Output`), which receives everything: the Ghidra project in `GhidraProject/`, logs and step reports in `Logs/`, and the exports. For a test: `RebuildAnalysis.sh Tools/Analysis/Backup/RebuildTest`, then `RunReports.sh Tools/Analysis/Backup/RebuildTest` (retested 2026-11-14 after moving the project out of `Tools/Analysis/Ghidra/`: 29 + 49 checks ok, identical function list).
- Full test from scratch on 2026-11-13: extraction identical to `Game/`, **29 + 39 checks ok**, rebuilt function list and call graph identical to the originals. Step 14 added later: rebuild in a separate folder, **29 + 49 checks ok**.
- Supporting checks that used to be one-off commands are now scripts: `FindReferences.py` ("who refers to this address"), `OrphanBreakdown.py` (step 4), `DeadCodeCheck.py` (step 6), `UnreferencedTables.py` (step 7), `CheckSelfModifying.py` (step 10). They share the PE reader `ReadPE32.py`.
