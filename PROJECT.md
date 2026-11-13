# Gorky 17 for macOS — Project Guide

The project's checklist, decision log and condensed memory. Keep it current: tick boxes, add to the decision log, and update **Current status** at the end of each work session.

---

## Goal

Make a legally bought copy of **Gorky 17** (1999, Metropolis Software; GOG release) run **natively on macOS (Apple Silicon)**. Later, use the same codebase to make it run better, look better and gain gameplay features.

**Approach:** static recompilation. Translate the x86 code in `gorky17.exe` to C, compile it natively with clang, and replace the Windows-specific parts with our own runtime. Over time, replace recompiled functions with hand-written C.

## Ground rules

1. **`Game/` is read-only input.** It stands for what the user downloaded from GOG. Never modify, move or add files there. Everything we produce goes elsewhere.
2. **Users must own the game.** We never distribute game files: no assets, no data files, no original exe. We release **prebuilt recompiled binaries** (plus our runtime and tools), and they require the user's own GOG copy of the game. The launcher verifies the user's `gorky17.exe` and game files against the known GOG checksums and refuses to run without a match. *(Decided 2026-11-13. The game is cheap and still sold on GOG; the project aims to bring it new players. This is a design principle, not legal advice.)*
3. **Ask before installing anything** (Homebrew, pip, downloads, SDKs), with what it is and roughly how big.
4. Generated analysis data comes from the copyrighted exe. Keep it local and out of anything we publish.

## Project layout (planned)

Folders use capitalized names. File names use PascalCase (`VerifyGame.sh`, `PrintStats.java`, `Game.sha256`). `CLAUDE.md` keeps its name because Claude Code looks for exactly that file.

| Path | What | Published? |
|---|---|---|
| `Installer/` | The user's GOG installer (`setup_gorky_17_1.0_(33421).exe` + `-1.bin`) | Never |
| `Installer/ExtractGame.sh`, `Installer/PutGogInstallerHere.txt` | Extraction script; empty placeholder | Yes |
| `Game/` | Extracted game, read-only reference install | Never |
| `Game/PutGameFilesHere.txt` | Empty placeholder | Yes |
| `PROJECT.md` | This guide | Yes |
| `Analysis/Scripts/` | Python and shell helpers, incl. `RebuildAnalysis.sh` (the recipe) and `VerifyGame.sh` | Yes |
| `Analysis/Ghidra/Scripts/` | Ghidra scripts (Java) | Yes |
| `Analysis/Ghidra/SKILL.md` | General Ghidra know-how | Yes |
| `Game/Game.sha256` | SHA-256 of every other file in `Game/` (the one file we add to `Game/`) | Never (inside `Game/`) |
| `Analysis/Ghidra/` (except `Scripts/`, `SKILL.md`) | Ghidra project + run logs (generated) | Never |
| `Analysis/Output/` | Generated exports: JSON, reports (planned) | Never |
| `Runtime/` | Our replacements for Win32 / DirectDraw / Miles / video (later) | Yes |
| `Build/` | Generated C and binaries (later) | Never |

There's no separate `Tools/` folder. Ghidra scripts live in `Analysis/Ghidra/Scripts/`, everything else in `Analysis/Scripts/` (decided 2026-11-13).

Version control: **git**. The user does all commits. `.gitignore` excludes `Game/`, `Installer/`, `Analysis/Ghidra/`, `Analysis/Output/`, `Build/` and Cargo's `target/`.

**Getting the game files (two choices):**
1. Put the GOG installer (`setup_gorky_17_<version>.exe` + `…-1.bin`) into `Installer/` and run:
   ```bash
   Installer/ExtractGame.sh
   ```
   It uses `innoextract --gog --language en-US` (install it first: `brew install innoextract`), refuses if `Game/` already has game files, and writes the checksum baseline `Game/Game.sha256`. Tested 2026-11-13: a fresh extraction took 6 s and matched our `Game/` byte for byte (identical checksum list, 526 files).
2. Or copy an already installed game (the folder with `gorky17.exe`) directly into `Game/`.

