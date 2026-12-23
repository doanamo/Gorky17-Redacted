# Gorky 17 for macOS — Project Guide

The project's facts, conventions and decisions in force. Read it at the start of every session. The general agent rules are in `AGENTS.md`. Keep this file short: details go in the files below, and this file points to them.

**Other documents.** Read them only when a task needs them. Grep the large ones; don't read them whole.
- `TODO.md`: the work list, with the user's fixes and ideas and the bugs of the port and of the original game.
- `FEATURES.md`: what the port adds or fixes, with each feature's switch back to the original. Read it only when adding, changing or removing a feature.
- `RUNTIME.md` (how the runtime works, by topic), `RECOMPILER.md` (the recompiler and the hand-written C it relies on), `ANALYSIS.md` (what the static analysis found in the exe): facts of the current state. `RUNTIME.md` is large: grep it.
- `DATAMINE.md`: the game's content found in its files (locations, encounters, monsters, characters, dialogues, items, the developer console), with cut content marked. Grep it when a task needs game data.
- `PERFORMANCE.md`: the current CPU and GPU cost, where the time goes and how to measure it. Read it for any performance work.
- `Tools/Recompiler/Design.md`: the recompiler's design (section 15: rules for Rust code between generated functions). `Tools/Analysis/Ghidra/SKILL.md`: general Ghidra know-how.

## Goal

Make a legally bought copy of **Gorky 17** (1999, Metropolis Software; GOG release) run **natively on macOS (Apple Silicon)**, then make it run better, look better and gain features:
1. **Static recompilation:** `gorky17.exe`'s x86 code is translated to C and built with clang. The Windows parts (Win32, DirectDraw, Miles, video) are replaced by our **runtime in Rust**.
2. **Get the game fully working** this way (done: Phases 0–4).
3. **Improve it, fix it and add features by progressive hooking:** free-form tasks from `TODO.md`.
4. **Release:** packaged for Mac with prebuilt binaries, never the game's files.

## Known facts

- **Game data:** one language per release (the installed one can vary; the tests do not depend on it). A GOG install has 526 files (648 MB, installer leftovers included). The English and Polish GOG releases have the same paths and the same `gorky17.exe`. The language lives in `dat/common/lang.dat` (dialogues, strings), `voice.dat` (speech), `sprite.dat`, `avi/autro.asf` and `manual.pdf`. `dat/` has one folder per location (`sprite.dat`, `other.dat`); `avi/` has 15 `.asf` cutscenes. Also included: Miles Sound System DLLs and GOG's DirectDraw wrapper (`ddraw.dll`, `dxcfg.*`, not original). Content: `DATAMINE.md`.
- **`gorky17.exe`:** PE32, i386, MSVC C++ with the C runtime and libjpeg 6b linked statically; no packer. `.text` ≈1.0 MB at 0x401000 (file offset = address − 0x400000). It uses C++ exceptions (no RTTI). 149 imports: KERNEL32, USER32, GDI32, DDRAW (+ COM), Miles' 8 "quick" functions, DirectShow (videos), ADVAPI32 (registry). Source paths such as `D:\Pro\Work\Gorky17\Core\Rdzen.cpp` help name modules (some are Polish).
- **Graphics:** DirectDraw + Direct3D 6 at 640×480, 16-bit. Its "Software Renderer" option is the game's own rasterizer (span routines copied into `.data` and patched).
- **This Mac:** Apple clang, Rust, the system Python 3, Homebrew with `innoextract`, `ghidra` and `openjdk@25` (keg-only). Check `brew info`/`brew deps` before proposing an install.

## Project layout

