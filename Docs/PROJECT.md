# Gorky 17 for macOS — Project Guide

The plan, the decisions in force and open questions: short enough to read at the start of every session. Keep it that way: details go elsewhere and this file points to them.

**Where the rest lives:**
- `DECISIONS.md`: every decision with its full reason (also the superseded ones). New decisions get a row there and one line here.
- `HISTORY.md`: the finished phases (0–4b) and their checklists, the Phase 1 summary, answered questions, old status lines (the status section was removed 2026-11-23).
- `ANALYSIS.md` (Phase 1 steps, "Step N"), `RECOMPILER.md` (Phase 2, M1–M7), `RUNTIME.md` (Phase 3–4, R0–R6 and later): detailed results with every number. `DATAMINE.md`: the game's content from its files (locations, combat encounters, monsters, characters, dialogues, weapons, items), cut content marked: among it 9 weapons no script creates (a finished Revolver and Flare Gun whose ammo every hero carries as an empty stack), the Shoggoth, 3 dialogues never shown and 9 cutscenes never started.
- `PERFORMANCE.md`: what the port costs on the CPU and GPU now (Trabant battle: frame 11 → 5.5 ms unthrottled, GPU busy 8.7 → 6.6 ms, the CPU no longer waits for the GPU; the shadow pass is the largest part left), the changes made and how to measure it (`ProfileTrabant.sh`). Updated with every performance change.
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
| `README.md` | The project's introduction (the user writes it) | Yes |
| `Docs/` | `PROJECT.md` (this file), `TODO.md`, `DECISIONS.md`, `HISTORY.md` | Yes |
| `RunGame.sh` | Builds the game when anything changed, then runs `Build/gorky17` with the given options | Yes |
| `Source/BuildGame.sh` | Builds the game: recompile, compile, FFmpeg (the minimal LGPL build for the videos: once, then only when its version or settings change), runtime; skips what is up to date | Yes |
| `Tools/LinkWorktree.sh` | Prepares a git worktree to build and run the game | Yes |
| `Build/` | Generated C (`Generated/`), objects, `gorky17`, FFmpeg, downloads, test outputs | Never |

Agents commit their work to their worktree's branch; the user approves each branch before it is merged into `main`. When working directly on `main`, ask before committing. `.gitignore` excludes `Game/`, `Installer/`, `Saves/`, `Tools/Analysis/Output/`, `Tools/Analysis/Backup/`, `Build/` and `target/`.

**Commands:**
```bash
Tools/LinkWorktree.sh                         # in a git worktree only: links the main checkout's game, analysis output and Saves/
Installer/ExtractGame.sh                      # one GOG installer (any language) in Installer/ → Game/ + checksum list (needs innoextract)
Tools/Analysis/Scripts/VerifyGame.sh          # proves Game/ is unchanged (526 files)
Tools/Analysis/Scripts/RebuildAnalysis.sh     # Ghidra project + stage reports, steps 1-7 (optional output folder)
Tools/Analysis/Scripts/RunReports.sh          # final reports, steps 8-14 and later studies (optional output folder)
Source/BuildGame.sh                                # the game: under 1 s unchanged, ~3 s for one changed file, ~11 s from nothing (cargo --offline)
./RunGame.sh [options]                        # builds when anything changed, then runs Build/gorky17 (build log: Build/Logs/BuildGame.txt)
Tools/Recompiler/TestRecompiler.sh            # recompiler tests (19 skipped without Rosetta)
Source/Runtime/TestRuntime.sh [group|all]     # runtime smoke test (~15 s); a group for what changed; all (~1 min)
```
**Playing while building:** `Source/BuildGame.sh` may run while a game is open. It copies the new program to `Build/gorky17.new` and renames it over `Build/gorky17` (atomic); the open game keeps the old file until it quits, and the next `Build/gorky17` starts the new one. Never overwrite the file in place (macOS kills the running game).
**Git worktrees** (any folder): a fresh worktree has only tracked files: no game, analysis output, saves or `Build/`. Run `Tools/LinkWorktree.sh` there first: it links the main checkout's `Game/*`, `Soundtrack/*`, `Tools/Analysis/Output` and `Saves/` (the user's saves, shared so a playthrough can go on with a worktree's build; automated runs only read it). It also clones (APFS clones: the worktree's own copies, made instantly) the main checkout's `Build/Downloads`, `Build/FFmpeg`, `Build/Objects` and cargo's `target/` folders, so `Source/BuildGame.sh` reuses what still matches and the first build takes ~8 s instead of ~42 s (2026-11-24; nothing under `Build/` is linked since 2026-11-22). Analysis scripts run there write into the main `Tools/Analysis/Output` (a link). Paths in commands stay relative to the worktree's root (2026-11-19).
All checking scripts print `ok`/`DIFF` (or `skip`) per documented number (helper `Expect.sh`) and exit 1 on any difference. To re-test the analysis in a separate folder: both analysis scripts with `Tools/Analysis/Backup/RebuildTest`.

