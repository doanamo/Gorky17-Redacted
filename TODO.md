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
- [ ] The mouse stays trapped when the game is not in focus, e.g. when Mission Control opens [Runtime · Medium]

## Analysis

_(none yet)_

## Recompiler

_(none yet)_

## Runtime

- [x] Allow the window to be resized while keeping the internal game resolution and aspect ratio [Medium] *(done 2026-11-15: also full screen with Ctrl+Cmd+F, the green button or `--fullscreen`)*
- [x] Uncap the cursor's update rate, or use the hardware cursor, before uncapping the frame rate [Medium] *(done 2026-11-15: the Mac's own cursor with the game's pictures, all cursor kinds; the main menu's cursor is a 3D lens flare and stays the game's; `--software-cursor` for the old one)*
- [ ] Render at an uncapped frame rate, with only game logic running at a fixed rate [Medium]
- [x] Allow the player to skip videos [Medium] *(2026-11-15: the game's player already stops on Escape, Space or a mouse button; scripted Escape now skips them, and the window-events fix above should let a real key through too: check on screen)*
- [x] Let any key or mouse button skip the intro videos at launch, before the main menu; in-game cinematics skip with Escape only [Medium]
- [x] Keep the loading-screen spinner visible for a minimum of 2-3 seconds, since it disappears too fast on modern computers [Medium] *(done 2026-11-16: at least two full turns of its 20 frames, 0.8 s, even when loading is done; `loading.rs`: check on screen, and say if it should be longer)*
- [ ] Render 3D graphics at high resolution [Medium]
- [x] Trap the mouse cursor inside the window, since the camera moves when the cursor reaches the screen edges [Medium] *(2026-11-15: held while the window is active and the game is played, free in the main and Escape menus; `--free-cursor` turns it off: check on screen, windowed and full screen)*
- [ ] Add camera panning with two fingers on the trackpad [Medium]
- [ ] On clicking a monster, also show its potential attack range, not only its possible movement [Medium]
- [x] Add quick save and quick load keybinds [Medium] *(2026-11-16: F5/Cmd+S and F9/Cmd+L, slot 31 first in both menus, "continue" counts it, a fading toast top left; repro shows save, load and both menus work; the real keys, Cmd, the toast's look and a quick save in battle are not seen: check on screen)*
- [ ] Render text at high resolution, even when upscaled [Medium]
- [x] Make the item selection popup larger, so no scrolling is needed [Medium] (implemented 2026-11-16 as columns; waiting for the user to try it)
- [ ] Allow panning all scroll panels with two-finger trackpad motion [Medium]
- [ ] Add difficulty levels beyond the default Normal, including a harder one [Medium]
- [ ] Support a widescreen aspect ratio [Medium]
- [ ] Add two active weapon slots that can be switched between quickly [Medium]
- [ ] Add tooltips to UI elements, many of which don't explain what they do (to evaluate further) [Medium]
- [ ] Allow reusing an item stack multiple times without reselecting it [Medium]
- [ ] Rebalance weapon armor penetration: many weapons have similar values. Low-caliber weapons should still do good damage to lightly armored enemies, and large calibers should be saved for armored ones [Medium]
- [ ] Redesign stat distribution: players dump every point into Luck, because it is unclear what each stat does and why there is a choice. Make each stat's effect clear and give the choice a real trade-off [Medium]
- [ ] Balancing: tranquilizers should stun for one round only [Medium]
- [ ] Balancing: increase enemy health in hard mode (depends on the difficulty levels task above) [Medium]
- [x] Return items held by other characters to the player when those characters leave the party at story points [Medium] *(2026-11-16: done in `party.rs` (hook on `party_refresh`), builds and starts fine, seen with the user's save, moving south: Bt leaves, 11 items go to Sullivan, no crash, the dialogue starts (`ReproParty.sh`); the other departures and Medusa's special items are not seen)* *(2026-11-17: now hands items over the way the game's give does: ammo added to the leader's stacks, owner through `set_item_owner`, equipped items back to the bag; the user's quick save repaired with `--repair-items`, bt left there before the fix)*
- [ ] Deinterlace videos [Medium]

## Bindings

_(none yet)_

## Native

_(none yet)_

## Process

_(none yet)_
- [x] Item tooltips: second row with weapon damage and armor percentages, healing amount on the second row (implemented 2026-11-16; waiting for the user to try it and settle the wording and layout) [Medium]
