# Gorky 17 for macOS — Project Guide

The plan, the decisions in force, open questions, known bugs, the checklist and the current status: short enough to read at the start of every session. Keep it that way: details go elsewhere and this file points to them.

**Where the rest lives:**
- `DECISIONS.md`: every decision with its full reason (also the superseded ones). New decisions get a row there and one line here.
- `HISTORY.md`: the finished Phase 0–3 checklists, the Phase 1 summary, answered questions, old status lines.
- `Tools/Analysis/RESULTS.md` (Phase 1 steps, "Step N"), `Tools/Recompiler/RESULTS.md` (Phase 2, M1–M7), `Source/Runtime/RESULTS.md` (Phase 3–4, R0–R6 and later): detailed results with every number.
- `Tools/Recompiler/Design.md`: the recompiler's design (section 15: rules for Rust code between generated functions). `Tools/Analysis/Ghidra/SKILL.md`: general Ghidra know-how. `TODO.md`: the user's list of fixes and ideas.

---

## Goal

Make a legally bought copy of **Gorky 17** (1999, Metropolis Software; GOG release) run **natively on macOS (Apple Silicon)**, then make it run better, look better and gain features. In this order:
1. **Static recompilation:** `gorky17.exe`'s x86 code → C → clang; Windows parts (Win32, DirectDraw, Miles, video) replaced by our **runtime in Rust**.
2. **Get the game fully working** this way.
3. **Re-implement the game's functions in Rust** one at a time, keeping the game working; end state pure 64-bit.
4. **Modding and new features** on the Rust code.

## Ground rules

1. **`Game/` is read-only input** (what the user downloaded from GOG), also at run time. The game writes to `Saves/`.
2. **Users must own the game.** We never distribute game files. We release prebuilt recompiled binaries that only run with the user's own GOG copy, verified by checksum. *(A design principle, not legal advice.)*
3. **Ask before installing anything**, with what it is and roughly how big.
4. Generated analysis data and generated C come from the copyrighted exe: local only, never committed or published.

## Project layout

| Path | What | Published? |
|---|---|---|
| `Installer/` | The user's GOG installer; `ExtractGame.sh` and the placeholder are tracked | Never (except those two) |
| `Game/` | Extracted game, read-only; `Game/Game.sha256` is our checksum list (git-ignored) | Never |
| `Saves/` | Everything the running game writes: saves, settings, profiles, `Registry.reg` (read before `Game/`) | Never |
| `Tools/Analysis/` | `Scripts/` (Python, shell), `Ghidra/Scripts/` (Java), `Ghidra/SKILL.md`, `Analyzer/` (Rust; its PE reader is shared), `FunctionNames.txt` | Yes |
| `Tools/Analysis/Output/`, `Tools/Analysis/Backup/` | Everything the analysis generates (Ghidra project, logs, exports) | Never |
| `Tools/Recompiler/` | The recompiler (Rust), `Design.md`, `TestRecompiler.sh` | Yes |
| `Tools/Bindings/` | Generates the committed `Source/Runtime/src/*_bindings.rs` (bindgen) | Yes |
| `Source/Native/` | Hand-written C: `include/guest.h`, exceptions, copied and generated code, memory guard, `hooks.txt`; tests in `tests/` | Yes |
| `Source/Runtime/` | The Rust runtime (builds `gorky17`), `TestRuntime.sh`, `GoldenRun.txt` | Yes |
| `BuildGame.sh` | Builds the game: recompile, compile, FFmpeg, runtime | Yes |
| `Build/` | Generated C (`Generated/`), objects, `gorky17`, FFmpeg, downloads, test outputs | Never |

The user does all commits. `.gitignore` excludes `Game/`, `Installer/`, `Saves/`, `Tools/Analysis/Output/`, `Tools/Analysis/Backup/`, `Build/` and `target/`.

