# Gorky 17 for macOS — Project Guide

The project's checklist, decision log and condensed memory. Keep it current: tick boxes, add to the decision log, and update **Current status** at the end of each work session.

---

## Goal

Make a legally bought copy of **Gorky 17** (1999, Metropolis Software; GOG release) run **natively on macOS (Apple Silicon)**. Later, use the same codebase to make it run better, look better and gain gameplay features.

**Approach, in this order:**
1. **Static recompilation.** Translate the x86 code in `gorky17.exe` to C and compile it natively with clang. The Windows-specific parts (Win32, DirectDraw, Miles, video) are replaced by our own **runtime, written in Rust**.
2. **Get the game fully working** this way first.
3. **Then gradually re-implement the game's functions in Rust**, one function or module at a time, replacing the recompiled C while the game keeps working.
4. **Then modding and new features** (better rendering, widescreen, quality-of-life, gameplay additions), built on the Rust code.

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
| `Tools/Analysis/Scripts/` | Python and shell helpers, incl. `RebuildAnalysis.sh` (the recipe) and `VerifyGame.sh` | Yes |
| `Tools/Analysis/Ghidra/Scripts/` | Ghidra scripts (Java) | Yes |
| `Tools/Analysis/Ghidra/SKILL.md` | General Ghidra know-how | Yes |
| `Game/Game.sha256` | SHA-256 of every other file in `Game/` (the one file we add to `Game/`) | Never (inside `Game/`) |
| `Tools/Analysis/Output/` | Everything the analysis generates: the Ghidra project (`GhidraProject/`), Ghidra logs and step reports (`Logs/`), exports (JSON, `Decompiled/`) | Never |
| `Tools/Recompiler/` | The recompiler (Rust tool, `src/`), its design (`Design.md`) and `TestRecompiler.sh` | Yes |
| `Source/Native/` | Hand-written C that generated code compiles against: `include/guest.h` (CPU struct, memory macros), later C helpers; C tests of the recompiler's output in `tests/` | Yes |
| `Tools/Analysis/Analyzer/` | Rust analyzer; its `src/lib.rs` (PE reader) is shared with the recompiler | Yes |
| `Source/Runtime/` | The Rust runtime around the recompiled game (builds the program `gorky17`): loader, Windows stand-ins, the game's files; later DirectDraw / Miles / video on macOS. `TestRuntime.sh` | Yes |
| `BuildGame.sh` | Builds the game from the user's `gorky17.exe`: recompile to C, compile, combine | Yes |
| `Saves/` | Everything the running game writes: saves, settings, player profiles (it reads them back from here before `Game/`) | Never |
| `Build/` | Output of `BuildGame.sh`: generated C (`Build/Generated/`), compiled objects and `game.o` (`Build/Objects/`); test outputs (`Build/Tests/`). **Never committed** (it's the game's code in another form) | Never |

Top level (decided 2026-11-14): **`Source/`** is what becomes the game port (`Native/`, later `Runtime/`); **`Tools/`** is what we use to make it (`Analysis/`, `Recompiler/`). Ghidra scripts live in `Tools/Analysis/Ghidra/Scripts/`, everything else of the analysis in `Tools/Analysis/Scripts/`.

