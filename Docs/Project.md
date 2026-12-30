# Gorky 17 for macOS — Project Guide

What every session needs: goal, facts, commands, conventions and the decisions that apply to all work. The rules for agents are in `AGENTS.md`. Keep this file short: what only some tasks need goes in the documents below.

## Which document to read
Search the large ones (*) for a heading (`grep -n '^#' FILE`), then read that section only.

| Before you… | Read (in `Docs/` unless a path is given) |
|---|---|
| look for work, or commit | `Todo.md`: the bugs and tasks |
| investigate a bug the user saw in a battle | `Replays/` first, and `Testing.md` |
| run tests or the game | `Testing.md` |
| change rendering or performance | `Performance.md`*: costs and how to measure them, and `Testing.md`, "Rendering changes" |
| add, change or remove a feature | `Features.md`*: what the port adds or fixes, with each switch back to the original |
| add, change or remove a setting or switch | `Settings.md` |
| change the design of an area, a dependency or a licence | `Decisions.md` |
| change how the runtime or a game feature works | `Runtime.md`: a short index of `Docs/Runtime/`*, one file per topic |
| change the recompiler or `Source/Native/` | `Recompiler.md`, and `Tools/Recompiler/Design.md`* (section 15: Rust code between generated functions) |
| study the exe, or run Ghidra | `Analysis.md`*, and `Tools/Analysis/Ghidra/SKILL.md` |
| need game data (locations, enemies, items, dialogues, the developer console) | `Datamine.md`* |
| look for a folder or script not listed here | `Layout.md` |

## Goal
Make a legally bought copy of **Gorky 17** (1999, Metropolis Software; GOG release) run **natively on macOS (Apple Silicon)**, then make it run better, look better and gain features:
1. **Static recompilation:** `gorky17.exe`'s x86 code is translated to C and built with clang. The Windows parts (Win32, DirectDraw, Miles, video) are replaced by our **runtime in Rust**. The game works fully this way.
2. **Fixes, improvements and features by progressive hooking:** free-form tasks from `Todo.md`.
3. **Release:** packaged for Mac with prebuilt binaries, never the game's files.

## Known facts
- **The game:** GOG's release, one language each; the installed one can vary, and the tests do not depend on it. The English and Polish releases have the same `gorky17.exe`: PE32, i386, MSVC C++, `.text` at 0x401000 (file offset = address − 0x400000).
- **Graphics:** DirectDraw + Direct3D 6 at 640×480, 16-bit. Its "Software Renderer" option is the game's own rasterizer.
- **This Mac:** Apple clang, Rust, the system Python 3, Homebrew with `innoextract`, `ghidra` and `openjdk@25` (keg-only). Check `brew info`/`brew deps` before proposing an install.

## Layout
| Path | What |
|---|---|
| `Source/Runtime/` | The Rust runtime (builds `Game`): every switch in `src/main.rs`, every hook in `src/hooks.rs`; `src/platform/`, `render/`, `game/`, `testing/` |
| `Source/Bridge/` | Guest CPU and memory, and the game's functions, globals and objects as named, typed items |
| `Source/Native/` | Hand-written C, and `hooks.txt` (width patches) |
| `Source/Launcher/`, `Source/Settings/`, `Source/SaveFile/` | The launcher, every setting (`table.rs`), the save archives |
| `Source/Verify/` | Runtime tests, input scripts, repros, measurement runs |
| `Tools/Recompiler/`, `Tools/Analysis/`, `Tools/Bindings/` | The recompiler, the exe's analysis, the FFmpeg bindings' generator |
| `Data/` | Texts, tables and fonts built into the program; `Upscalers/`: the models the build downloads, never committed |
| `Game/`, `Installer/`, `Soundtrack/` | The user's own files. Never published |
| `Saves/`, `Replays/` | What the running game writes. Never published |
| `Build/` | Generated C, objects, `Game`, `Launcher`, test output, `Logs/`. Never published |
| `Tools/Analysis/Output/`, `Tools/Analysis/Backup/` | Generated analysis (`Output/Decompiled/` has existing Ghidra decompilations: check there before reading raw translated C in `Build/Generated/`). Never published |

## Commands
```bash
Tools/LinkWorktree.sh                        # prepares a new worktree: links the game, analysis output and Saves/, clones build results
Source/Build.sh                              # builds the game and the launcher, incrementally and offline
Source/Build.sh --final                      # the build for players, fully optimized, into Build/Final: only for a release or to measure it
./RunGame.sh [options]                       # builds when anything changed, then runs Build/Game
./RunLauncher.sh                             # the same for Build/Launcher
Source/Verify/TestRuntime.sh [group|all]     # runtime tests: smoke by default; groups listed in its header
Source/Verify/TestRuntime.sh merge [group]   # a branch's tests, when asked for: smoke, the groups named, and what the changes call for
Tools/Recompiler/TestRecompiler.sh           # recompiler tests
Source/Verify/CheckBoundary.sh               # no raw game addresses, offsets or registers in the runtime (part of smoke)
Tools/GameFolder.sh                          # prints the game folder chosen in the launcher
```
Checking scripts print `ok`/`DIFF` (or `skip`) and exit 1 on any difference. `Source/Build.sh` may run while a game is open: it renames `Build/Game.new` over `Build/Game`. Never overwrite the program in place: macOS kills the running game.

