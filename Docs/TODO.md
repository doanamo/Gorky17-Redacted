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

### In the original game

Bugs in `gorky17.exe` itself (moved from `PROJECT.md`, 2026-11-17). The port keeps the original behaviour (or stops with a clear message) until a fix is made; every fix keeps a switch for the original (`--original-…`). Numbers stay as they were, since code and `RUNTIME.md` refer to them; a fixed bug is removed and its number not reused. Add every new find here.

- **1. Possible freeze during loading** (`f_0041cc00`, the jump at 0x41cc09): the main thread reads the loading thread's "busy drawing" byte (0x54c78c) once; if set, it jumps to itself forever (`while (busy) {}` on a plain variable). Hangs if a loading-screen frame is half drawn: rare. Found 2026-11-14 (`ThreadStudy.py`, `RUNTIME.md`). Kept: threads take turns, so it stays possible [Runtime · Low]
- **2. Wrong routine patched** (0x43d506, copied code): the patcher of 0x43bd00 (`f_0043d880`) is applied to the copy of 0x43be40, which then runs (`f_0043a550`); four patches land on opcodes. Probably never runs (unconfirmed). Found 2026-11-14 (`analyzer code-copies`). The port stops with a fatal message if it ever runs (`rt_copied_code`) [Native · Low]
- **3. Thread handle leaked** (`f_00410ef0`, minor): one per loading screen, never closed. Kept (our handles cost nothing) [Runtime · Low]
- **4. A 1-pixel black frame around the 640×480 picture** (the game's own drawing, menu and some in-game screens): on the load/menu screen rows 0 and 479 and columns 0 and 639 are black; some screens have only a dark bottom row. The game writes it (an experiment with every untouched pixel magenta still gave black there). Seen as a thin dark line at the window's edge. Found 2026-11-16, frames in `RUNTIME.md`. Kept as drawn [Graphics · Low]

### Improvements to the original game

Things the original game does on purpose or by oversight that the port could do better, for later (moved from Bugs by the user, 2026-11-22). Each change keeps a switch for the original (`--original-…`).

- When the Garcia monster performs a melee attack, it slices twice but damage is applied once [Gameplay · Low] *(2026-11-19: lowered to Low by the user)*
- Sequaker performs two attacks in its animation but deals damage once (same as the Garcia monster's double slice, above) [Gameplay · Low]
- The fight with the "mine" boss can be triggered earlier by walking into the teleporter [Gameplay · Low]

## Analysis

_(none yet)_

## Recompiler

_(none yet)_

## Bindings

_(none yet)_

## Native

_(none yet)_

## Runtime

- Mod support: a way for others to add hooks and data without rebuilding the port (from the Phase 5b roadmap) [Low]

## Graphics

- Support a widescreen aspect ratio [Medium] *(2026-11-17, step 1 of several: in full screen only, never past the scenery. `widescreen.rs`, `--widescreen WIDTH` for tests: the game draws the location as wide as its map allows (battles are 640×480 maps and stay 4:3), characters in place, seen in saved frames with `--software`. 2026-11-18: battles follow the same rule: 34 of 44 battle pictures are wider than 640 and get the wider view; the 10 exactly 640 wide (and any map narrower than the screen) are zoomed to fit (the user's choice: 1.334 at 854), seen in the repro battle's saved frames; the battle camera centres on the character with the wide width; fixed (the camera glides too, 2026-11-18), a battle wider than 640 not seen on screen yet (no save in one). 2026-11-18: shown in the window in full screen only (width from the widest display at start, the full screen's shape per frame, 640 in a window), on Metal too, with the hardware zoom; seen in saved frames, windowed frames identical to the original; not yet seen on the real screen. The mouse right of 640: the game's three fixed 640s (`edge_scroll_jump` at x > 620, `ground_point_act` ignoring x ≥ 640, cursor text left of 638) are recompiler patches now (hooks.txt `width` lines); seen in repros (no scrolling at x 700, a ground click at x 780 walks the party there; `--original-mouse-bounds` shows the old behaviour). The interface centred (2026-11-18): the battle panel (drawing and mouse) and the full-screen panels (640 screens, centred by the window); seen in saved frames. Shadows offset on Metal (the user's report, 2026-11-18): fixed, the shadow cells were made for 640 (`set_shadow_grid`); the fades between locations 640 wide with bars (the user's report): fixed, wide fades (46 width patches with multipliers, the fade's location frame, the clear rectangle); both seen in saved frames only. The strips beside the centred panel showed the rows below the map (never redrawn; the panel hid them in 4:3): now filled with the panel's small buttons, shutters closed (the user's idea), clicks there do nothing; seen in saved frames only. Then the panel scaled to the width instead (the user's choice, 2026-11-18; the strips stay as `--centred-hud`): drawn into a 640 scratch picture, scaled onto the frame and drawn again by the window straight from the panel's pixels to the screen's (sharp, one scaling: the user found the twice-scaled panel blurry), bottom edges together; a closed button each side so it is less tall (the user's idea: 718 wide, 1.19 at 854); the mouse mapped back (with the last frame's width); the camera's limit below the map scaled with it (59 rows at 854); a click on a side button does nothing; seen in saved frames only (slot 2, a battle, Metal and software), the inventory button works. The weapon skills and stats popups slide in from the frame's edges, unscaled (the user's report, 2026-11-18); seen in saved frames only. The level-up screen comes in from the frame's edge and stops centred (the user's report, 2026-11-18); seen in saved frames only. Not yet: five modes with their own windows (chest, giving items, count dialog?), the location caption (Signature, intro.spr at x 0, y 440: left-aligned as in 4:3, seen in the opening at 854). `RUNTIME.md`, "Widescreen, step 1", "Widescreen in battles", "Widescreen: narrow maps zoomed to fit", "Widescreen in the window, in full screen only" and "Widescreen: the panel scaled to the width", "Widescreen: the panel's side popups and the level-up screen")*
- Other widescreen places set once instead of per frame may show the same fault when the width changes mid-screen (full screen entered or left): the turn texts (`screen_message_init` `f_004c8ac0` moves x at creation), the battle summary (`battle_summary_start` width patch), the game over buffer; check each with the `width W` script action (found 2026-11-20 with the dialogue box) [Medium]
- Shadow maps: check them in other locations (indoors, other lights), in the zoom (Lucky's critical hits) and in widescreen; tune the strength and spread where they look wrong [Medium]
- Render text at high resolution, even when upscaled [Medium]
- Add detail where meshes stretch textures a lot [Medium] *(2026-11-19: the user: MetalFX upscaling did less than hoped, some meshes stretch textures on their vertices a lot. First try, dropped the same day: a detail grain where a triangle stretches its texture reached about 1% of the battle picture at 3.5× and was barely visible even at full strength; the user dropped it and the code is removed (`RUNTIME.md`, "a detail grain"). Which meshes the user means not yet known. Next ideas: an AI upscaler (Real-ESRGAN, cached per texture; a download), measuring the worst-stretched triangles)*
- The in-game Escape menu shares screen 3 with the main menu, so it keeps MetalFX; give it the sharp filter like the rest of the interface (find what tells the two apart) [Low]
- Higher precision into MetalFX for the video layer [Low] *(2026-11-19: idea: the denoised picture is rounded to 8 bits before MetalFX, so smooth dark gradients may band; measure first; the grain after MetalFX may already hide it)*
- Light adaptive sharpening after MetalFX for the video layer [Low] *(2026-11-19: idea: win back crispness the denoise takes, without sharpening the grain)*
- The video layer and denoise for the other videos [Low] *(2026-11-19: only the line-doubled 640×180 cinematics get the layer; check which others the game plays (topware 640×320, logo 480×256) and whether they'd gain; the user: later. 2026-11-19: topware and logo get the layer now (the bars bug above), with the same denoise and grain; whether those settings suit them not looked at. 2026-11-19: MetalFX gets the 1:1 videos at their own height (not doubled), so it scales them evenly; crops nearly the same as before)*

## Frame rate

- Render at an uncapped frame rate, with only game logic running at a fixed rate [Medium] *(partly, 2026-11-17: `Flip` now waits for the display's own refreshes (`vsync.rs`, a display link; 120 Hz on a ProMotion display: 8.33 ms a frame in a visible window, 2 of 1200 frames a refresh late; seen on screen by the user); 2026-11-16/17: the game stays at 30 ticks a second, drawn at 60; the UI at the mouse (`ui_mouse.rs`), the camera (with its zoom) and characters blended between ticks (`camera.rs`, `characters.rs`); not yet: the background in fractions of a pixel, projectiles and effects, and rates above 60 Hz)*
- Draw the background and scenery as a GPU plane, so panning and scrolling move in fractions of a pixel (the camera's blended position is already there, `camera.rs`); it must carry the per-pixel depth picture that hides characters behind scenery (from the Phase 4b roadmap) [Medium]
- Draw the rest of the effects between ticks too (first step done 2026-11-23: the rocket, `effects.rs`; `RUNTIME.md`, "Projectiles and effects between ticks"). Still moving in 30 steps a second: the **smoke trail** behind a rocket (class 0x5094b0, `f_004cd4a0`: positions kept per tick in a list at +0x32c, 16 bytes each), the **particle systems** (0x509b98 `f_004cce20`: an array of particles at +0x2e0, count +0x2d0, moved by the tick's velocities), the **explosion and fire sprites** (0x50925c `f_004c8d50`, 0x508f4c `f_004cb8b0`: world x, y at +0x2fc/+0x300 or +0x2d0.., a frame counter at +0x2f4/+0x308) and **thrown items** (grenades, Molotov cocktails, knives: item class `item_draw` `f_004adb20`, position through the pointers at +0x330..+0x338, shares floats with the character that holds them, so needs care; no repro yet: `equip cw_grenade.s` can make one). Each class has its own layout: find its fields with `ReproRocket.sh --log-objects` (the table `KINDS` in `effects.rs` takes a class by its draw entry) [Medium]
- Screen shake by game time: `location_frame` (`f_004205b0`) adds a random offset (`rand()%6` or `%4` while 0x59286c runs) on every drawn frame, so it shakes twice as fast at 60 frames a second as at 30, and again twice as fast at 120. Tie it to ticks and blend between them, keeping an `--original-…` switch. Found 2026-11-17 [Medium]
- Find the other animations the game advances per drawn frame instead of per tick (like the facing arrows, `facing_arrows.rs`), which run faster at 60 and faster still at the display's own rate (120 Hz): candidates are the main menu's lens flare, the loading spinner, highlights and blinking in the battle panel. Look for counters increased in drawing functions. Found 2026-11-17 [Medium]
- Blend the other screens between ticks too: the inventory, the map and the dialogues change their picture only every tick (30 a second; `RUNTIME.md`, "The inventory's smear"), so their scrolling and animations move in 33 ms steps [Low]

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

- No new vectors per Unlock: `paint_pixels` and `paint_depths` build new 640×480 vectors every time (the changed mask, its grown copy, the values, MetalFX's opaque copy), about 9% of the game thread at 60 Hz (`RUNTIME.md`, "Power: what stays busy"); keep them in the renderer and reuse them [Low]
- Hidden window: the paused game's `WaitMessage` (`user32.rs`) polls every 10 ms (100 wakeups a second); make it block until a window event arrives [Low]
- Check the background mode on screen (focus lost: 10 frames a second and the sound fades out in 0.6 s; covered or minimised: paused and fading; back in front: at once) and the display link's 10 Hz request on a ProMotion display [Low]

## Process

_(none yet)_

## Release

Moved from `PROJECT.md`'s roadmap (Phase 6), 2026-11-17. Recompiled binaries are published only at release, never during development.

- Settle the two release questions first (`PROJECT.md`, open questions: which exe versions; prebuilt binaries vs. "the game's code in another form") [Low]
- Setup and launcher app in Rust: provide the game (GOG installer or folder), verify it by checksum, run it with the prebuilt binaries, offer the start-up choices (device and options) [Low]
- Packaging: Mac app bundle + prebuilt binaries + runtime; never game files or the exe [Low]
- FFmpeg: ship its license and credit, link to the exact upstream tarball and our build script; libraries stay dynamic [Low]
- Final check of what's distributed and how it's presented (credit the original developers, link to GOG) [Low]
- Signing and notarization (Developer ID); Apple Silicon only [Low]
- Option (undecided, not planned): a web version via WebAssembly. Keep it possible: one 32-bit guest address space, platform code behind one runtime layer, no reliance on real OS threads in the core, exception unwinding in our own runtime [Low]
