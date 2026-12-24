# Interface and states

## Window size and full screen
- **4:3 lock is off by a pixel:** the Mac's aspect lock works in whole points, so windows end up 1–2 pixels off 4:3;
  gaps that small are stretched over rather than shown as bars (`display.rs`, `window.rs`).
- **Full screen** is winit's borderless full screen, a macOS space of its own.
- **The black ring around menu pictures is the game's:** the outermost rows/columns of the menu screens are black in the
  game's own frame (other screens: a dark bottom row). Cause not studied.

## The cursor
- **The game draws its cursor into the frame** (sprite set `mouse.spr`), so it lags a frame; by default the port takes
  those draws and shows them as the Mac's cursor instead (`cursor.rs`). Deterministic and background runs keep the
  game's.
- **Its picture** is made for the window's scale whenever the cursor or the scale changes: upscaled by MetalFX
  (`upscale-cursor`) the way the interface's pictures are (`pictures::upscaler_input`: colours spread, shape into the
  alpha), once for each picture and scale, waiting for the GPU (a few cursors of at most 45×45); else, and at 1× or
  below, each screen pixel the area-weighted average of the game pixels it covers. Background runs have no Mac cursor,
  so the unit test on `mouse.spr` checks the upscale.
- **The main menu's cursor is a 3D lens flare**, not a sprite; it stays the game's.
- **Check:** the only mismatch between predicted and drawn cursor pixels is during a fade to black (the fade darkens the
  cursor too). `cursor` group.