**Commands:**
```bash
Installer/ExtractGame.sh                      # GOG installer in Installer/ → Game/ + checksum list (needs innoextract)
Tools/Analysis/Scripts/VerifyGame.sh          # proves Game/ is unchanged (526 files)
Tools/Analysis/Scripts/RebuildAnalysis.sh     # Ghidra project + stage reports, steps 1-7 (optional output folder)
Tools/Analysis/Scripts/RunReports.sh          # final reports, steps 8-14 and later studies (optional output folder)
./BuildGame.sh                                # the game, about 5 s (cargo --offline, no downloads)
Tools/Recompiler/TestRecompiler.sh            # recompiler tests (19 skipped without Rosetta)
Source/Runtime/TestRuntime.sh [group|all]     # runtime smoke test (~15 s); a group for what changed; all (~1 min)
```
**Playing while building:** `./BuildGame.sh` may run while a game is open. It copies the new program to `Build/gorky17.new` and renames it over `Build/gorky17` (atomic); the open game keeps the old file until it quits, and the next `Build/gorky17` starts the new one. Never overwrite the file in place (macOS kills the running game).
All checking scripts print `ok`/`DIFF` (or `skip`) per documented number (helper `Expect.sh`) and exit 1 on any difference. To re-test the analysis in a separate folder: both analysis scripts with `Tools/Analysis/Backup/RebuildTest`.

## Known facts

- **Game data:** English only; `Game/` has 526 files, 648 MB (incl. installer leftovers). `dat/` per location (`sprite.dat`, `other.dat`), `avi/` 15 `.asf` cutscenes, Miles Sound System DLLs, GOG's DirectDraw wrapper (`ddraw.dll`, `dxcfg.*`, not original).
- **`gorky17.exe`:** PE32, i386, MSVC C++ with the C runtime and libjpeg 6b linked statically; no packer. `.text` ≈1.0 MB at 0x401000 (file offset = address − 0x400000). C++ exceptions used (no RTTI). 149 imports: KERNEL32, USER32, GDI32, DDRAW (+ COM), Miles' 8 "quick" functions, DirectShow (videos), ADVAPI32 (registry). Source paths like `D:\Pro\Work\Gorky17\Core\Rdzen.cpp` help name modules (some Polish).
- **Graphics:** DirectDraw + Direct3D 6 at 640×480, 16-bit. Its "Software Renderer" option is the game's own rasterizer (span routines copied into `.data` and patched), which the port uses today.
- **This Mac:** Apple clang 21, Rust 1.99.1, Python 3.9.6, Homebrew with `innoextract` 1.9, `ghidra` 12.2, `openjdk@25` (keg-only). Check `brew info`/`brew deps` before proposing an install.

## How to run Ghidra here

General know-how: `Tools/Analysis/Ghidra/SKILL.md` (read it first). Gorky specifics:
```bash
export JAVA_HOME=/opt/homebrew/opt/openjdk@25/libexec/openjdk.jdk/Contents/Home
H=/opt/homebrew/opt/ghidra/libexec/support/analyzeHeadless
"$H" Tools/Analysis/Output/GhidraProject Gorky17 -process gorky17.exe -noanalysis -readOnly \
  -scriptPath Tools/Analysis/Ghidra/Scripts -postScript MyScript.java > Tools/Analysis/Output/Logs/MyScript.out 2>&1
```
- Project `Gorky17` in `Tools/Analysis/Output/GhidraProject/`, logs in `Tools/Analysis/Output/Logs/`. Use relative paths (the project path has a space).
- Re-import via `RebuildAnalysis.sh` (ask before deleting the Ghidra project). Afterwards run `VerifyGame.sh`.

---

## Decisions in force

One line each; the reasons (and the superseded decisions) are in `DECISIONS.md`, by date.

**Product and licensing**
- Static recompilation, not Wine or a new engine (2026-11-12). Prebuilt binaries that need the user's GOG files, checked by checksum (2026-11-13).
- Open source, probably MIT, our code only; LGPL code only as unmodified, dynamically linked libraries (2026-11-14).
- Last step: a Rust setup/launcher app (Phase 6), which also takes over the game's start-up choices (2026-11-13).

**Code and tools**
- Our tools are Rust (`iced-x86`); Java only for Ghidra scripts; Python for helpers (2026-11-12/13).
- Generated code is plain C; one 4 GB guest memory at original addresses; `void f(Cpu*)`; lazy flags; a dispatch table; x87 as `double`; exceptions resume through `setjmp`/`longjmp` in the 25 functions with try blocks (2026-11-13/14, `Design.md`).
- The MSVC C runtime and libjpeg are translated like game code (2026-11-13).
- The exception machinery is C, for good (`Source/Native/`); Rust is for the platform (2026-11-14).
- Generated C is never committed; custom code lives in committed files the build combines with it: override lists, hooks, names (2026-11-14).
- **Replacement hooks:** `Source/Native/hooks.txt`, kinds `entry` and `replace` (`rt_replaced` decides per call) (2026-11-15).
- Code the game copies (20 routines) or generates at run time (pixel converters) runs as hand-written C reading the patched values (2026-11-14/15).
- M6 dropped, no Unicorn; the recompiler is touched again only when the game shows a mistake (2026-11-14). Rosetta stays removed; its 19 checks skip (2026-11-14).
- Game functions get names in `Tools/Analysis/FunctionNames.txt` (2026-11-14). Bindings are generated by `Tools/Bindings` and committed (2026-11-14).

