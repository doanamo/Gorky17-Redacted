# Gorky 17 for macOS — Project Guide

The plan, the decisions in force, open questions and the current status: short enough to read at the start of every session. Keep it that way: details go elsewhere and this file points to them.

**Where the rest lives:**
- `DECISIONS.md`: every decision with its full reason (also the superseded ones). New decisions get a row there and one line here.
- `HISTORY.md`: the finished phases (0–4b) and their checklists, the Phase 1 summary, answered questions, old status lines.
- `Tools/Analysis/RESULTS.md` (Phase 1 steps, "Step N"), `Tools/Recompiler/RESULTS.md` (Phase 2, M1–M7), `Source/Runtime/RESULTS.md` (Phase 3–4, R0–R6 and later): detailed results with every number.
- `Tools/Recompiler/Design.md`: the recompiler's design (section 15: rules for Rust code between generated functions). `Tools/Analysis/Ghidra/SKILL.md`: general Ghidra know-how. `TODO.md`: the work list: the user's fixes and ideas, the bugs of the port and of the original game.

---

## Goal

Make a legally bought copy of **Gorky 17** (1999, Metropolis Software; GOG release) run **natively on macOS (Apple Silicon)**, then make it run better, look better and gain features. In this order:
1. **Static recompilation:** `gorky17.exe`'s x86 code → C → clang; Windows parts (Win32, DirectDraw, Miles, video) replaced by our **runtime in Rust**.
2. **Get the game fully working** this way (done: Phases 0–4).
3. **Improve it, fix it and add features by progressive hooking:** a game function is replaced (Rust or C, `Source/Native/hooks.txt`) when a change needs it; no wholesale re-implementation. Free-form tasks from `TODO.md`.
4. **Release** (the release tasks are in `TODO.md`, Release).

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
- Last step: a Rust setup/launcher app (at release), which also takes over the game's start-up choices (2026-11-13).

**Code and tools**
- Our tools are Rust (`iced-x86`); Java only for Ghidra scripts; Python for helpers (2026-11-12/13).
- Generated code is plain C; one 4 GB guest memory at original addresses; `void f(Cpu*)`; lazy flags; a dispatch table; x87 as `double`; exceptions resume through `setjmp`/`longjmp` in the 25 functions with try blocks (2026-11-13/14, `Design.md`).
- The MSVC C runtime and libjpeg are translated like game code (2026-11-13).
- The exception machinery is C, for good (`Source/Native/`); Rust is for the platform (2026-11-14).
- Generated C is never committed; custom code lives in committed files the build combines with it: override lists, hooks, names (2026-11-14).
- **Replacement hooks:** `Source/Native/hooks.txt`, kinds `entry` and `replace` (`rt_replaced` decides per call) (2026-11-15).
- **No re-implementation plan:** the game stays recompiled C; fixes, features and mods come by progressive hooking. Bugs of the original game go in `TODO.md`; each fix keeps an `--original-…` switch. Phase 4 and 4b are complete; work is free-form from `TODO.md` (2026-11-17).
- Code the game copies (20 routines) or generates at run time (pixel converters) runs as hand-written C reading the patched values (2026-11-14/15).
- M6 dropped, no Unicorn; the recompiler is touched again only when the game shows a mistake (2026-11-14). Rosetta stays removed; its 19 checks skip (2026-11-14).
- Game functions get names in `Tools/Analysis/FunctionNames.txt` (2026-11-14). Bindings are generated by `Tools/Bindings` and committed (2026-11-14).