## Holding the cursor inside the window
- **Why:** in a window the mouse leaves the picture before the game's edge scrolling fires. The original clipped the
  cursor itself via `ClipCursor`; that has no macOS equivalent (`trap.rs`). It is held on the picture's rectangle
  (`display::fit_picture` of the frame last shown), not the whole content area: the bars beside a 4:3 picture in a wide
  window or full screen (the original's look, F1) are outside the game's view and its edges.
- **Platform:** winit has no confine mode on macOS and a window gets no mouse events once the mouse is outside, so the
  position is polled and warped back once per refresh; without `CGSetLocalEventsSuppressionInterval(0)` the Mac ignores
  the mouse briefly after each warp. On the very edge row the Mac shows its own arrow, hence the inset.
- **Not held** in the main/Escape menu (one screen) or at start-up. Unverified: which screen the videos run under.

## The loading spinner
- **The game drops the spinner as soon as loading ends**, so on a fast Mac it only flashes; the port holds it for two
  full turns (`loading.rs`, capped at 10 s). Checked by the `newgame` group.

## Quick save and quick load
- **The game has a debug quick save** (`game1.sav`) only behind the debug flag; not used (`quick_save.rs` adds slot 31).
- **The save thumbnail exists only while the menu is up**, and so does the menu font; quick save captures/creates them
  itself. The menu font has lowercase letters only.
- **Not determined:** which condition refuses F5 in the first battle. **Not seen:** real-keyboard keys, quick load in
  battle. Repro: `ReproQuickSave.sh`, `QuickBattle.txt`.

## The panel's buttons
- **15 buttons** (rectangles at 0x52b388, moved to the panel's place at its init): 0 inventory, 1 give, 2 the weapon
  slot, 3 the item list, 4 push, 5 defend, 6-11 the party's places, 12 end of turn, 13 weapon skills, 14 character
  stats. `battle_panel_update` hovers (0x52b380, with the button's tooltip, string.tab 502-511) and presses (0x52b384)
  only the buttons `panel_button_available` (`f_004b18a0`) offers, and acts on release; `battle_panel_draw` draws a
  pressed one's frame (game_box.spr 35-42; 38 the push, at the rectangle + 4, 1).
- **Shutters:** a table at 0x6c6038 (28 bytes a button: sprite set, closed flag, open and closed frame, place, current
  frame as a float); each tick a shutter moves a frame toward closed (9) or open (4) by the button's availability, and
  the draw puts it over the button last. Out of battle 4, 5 and 12 are never offered, so their shutters stay shut.
- **Keys:** the battle's normal mode (`f_00455340`) acts for buttons 0, 1, 5 and 4 on game keys 0x69, 0x67, 0x64 and
  0x70 (by their numbers likely I, G, D, P; not tried), each only when offered; the walk mode's keys (`f_00451510`) have
  only those of 0 and 1, so the push has no key out of battle.
- **The push button's face** in the panel picture (frame 0) is x 190-219, y 22-60 (a 1-pixel bevel around a dark green
  field); its icon covers x 192-215, y 29-57. The pressed frame is a render of its own, not a shifted copy.
- **Port** (`walk_heal.rs`): out of battle button 4 is a heal button, offered while its plan heals anyone (the plan and
  the drawing: the module's header). Its face is the release's own push face with the icon patched out (fixed
  coordinates in game_box.spr), with a raised cross drawn on it. Checking: `ReproWalkHeal.sh` (`hurt 60` leaves Sullivan
  70/130, Ovitz 90/150, Trantigne 60/120, then a click: 6 items, +170 HP, Trantigne two tapes to 120, Sullivan and Ovitz
  a bandage and a food each to 125 and 145, the most the bag can heal without waste, taken two from each hero's bag; the
  shutter shuts once nothing more fits; nothing with `--no-auto-heal-button`). The centred and scaled panels at 854 were
  looked at once (WalkHeal.txt with the button at 310,450 and 288,444). Unverified: MacFadden's bonus in play, and other
  releases' pictures (only the Polish release has been seen).

## The interface panel after a hidden state
- **Space hides only the panel in the original:** no other draw reads the flag, so the cursor, brackets, battle squares,
  the orange frame under the mouse and marks at the active hero's square (`square_frame_draw`; the marks in two steps,
  `square_marks_draw` works out the points and their pulse, `selection_marks_draw` draws the last ones worked out, so
  both are skipped or a battle hidden mid-turn kept the marks frozen), facing arrows, hover info, tooltips, state labels
  and battle messages stay, and out of battle the walk mode's draw (`walk_mode_draw`) shows over a usable object a
  cursor of its own sprite set and the object's name, and the active areas carry their pulsing arrows
  (`active_area_draw`), and a click on the ground leaves a ring where the party goes (`walk_target_draw`, class
  0x509884's draw, texture disturb.3df). The port skips those draws, the walk mode's whole draw included, while it is 0
  (`bare_screen.rs`); they only draw, so no state changes. The cursor and tooltips are skipped only inside
  `location_mode_draw` (the walk and battle modes), so other screens keep them; the burning flame stays (part of the
  status draw, but an effect). Check: `ReproHud.sh`'s input with `--no-panel-returns`, pictures with and without
  `--no-space-hides-interface`.
- **The game re-shows the panel (Space toggles it) almost never**, so an accidental hide persists everywhere; the port
  shows it again when a battle or cutscene starts/ends and after every load (`hud_restore.rs`). Repro: `ReproHud.sh`.
  Not seen: a cutscene start or end.

## The fade after a battle
- **What the game does:** Close on the summary draws the location once as it will be (its interface included, the
  summary gone), copies that frame and cross-fades from the battle's picture to it with `fade_draw`, a whole picture
  each frame.
- **Nothing of the window's goes over a fade frame:** the copy already has the panel in it, so the frame's panel layer
  is dropped (`widescreen.rs`) and so are the twin's letters and pictures ("The interface drawn on the GPU" in
  `InterfaceDrawing.md`, screen copies and fades). Kept, the summary stayed on one of the two flipped twins and showed
  at full brightness over every other frame, and the panel appeared only when the fade ended.
- **A location change must be a camera cut** of both position and zoom, or the previous location's zoom is blended in
  (`camera.rs`).
- **The game's MMX cross-fade is slightly off** (blue one step high on every 5th step); left as is.
- Repro:
  `INPUT=Source/Verify/Inputs/WideVictory.txt Source/Verify/Repro/ReproBattle.sh --background --deterministic --victory 1100 --widescreen-width 854 --no-wide-menu --metal-scale 2 --quit-after-frames 1850 --save-screens DIR --screens-from 1806 --screens-every 1`:
  the fade is frames 1812 to 1836, none of them with a `_shown` picture (nothing drawn over the twin), and
  `PrintBrightness.py --rows 800 960` gives the panel's rows of the last one's `_full` picture about as bright as the
  next frame's `_shown`.

## Blood from a hit
- **The game's rand() sequence also decides hits**, so the original particle init must still run; the extra drops use
  our own generator (`blood.rs`).
- **Fade timing is shared by all particle systems**, so it is changed only while a hit's particles tick or draw.
- **The drop's frames:** `particles_draw` draws a drop in flight with "RedCircle"'s frame 1 or 2 (solid blobs, 0.9 of
  its size) and a landed one with frame 3, a splat whose alpha thins halfway out and thickens again at the edge: a rim
  that suits the original's few large splats but rings each of the port's small drops like an outline (texture filtering
  and MetalFX play no part: `--no-upscale-textures` shows it too). The port draws its landed drops with a blob frame,
  picked by where the drop lies (`sprite_draw_world`'s hook). Checking: `ReproBlood.sh` with `--save-screens` from frame
  1450; `--dump-textures` shows the frames (64×64 ARGB 4444).
- **The late pass draws in list order, newest first:** `location_frame` walks the object list from its head, and every
  new object goes there (`world_object_add`, and copies of its linking inlined elsewhere, such as the attack code and
  f_004dc490). So a hit's blood drew over everything made after it: a later hit's damage number, the turn text, an
  explosion. The original's splats are gone in about a second; the port's last over twenty, which made it plain. The
  port moves the ParticleHits to the head before each frame's draw, from `draw_screen`: the main loop calls it outside
  every walk of the list (`location_frame` itself also runs inside location changes). The other objects keep their
  order.
- **World sprites are drawn one behind:** `sprite_draw_world` first draws the sprite queued before it
  (`sprite_batch_flush`), then queues its own; `location_frame` draws the last one after the late pass. Texts
  (`draw_menu_text`) are drawn at once, so the sprite queued just before a text is drawn over it. With the blood moved
  first, an explosion's sprite came right before the rocket's damage number and covered it. The port draws the queued
  sprite before each text and after each hit's drops.
- **Checking:** `ReproRocket.sh` with `--save-screens` from frame 1488 shows the explosion over the drops and the number
  "38" over the explosion; `--log-objects` lists the order (`--no-blood-mist`: the original's). `ReproBlood.sh`; the
  `rocket` group. Not seen on screen: a text made after a hit drawn over its splats (no repro puts one there; the order
  is what `--log-objects` shows).

## States and the status label
- **States** start in `fighter_start_state` (`f_004900f0`, kind and attacker) when the fighter's resistance and armour
  allow: burning (fire, 3 turns), frozen (freeze, 2; it can neither move nor attack, and takes more damage), poisoned
  (gas, 3), flammable (3; not on a burning fighter, whose burning goes back to 3 instead; an igniting hit turns it into
  burning, below), tranquilized (2; it can neither move nor attack); most are a count of turns on the character, one
  more when started in the enemies' turn (0x6c4e88, set from enemy_turn_start to enemy_turn_end). The weapon's
  `effect_time` (dart gun 1, stun grenade 2, nitrogen thrower 3) is never read. The liquid nitrogen thrower freezes; the
  dart gun, the stun grenade and the stun gun (weapon type 9) tranquilize.
- **Igniting hits from the heroes' weapons** (their hit methods, vtable +0xdc, before the damage): the pistol, rifle,
  Uzi, shotgun, rocket launcher, grenade (and the Explosives, same class) and Time Bomb set a flammable target burning
  and clear its flammable count; the Matches do the same and nothing to a target that is not flammable. The flame
  thrower, the Napalm Launcher and the Molotov start burning on every hit (flammable cleared); the first two deal their
  damage only when it starts, so none to a target whose resistance or armour stops fire, while the Molotov's blast deals
  it either way and sets a hero standing in it burning too. The other hero weapons (ion rifle, energy thrower, the
  one-use strikes, melee, throwing knife, dart gun, the stun and gas grenades, the bottles, the stun gun, the nitrogen
  thrower, the Decoy) never start burning. Seen in a run for the pistol, Uzi, shotgun, grenade, rocket launcher, flame
  thrower and Molotov: `ReproBattle.sh` with `BattleShock.txt` and
  `--repair-items "1000;state 01b_sfinks 4;equip WEAPON Sullivan"` (plus `ammo AMMO Sullivan 30` for a gun) sets the
  spider burning (count 3) at the hit; the Molotov set Sullivan, beside it, burning too.
- **Counting down** (`f_004903d0` with 2): every count goes down by one at the end of the fighter's own side's turn: the
  heroes' as the enemies' turn starts, the enemies' as it ends. A fighter misses its side's turns while the count is
  above 0. So an enemy stunned in the player's turn misses its next 2 turns (seen in a run); by the same rule a hero
  stunned in the player's turn would miss 1 and one stunned by an enemy (count 3) 3 (not checked).
- **Stuns again:** nothing in the original limits how often a fighter is stunned: a stun started on a stunned fighter
  sets its count anew, and one that has run out can start again at once, so a party with enough darts and stun grenades
  keeps any enemy, a boss too, from acting. The stun gun and the liquid nitrogen thrower recharge for a turn after a
  shot ("Ładowanie" over the hero), so each alone cannot.
- **Freeze and tranquilizer immunities** are the bestiary's slots 5 and 6, which are also the damage types of the
  nitrogen thrower (2) and the stun weapons (9): a stun weapon's hit asks `bestiary_reveal` for the slot in
  `fighter_start_state`, then again in `fighter_take_hit` right after the state started (seen in a run).
  `bestiary_known`'s only caller in the game is the hover info (`cursor_text_draw`, its icons).
- **Port, one stun of each kind** (`stun_resistance.rs`, default): frozen or tranquilized that starts on a fighter that
  is not a hero is its one of that kind for the battle (the list is cleared when a level is made). Its later starts do
  nothing but float the slot's own immunity text ("Osłona przed ogłuszeniem"), and `bestiary_known` answers the slot as
  known, so the card shows the immunity's icon. Stuns are limited by count, not length: each keeps the original's two
  turns (one-turn stuns are a boss's default and an opt-in for the others, below), because stun-locks made boss fights
  trivial, and a resistance shown as the game's own immunity is a rule players grasp at once. The hit's damage-type
  check is left alone: the resistance is to the state, not the weapon's damage. Battle replays keep it per enemy
  (`resists FROZEN TRANQUILIZED`). Checking: `stun` group, `BattleStunTwice.txt` (its header: the screens to look at);
  each start and resisted start logs `stun resistance: …`.
- **Port, one-turn stuns** (`stun_turns.rs`: bosses by default, off with `--no-short-boss-stuns`; every enemy with the
  opt-in `--short-stuns`): frozen or tranquilized started on an enemy in the player's turn is set to 1: it misses only
  its next turn (and stays frozen, taking the extra damage, until that turn ends). Heroes and states started in the
  enemies' turn keep the original's counts. The bosses are those `enemy_health.rs` picks at the battle's first tick
  (above), noted whatever the health scales. Checking: each logs `stun turns: …` (`(boss)` when only the boss switch cut
  it); the `stun` group's runs (with `--no-stun-resistance`; the boss ones freeze through `--repair-items` `state`: the
  battle save's spider and, in `05__lab_incubus`, an Incubus; its Reverend Insects resist both stuns); `ReproShock.sh`
  with end-turn clicks (the spider stays one enemy turn instead of two; `equip cw_nitrogen_thrower.s Sullivan` for
  frozen).
- **The label over a character** (`character_status_draw` `f_004dc700`) joins string.tab 526-530 (tranquilized, poisoned
  twice, flammable, enraged; the bridge's declaration has the fields) with " + " and draws the line once, unless it is
  empty. It never reads the frozen count, and neither the English nor the Polish string.tab has a text for it (the
  others not seen), so the original shows nothing over a frozen fighter.
- **Port** (`status_label.rs`): while a frozen character's label is drawn, the `draw_menu_text` hook adds " + " and the
  frozen text to the game's line; frozen alone, it draws the text with the same font, place, colour and blending. Repro:
  `ReproFreeze.sh` (`STATES="2 4"` for two states).

## The port's own texts
- **`text_localization.txt`** (`texts.rs`) holds texts the game lacks, keyed, in the six languages GOG sells (English,
  German, Spanish, French, Polish, Russian; one release each, same exe). The language is the first `languages` entry of
  the game folder's `goggame-1207658744.info` (`pl-PL`), read in one place for the game and the launcher
  (`Source/Settings/src/release.rs`); with none, or a language without a line, English is shown.
- **Corrections of the game's texts:** a `correction` line replaces a wrong text by the right one in its language's
  release only. The game reads every text file a line at a time with `game_file_read_line` (`f_00403050`, a thiscall on
  the game file object, at most size − 1 bytes, CR LF made LF): string.tab (`f_0040f470`, the whole table each time:
  called from `load_interface_sprites` `f_0045a190`, `f_00411430` and `f_0045c940`, six reads at start-up), items.inf
  (`f_0047d420`), the dialogues (`f_00458910`, when a dialogue starts) and the scripts. The hook corrects the line in
  the game's buffer before the game parses it, and logs each correction (wrong → right) only the first time it is made,
  so one mechanism covers all of lang.dat; since the scripts pass through it too, a wrong text must be found nowhere
  else (`Tools/Analysis/Scripts/CheckCorrections.py` lists where each is found in lang.dat and every other.dat).
  Checked: the inventory's "+" tab tooltip (string.tab 554) draws "Środki" with its accent and the `04__city_mfd`
  battle's dialogue says "Joseph" ("Srodki", "Jospeh" with `--no-fixed-texts`).
- **Code pages:** the game draws its texts' bytes as they are: Polish string.tab is Windows-1250 and its fonts draw it,
  so a text is encoded to Windows-1250 (Polish), 1251 (Russian) or 1252 (the others). Texts drawn with the main menu's
  font (status label, quick save) are lower case: that font has no capital letters (a test checks it). Only the English
  and Polish texts have been seen in their release.
