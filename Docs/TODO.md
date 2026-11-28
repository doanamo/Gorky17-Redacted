# TODO

Future tasks to consider. Not a plan: just things worth remembering.
Kept separate from `PROJECT.md` so it stays out of the working context.

## How tasks are filed

There are two kinds of task:

- **Tasks** (ideas and improvements) are grouped into sections by **category**.
- **Bugs** (something broken in the current game or port) have their own section at the top, so they stand out. Each bug is also tagged with the category it belongs to.

Each task is one list line with its **priority** in brackets at the end:

`- Task description [Priority]`

Bugs add their category before the priority:

`- Bug description [Category · Priority]`

A finished task or bug is removed (git keeps it).

A category gets a section only while it has an entry: add the section (in the order above) when its first task is filed, and remove it when its last one is done. Long sections are split into `###` groups by topic.

**Categories** (the tools follow the folders in `PROJECT.md`, "Project layout"; the port's own work is split by topic):

- **Analysis**: Ghidra work and analysis helpers (`Tools/Analysis/`)
- **Recompiler**: the Rust recompiler (`Tools/Recompiler/`)
- **Bindings**: the generated library bindings (`Tools/Bindings/`)
- **Native**: hand-written C (`Source/Native/`)
- **Bridge**: the layer between the generated C and the runtime (`Source/Bridge/`), and porting runtime modules onto it
- **Runtime**: the Rust runtime (`Source/Runtime/`) itself; what it changes in the game goes in the sections below
- **Verify**: the runtime tests, input scripts, repros and measurement runs (`Source/Verify/`)
- **Graphics**: how the game looks: rendering, widescreen, models, shadows, filters, the video layer
- **Frame rate**: drawing faster than the game's 30 ticks a second, and what moves between ticks
- **Interface**: menus, panels, text, tooltips, the mouse and the trackpad
- **Gameplay**: new features and changes to how the game plays
- **Balance**: numbers in the game's rules (weapons, stats, status effects, enemies)
- **Settings**: the game's options, where they are kept, and applying them
- **Optimisation**: CPU, GPU and power cost
- **Process**: docs, scripts, and how we work
- **Release**: packaging and publishing the port

**Priorities:**

- **High**: blocks the current phase, or the game cannot run or be verified without it
- **Medium**: improves the current phase, but nothing waits on it
- **Low**: a later idea, or only worth doing once everything else is done

Priorities are my best estimate from the task itself. Change any tag if you disagree.

## Bugs

### In the original game

Bugs in `gorky17.exe` itself (how fixes are made: `PROJECT.md`, Conventions). Numbers stay as they were, since code and `RUNTIME.md` refer to them; a fixed bug is removed and its number not reused. Add every new find here.

- **1. Possible freeze during loading** (`f_0041cc00`, the jump at 0x41cc09): the main thread reads the loading thread's "busy drawing" byte (0x54c78c) once; if set, it jumps to itself forever (`while (busy) {}` on a plain variable). Hangs if a loading-screen frame is half drawn: rare (`ThreadStudy.py`, `RUNTIME.md`). Kept: threads take turns, so it stays possible [Runtime · Low]

### Improvements to the original game

Things the original game does on purpose or by oversight that the port could do better. Each change keeps a switch for the original (`--original-…`).

- When the Garcia monster performs a melee attack, it slices twice but damage is applied once [Gameplay · Low]
- Sequaker performs two attacks in its animation but deals damage once (same as the Garcia monster's double slice, above) [Gameplay · Low]
- The fight with the "mine" boss can be triggered earlier by walking into the teleporter [Gameplay · Low]
- An animation change (`animation_blend` `f_0044fdc0`, mode 2) holds the new animation's first keyframe for a tick at its end, and most changes (p7 from -1/9) start with a small step back; blending it over the whole change needs each change's start (17 of 77 start at p7 = 0), so a stretch that assumes -1/9 is wrong; no visible stop measured with Garcia [Frame rate · Low]

### In the port

- `RunReports.sh` fails in a worktree with its default output folder: Ghidra's headless analyzer refuses a project path with an element starting with `.` (`.worktrees`), and the absolute path fails too as it holds a space and `$logs` is unquoted. Workaround: pass a symlink without dot or space to `Tools/Analysis/Output` as the output folder [Analysis · Medium]
- The shadow map's per-object code (`shadow_map.rs`: caster test, feet depth samples) takes the drawn object from the location's current object (0x592868), which the late drawing pass leaves at the main pass's last object, so a dying enemy's fade-out could be taken for that object (a hero, say, whose shadow then gains the fading body). Check with `ReproDeath.sh` and `--log-shadow`, and take the character as `smooth_models.rs` does if so [Graphics · Low]
- After leaving full screen and coming back (render scale on), taking a drawable waits 7–8 ms on average on the presenter thread and about 1 frame in 10 is replaced before the window shows it (454 of 503); the game keeps 120. Find why the window server holds the drawables longer then (not at the first full screen: under 1 ms) [Frame rate · Medium]

## Bridge

- Port the world and camera features off `bridge::raw` onto named declarations (`RUNTIME.md`, "The bridge and the hooks"; each ported module leaves `CheckBoundary.sh`'s allowlist): `camera.rs`, `zoom.rs`, `screen_shake.rs`, `render_scale.rs`, `effects.rs`, `blood.rs`, `characters.rs`, `smooth_models.rs`, `shadow_map.rs`, `shadow_penumbra.rs`, `shadow_resolution.rs`, `depth_calibration.rs`, `span_patch.rs`, `empty_locks.rs` [Medium]
- Port the menus, saves and loading: `wide_menu.rs`, `console.rs`, `quick_save.rs`, `continue_game.rs`, `save_repair.rs`, `text_edges.rs`, `loading.rs`, `hud_restore.rs`, `ui_mouse.rs`, `video_skip.rs`, `soundtrack.rs`, `studies.rs` [Medium]
- Port `widescreen.rs` (the largest user of addresses) [Medium]
- Port the Windows layer: decode Windows calls in the bridge (a `WinCall` with typed arguments and the result) and move `rt_dispatch_external` there; then `kernel32.rs`, `user32.rs`, `registry.rs`, `clock.rs`, `threads.rs`, `ddraw.rs`, `direct3d.rs`, `display.rs`, `miles.rs`, `amstream.rs`, `ole32.rs`, `fps_overlay.rs`, `weaken.rs`, `files.rs`, `heap.rs`, `virtual_memory.rs`, `loader.rs`, `dialog.rs`, `keys.rs`, `input.rs` [Medium]
- Remove `bridge::raw` once nothing uses it (also its bridges between ported and unported code: `raw::run` in hooks.rs, `raw::address_of` and `raw::handle` in `save_repair.rs`, `studies.rs` and `widescreen.rs`), then `#![deny(unsafe_code)]` on the runtime with a commented allow only on the platform modules (Metal, FFmpeg, audio) [Low]
- Declare each hook in one place: a `hook` argument in `#[game_function]` (`Source/Bridge/macros`), with `hooks.txt`'s function lines generated from the declarations [Low]
- Tests: give `ReproChest.sh` a scenario that does not depend on the user's quick save and reaches the bug (a hero without a stack of some ammo: Medusa, or a stack lost with `--original-inventory`), so the chest hook's typed path (window rows, world objects, `find_owner_item_stack`, `original`) runs; it has not run since the port to the bridge [Medium]
- Tests: `ReproParty.sh` and `ReproMacFadden.sh` start from the user's own saves (slot 1, the quick save), which have moved on: neither reaches its case any more (no hero leaves, MacFadden is not in the party), so `party.rs` has not run since the port to the bridge. Give them saves of their own or a scenario made with the console (`level`, a scriptlet that removes a hero) [Medium]
- Tests: `TestRuntime.sh build`'s "replacement hooks generated" expects an older hook list: the generated code also has 0x454c80, 0x45b920 and 0x47ad40 (all in hooks.txt). Check they belong there and update the expected list [Low]
- Return values in st0: game functions returning `float`/`double` cannot be declared typed yet (`Register` covers 32-bit values only) [Low]

## Runtime

- Mod support: a way for others to add hooks and data without rebuilding the port (from the Phase 5b roadmap) [Low]
- Tests: the `newgame` group skips the start-up videos, so its opening never has the Direct3D bridge's marked black under the video (`RUNTIME.md`, "Video layer"); add a run that plays them briefly (`--skip-videos-after 3`) and checks the opening's video layer [Low]

## Frame rate

- Smooth the scripted camera pan (cutscene and scriptlet moves, e.g. `DOLLY`): it moves in whole-pixel steps (`camera_move_to`, `f_00430200`, position in whole pixels, 30 ticks a second), which the user can feel as jumps. Move it by fractions between ticks, or draw it interpolated [Medium]
- Frame rate cap: capped by power: 120 a second on AC power, 60 on battery, 30 in Low Power Mode, menus at most 60 (`vsync.rs`). Still to check with `--fps` on screen that a ProMotion display reaches 120 on AC and drops to 60 when unplugged, that 30 is held in Low Power Mode, that the game's speed does not depend on the frame rate, and whether to offer an option to change the cap (60, 120, off) [Medium]
- Check on screen that the weapon skills, stats and level-up popups slide smoothly at 60 and 120 frames a second, opened, closed and switched between heroes, and tune the slide's length and curve (`popup_slide.rs`, 22 updates, `cubic-bezier(0.2, 0, 0, 1)`) [Medium]
- Check on screen that the selection brackets stay on the walking hero at 60 and 120 frames a second, in locations and battles, and with widescreen (`selection_brackets.rs`; against `--tick-brackets`) [Medium]

## Interface

- Add camera panning with two fingers on the trackpad [Medium]
- Allow panning all scroll panels with two-finger trackpad motion [Medium]
- On clicking a monster, also show its potential attack range, not only its possible movement [Medium]
- Show the damage range and hit chance when attacking enemies [Medium]
- Add tooltips to UI elements, many of which don't explain what they do (to evaluate further) [Medium]
- Show a short on-screen note ("Interface hidden: press Space") while the panel is hidden: Space flips the "panel shown" byte 0x5247d0 in `game_keys_update` (`f_0045a870`) with no message, and the HUD looked lost after accidental presses; `hud_restore.rs` already restores it at battles, cutscenes and location changes [Low]
- Frozen status text is missing: the label over a character (`character_status_draw` `f_004dc700`) has texts only for stunned, poisoned, flammable and enraged (`string.tab` 526-530); find the frozen state's flag and add a text for it [Medium]

## Gameplay

- Add difficulty levels beyond the default Normal, including a harder one [Medium]
- Add two active weapon slots that can be switched between quickly [Medium]
- Check on screen that the shorter enemy-turn pauses (`enemy_turn.rs`) still let the player follow each enemy (the "Enemy Turn" text, the target shown before an attack, the damage after it) and tune the default share (33%); see whether the heroes' own attacks have pauses worth the same [Medium]
- Tranquilized human enemies should play the kneel animation, as when they defend [Low]
- Invisible enemies should be introduced earlier in the game [Low]

## Balance

- Rebalance weapon armor penetration: many weapons have similar values. Low-caliber weapons should still do good damage to lightly armored enemies, and large calibers should be saved for armored ones [Medium]
- Redesign stat distribution: players dump every point into Luck, because it is unclear what each stat does and why there is a choice. Make each stat's effect clear and give the choice a real trade-off [Medium]
- Tranquilizers should stun for one round only [Medium]
- Increase enemy health in hard mode (depends on the difficulty levels, Gameplay) [Medium]
- The flammable status effect should last longer than one player turn [Medium]
- Items that make enemies flammable (e.g. vodka) do almost nothing: the status should clearly raise fire damage, also on enemies already weak to fire, and on flame-resistant enemies (where it now has no effect) it could remove or reduce the resistance instead of being cancelled by it [Medium]

## Settings

- Check that every option the game offers is kept between runs (`Saves/Registry.reg`) (from the Phase 4 roadmap) [Low]
- Change `Saves/Registry.reg` into a readable config file (INI, JSON or similar) [Medium]

## Optimisation

### Rendering and GPU

- Other frames over 40 ms in the first-battle repro before the first attack (frames 4, 22, 117, 119, 345, 347: 46 to 516 ms; `START=1 SurveyHitch.sh WEAPON` lists them): find what each one is (location load, the walk into the battle, a first draw) and whether the player sees it [Medium]
- `paint_pixels` repaints about 305,000 of 307,200 pixels a frame in the Trabant battle (the shadow pass ends with `drawn_over` of the whole twin): make it skip unchanged rows. Bounding the painted area alone does not pay (`PERFORMANCE.md`, "Tried, not worth it") [Low]
- `full_pass` copies the values (1.2 MB) into a Metal buffer (`memmove` is 4–6% of the game thread): write them straight into the buffer [Low]
- Shadow pass (`PERFORMANCE.md`): move `shadow_texture_upload` (`f_0040d150`) off the CPU [Medium]
- Shadow pass: move `mesh_faces` off the CPU [Medium]
- Look at the widescreen write-only interface Lock with enemy attack effects and a fade between locations (`PERFORMANCE.md`, "How a frame's Locks work") [Low]
- Widescreen battle panel: `scale_onto` costs about 0.15 ms each time the panel is drawn (its 68 rows at the frame's width, area sampling in floats); skip it when the panel's pixels are unchanged since the last draw, or make it integer (`PERFORMANCE.md`, "The Trabant battle") [Low]
- MSAA traffic: the background, shadow and 3D passes each load, store and resolve all 4 samples at twin size (the shadow pass's fixed cost is 1.7–1.9 ms at 3.5×, `--shadow-debug 3`); use memoryless MSAA and merge the passes (estimated 3–4 ms saved, no picture change); do it after render scale and measure what is left [Medium]
- Cinematics (`PERFORMANCE.md`, "Cinematics"): move the look-ahead denoise (`denoise_window_with`, `window_means`) to the GPU next to non-local means, or at least onto threads that last (it spawns fresh ones every picture) [Low]
- Cinematics: non-local means computes each 5×5 patch distance in full (about 6 ms of GPU a picture); running sums in threadgroup memory would cut it [Low]

#### Render scale (`PERFORMANCE.md`, "Render scale"; `RUNTIME.md`)

- Look for interface pixels outside the panel (the carried item, dialogues) with a render scale: the interface is the panel's copy under the native panel layer [High]
- Confirm on screen that the carried item leaves no trail and no bright pixels under it in full screen with widescreen, and that its shadow still darkens the 3D picture now that only `sprite_shadow_draw`'s rectangles are tested (`LayerTextures`, `shadow_alpha`; `RUNTIME.md`, "Render scale and the interface layer", "Locks that skip the read-back"); no automated run shows the window's own drawing [High]
- `--render-scale 0.5` busy time stays at 5.8 ms against 3.8–4.2 in the `--metal-scale 2.25` sweep: find what does not shrink with the twin [High]
- Render scale also applies on the menu and other D3D screens: twins are remade at each screen change (a hitch); fix or limit it [High]
- Measure the present pass's and the layer's cost in a visible window; the layer allocates and uploads 1.2 MB a frame: reuse the buffer, upload only written rows [High]
- Look at a fade between locations, dialogues, the inventory and enemy attack effects with a render scale [High]
- Add a test that runs `--render-scale` (all tests use a fixed `--metal-scale`, which auto leaves alone) and a GPU unit test of `fragment_upscale` [High]
- Write a comparison script with zoomed crops for render-scale pictures [High]
- Try MetalFX as an A/B final filter [High]

### Profiling and background mode

- Profile an enemy attack turn (beams, lightning, tile effects) in the Trabant battle; the idle profile does not cover it, and a better real-time CPU/GPU utilisation method (the `ioreg` readings did not separate settings) [Low]
- Hidden window: the paused game's `WaitMessage` (`user32.rs`) polls every 10 ms (100 wakeups a second); make it block until a window event arrives [Low]
- Check the background mode on screen (focus lost: 10 frames a second and the sound fades out in 0.6 s; covered or minimised: paused and fading; back in front: at once) and the display link's 10 Hz request on a ProMotion display [Low]

## Release

Recompiled binaries are published only at release, never during development.

- Settle two questions first: which exe versions the prebuilt binaries support (today one GOG `gorky17.exe`, the same in the English and Polish releases), and whether prebuilt binaries count as "the game's code in another form" (fallback: build on the user's Mac, which needs clang and `Functions.json`, today from Ghidra) [Low]
- Setup and launcher app in Rust: provide the game (GOG installer or folder), verify it by checksum, run it with the prebuilt binaries, offer the start-up choices (device and options) [Low]
- Packaging: Mac app bundle + prebuilt binaries + runtime; never game files or the exe [Low]
- FFmpeg: ship its license and credit, link to the exact upstream tarball and our build script; libraries stay dynamic [Low]
- Final check of what's distributed and how it's presented (credit the original developers, link to GOG) [Low]
- Signing and notarization (Developer ID); Apple Silicon only [Low]
- Option (undecided, not planned): a web version via WebAssembly. Keep it possible: one 32-bit guest address space, platform code behind one runtime layer, no reliance on real OS threads in the core, exception unwinding in our own runtime [Low]