| Path | What | Published? |
|---|---|---|
| `Game/`, `Installer/`, `Soundtrack/` | Ignored folders where the user may keep the game, GOG's installer and soundtrack; nothing in them is tracked. The game and soundtrack folders are wherever the settings `game-folder` and `soundtrack-folder` say (chosen in the launcher; empty by default) | Never |
| `Saves/` | Everything the running game writes, read before the game folder: the saves directly in it, one zip archive each (the game's `SaveGame\` is `Saves/` itself), `Backup/` (the loose files of the original's saves the game packed), `Registry.ini` (the game's registry and the window), `Settings.ini` (the player's settings, written from `Source/Settings`), `Logs/` (the output of a game the launcher started), `Crashes/` (crash reports), `Screenshots/` (F2's and F3's pictures) | Never |
| `Replays/` | The battle replays the running game records (one folder per battle, its `RunReplay.sh` starts the game at a turn, to play on or watch; `RUNTIME.md`, "Battle replays") | Never |
| `Tools/Analysis/` | `Scripts/` (Python, shell), `Ghidra/Scripts/` (Java), `Ghidra/SKILL.md`, `Analyzer/` (Rust; its PE reader is shared) | Yes |
| `Tools/Analysis/Data/` | The recompiler's inputs `Functions.json` and `Exceptions.json` and the SHA-256 of the `gorky17.exe` they were made from: addresses and Ghidra's automatic or library names, no bytes or text of the game, so building needs no Ghidra (`AnalysisData.sh`) | Yes |
| `Tools/Analysis/Output/`, `Tools/Analysis/Backup/` | Everything the analysis generates (Ghidra project, logs, exports) | Never |
| `Tools/Recompiler/` | The recompiler (Rust), `Design.md`, `TestRecompiler.sh` | Yes |
| `Tools/Bindings/` | Generates the committed `Source/Runtime/src/platform/mac/ffmpeg_bindings.rs` (bindgen) | Yes |
| `Tools/LinkWorktree.sh` | Prepares a git worktree to build and run the game (what it links and clones: its header) | Yes |
| `Tools/CleanWorktrees.sh` | Removes finished worktrees and branches, those already on main (what it keeps: its header) | Yes |
| `Source/Native/` | Hand-written C: `include/guest.h`, exceptions, copied and generated code, memory guard, `hooks.txt` (width patches); tests in `tests/` | Yes |
| `Source/Bridge/` | The bridge (Rust): the guest CPU and memory, and the game's functions, globals and objects as named, typed items (`src/lib.rs`; the game's function names live here); `macros/`: its declaration attributes (syn, quote) | Yes |
| `Source/Runtime/` | The Rust runtime (builds `Game`; every switch in `src/main.rs`, every hook in `src/hooks.rs`). `src/`: `platform/` the Windows stand-ins and, under `platform/mac/`, the window, display, cursor, sound and FFmpeg; `render/` the Direct3D path on Metal (`renderer.rs`) and its improvements, with `models/`, `shadows/` and `textures/`; `game/` the game's fixes and improvements by area (`battle`, `items`, `menus`, `motion`, `widescreen`); `testing/` studies and test tools. Metal shaders are `.metal` files next to their module. | Yes |
| `Data/text_localization.txt` | The port's own texts in the six GOG languages and its corrections of the game's texts, built into the program (`RUNTIME.md`, "The port's own texts") | Yes |
| `Data/enemy_damage.txt` | The enemy attack damage table, built into the program (`enemy_damage.rs`) | Yes |
| `Data/Fonts/` | The fonts the port draws with, built into the program: the replacements for the game's pixel fonts, its caption pictures and its 3D battle font, each in its own folder with its licence (Jura, Josefin Sans, TT2020, Oswald) | Yes |
| `Source/SaveFile/` | The saves' archives (`3 - Lab.sav`: the game's files of a save in one zip), their names, the packing of the original's loose saves; shared by the runtime and the launcher | Yes |
| `Source/Settings/` | Every setting defined in code (`table.rs`: section, default, kind, description), shared by the runtime and the launcher; reads and writes the player's `Saves/Settings.ini`; also tells the game's language (`release.rs`) | Yes |
| `Source/Launcher/` | The launcher (Rust, egui): the settings in tabs and sections that open, with a revert per setting and section, the game and soundtrack folders checked, Play, Continue, the battle replays (`RUNTIME.md`, "The launcher") | Yes |
| `Source/Verify/` | `TestRuntime.sh`; input scripts in `Inputs/`; bug repros in `Repro/`; profiling, comparison and study runs in `Measure/` | Yes |
| `Source/Version.txt` | The port's version, its one source: `settings::VERSION` reads it for the game's and the launcher's title bars | Yes |
| `Source/Build.sh` | Builds the game and the launcher: recompile, compile, FFmpeg, runtime, launcher; skips what is up to date | Yes |
| `RunGame.sh` | Builds when anything changed, then runs `Build/Game` with the given options | Yes |
| `RunLauncher.sh` | Builds when anything changed, then runs `Build/Launcher` | Yes |
| `README.md` | The project's introduction (the user writes it; leave it to them) | Yes |
| `Docs/` | The project documents | Yes |
| `Build/` | Generated C (`Generated/`), objects, `Game` and its `Build.txt` (when it was built, from which commit and the port's version: saves and replays record it, the launcher shows it as "Commit <hash> v<version>"), `Launcher`, FFmpeg, downloads, test outputs, logs | Never |

**Commands:**
```bash
Tools/LinkWorktree.sh                         # in a new worktree: links the main checkout's game and soundtrack folders (when inside it), analysis output and Saves/, clones its build results
Tools/CleanWorktrees.sh [--dry-run]           # lists the worktrees and claude/* branches already on main (and what it keeps, with why), asks y/n, removes them
Tools/CopySave.sh FROM NAME TO [AS]           # copies a save (archive or the original's loose files) between saves folders, optionally into another slot: repros copy the user's saves or the battle save with it
Tools/GameFolder.sh                           # prints the game folder chosen in the launcher (Saves/Settings.ini's game-folder): the build, tests and analysis scripts use it
Tools/Analysis/Scripts/RebuildAnalysis.sh     # Ghidra project + stage reports, steps 1-7 (optional output folder)
Tools/Analysis/Scripts/RunReports.sh          # final reports, steps 8-14 and later studies (optional output folder)
Tools/Analysis/Scripts/AnalysisData.sh update # after both: copies Functions.json and Exceptions.json into Tools/Analysis/Data with the exe's hash
Source/Build.sh                               # the game and the launcher, incremental (cargo --offline); needs the game folder chosen (not with --launcher-only), with the exe Tools/Analysis/Data was made from
./RunGame.sh [options]                        # builds when anything changed, then runs Build/Game (build log: Build/Logs/Build.txt)
./RunLauncher.sh                              # builds when anything changed (only the launcher while no game folder is chosen), then runs Build/Launcher (--first-start: as a new player first sees it, the settings untouched)
Tools/Recompiler/TestRecompiler.sh            # recompiler tests (19 skipped without Rosetta)
Source/Verify/TestRuntime.sh [group|all]      # runtime tests: smoke by default; `all` includes the recompiler's (on battery it saves energy and takes longer: let it); groups listed in its header
Source/Verify/CheckBoundary.sh                # no raw game addresses, offsets or registers in the runtime, unsafe only in platform modules (part of smoke; its host list may only shrink)
Source/Verify/Repro/ReplayBattle.sh REPLAY|latest [--from POINT] [--to POINT] [--then quit|play]   # plays a battle replay back (POINT: "2h" or "2 heroes", "1e", "last e", ...)
Tools/RepairSaveHealth.sh SAVES              # one-off: puts back character health raised by older enemy-health builds, quick-saves slot 31
Tools/RepairSaveStunGun.sh SAVES             # one-off: the observatory's Stun Gun out of the newest save, 5 darts to its owner, quick-saves slot 31
```
All checking scripts print `ok`/`DIFF` (or `skip`) for each documented number (helper `Expect.sh`) and exit 1 on any difference.
**Building while playing:** `Source/Build.sh` may run while a game is open. It writes `Build/Game.new` and renames it over `Build/Game`. Never overwrite the program in place: macOS kills the running game.
In a worktree, analysis scripts write into the main checkout's `Tools/Analysis/Output` (a link).

## Conventions

- **Names:** top-level and project folders are capitalized. Script and document files use PascalCase (`RunReports.sh`, `PrintStats.java`). Exceptions are the all-caps `AGENTS.md`, `README.md` and the `Docs/` files `PROJECT.md`, `TODO.md`, `FEATURES.md`, `ANALYSIS.md`, `RECOMPILER.md`, `RUNTIME.md`, `DATAMINE.md` and `PERFORMANCE.md`. Inside a C or Rust project, files and folders follow that language's style (`include/guest.h`, `src/main.rs`). File names have no phase or milestone abbreviations (`test_mov_ret.c`, not `M1Test.c`).
- **Where things go:** the root holds only `RunGame.sh`, `RunLauncher.sh`, `AGENTS.md`, `README.md` and `LICENSE.txt`. The game port goes in `Source/`, the tools that make it in `Tools/`, the files the program builds in (fonts, texts, balance tables) in `Data/`. Ghidra scripts go in `Tools/Analysis/Ghidra/Scripts/`, other analysis code in `Tools/Analysis/Scripts/`. Generated output goes to `Tools/Analysis/Output/` or `Build/`, never next to the source.
- **Languages:** Java only for Ghidra scripts. Python for analysis helpers, run with `python3 -I`. Rust for the recompiler, the runtime and the tools. C for the generated code and the hand-written C it needs (`Source/Native/`). Save every helper as a script; never leave a step only as an inline command.
- **Bindings** (`Source/Runtime/src/platform/mac/ffmpeg_bindings.rs`) are generated by `Tools/Bindings` and committed. Change the tool and run it again; never edit them by hand.
- **Game function names:** whenever we learn or can guess what a game function does, declare it in the bridge right away, in the area module it belongs to: a first `///` line saying what it does, `#[game_function(ADDRESS, CONVENTION, sure|guess)]` (CONVENTION `untyped` until the signature is known) and `pub fn lowercase_with_underscores_name(...);` (format: `Source/Bridge/macros/src/lib.rs`). `CheckFunctionNames.py` checks the declarations in the smoke test and in `RunReports.sh` (update the counts there: the smoke test fails until they match); the analysis scripts read them through `FunctionNames.py`. In messages and documents, write the name with the address: `renderer_setup` (`f_004377b0`). Use the bare address only for unnamed functions. The generated C keeps the address names.
- **Analysis reproducibility:** `RebuildAnalysis.sh` and `RunReports.sh` regenerate the whole analysis and check every number documented in `ANALYSIS.md` and here. A new analysis step needs a saved script added to one of them, with an `expect` for each number it documents. Before calling the step done, re-test it in a separate folder (both scripts with `Tools/Analysis/Backup/RebuildTest`). No conclusion may rest on an inline command. A change that alters `Functions.json` or `Exceptions.json` also commits them (`AnalysisData.sh update`): the build reads only `Tools/Analysis/Data`.
- **Bugs of the original game** go in `TODO.md` (Bugs, "In the original game") as soon as they are found. The port keeps the original behaviour until a fix is made. Every fix, change or addition the player notices is a setting named after it, an improvement on by default with a `--no-…` that brings the original back, and gets an entry in `FEATURES.md`; only the port's groundwork (`FEATURES.md`, "Mac port") has none.
- **Every player-facing switch is also a setting:** a new feature gets an entry in `FEATURES.md` and settings in `Source/Settings/src/table.rs`, each with its kind and a short description for players: one sentence saying what it does, usually starting with a verb ("Makes …", "Fixes …") or, for a value, "How much …" or "Location of …" (a guide, not a rule: what reads best wins; avoid "true: …"), then for an on-or-off setting what off gives ("Off: as the original, …"), technical details only when needed to choose. An improvement is an on-or-off setting named after what it gives, `true` by default, so that `false` (`--no-name`) is the original game's behaviour; an opt-in that is not the original's is `false` by default; tuning is a value setting with its default. The table holds every default: the runtime keeps none of its own, reading each setting with `on` or `setting` in main.rs. The player's file is `Saves/Settings.ini`, written from the table (`RUNTIME.md`, "The settings file"); a replay's file, read with `--settings FILE`, turns off a feature it leaves out (an older replay plays without newer features), and `--no-settings` is the original game; the tests fail when the table, `FEATURES.md` and `main.rs` disagree (check after a rebase). Switches only for development (tests, studies, comparing with the original or tuning internals, such as the performance work's way back) are not settings: command-line only, with their defaults in the code. Players' files and replays name the settings: don't rename a setting without need, and add a rename to the crate's `RENAMED` (old name, new name), so older files and replays keep their values.

## Testing and game runs

- **Tests:** a commit needs no test run, unless the change touches something tests cover: then run just those (the `TestRuntime.sh` groups named for it, or `TestRecompiler.sh` for the recompiler and `Source/Native/`), not the whole suite. The whole suite (`TestRuntime.sh all`, which includes `TestRecompiler.sh`) runs once before merging a branch that changes game code into `main`, after the rebase, and is not repeated if `main` moves on and the branch is rebased again (the commits on `main` count as tested). Game code is whatever goes into the built game or launcher (the runtime, `Source/Native/`, the launcher, the recompiler and its inputs, shaders, built-in data, dependencies, `Build.sh`). A branch that changes none of it (documents, `.gitignore`, analysis scripts) merges without tests. If a change shifts deterministic timing, say which group's values will need updating.
- **Pictures:** picture hashes are never committed (they change with the game's language and release). To see what a change does to the pictures, run the same groups first without it (in a worktree, the main checkout's `Build/Tests/Runtime`, or `--out Build/Tests/Baseline` before editing), then with it and `--baseline <that folder>`. Delete baseline runs afterwards.
- **Rendering changes** (anything that changes what or how the port draws: `render/`, the bridge, shaders, the window and its presenter, the video layer) are checked for a performance regression before the commit. Measure the same way without the change (before editing, or with the main checkout's build) and with it, using the matching tool in `PERFORMANCE.md`, "How to measure" (`ProfileTrabant.sh bridge` for the Direct3D path on Metal, `ProfileVideo.sh` for video, `--log-pacing` for the presenter), and give both numbers in the commit message. A regression is fixed, or brought to the user, before committing. When a number in `PERFORMANCE.md` moves, replace it there.
- **Game runs you start** use `--background` (never focused or shown, no sound) and skip videos with `--skip-videos` (none plays), unless their input script has `<frame> video key escape` lines (the new game's cutscene in `BattleSave.txt`): such a line waits for its video to play, so those runs keep `--skip-intro-videos`. Automated runs only read `Saves/`: the game gets `--saves` under `Build/`, and its settings there are the defaults (a background run writes no settings file), so it also gets `--game-folder "$(Tools/GameFolder.sh)"`, as the scripts give it; `--settings FILE` or `--no-settings` for others. Test saves, such as the kept battle save, live in `Build/Repro/`. `--skip-dialogues` moves every dialogue on by itself (half a second for each part of a line), for runs that would otherwise wait for speech or clicks.
- **A problem the user had in a battle** ("in the last enemy turn") is reproduced from its replay, recorded by default: `Source/Verify/Repro/ReplayBattle.sh latest --from "last enemies"` (in the background, the user's `Replays/` only read; `RUNTIME.md`, "Battle replays").
- **The developer console** helps tests and repros. Open it with an input-script line `<frame> key backquote` (or `f11`), then `<frame> type COMMAND` and `<frame> key enter`; it stays open until `key backquote` again. Example: `Source/Verify/Inputs/ConsoleOpen.txt`. `level NAME` jumps to any location or battle, starting a new game first; `--level NAME` does the same from the command line. `heal` refills the active hero. Tuning variables can be read and set. A repro may add our own command when the game lacks one (register it as the game does, `console_command_register` `f_00418ca0`). Commands and caveats: `DATAMINE.md`, "The developer console".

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
- **In a worktree**, run this from the worktree itself, with its own scripts. `$P` is the main checkout's project, which the worktree's `Tools/Analysis/Output` links to: Ghidra refuses the unresolved path because of the `.claude` element (`Path element starting with '.' is not permitted`). Don't switch to the main checkout for it. (`RunReports.sh` and `RebuildAnalysis.sh` handle this themselves.) The project is shared, so a worktree only reads it (`-readOnly`).
- Re-import via `RebuildAnalysis.sh` (ask before deleting the Ghidra project).

## Decisions in force

Only decisions that constrain future work. Each is one line, with its reason when that isn't obvious. Features are listed in `FEATURES.md`, not here; the reasons behind gameplay changes are in their `RUNTIME.md` sections.

**Product and licensing**
- **The version lives only in `Source/Version.txt`**; anything that shows it reads it from there (`settings::VERSION`), never a copy. The crates' Cargo versions are not it.
- Static recompilation, not Wine or a new engine.
- One language, no switching: the launcher's "Extract from GOG installer" extracts one GOG release of any language (through innoextract, which the player installs).
- Release prebuilt binaries that run on the user's own copy of the game, taken as it is: no checksum check (releases differ by store and language). The launcher (`Source/Launcher`) is egui drawn by wgpu (eframe; Metal on the Mac, as the game: OpenGL's uneven frame pacing there made scrolling stutter): one Rust UI for every system, its frames and logo the game's own, read from the player's game folder at each start and never built in, its fonts egui's. It reads and writes `Settings.ini` and starts the built game from the project's folders; where a release keeps the settings, saves and replays is decided with the packaging.
- The launcher shows the game's own logo, from the game's files. The project's logo, for the players' page only, is our own lettering (a redesign, not a copy) with its "REDACTED" subtitle, drawn only by the launcher's code: the page's `assets/logo/title.png` (which the README shows) is `Build/Launcher --export-title`, so a change to it is made in that code and exported again. The launcher's player-facing texts, such as the Start tab's introduction (`Source/Launcher/src/intro.txt`), are written by the user.
- MIT licence (`LICENSE.txt`, and `license` in every crate), our code only: never the game, its generated C or its name. Dependencies only under licences that allow that (MIT, Apache, BSD, Zlib, OFL and the like; no GPL); LGPL code only as unmodified, dynamically linked libraries. Release builds ship the licence notices of the crates and fonts built in (MIT, Apache, BSD and OFL require it).
- Fonts the port draws with are free for redistribution (SIL OFL or Apache 2.0), committed in `Data/Fonts/` with their licence files and built into the program; they replace the game's pixel fonts (and the text of its caption pictures, and the 3D battle font's letter shapes) only in the port's look (rasterized by `ab_glyph`, no system fonts, for other platforms later).

**Code and tools**
- Our tools are Rust (`iced-x86`).
- The bridge's declarations are attributes from its own proc-macro crate (`Source/Bridge/macros`, `syn` and `quote`, already in the runtime's dependency tree), not `macro_rules!`: plain Rust syntax, precise errors, checks while building.
- Generated code is plain C: one 4 GB guest memory at the original addresses, `void f(Cpu*)`, lazy flags, a dispatch table, x87 as `double`. Exceptions resume through `setjmp`/`longjmp` in the 25 functions with try blocks (`Design.md`).
- The MSVC C runtime and libjpeg are translated like game code.
- Exception handling exists only for the game's own code: its throws and catches run as the original does, through its recompiled C runtime and our C machinery (`Source/Native/`, for good). Our own code never throws or catches; Rust is for the platform. The game's exceptions are supported only as far as normal play uses them: an unexpected error (broken or missing data) may stop the port.
- Layers: Native (C) ↔ Bridge ↔ Runtime. Only the bridge touches the guest CPU, the stack, calling conventions and raw guest memory; the runtime uses its named items, so it reads like the game's own code. Feature code is safe Rust: the runtime denies `unsafe`, allowed (with its reason, in main.rs) only on the platform modules that call macOS frameworks and C libraries (Metal, AppKit, FFmpeg, libc) and on the runtime's state global; the rest stays in the bridge.
- The runtime names no game address (game code, the C runtime, unknown code, globals) and no struct offset: each gets a declaration in the bridge, with a doc comment, even when only guessed. Pointers are fine, as the bridge's typed handles. Windows' and DirectX's own values (constants, GUIDs, structures) are declared in `bridge::windows` too, a module per API; the runtime keeps only its own choices. `CheckBoundary.sh` enforces it.
- Code the game copies (20 routines) or generates at run time (pixel converters) runs as hand-written C that reads the patched values.
- No re-implementation: the game stays recompiled C, and changes come by progressive hooking. A hooked function is declared with `hook = entry` or `hook = replace` in its bridge declaration (the recompiler writes the call from that), and has exactly one hook in `Source/Runtime/src/hooks.rs` (the bridge checks it at startup); `Source/Native/hooks.txt` has the `width` patches.
- The recompiler is touched when the game shows a mistake, or to make the generated code faster without changing what it does: the deterministic runs' logs and the runtime tests' pictures stay identical, and the recompiler's tests compare the faster form with the plain one. No Unicorn; Rosetta stays removed.
- Builds are incremental, by contents: an object is recompiled only when its key (MD5 of compiler options, headers and C file) changes, and links rerun only when their inputs changed.

**Balance**
- What chests give and how strong the enemies are are separate settings: neither reads the other (the loot's targets use the original enemies' health), so players can combine them freely.

**Battle replays**
- Every battle is recorded to `Replays/` by default (`record-battles`), to gather reports from players. A replay holds actions as the game carried them out (the functions they end in), never mouse or key input, and a snapshot of the whole combat state at each turn boundary.
- Replay files are plain text that people and agents read directly (no compression): the battle's start in `base/`, one file per kind of object so a reader takes only what it needs, and each turn as only the properties that changed since then.

**Runtime**
- Files: the game folder is opened read-only. Reads look in `Saves/` first, and writes copy into `Saves/` on write. The game's saves folder `SaveGame\` is `Saves/` itself, and each save is one zip archive there (`save_file`), shown to the game as its loose files; the original's loose saves are still read, and packed at start. The game's sprite cache (`dat\r1.dat`-`r7.dat`) is never written: `dat\r1.dat` shows the loading location's pack (`RUNTIME.md`, "Files in `Saves/`"). The registry is `Saves/Registry.ini` (readable INI), seeded with the installer's values.
- The runtime reports Windows 98. The Windows layer stays; parts of it are replaced by Mac-native code when a task needs it.
- Threads: winit owns the main thread and the game runs on its own thread; window events queue for `PeekMessageA`. The window's frames are drawn on a presenter thread of their own, so waiting for a drawable never holds up the main thread's events and display link. Game threads run one at a time, switching at `Sleep` or after a 20 ms slice.
- The picture is in layers: the game's 640×480 drawing is the base, and Direct3D draws on Metal at the window's size. Lock reads back; Unlock paints the changes in. The window has its own Metal queue, kept in step with the game's through two shared events, and the game never waits for it. `--no-metal` gives the game's Software Renderer (the tests' pictures) as a B5G6R5 texture.
- Deterministic runs: a virtual clock (1 ms per reading), input as Windows messages from a frame-based script (`--input`). The golden run checks the pictures.
- Sound: Miles' quick API on our own mixer through `cpal`. Video: FFmpeg's libraries, unmodified and dynamic, in a minimal LGPL-only build; FFmpeg's source never enters the repo, and our own Rust calls it.
- Texts the port adds come from `Data/text_localization.txt` in all six GOG languages (English fallback), not from code (`RUNTIME.md`, "The port's own texts").
- The driver dialog is answered automatically: "Direct3D HAL", or "Software Renderer" with `--no-metal`.
