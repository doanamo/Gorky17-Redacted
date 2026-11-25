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

**Categories** (the tools follow the folders in `AGENTS.md`; the port's own work is split by topic):

- **Analysis**: Ghidra work and analysis helpers (`Tools/Analysis/`)
- **Recompiler**: the Rust recompiler (`Tools/Recompiler/`)
- **Bindings**: the generated library bindings (`Tools/Bindings/`)
- **Native**: hand-written C (`Source/Native/`)
- **Runtime**: the Rust runtime (`Source/Runtime/`) itself; what it changes in the game goes in the sections below
- **Graphics**: how the game looks: rendering, widescreen, models, shadows, filters, the video layer
- **Frame rate**: drawing faster than the game's 30 ticks a second, and what moves between ticks
- **Interface**: menus, panels, text, tooltips, the mouse and the trackpad
- **Gameplay**: new features and changes to how the game plays
- **Balance**: numbers in the game's rules (weapons, stats, status effects, enemies)
- **Settings**: the game's options, where they are kept, and applying them
- **Optimisation**: CPU, GPU and power cost
- **Process**: docs, scripts, and how we work
- **Release**: packaging and publishing the port (moved from `PROJECT.md`'s Phase 6, 2026-11-17)

**Priorities:**

- **High**: blocks the current phase, or the game cannot run or be verified without it
- **Medium**: improves the current phase, but nothing waits on it
- **Low**: a later idea, or only worth doing once everything else is done

Priorities are my best estimate from the task itself. Change any tag if you disagree.

## Bugs

### In the port

- **`TestRuntime.sh` breaks on an `--out` or `--baseline` folder whose path has a space:** the results paths (`$R`, 69 lines) are used unquoted, so their `grep`s split the path and the checks DIFFER with empty values (seen with `--out` in the worktree under `Gorky 17/`). Workaround: a folder without spaces [Process · Low]

### In the original game

Bugs in `gorky17.exe` itself (moved from `PROJECT.md`, 2026-11-17). The port keeps the original behaviour (or stops with a clear message) until a fix is made; every fix keeps a switch for the original (`--original-…`). Numbers stay as they were, since code and `RUNTIME.md` refer to them; a fixed bug is removed and its number not reused. Add every new find here.

- **1. Possible freeze during loading** (`f_0041cc00`, the jump at 0x41cc09): the main thread reads the loading thread's "busy drawing" byte (0x54c78c) once; if set, it jumps to itself forever (`while (busy) {}` on a plain variable). Hangs if a loading-screen frame is half drawn: rare. Found 2026-11-14 (`ThreadStudy.py`, `RUNTIME.md`). Kept: threads take turns, so it stays possible [Runtime · Low]
- **4. A 1-pixel black frame around the 640×480 picture** (the game's own drawing, menu and some in-game screens): on the load/menu screen rows 0 and 479 and columns 0 and 639 are black; some screens have only a dark bottom row. The game writes it (an experiment with every untouched pixel magenta still gave black there). Seen as a thin dark line at the window's edge. Found 2026-11-16, frames in `RUNTIME.md`. Kept as drawn [Graphics · Low]

### Improvements to the original game

Things the original game does on purpose or by oversight that the port could do better, for later (moved from Bugs by the user, 2026-11-22). Each change keeps a switch for the original (`--original-…`).

- When the Garcia monster performs a melee attack, it slices twice but damage is applied once [Gameplay · Low] *(2026-11-19: lowered to Low by the user)*
- Sequaker performs two attacks in its animation but deals damage once (same as the Garcia monster's double slice, above) [Gameplay · Low]
- The fight with the "mine" boss can be triggered earlier by walking into the teleporter [Gameplay · Low]

## Runtime

- Mod support: a way for others to add hooks and data without rebuilding the port (from the Phase 5b roadmap) [Low]

## Interface

- Add camera panning with two fingers on the trackpad [Medium]
- Allow panning all scroll panels with two-finger trackpad motion [Medium]
- On clicking a monster, also show its potential attack range, not only its possible movement [Medium]
- Show the damage range and hit chance when attacking enemies [Medium]
- Add tooltips to UI elements, many of which don't explain what they do (to evaluate further) [Medium]
- Make hiding the interface panel easier to understand. In the original game Space hides and shows the panel without any message: `game_keys_update` (`f_0045a870`) flips the "panel shown" byte 0x5247d0 when `key_pressed` (`f_00404250`, 0x20) reports Space, except while `game_state_blocks_save` is true. The user has twice pressed it by accident, and the HUD looked lost; the inventory and menus still draw. Ideas: a short "Interface hidden: press Space" note on screen, a different or extra key, or an option to turn the toggle off; keep the original with an `--original-…` switch. Found 2026-11-17 [Low] *(2026-11-22: the panel now comes back by itself at battles, cutscenes and location changes, `hud_restore.rs`, which makes a hidden panel less lasting; a note on screen is still open)*
- Frozen status text is missing (the wording was short: check which screen or label shows the frozen state and add its text) [Medium]

## Gameplay

- Add difficulty levels beyond the default Normal, including a harder one [Medium]
- Add two active weapon slots that can be switched between quickly [Medium]
- Tranquilized human enemies should play the kneel animation, as when they defend [Low]
- Invisible enemies should be introduced earlier in the game [Low]

## Balance

- Rebalance weapon armor penetration: many weapons have similar values. Low-caliber weapons should still do good damage to lightly armored enemies, and large calibers should be saved for armored ones [Medium]
- Redesign stat distribution: players dump every point into Luck, because it is unclear what each stat does and why there is a choice. Make each stat's effect clear and give the choice a real trade-off [Medium]
- Tranquilizers should stun for one round only [Medium]
- Increase enemy health in hard mode (depends on the difficulty levels, Gameplay) [Medium]
- The flammable status effect should last longer than one player turn [Medium]
- Flammable has no effect on flame-resistant enemies, which also makes vodka's flammable setup useless against them. Decide whether resistance should reduce the effect rather than cancel it [Medium]

## Settings

- Check that every option the game offers is kept between runs (`Saves/Registry.reg`) (from the Phase 4 roadmap) [Low]
- Change `Saves/Registry.reg` into a readable config file (INI, JSON or similar) [Medium]

## Optimisation

### Rendering and GPU

- `paint_pixels` repaints about 305,000 of 307,200 pixels every frame in the Trabant battle because the shadow pass ends with `drawn_over` of the whole twin. **Bounding it does not pay** (tried 2026-11-25, `PERFORMANCE.md`, "Shadow pass: second round"): fewer painted pixels (139,000) did not lower `paint_pixels`' CPU time (its row loops, value conversion and `grow_into` run over the whole picture whatever the count), the bound cost 0.3 ms, and MetalFX's output depends on the whole picture, so skipped pixels differ slightly from a whole repaint. Only a `paint_pixels` that does not visit unchanged rows would gain. Left apart: `full_pass` copies the values (1.2 MB) into a Metal buffer, `memmove` is 4–6% of the game thread: write them straight into the buffer [Low]
- Interface Lock without a read-back: done for the location's interface pass (`PERFORMANCE.md`, "Changes made": frame 10–11 → 6.7 ms unthrottled in the Trabant battle, CPU wait 3.3 → 0). Left: widescreen keeps the old way (`widescreen::enabled`); check dialogues, the inventory and the other Locks after 3D (menus keep the shrink); `fragment_shrink`'s cost where it is still used (a cheaper shader) [Low]
- Shadow pass (its own topic; `PERFORMANCE.md`): done 2026-11-25: no CPU wait without `--profile-shadows`, no `Vec<f32>`, pooled buffers, smoothing cached, early-out pyramid (shadow buffer 3.0 → 2.3 ms). Left: the pass's fixed cost (MSAA load, store and resolve, about 1.7 ms with shading off: `--shadow-debug 3`), `shadow_texture_upload` (`f_0040d150`) and `mesh_faces` on the CPU, (fewer taps tried: no gain, `PERFORMANCE.md`) [Medium]
- Render scale (`PERFORMANCE.md`, "Render scale"; `RUNTIME.md`): widescreen keeps the old interface Lock (frame 9.65 against 4.55–5.5 ms and a 2.7 ms CPU wait in the Trabant battle at `--metal-scale 3.5`: the same item as "Interface Lock without a read-back" above), and the interface there is the panel's copy under the native panel layer, so it looks right; look for interface pixels outside the panel (the carried item, dialogues) with a render scale; `--render-scale 0.5` busy time stays at 5.8 ms against 3.8–4.2 in the `--metal-scale 2.25` sweep (something does not shrink with the twin: find it); render scale also applies on the menu and other D3D screens (twins would be remade at each screen change: a hitch); the present pass's and the layer's cost measured in a visible window (the layer allocates and uploads 1.2 MB a frame: reuse the buffer, upload only written rows); a fade between locations, dialogues, the inventory and enemy attack effects looked at with a render scale; a test that runs `--render-scale` (all tests use a fixed `--metal-scale`, which auto leaves alone) and a GPU unit test of `fragment_upscale`; a comparison script with zoomed crops; MetalFX as an A/B final filter [High]
- MSAA traffic: the three passes a frame (background, shadow, 3D) each load, store and resolve all 4 samples at twin size (the shadow pass's fixed cost is 1.7–1.9 ms at 3.5×); memoryless MSAA with merged passes could save an estimated 3–4 ms with no picture change; do it after render scale and measure what is left [Medium]

### Profiling and background mode

- Profile an enemy attack turn (beams, lightning, tile effects) in the Trabant battle; the idle profile does not cover it, and a better real-time CPU/GPU utilisation method (the `ioreg` readings did not separate settings) [Low]
- Hidden window: the paused game's `WaitMessage` (`user32.rs`) polls every 10 ms (100 wakeups a second); make it block until a window event arrives [Low]
- Check the background mode on screen (focus lost: 10 frames a second and the sound fades out in 0.6 s; covered or minimised: paused and fading; back in front: at once) and the display link's 10 Hz request on a ProMotion display [Low]

## Release

Moved from `PROJECT.md`'s roadmap (Phase 6), 2026-11-17. Recompiled binaries are published only at release, never during development.

- Settle the two release questions first (`PROJECT.md`, open questions: which exe versions; prebuilt binaries vs. "the game's code in another form") [Low]
- Setup and launcher app in Rust: provide the game (GOG installer or folder), verify it by checksum, run it with the prebuilt binaries, offer the start-up choices (device and options) [Low]
- Packaging: Mac app bundle + prebuilt binaries + runtime; never game files or the exe [Low]
- FFmpeg: ship its license and credit, link to the exact upstream tarball and our build script; libraries stay dynamic [Low]
- Final check of what's distributed and how it's presented (credit the original developers, link to GOG) [Low]
- Signing and notarization (Developer ID); Apple Silicon only [Low]
- Option (undecided, not planned): a web version via WebAssembly. Keep it possible: one 32-bit guest address space, platform code behind one runtime layer, no reliance on real OS threads in the core, exception unwinding in our own runtime [Low]
