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

**Categories** (follow the folders in `CLAUDE.md`):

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

- [x] Hide the in-game cursor during videos; the macOS spinner cursor appears instead [Runtime · Medium] *(2026-11-15: the hardware cursor is hidden while the game draws none, as in videos: check on screen)*
- [x] Fix the in-game cursor staying visible after the real cursor leaves the window [Runtime · Medium] *(2026-11-15: the hardware cursor isn't in the picture; outside the window the Mac's arrow shows: check on screen)*
- [x] During videos, window events wait until the video ends: Ctrl+Cmd+F, the green button and keys apply late, so full screen looks broken at first. Probable cause fixed 2026-11-15 (the video player redrew the same picture hundreds of times a second and every redraw went to the window's thread; repeats are now dropped): check on screen [Runtime · Medium]
- [x] After alt-tabbing, a double cursor often appears: the game does not always hide the system cursor [Runtime · Medium] *(2026-11-15: with the hardware cursor the game's show and hide requests are ignored and only one cursor exists: check on screen)*
- [x] Aim/attack mode does not block interaction with the interface; it should be cancelled, as if the right mouse button was pressed [Runtime · Medium]
- [x] The window's close button does nothing; only Cmd+Q closes the app [Runtime · Medium] *(2026-11-16: the game's main handler swallows WM_CLOSE, so user32.rs sets the game's quit flag 0x535888 directly; the game ends through its own exit; repro: `Source/Runtime/CloseTest.txt` (script `close`); check on screen)*
- [ ] High GPU usage, even in the main menu. The game's Flip waits for the 60 Hz refresh (ddraw.rs, `wait_for_refresh`), so a cap exists on that path; check where the GPU load actually comes from before changing anything [Runtime · Medium]
- [x] The zoom onto a hero (seen on Lucky's critical hits) is very choppy on Metal [Runtime · Medium] *(2026-11-17: cause (`Source/Runtime/RESULTS.md` "The zoom: study"): our `GetCaps` reported no stretch blits, so the game used its CPU zoom (`draw_background_scaled` `f_0042ff30`, 640×480, nearest neighbour), and the zoom moved only on ticks, 30 a second. Fixed ("The zoom on the GPU"): stretch blits reported, the game's hardware zoom `Blt` drawn on Metal at the window's size with the exact view, the zoom blended between ticks (`zoom.rs`, `camera.rs`; `--software-zoom`, `--tick-camera` for the original). Tests pass (no test run zooms); seen working on screen by the user, 2026-11-17)*
- [x] The mouse stays trapped when the game is not in focus, e.g. when Mission Control opens [Runtime · Medium] *(2026-11-17: fixed, per the user)*
- [ ] MetalFX in the main menu creates weird lines along the edges of the picture [Runtime · Medium]
- [x] In widescreen, the loading screen spinner is sometimes duplicated: part of it appears again on its right [Runtime · Medium] *(2026-11-18: after leaving a location (not after a load from the menu): the squeeze transition's spinning sprite, centred at x 427 in an 854 frame, stayed on the screen, and the loading spinner (at 320, its own box only) covered all but its right part. `before_loading` (widescreen.rs, from `start_loading_animation`'s hook) paints that box black first; `--original-loading-spinner` keeps it. Seen in saved pictures (`ReproBattle.sh --widescreen 854`), software and Metal: check on screen)*
- [ ] In widescreen, the enemy turn and player turn text appears offset to the left [Runtime · Medium]
- [x] Positional audio is not working correctly in widescreen [Runtime · Medium] *(2026-11-18: `sound_place_volume_pan` (`f_00432a70`) takes the screen's centre as the camera + 320.0, plays sounds within 320 px of it at full volume and pans only past 320 px (half the 640 screen: on screen means loud and centred). At 854 the centre is 427 and a sound at x 640-854 played quieter and panned. Now the centre and both 320s move out by half the extra width while it runs (`sound_centre`, widescreen.rs); `--original-sound-centre` keeps them. Seen in the camera log (`ReproWidescreen.sh 1 800 854`): a sound at screen x 724, before volume 0.55 pan 0.07, now 1.0 and 0; one 186 px past the left edge keeps its pan. Not yet heard)*
- [x] In widescreen, the camera does not centre the character when walking outside combat [Runtime · Medium] *(2026-11-18, the user's report: the camera's follow code puts the character (or a point) at x 320.0 (0x508e34; `f_0045bfc0` per tick, `f_0045ba90`, `f_0045bb50`, and `f_0045c160`/`f_0045c270`, which also take the centre as the camera + 140h). Now 0x508e34 is the wide frame's middle (`camera_centre_sync`, every frame) and the two 140h are width patches (x1/2); `--original-camera-centre` keeps 320. Seen in saved frames (`WideWalkLeft.txt`, 854): the selected character stops at x ~430. Not yet on screen. 2026-11-18: also the camera glide (`camera_glide_init` `f_004c8f40`, after a battle step or ground action and with some battle messages) and the scriptlet runner's camera jump (`f_00478980` through `camera_move_to`): both take 320 off a map point (as −140h), and a replacement hook now moves the point left by half the extra width (`camera_move`, same switch). The glide's hook is seen to run in a battle step (`WideBattleStep.txt`), but that battle's map is 640 wide, so the camera can't move at 854 and the picture is the same; the scriptlet jump was not reached in any repro (saves 1, 2, 31, a new game's start). Unit test only for both; not seen on screen)*
- [x] In widescreen, tooltips appear behind the HUD [Runtime · Medium] *(2026-11-18: the window draws the scaled panel again over the frame (its sharp layer, `draw_scaled`), so whatever the game draws over the panel later was hidden: tooltips (`tooltip_draw`, with the quick-save toast), the text beside the mouse (`cursor_text_draw`), the game's own cursor (`--software-cursor`). Now these draws run through `over_panel`, which compares the panel's rows before and after and cuts holes in the layer where pixels changed, so the frame's own shows there. Seen in saved pictures as shown (`shown_NNNNNN.bmp`, new: the frame with the layer over it), `WideTooltip.txt`: the "Inventory" tooltip and the cursor over the scaled panel; the holes are made on Metal too. Not yet on screen)*
- [ ] The level screen is not centred: it sits a bit to the right, and centring should ignore the level number panel on the left. When it hides, it can still be seen lingering on the right [Runtime · Medium]
- [x] In widescreen, the battle summary screen is not centred [Runtime · Medium] *(2026-11-18: `battle_summary_start` (`f_00451d70`) put the box at x 10, as on a 640 screen; now a width patch adds half the extra width (x 117 at 854), and the start's hook undoes an earlier summary's move of the Close button's rectangle; `--original-battle-summary` keeps x 10. Seen in saved frames (`--victory`, new: a battle won as the developer key F7 does; `WideVictory.txt`), the centred Close button works; not yet on screen)*
- [x] The transition from the battle summary screen back to non-combat gameplay shows artefacting [Runtime · Medium] *(2026-11-18, widescreen only (4:3 is a clean cross-fade): the cross-fade keeps four pictures in the copy buffer, but the buffer stayed four 640 pictures big and the step to the third picture stayed 12C000h, so the new location was read and written at 640 sizes, past the buffer's end (half the frame squashed, the rest striped). Now the buffer (x3840) and the five steps (x1920) are width patches. Seen in saved frames at 854, software and Metal; the MMX path (widths that are multiples of 4, e.g. 768) not seen: the repro doesn't reach the battle at 768. Not yet on screen)*
- [ ] The bottom part of the inventory HUD list does not tile properly [Runtime · Medium]
- [x] In widescreen, the game over screen covers only the 4:3 part of the left side [Runtime · Medium] *(2026-11-18: the screen is a darkened still the game copies from the screen, 640 × 480, into a buffer of that size (`game_over_start`, `game_over_update`). Now the copy's width is a width patch, the buffer is made for the widest frame (hook on `game_over_start`), and the texts are centred in the wide frame (hook on `draw_menu_text` while the game over is the mode). Seen in saved frames with `--game-over` (854 software and Metal, 640 as before; "NO" goes to the main menu, `WideGameOver.txt`), not yet on screen or after a real defeat. The user then saw the last column not red: the fade's MMX rows do 4 pixels a step and missed the last 2 of 854; now the screen copies and the fade run without MMX when the width isn't a multiple of 4 (`without_mmx`), which also fixes the same 2 columns in the fades between locations; seen in saved frames (software and Metal: only the texts aren't red))*
- [ ] When the Garcia monster performs a melee attack, it slices twice but damage is applied once [Runtime · Medium]
- [x] In widescreen, the weapon skills and character stats popups (the panel's lower right buttons) slide in from the 4:3 edges, not the screen's [Runtime · Medium] *(2026-11-18: the panel drew them into its scaled picture, clipped to its 640 columns (and scaled, their tops off the frame). Now drawn apart, unscaled, at the frame's left (weapon skills) and right (stats) edges, their mouse moved with them (`widescreen.rs` `draw_popups`, `popup_update`); seen in saved frames (`WideScaledStats.txt`, `WideScaledSkills.txt`: the scroll arrow works), not yet on screen. The item list stays in the scaled panel)*
- [x] In widescreen, the level-up screen shows past the 4:3 edge before it should, then slides to the 4:3 middle [Runtime · Medium] *(2026-11-18: it is the stats popup as the current mode (`hero_add_experience` opens it at 250,40), drawn straight into the wide frame from x 700. Now its x is moved while it draws, so it starts past the frame's right edge and ends centred, and the mouse is moved back while it updates (`widescreen.rs` `level_up_draw`, `level_up_update`); seen in saved frames with `--level-up` (`WideLevelUp.txt`: + and Accept work), not yet on screen)*
- [x] In widescreen, the cutscene letterbox bars (PANORAMA_ON) stop at x 640 [Runtime · Medium] *(2026-11-18: `location_mode_draw` (`f_0045ac10`) draws them 640 wide; now two recompiler width patches (hooks.txt), so they span the frame, 640 in 4:3; the scaled panel's window layer leaves out the rows under the bottom bar, which the original draws over the panel. Seen in saved frames with `--panorama` (854 software and the Metal window picture, and 640), not yet in a real cutscene or on screen)*
- [x] The arrows shown while turning a hero pulse too fast: their speed depends on the frame rate [Runtime · Medium] *(2026-11-17: the game adds 1 radian to their pulse on every drawn frame (`facing_arrows_draw` `f_00453380`), so at 60 frames a second twice as fast as at 30; now one step per tick (30 a second), blended between ticks (`facing_arrows.rs`, `--frame-arrows` for the original). Not yet seen on screen)*

### In the original game

Bugs in `gorky17.exe` itself (moved from `PROJECT.md`, 2026-11-17). The port keeps the original behaviour (or stops with a clear message) until a fix is made; every fix keeps a switch for the original (`--original-…`). Numbers stay as they were, since code and `RESULTS.md` refer to them. Add every new find here.

- [ ] **1. Possible freeze during loading** (`f_0041cc00`, the jump at 0x41cc09): the main thread reads the loading thread's "busy drawing" byte (0x54c78c) once; if set, it jumps to itself forever (`while (busy) {}` on a plain variable). Hangs if a loading-screen frame is half drawn: rare. Found 2026-11-14 (`ThreadStudy.py`, `Source/Runtime/RESULTS.md`). Kept: threads take turns, so it stays possible [Runtime · Low]
- [ ] **2. Wrong routine patched** (0x43d506, copied code): the patcher of 0x43bd00 (`f_0043d880`) is applied to the copy of 0x43be40, which then runs (`f_0043a550`); four patches land on opcodes. Probably never runs (unconfirmed). Found 2026-11-14 (`analyzer code-copies`). The port stops with a fatal message if it ever runs (`rt_copied_code`) [Native · Low]
- [ ] **3. Thread handle leaked** (`f_00410ef0`, minor): one per loading screen, never closed. Kept (our handles cost nothing) [Runtime · Low]
- [ ] **4. A 1-pixel black frame around the 640×480 picture** (the game's own drawing, menu and some in-game screens): on the load/menu screen rows 0 and 479 and columns 0 and 639 are black; some screens have only a dark bottom row. The game writes it (an experiment with every untouched pixel magenta still gave black there). Seen as a thin dark line at the window's edge. Found 2026-11-16, frames in `Source/Runtime/RESULTS.md`. Kept as drawn [Runtime · Low]
- [x] **5. Ammo can vanish when taken from a chest** (`chest_take_items` `f_004570c0`, Take All / Take Selected): for ammo (item kind 10) the code adds the count to the active hero's own stack of that id (`find_owner_item_stack` `f_0047d880`) if there is one, and flags the chest's item deleted either way, so a hero without such a stack loses it (Cole Sullivan's 5 darts, quick save slot 31; how his zero-count stack went is not determined). Fixed 2026-11-17 (`chest_take.rs`, `--original-chests` for the original). Not changed: the count dialog (`f_004b3630`) still needs a stack on both sides [Runtime · Medium]
- [x] **6. An item held on the mouse vanishes when the inventory is closed** (`inventory_update` `f_0042dec0`): picking an item up sets its place to 0 (0x42e33a; held item at 0x5a5c18); Escape closes the screen (`inventory_close` `f_0042dd70`) without looking at the held item, which keeps its owner in place 0 and is gone at the next location change. Fixed 2026-11-17 (`inventory_close.rs`, `--original-inventory` for the original). Probably also how the Napalm Launcher, a Tranquilizer and Matches went (`PROJECT.md`, open questions) [Runtime · Medium]

## Analysis

_(none yet)_

## Recompiler

_(none yet)_

## Runtime

- [x] Allow the window to be resized while keeping the internal game resolution and aspect ratio [Medium] *(done 2026-11-15: also full screen with Ctrl+Cmd+F, the green button or `--fullscreen`)*
- [x] Uncap the cursor's update rate, or use the hardware cursor, before uncapping the frame rate [Medium] *(done 2026-11-15: the Mac's own cursor with the game's pictures, all cursor kinds; the main menu's cursor is a 3D lens flare and stays the game's; `--software-cursor` for the old one)*
- [ ] Render at an uncapped frame rate, with only game logic running at a fixed rate [Medium] *(partly, 2026-11-17: `Flip` now waits for the display's own refreshes (`vsync.rs`, a display link; 120 Hz on a ProMotion display: 8.33 ms a frame in a visible window, 2 of 1200 frames a refresh late; seen on screen by the user); 2026-11-16/17: the game stays at 30 ticks a second, drawn at 60; the UI at the mouse (`ui_mouse.rs`), the camera (with its zoom) and characters blended between ticks (`camera.rs`, `characters.rs`); not yet: the background in fractions of a pixel, projectiles and effects, and rates above 60 Hz)*
- [x] Allow the player to skip videos [Medium] *(2026-11-15: the game's player already stops on Escape, Space or a mouse button; scripted Escape now skips them, and the window-events fix above should let a real key through too: check on screen)*
- [x] Let any key or mouse button skip the intro videos at launch, before the main menu; in-game cinematics skip with Escape only [Medium]
- [x] Keep the loading-screen spinner visible for a minimum of 2-3 seconds, since it disappears too fast on modern computers [Medium] *(done 2026-11-16: at least two full turns of its 20 frames, 0.8 s, even when loading is done; `loading.rs`: check on screen, and say if it should be longer)*
- [x] Render 3D graphics at high resolution [Medium] *(2026-11-16: Direct3D on Metal draws at the window's own size with 4x MSAA, the default since 2026-11-16, `direct3d.rs`)*
- [x] Trap the mouse cursor inside the window, since the camera moves when the cursor reaches the screen edges [Medium] *(2026-11-15: held while the window is active and the game is played, free in the main and Escape menus; `--free-cursor` turns it off: check on screen, windowed and full screen)*
- [x] In the Mac's Low Power Mode, draw at most 60 frames a second [Medium] *(2026-11-17: `vsync.rs` asks the display link for 60 a second while `isLowPowerModeEnabled` (looked at about once a second), `--low-power` forces it; checked with `--low-power` in a visible window: 60 Hz, 16.67 ms a frame; the Mac's own setting switched while playing is not yet seen)*
- [ ] Add camera panning with two fingers on the trackpad [Medium]
- [ ] On clicking a monster, also show its potential attack range, not only its possible movement [Medium]
- [x] Add quick save and quick load keybinds [Medium] *(2026-11-16: F5/Cmd+S and F9/Cmd+L, slot 31 first in both menus, "continue" counts it, a fading toast top left; repro shows save, load and both menus work; the real keys, Cmd, the toast's look and a quick save in battle are not seen: check on screen)*
- [ ] Render text at high resolution, even when upscaled [Medium]
- [x] Make the item selection popup larger, so no scrolling is needed [Medium] (implemented 2026-11-16 as columns; waiting for the user to try it)
- [x] Show weapon charges on the item pictures in the item list, not only for the weapon in hand [Medium] *(2026-11-17: done in `item_list.rs` (`draw_charges`): a weapon whose class has charges (vtable 0xd0; six classes, e.g. Shocker, Flame Thrower: `[item+0x1ab4]`) gets the battle panel's battery in its cell, red with the number above 0, green alone at 0, as `battle_panel_draw` (`f_004b1d50`) draws it for the weapon in hand. Seen in pictures of the user's quick save (Ovitz's Shocker, Trantigne's Flame Thrower, both at 0: green battery); the red battery with a number is not seen. The inventory screen's item grid is unchanged)*
- [ ] Allow panning all scroll panels with two-finger trackpad motion [Medium]
- [ ] Add difficulty levels beyond the default Normal, including a harder one [Medium]
- [ ] Support a widescreen aspect ratio [Medium] *(2026-11-17, step 1 of several: in full screen only, never past the scenery. `widescreen.rs`, `--widescreen WIDTH` for tests: the game draws the location as wide as its map allows (battles are 640×480 maps and stay 4:3), characters in place, seen in saved frames with `--software`. 2026-11-18: battles follow the same rule: 34 of 44 battle pictures are wider than 640 and get the wider view; the 10 exactly 640 wide (and any map narrower than the screen) are zoomed to fit (the user's choice: 1.334 at 854), seen in the repro battle's saved frames; the battle camera centres on the character with the wide width; a battle wider than 640 not seen yet (no save in one). 2026-11-18: shown in the window in full screen only (width from the widest display at start, the full screen's shape per frame, 640 in a window), on Metal too, with the hardware zoom; seen in saved frames, windowed frames identical to the original; not yet seen on the real screen. The mouse right of 640: the game's three fixed 640s (`edge_scroll_jump` at x > 620, `ground_point_act` ignoring x ≥ 640, cursor text left of 638) are recompiler patches now (hooks.txt `width` lines); seen in repros (no scrolling at x 700, a ground click at x 780 walks the party there; `--original-mouse-bounds` shows the old behaviour). The interface centred (2026-11-18): the battle panel (drawing and mouse) and the full-screen panels (640 screens, centred by the window); seen in saved frames. Shadows offset on Metal (the user's report, 2026-11-18): fixed, the shadow cells were made for 640 (`set_shadow_grid`); the fades between locations 640 wide with bars (the user's report): fixed, wide fades (46 width patches with multipliers, the fade's location frame, the clear rectangle); both seen in saved frames only. The strips beside the centred panel showed the rows below the map (never redrawn; the panel hid them in 4:3): now filled with the panel's small buttons, shutters closed (the user's idea), clicks there do nothing; seen in saved frames only. Then the panel scaled to the width instead (the user's choice, 2026-11-18; the strips stay as `--centred-hud`): drawn into a 640 scratch picture, scaled onto the frame and drawn again by the window straight from the panel's pixels to the screen's (sharp, one scaling: the user found the twice-scaled panel blurry), bottom edges together; a closed button each side so it is less tall (the user's idea: 718 wide, 1.19 at 854); the mouse mapped back (with the last frame's width); the camera's limit below the map scaled with it (59 rows at 854); a click on a side button does nothing; seen in saved frames only (slot 2, a battle, Metal and software), the inventory button works. The weapon skills and stats popups slide in from the frame's edges, unscaled (the user's report, 2026-11-18); seen in saved frames only. The level-up screen comes in from the frame's edge and stops centred (the user's report, 2026-11-18); seen in saved frames only. Not yet: five modes with their own windows (chest, giving items, count dialog?), the timed bar at y 440, a battle wider than 640 to see the camera glide in (the walking camera, glides and scriptlet jumps are done, 2026-11-18). `Source/Runtime/RESULTS.md`, "Widescreen, step 1", "Widescreen in battles", "Widescreen: narrow maps zoomed to fit", "Widescreen in the window, in full screen only" and "Widescreen: the panel scaled to the width", "Widescreen: the panel's side popups and the level-up screen")*
- [ ] Add two active weapon slots that can be switched between quickly [Medium]
- [ ] Add tooltips to UI elements, many of which don't explain what they do (to evaluate further) [Medium]
- [ ] Make hiding the interface panel easier to understand. In the original game Space hides and shows the panel without any message: `game_keys_update` (`f_0045a870`) flips the "panel shown" byte 0x5247d0 when `key_pressed` (`f_00404250`, 0x20) reports Space, except while `game_state_blocks_save` is true. The user has twice pressed it by accident, and the HUD looked lost; the inventory and menus still draw. Ideas: a short "Interface hidden: press Space" note on screen, a different or extra key, or an option to turn the toggle off; keep the original with an `--original-…` switch. Found 2026-11-17 [Low]
- [ ] Allow reusing an item stack multiple times without reselecting it [Medium]
- [ ] Rebalance weapon armor penetration: many weapons have similar values. Low-caliber weapons should still do good damage to lightly armored enemies, and large calibers should be saved for armored ones [Medium]
- [ ] Redesign stat distribution: players dump every point into Luck, because it is unclear what each stat does and why there is a choice. Make each stat's effect clear and give the choice a real trade-off [Medium]
- [ ] Balancing: tranquilizers should stun for one round only [Medium]
- [ ] Balancing: increase enemy health in hard mode (depends on the difficulty levels task above) [Medium]
- [x] Return items held by other characters to the player when those characters leave the party at story points [Medium] *(2026-11-16: done in `party.rs` (hook on `party_refresh`), builds and starts fine, seen with the user's save, moving south: Bt leaves, 11 items go to Sullivan, no crash, the dialogue starts (`ReproParty.sh`); the other departures and Medusa's special items are not seen)* *(2026-11-17: now hands items over the way the game's give does: ammo added to the leader's stacks, owner through `set_item_owner`, equipped items back to the bag; the user's quick save repaired with `--repair-items`, bt left there before the fix)*
- [ ] Deinterlace videos [Medium]
- [ ] Balancing: the flammable status effect should last longer than one player turn [Medium]
- [ ] Balancing: flammable has no effect on flame-resistant enemies, which also makes vodka's flammable setup useless against them. Decide whether resistance should reduce the effect rather than cancel it [Medium]
- [ ] Apply the game's volume settings (registry `mvolume`, `cvolume`, `vvolume`, `sound`) to our mixer (from the Phase 3/4 roadmap) [Medium]
- [ ] Check that every option the game offers is kept between runs (`Saves/Registry.reg`) (from the Phase 4 roadmap) [Low]
- [ ] Draw the background and scenery as a GPU plane, so panning and scrolling move in fractions of a pixel (the camera's blended position is already there, `camera.rs`); it must carry the per-pixel depth picture that hides characters behind scenery (from the Phase 4b roadmap) [Medium]
- [ ] Shadows on the GPU: redraw the game's blocky shadows from the characters' real geometry and the scenery's depth mask. Study in progress (`--log-shadow`, `FitProjection.py`; `Source/Runtime/RESULTS.md`, "Shadows on the GPU"): the projection is fitted for the battle, height not yet confirmed; first check whether the Metal path shows the game's own shadows at all (none seen in the battle repro's frame 700) [Medium]
- [ ] Draw projectiles and effects between ticks too, like the camera and the characters (`characters.rs` covers characters only): flying projectiles, explosions, fire, smoke, muzzle flashes and other particles still move in 30 steps a second [Medium]
- [ ] Screen shake by game time: `location_frame` (`f_004205b0`) adds a random offset (`rand()%6` or `%4` while 0x59286c runs) on every drawn frame, so it shakes twice as fast at 60 frames a second as at 30, and again twice as fast at 120. Tie it to ticks and blend between them, keeping an `--original-…` switch. Found 2026-11-17 [Medium]
- [ ] Find the other animations the game advances per drawn frame instead of per tick (like the facing arrows, `facing_arrows.rs`), which run faster at 60 and faster still at the display's own rate (120 Hz): candidates are the main menu's lens flare, the loading spinner, highlights and blinking in the battle panel. Look for counters increased in drawing functions. Found 2026-11-17 [Medium]
- [ ] Blend the other screens between ticks too: the inventory, the map and the dialogues change their picture only every tick (30 a second; `Source/Runtime/RESULTS.md`, "The inventory's smear"), so their scrolling and animations move in 33 ms steps [Low]
- [x] Make the Lock/Unlock bridge cheaper (profile 2026-11-17, `Source/Runtime/RESULTS.md`, "What a frame costs"; `ProfileRender.sh`, `ProfileBridge.sh`) [Medium] *(2026-11-17: the main cost was not the bridge but the window sharing the game's Metal queue: every frame waited for the display. Now the window has its own queue, synchronised by shared events; a battle frame 8.33 → 4.7–5.5 ms (unthrottled), the CPU's wait at Lock up to 6.4 → 0.3–1.1 ms; also `Unlock` paints only changed rows, buffers and MetalFX textures reused. Tests ok, pictures unchanged; seen working on screen by the user, 2026-11-17)*
- [ ] Optimisation: no new vectors per Unlock: `paint_pixels` and `paint_depths` build new 640×480 vectors every time (the changed mask, its grown copy, the values, MetalFX's opaque copy), about 9% of the game thread at 60 Hz (`Source/Runtime/RESULTS.md`, "Power: what stays busy"); keep them in the renderer and reuse them [Low]
- [x] Less power per frame (`Source/Runtime/RESULTS.md`, "Power: what stays busy", "Less power") [Medium] *(2026-11-17: Low Power Mode draws without MSAA and with the sharp filter (GPU 49% → 16% at 60 Hz); an Unlock paints only pixels the twin doesn't show yet, its pass limited to them (exact with sharp; with MetalFX a few thousand pixels slightly different; `--paint-all` for the old); in the battle it saves little: the grid's tiles make half the screen change every frame. Reusing MetalFX's output was tried and removed (never the same picture). The Mac's own Low Power Mode switching the settings is not yet seen)*
- [x] MetalFX is the largest GPU cost at full settings (twice a frame over the whole picture) [Medium] *(2026-11-17: the interface is now painted with the sharp filter (the user's choice from a comparison), MetalFX only for the location's background and the main menu: one upscale a battle frame instead of two, GPU 3.5 ms a frame at 3.5x against 2.9 with sharp everywhere. Not seen on screen by the user yet)*
- [ ] The in-game Escape menu shares screen 3 with the main menu, so it keeps MetalFX; give it the sharp filter like the rest of the interface (find what tells the two apart) [Low]
- [ ] Mod support: a way for others to add hooks and data without rebuilding the port (from the Phase 5b roadmap) [Low]
- [ ] gfx: run character and object textures through MetalFX [Medium]
- [ ] Use a high-resolution soundtrack when it is downloaded from GOG [Medium]
- [ ] Make the main menu prettier in widescreen, e.g. with a fade on the left and right sides [Medium]
- [ ] Double the shadow resolution [Medium]
- [ ] Remember fullscreen mode between runs [Medium]
- [ ] Show the damage range and hit chance when attacking enemies [Medium]

## Bindings

_(none yet)_

## Native

_(none yet)_

## Process

_(none yet)_
- [x] Item tooltips: second row with weapon damage and armor percentages, healing amount on the second row (implemented 2026-11-16; waiting for the user to try it and settle the wording and layout) [Medium]

## Release

Moved from `PROJECT.md`'s roadmap (Phase 6), 2026-11-17. Recompiled binaries are published only at release, never during development.

- [ ] Settle the two release questions first (`PROJECT.md`, open questions: which exe versions; prebuilt binaries vs. "the game's code in another form") [Low]
- [ ] Setup and launcher app in Rust: provide the game (GOG installer or folder), verify it by checksum, run it with the prebuilt binaries, offer the start-up choices (device and options) [Low]
- [ ] Packaging: Mac app bundle + prebuilt binaries + runtime; never game files or the exe [Low]
- [ ] FFmpeg: ship its license and credit, link to the exact upstream tarball and our build script; libraries stay dynamic [Low]
- [ ] Final check of what's distributed and how it's presented (credit the original developers, link to GOG) [Low]
- [ ] Signing and notarization (Developer ID); Apple Silicon only [Low]
- [ ] Option (undecided, not planned): a web version via WebAssembly. Keep it possible: one 32-bit guest address space, platform code behind one runtime layer, no reliance on real OS threads in the core, exception unwinding in our own runtime [Low]