## Known facts

- **Game data:** one language per release (the installed one can vary, currently Polish; the tests do not depend on it); `Game/` has 526 files, 648 MB (incl. installer leftovers). GOG's Polish release has the same 526 paths and the same `gorky17.exe`; the language is in `dat/common/lang.dat` (dialogues, strings), `voice.dat` (speech), `sprite.dat`, `avi/autro.asf`, `manual.pdf`. `dat/` per location (`sprite.dat`, `other.dat`), `avi/` 15 `.asf` cutscenes, Miles Sound System DLLs, GOG's DirectDraw wrapper (`ddraw.dll`, `dxcfg.*`, not original).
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
- One language, no switching: `Installer/ExtractGame.sh` extracts one GOG release of any language (named when `Installer/` holds several), its language read from the installer (2026-11-22).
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
- **Builds are incremental, by contents:** `BuildGame.sh` recompiles only objects whose key (MD5 of compiler options, headers, C file) changed, and relinks `game.o`, `native.o` and the program only when their inputs changed; `RunGame.sh` builds, then runs. At the root only `RunGame.sh`, `AGENTS.md` (the instructions, formerly `CLAUDE.md`) and `README.md`; the project documents in `Docs/`; the script that builds the port in `Source/` (`Source/BuildGame.sh`, FFmpeg's build included: users who replace FFmpeg build their own without it), helpers in `Tools/` (`Tools/LinkWorktree.sh`) (2026-11-20).
- Changes are made only in git worktrees (own branch, own `Build/` started from clones of main's build results; `Game/`, `Saves/` and the analysis output linked from main), never in the main checkout; they land on `main` by rebase and fast-forward, no merge commits. Picture hashes are not committed: `TestRuntime.sh --baseline` compares with an earlier run (2026-11-22).
- Repository docs (`AGENTS.md`, `Docs/`) are generic, for any agent; tool-specific workflow lives in that tool's own memory or settings (2026-11-22).
- Agents commit their own work to their worktree's branch; the user approves a branch before it lands on `main`; on `main` itself, ask before committing. No status section in this file. Agents choose their own pace and way of reporting (2026-11-23).
- Game functions get names in `Tools/Analysis/FunctionNames.txt` (2026-11-14). Bindings are generated by `Tools/Bindings` and committed (2026-11-14).

**Runtime**
- Files: `Game/` read-only; reads look in `Saves/` first; writes copy on write into `Saves/`; originals never deleted (2026-11-14). Registry in `Saves/Registry.reg` (REGEDIT4), seeded with the installer's values (2026-11-14).
- Reports Windows 98; the Windows layer stays, parts are replaced by Mac-native code when a task needs it (2026-11-14, 2026-11-17).
- Window: winit owns the main thread, the game runs on its own thread; window events queue for `PeekMessageA` (2026-11-14). Any window size locked to 4:3 (no bars; lifted in full screen), picture 640×480 sharp bilinear (2026-11-15/16); width and position are remembered in `Saves/Registry.reg`, key `…\G17\Mac` (2026-11-16), and full screen too (`fullscreen`, `--windowed` overrides; 2026-11-18).
- Picture: **the game's Direct3D path on Metal is the default** (`--metal`, 2026-11-16); `--software` gives the game's own Software Renderer (the tests' pictures), shown through Metal as a B5G6R5 texture (2026-11-14).
- The UI is drawn at the mouse as it is now, the game's ticks stay at 30 a second (`ui_mouse.rs`, `--tick-mouse` for the original) (2026-11-16).
- The location's camera (battles too) is drawn between ticks: blended from the last two ticks' positions by the game's fraction, whole pixels, cuts not blended (`camera.rs`, `--tick-camera` for the original) (2026-11-17).
- Characters are drawn between ticks the same way: position and angle blended (`characters.rs`, `--tick-characters` for the original) (2026-11-17).
- Projectiles and effects are drawn between ticks too (`effects.rs`): the three draw functions that take an effect's point are hooked and blend any point the game keeps in the heap, and rules blend what the draws compute themselves (projectiles' base class, particle arrays, sparks, damage numbers, the enemies' moving attacks); sprite frames stay per tick; `--tick-effects` for the original (2026-11-23).
- A hit's blood sprays out of the wound as many small drops of different sizes and speeds (a jet, a mist that vanishes in the air, heavy drops near the body) instead of the original's few big circles, and the splats fade slowly over ten seconds: hooks `particle_hit_init` (`f_004ccbe0`), `particles_update`, `particles_draw`, `blood.rs`, the original runs first so the game's rand() is unchanged; `--original-blood`; repro `ReproBlood.sh`; RUNTIME.md "Blood sprayed out of a hit" (2026-11-23).
- The Software Renderer's slip at 0x43d506 (original-game bug 2: a translucent lit span patched by the wrong patcher, `patch_span_lit_ztest_stipple`) runs the right one, `patch_span_lit_stipple` (`span_patch.rs`; `--original-span-patch` for the original, which stops at the copy check) (2026-11-24).
- The location's zoom (Lucky's critical hits, scriptlet `ZOOM`) uses the game's own hardware zoom: stretch blits reported, its `Blt` drawn on Metal at the window's size with the picture's filter and the exact view; the zoom blended between ticks (`zoom.rs`, `camera.rs`; `--software-zoom` for the CPU zoom, `--tick-camera` for the tick's zoom) (2026-11-17).
- Widescreen: the game draws the location the screen's width, in full screen only (`widescreen.rs`; `--no-widescreen`, `--widescreen WIDTH` for tests); narrow maps zoomed to fit; the game's fixed 640s are recompiler patches (hooks.txt `width` lines); the battle panel is scaled to the width as the window's own layer (`--centred-hud` for 4:3's centred panel); popups, cutscene bars, game over, sounds, camera, tooltips, texts and fades follow the wide frame (2026-11-17/18); the dialogue box is moved per frame, so it follows a change of width mid-dialogue (2026-11-20); so are the turn texts and the battle summary, and a game over picture taken at another width is drawn centred (black beside) (2026-11-23). Done: the user played the game through in widescreen (2026-11-24). Each step's details: `HISTORY.md`, "Widescreen decisions in detail".
- The main menu's Locks that write nothing (the slots' pass outside load/save, the console) are skipped and its black border is a GPU clear: no shrink in the menu, GPU 11.3 → 2.0 ms a frame at 3.5x (`empty_locks.rs`, `--original-locks`) (2026-11-20). The border is no longer drawn at all: its lock is skipped with either renderer, `--original-border` brings it back (2026-11-25).
- Widescreen menu: the main and Escape menus wide in full screen, the background covering it with a slow pan, the logo centred (aside in load/save), items centred, mouse over the whole width (`wide_menu.rs`, `--original-menu`) (2026-11-19).
- The game's shadows (with `--no-shadow-maps`): texture 512² (`shadow_resolution.rs`, `--shadow-texture`), a soft edge growing from the feet (`shadow_penumbra.rs`, `--shadow-penumbra`); `--original-shadows` (2026-11-18/19).
- **Shadow maps are the default** (Direct3D path): characters shade themselves, each other and the scenery by its depth, lit by the shadows' light (smooth vertex normals), soft edge growing to the tip (`shadow_map.rs`; `--shadow-strength`, `--shadow-body`, `--no-shadow-maps` for the game's shadows with the soft edge, `--original-shadows`) (2026-11-19).
- **Smooth models are the default** (Direct3D path; `--no-smooth-models` or `--original-models` for the game's own): the characters' meshes drawn as curved surfaces (Loop subdivision since 2026-11-23, size kept, culled faces along the outline drawn too; `--smooth-method pn` for PN triangles), sharp edges (from 150°; 90° until 2026-11-23) rounded off over a narrow band that keeps the volume, corners kept a little softened, colours shaded smoothly across smooth and rounded edges; each edge cut by its length on screen; only heroes, fighters and the people and creatures among the animated scenery (thieves, hounds, soldiers, corpses, the singing mutant) and the pontoon and the exploding barrels (model `beczka`, its own 60°; the sphinx `sfinks` keeps 90°), other scenery and the weapons in their hands left alone (`smooth_models.rs`; `--smooth-level`, `--smooth-detail`, `--smooth-band-step`, `--smooth-round`, `--smooth-corner`, `--smooth-crease`, `--smooth-fill`, `--no-smooth-shading`, `--smooth-method`, `--smooth-steps`, `--smooth-keep`, `--wireframe-characters`) (2026-11-21; 150° and shading 2026-11-23).
- The 3D textures are upscaled 4x by MetalFX with mipmaps, once each has stayed the same for 2 frames (the shadow, rewritten every frame, never is); MetalFX gives colour only, so textures with alpha take it from the game's texture (`texture_upscale.rs`; `--texture-scale 1|2|4`, `--original-textures`) (2026-11-19).
- The 3D text (the `3d_msg` font: turn texts, floating battle texts) has sharp, smooth letter edges at any size: while `draw_menu_char` (`f_0047abe0`) draws, a texture with alpha is taken as a font; signed distance fields made from its own texels (the shape from alpha, the fill inset by the measured outline width) and its fill and outline colours are drawn with edges one screen pixel wide; the interface's pixel fonts stay as they are (the user's choice) (`text_edges.rs`, `--original-text-edges`) (2026-11-24). The fields are made ahead on other threads when the game makes a font (`menu_font_new` hooked, its textures loaded early) and at each loading screen, kept by the texels' hash: no stall at the first damage number (2026-11-25).
- GOG's soundtrack (`Soundtrack/`, the user's) plays instead of the game's music when present, scaled to the game's tracks' loudness (`soundtrack.rs`; `--soundtrack <folder>`, `--soundtrack-levels` for the mastered levels, `--original-music`) (2026-11-19).
- The facing arrows (turning a hero) pulse by game time, one step per tick blended between ticks, not per drawn frame (`facing_arrows.rs`, `--frame-arrows` for the original) (2026-11-17); drawn with a new smooth, symmetrical texture of our own in the game's style (`arrow_texture.rs`, `--original-arrows`) (2026-11-24).
- The screen shake counts down and jitters by game time, once per tick blended between ticks, not per drawn frame (`screen_shake.rs`, `--frame-shake` for the original) (2026-11-24).
- Ammo taken from a chest is given to the hero even when the hero has no stack of it, instead of being lost (`chest_take.rs`, `--original-chests` for the original; `RUNTIME.md, "Darts vanish when taken from a chest"`) (2026-11-17).
- Phase 4b in layers: the game's 640×480 drawing is the base, Direct3D draws on Metal at the window's size (4x MSAA, `--msaa`); Lock reads back, Unlock paints the changes in; perspective-correct (switchable); 2D upscaled by MetalFX (`--filter sharp|smooth`) (2026-11-16). Later: the background as a GPU plane (2026-11-16).
- The window has its own Metal queue, in step with the game's through two shared events (`ready`, `done`); the game never waits for the window (`display.rs`, direct3d.rs `flip`) (2026-11-17).
- With MetalFX (the default) only the location's background and the main menu are upscaled by MetalFX; the interface (over the 3D scene, other screens) uses the sharp filter (`paint_filter`) (2026-11-17).
- An Unlock paints only the pixels the twin doesn't show yet (`direct3d.rs`, `Target::painted`/`drawn`; `--paint-all` for the old painting) (2026-11-17).
- Render scale: the twins can be smaller than the window's picture (`--render-scale auto|off|RATIO|HEIGHTp`, default auto: about 1440 high, 960 in Low Power Mode; `render_scale.rs`), upscaled bicubic by the window's present pass, with the location's interface drawn as a native-resolution layer over it (in widescreen the battle panel is already such a layer, `widescreen.rs` `draw_scaled`); `--metal-scale` keeps its twin size unless a render scale is asked for (2026-11-25).
- Input as Windows messages; deterministic runs play a frame-based script (`--input`); the golden run checks the pictures (2026-11-15).
- Video skip: one press of any key or mouse button skips all the start-up videos, straight to the main menu; in-game cinematics skip with Escape only (`video_skip.rs`; `--original-video-skip`) (2026-11-22; was one video at a time, 2026-11-19).
- The loading spinner stays for at least 2 full turns (0.8 s) even when loading is done: hooks on `start_/stop_loading_animation`, `loading.rs` (2026-11-16).
- Runtime tests: a smoke test by default, groups by feature, `all` side by side; the full run only at the end of a larger change or when asked; no run plays the intros, the new game's cutscene ends after 3 s (`--skip-videos-after`) (2026-11-16).
- Deterministic clock (1 ms per reading); `Flip` waits for 60 Hz refreshes (2026-11-14/15); in real time for the display's own refreshes through a display link (`vsync.rs`; the 60 Hz timer when the display isn't pacing, deterministic runs and `--timer-flip`); in the Mac's Low Power Mode (or `--low-power`) the link asks for 60 a second, and Direct3D draws without multisampling and with the sharp filter (2026-11-17); the menus (screen 3 and the start-up) ask the link for 60 a second too (2026-11-24); otherwise at most 120 a second (`MAX_FPS`, 2026-11-25); a visible window that is not the active one keeps the game running at 10 frames a second with the sound faded out, a hidden one pauses it and fades the sound (`--keep-background-rate` keeps the rate) (2026-11-23).
- Game threads run one at a time, switching at `Sleep` or after a 20 ms slice (2026-11-15).
- Sound: Miles' quick API on our own mixer through `cpal` 0.18 (2026-11-15). Video: FFmpeg's libraries, unmodified, dynamic, minimal LGPL-only build; its source never enters the repo; called from our own Rust (2026-11-14). The cinematics (640×180, drawn line-doubled; not interlaced) and the start-up videos topware and logo (drawn 1:1, 2026-11-19) are shown by the window as a video layer at their own shape, as wide as the screen, upscaled by MetalFX, the frame's caption around it (`display.rs` `VideoPicture`; `--original-video-lines`, `--video-filter`) (2026-11-18). Its picture is deblocked and denoised first (look-ahead over 3 pictures each side, then non-local means) and given fine grain after MetalFX (`--video-deblock`, `--video-lookahead`, `--video-nlmeans`, `--video-grain`) (2026-11-19).
- The driver dialog is answered automatically: "Direct3D HAL", or "Software Renderer" with `--software` (2026-11-14/16).
- The Mac's own cursor shows the game's cursor frames (`cursor.rs`); `--software-cursor` keeps the game's (2026-11-15).
- A left click on the battle panel while choosing a target (attack aim, items, steps: seven modes) only cancels the mode (the panel does not act on that click; its buttons work from the next one), except on a hero portrait in the unit modes, which the game handles: replacement hooks on their updates (`aim.rs`) (2026-11-16, changed 2026-11-17: letting the panel act on the same click re-entered the mode and soft-locked, and pressed disabled buttons).
- Battle panel portraits marked as in the inventory (bars, grey below the point limit): hooks `draw_portrait` (`f_0047d6e0`) and `draw_sprite_frame` (`f_0041b920`), `portrait.rs` (2026-11-16).
- The battle bar's item list in a grid (5 rows, up to 6 columns, 30 items; up to 4 entries as the original), seamless mirrored background: hooks on its update and draw, `item_list.rs` (2026-11-16); weapons with charges show the battle panel's battery and count in their cell (2026-11-17); the bottom border's corner kept at the left edge (2026-11-18).
- Item tooltips show damage (red), level, the L/M/H shield row, or "+30 HP": hooks `item_tooltip_set`, `tooltip_draw`, `item_tooltip.rs` (2026-11-16).
- Closing the inventory with an item on the mouse puts it back in the bag instead of losing it: hook `inventory_close` (`f_0042dd70`), `inventory_close.rs`, `--original-inventory` for the original; `RUNTIME.md, "An item held on the mouse vanishes when the inventory closes"` (2026-11-17).
- The battle panel's item list stays open when the active hero changes, refilled with the new hero's items: hook `panel_hero_changed` (`f_004b2c30`), `panel_hero.rs`, `--original-item-list-switch` for the original; repro input `ItemListSwitch.txt` (2026-11-22).
- The interface panel hidden with Space comes back by itself when a battle or cutscene starts or ends and after a location loads: `hud_restore.rs` (hooks on `draw_screen` and `stop_loading_animation`), `--original-hud` for the original; repro `ReproHud.sh` (2026-11-22).
- Out of battle, after an item is used on a hero (bandages), the hero's next item of the same kind stays picked and in the hand; battles keep the original (a use there is the hero's action for the turn): hook `use_item_mode_update` (`f_00450af0`), `item_reuse.rs`, `--original-item-use`; repro `ReproItemReuse.sh` (2026-11-23).
- A hero leaving the party gives their items to the leader, except Medusa, who gives nothing (only her own attacks; 2026-11-19), the way the game's give does (ammo added to the leader's stack, `set_item_owner`, back to the bag): hook `party_refresh` (`f_00481ce0`), `party.rs`; repro `ReproParty.sh` (2026-11-16, give path 2026-11-17). A hero deleted while in the party (MacFadden's death cutscene, `DELETEOBJECT`) hands them over too: hook `world_object_remove` (`f_00431ce0`); repro `ReproMacFadden.sh` (2026-11-19).
- Main menu "continue" (first, when a numbered save exists): loads the newest save; hook `build_main_menu` (`f_004134e0`), `continue_game.rs`; repro `ReproContinue.sh`; "load" at y 296 in repro scripts (2026-11-16).
- Quick save slot 31 (first in the lists; "continue" counts it): F5/Cmd+S, F9/Cmd+L in the game screen, a fading toast; hooks `debug_keys_update` (`f_004201d0`), `tooltip_draw`, `quick_save.rs`; repro `ReproQuickSave.sh`; slot 1 at y 299 (2026-11-16).
- The window holds the cursor while active and the game is played, free in the main and Escape menus (`trap.rs`, screen 0x53d0c8 = 3); `--free-cursor` (2026-11-15).
- The developer console opens with F11 or the ` ~ key without the developer switch, the rest of the developer mode (letter keys, game log) stays off: hook `console_keys_update` (`f_00417d20`), `console.rs`, `--original-console` for the original; `RUNTIME.md`, "The developer console" (2026-11-24, the user's wish).
- Our console command `fps` (registered like the game's, `fps_overlay.rs`; `--fps` from the start) shows a timing overlay in the window's top right corner: frames a second, ms (longest), the game thread's CPU time (the program's CPU %), GPU time (its usage %); `fps game` toggles the game's own counter (the variable `fps`, which our command hides); `RUNTIME.md`, "The fps overlay" (2026-11-24, the user's wish).

## Open questions

Answered ones are in `HISTORY.md`.
- [ ] What does `renderapi\3df.cpp` do (3dfx/Glide leftovers?), and what does `f_0040d810`'s other branch (`f_0043e100`, no Direct3D call) draw with? 
- [ ] Does the Software Renderer path make other Direct3D calls while drawing (besides setup)?
- [ ] Formats of `sprite.dat`, `other.dat`, `r*.dat`, `adjust.kdt`.
- [ ] Does the game rely on x87 behaviour we don't emulate (24-bit precision set by Direct3D, `_statusfp`/`_clearfp`, NaN sign)? Watch control word and status reads.
- [ ] **Items stuck in place 0 with an owner** (Napalm Launcher, a Tranquilizer, Matches in the user's saves; not in any list, position 0,0,0, gone after a location change): what puts them there? The user used the launcher in a battle; lead: the script command `Item_SetPlace` (`RUNTIME.md`, "Missing weapons"), or closing the inventory with the item on the mouse (fixed 2026-11-17, `inventory_close.rs`). The user's slot 31 was repaired with `--repair-items` (`save_repair.rs`).
- [ ] **Reference for comparing behaviour:** Wine or a Windows PC, and when? Until then the golden run only catches *changes*.
- [ ] **Which exe versions do the prebuilt binaries support?** Today one GOG `gorky17.exe`, the same in the English and Polish releases (2026-11-22).
- [ ] **Prebuilt binaries vs. "the game's code in another form":** decide before release. Fallback: build on the user's Mac (needs clang and `Functions.json`, today from Ghidra).