Version control: **git**. The user does all commits. `.gitignore` excludes `Game/`, `Installer/`, `Tools/Analysis/Output/`, `Tools/Analysis/Backup/`, `Build/` and Cargo's `target/`.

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
Tools/Analysis/Scripts/VerifyGame.sh
```
It re-hashes all 526 files against `Game/Game.sha256` and reports any changed, missing or added files. The baseline was taken 2026-11-12, right after extraction; the script's header shows how to recreate it.

**Reproducing the whole analysis** (tested 2026-11-13, about 2 minutes, every documented number checked):
```bash
Tools/Analysis/Scripts/RebuildAnalysis.sh     # Ghidra project, steps 1-7, with stage reports: 29 checks
Tools/Analysis/Scripts/RunReports.sh          # final-state reports, steps 8-14, Exceptions.json, startup path: 59 checks
```
- `RebuildAnalysis.sh` re-imports the exe and replays every step that changes the Ghidra project. **After each step it runs that stage's read-only reports** (some documented numbers describe intermediate states, e.g. step 4's orphan code after step 3).
- `RunReports.sh` builds the Rust analyzer if needed and re-runs every report of steps 8–14.
- Both compare each number with the value documented here and print `ok` or `DIFF` (shared helper `Tools/Analysis/Scripts/Expect.sh`). They exit with code 1 if anything differs.
- Both take one optional output folder (default `Tools/Analysis/Output`), which receives everything: the Ghidra project in `GhidraProject/`, logs and step reports in `Logs/`, and the exports. For a test: `RebuildAnalysis.sh Tools/Analysis/Backup/RebuildTest`, then `RunReports.sh Tools/Analysis/Backup/RebuildTest` (retested 2026-11-14 after moving the project out of `Tools/Analysis/Ghidra/`: 29 + 49 checks ok, identical function list).
- Full test from scratch on 2026-11-13: extraction identical to `Game/`, **29 + 39 checks ok**, rebuilt function list and call graph identical to the originals. Step 14 added later: rebuild in a separate folder, **29 + 49 checks ok**.
**Building the game** (about 5 seconds):
```bash
./BuildGame.sh                          # Build/Generated/ (C), Build/Objects/ (compiled, combined into game.o)
```
It builds the recompiler with `cargo --offline` (no downloads), translates every function, compiles each C file with clang (`-Wall -Wextra -Werror`, all CPU cores) and combines them into `Build/Objects/game.o`, which needs only `mem`, `rt_dispatch_external` and `rt_fatal` from the runtime. Later (Phase 3) it also links the runtime into a runnable app. An optional argument picks another build folder.

**Testing the recompiler:**
```bash
Tools/Recompiler/TestRecompiler.sh            # C tests in Source/Native/tests/, coverage report, and a full BuildGame.sh run (31 checks)
```
Prints `ok`/`DIFF` lines like the analysis scripts; outputs go to `Build/Tests/` (its game build to `Build/Tests/Build/`). Each milestone adds its checks here (31 checks after M3).

- Supporting checks that used to be one-off commands are now scripts: `FindReferences.py` ("who refers to this address"), `OrphanBreakdown.py` (step 4), `DeadCodeCheck.py` (step 6), `UnreferencedTables.py` (step 7), `CheckSelfModifying.py` (step 10). They share the PE reader `ReadPE32.py`.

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

General Ghidra know-how (setup, commands, script conventions, API calls, reading results) lives in **`Tools/Analysis/Ghidra/SKILL.md`**. Below are only the Gorky 17 specifics.

```bash
export JAVA_HOME=/opt/homebrew/opt/openjdk@25/libexec/openjdk.jdk/Contents/Home
H=/opt/homebrew/opt/ghidra/libexec/support/analyzeHeadless
```

- **Project:** `Tools/Analysis/Output/GhidraProject/`, named `Gorky17`, holding program `gorky17.exe`. Logs go to `Tools/Analysis/Output/Logs/`. (Until 2026-11-14 the project and logs were in `Tools/Analysis/Ghidra/`; that folder now holds only source.) Use relative paths: this project's absolute path contains a space.
- **Scripts:** `Tools/Analysis/Scripts/`. **Output:** `Tools/Analysis/Output/`.
- **Read-only query** (the normal case):
  ```bash
  "$H" Tools/Analysis/Output/GhidraProject Gorky17 -process gorky17.exe -noanalysis -readOnly \
    -scriptPath Tools/Analysis/Ghidra/Scripts -postScript MyScript.java > Tools/Analysis/Output/Logs/MyScript.out 2>&1
  ```
- **Re-import:** normally via `RebuildAnalysis.sh` (ask before deleting `Tools/Analysis/Output/GhidraProject/`). By hand:
  ```bash
  "$H" Tools/Analysis/Output/GhidraProject Gorky17 -import Game/gorky17.exe -scriptPath Tools/Analysis/Ghidra/Scripts \
    -postScript PrintStats.java -log Tools/Analysis/Output/Logs/analysis.log > Tools/Analysis/Output/Logs/run.out 2>&1
  ```
- **Afterwards:** run `Tools/Analysis/Scripts/VerifyGame.sh`.
- **Raw bytes:** `.text` is at address 0x401000, file offset 0x1000, so offset = address − 0x400000.

---

## Decision log

| Date | Decision | Why |
|---|---|---|
| 2026-11-12 | Extract with innoextract, English only | GOG Inno installer; the game data is English only |
| 2026-11-12 | `Game/` is read-only and user-supplied | The product runs on the user's own purchased copy |
| 2026-11-12 | Go with **static recompilation** (not Wine, not a from-scratch engine) | Native arm64, behaves like the original, and allows function-by-function replacement for future mods |
| 2026-11-12 | ~~Recompile on the user's machine; never ship translated code~~ → replaced 2026-11-13 | Kept the "users must own the game" model |
| 2026-11-12 | Top-level folders use capitalized names (`Tools/`, `Runtime/`, `Tools/Analysis/`, `Build/`) | User preference |
| 2026-11-12 | ~~No git for now~~ → git initialized the same day; only the user commits | User preference |
| 2026-11-12 | Small steps, explain each one, subagents on Sonnet/Haiku (no Fable) | User wants to learn and stay in control |
| 2026-11-12 | Our own tools are written in **Rust** (Cargo workspace), using the `iced-x86` crate | iced is a Rust library; Rust is already installed; the same code can become the recompiler |
| 2026-11-12 | No `Tools/` folder: all analysis code in `Tools/Analysis/Scripts/` (tracked); generated data in `Tools/Analysis/Ghidra/` and `Tools/Analysis/Output/` (ignored) | User preference: one folder for analysis |
| 2026-11-12 | File names in PascalCase (`CLAUDE.md`, `PROJECT.md` excepted) | User preference |
| 2026-11-12 | SHA-256 baseline of `Game/`, checked with `VerifyGame.sh` | Proves the read-only rule is kept |
| 2026-11-13 | Checksum moved to `Game/Game.sha256`, not committed | User decision; `VerifyGame.sh` skips that file |
| 2026-11-13 | Placeholders in `Game/` and `Installer/` + `Installer/ExtractGame.sh` (tracked) | A fresh clone shows where the user's game goes and extracts it in one step |
| 2026-11-13 | **Release prebuilt recompiled binaries** that only run with the user's own GOG game files; the launcher checks `gorky17.exe` and the files against the known GOG checksums | Much simpler for users (no compiler, no long build) and easier to support; owning the game stays a hard requirement |
| 2026-11-13 | **Translate the MSVC C runtime and libjpeg 6b like game code**; don't replace them with macOS's C library or Rust (for now) | Simplest and behaves identically; they use the game's 32-bit memory and structures; swapping hot spots can come in Phase 5 |
| 2026-11-13 | **Graphics: implement the game's Direct3D 6 subset (and DirectDraw) on Metal from the start**, no own software rasterizer | The game's needs are simple; a GPU layer is not much harder and avoids writing and later replacing a rasterizer |
| 2026-11-14 | **Metal decision stands after a correction:** the "Software Renderer" option is the game's **own** rasterizer, not Direct3D's (Step 12 correction). Every other device draws through Direct3D 6, so the Metal subset is still needed | The game's own rasterizer is now hand-written C anyway (copied code); it can serve as a first picture and a reference for the Metal output |
| 2026-11-13 | **Recompiler design approved** (`Tools/Recompiler/Design.md`): generated code was first **C++ written in C style** (changed to plain C on 2026-11-14, see below); one 4 GB guest memory with original addresses; one function signature `void f(Cpu*)` with arguments on the guest stack; lazy flags with liveness; a dispatch table for all indirect transfers; placeholder addresses for imports and COM methods; x87 as `double`; a non-local jump only to continue in older frames after a `catch` | User's choices; the rest as proposed |
| 2026-11-14 | **Generated code is plain C**; exceptions continue in older functions via **`setjmp`/`longjmp`**, only in the 25 functions with try blocks (Design section 9). No C++ classes for vtables either. C++ exceptions are the fallback | User decision: generated code isn't meant to be readable, and pulling in C++ for one feature isn't worth it. Step 14 showed only 25 functions need a resume point, so the cost is negligible. The one real risk, `longjmp` jumping over Rust functions, is handled by rules for all Rust code (Design section 15) and tested in M5 |
| 2026-11-14 | **Generated C is never committed**; it is recreated in `Build/Generated/` by running the recompiler | It's the game's code in another form (publishing it is like publishing the exe); about a million lines that change whenever a rule improves; regenerating takes seconds |
| 2026-11-14 | **Custom code is kept apart from generated code:** an override list makes the recompiler call our replacement (Rust or C) instead of a function, with the original kept as `orig_f_…` for comparison; hooks call our code before/after/instead of an address; a names file gives functions readable names in generated code; data-only mods are loaded by the runtime | Our work survives every regeneration; this is how the Phase 5 rewrite and Phase 5b modding plug in. To be designed in detail when first needed |
| 2026-11-14 | Hand-written C lives in `Source/Native/` (root folder), separate from the Rust tool in `Tools/Recompiler/`; C and Rust files use standard lowercase_with_underscores names; no phase/milestone abbreviations in file names | User decisions: keep the tool and its C counterpart apart, like the analysis; names that say what a file is |
| 2026-11-14 | **`BuildGame.sh`** (project root) builds the game; `Tools/Recompiler/TestRecompiler.sh` only tests (and checks a `BuildGame.sh` run). Output: `Build/Generated/` and `Build/Objects/`; tests in `Build/Tests/` | User: producing the game is the goal, not a test; keep building and testing apart |
| 2026-11-14 | **Code copied into `.data` runs as hand-written C** (option B of the open question on copied code): each of the 20 routines the game copies and patches gets a C function in `Source/Native/` that reads the patched values (its parameters) from the copy in guest memory; the runtime calls it when the game calls a buffer address | User decision. Not templates generated by the recompiler, not an interpreter. Hand-written C is readable and a step towards the Mac-native drawing code of Phase 5 |
| 2026-11-14 | **Rosetta stays removed** (the macOS update to 27.2.1 took it away). `TestRecompiler.sh` skips the 19 checks that compare with real x86 instructions when it's missing (`skip` in `Expect.sh`) | User decision: the game is native arm64 and never needs it; it was only a test reference, and those comparisons all passed while it was there (M2-M4). If the flag, string or x87 helpers ever change, reinstall it for that moment (`softwareupdate --install-rosetta`); Apple is phasing Rosetta out anyway |
| 2026-11-14 | **Game files: `Game/` is read-only, also at run time; the game writes to `Saves/`.** The runtime maps the game's paths (`dat\Common\lang.dat`, `C:\GORKY17\…`) to files, looking in `Saves/` first, then `Game/` (so what the game wrote wins). Everything it writes (saves, settings, player profiles) goes to `Saves/` at the project root (git-ignored). Writing is added when the game first writes | User decision: never touch the game folder; one place for everything the player's game produces. Found when a static initializer read `dat\Common\lang.dat` before `WinMain` |
| 2026-11-14 | **M7 runtime: stubs to reach `WinMain`.** The runtime reports **Windows 98** (`GetVersion`); the command line is empty (just the program name); Windows paths are not mapped yet (later, when running the game needs it). Windows functions are stand-ins: just enough for the C runtime's startup and the static initializers. **Long-term direction:** the game should end up running as a real Mac program, not on an emulated Windows API; the Windows layer is a stepping stone, replaced step by step in Phase 5 by game code that uses macOS directly | User decisions: the game's own era; get `main` running first and solve paths when running the game shows they matter; don't build a Mac-to-Windows translation layer to keep forever |
| 2026-11-14 | **M6 dropped; no Unicorn.** The recompiler is done when every instruction translates (true since M4); it is touched again only when running the game shows a mistake, or for speed. Focus moves to the runtime (M7 on) | The game runs as native arm64 code; x86 is only the recompiler's input, so time goes into translating it exactly, not into studying or emulating it. The risky translations (flags, strings, x87/MMX, exceptions) are already tested against the real CPU under Rosetta; bugs in combinations show up when the game runs, and get a focused test then. Unicorn (a CPU emulator library, GPLv2, a download) stays an option only for a bug that is hard to locate |
| 2026-11-14 | **Folders reorganized:** `Native/` → `Source/Native/`; `Analysis/` → `Tools/Analysis/`, `Recompiler/` → `Tools/Recompiler/`; the planned Rust runtime goes to `Source/Runtime/`. `Game/`, `Installer/`, `Build/`, `BuildGame.sh` stay at the top | User: more organized; what we ship apart from the tools that make it |
| 2026-11-14 | **The exception machinery is C, for good** (`Source/Native/`): Windows' `RaiseException`/`RtlUnwind` on the guest `fs:[0]` chain, the resume points, and the `longjmp` back into the function that catches. Rust stays for the platform: Windows functions (files, windows, graphics, sound) and the libraries the game needs. For the M5 test, import placeholders and a heap are stand-ins in the test program | User decision: this is too low level for Rust; it belongs with the CPU-level C. It also keeps `longjmp` from jumping over Rust frames on the throw path itself (Design section 15 still applies to Rust callbacks) |
| 2026-11-14 | **Generated analysis data moved out of `Tools/Analysis/Ghidra/`**: the Ghidra project to `Tools/Analysis/Output/GhidraProject/`, logs and step reports to `Tools/Analysis/Output/Logs/`. Both analysis scripts take one output folder | User: keep source and generated output apart (like `Build/`), without a new folder in the project root |
| 2026-11-13 | **Long-term order:** recompile to C with a Rust runtime → get the game working → gradually re-implement in Rust → modding and features | User plan: working game first, then a cleaner Rust codebase, then extensions |
| 2026-11-13 | Final step before release: a Rust UI app that guides the user through providing the game, recompiling and running it (Phase 6) | User plan; kept last on purpose |
| 2026-11-13 | Languages: Java only for Ghidra scripts (in `Tools/Analysis/Ghidra/Scripts/`), Python for helpers, Rust for the recompiler | Plain Java has no built-in JSON support; Python is quicker for helpers |
| 2026-11-13 | Analysis outputs are not committed; the recipe is: `RebuildAnalysis.sh` + `RunReports.sh`, which also check every documented number | Outputs are derived from the game and large; a tested full rebuild + reports take about 2 minutes and prove every number in this file |
| 2026-11-12 | General Ghidra know-how in `Tools/Analysis/Ghidra/SKILL.md` (a tracked project file, referenced from CLAUDE.md); no plugins or installed skills | Plugins were too much hassle; keep it simple and inside the project |

## Open questions
- [x] ~~What does `CoCreateInstance` create?~~ `CLSID_AMMultiMediaStream` / `IAMMultiMediaStream`: DirectShow multimedia streaming, which plays the 15 `.asf` cutscenes into DirectDraw surfaces (Step 11)
- [ ] Which DirectDraw/Direct3D methods? **Color depth answered: 16-bit** (device list accepts only 640×480 at >8 and ≤16 bpp, Step 12). Known so far: 640×480 ("brak trybu graficznego 640x480" = "no 640x480 graphics mode"), uses `DirectDrawEnumerateExA` when present. **Plan: answer it in Phase 3 by logging every call into our DirectDraw implementation**; that's more reliable than static data-flow analysis.
- [x] **Code copied into `.data` and run there** (found 2026-11-14, done: hand-written C, see "Pointer-only code and copied code results"; corrects Step 10's "no self-modifying code"): `.text` is never written, but the game copies **20 routines** out of it into fixed, 32-byte-aligned buffers in `.data` (which Windows 98 executes), **patches** them and calls the copies through pointers. Study: `analyzer code-copies` (`Tools/Analysis/Analyzer/src/code_copies.rs`, log `Logs/CodeCopies.txt`, 14 checks in `RunReports.sh`).
  - **Who copies:** `f_0043b500` 16 routines (0x43b6c0…0x43c780, 190–526 bytes, pointers in 0x63e0a4…0x63e0e0); `f_0040cba0` one of 3 by color depth (0x40ca20 / 0x40caa0 / 0x40cb20, pointer in 0x53d0e0, buffer 0x53d100, set up once by `f_0040cc30`); `f_00481090` the MMX routine 0x480f90 (249 bytes, pointer in 0x6b4c60, buffer 0x6b4b40).
  - **What's patched:** all 20, **147 patches**: 58 immediates and 73 displacements (constants and table addresses burned into instructions: shift counts, masks, pitches, sizes), 12 ModRM bytes (0x480f90: each `psrlw`/`psllw mm, n` is switched between right and left shift by the pixel format), and **4 that land on opcodes**: at 0x43d506 the game applies 0x43bd00's patcher (`f_0043d880`) to the 0x43be40 copy and then runs it (`f_0043a550`). On Windows that would corrupt the copy: a game bug on a path that probably never runs (unconfirmed).
  - **When:** the 16 table routines are patched right before each use by small patcher functions (`f_0043d6a0`…`f_0043db00`, `f_0043c920`/`9e0`/`a10`) with per-call values (positions, sizes, colors), then passed as argument 4 to 8 drawing functions that `call [esp+N]` (`f_00438eb0`, `f_004393e0`, `f_00439840`, `f_00439ca0`, `f_00439fa0`, `f_0043a550`, `f_0043a9d0`, `f_0043ae50`). The other 4 are patched at setup and called directly (`call [0x53d0e0]` at 0x40d2e7, `call [0x6b4c60]` at 0x4818d8). So the patched bytes are really the routines' **parameters**: this is how the game specializes its 16-bit drawing routines (565 vs 555 pixel formats, clipping, sizes). The 16 table routines are the span loops of the game's own triangle rasterizer, the "Software Renderer" (Step 12 correction).
  - **Safe to move:** no routine has a relative jump or call that leaves it (0).
  - Unexplained: one "passed as argument 7" to `f_0043d790` (likely a push sequence across a branch; doesn't change the picture).
  - **Decided: option B**, hand-written C (decision log). Options considered: (A) the recompiler translates each routine as a **template** whose patched bytes are read from the copy at run time (`M32(copy + 0x9a)` instead of a constant; a ModRM switch becomes an `if`), and the runtime runs the template when the game calls a buffer address; before running, it compares the copy's unpatched bytes with the original and stops with a message if anything else changed (catches the 4 opcode patches if that path ever runs). Patch offsets come from the study, kept as a committed list. (B) hand-written C for each of the 20 routines (1,891 instructions, some MMX) reading the same patched values: more work, easy to get wrong. (C) an x86 interpreter for the copies: rejected direction (no emulation).
- [x] ~~Run-time loading?~~ `winmm.dll!timeGetTime`, `user32.dll!MessageBoxA`/`GetActiveWindow`/`GetLastActivePopup`, `DDRAW.DLL!DirectDrawEnumerateExA`, `KERNEL32!IsProcessorFeaturePresent`. Nothing that could modify code (Step 11)
- [x] ~~Which video player runs?~~ **Always the DirectShow/ASF player** (Step 13):
  - The intro sequence (FUN_0040fa10) and FUN_00413380 play videos through **FUN_0045d620**, which builds `<game folder>avi\<name>`, lower-cases it, **replaces `.avi` with `.asf`**, and calls the DirectShow player **FUN_00436ae0**.
  - Around each video it shuts Miles down and restarts it with `AIL_quick_startup(1, 0, 44100, 16, 2)` = **44.1 kHz, 16-bit, stereo**.
  - The old AVIFile player (FUN_0045d240 → FUN_0045cfb0) is **dead code**: it's referenced nowhere. The AVIFile/`ICLocate`/`ICSendMessage` imports are only used by it, so they get logging stubs.
- [ ] What does `renderapi\3df.cpp` do? (3dfx/Glide leftovers?) Related: the game uses **Direct3D 6**; its "Software Renderer" option is **the game's own rasterizer** (Step 12 correction, 2026-11-14; Step 12 first said it was Direct3D's).
- [ ] The triangle function `f_0040d810` (flat-shaded triangles through `f_0043e6e0`) reads the software flag, but its other branch calls `f_0043e100`, which makes no Direct3D call. What does that branch draw with? Answer when Phase 3 logging runs it.
- [ ] Does the Software Renderer path make other Direct3D calls while drawing (besides setup)? Answer by logging in Phase 3.
- [ ] Formats of `sprite.dat`, `other.dat`, `r*.dat`, `adjust.kdt`.
- [ ] Does the game rely on x87 behavior we don't emulate? Direct3D usually switches the FPU to 24-bit precision (unless created with `DDSCL_FPUPRESERVE`), the C runtime may read exception flags (`_statusfp`/`_clearfp`), and arm64 makes a positive "default NaN" where x87 makes a negative one. **Plan: watch the control word and status reads in Phase 3 logging.**

---

## Roadmap checklist

### Phase 0 — Setup
- [x] Extract the GOG installer to `Game/`
- [x] First look at the exe: sections, imports, compiler
- [x] Project guide (this file)
- [x] `git init` + `.gitignore` (no commits by Claude)
- [x] SHA-256 baseline of `Game/` + `Tools/Analysis/Scripts/VerifyGame.sh`
- [ ] Cargo project for the Rust analyzer in `Tools/Analysis/Scripts/analyzer/` (when needed)

### Phase 1 — Static analysis *(done 2026-11-13; see the Phase 1 summary)*
- [x] Install the analysis tools: Ghidra 12.2 + JDK 25; the headless analyzer runs
- [x] Headless Ghidra import + auto-analysis of `gorky17.exe` (results below)
- [x] Export the function list (`Functions.json`) and vtable candidates (`VTables.json`) to `Tools/Analysis/Output/` (results below)
- [x] Register the vtable targets (and pushed callback addresses) as functions, then re-measure coverage (72.7% → 86.5%)
- [x] ~~146 functions removed~~: not real. It was a counting artifact; `getFunctionCount()` includes the 147 imported functions (checked with `CheckCreated.java` + a before/after export diff)
- [x] Explain the 28 KB of orphan code: 81% is startup code for global objects + exception handler stubs (Step 4)
- [x] Create functions for the startup stubs/chains and exception handler stubs (Step 5): 99.6% of decoded code is now inside functions
- [x] Split the 5 constructors absorbed into their startup stubs; checked the 21 unreferenced vtables (Step 7): **function discovery done, 8,351 functions**
- [x] Explain the 112 KB of undefined bytes: 48% padding, 49% dead code (an unreachable island), 3% section tail (Step 6)
- [x] ~~Export cross-references and jump tables~~: not needed separately; switch tables are resolved in the analyzer, references via `CallGraph.json`
- [x] Identify the statically linked C runtime and libraries (Step 9): game 0x401000–0x4e4cdf, **libjpeg 6b** 0x4e4ce0–0x4f6162, **MSVC C runtime** 0x4f6163–end
- [x] Export the call graph (`CallGraph.json`)
- [x] Coverage report: every byte of `.text` classified (Steps 1–7)
- [x] Indirect calls/jumps: vtables (231), callbacks (944), startup table (961), switch tables (79 resolved, 47 left) (Steps 2–8)
- [x] Usage report: imports by caller, run-time loading, COM, video, display mode (Steps 9, 11); DirectDraw method details deferred to Phase 3 logging
- [x] Independent cross-check with our own Rust analyzer (`iced-x86`): 99.8% match (Step 8); instruction inventory (Step 10)
- [x] Go/no-go review for Phase 2: **go** (Phase 1 summary)

### Phase 2 — Recompiler *(design approved 2026-11-13: `Tools/Recompiler/Design.md`; done 2026-11-14)*
- [x] Design proposal written (2026-11-13)
- [x] Decisions: **plain C** (revised 2026-11-14), x87 as `double`, instruction tests against Unicorn (ask before download), continuations via `setjmp`/`longjmp`
- [x] M1: skeleton, simple functions emitted, compiled and run (2026-11-14; see M1 results)
- [x] M2: all integer instructions + flags; every function emitted (2026-11-14; see M2 results)
- [x] M3: control flow: switch tables, shared code, calls into the middle of functions, the dispatch table (2026-11-14; see M3 results)
- [x] M4: x87 FPU, MMX, string instructions, `cpuid` (2026-11-14; see M4 results)
- [x] M5: exception prototype (one `throw`/`catch` end to end) (2026-11-14; see M5 results)
- [x] ~~M6: instruction tests for all 128 mnemonics against Unicorn~~ **dropped** (2026-11-14): covered by the Rosetta tests of M2–M5; running the game finds the rest (decision log)
- [x] M7: link with a stub runtime; the program reaches `WinMain` (2026-11-14; see M7 results)

#### M1 results (2026-11-14)
- **Recompiler** (`Tools/Recompiler/src/main.rs`, Rust): `recompiler <exe> <Functions.json> <Out.c> <address>...` decodes each function's ranges with iced-x86 and writes one C function per x86 function, with each original instruction as a comment. Supported so far: `mov` with 32-bit registers, memory (`[base + index*scale + disp]`) and constants; `ret` and `ret n`. Anything else stops with e.g. `0x40efa0 \`fld …\`: unsupported instruction fld`.
- **Shared code:** the PE reader moved from the analyzer's `main.rs` into `Tools/Analysis/Analyzer/src/lib.rs`; the recompiler uses it as a path dependency. Analysis unchanged (RunReports 49 checks ok).
- **`Source/Native/include/guest.h`** (hand-written; first named `Recompiler/Include/Guest.h`): the `Cpu` struct, `extern uint8_t *mem`, and the memory macros `M8`…`MF64`. **Lesson:** plain C pointer casts are not enough for guest memory: C forbids unaligned 4-byte reads and reading the same bytes as different types ("strict aliasing"), and the game does both. The macros use types with clang's `aligned(1)` and `may_alias` attributes, which make both legal.
- **Test functions:** `0x406200` (`mov eax,[esp+4]; mov [51C7B8h],eax; ret`, a setter), `0x406210` (stores a constant), `0x40a3f0` (a getter). `Source/Native/tests/test_mov_ret.c` reserves the 4 GB guest memory with `mmap`, pushes an argument and a return address on a guest stack, calls the translated functions and checks memory, `eax` and `esp`: 7 of 7 ok.
- **What clang makes of it:** the 3 x86 instructions of `0x406200` become 14 arm64 instructions. Three of them load `mem`; `c->esp` is read again before the `ret` because the store into guest memory *may alias* the `Cpu` struct (that's what `may_alias` says). Keeping registers in local variables (Design section 3) will remove that later; correctness first.

#### M2 results (2026-11-14)
- **Recompiler structure** (`Tools/Recompiler/src/`): `main.rs` (commands `translate`, `generate`, `report`), `function.rs` (whole program decoded once as a `Program`; per function: labels, jumps, calls, fall-through, flag links), `instruction.rs` (one rule per instruction).
- **All integer instructions translate**, at 8, 16 and 32 bits: `mov movzx movsx lea xchg add adc sub sbb cmp and or xor test inc dec neg not shl/sal shr sar rol ror rcr shld imul mul div idiv cdq sahf pushfd popfd setcc cld std leave xlatb push pop nop`, plus `fs:` addressing (`c->fs_base`).
- **Registers with their parts:** `Cpu` holds each register as a union (`eax`/`ax`/`al`/`ah`); x86 and arm64 are both little-endian, so `c->al = x` changes exactly the low byte, as on x86.
- **Flags:** a local `Flags f` per function plus inline helpers (`Source/Native/include/guest.h`); clang removes unused flag work (checked: `test ecx,3; je` → `tst; b.eq`). Details and the three flag-passing C runtime helpers: Design section 4.
- **Control flow:** `goto` labels; direct calls push the return address and call `f_…`; tail calls (jumps to another function's entry) call and return; indirect calls and `jmp [import]` go through `dispatch()`; falling out of a function or returning from a no-return call stops with `rt_fatal`.
- **Lesson (bug found by the tests):** a Ghidra function body can include code *before* the entry (`strchr` has `0x4f6fb0–0x4f6fb4` before its entry `0x4f6fc0`). Emitting in address order made the C function start at the wrong place; it now starts with `goto` to the entry.
- **Tests** (`Tools/Recompiler/TestRecompiler.sh`, 21 checks):
  - `Source/Native/tests/test_flags.c`: the flag helpers vs. **real x86 instructions under Rosetta**, 51 instruction/size combinations × 20,729 cases (edge values and random, with random starting flags). A deliberately broken helper is caught (checked with 3 mutations).
  - `Source/Native/tests/test_library_functions.c`: 9 of the game's own C library functions (`strlen strcmp strchr memchr strncpy __aulldiv __aullrem __allmul __allshl`) vs. the Mac's C library, 20,000 random cases each, plus the stack pointer after every call.
  - Coverage report: 7,446 of 8,351 functions translate completely; 23,522 of 289,565 instructions not yet (x87, string instructions, MMX/`cpuid`, 103 switch jumps, 24 jumps and 2 calls into other functions).
  - The whole program generates, compiles and combines (`BuildGame.sh`); it needs only `dispatch`, `mem` and `rt_fatal`.
- **Speed, for later:** registers are stored back to the `Cpu` struct after every write, and `mem` is reloaded after every guest store (because of `may_alias`). Keeping registers in locals will remove both.

#### M3 results (2026-11-14)
- **Shared code:** where a jump leaves Ghidra's ranges for the middle of another function, the recompiler follows the code from there and **copies** it into the jumping function, so the jump is a plain `goto`. 15 functions get copies (370 instructions). Examples: `strstr` jumps into the middle of `strchr`; C++ `catch` code shares blocks with its parent; Ghidra's split pieces of FUN_00431600.
- **Calls into the middle of a function** (`call $+5` in the C runtime's exception code, 2): the recompiler adds a function at that address. 8,353 functions in total.
- **Switch tables (103 jumps):** the generated code loads the target from the table exactly like x86 and does a C `switch` on the target *address*; any address that isn't a case stops with `rt_fatal`. 81 tables get their exact length from the bound check before the jump: the analyzer's `switch_targets`, moved unchanged into the shared library (`Tools/Analysis/Analyzer/src/lib.rs`; RunReports still 49 checks ok). Their targets outside Ghidra's ranges are decoded and copied like shared code (this resolves a switch Ghidra never resolved, at 0x4b18ca). The other 22 are the hand-written `memcpy`/`memmove` tables (11 each), whose index doesn't start at 0: every entry around the table that points into the function becomes a case.
- **Dispatch table:** `Build/Generated/dispatch.c` lists every function sorted by address; `dispatch()` finds one by binary search, anything else goes to the runtime's `rt_dispatch_external` (Windows/COM placeholders later, or a fatal message). `game.o` now needs only `mem`, `rt_dispatch_external` and `rt_fatal`.
- **No control-flow gaps left.** What remains untranslated is M4: x87, string instructions, MMX, `cpuid` (23,399 of 289,935 instructions; 7,484 of 8,353 functions complete).
- **Tests** (`Source/Native/tests/test_control_flow.c`, linked against the **whole game**: the first executable containing all recompiled functions). A minimal PE loader puts the exe's sections at their original addresses, as the runtime will. Results:
  - Two-level switch `0x40a000` for 300 inputs, checked against answers computed independently from the exe's tables. It maps 2, 4 … 256 to 8 different values and everything else to 0.
  - State-machine switch `0x4b4400`: 48 cases.
  - `strstr` (shared code) against the Mac's: 20,000 cases.
  - `dispatch` to a function and to an unknown address.
  - The stack pointer after every call.

#### M4 results (2026-11-14)
- **String instructions done (2026-11-14):** `movs`, `stos`, `scas`, `cmps` at 8, 16 and 32 bits, without a prefix and with `rep`/`repe`/`repne`, become calls to helpers in `guest.h` (`rep_movs32(c);`, `repne_scas8(c, &f);`). They follow x86 exactly: the direction flag picks forward or backward, a count of 0 does nothing (not even to the flags), `repe`/`repne` stop on the zero flag after decrementing `ecx`, and elements are copied one at a time (overlapping copies behave like x86). The recompiler refuses any other form (16-bit addresses, segment overrides, odd prefixes); the game has none. A `memcpy` fast path is a later optimization.
- **Coverage after string instructions:** 1,505 more instructions translate; 7,722 of 8,353 functions complete; 21,894 of 289,935 instructions left (x87, MMX, `cpuid`, `xorps`).
- **Tests** (`TestRecompiler.sh`, 39 checks):
  - `Source/Native/tests/test_string_instructions.c`: all 30 instruction/size/prefix forms against **the real instructions under Rosetta**, 4,000 random cases each, both directions, counts including 0, overlapping copies; compares memory, `esi`/`edi`/`ecx` and flags.
  - The test is itself checked: 4 deliberately broken copies of `guest.h` (direction ignored, `repe` stopping like `repne`, one element short, `cmps` operands swapped) each fail exactly the forms they affect (30, 3, 3 and 9 checks).
  - `Source/Native/tests/test_memory_functions.c`: the game's own `memset` (0x4f9330), `memcpy` (0x4f6a90) and `memmove` (0x4f95d0), linked against the whole game, against the Mac's: 20,000 random cases each, comparing the whole surrounding area; 5,606 `memmove` cases took the backward path (`std` + `rep movsd`).
  - The PE loader and call helpers shared by the whole-game tests moved into `Source/Native/tests/test_support.h`.
- **x87 FPU done (2026-11-14):** the game uses **83 x87 forms** (mnemonic + operand shape; `recompiler report` lists them). All translate:
  - State in `c->fpu` (`guest.h`): 8 `double` registers, `top`, a mask of full registers, control and status words. `ST(i)` = `st[(top+i)&7]`. Each instruction becomes one line of C, e.g. `ST(2) = ST(0) - ST(2); fpu_pop(c);` for `fsubrp st(2),st`.
  - Compares set C0/C2/C3 like x87; `fnstsw` adds `top`. `fistp`/`frndint` follow the control word's rounding mode. `fld`/`fstp m80` and `fnsave`/`frstor` convert to and from the 80-bit format (exact for every double). `fsin`, `fpatan`… use the C math library, so `game.o` now also needs `sin cos tan atan2 expm1 log2 fmod ldexp`.
  - **Not emulated (on purpose):** exception flags (bits 0-7 of the status word), the precision setting, and partial `fprem` (always complete; same final result). Values are `double`, not 80-bit (decision 2026-11-13).
- **Coverage:** 8,350 of 8,353 functions complete; **16 instructions left** in the whole game (`movq` 10, `cpuid` 3, `emms` 2, `xorps` 1).
- **x87 tests** (`TestRecompiler.sh`, now **53 checks**):
  - `Source/Native/tests/fpu_cases.h`: one case per form, as machine-code bytes (memory operands are `[eax]`, which in 64-bit mode is `[rax]`, so the real x87 can run the same bytes). A check confirms the cases cover all 83 forms the game uses.
  - New command `recompiler snippets` translates the cases' bytes into C with the recompiler's real rules, and refuses bytes that don't decode to the named form (it caught my own mistake when parsing forms).
  - `Source/Native/tests/test_fpu.c` (x86_64, under Rosetta): 2,000 random cases per form, both sides starting from the same state; compares stack top, full registers, every register value **bit for bit** (the six math functions within 1e-13), control word, condition codes, memory and `ax`. With Windows' default control word (53-bit precision) `double` matches the real x87 exactly. **Lesson:** `fninit` only marks registers empty; `fnsave` and `fldenv` expose their old contents, so both sides start with the same background values.
  - The test is checked with 9 deliberate bugs, 4 in the generated code (operand order of `fsubr`, a missing pop, `fdivr` not reversed, `fiadd` unsigned) and 5 in `guest.h` (compare, rounding mode, 80-bit exponent, tag word, `fxam` sign): each fails exactly the forms it affects.
  - The "unsupported instruction" check now uses an SSE instruction the game never uses (`addps`), since `fld` translates.
- **MMX, `cpuid`, `xorps` done (2026-11-14): every instruction of all 8,353 functions now translates (0 untranslated).**
  - **CPU detection** (0x4707a0, "Examining CPU type"): first the classic test for `cpuid` (0x470750: flip EFLAGS bit 21 with `popfd`, see if it sticks), then `cpuid` leaves 0 and 1; it stores Pentium II or newer (0x659110), MMX (0x659114) and SSE (0x659118). SSE ("Katmai") is checked only after testing OS support with `xorps` inside a `try` block.
  - **Gap found and fixed:** `pushfd` rebuilt EFLAGS from the six flags only, so the ID bit never stuck and the game would have concluded "486, no `cpuid`". `popfd` now keeps bits 18 (AC) and 21 (ID) (`c->eflags_other`).
  - `cpuid(c)` (`guest.h`) reports an Intel **Pentium II** (family 6 model 5, "GenuineIntel"; FPU, MMX, FXSR, no SSE). `xorps xmm0,xmm0` is unreachable and becomes an empty statement.
  - **MMX** is only used for 8-byte copies (2 loops). `movq` goes through `c->fpu.mm[]`; like the real CPU, MMX instructions set the x87 top to 0 and mark all registers full, `emms` empties them. **Finding:** Rosetta leaves the top unchanged (Intel's manual says 0); after `emms` the stack is empty either way, so the MMX cases compare everything except the top.
- **Tests** (`TestRecompiler.sh`, **56 checks**): the 3 MMX forms joined `fpu_cases.h` (86 forms, all match); `Source/Native/tests/test_cpu_detection.c` runs the game's own detection linked against the whole game (logging off): `cpuid` found, Pentium II, MMX, no SSE, exception chain restored, no calls outside the game. Rebuilding just that function's C file with a `popfd` that forgets the ID bit makes the detection fail, as expected. The shared test helpers became `static inline`.

#### M5 results (2026-11-14)
- **Decision:** the exception machinery is **C** (`Source/Native/src/exceptions.c`), for good (decision log). Rust stays for the platform.
- **How a throw reaches its catch** in this game (all of it now runs): the game calls `_CxxThrowException` (recompiled C runtime) → `RaiseException` (ours, C) walks the `fs:[0]` chain → the C runtime's `__CxxFrameHandler` (recompiled) finds the catch, calls `RtlUnwind` (ours) for the newer frames, runs destructors, calls the catch block ("funclet"), which returns the continuation address → `_JumpToContinuation` restores the catching function's `esp`/`ebp` and jumps → the recompiler made that jump `rt_continue()`, which `_longjmp`s back to the catching function's resume point.
- **Analysis:** `Tools/Analysis/Scripts/ExportExceptions.py` → `Exceptions.json` (25 functions with try blocks, 29 catch handlers, the continuation jump at 0x4f62ae); `RunReports.sh` now has **54 checks**.
- **Recompiler** (takes `Exceptions.json` as a third input now): 21 continuations decoded from the funclets (Ghidra missed some, e.g. 0x403e2b and 0x40fdc0: only the C runtime jumps there); resume points in the **19** functions whose catches continue in them (the other 6 only rethrow). 289,969 instructions now (34 found through continuations).
- **Native C:** resume stack in `Cpu.resume`, `rt_continue` (finds the catching frame by `ebp + 4`), `RaiseException`, `RtlUnwind`. `BuildGame.sh` builds it into `Build/Objects/native.o`, apart from `game.o`.
- **Lesson:** Windows keeps a record of its own on top of the `fs:[0]` chain while a handler runs, and the C runtime depends on it; without it the catching function's record pointed to itself after the catch (Design section 9).
- **Test** (`Source/Native/tests/test_exceptions.c`, linked against the whole game + `native.o`): the **resource cache** `Cache::get(name)` (0x410bb0). Its virtual load method is a function of the test that throws the game's `Exception` through the game's own `_CxxThrowException`. Result: `get()` returns 0, the cache stays empty, the handler chain and the resume points are as before, every allocation is freed (after warming up the allocator), `RaiseException` ran once and `RtlUnwind` once, and the load method never got control back (its C frame was jumped over). Then a successful load is cached and found again. The test fills the import table with placeholder addresses (`test_support.h` now also maps the PE headers, like Windows) and stands in for the Windows heap (`HeapAlloc`, `HeapReAlloc`, `HeapFree`, `VirtualAlloc`).
- **`TestRecompiler.sh`: 64 checks**, including two planted bugs in `exceptions.c` (no Windows record; resume point matched 4 bytes off), each caught exactly.

#### M7 results (2026-11-14)
- **The game runs as a native Mac program up to `WinMain` and into it.** `BuildGame.sh` now also builds the executable `Build/gorky17`: the Rust runtime (`Source/Runtime/`, standard library only) linked with `game.o` and `native.o`. Run from the project folder: `Build/gorky17 [--trace] [--stop-at-winmain] [--saves <folder>]`.
- **What runs before `WinMain`** (the study, `StartupPath.py`): the C runtime's startup from the entry point 0x4f6676, then the 961 static initializers; then `WinMain` (0x4012a0). In the real run: **965 Windows calls, 32 different functions**, mostly memory (`HeapSize` 753 times). All but one were predicted by the study; `GetACP` wasn't (the C runtime reaches its code-page setup through its own table of pointers, which the study doesn't follow).
- **Runtime** (`Source/Runtime/src/`):
  - `loader.rs`: what Windows does at start: 4 GB guest memory, the exe's headers and sections, the import table filled with placeholder addresses (0xffff0000 + n), the thread's data block (`fs:[0]` at 0x7ffde000), a 1 MB stack; then the entry point.
  - `main.rs`: every call to a Windows function arrives in `rt_dispatch_external` and is routed by name; `RaiseException`/`RtlUnwind` go to our C; one without a stand-in stops the program with its name. `--trace` prints each call with caller and result.
  - `kernel32.rs`: Windows 98 stand-ins (version 4.10; the Unicode functions fail like on Windows 98, so the C runtime falls back to its byte versions; code page 1252 with its character classes and case mapping; an empty environment; the command line is just the program name; a heap that never reuses blocks yet).
  - `files.rs`: the game's files (decision log): paths like `dat\Common\lang.dat` or `C:\GORKY17\…`, ignoring case, looked up in `Saves/` first, then `Game/`; open, read, seek, size, close, attributes, folder listings (with `.` and `..`), read-only file mappings. Opening for writing is refused and logged until the game first writes.
  - `cpu.rs`: Rust's copy of the `Cpu` struct, checked at startup against the C compiler's layout (`Source/Native/src/cpu_layout.c`).
- **Entry hooks:** `Source/Native/entry_hooks.txt` lists functions that call `rt_entered()` when they start (the recompiler adds the call; `generate` takes the file). For now `WinMain`: the runtime prints "entered WinMain" and `--stop-at-winmain` exits there.
- **Lessons:**
  - Files were needed before `WinMain`: the static initializers read `adjust.kdt` and the game's texts in `dat\Common\lang.dat` (`adjust.dat`, looked for first, really doesn't exist). With "not found" for everything, the game fell back to searching a folder that doesn't exist and threw an exception.
  - The C runtime's `open` asks `GetFileType` about every new handle and closes it unless it's a disk file.
  - The first real exception ran through our C (`RaiseException`, `RtlUnwind`) and then failed: the C runtime called 0x406250, which is in **no function at all**. It isn't from the unwind maps (all 549 cleanup actions are known functions): it's an empty function (`ret`) whose address 106 places push as a function pointer (array destructor helpers, `atexit`). Ghidra never made functions of code reached only through pointers; the recompiler now does (see below).
- **Test:** `Source/Runtime/TestRuntime.sh` (11 checks): builds into its own folder, reaches `WinMain` with exit code 0, 965 calls / 32 functions, only `GetACP` unpredicted, which files were read, nothing written (no `Saves/`), the first missing function after `WinMain` is `USER32.DLL!LoadCursorA` (the window), `Game/` unchanged.
- **Open points:**
  - ~~Cleanup pieces from the exception tables must become functions~~ The gap was code reached only through pointers. **The recompiler now adds it** (`missing_code_pointers` in `function.rs`, 2026-11-14): every 32-bit immediate and every aligned data word that points into code no decoded function covers becomes a function, except catch continuations (resume points), padding, numbers that land mid-instruction (the uncovered gap is decoded from its start; 0x480047 is a 16-bit table entry inside dead code) and words inside runs of ≥ 4 text-like words (strings, 16-bit tables). **83 functions added**, none left. Examples: 0x406250; all 20 routines that are copied into `.data` (open question above); the SEH handler `_except_handler3` 0x4f8a04 (15 uses) and the `__try`/`__except` filters and handlers of the C runtime and game; C runtime float hooks and math dispatch tables; 3 exception stubs registered without `push -1` (0x503fbb, 0x5049cb, 0x50594b); about a dozen small vtables in `.rdata`. Two are incomplete: 0x480f90 (MMX: `psrlw`, `pand`, `pmullw`, `movd`, `por`, `paddw`, `psllq`, `psllw`; the routine that is copied and patched) and 0x4fec31 (x87 `fldl2e`, C runtime math). Labels inside C runtime functions that are used as numbers (0x4f62f4, 0x4f65a0: `RtlUnwind`'s return address; 0x4f646a: `_CallSETranslator`, only for structured exceptions) need nothing. `ExportExceptions.py` now also reports every FuncInfo's cleanup actions (373 tables, 549 actions, all already functions). Not yet done: expect checks, tests, docs in Design.md.
  - **Rosetta was removed by the macOS update to 27.2.1** (no install receipt left; cause unknown). Kept removed (decision log): `TestRecompiler.sh` skips its 19 comparisons with real x86 when Rosetta is missing and says so ("45 checks ok (19 skipped)").

#### Pointer-only code and copied code results (2026-11-14)
- **The 0x406250 gap** (M7 lesson): not the unwind maps (`ExportExceptions.py` now reports them: 373 FuncInfo tables, 549 cleanup actions, all already functions), but code **reached only through pointers**, which Ghidra never makes functions of. The recompiler now adds every 32-bit immediate and aligned data word that points into uncovered code (`function::missing_code_pointers`): 83 in Ghidra's code, 86 in all; none left. Design.md section 5.
- **Code copied into `.data`** (open question, closed): 20 routines, studied with `analyzer code-copies` (`RunReports.sh`), run as **hand-written C** (decision log). Plan, all done:
  1. ✓ Routing and safety check (`rt_copied_code`, asked first by the runtime's `rt_dispatch_external`), the 3 color-depth routines.
  2. ✓ MMX in the recompiler and the cross-fade 0x480f90.
  3.–5. ✓ The 16 span routines of the software 3D renderer (`Source/Native/src/copied_spans.c`): textured and lit, unlit with a color key, darkening, flat-shaded, translucent and additive; each with or without z test, z write and stipple pattern. One shared setup (end points ordered by x, deltas divided like `cdq; idiv`, the light accumulator whose low 11 bits count the pixels), one short loop each. All 16 callers reload `eax`/`ecx`/`edx` after the call, so those are scratch. The table holds only the real patch spots of 0x43be40, so the game bug at 0x43d506 (another routine's patcher applied to it) stops the program with a message.
  6. ✓ `fldl2e` (C runtime math, 0x4fec31); test expectations; docs.
  - **Step 1 done** (2026-11-14): `Source/Native/src/copied_code.c` has the table (routine, buffer, size, patch spots), the routing `rt_copied_code` (the Rust runtime asks it first for every call to an address that isn't recompiled code) with the safety check, and the 3 color-depth routines as C (`pixels_8bit`, `pixels_16bit`, `pixels_32bit`: per step, add a 2×2 block of packed values from two rows and turn the sums into pixels through the tables at 0x53d2e4…; arguments in `ecx`/`edx`; the caller `f_0040d150` reloads `eax`/`ecx`/`edx`, so they're scratch). **Test: `Source/Native/TestCopiedCode.sh`** (35 checks ok): the C's table equals the study; for 5 sets of patch values (unpatched, widths 64/8/640, independent row offsets) a patched exe in the output folder is translated by the recompiler as the reference (checked to contain the patched values), and the C must leave the same output memory (plus a 64-byte margin) and `esp`/`ebx`/`esi`/`edi`/`ebp` for random tables and pixels; a changed copy stops the program; a deliberate mistake (wrong table) is caught. `TestRecompiler.sh` expectations updated for the 86 pointer-found functions (47 checks ok, 19 skipped): 8,439 functions, 41 instructions not yet translated (8 MMX kinds in 0x480f90, `fldl2e` in 0x4fec31; untested forms `fldl2e`, `movq mm,mm`), native.o provides `rt_copied_code`. `TestRuntime.sh` 11 checks ok. **Steps 1–2 of 6 done**: routing, safety check, the 3 color-depth routines and the MMX cross-fade in C; MMX in the recompiler (known-answer tests); `TestCopiedCode.sh` 46, `TestRecompiler.sh` 53 (19 skipped), `TestRuntime.sh` 11 checks ok. **Next: step 3**, the first group of the 16 drawing routines. Not committed.
  - **Step 2 done** (2026-11-14): **MMX in the recompiler:** `movd` (to/from 32-bit registers and memory), `pand`, `por`, `paddw`, `pmullw`, and `psrlw`/`psllw`/`psllq` by an immediate (lane helpers in `guest.h`: 16-bit lanes wrap, shifts over 15/63 give 0); every instruction of the game translates except `fldl2e` (step 6). Tested by **known answers** (`Source/Native/tests/mmx_cases.h` + `test_mmx.c`, 16 cases worked out by hand from Intel's manual, incl. wrapping lanes, wide products, shifts of 15/16/63/64, `movd` clearing the upper half; 3 planted bugs caught) because the real-x86 harness can't run them (no Rosetta; `movd` from `eax`/`edx` doesn't fit it). **The cross-fade in C** (`cross_fade` in `copied_code.c`): cdecl, 5 arguments (destination, source, pixel count, weight A, weight B; caller `f_00481810` pops them, reloads `eax`/`ecx`/`edx`), image A at source + the patched offset (0x96000 = one 640×480 screen), per channel mask → patched shift (direction from the ModRM byte, anything but the two expected values stops the program) → multiply by the weight lane (built like the routine: `w | w << 16`) → shift → add → mask; 4 pixels per step, loaded before writing (same result in place); `emms` only if a step ran. `f_00481810` has a non-MMX fallback at 0x481904 for CPUs without MMX. **`TestCopiedCode.sh` 46 checks ok:** 5 sets of patch values for both kinds (cross-fade: unpatched, all directions flipped, edge counts 0/15/16/0xfd/0xff, different shifts per image, a near image A), 6 cases each (640, 64, 7, 3 and −8 pixels, random 32-bit weights, in place), comparing memory, registers and x87 state; 3 safety stops; 3 planted bugs caught. `TestRecompiler.sh` 53 checks ok (19 skipped), `TestRuntime.sh` 11 ok.
  - **Steps 3–6** (2026-11-14): the span test: the test program generates each set's patch values (`--span-patches`), the script writes them into the patched exe (101 spots) and checks that the reference uses them; for each of 5 sets × 16 routines: a random span, the same with the end points swapped, a zero-length span and a 640-pixel line, comparing the z-buffer, frame and pixel regions, the stipple argument on the stack and the kept registers (224 checks per set); the bug-path safety stop; 3 planted bugs caught (darkening count, stipple write-back, a translucent shift). `fldl2e` and the MMX instructions are tested by known answers (`known_answer_cases.h` + `test_known_answers.c`, 17 cases, 4 planted bugs). **`TestCopiedCode.sh` 59 checks ok; `TestRecompiler.sh` 54 ok (19 skipped): 8,439 functions, all complete, 0 instructions untranslated, every x87/MMX form tested; `TestRuntime.sh` 11 ok; `RunReports.sh` 73 ok.**

### Phase 3 — Runtime (in Rust)
- [ ] Interface between recompiled C and the Rust runtime: plain C-compatible functions (`extern "C-unwind"`) for every import and COM method; follow `Tools/Recompiler/Design.md` section 15 (Rust functions that a game exception may jump over hold nothing that needs cleanup). The runtime routes `RaiseException`, `RtlUnwind` and `RT_NESTED_HANDLER` to the C in `native.o` (as `test_exceptions.c` does)
- [x] Loader: map the exe image into the 4 GB block and resolve imports to our stubs (M7, `loader.rs`)
- [ ] KERNEL32/ADVAPI32: files (case-insensitive paths, mapped to `Game/`), heap, time, registry stored in a file. Started in M7: reading files (`Saves/` then `Game/`), a heap that never reuses blocks, time; still to do: writing to `Saves/`, a real heap, the registry
- [ ] USER32: SDL3 window, input, message loop
- [ ] DirectDraw (640×480, 16-bit): surfaces, blitting, gamma
- [ ] Direct3D 6 subset (`IDirect3D3`, devices, textures, Z-buffer, drawing) **on Metal**
- [ ] Miles quick API on Core Audio or SDL audio
- [ ] Cutscene video via FFmpeg or AVFoundation
- [ ] First boot to the main menu

### Phase 4 — Playable
- [ ] Complete the game start to finish; fix crashes; compare against a reference (Wine or a Windows PC)
- [ ] Save games stored outside `Game/`
- [ ] Mac app bundle (the setup flow itself is the Phase 6 app)

### Phase 5 — Re-implement in Rust (after the game works)
- [ ] Mechanism to swap a single recompiled function for a Rust function with the same interface, switchable for side-by-side testing against the original
- [ ] Re-implement step by step, starting where it pays off most (rendering, UI, file formats, game logic, combat); keep the game playable after every step
- [ ] Name and document functions and classes as they are understood
- [ ] Follow the rules for Rust code between generated functions (`Tools/Recompiler/Design.md` section 15): a game exception may `longjmp` over Rust functions, so those hold nothing that needs cleanup, use `extern "C-unwind"`, and never panic across C; functions between a `throw` and its `catch` (Step 14 list) are rewritten with their catcher, or follow the rule

### Phase 5b — Modding and new features
- [ ] Mod support on top of the Rust code
- [ ] Scaling, widescreen, modern controls, quality-of-life features, gameplay additions

### Phase 6 — Release (last step)
- [ ] **Setup and launcher app with a UI, written in Rust.** It walks the user through:
  - providing their own game: pick the GOG installer (extract it, as `Installer/ExtractGame.sh` does today) or an installed game folder
  - **verifying the copy**: `gorky17.exe` and the game files must match the known GOG checksums (as in `Game/Game.sha256`), otherwise the game won't start
  - running the game with our **prebuilt recompiled binaries** (no compiling on the user's Mac)
- [ ] Release packaging: the app + prebuilt binaries + runtime. Never game files or the original exe. (This app comes last, after everything else works.)
- [ ] Before release: final check of what's being distributed and how it's presented (credit the original developers, link to the GOG store page)

### Option (undecided): web version via WebAssembly
Not planned, just kept possible (noted 2026-11-13). Both halves can target WebAssembly: Rust natively (`wasm32-unknown-unknown`), the recompiled C with clang or Emscripten. Users would still provide their own game files, picked in the browser.

**Design choices that keep this open (cheap to follow now):**
- Keep the game's memory as **one 32-bit address space**. WebAssembly memory is 32-bit too, so it maps naturally.
- Keep platform code (window, input, audio, video, files, threads) behind **one runtime layer**, so a web backend can replace the macOS one.
- Don't rely on real OS threads in the core. The game calls `CreateThread`; threads on the web need special server headers.
- Implement C++ exception unwinding in our own runtime, not via OS-specific mechanisms.

---

## Phase 1 analysis plan (for review)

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

### Step 1 results (2026-11-12)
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

### Step 2 results: function and vtable export (2026-11-12)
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

### Step 3 results: creating functions at vtable and callback targets (2026-11-13)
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

### Step 4 results: what the remaining orphan code is (2026-11-13)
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

### Step 5 results: functions for startup code and exception stubs (2026-11-13)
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

### Step 6 results: what the 112 KB of undefined bytes is (2026-11-13)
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

### Step 7 results: closing out function discovery (2026-11-13)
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

### Step 8 results: independent cross-check with iced-x86 (2026-11-13)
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

### Step 9 results: C runtime and libraries (2026-11-13)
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

### Step 10 results: instruction inventory (2026-11-13)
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

### Step 11 results: API usage (2026-11-13)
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

### Step 12 results: rendering technology (2026-11-13)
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
  - **Consequences:** the Metal decision stands (decision log). The software path needs DirectDraw surfaces to draw into, but not Direct3D's drawing; that could give a first 3D picture before Metal, and a reference for comparing the Metal output.


### Step 13 results: closing the remaining gaps (2026-11-13)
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


### Step 14 results: how C++ exceptions are really used (2026-11-13)
Asked before choosing C or C++ for generated code: are exceptions real control flow, or just "catch and abort"? Script: `Tools/Analysis/Scripts/ExceptionUsage.py` (reads the exe's own exception tables: ThrowInfo for each `throw`, FuncInfo → try blocks → handlers for each `catch`); decompiled code in `Tools/Analysis/Output/Decompiled/Exceptions.c`.

- **35 throw sites:** 18 throw `Exception`, 11 throw `MeshTemplate::Exception` (all in the mesh loader FUN_0044d960), 6 are rethrows (`throw;`). No other types.
- **The game's error function** (FUN_00401ca0 and its twin FUN_00401f20, 8 + 40 calling functions): formats a message, writes it to the log, calls a reporting method on a global object, then **throws `Exception`**. So every "fatal" error is reported, then unwinds.
- **WinMain (FUN_004012a0, called from the C runtime startup at 0x4f6676) has 2 `catch(Exception)` blocks** that end the game cleanly (return 0). That is where fatal errors land, after every destructor on the way has run.
- **25 functions have try blocks, 29 catch handlers, no `catch(...)`.** **21 handlers resume** after their try block (real recovery), **8 pass the error on** (6 rethrow, 2 throw a new `Exception`). Examples of recovery:
  - FUN_00410bb0 (a named-resource cache): if creating an entry fails, frees the half-built entry and carries on.
  - FUN_0044d960 (mesh loader): `catch(MeshTemplate::Exception)` cleans up and continues.
- **Conclusion:** exceptions are real control flow, not just a crash path: execution must continue in an older function after a `catch`, skipping several call frames. Only the **25 functions with try blocks** can be continuation targets, so only they need the recompiler's resume wrapper (Design section 9).

## Phase 1 summary: go/no-go for the recompiler (2026-11-13)
**Verdict: go.** `gorky17.exe` is a good candidate for static recompilation.

**What we know:**
- **Code map:** 8,351 functions; every byte of `.text` classified.
  - 88.8% is code in functions, cross-checked by an independent decoder (99.8% identical boundaries).
  - ~5% is dead code, ~5% padding.
  - Parts: game 833 KB, libjpeg 6b 70 KB, MSVC C runtime 53 KB. All three get translated.
- **How code is reached:** direct calls, 231 vtables, 944 callbacks, a 961-entry startup table, 373 exception handler stubs, 79 resolved switch tables, shared code (jumps into the middle of functions), tail calls.
- **Instructions:** 289,583 reachable, 128 mnemonics. Almost all 386 integer code, plus x87 FPU (7.5%), a handful of MMX, a CPU check with `cpuid`. No self-modifying code in `.text` (but 20 routines are copied into `.data` and patched there: found 2026-11-14, see the open questions).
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

---

## Current status
*Updated 2026-11-14.*
- Game extracted; first exe inspection done; static recompilation chosen.
- Plan revised: capitalized folder names, our own tools in Rust, git initialized (nothing committed), working style recorded.
- Ghidra 12.2 + JDK 25 installed and verified (headless usage prints).
- Phase 1 step 1 done: 5,206 functions; 72.7% of `.text` lies inside functions; the gaps are mostly methods only reached through pointers (see Step 1 results).
- Phase 1 step 2 done: `Functions.json` + `VTables.json`. 231 vtables were found, explaining 54% of the orphan code. Callbacks and probably dead code explain more.
- Phase 1 step 3 done: created functions at 769 vtable targets and 944 callbacks. Now 6,929 functions; **86.5% of `.text` is inside functions** (was 72.7%). Backup in `Tools/Analysis/Backup/`.
- The "146 removed" scare was a counting artifact (imports included in one count). Nothing was lost.
- Phase 1 step 4 done: 81% of the remaining orphan code explained. It's startup code for **961 startup-table entries** (589+ global C++ objects) and **364 exception handler stubs**. 5.3 KB is still unexplained.
- Phase 1 step 5 done: functions for startup code and exception stubs. **8,346 functions; 88.8% of `.text` is inside functions; only 4 KB of decoded code is outside a function.**
- Phase 1 step 6 done: the 112 KB of undefined bytes is 48% padding, 49% dead code (unreachable from any known code) and 3% section tail. **Every byte of `.text` is now accounted for.**
- Phase 1 step 7 done: absorbed constructors split, the 21 unreferenced tables explained. **Function discovery done: 8,351 functions.**
- Recipe done (2026-11-13): `Tools/Analysis/Scripts/RebuildAnalysis.sh` replays steps 1–7. A test rebuild in a separate folder matched exactly (8,351 functions, 0 differences) in about 1 minute. Java scripts moved to `Tools/Analysis/Ghidra/Scripts/`; Python allowed for helpers; checksum moved to `Game/Game.sha256`.
- Game setup: placeholders in `Game/` and `Installer/`, plus `Installer/ExtractGame.sh`. Tested: a fresh extraction is identical to our `Game/`.
- Checkpoint commit `e8ca462` made (2026-11-13).
- Phase 1 step 8 done: iced cross-check, **99.8% of functions match Ghidra exactly** (see Step 8 results).
- Phase 1 step 9 done: the code is game (833 KB) + **libjpeg 6b** (70 KB) + **MSVC C runtime** (53 KB). **Decided: translate the runtime and libjpeg like game code.**
- Phase 1 steps 12–13 done: rendering is DirectDraw + **Direct3D 6** (the "Software Renderer" is Direct3D's own: **wrong, corrected 2026-11-14**, it is the game's own rasterizer); **decided: implement it on Metal**. 640×480 at 16-bit. Videos always via DirectShow/ASF. All unresolved indirect jumps explained.
- Phase 1 steps 10–11 done: instruction inventory (289,583 instructions, 128 mnemonics) and API usage (run-time loading, COM = DirectShow multimedia stream for the `.asf` cutscenes, 640×480).
- **Phase 1 is complete. Verdict: go** (see the Phase 1 summary).
- Phase 1 made fully reproducible and self-checking (`RebuildAnalysis.sh` 29 checks + `RunReports.sh` 39 checks); committed.
- Step 14 (exception usage) added before coding: exceptions are real control flow (21 of 29 handlers recover and carry on); `RunReports.sh` now has 49 checks.
- **Generated code is plain C** (2026-11-14), with `setjmp`/`longjmp` for exception continuations; rules for Rust code that may be jumped over are in Design section 15.
- **Phase 2:** design approved (`Tools/Recompiler/Design.md`). **M1 done** (2026-11-14): the recompiler translates simple functions (`mov`, `ret`) to C that clang compiles and a C test runs correctly; `TestRecompiler.sh` 5 checks ok.
- **M2 done** (2026-11-14): all integer instructions and flags translate; the whole program (8,351 functions, 28 C files, ~638,000 lines) generates in 0.5 s and compiles in ~3 s with no warnings; it needs only `mem`, `dispatch` and `rt_fatal` from outside. Flag helpers match real x86 under Rosetta; 9 game C library functions match the Mac's. `TestRecompiler.sh` 21 checks ok.
- **M3 done** (2026-11-14): no control-flow gaps left (switch tables, shared code, extra functions, dispatch table); the whole game links into a test program and passes the switch, shared-code and dispatch tests. `TestRecompiler.sh` 31 checks ok. **Next: M4**, x87 FPU, string instructions, MMX and `cpuid`.
- **M4 started** (2026-11-14): string instructions done and tested against real x86 under Rosetta and through the game's `memset`/`memcpy`/`memmove`; `TestRecompiler.sh` 39 checks ok. **Next: x87 FPU**, then MMX, `cpuid` and `xorps`.
- **x87 done** (2026-11-14): all 83 forms the game uses translate and match the real x87 under Rosetta bit for bit (9 planted bugs all caught); 16 instructions left in the whole game; `TestRecompiler.sh` 53 checks ok. **Next: MMX, `cpuid`, `xorps`** (finishes M4).
- **M4 done** (2026-11-14): **every instruction in the game translates** (8,353 of 8,353 functions); the game's own CPU detection sees a Pentium II with MMX and without SSE; `TestRecompiler.sh` 56 checks ok. **Next: M5**, the exception prototype (`setjmp`/`longjmp`, Design section 9).
- **M5 done** (2026-11-14): the exception machinery is C (user decision); one real throw/catch path (the resource cache) works end to end through the recompiled C runtime, our `RaiseException`/`RtlUnwind` and a `longjmp` back into the catching function; `RunReports.sh` 54 checks, `TestRecompiler.sh` 64 checks. **Next: M6** (instruction tests; Unicorn only after approval) or M7 (stub runtime, reach `WinMain`).
- **Folders reorganized** (2026-11-14): `Source/Native/`, `Tools/Analysis/`, `Tools/Recompiler/`; all checks rerun (64 + 29 + 54, outputs identical). **M6 dropped** (user decision: the recompiler is done; no Unicorn). **Next: M7**, a stub runtime in `Source/Runtime/` that starts the native program and reaches `WinMain`. Startup studied (`StartupPath.py`, `RunReports.sh` 59 checks): 50 Windows functions at most before `WinMain`, all KERNEL32 but one; plan proposed, waiting for review.
- **M7 done** (2026-11-14): **the game runs as a native Mac program and reaches `WinMain`** (`Build/gorky17`, Rust runtime in `Source/Runtime/`); Windows 98 stand-ins; the game reads its files read-only (`Saves/` first, then `Game/`); `TestRuntime.sh` 11 checks ok. **Phase 2 is complete.** Open: cleanup pieces from the exception tables must become functions. Rosetta was removed by the macOS update and stays removed: `TestRecompiler.sh` skips its 19 x86 comparisons (45 checks ok, 19 skipped). **Next:** Phase 3, starting with the window (`LoadCursorA` is the first missing function).
- **Pointer-only code and copied code done** (2026-11-14): the 0x406250 gap was code reached only through pointers; the recompiler now adds it (86 functions, **0 instructions untranslated**). It revealed **20 routines the game copies into `.data`, patches and runs there**; they run as hand-written C (`copied_code.c`, `copied_spans.c`) behind a safety check. Checks: `TestCopiedCode.sh` 59, `TestRecompiler.sh` 54 (19 skipped), `TestRuntime.sh` 11, `RunReports.sh` 73, all ok. **Next:** Phase 3, starting with the window (`LoadCursorA` is the first missing function).
- **Step 12 corrected** (2026-11-14): the "Software Renderer" option is the game's own rasterizer (the span routines), not Direct3D's; every other device draws with Direct3D 6, so the Metal decision stands. `SoftwareRenderer.py`, `RunReports.sh` 80 checks ok. **Next:** Phase 3, starting with the window.