The empty files `Installer/PutGogInstallerHere.txt` and `Game/PutGameFilesHere.txt` are placeholders, so the folders exist in a fresh clone (git can't store empty folders).

**Checking that `Game/` is untouched:**
```bash
Analysis/Scripts/VerifyGame.sh
```
It re-hashes all 526 files against `Game/Game.sha256` and reports any changed, missing or added files. The baseline was taken 2026-11-12, right after extraction; the script's header shows how to recreate it.

**Rebuilding the analysis (the recipe):**
```bash
Analysis/Scripts/RebuildAnalysis.sh            # into Analysis/Ghidra + Analysis/Output (must not contain a project yet)
```
It re-imports the exe and replays every step that changed the Ghidra project (steps 1, 2, 3, 5, 7), in order. Tested 2026-11-13: a full rebuild took about 1 minute and matched the hand-built project exactly (8,351 functions; 0 gone, 0 new, 0 changed size, via `CompareFunctions.py`).

## Working style
- **Small steps.** One step at a time, with a report after each.
- **Explain as we go.** Every step comes with what and why. After a success, explain how it worked.
- **Subagents** handle less demanding tasks: Sonnet for moderate ones, Haiku for very simple ones. Fable is never used.
- **Blockers get escalated.** If something big can't be solved, stop and decide on options together.

---

## Known facts

### Installer (extracted 2026-11-12)
- GOG Inno Setup 5.6.2 installer, extracted with `innoextract 1.9` (`--gog --language en-US`).
- The game data is **English only**. The six languages listed are only for the setup wizard. Other game languages are separate GOG downloads.
- `Game/` contains 526 files, 648 MB. It also holds installer leftovers the game doesn't need: `tmp/`, `__redist/`, `__support/`, `commonappdata/`.

### `Game/` contents
- `gorky17.exe`: the game. `dxcfg.exe` + `dxcfg.ini` + `ddraw.dll`: GOG's DirectDraw wrapper and its settings tool (not part of the original game).
- `mss32.dll`, `mss16.dll`, `mssb16.tsk`, `mp3dec.asi`: Miles Sound System.
- `dat/`: one folder per location (`01_port…` to `05_laboratory…`), each with `sprite.dat` and `other.dat`, plus `dat/common` and `r1.dat`–`r3.dat`.
- `avi/`: cutscenes (`.asf`). `adjust.kdt`: config/data (format unknown). `manual.pdf`.

### `gorky17.exe`
- PE32, i386, built with **MSVC C++**. The C runtime is statically linked. No packer or copy protection seen.
- Sections: `.text` 0x106442 (≈1.0 MB of code) at 0x401000, `.rdata` 0x1231c, `.data` 0x16000 (larger in memory; it runs up to 0x6d5000), `.data1`, `.rsrc`.
- **149 imported functions:**
  - KERNEL32 (79): mostly C runtime support (files, heap, environment, threads, timers, file mapping).
  - USER32 (43): window, messages, cursor, dialogs.
  - GDI32 (5).
  - **DDRAW (2):** `DirectDrawCreate`, `DirectDrawEnumerateA`. The rest goes through COM objects and their methods.
  - **mss32 (8):** only the Miles "quick" API (`AIL_quick_startup/load_mem/play/status/set_volume/halt/unload/shutdown`).
  - MSVFW32 (2) + AVIFIL32 (3): video decompression and streaming.
  - ole32 (3): `CoInitialize`, `CoCreateInstance`, `CoUninitialize`. Probably for video playback; needs checking.
  - ADVAPI32 (4): registry, for settings.
- **Written in C++:** confirmed by the `.cpp` source paths, the MSVC C++ runtime, C++ exception-handling openings (`mov eax, fs:[0]; push -1`), `this` passed in `ecx`, and `type_info` / `.?AV` type names. *Vtables are expected but not yet located (next step).*
- **No RTTI, but C++ exceptions are on and used.** The only 4 type names are there *because of* exceptions: MSVC records the type of every thrown object so `catch` can match it, even without RTTI (`/GR`). They are `Exception`, `JException`, `MeshTemplate::Exception` and `type_info`. Evidence:
  - 35 call sites of `__CxxThrowException@8` (the `throw` helper) in the raw code. Ghidra linked only 14 at first.
  - 29 `catch` blocks.
  - 552 `Unwind@` cleanup pieces.
  - Example throw at 0x401cd3: `push 0x514f18` (the thrown type's description) + `push ecx` (the 1-byte exception object).
  - The recompiler must support C++ exception unwinding.
- Class recovery relies on vtable analysis, not type names.
- Contains source paths from error checks (`D:\Pro\Work\Gorky17\…`), e.g. `Core\Rdzen.cpp`, `Core\Ozz.cpp`, `Core\Gr2d`, `Main\BitmapEngine\BitmapEngine.cpp`, `Main\GameObj\Actor.cpp`, `Main\Gui\…`, `Main\ai.cpp`, `renderapi\3df.cpp`. These help name modules. Some names are Polish (*rdzeń* = core).

### This Mac's toolchain
- Apple clang 21 (Command Line Tools), **Rust 1.99.1 / Cargo** (Homebrew rustup, stable aarch64), Python 3.9.6 (system), git, Homebrew.
- Installed via Homebrew for this project (2026-11-12):
  - `innoextract` 1.9
  - **`ghidra` 12.2** (801 MB; a formula, not a cask)
  - **`openjdk@25`** 25.0.5 (389 MB; Ghidra's own dependency, keg-only, not on PATH)
  - `openjdk@21` was installed by mistake and then removed; no orphaned packages were left.
- Lesson: check `brew info` / `brew deps` before proposing an install.

---

## How to run Ghidra here

General Ghidra know-how (setup, commands, script conventions, API calls, reading results) lives in **`Analysis/Ghidra/SKILL.md`**. Below are only the Gorky 17 specifics.

```bash
export JAVA_HOME=/opt/homebrew/opt/openjdk@25/libexec/openjdk.jdk/Contents/Home
H=/opt/homebrew/opt/ghidra/libexec/support/analyzeHeadless
```

- **Project:** `Analysis/Ghidra/`, named `Gorky17`, holding program `gorky17.exe`.
- **Scripts:** `Analysis/Scripts/`. **Output:** `Analysis/Output/`.
- **Read-only query** (the normal case):
  ```bash
  "$H" Analysis/Ghidra Gorky17 -process gorky17.exe -noanalysis -readOnly \
    -scriptPath Analysis/Ghidra/Scripts -postScript MyScript.java > Analysis/Ghidra/MyScript.out 2>&1
  ```
- **Re-import** (ask before deleting `Analysis/Ghidra/`):
  ```bash
  "$H" Analysis/Ghidra Gorky17 -import Game/gorky17.exe -scriptPath Analysis/Ghidra/Scripts \
    -postScript PrintStats.java -log Analysis/Ghidra/analysis.log > Analysis/Ghidra/run.out 2>&1
  ```
- **Afterwards:** run `Analysis/Scripts/VerifyGame.sh`.
- **Raw bytes:** `.text` is at address 0x401000, file offset 0x1000, so offset = address − 0x400000.

---

## Decision log

| Date | Decision | Why |
|---|---|---|
| 2026-11-12 | Extract with innoextract, English only | GOG Inno installer; the game data is English only |
| 2026-11-12 | `Game/` is read-only and user-supplied | The product runs on the user's own purchased copy |
| 2026-11-12 | Go with **static recompilation** (not Wine, not a from-scratch engine) | Native arm64, behaves like the original, and allows function-by-function replacement for future mods |
| 2026-11-12 | ~~Recompile on the user's machine; never ship translated code~~ → replaced 2026-11-13 | Kept the "users must own the game" model |
| 2026-11-12 | Top-level folders use capitalized names (`Tools/`, `Runtime/`, `Analysis/`, `Build/`) | User preference |
| 2026-11-12 | ~~No git for now~~ → git initialized the same day; only the user commits | User preference |
| 2026-11-12 | Small steps, explain each one, subagents on Sonnet/Haiku (no Fable) | User wants to learn and stay in control |
| 2026-11-12 | Our own tools are written in **Rust** (Cargo workspace), using the `iced-x86` crate | iced is a Rust library; Rust is already installed; the same code can become the recompiler |
| 2026-11-12 | No `Tools/` folder: all analysis code in `Analysis/Scripts/` (tracked); generated data in `Analysis/Ghidra/` and `Analysis/Output/` (ignored) | User preference: one folder for analysis |
| 2026-11-12 | File names in PascalCase (`CLAUDE.md`, `PROJECT.md` excepted) | User preference |
| 2026-11-12 | SHA-256 baseline of `Game/`, checked with `VerifyGame.sh` | Proves the read-only rule is kept |
| 2026-11-13 | Checksum moved to `Game/Game.sha256`, not committed | User decision; `VerifyGame.sh` skips that file |
| 2026-11-13 | Placeholders in `Game/` and `Installer/` + `Installer/ExtractGame.sh` (tracked) | A fresh clone shows where the user's game goes and extracts it in one step |
| 2026-11-13 | **Release prebuilt recompiled binaries** that only run with the user's own GOG game files; the launcher checks `gorky17.exe` and the files against the known GOG checksums | Much simpler for users (no compiler, no long build) and easier to support; owning the game stays a hard requirement |
| 2026-11-13 | Final step before release: a Rust UI app that guides the user through providing the game, recompiling and running it (Phase 6) | User plan; kept last on purpose |
| 2026-11-13 | Languages: Java only for Ghidra scripts (in `Analysis/Ghidra/Scripts/`), Python for helpers, Rust for the recompiler | Plain Java has no built-in JSON support; Python is quicker for helpers |
| 2026-11-13 | Analysis outputs are not committed; the recipe `RebuildAnalysis.sh` is | Outputs are derived from the game and large; a tested rebuild takes about 1 minute |
| 2026-11-12 | General Ghidra know-how in `Analysis/Ghidra/SKILL.md` (a tracked project file, referenced from CLAUDE.md); no plugins or installed skills | Plugins were too much hassle; keep it simple and inside the project |

## Open questions
- [ ] What does `ole32 CoCreateInstance` create? (DirectShow / Windows Media for `.asf`?)
- [ ] Which DirectDraw interfaces, methods and display modes does the game use? (Probably 640×480, 8 or 16 bit.)
- [ ] Is there self-modifying code, or code generated at run time? (Unlikely for MSVC.)
- [ ] Does the code also load anything through `LoadLibraryA`/`GetProcAddress` at run time, beyond the import table?
- [ ] What does `renderapi\3df.cpp` do? (3dfx/Glide leftovers?)
- [ ] Formats of `sprite.dat`, `other.dat`, `r*.dat`, `adjust.kdt`.

---

## Roadmap checklist

### Phase 0 — Setup
- [x] Extract the GOG installer to `Game/`
- [x] First look at the exe: sections, imports, compiler
- [x] Project guide (this file)
- [x] `git init` + `.gitignore` (no commits by Claude)
- [x] SHA-256 baseline of `Game/` + `Analysis/Scripts/VerifyGame.sh`
- [ ] Cargo project for the Rust analyzer in `Analysis/Scripts/analyzer/` (when needed)

### Phase 1 — Static analysis *(plan below; in progress)*
- [x] Install the analysis tools: Ghidra 12.2 + JDK 25; the headless analyzer runs
- [x] Headless Ghidra import + auto-analysis of `gorky17.exe` (results below)
- [x] Export the function list (`Functions.json`) and vtable candidates (`VTables.json`) to `Analysis/Output/` (results below)
- [x] Register the vtable targets (and pushed callback addresses) as functions, then re-measure coverage (72.7% → 86.5%)
- [x] ~~146 functions removed~~: not real. It was a counting artifact; `getFunctionCount()` includes the 147 imported functions (checked with `CheckCreated.java` + a before/after export diff)
- [x] Explain the 28 KB of orphan code: 81% is startup code for global objects + exception handler stubs (Step 4)
- [x] Create functions for the startup stubs/chains and exception handler stubs (Step 5): 99.6% of decoded code is now inside functions
- [x] Split the 5 constructors absorbed into their startup stubs; checked the 21 unreferenced vtables (Step 7): **function discovery done, 8,351 functions**
- [x] Explain the 112 KB of undefined bytes: 48% padding, 49% dead code (an unreachable island), 3% section tail (Step 6)
- [ ] Export the call graph, cross-references and jump tables
- [ ] Identify the statically linked C runtime functions
- [ ] Coverage report: share of `.text` covered by known functions; list of gaps
- [ ] Indirect-call report: call sites, which targets are resolved and which aren't
- [ ] Usage report for DirectDraw, Miles, video and COM objects
- [ ] Independent cross-check with our own Rust analyzer (`iced-x86`)
- [ ] Go/no-go review for Phase 2

### Phase 2 — Recompiler prototype
- [ ] Design the intermediate form for instructions (operands, flags, x87 FPU)
- [ ] C code generator: one C function per x86 function; registers as locals; memory as a 4 GB block
- [ ] Dispatch table for indirect calls, with logging for unknown targets
- [ ] Compile all generated C with clang, without running it yet

### Phase 3 — Runtime
- [ ] Loader: map the exe image into the 4 GB block and resolve imports to our stubs
- [ ] KERNEL32/ADVAPI32: files (case-insensitive paths, mapped to `Game/`), heap, time, registry stored in a file
- [ ] USER32: SDL3 window, input, message loop
- [ ] DirectDraw: surfaces, palette, blitting, then present through SDL or Metal
- [ ] Miles quick API on Core Audio or SDL audio
- [ ] Cutscene video via FFmpeg or AVFoundation
- [ ] First boot to the main menu

### Phase 4 — Playable
- [ ] Complete the game start to finish; fix crashes; compare against a reference (Wine or a Windows PC)
- [ ] Save games stored outside `Game/`
- [ ] Mac app bundle (the setup flow itself is the Phase 6 app)

### Phase 5 — Improvements (future)
- [ ] Replace key functions with hand-written C (rendering, UI, combat)
- [ ] Scaling, widescreen, modern controls, quality-of-life features, mods

### Phase 6 — Release (last step)
- [ ] **Setup and launcher app with a UI, written in Rust.** It walks the user through:
  - providing their own game: pick the GOG installer (extract it, as `Installer/ExtractGame.sh` does today) or an installed game folder
  - **verifying the copy**: `gorky17.exe` and the game files must match the known GOG checksums (as in `Game/Game.sha256`), otherwise the game won't start
  - running the game with our **prebuilt recompiled binaries** (no compiling on the user's Mac)
- [ ] Release packaging: the app + prebuilt binaries + runtime. Never game files or the original exe. (This app comes last, after everything else works.)
- [ ] Before release: final check of what's being distributed and how it's presented (credit the original developers, link to the GOG store page)

---

## Phase 1 analysis plan (for review)

**Goal:** a complete, machine-readable map of `gorky17.exe`. It must tell us whether static recompilation is feasible and give the recompiler its input. **Read-only:** all output goes to `Analysis/Ghidra/` and `Analysis/Output/`; nothing in `Game/` changes.

### Tools

| Tool | Role | Install (needs approval) |
|---|---|---|
| **Ghidra 12.2** (headless `analyzeHeadless`) | Main analysis: finding functions, resolving jump tables, cross-references, finding C runtime functions with its Function ID feature, decompiler output for reading | ✅ `brew install ghidra` (801 MB) |
| **JDK 25** | Required by Ghidra | ✅ installed automatically with Ghidra (389 MB) |
| **Rust / Cargo** | Our own tools | Already installed (1.99.1) |
| **`iced-x86` crate** | x86 decoder for our Rust analyzer (`Analysis/Scripts/analyzer/`), and later the recompiler's front end | Cargo downloads it from crates.io on the first build (a few MB of source, project-local) |
| Other small crates (`serde`, `serde_json`, `goblin` or `object` for PE parsing) | JSON output, reading the exe | Same: Cargo fetches them on build |
| Ghidra export scripts (Java) | Run inside Ghidra to export JSON | Our code in `Analysis/Scripts/` |

`iced-x86` is a Rust **library**, not a program. We don't install it with `cargo install`. We add it as a dependency of our own Cargo project, and Cargo downloads and compiles it into our analyzer.

*Not needed now:* Python packages, Wine (only later, as a reference for comparison) and IDA (commercial).

### Steps
1. **Import + auto-analysis.** Headless Ghidra import of `Game/gorky17.exe`, with the project stored in `Analysis/Ghidra/`, all standard analyzers on, and the MSVC Function ID databases enabled.
2. **Export** (`Analysis/Scripts/Export*.java` → `Analysis/Output/*.json`):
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
5. **Independent cross-check.** Our Rust analyzer (`Analysis/Scripts/analyzer/`, using `iced-x86`): linear sweep + recursive descent from all known entries and vtable or function-pointer targets. Diff against Ghidra's JSON; investigate disagreements.
6. **API usage reports.**
   - **DirectDraw:** follow the object returned by `DirectDrawCreate` and list every method slot called on IDirectDraw, IDirectDrawSurface and IDirectDrawPalette
   - **COM:** the `CoCreateInstance` class and interface IDs
   - **Miles:** call sites
   - **AVI/VFW:** call sites
   - **Run-time loading:** `LoadLibraryA`/`GetProcAddress` and the strings passed to them
7. **Feasibility report** (`Analysis/Output/REPORT.md`, plus a summary here):
   - function count, coverage, unresolved indirect calls
   - x87 FPU usage and any unusual instructions (MMX? `rdtsc`? self-modifying code?)
   - the complete list of runtime APIs and COM methods we must implement
   - estimated Phase 2/3 effort and a go/no-go recommendation

**Done when:** `Analysis/Output/` holds the JSON exports and `REPORT.md`, the open questions above are answered or have a plan, and the Phase 1 checkboxes are ticked.

### Step 1 results (2026-11-12)
The run took 30 s with exit code 0. The project is in `Analysis/Ghidra/` (22 MB). Scripts: `Analysis/Ghidra/Scripts/PrintStats.java` and `Analysis/Ghidra/Scripts/PrintGaps.java`.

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

### Step 2 results: function and vtable export (2026-11-12)
Scripts: `Analysis/Ghidra/Scripts/ExportFunctions.java` and `Analysis/Ghidra/Scripts/FindVTables.java`. Both ran read-only.

**Outputs:**
- `Analysis/Output/Functions.json`: 5,206 functions, 1.0 MB.
- `Analysis/Output/VTables.json`: 270 tables of code pointers, 0.5 MB.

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

### Step 3 results: creating functions at vtable and callback targets (2026-11-13)
**First change to the Ghidra project.**
- The project was backed up first with a plain copy to `Analysis/Backup/` (git-ignored). Restore by copying `Gorky17.gpr` + `Gorky17.rep` back.
- Script: `Analysis/Ghidra/Scripts/CreateFunctions.java`, reading `Analysis/Output/VTableTargets.txt` (770 addresses, made from `VTables.json`).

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

### Step 4 results: what the remaining orphan code is (2026-11-13)
Scripts:
- `Analysis/Ghidra/Scripts/ClassifyOrphans.java` → `Analysis/Output/Orphans.json`: each orphan range classified by how execution reaches it.
- `Analysis/Ghidra/Scripts/PrintFunctionInfo.java`: a quick lookup of addresses.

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

### Step 5 results: functions for startup code and exception stubs (2026-11-13)
**Second change to the Ghidra project.**
- Backups, in plain copies: `Analysis/Backup/BeforeStep3/` (state after the first import) and `Analysis/Backup/BeforeStep5/` (state after step 3).
- Targets: `Analysis/Output/Step5Targets.txt`, 2,955 addresses made from the raw exe:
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

### Step 6 results: what the 112 KB of undefined bytes is (2026-11-13)
Read-only. Scripts:
- `Analysis/Ghidra/Scripts/ExportUndefined.java` → `Analysis/Output/Undefined.json`: every undefined range with the references into it
- `Analysis/Scripts/ClassifyUndefined.py` → `Analysis/Output/UndefinedClassified.json`: trims `90`/`CC` padding, then classifies the rest by its bytes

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

### Step 7 results: closing out function discovery (2026-11-13)
**Third change to the Ghidra project.** Backup first: `Analysis/Backup/BeforeStep7/`.

**The 5 absorbed tail-call targets were split** with the new `Analysis/Ghidra/Scripts/SplitTailCalls.java`: remove the stub's function, create the target first, re-create the stub.
- All 5 were startup stubs: `mov ecx, <global object>; jmp <constructor>` or `call <construct>; jmp <register destructor>`.
- Every stub is now 10 bytes, and the targets are their own functions: 0x418d30, 0x458850, **0x4c91c0 (6,242 B constructor)**, 0x4d0000, 0x4d0050.
- **Side effect:** removing a function also removed the **thunks** that only `jmp` to it. Two startup-table entries, 0x418d10 and 0x4c91a0, disappeared. They were re-created with `CreateFunctions.java` (`Analysis/Output/Step7Recreate.txt`).
- Final diff vs. step 5: **0 gone, 5 new**. **8,351 functions**, 88.8% of `.text` inside functions.
- Example of a full chain: startup table 0x51bd88 → thunk 0x4c91a0 (`jmp`) → stub 0x4c91b0 (`mov ecx, 0x6d2070; jmp`) → constructor 0x4c91c0.

**The 21 "unreferenced" vtable candidates:** none means missing code.
- **15** two-entry tables (0x512fdc–0x5135b0): never referenced anywhere in the file; all entries point into the dead-code island. They're vtables of classes the game never constructs.
- **4** are pieces of the startup table, already handled (all entries are function starts).
- **2** (0x530000, 0x530654) are **jump tables of the C runtime's floating-point routines**. Their entries are `switch` cases (e.g. 0x4fddcd `fstp st(0); fld1; ret`) that make up part of the remaining 4 KB of orphan code. Left as is: the C runtime will be replaced natively.

**Function discovery is done** for now. The remaining doubts are covered by the planned run-time check for unknown jump targets.

---

## Current status
*Updated 2026-11-13.*
- Game extracted; first exe inspection done; static recompilation chosen.
- Plan revised: capitalized folder names, our own tools in Rust, git initialized (nothing committed), working style recorded.
- Ghidra 12.2 + JDK 25 installed and verified (headless usage prints).
- Phase 1 step 1 done: 5,206 functions; 72.7% of `.text` lies inside functions; the gaps are mostly methods only reached through pointers (see Step 1 results).
- Phase 1 step 2 done: `Functions.json` + `VTables.json`. 231 vtables were found, explaining 54% of the orphan code. Callbacks and probably dead code explain more.
- Phase 1 step 3 done: created functions at 769 vtable targets and 944 callbacks. Now 6,929 functions; **86.5% of `.text` is inside functions** (was 72.7%). Backup in `Analysis/Backup/`.
- The "146 removed" scare was a counting artifact (imports included in one count). Nothing was lost.
- Phase 1 step 4 done: 81% of the remaining orphan code explained. It's startup code for **961 startup-table entries** (589+ global C++ objects) and **364 exception handler stubs**. 5.3 KB is still unexplained.
- Phase 1 step 5 done: functions for startup code and exception stubs. **8,346 functions; 88.8% of `.text` is inside functions; only 4 KB of decoded code is outside a function.**
- Phase 1 step 6 done: the 112 KB of undefined bytes is 48% padding, 49% dead code (unreachable from any known code) and 3% section tail. **Every byte of `.text` is now accounted for.**
- Phase 1 step 7 done: absorbed constructors split, the 21 unreferenced tables explained. **Function discovery done: 8,351 functions.**
- Recipe done (2026-11-13): `Analysis/Scripts/RebuildAnalysis.sh` replays steps 1–7. A test rebuild in a separate folder matched exactly (8,351 functions, 0 differences) in about 1 minute. Java scripts moved to `Analysis/Ghidra/Scripts/`; Python allowed for helpers; checksum moved to `Game/Game.sha256`.
- Game setup: placeholders in `Game/` and `Installer/`, plus `Installer/ExtractGame.sh`. Tested: a fresh extraction is identical to our `Game/`.
- **Next (proposed):** a git commit checkpoint (by the user), then the independent cross-check with our own Rust analyzer using `iced-x86` (needs Cargo to download the crate; ask first). After that: C runtime identification and the API usage report.
