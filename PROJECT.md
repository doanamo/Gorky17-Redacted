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

## Project layout

Folders use capitalized names. File names use PascalCase (`VerifyGame.sh`, `PrintStats.java`, `Game.sha256`). `CLAUDE.md` keeps its name because Claude Code looks for exactly that file; `PROJECT.md` and the `RESULTS.md` files are all-caps too.

| Path | What | Published? |
|---|---|---|
| `Installer/` | The user's GOG installer (`setup_gorky_17_1.0_(33421).exe` + `-1.bin`) | Never |
| `Installer/ExtractGame.sh`, `Installer/PutGogInstallerHere.txt` | Extraction script; empty placeholder | Yes |
| `Game/` | Extracted game, read-only reference install | Never |
| `Game/PutGameFilesHere.txt` | Empty placeholder | Yes |
| `PROJECT.md` | This guide: plan, decisions, open questions, status | Yes |
| `Tools/Analysis/RESULTS.md`, `Tools/Recompiler/RESULTS.md`, `Source/Runtime/RESULTS.md` | What each analysis step, recompiler milestone and runtime milestone found, in detail | Yes |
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
Tools/Analysis/Scripts/RunReports.sh          # final-state reports, steps 8-14, exceptions, startup path, copied code, software renderer, thread, memory callers: 93 checks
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
Tools/Recompiler/TestRecompiler.sh            # C tests in Source/Native/tests/, coverage report, and a full BuildGame.sh run (54 checks; 19 more need Rosetta and are skipped without it)
```
Prints `ok`/`DIFF` lines like the analysis scripts; outputs go to `Build/Tests/` (its game build to `Build/Tests/Build/`). Each milestone adds its checks here.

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
| 2026-11-12 | ~~One `Analysis/` folder at the top level, no `Tools/` folder~~ → replaced 2026-11-14 (folders reorganized into `Source/` and `Tools/`) | User preference at the time: one folder for analysis |
| 2026-11-12 | File names in PascalCase (`CLAUDE.md`, `PROJECT.md` excepted) | User preference |
| 2026-11-12 | SHA-256 baseline of `Game/`, checked with `VerifyGame.sh` | Proves the read-only rule is kept |
| 2026-11-13 | Checksum moved to `Game/Game.sha256`, not committed | User decision; `VerifyGame.sh` skips that file |
| 2026-11-13 | Placeholders in `Game/` and `Installer/` + `Installer/ExtractGame.sh` (tracked) | A fresh clone shows where the user's game goes and extracts it in one step |
| 2026-11-13 | **Release prebuilt recompiled binaries** that only run with the user's own GOG game files; the launcher checks `gorky17.exe` and the files against the known GOG checksums | Much simpler for users (no compiler, no long build) and easier to support; owning the game stays a hard requirement |
| 2026-11-13 | **Translate the MSVC C runtime and libjpeg 6b like game code**; don't replace them with macOS's C library or Rust (for now) | Simplest and behaves identically; they use the game's 32-bit memory and structures; swapping hot spots can come in Phase 5 |
| 2026-11-13 | **Graphics: implement the game's Direct3D 6 subset (and DirectDraw) on Metal from the start**, no own software rasterizer → *order changed 2026-11-14: the game's own Software Renderer first, Metal after the game is playable (Phase 4b)* | The game's needs are simple; a GPU layer is not much harder and avoids writing and later replacing a rasterizer |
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
| 2026-11-14 | **Phase 3's first iteration uses the game's own Software Renderer**; Direct3D 6 on Metal moves to Phase 4b, after the game is playable | User decision after the plan review: the rasterizer already runs as C (`copied_spans.c`) and needs only DirectDraw surfaces; 640×480 on the CPU is cheap on Apple Silicon; Metal is the largest runtime item and nothing needs it until the game works. Later the software picture is the reference for the Metal output |
| 2026-11-14 | **Phase 3 gets milestones R0–R6**, each with its own check, like Phase 2's M1–M7. Added from the plan review: a deterministic mode with a "golden run", a guard that makes guest null pointers crash, a performance measurement, signing and notarization for the release | Plan review (2026-11-14): Phase 3 is the biggest phase and had the least plan; with Rosetta gone and Unicorn dropped, a wrong translation would otherwise show up as odd game behaviour with nothing to compare against |
| 2026-11-14 | **Window and input: `winit`; other jobs get purpose-built Rust crates**, not SDL3. Proposed companions (each a Cargo download: ask first): `softbuffer` to show the 640×480 software picture (*replaced by Metal, same day*), `cpal` for sound output; Phase 4b uses Metal directly on winit's window | User decision: pure Rust, fetched and built by Cargo alone, nothing to install or bundle; each crate does one job. Known cost: the game owns its main loop (`PeekMessageA` in `f_00403d00`), while winit prefers to own it. How to fit the two together and which companion crates to use are open questions |
| 2026-11-14 | **The Mac window stays a window (no full screen for now).** The game asks for full screen (borderless, screen-sized: 640×480); that happens inside the Mac window, which keeps its title bar and size. Real Mac full screen comes later | User: skip full screen for now |
| 2026-11-14 | **Video decoding: FFmpeg after all**, unmodified, linked dynamically (`libavformat` for ASF, `libavcodec` for MS-MPEG-4 v3/v1, WMA v1, MP3); for the release a minimal LGPL-only build. *Replaces the row below* | User, after weighing the LGPL: the project will be open source, probably MIT, and won't modify FFmpeg, so using it unmodified as a library is simpler than writing complicated decoders. Dynamic linking keeps the LGPL's demands small (ship its license, credit and source, keep it replaceable); a GPL build is avoided because it would put the whole program, the game's recompiled code included, under the GPL |
| 2026-11-14 | **FFmpeg's source never enters the repository.** A tracked build script (version, ffmpeg.org address, SHA-256 fixed at the first download, `configure` settings) downloads the official release tarball into `Build/Downloads/` (git-ignored), checks it, and builds the minimal LGPL-only libraries into `Build/FFmpeg/`; `BuildGame.sh` calls it. **At release we only link to the exact upstream tarball**, with our build script (public in our repository) as the record of the settings; no copy of the source is attached | User: no FFmpeg source in git, and only a link at release, since we configure FFmpeg but don't modify it. The LGPL asks for the source whenever compiled FFmpeg is handed out, modified or not; FFmpeg is "LGPL 2.1 or later", and version 3's terms allow the source to be on someone else's server (here ffmpeg.org) as long as it stays available there. ffmpeg.org keeps its old releases; recheck the link before each release |
| 2026-11-14 | **The runtime calls FFmpeg from its own Rust code**, through FFI declarations of the few FFmpeg functions and struct fields it uses; no C glue file and no `ffmpeg-next` crate | User: the runtime is Rust, so the code that drives FFmpeg is ours and in Rust. The care needed: FFmpeg's struct layouts change between major versions, so the Rust declarations must match the headers of the FFmpeg we build (how they're made and checked: open question) |
| 2026-11-14 | **Game functions get names** in `Tools/Analysis/FunctionNames.txt` (address, name, sure/guess, purpose) as soon as we know or can guess what they do; we write `name` (`f_address`) everywhere. The recompiled C keeps the address names for now | User: a bare address says nothing; names make the reports readable and are the start of the rewrite. A list, not renamed C: the generated code, the dispatch table and the hooks stay keyed by address, so nothing breaks; the recompiler or the runtime's trace can read the list later |
| 2026-11-14 | **Bindings are generated by our tool `Tools/Bindings` and committed.** It uses `bindgen` (0.73.2, run on the command line tools' libclang) to write `Source/Runtime/src/ffmpeg_bindings.rs` from the headers of the FFmpeg we build: only the functions, structs and constants the runtime uses (an allowlist), no comments copied. Run again only when FFmpeg's version changes; it will make other bindings too when needed. The runtime checks at start-up that each loaded library is compatible with the bindings by FFmpeg's ABI rule: same major version, at least the same minor.micro (user: the libraries must stay replaceable, as the LGPL wants; FFmpeg keeps its ABI within a major version) | User: bindgen only to make the interface, so building the game never needs it (no download, no libclang, `--offline` stays). A separate tool, not a dev-dependency of the runtime, keeps bindgen out of the runtime's `Cargo.lock`. The file holds declarations only (struct layouts, signatures, constants), interface details the LGPL (section 5) allows using, so it isn't FFmpeg source |
| 2026-11-14 | **The project will be open source, probably under MIT** (our code only: the game's code, content and trademark aren't ours). Code copied from others keeps its own license and credit; LGPL code is only ever used as an unmodified, dynamically linked library | User |
| 2026-11-14 | **Video decoding: our own decoders in Rust** *(replaced the same day by FFmpeg, row above)* for ASF, MS-MPEG-4 v3 (and v1) video and WMA v1 sound; **MP3 (one file) through a dedicated, established library** (`symphonia-bundle-mp3`, about 20 million downloads, or `nanomp3`; a download, ask first). Not FFmpeg | User: FFmpeg is too big; our own unless it's hard, or a dedicated library where the format has one. Checked on crates.io (2026-11-14): the only pure-Rust decoders for these codecs are `oxideav-msmpeg4` (0.0.11, created April 2026, about 2,000 downloads, 17,500 lines) and `oxideav-wma` (0.0.5, May 2026, 37,000 lines, also WMA Pro and Lossless), both too new to rely on; `wmvkit` (ASF, 1 version) pulls in the `windows` crate. Judged not too hard: ASF is a simple container; MS-MPEG-4 v3 is H.263-style (8×8 inverse DCT, half-pel motion compensation, AC/DC prediction, no B-frames); WMA v1 is an MDCT codec. The hard part is the large Huffman (VLC) tables, which must be exact |
| 2026-11-14 | **Videos are needed before the main menu works**, not skipped: the main menu plays a video in the background (user). R3's "cutscenes skipped" is dropped; the video player (R5) comes before or with R3. How to decode is an open question | User. The exe has one DirectShow player (`f_00436ae0`), so the videos all take one road; which caller plays the menu's video shows when the run gets there |
| 2026-11-14 | **No sound until R4:** our `AIL_quick_startup` (Miles Sound System) fails, so the game logs "Miles initialization failure", clears its sound flag 0x54c47c and loads no sounds; the other 7 Miles functions get no stand-in, so a call to one would stop the run with its name. R4 brings real sound (checklist) | User: get to the first picture first, with sound planned down the line. Safe because the game's own code handles the failure: it loads sounds only with the flag set, and every other Miles call needs a handle only loading gives (RunReports checks) |
| 2026-11-14 | **The driver dialog is answered automatically:** `DialogBoxParamA` runs the game's own dialog procedure without showing a window, selects "Software Renderer" by name and presses OK, so the game saves `rmode` itself. Same in deterministic mode. A real choice of device and options comes with the launcher (Phase 6) | User: no dialog while getting the game running; the user-facing choices belong in the launcher, built at the very end when the user experience is the concern |
| 2026-11-14 | **The software picture goes to the screen through Metal**, not `softbuffer`: the game's 16-bit frame is copied into a Metal texture (format B5G6R5, read directly by Apple GPUs) and drawn across the window by a small shader (scaling, 4:3 with black bars), on the main thread in winit's `RedrawRequested`. Crates `objc2-metal` and `objc2-quartz-core` 0.2.2: the generation winit 0.30 uses (`objc2` 0.5), already in the local Cargo cache, so no download and no second copy of the bindings. The shader is compiled from source at start (the Command Line Tools have no offline `metal` compiler) | User: shared code with Phase 4b (same device, queue and window layer), GPU scaling instead of CPU scaling and colour conversion. Cost: about 200–300 lines of our own, partly `unsafe`, code. Frame hashes are taken from the frame in memory, before Metal. `softbuffer` stays the fallback |
| 2026-11-15 | **Input as Windows messages, scripted by frame for tests.** The Mac's mouse and keys become the messages Windows would post (`input.rs`, `keys.rs`): PC scan codes by key position, `MK_` flags, double-clicks, Alt as `WM_SYSKEY*`, `WM_CHAR` from `TranslateMessage`. Deterministic runs ignore the Mac's input and play a script (`--input`) whose actions belong to flipped frames; the **golden run** (`Source/Runtime/GoldenRun.txt`) uses the menu and `TestRuntime.sh` checks its pictures | The game reads input only from window messages (`input_message_handler`, `f_00404110`) and indexes its key table by scan code. Frames, not times, because a frame is what both a deterministic and a real run can count |
| 2026-11-15 | **`Flip` waits for the screen's next refresh, 60 a second** (`clock.rs`, `wait_for_refresh`): really in real time, by moving the virtual clock in deterministic mode. Refreshes fall on multiples of 1/60 s since the start | The game flips with `DDFLIP_WAIT`, so on Windows it draws at most one frame per refresh; its display mode reports 60 Hz. Without it the deterministic menu ran at about 320 virtual frames a second (two clicks 150 frames apart became a double-click, the background's animation crawled) and real-time runs used the whole CPU. The tests' picture hashes after the videos were fixed again; the videos' are unchanged |
| 2026-11-15 | **Game threads run one at a time** (`threads.rs`), replacing "Threads: like Windows" (2026-11-14). Each game thread has its own host thread, `Cpu`, guest stack and data block, but only one runs; the turn changes inside Windows functions: at `Sleep`, or at any Windows call once another thread is due and the current one has had a 20 ms slice. Same rule in real and deterministic runs | The 20 ms slice answers why this was set aside (the main thread never sleeps while loading): it switches at the loader's Windows calls. No lock for the runtime's state, no arm64 memory-order risk, deterministic for free. Built when the game first called `CreateThread`; the user: "If it works its good." The original's freeze (known bug 1) stays possible |
| 2026-11-15 | **Sound: Miles' quick API on our own mixer, played through `cpal` 0.18** (`miles.rs`, `audio.rs`), replacing "No sound until R4". Sounds are decoded at load (MP3 through FFmpeg, WAV by hand) to 44.1 kHz stereo; what the game sees (`AIL_quick_status`: 1 done, 2 loaded, 3 playing) follows the clock, so deterministic runs stay repeatable and open no device; `--save-sound` records the mix | User chose `cpal` over calling Core Audio directly (it brings about 9 crates and a second `objc2`). The game's own code fixes Miles' status numbers. Recording lets deterministic runs' sound be checked and listened to remotely |
| 2026-11-15 | **Code the game generates at run time runs as hand-written C too**, as decided for copied code (2026-11-14, option B): `pixel_converter_generate` (`f_0043fae0`) writes a pixel-format converter from byte templates into a buffer (often on the stack); `generated_code.c` reads the converter's parameters back from the bytes, checking every template byte (a mismatch stops the program), and runs the same loop | The same problem as copied code, so the same answer; found when the battle's JPEG loading picture crashed. Reading the bytes (not hooking the generator) works for all 7 callers and checks what the game really wrote. Tested against the game's own generator, translated by the recompiler (2000 random formats) |
| 2026-11-15 | **Phase 3 is done: the game is playable.** All milestones R0–R6 reached; the user played the first battle to the end in the real window, with correct game speed and good sound. Moved to Phase 4: the registry volumes, extending the golden run, deterministic mode's rest, the speed measurement, the Rosetta answer file | User decision. Nothing left blocks play: the golden run, new-game and battle runs cover the tests for now; deterministic runs already match where tests compare them. The frame rate is capped at 60 by `Flip`'s refresh wait (2026-11-15), which keeps the game's speed right; uncapping is in `TODO.md` |
| 2026-11-15 | **Any window size and full screen, the picture kept at 640×480 and 4:3** (`display.rs`, `window.rs`): the window is resizable; the picture is drawn as large as fits, centred, black bars around it; **sharp bilinear** scaling (whole-number blow-up, only the leftover smoothed at pixel edges); full screen with the green button, Ctrl+Cmd+F or `--fullscreen`; mouse positions mapped back through the same rectangle | User's TODO item. Plain nearest scaling makes uneven pixels at in-between sizes (a 16:10 display full screen is 3.75×), plain linear blurs; sharp bilinear is exact at whole-number sizes and even in between. Ctrl+Cmd+F is the Mac's own full-screen key; Windows had no Cmd key, so the game never needs it |
| 2026-11-15 | **Replacement hooks** (first design of "hooks instead of a function", 2026-11-14): `Source/Native/hooks.txt` lists game functions with a kind, `entry` (`rt_entered`, as before) or `replace`: the recompiler starts the function with `if (rt_replaced(c, address)) return;`, and the runtime (`main.rs`, `rt_replaced`) either does the function's work, returning as it would, or answers 0 and the original runs. First use: `draw_sprite_frame` (`f_0041b920`), for the cursor (`cursor.rs`) | User: hooks are the way to change the game's code for now; a native rewrite may come later. The check at the start lets our code decide per call (here: only the cursor's sprite set), keeps the original intact behind it and needs nothing from the generated C but one line, regenerated with everything else |
| 2026-11-15 | **The Mac's own cursor shows the game's cursor** (`cursor.rs`, `window.rs`): `draw_sprite_frame`'s cursor frames are not drawn but sent to the window at each change, as an `NSCursor` scaled like the picture and sized in points; hidden when the game draws none; the game's own cursor stays in deterministic and background runs and with `--software-cursor` | User: the game's cursor lags at 60 frames a second. Taking every frame the game draws over the mouse keeps all cursor kinds without knowing them. Our own NSCursor rather than winit's custom cursor, which would be blurred and twice too large on Retina. Checked against the game's own drawing pixel by pixel |
| 2026-11-14 | **Window: the winit way.** winit's event loop (`run_app`) owns the main thread; the game runs on its own "game" thread from the start. Window requests go to the main thread over winit's `EventLoopProxy` (creating waits for the answer); window events go into a queue `PeekMessageA` reads; game code never runs inside a winit callback. The game's screen is 640×480; the Mac window has a title bar around it | User: follow winit's guidelines (it advises against `pump_app_events` on macOS). Keeps Design section 15 simple and the game's own loop unchanged |
| 2026-11-14 | **Deterministic clock: Rust, 1 ms per reading.** All of the game's clocks are Windows functions (no `rdtsc` in the game), so `clock.rs` serves them all; with `--deterministic` time starts at 2000-01-01 and moves 1 ms after each reading and by n ms for `Sleep(n)`. Built ahead of the rest of deterministic mode; input and frame hashes follow with R1 and R2 | User: build the clock first, in Rust (no C needed). Moving on each reading keeps wait loops from hanging and makes time depend only on what the game did |
| 2026-11-14 | **Writing: copy on write, folders made as needed, originals never deleted.** An original from `Game/` opened for writing is copied to `Saves/` and the copy changes; a new file gets any missing folders in `Saves/`; `DeleteFileA` on an original is refused | Follows from `Game/` being read-only. The game expects a `SaveGame` folder the installer would have made; GOG's files have none. Only a developer tool deletes files, so no "deleted" markers |
| 2026-11-14 | **The registry is a `.reg` text file in `Saves/`** (`Saves/Registry.reg`, Windows' REGEDIT4 format), starting with what GOG's installer writes (`src` = `dst` = `C:\GORKY17`); written when the game closes a key it changed | One place for everything the game produces (decision of the same day on `Saves/`); a format anyone can read and edit, no new crate. The installer's values are needed: without `src` the game stops with "Game not installed!" |
| 2026-11-14 | **Threads: like Windows.** The loading-screen thread (shown between scene changes and before combat) runs as a real second thread, at the same time as the main thread. Reconsidered in the Phase 5 rewrite | User decision after the thread study: keep the game's own model now, judge it when the code is rewritten. Accepted cost: the original's rare freeze in `f_0041cc00` stays possible. Needed: each thread gets its own `Cpu`, data block (`fs:[0]`) and guest stack (the exception C is already per thread); the Rust runtime's state needs a lock; window work stays on the main thread (the thread's picture is handed over); deterministic mode needs its own rule (open question) |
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
- [x] ~~Window, input and sound library~~ **winit and purpose-built crates** (decision log, 2026-11-14).
- [x] **Miles Sound System until R4:** **decided, "no sound"** (decision log, 2026-11-14): `AIL_quick_startup` fails and the game runs silently on its own path; sound is planned in R4 (checklist).
- [x] **How do we decode the videos?** **Decided: FFmpeg's libraries, unmodified and linked dynamically** (decision log, 2026-11-14; replaces the same day's "our own decoders").
- [x] **How does the runtime call FFmpeg?** **Decided: from our own Rust code**, no C glue, no `ffmpeg-next` (decision log, 2026-11-14).
- [x] **How are the Rust declarations of FFmpeg made?** **Decided: generated by `Tools/Bindings` (bindgen) and committed** (decision log, 2026-11-14).
- [ ] **Which crates beside winit?** **Picture: decided, Metal** (decision log, 2026-11-14), not `softbuffer` or `pixels`. Sound: **decided, `cpal` 0.18** (decision log, 2026-11-15).
- [x] **How does winit fit the game's own message loop?** **Decided: the winit way** (decision log, 2026-11-14): winit's event loop owns the main thread, the game runs on its own thread; window events go into a queue that `PeekMessageA` reads, and game code never runs inside a winit callback.
- [x] **How the game's one thread runs** (found in the plan review, 2026-11-14). **Decided: like Windows, a real second thread** (decision log, 2026-11-14). It is the loading screen between scene changes and before combat (confirmed by the user). `f_00410ef0` (called from `f_0041f090` and 0x41fe1b) creates it; `f_00410f50` is its body: while a flag is set and the game's window is in front (`GetForegroundWindow`), it calls `f_004080c0`, `f_0040be30`, `f_0041b920`, `f_004081c0` and sleeps; it ends with `ExitThread`. The main thread stops it and waits in `f_004110a0` (`Sleep` loop). They coordinate through plain bytes at 0x54c78b–0x54c794. It looks like a loading-screen animation (inferred from the call pattern, not confirmed). Why it matters:
  - a second thread would draw, while macOS wants window work on the main thread;
  - the runtime's state (`static mut STATE`) is single-thread only;
  - two real threads sharing plain variables is fragile in optimized C on arm64 (the compiler may keep a value in a register; arm64 orders memory writes more loosely than x86).
  - **Studied 2026-11-14** (`ThreadStudy.py`, details in `Source/Runtime/RESULTS.md`): no synchronization functions at all; `Sleep` is called only by the three thread functions; the main thread pauses the animation around its loading work. **The original game can hang:** `f_0041cc00` reads the busy byte once and then loops forever if a frame is half drawn.
  - Considered and set aside for now: one thread at a time, switching at `Sleep` plus a 20 ms rule (the main thread never calls `Sleep` while loading, so `Sleep` alone would never run the thread); never running the thread.
- [x] How does the game choose its graphics device? **Answered (2026-11-14, `Source/Runtime/RESULTS.md`, R2):** both. `WinMain` always shows the game's own driver dialog (template 0x65, procedure `f_00401730`); `rmode` in the registry only preselects, and OK saves the choice there (full screen on). "Software Renderer" is the first list entry, a copy of a 640×480 software device that can draw in a window; with no such device the game stops. **Decided: the runtime answers the dialog itself** (decision log, 2026-11-14).
- [x] ~~**Deterministic mode with a real second thread:**~~ **Settled 2026-11-15:** threads run one at a time in every mode (decision log), so deterministic runs switch at fixed calls. when the loading screen draws its frames depends on timing, so frame hashes would differ between runs. Option: in deterministic mode only, run the thread one step at a time at fixed points (or not at all). Decide with the deterministic mode (R0).
- [x] ~~Does the main menu play a video in the background?~~ **No** (2026-11-15): the menu draws a still picture with a moving lens flare, its code calls no video player, and no video played in 59,000 menu frames (`Source/Runtime/RESULTS.md`, "The main menu"). The user doesn't recall it being a real video (perhaps a picture with an animated effect). The decision log's 2026-11-14 reason for doing videos first stands corrected; the videos were needed anyway (start-up, cutscenes).
- [x] ~~Should `Flip` wait for the screen's refresh?~~ **Yes, done 2026-11-15** (decision log): it waits for the next of 60 refreshes a second, virtually in deterministic mode; the menu now runs at 60 frames a second (it ran at about 320 virtual ones before, and in real time as fast as the CPU allowed).
- [ ] **Reference for comparing behaviour:** Wine or a Windows PC, and when? Until then the golden run (R3) only protects against *changes*, not against mistakes that were there from the start.
- [ ] **Which exe versions do the prebuilt binaries support?** They match one `gorky17.exe` by checksum (GOG, English). The other-language GOG downloads may have a different exe; each would need its own analysis and build.
- [ ] **Prebuilt binaries vs. "the game's code in another form":** we never commit generated C for that reason, and a compiled binary is the same thing one step further. Decide before Phase 6 shapes the launcher. The fallback, building on the user's Mac, needs clang there and `Functions.json`, which today comes from Ghidra.

## Known bugs in the original game
Bugs found in `gorky17.exe` itself, not in our port. **For now the port keeps the original behaviour** (or stops with a clear message where reproducing it makes no sense). They get fixed much later, once the game runs the way we want natively on macOS (Phase 5b). Add every new find here, with where it is and how we found it.

| # | Where | What goes wrong | Found | How the port handles it now |
|---|---|---|---|---|
| 1 | `f_0041cc00`, the jump at 0x41cc09 | **Possible freeze during loading.** Before pausing the loading screen, the main thread checks the thread's "busy drawing" byte (0x54c78c), but reads it only once: if it is set, it jumps to itself forever (the compiler turned `while (busy) {}` on a plain variable into an endless loop). The game hangs if it gets there while a loading-screen frame is half drawn: rare, since a frame is short | 2026-11-14, thread study (`ThreadStudy.py`, `Source/Runtime/RESULTS.md`) | Kept: the thread runs like on Windows (decision log), so the freeze stays possible |
| 2 | 0x43d506 (copied code) | **Wrong routine patched.** The game applies the patcher of the 0x43bd00 routine (`f_0043d880`) to the copy of 0x43be40 and then runs it (`f_0043a550`). Four patches land on opcodes, which would corrupt that copy on Windows. Probably on a path that never runs (unconfirmed) | 2026-11-14, copied-code study (`analyzer code-copies`) | Stops with a fatal message if it ever runs (`rt_copied_code` checks the copy's unpatched bytes) |
| 3 | `f_00410ef0` | **Thread handle leaked** (minor). The handle `CreateThread` returns is thrown away and never closed: one handle lost per loading screen. Harmless in practice | 2026-11-14, thread study | Kept (our `CreateThread` will hand out handles that cost nothing) |

---

## Roadmap checklist

### Phase 0 — Setup
- [x] Extract the GOG installer to `Game/`
- [x] First look at the exe: sections, imports, compiler
- [x] Project guide (this file)
- [x] `git init` + `.gitignore` (no commits by Claude)
- [x] SHA-256 baseline of `Game/` + `Tools/Analysis/Scripts/VerifyGame.sh`
- [x] Cargo project for the Rust analyzer: `Tools/Analysis/Analyzer/` (Step 8)
- [x] Split this file (2026-11-14): the Phase 1 step results moved to `Tools/Analysis/RESULTS.md`, the Phase 2 milestone results to `Tools/Recompiler/RESULTS.md`

### Phase 1 — Static analysis *(done 2026-11-13; see the Phase 1 summary)*
**Results of every step ("Step N" in this file refers to them): `Tools/Analysis/RESULTS.md`.**
- [x] Install the analysis tools: Ghidra 12.2 + JDK 25; the headless analyzer runs
- [x] Headless Ghidra import + auto-analysis of `gorky17.exe` (Step 1)
- [x] Export the function list (`Functions.json`) and vtable candidates (`VTables.json`) to `Tools/Analysis/Output/` (Step 2)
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
- [x] Decisions: **plain C** (revised 2026-11-14), x87 as `double`, ~~instruction tests against Unicorn~~ (dropped with M6), continuations via `setjmp`/`longjmp`
- [x] M1: skeleton, simple functions emitted, compiled and run (2026-11-14; see M1 results)
- [x] M2: all integer instructions + flags; every function emitted (2026-11-14; see M2 results)
- [x] M3: control flow: switch tables, shared code, calls into the middle of functions, the dispatch table (2026-11-14; see M3 results)
- [x] M4: x87 FPU, MMX, string instructions, `cpuid` (2026-11-14; see M4 results)
- [x] M5: exception prototype (one `throw`/`catch` end to end) (2026-11-14; see M5 results)
- [x] ~~M6: instruction tests for all 128 mnemonics against Unicorn~~ **dropped** (2026-11-14): covered by the Rosetta tests of M2–M5; running the game finds the rest (decision log)
- [x] M7: link with a stub runtime; the program reaches `WinMain` (2026-11-14; see M7 results)
- [x] After M7: pointer-only code (86 functions added) and the 20 copied routines as hand-written C (2026-11-14)

**Results of every milestone: `Tools/Recompiler/RESULTS.md`.**


### Phase 3 — Runtime (in Rust) *(plan revised 2026-11-14: software renderer first; done 2026-11-15: the game is playable, the user finished the first battle; the items left open moved to Phase 4, see the decision log)*
**First iteration: the game draws everything itself.** The runtime makes the game pick its "Software Renderer" device, so triangles go through the game's own span routines (already C, `copied_spans.c`) into DirectDraw surfaces. DirectDraw is then just memory surfaces shown in a window. Direct3D gets only stand-ins for what setup calls (`QueryInterface(IDirect3D3)`, `EnumDevices`, `FindDevice`, `EnumZBufferFormats`; logging shows the rest). Direct3D 6 on Metal is Phase 4b.

Milestones, in order; each is done when its check is in `TestRuntime.sh`:
- [x] Loader: map the exe image into the 4 GB block and resolve imports to our stubs (M7, `loader.rs`)
- [x] **R0 Foundations** (no picture yet)
  - [x] Interface between recompiled C and the Rust runtime: plain C-compatible functions (`extern "C-unwind"`) for every import and COM method; follow `Tools/Recompiler/Design.md` section 15. The runtime routes `RaiseException`, `RtlUnwind` and `RT_NESTED_HANDLER` to the C in `native.o` (done in M7); COM vtables in guest memory with placeholder addresses
  - [x] **Guest null pointers crash** (2026-11-14): guest addresses 0x0–0xffff are inaccessible, as on Windows; a touch there stops the program with the guest address, read or write, and the function (`Source/Native/src/memory_guard.c`; details in `Source/Runtime/RESULTS.md`)
  - [x] A real heap (2026-11-14): `heap.rs`, freed blocks reused, best fit with merging, bookkeeping outside guest memory, overruns reported (details in `Source/Runtime/RESULTS.md`)
  - [x] `VirtualAlloc`/`VirtualFree` and file views (2026-11-14): regions reused, uncommitted memory always zero, RAM given back to macOS (`virtual_memory.rs`)
  - [x] **The registry** (2026-11-14): `registry.rs`, kept in `Saves/Registry.reg` (Windows' `.reg` text format); starts with what GOG's installer writes (`src`, the install folder, without which the game stops); details in `Source/Runtime/RESULTS.md`
  - [x] **Writing files to `Saves/`** (2026-11-14): new files and their folders are created in `Saves/`, originals are copied there before they change, `Game/` is never touched; `FindFirstFileA` reports file times (the newest save is picked by them); details in `Source/Runtime/RESULTS.md`
  - [x] **Thread model** decided (2026-11-14): a real second thread, like Windows. Built when the game first calls `CreateThread` (loading, R3), so it can be tested on the real thing
  - [x] **Deterministic clock** (2026-11-14): `clock.rs` holds every clock the game reads; `--deterministic` gives a virtual clock (starts 2000-01-01, 1 ms per reading, `Sleep` advances it); two runs to `WinMain` print the same log (details in `Source/Runtime/RESULTS.md`)
  - [ ] *(moved to Phase 4)* **Deterministic mode, the rest:** ~~input from a script~~ (done 2026-11-15: `--input`, by frame), ~~a hash of every shown frame in the log~~ (done with R2: `frame N` and `screen N` lines), ~~the loading-screen thread~~ (done 2026-11-15: one thread at a time, `threads.rs`). Two runs must print the same log
  - [ ] *(moved to Phase 4)* Optional, needs Rosetta reinstalled once (ask first): save the real-x86 results of the flag, string and x87 tests as a committed answer file, so the 19 skipped checks run again without Rosetta. The answers are facts about the CPU, not game data
- [x] **R1 Window** (2026-11-14): `winit` 0.30; its event loop owns the main thread, the game runs on its own thread (`window.rs`); USER32 window class, window, messages, cursor (`user32.rs`). A 640×480 window opens and the first missing function is `DDRAW.DLL!DirectDrawEnumerateA` (details in `Source/Runtime/RESULTS.md`). Not yet exercised: the message loop itself (the run stops before it)
- [x] **R2 DirectDraw, first picture:** how the game picks its device (open question); device and mode enumeration; surfaces as memory (16-bit), lock, blit, flip, shown in the window through Metal; gamma can wait. **Every method call is logged**, which answers the open question about the DirectDraw/Direct3D methods used. Done when the first frame appears and its hash is checked
- [x] **R3 Main menu:** *(2026-11-15: the menu is reached and drawn, mouse and keyboard work, the golden run plays it: `Source/Runtime/RESULTS.md`, "The main menu" and "Mouse and keyboard"; the loading thread runs one at a time with the main thread, `threads.rs`, "New game")* mouse and keyboard (`GetAsyncKeyState`, `GetCursorPos`, messages), the thread, **the menu's background video** (needs R5's player first; decision log 2026-11-14). Done when a scripted run reaches the main menu: the **golden run**, its frame hashes checked by the test from then on
- [x] **R4 Sound** *(2026-11-15: Miles' 8 functions answered, WAV and MP3 decoded, mixed and played through `cpal`; the dialogue waits for its speech; `--save-sound` records deterministic runs: `Source/Runtime/RESULTS.md`, "Sound"; the videos' sound too, lined up with their pictures: "The videos' sound"; left: the registry volumes, listening on the Mac)*: replace the stand-in with real sound behind the same 8 Miles "quick" functions:
  - `AIL_quick_startup` (digital, no MIDI, 44.1 kHz, 16-bit, stereo; called again after each video), `AIL_quick_shutdown`; `AIL_quick_load_mem` (a sound file in memory → a handle), `AIL_quick_unload`; `AIL_quick_play` (loop count), `AIL_quick_halt`, `AIL_quick_set_volume` (volume and pan, 0–127), `AIL_quick_status` (the game waits for 3)
  - find which formats the game hands to `AIL_quick_load_mem` (WAV likely; the registry option `mp3` suggests MP3 music) and decode them in Rust
  - mix in Rust; output through `cpal` (Core Audio) on its own audio thread (crate download: ask first)
  - deterministic mode: no audio device; playing positions and `AIL_quick_status` follow the virtual clock, so a run stays repeatable
  - *(moved to Phase 4)* the volumes the game keeps in the registry (`mvolume`, `cvolume`, `vvolume`, `sound`)
  - video sound is separate (DirectShow, with the videos)
  - done when the log says "Miles initialization successful", the first sounds play, and two deterministic runs still match
- [x] **R5 Video** *(needed for the main menu, so before or with R3)*: the 15 `.asf` files (`Tools/Analysis/Scripts/AsfInfo.py`): 14 are **MS-MPEG-4 v3 video (`MP43`) with WMA v1 sound**, one (`incubus.asf`) MS-MPEG-4 v1 (`MPG4`) with MP3 sound; 640×180 (13), 640×320, 480×256; sound 44.1 kHz stereo. macOS can't decode these (AVFoundation has no ASF/WMV), so FFmpeg's libraries decode them (decided).
  - The game's side: DirectShow's multimedia stream (`CoCreateInstance` in `f_00436940`, then `IAMMultiMediaStream`, `IDirectDrawMediaStream`, a stream sample on a DirectDraw surface); the player `f_00436ae0` locks that surface each frame and copies it into its picture itself. So our part is the DirectShow subset plus decoding into the surface; it needs DirectDraw surfaces first (R2)
  - video sound plays while Miles is shut down (the player stops Miles before a video and restarts it after); without sound (until R4) the video plays silently
  - **Decoding: FFmpeg's libraries, unmodified** (decision log, 2026-11-14): `libavformat` (ASF) and `libavcodec` (MS-MPEG-4 v3 and v1, WMA v1, MP3), **linked dynamically**, so the LGPL only asks us to ship its license, credit, its source (or an offer) and keep it replaceable. For the release, a **minimal LGPL-only build** of FFmpeg (only the ASF reader and these four decoders), not a general one: a GPL build (Homebrew's, for example) would put the whole program under the GPL, the game's recompiled code included. **Built** by `BuildFFmpeg.sh` from FFmpeg 9.0.2 (`Source/Runtime/RESULTS.md`, "FFmpeg, built from the official release"). Rust calls it directly through generated, committed bindings (`Tools/Bindings`); linked, version-checked at start-up
  - **Checks:** decoded frames saved as images and looked at, their hashes fixed in the tests once right, the frame count and timing matched to the file's duration
- [x] **R6 Into the game:** new game, the first location and the first battle with the software 3D path; extend the golden run. **Measure speed here** (frame time in the menu and in battle); only if it's too slow do the recompiler's speed items (registers in locals) come up

### Phase 4 — Playable
- [ ] Complete the game start to finish; fix crashes
- [ ] From Phase 3 (decision log, 2026-11-15): the registry volumes (`mvolume`, `cvolume`, `vvolume`, `sound`); extend the golden run into the game; deterministic mode's rest (two complete runs print the same log); a speed measurement (frame time in the menu and in battle); optional: the Rosetta answer file
- [ ] The user's list of fixes and ideas in `TODO.md` (cursor during videos and outside the window, window resizing, uncapped rendering, skipping videos, a longer loading spinner)
- [ ] Compare against a reference (Wine or a Windows PC; open question)
- [ ] Saving and loading (in `Saves/`), settings kept between runs
- [ ] Mac app bundle (the setup flow itself is the Phase 6 app)

### Phase 4b — Direct3D 6 on Metal (after the game is playable)
- [ ] Log what the Direct3D path calls: pick a Direct3D device with drawing stand-ins that only record (`DrawPrimitive`, `DrawIndexedPrimitive`, render states, textures)
- [ ] Implement that subset (`IDirect3D3`, device, textures, Z-buffer, drawing) on Metal; DirectDraw surfaces become textures
- [ ] Compare with the Software Renderer's picture for the same scripted run
- [ ] Answer the open questions on `f_0040d810`/`f_0043e100` and `renderapi\3df.cpp`

### Phase 5 — Re-implement in Rust (after the game works)
- [ ] Mechanism to swap a single recompiled function for a Rust function with the same interface, switchable for side-by-side testing against the original
- [ ] Re-implement step by step, starting where it pays off most (rendering, UI, file formats, game logic, combat); keep the game playable after every step
- [ ] Name and document functions and classes as they are understood
- [ ] **End state: pure 64-bit.** Rewritten modules keep their data as normal 64-bit Rust data; at the border with recompiled code they hand out 32-bit guest addresses or handles. Leaf systems first (rendering, sound, file formats), the core game data last. When the last recompiled function is gone, the 4 GB guest block goes too (user goal, 2026-11-14). Check on the way: does the game write raw pointers into save files (old saves must still load)?
- [ ] Follow the rules for Rust code between generated functions (`Tools/Recompiler/Design.md` section 15): a game exception may `longjmp` over Rust functions, so those hold nothing that needs cleanup, use `extern "C-unwind"`, and never panic across C; functions between a `throw` and its `catch` (Step 14 list) are rewritten with their catcher, or follow the rule

### Phase 5b — Modding and new features
- [ ] Mod support on top of the Rust code
- [ ] Scaling, widescreen, modern controls, quality-of-life features, gameplay additions
- [ ] Fix the known bugs of the original game (section "Known bugs in the original game"), each switchable so the original behaviour can still be compared

### Phase 6 — Release (last step)
- [ ] **Setup and launcher app with a UI, written in Rust.** It walks the user through:
  - providing their own game: pick the GOG installer (extract it, as `Installer/ExtractGame.sh` does today) or an installed game folder
  - **verifying the copy**: `gorky17.exe` and the game files must match the known GOG checksums (as in `Game/Game.sha256`), otherwise the game won't start
  - running the game with our **prebuilt recompiled binaries** (no compiling on the user's Mac)
  - **the game's start-up choices**: graphics device and options (today the runtime answers the game's driver dialog itself and picks "Software Renderer", decision log 2026-11-14)
- [ ] Release packaging: the app + prebuilt binaries + runtime. Never game files or the original exe. (This app comes last, after everything else works.)
- [ ] **FFmpeg at release:** ship its license and credit with the app, link to the exact upstream tarball (check it's still there) and to our build script; the libraries stay dynamic and replaceable (decision log, 2026-11-14)
- [ ] Before release: final check of what's being distributed and how it's presented (credit the original developers, link to the GOG store page)
- [ ] Signing and notarization (Apple Developer ID), or macOS refuses to open a downloaded app. Apple Silicon only
- [ ] Settle the two release questions first (open questions): which exe versions are supported, and prebuilt binaries vs. building on the user's Mac

### Option (undecided): web version via WebAssembly
Not planned, just kept possible (noted 2026-11-13). Both halves can target WebAssembly: Rust natively (`wasm32-unknown-unknown`), the recompiled C with clang or Emscripten. Users would still provide their own game files, picked in the browser.

**Design choices that keep this open (cheap to follow now):**
- Keep the game's memory as **one 32-bit address space**. WebAssembly memory is 32-bit too, so it maps naturally.
- Keep platform code (window, input, audio, video, files, threads) behind **one runtime layer**, so a web backend can replace the macOS one.
- Don't rely on real OS threads in the core. The game calls `CreateThread`; threads on the web need special server headers.
- Implement C++ exception unwinding in our own runtime, not via OS-specific mechanisms.

---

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
*Updated 2026-11-15.*
- **Done:** Phase 0 (setup), Phase 1 (analysis; verdict: go), Phase 2 (recompiler: M1–M5 and M7; M6 dropped), pointer-only code and copied code, the Step 12 correction, Phase 3 (runtime: R0–R6, the game is playable).
- **Where the game is:** 8,439 functions, every instruction translates. `Build/gorky17` is a native Mac program that **plays the game**: start-up videos with sound, the main menu, a new game with its cutscene, the first location's dialogue, saving and loading, and battles (the user finished the first one), all drawn by the game's own Software Renderer in a 640×480 window, with mouse, keyboard and sound (Miles on `cpal`, video sound through FFmpeg). Code the game copies or generates at run time runs as hand-written C.
- **Checks, all ok:** `RebuildAnalysis.sh` 29, `RunReports.sh` 179, `TestRecompiler.sh` 54 (19 more skipped without Rosetta), `TestCopiedCode.sh` 59, `TestRuntime.sh` 92, `BuildFFmpeg.sh` 12.
- **Plan reviewed and revised (2026-11-14):** Phase 3 starts with the game's own Software Renderer and has milestones R0–R6; Direct3D 6 on Metal moved to Phase 4b; new open questions (thread, device choice, reference, exe versions, prebuilt binaries). Window and input: `winit`. This file was split (results moved to the two `RESULTS.md` files).
- **Thread study done and decided:** the second thread is the loading screen; it runs as a real thread, like Windows (built in R3, when the game first creates it); reconsidered in the rewrite.
- **Left open on purpose** (decide when the milestone needs it): the crates beside winit, how winit fits the game's message loop, deterministic mode with the real thread.
- **R0 started:** guest null pointers now crash with a report (guest address, read or write, function); `Source/Runtime/RESULTS.md` holds the runtime's detailed results.
- **R0: a real heap** (`heap.rs`): freed blocks are reused; the startup ends with 18 blocks, 189,540 bytes in use.
- **R0: regions** (`virtual_memory.rs`): `VirtualAlloc`/`VirtualFree` and file views reuse address space; uncommitted memory is always zero.
- **R0: the registry** (`registry.rs`): kept in `Saves/Registry.reg`; starts with the installer's values, so the game finds its install folder.
- **R0: writing files** (`files.rs`): everything the game writes lands in `Saves/` (originals copied first); folder searches report file times.
- **R0: the deterministic clock** (`clock.rs`): all time comes from one place; `--deterministic` makes two runs see the same times. Scripted input and frame hashes come with R1 and R2; the COM tables of the interface item with R2's first DirectDraw object.
- **R1 done: the window** (`winit` 0.30, `window.rs`, `user32.rs`): winit owns the main thread, the game runs on its own; the game's window opens (640×480) and the run reaches DirectDraw.
- **R2 started: how the game picks its device** is known: an always-shown driver dialog, preselected from `rmode`; "Software Renderer" is its first entry.
- **R2: the device list and the driver dialog work** (`ddraw.rs`, `dialog.rs`): DirectDraw objects are COM objects in guest memory whose methods are traced like Windows functions; the game lists "Software Renderer", the runtime chooses it, the game saves `rmode`. The run now stops at the Miles Sound System (`MSS32.DLL`), before the device is applied.
- **R2: no sound until R4** (`miles.rs`): Miles' start-up fails on purpose and the game goes on silently; R4 is planned in detail. The run now stops at `OLE32.DLL!CoInitialize` (COM, for the DirectShow videos).
- **R2: COM and full screen** (`ole32.rs`, `user32.rs`): COM starts; the game applies "Software Renderer", switches to full screen and runs its message loop; its renderer's DirectDraw setup begins. The videos (DirectShow, `CoCreateInstance`) aren't reached yet.
- **Videos studied:** the main menu needs one (user), so video moves before or with R3; the files are MS-MPEG-4 v3 + WMA v1 (one MS-MPEG-4 v1 + MP3); how to decode them is open. The Mac window stays a window for now.
- **Video decoding decided:** FFmpeg's libraries, unmodified and dynamically linked (a minimal LGPL-only build for the release). The project will be open source, probably MIT.
- **FFmpeg built** (`BuildFFmpeg.sh`, called by `BuildGame.sh`): FFmpeg 9.0.2 downloaded from ffmpeg.org, checksum recorded, built with only the ASF reader and the videos' decoders; 5 libraries, under 4 MB, "LGPL version 2.1 or later".
- **FFmpeg linked** (`ffmpeg.rs`): the runtime calls it from Rust through `ffmpeg_bindings.rs`, which our tool `Tools/Bindings` (bindgen) generates and we commit; at start-up the runtime checks each loaded library is compatible with the bindings (same major version, at least as new), so users can swap in later compatible releases. Nothing is decoded yet (R5).
- **R2: the renderer's setup studied** (`Source/Runtime/RESULTS.md`): six steps in `renderer_setup` (`f_004377b0`): cooperative level, Direct3D's device search and Z-buffer formats, display mode and surfaces (primary, back buffer), Z-buffer, Direct3D device, viewport. Even the Software Renderer needs this Direct3D setup (not its drawing): 4 new interfaces, 14 methods.
- **R2: the renderer's setup answered** (`ddraw.rs`): surfaces are 16-bit pictures in guest memory; 4 new interfaces, 16 methods; every setup call succeeds and the first frame begins.
- **R2: the first frames** (`ddraw.rs`): clear, flip (front and back buffers swap memory), device caps, texture formats, lock; 12 black frames with picture hashes in the trace, then the first video. The mouse stays at the centre until input is connected.
- **R2: frames in the Mac window through Metal** (`display.rs`): RGB 565 texture, one triangle, nearest sampling; proved by an off-screen read-back test; `--test-picture` shows color bars.
- **R5: the video player studied:** DirectShow's multimedia stream with one sample on a DirectDraw surface; the game locks it and copies the rows itself.
- **R5: the start-up videos play** (`amstream.rs`, `ffmpeg::Video`): DirectShow's multimedia stream on FFmpeg; the game draws them straight onto the screen; video sound silent until R4. Unfocused, the game pauses (`WaitMessage`) like on Windows.
- **R3: the main menu shows** (`ddraw.rs`): the Software Renderer draws it itself; the run only lacked the render states two helpers set without asking which renderer draws. New `--quit-after-frames` for exact deterministic ends; the copied span code is traced once per address.
- **R3: mouse and keyboard** (`input.rs`, `keys.rs`): the Mac's input reaches the game as Windows messages; the menu reacts (the flare follows the mouse, clicks and Escape work). **The golden run** (`GoldenRun.txt`, `--input`) plays the menu in every TestRuntime run. Not yet tried by hand in the real window.
- **Screen refresh:** `Flip` waits for the next of 60 refreshes a second (`clock.rs`), as `DDFLIP_WAIT` does on Windows; the menu runs at 60 frames a second and its background's wave animation now shows. Real-time pacing not yet watched in the window.
- **R6: new game to the first location** (`threads.rs`, `Source/Runtime/RESULTS.md`, "New game"): the cutscene plays, the loading thread runs (one thread at a time, 20 ms slices), the first location shows with its opening dialogue. New `--skip-intro-videos` for quicker runs. Not yet tried: the dialogue's end, control and the first battle.
- **R4: sound** (`miles.rs`, `audio.rs`): Miles starts, the game's WAV effects and MP3 music and speech play through `cpal`; Miles' status numbers (3 = playing) read from the game's code; `--save-sound` records a deterministic run (a recording was sent to the user). Left: the videos' sound, the registry volumes; not yet heard on the Mac itself.
- **R4: the videos' sound** (`amstream.rs`): each video's sound stream is decoded by FFmpeg and played through the mixer with its pictures (topware's and the cutscene's start 0.2 s after the first picture). Left for R4: the registry volumes; not yet heard on the Mac itself.
- **R6: the first battle** (`Source/Runtime/RESULTS.md`, "The first battle"): through the dialogue to control, a save in slot 1 from the in-game menu, then south-west into the first battle; a hero moves in it. The battle's JPEG loading picture needed the game's **run-time generated pixel converters** (`generated_code.c`, decision log), plus `OutputDebugStringA` (the game's debug lines are printed) and `CompareFileTime` (the load menu). `ReproBattle.sh` starts at the battle from a kept save. Not yet tried: fighting (weapons, attacks, enemy turns), the north-east path, real-time play in the window.
- **Phase 3 done (2026-11-15):** the user finished the first battle in the real window; game speed right (60 frames a second, capped by `Flip`), sound good. Items left open moved to Phase 4 (decision log).
- **Phase 4: any window size and full screen** (`display.rs`, `window.rs`, decision log): resizable window, 4:3 picture with black bars, sharp bilinear scaling, full screen (green button, Ctrl+Cmd+F, `--fullscreen`), mouse mapped through the picture's rectangle. Checked by unit tests (fit, the mouse, Metal into a wide window) and a clean full-screen start; not yet looked at by the user.
- **Phase 4: skipping videos, background runs** (`Source/Runtime/RESULTS.md`, "Skipping videos and background runs"): the game's player stops on Escape; input scripts can press a key during a video (`video`), so repros skip the cutscene; repeated pictures no longer go to the window (the video player's redraws flooded the window's thread, delaying keys and full screen); `--background` runs without window, focus or sound, used by every TestRuntime run and for repros. Real keys during videos not yet checked on screen.
- **Phase 4: the cursor, step 1** (`Source/Runtime/RESULTS.md`, "The cursor and replacement hooks"): the cursor is `mouse.spr` (17 frames) drawn into the picture by `draw_sprite_frame` (`f_0041b920`); replacement hooks (`Source/Native/hooks.txt`, decision log) let the runtime take that over; `--trace-cursor` shows the pointer and the battle's crosshairs. A panic now ends the program instead of hanging it.
- **Phase 4: the Mac's cursor** (`Source/Runtime/RESULTS.md`, "The Mac's cursor with the game's pictures"): the game's cursor frames become the Mac's own cursor, sharp at any size, hidden in videos; decoding checked against the game's drawing; the main menu's lens flare stays the game's. Not yet looked at by the user.
- **Next:** the user's other fixes (`TODO.md`).

Earlier status lines were a history; that history is in the two `RESULTS.md` files and in git.
