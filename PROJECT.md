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
- Picture: **the game's Direct3D path on Metal is the default** (`--metal`, 2026-11-16); `--software` gives the game's own Software Renderer (the tests' pictures), shown through Metal as a B5G6R5 texture (2026-11-14).
- The UI is drawn at the mouse as it is now, the game's ticks stay at 30 a second (`ui_mouse.rs`, `--tick-mouse` for the original) (2026-11-16).
- The location's camera (battles too) is drawn between ticks: blended from the last two ticks' positions by the game's fraction, whole pixels, cuts not blended (`camera.rs`, `--tick-camera` for the original) (2026-11-17).
- Characters are drawn between ticks the same way: position and angle blended (`characters.rs`, `--tick-characters` for the original) (2026-11-17).
- Ammo taken from a chest is given to the hero even when the hero has no stack of it, instead of being lost (`chest_take.rs`, `--original-chests` for the original; known bug 5) (2026-11-17).
- Phase 4b in layers: the game's 640×480 drawing is the base, Direct3D draws on Metal at the window's size (4x MSAA, `--msaa`); Lock reads back, Unlock paints the changes in; perspective-correct (switchable); 2D upscaled by MetalFX (`--filter sharp|smooth`) (2026-11-16). Later: the background as a GPU plane (2026-11-16).
- Input as Windows messages; deterministic runs play a frame-based script (`--input`); the golden run checks the pictures (2026-11-15).
- The loading spinner stays for at least 2 full turns (0.8 s) even when loading is done: hooks on `start_/stop_loading_animation`, `loading.rs` (2026-11-16).
- Runtime tests: a smoke test by default, groups by feature, `all` side by side; the full run only at the end of a larger change or when asked; no run plays the intros, the new game's cutscene ends after 3 s (`--skip-videos-after`) (2026-11-16).
- Deterministic clock (1 ms per reading); `Flip` waits for 60 Hz refreshes (2026-11-14/15).
- Game threads run one at a time, switching at `Sleep` or after a 20 ms slice (2026-11-15).
- Sound: Miles' quick API on our own mixer through `cpal` 0.18 (2026-11-15). Video: FFmpeg's libraries, unmodified, dynamic, minimal LGPL-only build; its source never enters the repo; called from our own Rust (2026-11-14).
- The driver dialog is answered automatically: "Direct3D HAL", or "Software Renderer" with `--software` (2026-11-14/16).
- The Mac's own cursor shows the game's cursor frames (`cursor.rs`); `--software-cursor` keeps the game's (2026-11-15).
- A left click on the battle panel while choosing a target (attack aim, items, steps: seven modes) only cancels the mode (the panel does not act on that click; its buttons work from the next one), except on a hero portrait in the unit modes, which the game handles: replacement hooks on their updates (`aim.rs`) (2026-11-16, changed 2026-11-17: letting the panel act on the same click re-entered the mode and soft-locked, and pressed disabled buttons).
- Battle panel portraits marked as in the inventory (bars, grey below the point limit): hooks `draw_portrait` (`f_0047d6e0`) and `draw_sprite_frame` (`f_0041b920`), `portrait.rs` (2026-11-16).
- The battle bar's item list in a grid (5 rows, up to 6 columns, 30 items; up to 4 entries as the original), seamless mirrored background: hooks on its update and draw, `item_list.rs` (2026-11-16).
- Item tooltips show damage (red), level, the L/M/H shield row, or "+30 HP": hooks `item_tooltip_set`, `tooltip_draw`, `item_tooltip.rs` (2026-11-16).
- Closing the inventory with an item on the mouse puts it back in the bag instead of losing it: hook `inventory_close` (`f_0042dd70`), `inventory_close.rs`, `--original-inventory` for the original; known bug 6 (2026-11-17).
- A hero leaving the party gives their items to the leader, except their own special items (`hero_has_special_item` `f_00481f50`), the way the game's give does (ammo added to the leader's stack, `set_item_owner`, back to the bag): hook `party_refresh` (`f_00481ce0`), `party.rs`; repro `ReproParty.sh` (2026-11-16, give path 2026-11-17).
- Main menu "continue" (first, when a numbered save exists): loads the newest save; hook `build_main_menu` (`f_004134e0`), `continue_game.rs`; repro `ReproContinue.sh`; "load" at y 296 in repro scripts (2026-11-16).
- Quick save slot 31 (first in the lists; "continue" counts it): F5/Cmd+S, F9/Cmd+L in the game screen, a fading toast; hooks `debug_keys_update` (`f_004201d0`), `tooltip_draw`, `quick_save.rs`; repro `ReproQuickSave.sh`; slot 1 at y 299 (2026-11-16).
- The window holds the cursor while active and the game is played, free in the main and Escape menus (`trap.rs`, screen 0x53d0c8 = 3); `--free-cursor` (2026-11-15).

## Open questions

