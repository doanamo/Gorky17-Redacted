# Project layout and commands, in full

Every folder and script. `Project.md` has the short map and the everyday commands.

## Layout

| Path | What | Published? |
|---|---|---|
| `Game/`, `Installer/`, `Soundtrack/` | Ignored folders where the user may keep the game, GOG's installer and soundtrack; nothing in them is tracked. The game and soundtrack folders are wherever the settings `game-folder` and `soundtrack-folder` say (chosen in the launcher; empty by default) | Never |
| `Saves/` | Everything the running game writes, read before the game folder: the saves directly in it, one zip archive each (the game's `SaveGame\` is `Saves/` itself), `Backup/` (the loose files of the original's saves the game packed), `Registry.ini` (the game's registry and the window), `Settings.ini` (the player's settings, written from `Source/Settings`), `Logs/` (the output of a game the launcher started, and of its upscaler's hidden runs; `UpscalerCache.txt`: what the neural upscaler kept or had ready too late), `Cache/` (what the neural upscaler made), `Crashes/` (crash reports), `Screenshots/` (F2's and F3's pictures) | Never |
| `Replays/` | The battle replays the running game records (one folder per battle, its `RunReplay.sh` starts the game at a turn, to play on or watch; `Runtime/Testing.md`, "Battle replays") | Never |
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
| `Data/text_localization.txt` | The port's own texts in the six GOG languages and its corrections of the game's texts, built into the program (`Runtime/Interface.md`, "The port's own texts") | Yes |
| `Data/enemy_damage.txt` | The enemy attack damage table, built into the program (`enemy_damage.rs`) | Yes |
| `Data/upscaler_assets.txt` | The names, hashes and sizes of the game's pictures the neural upscaler makes, built into the program; written by `UpscalerAssets.py` (`Runtime/Direct3D.md`, "The list of all pictures") | Yes |
| `Data/Fonts/` | The fonts the port draws with, built into the program: the replacements for the game's pixel fonts, its caption pictures and its 3D battle font, each in its own folder with its licence (Jura, Josefin Sans, TT2020, Oswald) | Yes |
| `Data/Upscalers/` | The upscaling models' files (`--neural-upscaler-model`), which `Source/Build.sh` downloads and checks | Never |
| `Source/SaveFile/` | The saves' archives (`3 - Lab.sav`: the game's files of a save in one zip), their names, the packing of the original's loose saves; shared by the runtime and the launcher | Yes |
| `Source/Settings/` | Every setting defined in code (`table.rs`: section, default, kind, description), shared by the runtime and the launcher; reads and writes the player's `Saves/Settings.ini`; also tells the game's language (`release.rs`), reads the game's archives (`archive.rs`) and counts and names the neural upscaler's cache (`upscaler.rs`) | Yes |
| `Source/Launcher/` | The launcher (Rust, egui): the settings in tabs and sections that open, with a revert per setting and section, the game and soundtrack folders checked, Play, Continue, the battle replays (`Runtime/Settings.md`, "The launcher") | Yes |
| `Source/Verify/` | `TestRuntime.sh`; input scripts in `Inputs/`; bug repros in `Repro/`; profiling, comparison and study runs in `Measure/` | Yes |
| `Source/Version.txt` | The port's version, its one source: `settings::VERSION` reads it for the game's and the launcher's title bars | Yes |
| `Source/Build.sh` | Builds the game and the launcher: recompile, compile, FFmpeg, the upscaling models, runtime, launcher; skips what is up to date | Yes |
| `RunGame.sh` | Builds when anything changed, then runs `Build/Game` with the given options | Yes |
| `RunLauncher.sh` | Builds when anything changed, then runs `Build/Launcher` | Yes |
| `README.md` | The project's introduction (the user writes it; leave it to them) | Yes |
| `Docs/` | The project documents; `Runtime/` holds the runtime's, one file per topic | Yes |
| `Build/` | Generated C (`Generated/`), objects, `Game` and its `Build.txt` (when it was built, from which commit and the port's version: saves and replays record it, the launcher shows it as "Commit <hash> v<version>"), `Launcher`, FFmpeg, downloads, test outputs, logs | Never |

## Commands

```bash
Tools/LinkWorktree.sh                         # in a new worktree: links the main checkout's game and soundtrack folders (when inside it), analysis output and Saves/, clones its build results
Tools/CleanWorktrees.sh [--dry-run]           # lists the worktrees and branches already on main (and what it keeps, with why), asks y/n, removes them
Tools/CopySave.sh FROM NAME TO [AS]           # copies a save (archive or the original's loose files) between saves folders, optionally into another slot: repros copy the user's saves or the new game save with it
Tools/GameFolder.sh                           # prints the game folder chosen in the launcher (Saves/Settings.ini's game-folder): the build, tests and analysis scripts use it
Tools/Analysis/Scripts/RebuildAnalysis.sh     # Ghidra project + stage reports, steps 1-7 (optional output folder)
Tools/Analysis/Scripts/RunReports.sh          # final reports, steps 8-14 and later studies (optional output folder)
Tools/Analysis/Scripts/UpscalerAssets.py [--check] GAME… # writes or checks Data/upscaler_assets.txt from one game folder a release, with the built game (run with python3 -I)
Tools/Analysis/Scripts/ListSkins.py [--pictures FOLDER] [NAME…] # the models' skins, and as pictures (into Build/), for render/materials.rs (run with python3 -I)
Tools/Analysis/Scripts/AnalysisData.sh update # after both: copies Functions.json and Exceptions.json into Tools/Analysis/Data with the exe's hash
Source/Build.sh [--final]                     # the game and the launcher, incremental (cargo --offline); --final: the build for players, optimized whole and slow to make, in Build/Final (run it from the project folder: Build/Final/Game); needs the game folder chosen (not with --launcher-only), with the exe Tools/Analysis/Data was made from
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
