# TODO

Future tasks to consider. Not a plan: just things worth remembering.
Kept separate from `PROJECT.md` so it stays out of the working context.

## How tasks are filed

There are two kinds of task:

- **Tasks** (ideas and improvements) are grouped into sections by **category**.
- **Bugs** (something broken in the current game or port) have their own section at the top, so they stand out. Each bug is also tagged with the category it belongs to.

Each task is one checkbox line with its **priority** in brackets at the end:

`- [ ] Task description [Priority]`

Bugs add their category before the priority:

`- [ ] Bug description [Category · Priority]`

**Categories** (follow the folders in `AGENTS.md`):

- **Analysis**: Ghidra work and analysis helpers (`Tools/Analysis/`)
- **Recompiler**: the Rust recompiler (`Tools/Recompiler/`)
- **Runtime**: the Rust runtime (`Source/Runtime/`)
- **Bindings**: the generated library bindings (`Tools/Bindings/`)
- **Native**: hand-written C (`Source/Native/`)
- **Process**: docs, scripts, and how we work
- **Release**: packaging and publishing the port (moved from `PROJECT.md`'s Phase 6, 2026-11-17)

**Priorities:**

- **High**: blocks the current phase, or the game cannot run or be verified without it
- **Medium**: improves the current phase, but nothing waits on it
- **Low**: a later idea, or only worth doing once everything else is done

Priorities are my best estimate from the task itself. Change any tag if you disagree.

## Bugs

- [x] Always restore the hidden HUD (with the spacebar) after combat or a transition [Runtime · Medium] *(2026-11-22: fixed in `hud_restore.rs`: the panel byte 0x5247d0 that Space flips is set back to shown when a battle starts or ends (0x696ea0), a cutscene's letterbox starts or ends (PANORAMA_ON, 0x64eb14) and when a location has loaded (`stop_loading_animation`: location changes, battles, loaded saves); in the original only `load_interface_sprites` at start sets it back. `--original-hud` for the original. Seen in `ReproHud.sh` (saved frames): hidden on the first location, the panel is back in the battle ("shown again (location loaded)"), and still hidden with `--original-hud`. The cutscene case is not seen yet (no repro save at a cutscene); not yet seen on screen)*
- [x] The HUD inventory panel should not hide when toggling between characters [Runtime · Medium] *(2026-11-22: done: `panel_hero_changed` (`f_004b2c30`, called by `set_active_hero` `f_0045acb0`) always closed the battle panel's item list; a hook (`panel_hero.rs`) keeps it open and refills it for the new hero, in walk mode and in combat; `--original-item-list-switch` for the original. Seen in a run (`ItemListSwitch.txt`: two switches in walk mode, the list open with each hero's items); not yet checked on screen by the user)*
- [x] Using an item should keep that item as the active selected item [Runtime · Medium] *(2026-11-23: done out of battle, `item_reuse.rs`, `--original-item-use` for the original: after a bandage (or any item used on a hero) the hero's next item of the same kind stays picked and in the hand, until the last one is used or a right click; repro `ReproItemReuse.sh` (two bandages used in a row, 2 left instead of 3). Not in battles: there a use is the hero's action for the turn (portrait crossed out, buttons disabled), and keeping the mode let one hero use four bandages in a turn. Not yet seen on screen by the user)*

### In the original game

Bugs in `gorky17.exe` itself (moved from `PROJECT.md`, 2026-11-17). The port keeps the original behaviour (or stops with a clear message) until a fix is made; every fix keeps a switch for the original (`--original-…`). Numbers stay as they were, since code and `RUNTIME.md` refer to them. Add every new find here.

- [ ] **1. Possible freeze during loading** (`f_0041cc00`, the jump at 0x41cc09): the main thread reads the loading thread's "busy drawing" byte (0x54c78c) once; if set, it jumps to itself forever (`while (busy) {}` on a plain variable). Hangs if a loading-screen frame is half drawn: rare. Found 2026-11-14 (`ThreadStudy.py`, `RUNTIME.md`). Kept: threads take turns, so it stays possible [Runtime · Low]
- [ ] **2. Wrong routine patched** (0x43d506, copied code): the patcher of 0x43bd00 (`f_0043d880`) is applied to the copy of 0x43be40, which then runs (`f_0043a550`); four patches land on opcodes. Probably never runs (unconfirmed). Found 2026-11-14 (`analyzer code-copies`). The port stops with a fatal message if it ever runs (`rt_copied_code`) [Native · Low]
- [ ] **3. Thread handle leaked** (`f_00410ef0`, minor): one per loading screen, never closed. Kept (our handles cost nothing) [Runtime · Low]
- [ ] **4. A 1-pixel black frame around the 640×480 picture** (the game's own drawing, menu and some in-game screens): on the load/menu screen rows 0 and 479 and columns 0 and 639 are black; some screens have only a dark bottom row. The game writes it (an experiment with every untouched pixel magenta still gave black there). Seen as a thin dark line at the window's edge. Found 2026-11-16, frames in `RUNTIME.md`. Kept as drawn [Runtime · Low]
- [x] **5. Ammo can vanish when taken from a chest** (`chest_take_items` `f_004570c0`, Take All / Take Selected): for ammo (item kind 10) the code adds the count to the active hero's own stack of that id (`find_owner_item_stack` `f_0047d880`) if there is one, and flags the chest's item deleted either way, so a hero without such a stack loses it (Cole Sullivan's 5 darts, quick save slot 31; how his zero-count stack went is not determined). Fixed 2026-11-17 (`chest_take.rs`, `--original-chests` for the original). Not changed: the count dialog (`f_004b3630`) still needs a stack on both sides [Runtime · Medium]
- [x] **6. An item held on the mouse vanishes when the inventory is closed** (`inventory_update` `f_0042dec0`): picking an item up sets its place to 0 (0x42e33a; held item at 0x5a5c18); Escape closes the screen (`inventory_close` `f_0042dd70`) without looking at the held item, which keeps its owner in place 0 and is gone at the next location change. Fixed 2026-11-17 (`inventory_close.rs`, `--original-inventory` for the original). Probably also how the Napalm Launcher, a Tranquilizer and Matches went (`PROJECT.md`, open questions) [Runtime · Medium]

### Improvements to the original game

Things the original game does on purpose or by oversight that the port could do better, for later (moved from Bugs by the user, 2026-11-22). Each change keeps a switch for the original (`--original-…`).

- [ ] When the Garcia monster performs a melee attack, it slices twice but damage is applied once [Runtime · Low] *(2026-11-19: lowered to Low by the user)*
- [ ] Sequaker performs two attacks in its animation but deals damage once (same as the Garcia monster's double slice, above) [Runtime · Low]
- [ ] The fight with the "mine" boss can be triggered earlier by walking into the teleporter [Runtime · Low]

## Analysis

_(none yet)_

## Recompiler

_(none yet)_

## Runtime

- [ ] Render at an uncapped frame rate, with only game logic running at a fixed rate [Medium] *(partly, 2026-11-17: `Flip` now waits for the display's own refreshes (`vsync.rs`, a display link; 120 Hz on a ProMotion display: 8.33 ms a frame in a visible window, 2 of 1200 frames a refresh late; seen on screen by the user); 2026-11-16/17: the game stays at 30 ticks a second, drawn at 60; the UI at the mouse (`ui_mouse.rs`), the camera (with its zoom) and characters blended between ticks (`camera.rs`, `characters.rs`); not yet: the background in fractions of a pixel, projectiles and effects, and rates above 60 Hz)*
- [x] One press of any key or mouse button skips all the start-up videos, not just the one playing [Medium] *(done 2026-11-22: `video_skip.rs` returns "skipped" for start-up videos too, so `game_init` jumps to the main menu; in-game cinematics still Escape only; `ReproVideoSkip.sh` shows one letter and one click each skipping all three. Not yet seen on screen.)*
- [ ] Add camera panning with two fingers on the trackpad [Medium]
- [ ] On clicking a monster, also show its potential attack range, not only its possible movement [Medium]
- [ ] Render text at high resolution, even when upscaled [Medium]
- [ ] Allow panning all scroll panels with two-finger trackpad motion [Medium]
- [ ] Add difficulty levels beyond the default Normal, including a harder one [Medium]
- [ ] Support a widescreen aspect ratio [Medium] *(2026-11-17, step 1 of several: in full screen only, never past the scenery. `widescreen.rs`, `--widescreen WIDTH` for tests: the game draws the location as wide as its map allows (battles are 640×480 maps and stay 4:3), characters in place, seen in saved frames with `--software`. 2026-11-18: battles follow the same rule: 34 of 44 battle pictures are wider than 640 and get the wider view; the 10 exactly 640 wide (and any map narrower than the screen) are zoomed to fit (the user's choice: 1.334 at 854), seen in the repro battle's saved frames; the battle camera centres on the character with the wide width; fixed (the camera glides too, 2026-11-18), a battle wider than 640 not seen on screen yet (no save in one). 2026-11-18: shown in the window in full screen only (width from the widest display at start, the full screen's shape per frame, 640 in a window), on Metal too, with the hardware zoom; seen in saved frames, windowed frames identical to the original; not yet seen on the real screen. The mouse right of 640: the game's three fixed 640s (`edge_scroll_jump` at x > 620, `ground_point_act` ignoring x ≥ 640, cursor text left of 638) are recompiler patches now (hooks.txt `width` lines); seen in repros (no scrolling at x 700, a ground click at x 780 walks the party there; `--original-mouse-bounds` shows the old behaviour). The interface centred (2026-11-18): the battle panel (drawing and mouse) and the full-screen panels (640 screens, centred by the window); seen in saved frames. Shadows offset on Metal (the user's report, 2026-11-18): fixed, the shadow cells were made for 640 (`set_shadow_grid`); the fades between locations 640 wide with bars (the user's report): fixed, wide fades (46 width patches with multipliers, the fade's location frame, the clear rectangle); both seen in saved frames only. The strips beside the centred panel showed the rows below the map (never redrawn; the panel hid them in 4:3): now filled with the panel's small buttons, shutters closed (the user's idea), clicks there do nothing; seen in saved frames only. Then the panel scaled to the width instead (the user's choice, 2026-11-18; the strips stay as `--centred-hud`): drawn into a 640 scratch picture, scaled onto the frame and drawn again by the window straight from the panel's pixels to the screen's (sharp, one scaling: the user found the twice-scaled panel blurry), bottom edges together; a closed button each side so it is less tall (the user's idea: 718 wide, 1.19 at 854); the mouse mapped back (with the last frame's width); the camera's limit below the map scaled with it (59 rows at 854); a click on a side button does nothing; seen in saved frames only (slot 2, a battle, Metal and software), the inventory button works. The weapon skills and stats popups slide in from the frame's edges, unscaled (the user's report, 2026-11-18); seen in saved frames only. The level-up screen comes in from the frame's edge and stops centred (the user's report, 2026-11-18); seen in saved frames only. Not yet: five modes with their own windows (chest, giving items, count dialog?), the location caption (Signature, intro.spr at x 0, y 440: left-aligned as in 4:3, seen in the opening at 854). `RUNTIME.md`, "Widescreen, step 1", "Widescreen in battles", "Widescreen: narrow maps zoomed to fit", "Widescreen in the window, in full screen only" and "Widescreen: the panel scaled to the width", "Widescreen: the panel's side popups and the level-up screen")*
- [ ] Add two active weapon slots that can be switched between quickly [Medium]
- [ ] Add tooltips to UI elements, many of which don't explain what they do (to evaluate further) [Medium]
- [ ] Other widescreen places set once instead of per frame may show the same fault when the width changes mid-screen (full screen entered or left): the turn texts (`screen_message_init` `f_004c8ac0` moves x at creation), the battle summary (`battle_summary_start` width patch), the game over buffer; check each with the `width W` script action (found 2026-11-20 with the dialogue box) [Medium]
- [ ] Make hiding the interface panel easier to understand. In the original game Space hides and shows the panel without any message: `game_keys_update` (`f_0045a870`) flips the "panel shown" byte 0x5247d0 when `key_pressed` (`f_00404250`, 0x20) reports Space, except while `game_state_blocks_save` is true. The user has twice pressed it by accident, and the HUD looked lost; the inventory and menus still draw. Ideas: a short "Interface hidden: press Space" note on screen, a different or extra key, or an option to turn the toggle off; keep the original with an `--original-…` switch. Found 2026-11-17 [Low] *(2026-11-22: the panel now comes back by itself at battles, cutscenes and location changes, `hud_restore.rs`, which makes a hidden panel less lasting; a note on screen is still open)*
- [x] Allow reusing an item stack multiple times without reselecting it [Medium] *(2026-11-23: the same task as "Using an item should keep that item as the active selected item" in Bugs; done there, out of battle)*
- [ ] Rebalance weapon armor penetration: many weapons have similar values. Low-caliber weapons should still do good damage to lightly armored enemies, and large calibers should be saved for armored ones [Medium]
- [ ] Redesign stat distribution: players dump every point into Luck, because it is unclear what each stat does and why there is a choice. Make each stat's effect clear and give the choice a real trade-off [Medium]
- [ ] Balancing: tranquilizers should stun for one round only [Medium]
- [ ] Balancing: increase enemy health in hard mode (depends on the difficulty levels task above) [Medium]
- [ ] Higher precision into MetalFX for the video layer [Runtime · Low] *(2026-11-19: idea: the denoised picture is rounded to 8 bits before MetalFX, so smooth dark gradients may band; measure first; the grain after MetalFX may already hide it)*
- [ ] Light adaptive sharpening after MetalFX for the video layer [Runtime · Low] *(2026-11-19: idea: win back crispness the denoise takes, without sharpening the grain)*
- [ ] The video layer and denoise for the other videos [Runtime · Low] *(2026-11-19: only the line-doubled 640×180 cinematics get the layer; check which others the game plays (topware 640×320, logo 480×256) and whether they'd gain; the user: later. 2026-11-19: topware and logo get the layer now (the bars bug above), with the same denoise and grain; whether those settings suit them not looked at. 2026-11-19: MetalFX gets the 1:1 videos at their own height (not doubled), so it scales them evenly; crops nearly the same as before)*
- [ ] Balancing: the flammable status effect should last longer than one player turn [Medium]
- [ ] Balancing: flammable has no effect on flame-resistant enemies, which also makes vodka's flammable setup useless against them. Decide whether resistance should reduce the effect rather than cancel it [Medium]
- [ ] Apply the game's volume settings (registry `mvolume`, `cvolume`, `vvolume`, `sound`) to our mixer (from the Phase 3/4 roadmap) [Medium]
- [ ] Check that every option the game offers is kept between runs (`Saves/Registry.reg`) (from the Phase 4 roadmap) [Low]
- [ ] Draw the background and scenery as a GPU plane, so panning and scrolling move in fractions of a pixel (the camera's blended position is already there, `camera.rs`); it must carry the per-pixel depth picture that hides characters behind scenery (from the Phase 4b roadmap) [Medium]
- [ ] Smooth models: tessellate the 3D models (PN triangles or similar) into curved surfaces, keeping sharp edges sharp (per-edge creases above an angle, straight so no cracks open) [Medium] *(2026-11-21: the user's idea. Study done (`StudyMeshes.sh`; `RUNTIME.md`, "The models' shapes"): a character is one body mesh of 176–640 faces plus a few small parts; meshes clean (no edge of more than two faces), neighbours by position index; the poses are written into the positions every frame (normals per frame, neighbours once); angles between faces median 28–32°, no gap between facets and creases, a threshold of 60–75° keeps 12–28% of edges sharp. Prototype (2026-11-21, then opt-in `--smooth-models`, `--smooth-level`, `--smooth-crease`; `smooth_models.rs`; `RUNTIME.md`, "Smooth models: the prototype"): a part's first draw from the game's index list is its visible faces in order; curved PN triangles with straight crease edges, projected by a fit to the draw's own vertices; seen in saved frames of the battle and the walk (rounder heads and limbs, no cracks), about 1.5 ms a frame. Sharp edges rounded off (the user's wish, same day: only over the edge, corners kept, a little softened): narrow bands across each sharp edge (quadratic, explicit) and fans at their points, the default with `--smooth-models` (`--smooth-round`, `--smooth-corner`; `--smooth-round 0` keeps edges sharp); no cracks (unit test). The user chose the wide rounding (`--smooth-round 0.33 --smooth-corner 2`, now the defaults; everything curved looked goofy) but found it far too slow; each part's layout is now worked out once and kept, and the drawn-over marking uses the game's triangles: about 1 to 3 ms a frame (battle, 3x; was 5). Characters only since the same day (the user: crates' trim panels bent into flaps; `--smooth-objects` for every object). That left the crates bent (the user: "exact same problem"): breakable crates draw as characters too; a `--log-smooth` run of the user's battle showed their class (vtable 0x50e1f8, kind 1017, `04em_wcrate1`..`6`), now left out (2026-11-21; seen on screen by the user: crates flat again). Cheaper (the user, same day: still not satisfied with the speed): level 2 tried as the default (half the triangles) but the user found it looked worse, so level 3 stays; the per-frame lists made flat (two instead of two per face), a faster acos for the normals' weights; smoothing 15.4 µs a part at level 3, about 0.64 ms a frame in the battle (11.4 µs at level 2); `--log-smooth` now prints that time. `--wireframe-characters` (the user's wish, same day): the characters drawn as lines, smoothed or the game's own (the selected character's grid marker is one of its parts, so it shows as lines too). Density (the user, same day: the feet far too dense): a face becomes about 39 triangles (Trantigne's body: 42% curved pieces, 39% band halves, 19% fans), whatever its size, so small faces with many sharp edges look densest; bands now cut across by their bend (`--smooth-band-step`, default 30° a step): 21,222 → 17,766 on that body. Then (the user: still a bit dense, limbs too) every edge is cut by its length on screen when the part is first drawn (`--smooth-detail`, 3 game pixels a step by default: the user's pick over 4, at most the level; neighbours share each edge's steps): bodies 1.3 steps per edge on average instead of 3, the battle run's triangles 37.8 M → 17.8 M, filled pictures at 6x look the same, seen on screen by the user (better with 3 than 4). All told, what smoothing adds to a frame went from about 1.7 to 1.1 ms (3x, battle). On by default since the same day (the user's word; `--no-smooth-models`, `--original-models`). Volume kept and heads rounder (the user, same day: characters thinner, soldiers' heads still boxy): bands now cubics passing through the edge (`--smooth-fill 1`) and edges sharp only from 90° (`--smooth-crease 90`), the user's pick from side-by-side frames (`CompareSmooth.sh`); also cheaper (22.7 M triangles in the battle run instead of 37.3 M; not yet seen on screen in play). Weapons in the characters' hands no longer smoothed (the user: they looked inflated): only models drawn by `character_draw_model` are, not those `character_draw_weapon` (f_004294f0) draws (hook on `object_draw`; not yet seen on screen by the user). Exploding barrels smoothed (the user's wish): by their model's name (`beczka`, in `SMOOTH_MODELS`, the crates' class otherwise), with their own sharp angle of 60° (sides round, rims stay edges); not yet seen on screen (out of view in the runs). All people and creatures among the game's 44 actors smoothed (the user, 2026-11-22; `ListActors.py` lists them from the game's data): thieves, hounds, NATO soldiers, Spetsnaz, corpses, the singing mutant, and the pontoon; props (pipes, logs, machines, barriers, bathtubs, smoke) left alone; not yet seen on screen except the laboratory's soldiers. Barrels and other scenery (the user, same day: there are many such objects): instead of a list of what to leave, a list of what to smooth: the game's object loader (`object_load`, f_004310f0) makes each kind by its file's extension, and only `.hro` and `.ftr` (`character_create`, f_004bc6c0) are heroes and fighters; their 17 classes are smoothed, the other 6 classes drawn the same way (`.act` animated scenery, `.obs` crates, `.obs_i`, `.are`) are left alone, except actors named in `SMOOTH_ACTORS` (`ponton`, `singingmutant`, the user's pick; `l_nato1`..`5`, the laboratory cutscene's NATO soldiers, after the user saw their blocky heads; `--log-smooth` prints every actor's name to add more) (`CharacterClasses.py`; not yet seen on screen by the user, barrels included). Not yet: the new speed seen on screen by the user, the shadow map and the characters' own lighting still from the coarse faces, the per-vertex work trimmed further)*
- [ ] Shadow maps: check them in other locations (indoors, other lights), in the zoom (Lucky's critical hits) and in widescreen; tune the strength and spread where they look wrong [Medium]
- [ ] Draw projectiles and effects between ticks too, like the camera and the characters (`characters.rs` covers characters only): flying projectiles, explosions, fire, smoke, muzzle flashes and other particles still move in 30 steps a second [Medium]
- [ ] Screen shake by game time: `location_frame` (`f_004205b0`) adds a random offset (`rand()%6` or `%4` while 0x59286c runs) on every drawn frame, so it shakes twice as fast at 60 frames a second as at 30, and again twice as fast at 120. Tie it to ticks and blend between them, keeping an `--original-…` switch. Found 2026-11-17 [Medium]
- [ ] Find the other animations the game advances per drawn frame instead of per tick (like the facing arrows, `facing_arrows.rs`), which run faster at 60 and faster still at the display's own rate (120 Hz): candidates are the main menu's lens flare, the loading spinner, highlights and blinking in the battle panel. Look for counters increased in drawing functions. Found 2026-11-17 [Medium]
- [ ] Blend the other screens between ticks too: the inventory, the map and the dialogues change their picture only every tick (30 a second; `RUNTIME.md`, "The inventory's smear"), so their scrolling and animations move in 33 ms steps [Low]
- [ ] Optimisation: no new vectors per Unlock: `paint_pixels` and `paint_depths` build new 640×480 vectors every time (the changed mask, its grown copy, the values, MetalFX's opaque copy), about 9% of the game thread at 60 Hz (`RUNTIME.md`, "Power: what stays busy"); keep them in the renderer and reuse them [Low]
- [ ] The in-game Escape menu shares screen 3 with the main menu, so it keeps MetalFX; give it the sharp filter like the rest of the interface (find what tells the two apart) [Low]
- [ ] Mod support: a way for others to add hooks and data without rebuilding the port (from the Phase 5b roadmap) [Low]
- [ ] gfx: add detail where meshes stretch textures a lot [Medium] *(2026-11-19: the user: MetalFX upscaling did less than hoped, some meshes stretch textures on their vertices a lot. First try, dropped the same day: a detail grain where a triangle stretches its texture reached about 1% of the battle picture at 3.5× and was barely visible even at full strength; the user dropped it and the code is removed (`RUNTIME.md`, "a detail grain"). Which meshes the user means not yet known. Next ideas: an AI upscaler (Real-ESRGAN, cached per texture; a download), measuring the worst-stretched triangles)*
- [ ] Show the damage range and hit chance when attacking enemies [Medium]
- [ ] Change `Saves/Registry.reg` into a readable config file (INI, JSON or similar) [Medium]
- [ ] Reduce the frame rate to 30 fps while the game is in the background [Medium]
- [ ] Tranquilized human enemies should play the kneel animation, as when they defend [Low]
- [ ] Frozen status text is missing (the wording was short: check which screen or label shows the frozen state and add its text) [Medium]
- [ ] Invisible enemies should be introduced earlier in the game [Low]

## Bindings

_(none yet)_

## Native

_(none yet)_

## Process

- [x] Move the `RESULTS.md` files (`Tools/Analysis/`, `Tools/Recompiler/`, `Source/Runtime/`) to `Docs/` [Low] *(2026-11-23: now `Docs/ANALYSIS.md`, `Docs/RECOMPILER.md` and `Docs/RUNTIME.md` (named by their part, since all three share a folder); every reference updated (AGENTS.md, the Docs files, scripts and code comments); in-file paths that were relative to the old folders made full)*

## Release

Moved from `PROJECT.md`'s roadmap (Phase 6), 2026-11-17. Recompiled binaries are published only at release, never during development.

- [ ] Settle the two release questions first (`PROJECT.md`, open questions: which exe versions; prebuilt binaries vs. "the game's code in another form") [Low]
- [ ] Setup and launcher app in Rust: provide the game (GOG installer or folder), verify it by checksum, run it with the prebuilt binaries, offer the start-up choices (device and options) [Low]
- [ ] Packaging: Mac app bundle + prebuilt binaries + runtime; never game files or the exe [Low]
- [ ] FFmpeg: ship its license and credit, link to the exact upstream tarball and our build script; libraries stay dynamic [Low]
- [ ] Final check of what's distributed and how it's presented (credit the original developers, link to GOG) [Low]
- [ ] Signing and notarization (Developer ID); Apple Silicon only [Low]
- [ ] Option (undecided, not planned): a web version via WebAssembly. Keep it possible: one 32-bit guest address space, platform code behind one runtime layer, no reliance on real OS threads in the core, exception unwinding in our own runtime [Low]