Answered ones are in `HISTORY.md`.
- [ ] What does `renderapi\3df.cpp` do (3dfx/Glide leftovers?), and what does `f_0040d810`'s other branch (`f_0043e100`, no Direct3D call) draw with? Phase 4b.
- [ ] Does the Software Renderer path make other Direct3D calls while drawing (besides setup)?
- [ ] Formats of `sprite.dat`, `other.dat`, `r*.dat`, `adjust.kdt`.
- [ ] Does the game rely on x87 behaviour we don't emulate (24-bit precision set by Direct3D, `_statusfp`/`_clearfp`, NaN sign)? Watch control word and status reads.
- [ ] **Items stuck in place 0 with an owner** (Napalm Launcher, a Tranquilizer, Matches in the user's saves; not in any list, position 0,0,0, gone after a location change): what puts them there? The user used the launcher in a battle; lead: the script command `Item_SetPlace` (`Source/Runtime/RESULTS.md`, "Missing weapons"). The user's slot 31 was repaired with `--repair-items` (`save_repair.rs`).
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
| 5 | `chest_take_items` (`f_004570c0`), the chest window's Take All / Take Selected | **Ammo can vanish when taken from a chest.** For an ammo stack (item kind 10) the code looks for the active hero's own stack of that item id (`find_owner_item_stack`, `f_0047d880`), adds the count if there is one, and then flags the chest's item deleted either way. A hero without a stack of that ammo (here Cole Sullivan and the 5 darts, id 0x4e) loses the whole count. Heroes normally have a zero-count stack of every ammo type (the other four had one for darts); Cole's was gone. How it went is **not determined**: it was there with count 5 in the older save (slot 1) and is gone in the quick save (the count dialog and the ammo-use code were read and neither deletes a stack) | 2026-11-16, the user's report (quick save, slot 31); item objects listed with a temporary study (the list at 0x63bcb8, next pointer +0x2c0, owner +0x354): before Take All 146 objects, after 143: the box's darts object gone, pistol ammo 4 + 2×6 became 16 on Cole's stack | **Fixed** (2026-11-17, `chest_take.rs`): ammo the hero has no stack for is given to the hero with its count; `--original-chests` keeps the loss. Not changed: the count dialog (`f_004b3630`) still needs a stack on both sides and does nothing otherwise (it cannot delete a stack) |
| 6 | `inventory_update` (`f_0042dec0`), the inventory screen | **An item held on the mouse vanishes when the inventory is closed.** Picking an item up sets its place to 0 (0x42e33a; held item at 0x5a5c18); a drop or a right click sets it back, but Escape closes the screen (`f_0042dd70`, which never looks at the held item), leaving it with its owner in place 0: in no list, not in the world, gone at the next location change. Exit is ignored while an item is held; `i` and Tab leave the screen open | 2026-11-17, the user's report (MacFadden's Uzi, saves 31 "quick save" and 2 "test"); reproduced on a copy of slot 31: Uzi picked up, Escape | **Fixed** (2026-11-17, `inventory_close.rs`): closing the screen first puts a held item back in the bag, as the right click does; `--original-inventory` keeps the loss. Probably also how the Napalm Launcher, a Tranquilizer and Matches went (Open questions) |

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
- [x] Census, layers decision, `direct3d.rs`, comparison, Metal the default (2026-11-16; details in `HISTORY.md`)
- [x] The camera and the characters drawn between ticks (step 1 of smooth scrolling; `camera.rs`, `characters.rs`, 2026-11-17)
- [ ] The background and scenery as a GPU plane (smooth panning and scrolling; the software picture jitters by whole pixels); it must carry the per-pixel depth picture, which hides characters behind scenery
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
- **Checks, all ok:** `RebuildAnalysis.sh` 29, `RunReports.sh` 191, `TestRecompiler.sh` 54 (19 skipped without Rosetta), `TestCopiedCode.sh` 59, `TestRuntime.sh` 7 (smoke) / 112 (all), `BuildFFmpeg.sh` 12.
- **Phase 4 so far:** window sizes and full screen, video skipping, `--background`, replacement hooks, the Mac cursor and cursor hold, the loading spinner, the user's fixes (`TODO.md`). Not yet looked at by the user: full screen, keys during videos, the Mac cursor, the cursor hold, the six untested target-mode cancels.
- **Phase 4b (2026-11-16):** the census, then Direct3D on Metal (`direct3d.rs`, the default since the same day; `--software` for the old picture): battle and menu drawn by the GPU at the window's size, 4x multisampling. The inventory's smear fixed; the UI follows the mouse every frame (the game's 30 ticks a second stay); characters no longer show in front of scenery at odd window sizes (the Z-buffer calibration answered exactly, `depth_calibration.rs`). `TestRuntime.sh all` 112 ok (new `direct3d` group).
- **2026-11-17:** the camera and the characters drawn between ticks (`camera.rs`, `characters.rs`): scenery and characters move on every frame instead of every other one (`Source/Runtime/RESULTS.md`, "The camera between ticks", "The characters between ticks"); the characters not yet seen by the user.
- **Next:** the user tries the camera and Metal on screen; then the background as a GPU plane (fractional camera positions).