**Runtime**
- Files: `Game/` read-only; reads look in `Saves/` first; writes copy on write into `Saves/`; originals never deleted (2026-11-14). Registry in `Saves/Registry.reg` (REGEDIT4), seeded with the installer's values (2026-11-14).
- Reports Windows 98; the Windows layer stays, parts are replaced by Mac-native code when a task needs it (2026-11-14, 2026-11-17).
- Window: winit owns the main thread, the game runs on its own thread; window events queue for `PeekMessageA` (2026-11-14). Any window size locked to 4:3 (no bars; lifted in full screen), picture 640×480 sharp bilinear (2026-11-15/16); width and position are remembered in `Saves/Registry.reg`, key `…\G17\Mac` (2026-11-16), and full screen too (`fullscreen`, `--windowed` overrides; 2026-11-18).
- Picture: **the game's Direct3D path on Metal is the default** (`--metal`, 2026-11-16); `--software` gives the game's own Software Renderer (the tests' pictures), shown through Metal as a B5G6R5 texture (2026-11-14).
- The UI is drawn at the mouse as it is now, the game's ticks stay at 30 a second (`ui_mouse.rs`, `--tick-mouse` for the original) (2026-11-16).
- The location's camera (battles too) is drawn between ticks: blended from the last two ticks' positions by the game's fraction, whole pixels, cuts not blended (`camera.rs`, `--tick-camera` for the original) (2026-11-17).
- Characters are drawn between ticks the same way: position and angle blended (`characters.rs`, `--tick-characters` for the original) (2026-11-17).
- The location's zoom (Lucky's critical hits, scriptlet `ZOOM`) uses the game's own hardware zoom: stretch blits reported, its `Blt` drawn on Metal at the window's size with the picture's filter and the exact view; the zoom blended between ticks (`zoom.rs`, `camera.rs`; `--software-zoom` for the CPU zoom, `--tick-camera` for the tick's zoom) (2026-11-17).
- Widescreen (in progress): the game draws the location the screen's width; per-frame active width through Lock, projection, renderer width and 3D centre; `camera_update_view` replaced (`widescreen.rs`, `--widescreen WIDTH` for tests; full screen only, later) (2026-11-17). Maps narrower than the screen (10 battles are 640 wide) are zoomed to fit with a base zoom inside the game's own zoom (`sync_zoom`, `zoom_to` hook) (2026-11-18). Shown in full screen only: surfaces as wide as the widest display, frames of the full screen's shape, 640 in a window; window and Metal show the frame's first columns (`--no-widescreen`) (2026-11-18). The game's fixed 640s for the mouse are recompiler patches (hooks.txt `width` lines, `rt_frame_extra`) (2026-11-18). The interface is centred as in 4:3: the battle panel's draw and mouse functions run shifted by half the extra width (`widescreen::interface`); other screens are 640 frames shown centred (2026-11-18). Shadows (the shadow cells spread over the frame) and the fades between locations (width patches with multipliers `x2`/`x960`) are wide too (2026-11-18). The strips beside the centred panel are rows of its small buttons, closed (`panel_sides`), covering the rows below the map that the panel hid in 4:3 (2026-11-18); now `--centred-hud`: by default the panel, with a closed button each side, is scaled to the width (a 718 scratch picture scaled on, and drawn sharply by the window as its own layer; the mouse mapped back) and the camera's limit below the map scales with it (2026-11-18). The panel's side popups (weapon skills, stats) are drawn apart, unscaled, at the frame's left and right edges, their updates given the frame's mouse (2026-11-18). The level-up screen (the stats popup as the mode) is drawn moved so it comes from the frame's edge and ends centred (`level_up_draw`; `--level-up FRAME` to see it) (2026-11-18). The cutscene letterbox bars span the frame (two width patches; `--panorama FRAME` to see them) (2026-11-18). The game over screen's still is copied as wide as the frame into a buffer for the widest frame, its texts centred (`game_over_start`, `game_over_text`; `--game-over FRAME`) (2026-11-18). The squeeze's sprite no longer shows beside the loading spinner (`before_loading`) (2026-11-18). Positional sounds use the wide frame's centre and half width (`sound_centre`) (2026-11-18). The walking camera centres the character in the wide frame (`camera_centre_sync`), and so do the game's camera glides and the scriptlet's camera jump (`camera_move`) (2026-11-18). Tooltips, cursor text and the game's own cursor show over the scaled panel (`over_panel`: holes in the window's panel layer) (2026-11-18). The battle summary is centred and the cross-fade after it reads the wide pictures (2026-11-18). The turn texts and the dialogue box are centred (`screen_message_init`, `dialogue_load`) (2026-11-18). The level-up screen centres its card and slides out without lingering (2026-11-18). On Metal, Direct3D geometry ending inside the picture's two outermost pixels is extended to its border (no light line along the main menu's edges) (2026-11-18).
- Shadows (Direct3D path) at 1024 × 1024 instead of the game's 256 × 256 (`shadow_resolution.rs`; `--shadow-texture 256|512|1024`, `--original-shadows`); textures upload only changed rows, so it costs no more (2026-11-18).
- The facing arrows (turning a hero) pulse by game time, one step per tick blended between ticks, not per drawn frame (`facing_arrows.rs`, `--frame-arrows` for the original) (2026-11-17).
- Ammo taken from a chest is given to the hero even when the hero has no stack of it, instead of being lost (`chest_take.rs`, `--original-chests` for the original; original-game bug 5 in `TODO.md`) (2026-11-17).
- Phase 4b in layers: the game's 640×480 drawing is the base, Direct3D draws on Metal at the window's size (4x MSAA, `--msaa`); Lock reads back, Unlock paints the changes in; perspective-correct (switchable); 2D upscaled by MetalFX (`--filter sharp|smooth`) (2026-11-16). Later: the background as a GPU plane (2026-11-16).
- The window has its own Metal queue, in step with the game's through two shared events (`ready`, `done`); the game never waits for the window (`display.rs`, direct3d.rs `flip`) (2026-11-17).
- With MetalFX (the default) only the location's background and the main menu are upscaled by MetalFX; the interface (over the 3D scene, other screens) uses the sharp filter (`paint_filter`) (2026-11-17).
- An Unlock paints only the pixels the twin doesn't show yet (`direct3d.rs`, `Target::painted`/`drawn`; `--paint-all` for the old painting) (2026-11-17).
- Input as Windows messages; deterministic runs play a frame-based script (`--input`); the golden run checks the pictures (2026-11-15).
- The loading spinner stays for at least 2 full turns (0.8 s) even when loading is done: hooks on `start_/stop_loading_animation`, `loading.rs` (2026-11-16).
- Runtime tests: a smoke test by default, groups by feature, `all` side by side; the full run only at the end of a larger change or when asked; no run plays the intros, the new game's cutscene ends after 3 s (`--skip-videos-after`) (2026-11-16).
- Deterministic clock (1 ms per reading); `Flip` waits for 60 Hz refreshes (2026-11-14/15); in real time for the display's own refreshes through a display link (`vsync.rs`; the 60 Hz timer when the display isn't pacing, deterministic runs and `--timer-flip`); in the Mac's Low Power Mode (or `--low-power`) the link asks for 60 a second, and Direct3D draws without multisampling and with the sharp filter (2026-11-17).
- Game threads run one at a time, switching at `Sleep` or after a 20 ms slice (2026-11-15).
- Sound: Miles' quick API on our own mixer through `cpal` 0.18 (2026-11-15). Video: FFmpeg's libraries, unmodified, dynamic, minimal LGPL-only build; its source never enters the repo; called from our own Rust (2026-11-14).
- The driver dialog is answered automatically: "Direct3D HAL", or "Software Renderer" with `--software` (2026-11-14/16).
- The Mac's own cursor shows the game's cursor frames (`cursor.rs`); `--software-cursor` keeps the game's (2026-11-15).
- A left click on the battle panel while choosing a target (attack aim, items, steps: seven modes) only cancels the mode (the panel does not act on that click; its buttons work from the next one), except on a hero portrait in the unit modes, which the game handles: replacement hooks on their updates (`aim.rs`) (2026-11-16, changed 2026-11-17: letting the panel act on the same click re-entered the mode and soft-locked, and pressed disabled buttons).
- Battle panel portraits marked as in the inventory (bars, grey below the point limit): hooks `draw_portrait` (`f_0047d6e0`) and `draw_sprite_frame` (`f_0041b920`), `portrait.rs` (2026-11-16).
- The battle bar's item list in a grid (5 rows, up to 6 columns, 30 items; up to 4 entries as the original), seamless mirrored background: hooks on its update and draw, `item_list.rs` (2026-11-16); weapons with charges show the battle panel's battery and count in their cell (2026-11-17); the bottom border's corner kept at the left edge (2026-11-18).
- Item tooltips show damage (red), level, the L/M/H shield row, or "+30 HP": hooks `item_tooltip_set`, `tooltip_draw`, `item_tooltip.rs` (2026-11-16).
- Closing the inventory with an item on the mouse puts it back in the bag instead of losing it: hook `inventory_close` (`f_0042dd70`), `inventory_close.rs`, `--original-inventory` for the original; original-game bug 6 in `TODO.md` (2026-11-17).
- A hero leaving the party gives their items to the leader, except their own special items (`hero_has_special_item` `f_00481f50`), the way the game's give does (ammo added to the leader's stack, `set_item_owner`, back to the bag): hook `party_refresh` (`f_00481ce0`), `party.rs`; repro `ReproParty.sh` (2026-11-16, give path 2026-11-17).
- Main menu "continue" (first, when a numbered save exists): loads the newest save; hook `build_main_menu` (`f_004134e0`), `continue_game.rs`; repro `ReproContinue.sh`; "load" at y 296 in repro scripts (2026-11-16).
- Quick save slot 31 (first in the lists; "continue" counts it): F5/Cmd+S, F9/Cmd+L in the game screen, a fading toast; hooks `debug_keys_update` (`f_004201d0`), `tooltip_draw`, `quick_save.rs`; repro `ReproQuickSave.sh`; slot 1 at y 299 (2026-11-16).
- The window holds the cursor while active and the game is played, free in the main and Escape menus (`trap.rs`, screen 0x53d0c8 = 3); `--free-cursor` (2026-11-15).