## Conventions
- **Names:** top-level and project folders are capitalized, script and document files use PascalCase (`RunReports.sh`, `Project.md`); only `AGENTS.md` and `README.md` are all-caps. Inside a C or Rust project, files and folders follow that language's style. No phase or milestone abbreviations in file names.
- **Where things go:** the root holds only `RunGame.sh`, `RunLauncher.sh`, `AGENTS.md`, `README.md` and `LICENSE.txt`. The port goes in `Source/`, the tools that make it in `Tools/`, files built into the program in `Data/`. Ghidra scripts go in `Tools/Analysis/Ghidra/Scripts/`, other analysis code in `Tools/Analysis/Scripts/`. Generated output goes to `Tools/Analysis/Output/` or `Build/`, never next to the source.
- **Languages:** Java only for Ghidra scripts. Python for analysis helpers, run with `python3 -I`. Rust for the recompiler, the runtime and the tools. C for the generated code and `Source/Native/`. Save every reusable or analysis helper as a script; quick ad-hoc lookups are fine, but never leave a documented step only as an inline command.
- **Bindings** (`Source/Runtime/src/platform/mac/ffmpeg_bindings.rs`) are generated by `Tools/Bindings` and committed. Change the tool and run it again; never edit them by hand.
- **Game function names:** whenever we learn or can guess what a game function does, declare it in the bridge right away, in the area module it belongs to: a first `///` line saying what it does, `#[game_function(ADDRESS, CONVENTION, sure|guess)]` (CONVENTION `untyped` until the signature is known) and `pub fn lowercase_with_underscores_name(...);` (format: `Source/Bridge/macros/src/lib.rs`). `CheckFunctionNames.py` checks the declarations in the smoke test and in `Tools/Analysis/Scripts/RunReports.sh` (update the counts there: the smoke test fails until they match); the analysis scripts read them through `FunctionNames.py`. In messages and documents, write the name with the address: `renderer_setup` (`f_004377b0`). Use the bare address only for unnamed functions. The generated C keeps the address names.
- **Bugs of the original game:** when you find one along the way, tell the user right away, and file it in `Todo.md` if they agree. The port keeps the original behaviour until a fix is made.
- **What the player notices is a setting:** every fix, change or addition is an improvement on by default, with a `--no-…` that brings the original back, and has an entry in `Features.md` (only the port's groundwork, "Mac port" there, has no setting). Read `Settings.md` before adding one.
- **Analysis:** no conclusion may rest on an inline command. A new analysis step needs a saved script with an `expect` for each number it documents (`Analysis.md`, "Reproducing the analysis").

## Decisions in force
Those that apply to all work. The others, by area, are in `Decisions.md`.
- **The version lives only in `Source/Version.txt`**; anything that shows it reads it from there (`settings::VERSION`), never a copy. The crates' Cargo versions are not it.
- Static recompilation, not Wine or a new engine.
- MIT licence (`LICENSE.txt`, and `license` in every crate), our code only: never the game, its generated C or its name. Dependencies only under licences that allow that (MIT, Apache, BSD, Zlib, OFL and the like; no GPL); LGPL code only as unmodified, dynamically linked libraries. Release builds ship the licence notices of the crates and fonts built in (MIT, Apache, BSD and OFL require it).
- Layers: Native (C) ↔ Bridge ↔ Runtime. Only the bridge touches the guest CPU, the stack, calling conventions and raw guest memory; the runtime uses its named items, so it reads like the game's own code. Feature code is safe Rust: the runtime denies `unsafe`, allowed (with its reason, in main.rs) only on the platform modules that call macOS frameworks and C libraries (Metal, AppKit, FFmpeg, libc) and on the runtime's state global; the rest stays in the bridge.
- The runtime names no game address (game code, the C runtime, unknown code, globals) and no struct offset (`+0x`), including in comments: each gets a declaration in the bridge, with a doc comment, even when only guessed. Pointers are fine, as the bridge's typed handles. Windows' and DirectX's own values (constants, GUIDs, structures) are declared in `bridge::windows` too, a module per API; the runtime keeps only its own choices. `CheckBoundary.sh` enforces it.
- No re-implementation: the game stays recompiled C, and changes come by progressive hooking. A hooked function is declared with `hook = entry` or `hook = replace` in its bridge declaration (the recompiler writes the call from that), and has exactly one hook in `Source/Runtime/src/hooks.rs` (the bridge checks it at startup); `Source/Native/hooks.txt` has the `width` patches.
- The recompiler is touched when the game shows a mistake, or to make the generated code faster without changing what it does: the deterministic runs' logs and the runtime tests' pictures stay identical, and the recompiler's tests compare the faster form with the plain one. No Unicorn; Rosetta stays removed.
- Files: the game folder is opened read-only. Reads look in `Saves/` first, and writes copy into `Saves/` on write. The game's saves folder `SaveGame\` is `Saves/` itself, and each save is one zip archive there (`save_file`), shown to the game as its loose files; the original's loose saves are still read, and packed at start. The game's sprite cache (`dat\r1.dat`-`r7.dat`) is never written: `dat\r1.dat` shows the loading location's pack (`Runtime/Platform.md`, "Files in `Saves/`"). The registry is `Saves/Registry.ini` (readable INI), seeded with the installer's values.