**Runtime**
- Files: `Game/` read-only; reads look in `Saves/` first; writes copy on write into `Saves/`; originals never deleted (2026-11-14). Registry in `Saves/Registry.reg` (REGEDIT4), seeded with the installer's values (2026-11-14).
- Reports Windows 98; the Windows layer is a stepping stone, replaced by Mac-native code in Phase 5 (2026-11-14).
- Window: winit owns the main thread, the game runs on its own thread; window events queue for `PeekMessageA` (2026-11-14). Any window size locked to 4:3 (no bars; lifted in full screen), picture 640×480 sharp bilinear (2026-11-15/16); width and position are remembered in `Saves/Registry.reg`, key `…\G17\Mac` (2026-11-16).
- Picture: the game's Software Renderer first, shown through Metal (B5G6R5 texture); Direct3D 6 on Metal is Phase 4b (2026-11-14).
- Input as Windows messages; deterministic runs play a frame-based script (`--input`); the golden run checks the pictures (2026-11-15).
- The loading spinner stays for at least 2 full turns (0.8 s) even when loading is done: hooks on `start_/stop_loading_animation`, `loading.rs` (2026-11-16).
- Runtime tests: a smoke test by default, groups by feature, `all` side by side; the full run only at the end of a larger change or when asked; no run plays the intros, the new game's cutscene ends after 3 s (`--skip-videos-after`) (2026-11-16).
- Deterministic clock (1 ms per reading); `Flip` waits for 60 Hz refreshes (2026-11-14/15).
- Game threads run one at a time, switching at `Sleep` or after a 20 ms slice (2026-11-15).
- Sound: Miles' quick API on our own mixer through `cpal` 0.18 (2026-11-15). Video: FFmpeg's libraries, unmodified, dynamic, minimal LGPL-only build; its source never enters the repo; called from our own Rust (2026-11-14).
- The driver dialog is answered automatically ("Software Renderer") (2026-11-14).
- The Mac's own cursor shows the game's cursor frames (`cursor.rs`); `--software-cursor` keeps the game's (2026-11-15).
- A left click on the battle panel while choosing a target (attack aim, items, steps: seven modes) cancels the mode and works as a plain click, except on a hero portrait in the unit modes: replacement hooks on their updates (`aim.rs`) (2026-11-16).
- The battle panel marks hero portraits as the inventory screen does: bars (inventory.spr frame 3, loaded by us on first use) when hero+0x24610 is set, plus grey when the points are below the limit. Hooks on `draw_portrait` (`f_0047d6e0`, state 2 to 3) and `draw_sprite_frame` (`f_0041b920`) in `portrait.rs` (2026-11-16).
- The item list panel (second button of the battle bar) shows its items in a grid, instead of four rows and a scroll bar: up to 4 entries the original's four rows, more five rows and a column per five entries, up to 6 columns (30 items); sorting unchanged, read column by column; the background is the game's frame 0 extended with mirrored tiles, no seams: replacement hooks on its update and draw (`item_list.rs`) (2026-11-16).
- Item tooltips show what the item does: a weapon "Pistol 15 DMG Lv.1" (damage red, level last) with a second row of the game's L/M/H shield icons and percentages (the numbers of the inventory's item box), a healing item "Name +30 HP" (cyan): replacement hooks on `item_tooltip_set` and `tooltip_draw` (`item_tooltip.rs`) (2026-11-16).
- A hero who leaves the party (flag at hero+0x24a40 goes 0 to 1 via `HERO_EnableEnumerate`/`SETHERO`) passes the items they own to the leader (lowest id in the party, Sullivan) by re-pointing item+0x354 (owner name); items in the hero's own special list (`hero_has_special_item` `f_00481f50`, e.g. Medusa's weapons) stay. Hook on `party_refresh` (`f_00481ce0`) in `party.rs` (2026-11-16; repro with the user's save: `Source/Runtime/ReproParty.sh`, Bt leaves, 11 items to Sullivan).
- The main menu has a "continue" button first when a numbered save exists (not in a running game's Escape menu): loads the newest `SaveGame\1-30.sav` by time (`continue_game.rs`, hook `build_main_menu` `f_004134e0`; 2026-11-16; repro `Source/Runtime/ReproContinue.sh`). With a save, "load" sits at y 296 in the repro scripts.
- Quick save: slot 31 (`SaveGame\31.sav`), first in the load and save menus, "continue" counts it; F5/Cmd+S saves, F9/Cmd+L loads, in the game screen only (saving where the Escape menu offers save); a top-left toast in the menu font, additive, fading. Calls the slot widget's own save and the load slot's click (`quick_save.rs`, hooks `debug_keys_update` `f_004201d0` and `tooltip_draw`; 2026-11-16; repro `Source/Runtime/ReproQuickSave.sh`). Slot 1 is now one row lower in the lists (y 299).
- The window holds the cursor while active and the game is played, free in the main and Escape menus (`trap.rs`, screen 0x53d0c8 = 3); `--free-cursor` (2026-11-15).

## Open questions

Answered ones are in `HISTORY.md`.
- [ ] Which DirectDraw/Direct3D methods does the Direct3D path use? The Software Renderer's are logged (R2); the rest comes with Phase 4b's logging.
- [ ] What does `renderapi\3df.cpp` do (3dfx/Glide leftovers?), and what does `f_0040d810`'s other branch (`f_0043e100`, no Direct3D call) draw with? Phase 4b.
- [ ] Does the Software Renderer path make other Direct3D calls while drawing (besides setup)?
- [ ] Formats of `sprite.dat`, `other.dat`, `r*.dat`, `adjust.kdt`.
- [ ] Does the game rely on x87 behaviour we don't emulate (24-bit precision set by Direct3D, `_statusfp`/`_clearfp`, NaN sign)? Watch control word and status reads.
- [ ] **Reference for comparing behaviour:** Wine or a Windows PC, and when? Until then the golden run only catches *changes*.
- [ ] **Which exe versions do the prebuilt binaries support?** Today one GOG English `gorky17.exe`.
- [ ] **Prebuilt binaries vs. "the game's code in another form":** decide before Phase 6. Fallback: build on the user's Mac (needs clang and `Functions.json`, today from Ghidra).

## Known bugs in the original game

Bugs in `gorky17.exe` itself. **The port keeps the original behaviour** (or stops with a clear message) until Phase 5b fixes them. Add every new find here.

| # | Where | What goes wrong | Found | How the port handles it now |
|---|---|---|---|---|
| 1 | `f_0041cc00`, the jump at 0x41cc09 | **Possible freeze during loading.** The main thread reads the loading thread's "busy drawing" byte (0x54c78c) once; if set, it jumps to itself forever (`while (busy) {}` on a plain variable). Hangs if a loading-screen frame is half drawn: rare | 2026-11-14, thread study (`ThreadStudy.py`, `Source/Runtime/RESULTS.md`) | Kept: threads take turns (2026-11-15), so it stays possible |
| 2 | 0x43d506 (copied code) | **Wrong routine patched.** The patcher of 0x43bd00 (`f_0043d880`) is applied to the copy of 0x43be40, which then runs (`f_0043a550`); four patches land on opcodes. Probably never runs (unconfirmed) | 2026-11-14, copied-code study (`analyzer code-copies`) | Stops with a fatal message if it ever runs (`rt_copied_code`) |
| 3 | `f_00410ef0` | **Thread handle leaked** (minor): one per loading screen, never closed | 2026-11-14, thread study | Kept (our handles cost nothing) |
| 4 | the game's own drawing (menu and some in-game screens) | **A 1-pixel black frame around the 640×480 picture.** On the load/menu screen the outermost row and column (rows 0 and 479, columns 0 and 639) are black; some screens have only a dark bottom row. Not our runtime: the game only locks the surface and draws itself, and an experiment (every untouched pixel magenta, the clear colour too) still gave black there, so the game writes it. Seen as a thin dark line at the window's edge. | 2026-11-16, the user's report; frames in `Source/Runtime/RESULTS.md` | Kept as drawn |

---

## Roadmap checklist

- [x] **Phase 0 — Setup** (2026-11-12/13)
- [x] **Phase 1 — Static analysis** (done 2026-11-13, verdict go): 8,351 functions, every byte of `.text` classified. `Tools/Analysis/RESULTS.md`; summary in `HISTORY.md`
- [x] **Phase 2 — Recompiler** (done 2026-11-14): M1–M5, M7 (M6 dropped); every instruction translates. `Tools/Recompiler/RESULTS.md`
- [x] **Phase 3 — Runtime in Rust** (done 2026-11-15): R0–R6, the game is playable. `Source/Runtime/RESULTS.md`; checklist in `HISTORY.md`

### Phase 4 — Playable
- [ ] Complete the game start to finish; fix crashes
- [ ] From Phase 3: the registry volumes (`mvolume`, `cvolume`, `vvolume`, `sound`); extend the golden run into the game; deterministic mode's rest (two complete runs print the same log); a speed measurement (frame time in menu and battle); optional: the Rosetta answer file (needs Rosetta once, ask first)
- [ ] The user's list in `TODO.md`
- [ ] Compare against a reference (open question)
- [ ] Saving and loading (in `Saves/`), settings kept between runs
- [ ] Mac app bundle (the setup flow itself is Phase 6)

### Phase 4b — Direct3D 6 on Metal (after the game is playable)
- [ ] Log what the Direct3D path calls: a Direct3D device with drawing stand-ins that only record
- [ ] Implement that subset (`IDirect3D3`, device, textures, Z-buffer, drawing) on Metal; surfaces become textures
- [ ] Compare with the Software Renderer's picture for the same scripted run
- [ ] Answer the open questions on `f_0040d810`/`f_0043e100` and `renderapi\3df.cpp`

### Phase 5 — Re-implement in Rust (after the game works)
- [ ] Swap a single recompiled function for a Rust one with the same interface, switchable for side-by-side testing
- [ ] Re-implement step by step where it pays off most (rendering, UI, file formats, game logic, combat); keep the game playable
- [ ] Name and document functions and classes as they are understood
- [ ] **End state: pure 64-bit.** Rewritten modules keep 64-bit Rust data and hand out 32-bit guest addresses at the border; leaf systems first, core game data last; the 4 GB guest block goes with the last recompiled function. Check: does the game write raw pointers into save files?
- [ ] Follow `Design.md` section 15 for Rust code between generated functions (`longjmp` may cross it: nothing needing cleanup, `extern "C-unwind"`, no panics across C)

### Phase 5b — Modding and new features
- [ ] Mod support on top of the Rust code
- [ ] Scaling, widescreen, modern controls, quality-of-life, gameplay additions
- [ ] Fix the known bugs of the original game, each switchable

### Phase 6 — Release (last step)
- [ ] **Setup and launcher app in Rust:** provide the game (GOG installer or folder), verify it by checksum, run it with the prebuilt binaries, offer the start-up choices (device and options)
- [ ] Packaging: app + prebuilt binaries + runtime; never game files or the exe
- [ ] FFmpeg: ship its license and credit, link to the exact upstream tarball and our build script; libraries stay dynamic
- [ ] Final check of what's distributed and how it's presented (credit the original developers, link to GOG)
- [ ] Signing and notarization (Developer ID); Apple Silicon only
- [ ] Settle the two release questions first (open questions)

### Option (undecided): web version via WebAssembly
Kept possible, not planned: keep one 32-bit guest address space, platform code behind one runtime layer, no reliance on real OS threads in the core, exception unwinding in our own runtime.

---

## Current status
*Updated 2026-11-16.* Earlier status lines are in `HISTORY.md`.
- **Done:** Phases 0–3. `Build/gorky17` is a native Mac program that **plays the game** (8,439 functions): videos with sound, menu, new game, dialogue, saving and loading, battles; the game's own Software Renderer in a resizable window or full screen, mouse, keyboard, sound.
- **Checks, all ok:** `RebuildAnalysis.sh` 29, `RunReports.sh` 179, `TestRecompiler.sh` 54 (19 skipped without Rosetta), `TestCopiedCode.sh` 59, `TestRuntime.sh` 7 (smoke) / 98 + the new `aim` group's 4 and `items` group's 4 (all, not rerun), `BuildFFmpeg.sh` 12.
- **Phase 4 so far:** any window size and full screen; skipping videos with any key or mouse click (made into Escape, user32.rs) and `--background` runs (used by tests and repros); replacement hooks (`hooks.txt`) and the Mac's own cursor showing the game's cursor frames; the cursor held inside the window during play; the loading spinner held for two full turns (0.8 s); a click on the battle panel cancels a target mode; the item list in columns. Not yet looked at by the user: full screen, real keys during videos, the Mac cursor, the cursor hold, the target-mode cancel (only the attack aim has a test; the six other modes are hooked the same way but never run).
- **Next:** the user's other fixes (`TODO.md`).