## Open questions

Answered ones are in `HISTORY.md`.
- [ ] What does `renderapi\3df.cpp` do (3dfx/Glide leftovers?), and what does `f_0040d810`'s other branch (`f_0043e100`, no Direct3D call) draw with? 
- [ ] Does the Software Renderer path make other Direct3D calls while drawing (besides setup)?
- [ ] Formats of `sprite.dat`, `other.dat`, `r*.dat`, `adjust.kdt`.
- [ ] Does the game rely on x87 behaviour we don't emulate (24-bit precision set by Direct3D, `_statusfp`/`_clearfp`, NaN sign)? Watch control word and status reads.
- [ ] **Items stuck in place 0 with an owner** (Napalm Launcher, a Tranquilizer, Matches in the user's saves; not in any list, position 0,0,0, gone after a location change): what puts them there? The user used the launcher in a battle; lead: the script command `Item_SetPlace` (`Source/Runtime/RESULTS.md`, "Missing weapons"). The user's slot 31 was repaired with `--repair-items` (`save_repair.rs`).
- [ ] **Reference for comparing behaviour:** Wine or a Windows PC, and when? Until then the golden run only catches *changes*.
- [ ] **Which exe versions do the prebuilt binaries support?** Today one GOG English `gorky17.exe`.
- [ ] **Prebuilt binaries vs. "the game's code in another form":** decide before release. Fallback: build on the user's Mac (needs clang and `Functions.json`, today from Ghidra).

---

## Current status
*Updated 2026-11-17.* Earlier status lines are in `HISTORY.md`.
- **Done:** Phases 0–4 and 4b. `Build/gorky17` plays the game natively: Direct3D on Metal by default (`--software` for the game's own renderer), resizable window and full screen, Mac cursor, sound and video, smooth camera and characters, quick save, "continue", and the user's fixes.
- **Checks, all ok (last full runs):** `RebuildAnalysis.sh` 29, `RunReports.sh` 196, `TestRecompiler.sh` 54 (19 skipped without Rosetta), `TestCopiedCode.sh` 59, `TestRuntime.sh` 7 (smoke) / 112 (all), `BuildFFmpeg.sh` 12.
- **Next:** free-form tasks from `TODO.md` (bugs first, then features); not yet seen on screen by the user: the characters between ticks, the facing arrows' speed, full screen, keys during videos, the six untested target-mode cancels.
