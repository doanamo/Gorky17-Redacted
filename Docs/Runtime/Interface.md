# The interface

## Window size and full screen
- **4:3 lock is off by a pixel:** the Mac's aspect lock works in whole points, so windows end up 1–2 pixels off 4:3;
  gaps that small are stretched over rather than shown as bars (`display.rs`, `window.rs`).
- **Full screen** is winit's borderless full screen, a macOS space of its own.
- **The black ring around menu pictures is the game's:** the outermost rows/columns of the menu screens are black in the
  game's own frame (other screens: a dark bottom row). Cause not studied.

## The cursor
- **The game draws its cursor into the frame** (sprite set `mouse.spr`), so it lags a frame; by default the port takes
  those draws and shows them as the Mac's cursor instead (`cursor.rs`). Deterministic and background runs keep the
  game's. In cutscenes the game draws none (`cursor::visible`; `--trace-cursor`).
- **Its picture** is made for the window's scale whenever the cursor or the scale changes (`upscale-cursor`,
  `render/cursors.rs`), from one 8 times the game's size, made once; without it, and at 1× or below, each screen pixel is the
  area-weighted average of the game pixels it covers. MetalFX and the neural upscaler's models keep the steps of so small a
  picture's edges: the models are trained on photographs, noisy, blurred or compressed, where a step is detail. The models made for
  sprites (4x SGI, NXbrz, Rebout Blend) have licences the port can't use (GPL, non-commercial), most as `.pth` only.
  - **Plain shapes are drawn** (`cursors/drawing.rs`, with `paint.rs`): the crosshairs (frames 1 and 7 to 16; the red part of
    the ring grows against the clock with the hit's efficiency, 7 is out of reach), the gears (2), the open door (4),
    the arrow beside the taking hand (5) and the medical cross (6). A frame of another size than the known one is upscaled.
  - **The pointer (0) and the hands (3, 5) are upscaled along their edges** (`cursors/smooth.rs`: coherence-enhancing
    filtering; the shape goes through it with the colours). It rounds the corners of straight shapes, so it suits only
    organic ones.
  - Background runs have no Mac cursor, and the window draws the same pictures where the game draws its cursor; with
    `--hardware-cursor` they have one, seen in F2's pictures. Check: `BattleCursors.txt`.
- **The main menu's cursor is a 3D lens flare**, not a sprite; it stays the game's.
- **Check:** the only mismatch between predicted and drawn cursor pixels is during the game's own fade after loading a
  save (`--no-loading-fade`), which darkens the cursor too; the port's fade leaves the game's picture as it is. `cursor`
  group.

## Holding the cursor inside the window
- **Why:** in a window the mouse leaves the picture before the game's edge scrolling fires. The original clipped the
  cursor itself via `ClipCursor`; that has no macOS equivalent (`trap.rs`). It is held on the picture's rectangle
  (`display::fit_picture` of the frame last shown), not the whole content area: the bars beside a 4:3 picture in a wide
  window or full screen (the original's look, F1) are outside the game's view and its edges.
- **Platform:** winit has no confine mode on macOS and a window gets no mouse events once the mouse is outside, so the
  position is polled and warped back once per refresh; without `CGSetLocalEventsSuppressionInterval(0)` the Mac ignores
  the mouse briefly after each warp. On the very edge row the Mac shows its own arrow, hence the inset.
- **Not held** in the main/Escape menu (one screen), at start-up, or in the inventory, where no edge scrolls: over the
  location beside it the game's mouse is at the nearest edge of the 640 frame. Unverified: which screen the videos run under.

## The loading spinner
- **The game drops the spinner before the loading is over:** `change_location` flips two black frames after it, then come
  the rest of `load_game` and the location's first frames, in which its textures and the port's shaders are made (the
  first can take over a second, the second is slow too).
- **Port** (`loading.rs`): the presenter's thread goes on turning the spinner (`display::hold`) until a frame of the
  location is drawn in normal time, and for two full turns at least; the frames drawn meanwhile are not shown, only
  their textures given back. The game's thread can't do it: it is busy inside single long frames. The game's clock
  starts anew after each slow frame through `main_loop`'s own flag (`RESTART_CLOCK`), or it would run every tick missed.
- **Deterministic runs** keep the game's own spinner for two turns and hold nothing. Checked by the `newgame` group.
- **Check:** a run without `--deterministic`, with `--background --load N --trace-game --log-pacing`: `spinner held`
  says how long, the longest time between two pictures and the frames covered; the frames after it have a normal `work`
  (its own frame's includes the wait for the second turn).

## The fade in after loading
- **The original fades in only a loaded save:** the load slot's click sets the fade's level to 1, and `load_game`
  (`f_00472400`) ends with `fade_to(0, -0.1)`, ten steps at 30 a second. After any other loading screen the location is
  at full brightness from its first frame.
- **After a battle there is no loading screen:** `change_location` chooses the transition by the two locations' names,
  whatever its caller passes: into a battle the squeeze and the loading screen, out of one a cross-fade ("The fade
  after a battle"), otherwise the loading screen alone. `stop_loading_animation` is called in all of them, so the
  port's fade, started there, is dropped at the first `fade_draw`, or the location would fade in twice.
- **The game's fade is a quad in the frame**, so what the window draws over it (the panel, portraits, letters, brackets)
  is not darkened by it.
- **Port** (`loading_fade.rs`): the window darkens the finished frame instead (`display::set_dark`), eased, on every
  drawn frame. The game's own fade runs on undrawn, as scripts and replays wait for its level. The original's looks keep
  the game's fade. The Mac's cursor is not part of the frame and stays bright.
- **Check:** `Build/Game --background --deterministic --skip-videos --load N --metal-scale 1.5 --widescreen-width 854
  --save-screens DIR --screens-from 24 --screens-every 3 --quit-after-frames 72` (with `--saves` and `--game-folder`),
  then `PrintBrightness.py` on the `_shown` pictures: an even rise from 0. The plain and `_full` pictures are without
  the darkening. `--trace-game` logs each frame's share, and
  `loading fade: none, the game cross-fades` after a battle (the run in "The fade after a battle").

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
  0x509884's draw, texture disturb.3df). The port skips those draws but the cursor's while it is 0 (`bare_screen.rs`);
  they only draw, so no state changes. The walk mode's draw still runs, as it draws the pointer too: its other parts are
  skipped one by one. Tooltips are skipped only inside `location_mode_draw` (the walk and battle modes), so other
  screens keep them; the burning flame stays (part of the status draw, but an effect). F2's and F3's pictures of the
  port's look have no cursor then (`cursor.rs`). Check: `ReproHud.sh`'s input with `--no-panel-returns`, pictures with
  and without `--no-space-hides-interface`.
- **The game re-shows the panel (Space toggles it) almost never**, so an accidental hide persists everywhere; the port
  shows it again when a battle or cutscene starts/ends and after every load (`hud_restore.rs`). Repro: `ReproHud.sh`.
  Not seen: a cutscene start or end.

## The ring under the speaker
- **Original:** the dialogue mode's second draw (`dialogue_box_draw` `f_00459e60`) puts a ring on the ground under the
  character whose line is shown, before the box's rectangle: only while the line has a speaker who stands in the
  location, so a line of someone absent has none. It is the walk target's texture (disturb.3df, loaded with the
  dialogue) drawn by the same function (`ground_disc_draw` `f_004c7c30`), 350 units across, green, its brightness
  pulsing with the clock. Whole dialogues and a cutscene's pages both draw it.
- **Port** (`speaker_ring.rs`): the call is skipped, told from the walk target's by its caller; the original looks draw
  it. Check: `--level 01_port` without `--skip-dialogues`, about 600 frames in (the ring under the speaker's feet with
  `--no-hide-speaker-ring`, none without).

## The fade after a battle
- **What the game does:** Close on the summary fades the battle to grey, loads the location (the grey battle stands
  still meanwhile), draws it once as it will be (its interface included, the summary gone), copies that frame and
  cross-fades from the grey battle to it with `fade_draw`, a whole picture each frame, 20 ticks (the tuning variable
  `flash2`). All of it runs inside `change_location`, so no tick of the location runs until the fade ends: it stands
  still for two thirds of a second, then its mist, heroes and light jump from the copy to the first live frame, which
  looks like a hitch though no frame is late.
- **Port** (`battle_return.rs`): the game's cross-fade is cut to one tick that shows the grey battle unchanged, and the
  window fades that picture out over the location's live frames (`display::set_fade`) in the same time. The location's
  ticks, scripts and clicks start with the fade, as after a loading screen. The game's fade stays in the original's
  looks and with `--no-full-colour`.
- **Nothing of the window's goes over a frame of the game's fade:** the copy already has the panel in it, so the frame's panel layer
  is dropped (`widescreen.rs`) and so are the twin's letters and pictures ("The interface drawn on the GPU", screen copies and fades). Kept, the summary stayed on one of the two flipped twins and showed
  at full brightness over every other frame, and the panel appeared only when the fade ended.
- **A location change must be a camera cut** of both position and zoom, or the previous location's zoom is blended in
  (`camera.rs`).
- **The game's MMX cross-fade is slightly off** (blue one step high on every 5th step); it shows only where the game's
  own pixels do (`Runtime/Direct3D.md`, "Full colour", Transitions).
- Repro:
  `INPUT=Source/Verify/Inputs/WideVictory.txt Source/Verify/Repro/ReproBattle.sh --background --deterministic --victory 1100 --widescreen-width 854 --no-wide-menu --metal-scale 2 --quit-after-frames 1850 --save-screens DIR --screens-from 1806 --screens-every 1`:
  the battle fades out in the `_shown` pictures from frame 1818 on, twenty ticks (`--trace-game` logs each frame's
  opacity as `battle return`; `_full` is the location alone). With `--no-film-grain` the change from one `_shown` picture
  to the next falls straight to the location's own motion where the fade ends. With `--no-live-battle-return` the fade is
  frames 1812 to 1836, none of them with a `_shown` picture (nothing drawn over the twin), and
  `PrintBrightness.py --rows 800 960` gives the panel's rows of the last one's `_full` picture about as bright as the
  next frame's `_shown`; the change to that frame is some ten times the ones after it.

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
- **Fire immunity against flammability:** no kind of enemy resists flammability (slot 8), so the seven immune to fire
  (Cutter Pill, Invisible, Jet Elmer, Pain God, Sister of Mercy, SmokeRider, Stinger) do become flammable; but the
  igniting hit clears the count first and burning is then refused, so in the original the bottle is wasted on them. The
  Kevlar vest is the one armour that stops fire. Burning's damage at the turn's start asks no immunity.
- **Port, flammable beats fire immunity** (`flammable_fire.rs`): while a fighter is flammable, and through the impact
  that ignites it (which clears the count before it asks), the bestiary's fire slot answers no and its armour's fire
  immunity is off, for burning, fire damage, the cards and the damage preview. Once burning it is protected again: a
  further flame thrower hit does nothing, as one bottle opens it to one ignition. Checking: a start logs `flammable: NAME
  burns despite its fire immunity`; a replay of `03__museum_corner` with vodka and then the flame thrower on the Jet
  Elmer, played with the switch on and off.
- **Counting down** (`f_004903d0` with 2): every count goes down by one at the end of the fighter's own side's turn: the
  heroes' as the enemies' turn starts, the enemies' as it ends. A fighter misses its side's turns while the count is
  above 0. So an enemy stunned in the player's turn misses its next 2 turns (seen in a run); by the same rule a hero
  stunned in the player's turn would miss 1 and one stunned by an enemy (count 3) 3 (not checked).
- **Stuns again:** nothing in the original limits how often a fighter is stunned: a stun started on a stunned fighter
  sets its count anew, and one that has run out can start again at once, so a party with enough darts and stun grenades
  keeps any enemy, a boss too, from acting. The stun gun and the liquid nitrogen thrower recharge after a shot
  ("Ładowanie" over the hero), so each alone cannot.
- **Recharging:** six weapon classes hold a count of turns on the weapon itself, the number on the panel's battery:
  firing sets it (the stun gun and Medusa's stun attack 4, the others 3 or 4), each start of the enemies' turn takes one (all weapons, in a bag
  too) and at 0 it can fire again, so a stun gun fired in turn 1 is ready in turn 5 (seen in a run). `return_control`
  clears it on every weapon while a battle runs: each battle starts with all ready, and a script that gives the player
  control back in the middle of one would recharge them too (not seen in a run).
- **Port, slower Stun Gun and Medusa stun** (`stun_gun_recharge.rs`, `--stun-gun-recharge TURNS` and
  `--medusa-stun-recharge TURNS`, 4 the original): each has a weapon class of its own (the Stun Gun's classType is 24),
  so a hook on its fired method changes no other weapon. Their stun is the darts' but costs nothing, so with a short
  recharge the darts pile up. Battle replays keep the count (`recharge`), so one played from a later turn has the weapon
  as it was. Checking: each use logs `stun gun recharge: …` or `medusa stun recharge: …`; a replay's `turns/` files list
  the count turn by turn. For Medusa, a copy of a replay with her in the party, one of her `attack medusa medusa_l` lines
  in `replay.txt` changed to `medusa_s` (both reach 1) and `medusa-stun-recharge` in its `Settings.ini`.
- **Freeze and tranquilizer immunities** are the bestiary's slots 5 and 6, which are also the damage types of the
  nitrogen thrower (2) and the stun weapons (9): a stun weapon's hit asks `bestiary_reveal` for the slot in
  `fighter_start_state`, then again in `fighter_take_hit` right after the state started (seen in a run).
  `bestiary_known`'s only caller in the game is the hover info (`cursor_text_draw`, its icons).
- **Port, one stun of each kind** (`stun_resistance.rs`, default): frozen or tranquilized that starts on a fighter that
  is not a hero is its one of that kind for the battle (the list is cleared when a level is made). Its later starts do
  nothing but float the slot's own immunity text ("Osłona przed ogłuszeniem"), and `bestiary_known` answers the slot as
  known, so the card shows the immunity's icon. Stuns are limited by count, not length: each keeps the original's two
  turns, but one on a boss (below), because stun-locks made boss fights
  trivial, and a resistance shown as the game's own immunity is a rule players grasp at once. The hit's damage-type
  check is left alone: the resistance is to the state, not the weapon's damage. Battle replays keep it per enemy
  (`resists FROZEN TRANQUILIZED`). Checking: `stun` group, `BattleStunTwice.txt` (its header: the screens to look at);
  each start and resisted start logs `stun resistance: …`.
- **Port, one-turn stuns** (`stun_turns.rs`, default for bosses, off with `--no-short-boss-stuns`; opt-in for
  every enemy, `--short-stuns`): frozen or tranquilized started on such an enemy in the player's turn is set to 1: it
  misses only its next turn (and stays frozen, taking the extra damage, until that turn ends). Heroes and states started in the
  enemies' turn keep the original's counts. The bosses are those `enemy_health.rs` picks at the battle's first tick
  (above), noted whatever the health scales. Checking: each logs `stun turns: …` (`(boss)` when only the boss switch cut
  it); the `stun` group's runs (with `--no-stun-resistance`; the boss ones freeze through `--repair-items` `state`: the
  new game save's spider and, in `05__lab_incubus`, an Incubus; its Reverend Insects resist both stuns); `ReproShock.sh`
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

## Render scale and the interface layer
- **Render scale** (`render/scale.rs`): the twins (MetalFX, shadows, 3D) can be smaller than the window and are upscaled
  at the end. Costs: `Performance.md`, "Render scale".
- **Interface layer** (with `--no-upscale-interface`): pixels the game writes in the interface pass are also drawn at
  output size, so text stays sharp under a render scale; any later write into the twin that frame falls back to the
  twin's copy to keep order. Unverified: a fade between locations. Compare: `CompareWideInterfaceLock.sh`.
- **Layer textures are never rewritten while a recorded frame may still read them** (`display.rs`, `LayerTextures`): the
  window's command buffer for a Direct3D frame waits on the game's queue and can run after the next frame's layers are
  uploaded. With one texture that frame showed the next frame's interface over its own picture, which held the interface
  where it was a frame before: a carried item and its text left a faint trail at fast mouse moves, in full screen only.
  `--save-screens` composes each frame on the spot and never showed it; check on screen.

## Sharp edges for the 3D text
- **Scope:** only the 3D battle text (`3d_msg`: a 256×256 ARGB 4444 texture, white letters ~25 texels tall in a grey
  outline, shape in alpha). `3d_menu` has no alpha and is left to MetalFX and the neural upscaler (`Direct3D.md`, "From the launch on"); the pixel fonts are the next section's.
- **Method** (`text_edges.rs`): signed distance fields for fill and outline, drawn one screen pixel sharp at any size;
  letters read bolder than the original's blurred ones. Traced from the texels, the letters kept the texel grid's steps
  on diagonals and curves ("z", "w"), so by default the shape is Oswald's letter (OFL, weight 700) in each character's
  cell: the font's table (in the font object from +0x18, 20 bytes a character code: left, top, width, height, texture;
  the square drawn is one texel larger than the texture coordinates' span) gives the cells, the release's code page the
  character. All letters share one size (the median over the cells of the game letter's box against Oswald's, across and
  down) and one baseline (the median of where the boxes put it); each is centred across its game letter's box, narrowed
  to fit it, widened by 0.7 of a shortfall up to 1.3 times (Oswald's "w" and "t" are narrower and left gaps). The fill
  is the shape less the outline's width measured from the texels, as before. `3d_msg` is two textures (`3d_msg_1`, and
  `3d_msg_2_pl` with the Polish letters in the Polish release); a cell that is empty, shared by two characters or lacks
  Oswald's letter keeps the game's shape. The game's texture is black outside its letters, and the status labels over
  characters (`character_status_draw`) draw additively (ONE, ONE), which ignores alpha; for a blend whose source factor
  is not the source's alpha the shader premultiplies the colour by the coverage, or each letter's square showed as a box
  (checked by setting a character's stunned flag +0x248f4 before its draw; no console command sets a status). Fields are
  built ahead on worker threads (`Performance.md`, "Hitches"). Repro: `BattleTurnText.txt`.

## The pixel fonts drawn again
- **The game's text fonts:** four pixel fonts, `TextFont` 0-3 = other.dat's `01_credits` (34 px, a worn typewriter: the
  credits), `02_dialog` (18 px, a thin squarish sans: only `dialogue_draw`'s names and lines), `03_small` (10 px:
  tooltips, the unit info at the cursor, message boxes, the panel's HP, the summary's results) and `04_system` (10 px,
  bold: the inventory's item box, the stats and weapon-skills popups, the item list, the summary's names). Each file
  (`<name>_1.fnt`, "CZC1", 256 offsets after 8 bytes, data from 0x408) holds letters of one byte a pixel (width, height,
  bytes a pixel 1, key; ink is anything not the key); `load_text_fonts` puts the language's `<name>_<n><lang>.fnt`
  (string 0x3b6's number) over the base, so the letters are the release's code page. `draw_text` draws a shadow pass
  (+1, +1, RGB 10,10,10) then the text, both through `glyph_blit` (`f_00434d10`), advancing by the width less 1;
  `<black>`-style tags switch colours. Separate from them: three digit and letter sprites in fonts.spr (`01_inv`,
  `02_HP`, `03_sejf`, drawn by `draw_sprite_frame`) and the 3D fonts (`3d_menu`, `3d_msg`, previous section).
- **Method** (`render/fonts.rs`): the hook on `glyph_blit` notes each letter of a font with a replacement (cell, clip,
  code, colour, the pixels it writes and what was under them), in the locked picture's pixels. At the twin's Unlock,
  letters whose pixels still show their colour are taken out of the picture the twin is painted from (their pixels get
  back what was under them), so neither the twin nor the interface layer has them; guest memory keeps them as drawn. A
  letter something drew over stays a pixel letter. The twin keeps its letters until its next interface pass (drawn
  afresh over each 3D frame), a colour clear, a fade's frame, a write over most of its pixels or the twins being made
  anew; the frame shown carries them, and the window draws them in the order the game drew them among the pictures
  (`pictures::next_order`; each run of letters between two pictures in one draw), over the interface and panel layers,
  under the F1 fade, from an atlas rasterized by `ab_glyph` at the window's scale: the baseline on the pixel letter's,
  the size between those matching its capitals and its x-height, as wide as the pixel font runs (`width_ratio`: its
  advances over the replacement's for A-Z and a-z, Jura about 0.8 of its own width for the dialogue font, about 1 for
  the others), each run of letters side by side (a line, spaces included) set with the font's advances and kerning
  fitted evenly to the pixel run's width; a run still much wider than the pixel one (narrow pixel digits and points, a
  badge's "Poz.14" right-aligned against its cell's edge ran out of it) is drawn narrower first, in steps of 5 % down to
  0.7 (letter by letter in the pixel cells, narrow letters like "ll" crowded their neighbours; fitted word by word at
  Jura's own width, letters were squeezed together), clipped as the game clipped it. In an item's picture (the bag's
  cells, the hand slots, the item list's cells: their rectangles noted as they are drawn, `keep_inside`; the weapon
  skills popup's rows, from its row table and place; text drawn over them ignores the pictures under it: the weapon
  skills popup over the inventory screen's bag, or its hero's name ended inside a bag cell, away from the portrait; the
  inventory's count dialog over its hand slot, or a long enough "Accept" was pulled left off its button; the tooltip
  over the bag and the item list, or each part starting in a cell was pulled left into it and the line fell apart) a run
  ends no further right than the pixel run and at least 4 game pixels inside the picture's right edge: the game sets a
  stack's two-digit count and the level badges a pixel or two from the scroll bar beside the bag, the list and the
  weapon skills, and the brighter, sharper replacement looked as if it ran into it. Fonts: `Data/Fonts/` (SIL OFL, each
  with its licence).
- **Replacements:** Jura for `02_dialog` (weight 500), `03_small` (600) and `04_system` (700, smeared a quarter of a
  game pixel more as a synthetic bold); TT2020 style E (OFL: worn, heavily inked typewriter letters, drawn by `ab_glyph`
  without the font's contextual alternates) for `01_credits` and the captions (below). Jura has the accented Latin and
  Cyrillic letters of every GOG release; Share Tech, closer to the small fonts' shapes, has no Polish or Russian
  letters. TT2020 lacks Ð, Ø and ø, which the Polish release's `credits.inf` doesn't use (such a letter stays a pixel
  letter). A test checks every replacement has every code page letter (TT2020 those three excepted; the captions' font
  every letter of every language's captions).
- **Interfaces centred in a wide frame** (widescreen.rs, `Target::narrow`: the side popups, the inventory and the other
  640 screens) are drawn with LOCKED_PIXELS moved within the picture; letters are placed by the picture's own start
  (`picture_start`), or they landed a shift to the left, failed the intact check and stayed pixel letters.
- **The scaled panel** (widescreen.rs, `draw_scaled`: a wide frame's panel, drawn into a picture of its own and shown as
  the window's panel layer): its letters are noted apart while the game draws it (`panel_begin`, `panel_end`), taken out
  of that picture before it is scaled onto the frame and into the layer, and drawn by the window over the layer at its
  scale, bottom edges together. `--save-screens`' `_shown` draws the last frame's layer too.
- **Kept letters partly covered:** a later Lock that writes over part of a kept letter (a tooltip's icon over a stack
  count's edge) leaves it drawn whole over what covers it; only one most of whose pixels are written again goes (erased,
  covered or drawn anew), since the twin no longer has its pixel letter. A letter drawn again within 4 game pixels of a
  kept one with the same font, character and colour has moved, and the kept one goes too: the credits scroll a pixel a
  frame and redraw only their rows, so most of a kept letter's pixels lay under its moved copy and its edge showed below
  it.
- **The sprite fonts** (fonts.spr: `01_inv` small green letters and digits, `02_HP` thin teal digits ~25 px, `03_sejf`
  italic segment digits; each letter a rectangle of one frame with its advance and baseline row, drawn by
  `sprite_font_draw` `f_0047a6e0` through `draw_sprite_frame`): the hook notes the pixels the letter changed in its
  rectangle and takes as its colour the mean of the brighter ones (the letters are shaded); then as the text fonts.
  `01_inv` is Jura 700 (the level-up screen's counters). `02_HP` (the level-up screen's points, the give dialogue's
  count) is Josefin Sans 400 at its 0's height (a font of digits is sized by the replacement's 0, not its H), its
  flagged 1 drawn with its I brought to the digits' height, and shaded with the game's bevel (`bevel`: strokes lit from
  the top left, the side facing the light about 1.15 times the middle's brightness and the far side about 0.75, by the
  slope of the coverage blurred over a stroke's width; the atlas holds those shades, the letter's colour tints them).
  Its own shapes smoothed stayed blurred (linear filtering, a softened outline) or blocky (Scale2x colours), and Jura's
  thin zero has a dot. The intact check compares each pixel with what the letter wrote there (a sprite letter writes its
  shades, a text letter its colour). `03_sejf` keeps its look. Checking: `ReproBattle.sh --level-up 1150` at frame 1500.
- **The captions** (`render/caption.rs`): "gdzieś w Rosji, 25 września 2008" under the opening cinematic and "gdzieś w
  Polsce, 14 sierpnia 2009" on arrival in the port are no text but pictures, frames 0 and 1 of `intro.spr` (each release
  has its own): 640×40 opaque black strips with teal typewriter letters (capitals 11 px on row 16's baseline, x-height
  8, a fixed step of 9 px from x 17). Both show from 2 to 8 s, faded in over 2-3 s and out over 7-8 s by a black quad
  (the game's `seconds` clock). The port's: `Signature(1)` in `01_port.lev`; `draw_sprite_frame` draws it at y 440,
  `signature_draw` lays the quad. The cinematic's: `play_video` loads its own `intro.spr` and, for each new video
  picture, draws frame 0 at 0, 0, fades it there and copies the strip under the video to row 420 (from 2.1 s); its time
  counts from the `seconds` it takes right after `start_ticks` (whose entry hook knows its caller). The hook draws each
  strip in its background colour and hands its letters on as font `CAPTION` (TT2020 style E), the text from
  `text_localization.txt` (`caption_russia`, `caption_poland`: our translations), the colour the brightest that at least
  16 of the picture's pixels have (the English release's letters have a dark glow whose colours are far more frequent,
  the Polish one's a few brighter stray pixels), darkened by the fade (the window's letters are drawn over the quad).
  The port's go to this renderer, each with its cell of the strip as ink, so it is kept and dropped as a pixel letter
  is; the cinematic's frames are pictures, not the Direct3D path's, so the video layer draws its letters itself
  (display.rs, `draw_video`) where it draws the frame's rows under the video. Checking: a new game with
  `--widescreen-width 854 --no-wide-menu --metal-scale 3 --save-screens DIR --screens-from 300 --screens-every 300`
  (input: `100 move 320 222`, `200 click left`), its `_shown` picture; with `--skip-intro-videos` instead of
  `--skip-videos`, the `window_` pictures from 800 for the cinematic.
- **Limits:** `03_sejf` is not replaced. Letters drawn into no twin stay pixel letters, and so does a code the release's
  code page doesn't map (`Texts::character`). `--save-screens` shows them only in `_shown` pictures (`--metal-scale`).
  Checking:
  `INPUT=Source/Verify/Inputs/WideDialogueResize.txt Source/Verify/Repro/ReproBattle.sh --background --deterministic --quit-after-frames 770 --metal-scale 3 --save-screens DIR --screens-from 760`,
  against `--no-smooth-fonts`' `_full`; add `--render-scale 960p` for the interface layer;
  `INPUT=Source/Verify/Inputs/InventoryBadges.txt` at frame 255 for the inventory, the stack counts and a tooltip,
  `InventoryCount.txt` at 340 for the count dialog.

## The interface upscaled
- **The window draws it**, on every screen, from pictures upscaled once ("The interface drawn on the GPU"): a
  whole-picture MetalFX over the 3D scene would upscale the shrunk 3D picture a second time (softer, and a second
  upscale a frame). A picture painted whole that is no interface (a loading picture) goes through MetalFX as the
  background does (`paint_filter`). Where the pass is painted instead (`--no-gpu-interface`,
  `--no-upscale-interface` without the neural upscaler's interface, the original look) it is sharp, and at a render scale its pixels also go to the window as a
  layer at the window's resolution (`interface_layer`).
- **The neural upscaler** (`neural-upscaled-interface`) makes every sprite of common's sprite.dat finer but the letters, the
  captions, and the cursors and status icons, which are drawn anew ("The cursor", "The status icons"): its picture takes MetalFX's place in the sprite's look. With `--no-upscale-interface` the window draws the interface all the same, as crisp blocks but for what the model has made. The menu's own background is left out, as the menu's 3D lies over it. Made apart, the panel's pieces still join without a seam.
- **MetalFX unavailable:** sharp, as the other filters.

## The portraits drawn again
- **The portraits:** `icons\` in common's sprite.dat holds a set per character: a hero's four frames (86×90 for
  dialogues and the victory summary, 51×70 for the popups, 39×47 normal and 39×47 greyed), a speaker's or monster's one (86×90
  people, 92×85 monsters). The items' pictures there have two frames ("The items' icons"), so the frame sizes tell them
  apart. The heads are cut out: a third to two thirds of a frame is transparent. Drawn as sprite frames
  (`draw_sprite_frame`) by the dialogue, `draw_portrait` (`f_0047d6e0`: the small ones of the battle panel and the inventory) and
  the popups' draws: `weapon_skills_draw` (`f_004af450`) and `stats_popup_draw` (`f_004afe00`), which is the level-up screen and
  the inventory's hero panel as well;
  the bars over a hero who has acted are another sprite (inventory.spr frame 3) drawn over the portrait in the same
  Lock.
- **Method** (`render/portraits.rs`): as the letters (previous section): the hook notes each portrait with its cell's
  pixels before and after, the twin's Unlock (or the scaled panel's end) takes it out of the picture the twin and the
  layers get, and the window draws it again over the interface, in its place among the letters and pictures. In a
  picture left unread a portrait is noted whole, as every sprite there (next section). Unlike a letter, which is kept or
  dropped whole, a portrait keeps a mask: only the cell's pixels still showing what it left are drawn again, so the
  bars, a tooltip or another portrait drawn over it stay on top; a later Lock's writes take their pixels out of the
  mask. Letters and portraits are taken out together, the last drawn first (`strip_all`): a letter over a portrait must
  give back the portrait's pixels before the portrait looks for them, or it leaves holes.
- **A picture that hides all under it stays in the twin** (`hides_all`: the inventory's background, noted with the
  neural upscaler on). What was under it is the frame before, so taken out it left that frame's location and tooltip in
  the twin, which showed at the edges of whatever is drawn over the background and isn't noted: the tooltip's box, the
  large item's shadow, the bars. For the same reason whether a kept letter was written over is told from guest memory,
  before anything is taken out (`Shown::unlock`): from the picture after, an old tooltip's letters seemed untouched, and
  showed through the new one's box.
- **The upscale:** once per frame picture (by its pixels) and size drawn, MetalFX straight to the whole window pixels
  the portrait covers, drawn onto them one to one, on the window's queue (a fixed 4× resampled to the window's scale was
  visibly softer, most at 2×, where the mipmaps blend; MetalFX takes 8× as well); the transparent pixels take their
  neighbours' colours first (without, MetalFX pulls the black of the transparent pixels into a dark rim), and the shape
  (opaque white, transparent black) is upscaled the same way into the alpha, so the outline is smooth rather than a
  blurred or stepped one. The large and 51×70 frames (dialogues, the victory summary, the popups) are cut off by their sides and bottom at the shoulders: their shape fades out over the last 9 % of the
  frame's width to each side (a smoothstep), so the body melts into what is behind; the 39×47 heads fill the battle
  panel's slots and keep their edges. Without MetalFX, and at 1×, the frame is drawn bilinear. MetalFX's spatial scaler
  has no quality or sharpness setting (only sizes, formats and the colour mode); the portraits are 39×47 to 92×85,
  16-bit, so it smooths edges but adds no detail.
- **When a hero is greyed** (`portrait.rs`): in a battle, when its action points less those spent are below 1, a step's
  cost. The original's inventory asks also that the hero has acted, a flag that attacking, defending, pushing and
  healing set but walking doesn't; its battle panel greys only a hero who can't act for the whole turn.
- **One picture for all of a hero's frames** (`pictures.rs`, `Cut`): the smaller frames are the large one's head drawn again. The 39×47 ones
  (normal and greyed; `draw_portrait` draws the frame its state names) are coarser, their colours crushed, some heads turned (Bt, Ovitz).
  The window upscales the large frame alone, whole, to the size at which the head fills the cell, and draws that part of it:
  the 63×76 pixels at 8, 4 (a fit per hero lands within a few pixels of it). The neural upscaler's picture of the large frame serves them all the same way.
  Where the cell has fewer pixels than the part (39×47 below about 1.6×), the frame itself is drawn (MetalFX only enlarges). With
  `--no-upscale-portraits` and the neural upscaler each frame is its own picture, but for the greyed one.
- **Larger in the popups** (`draw_larger`, with `upscale-portraits`): in place of the 51×70 frame the window draws 77 columns of the large
  one at its own scale, with the shoulders. The 51×70 frame has the head at that scale for five heroes, a little smaller for Ovitz, clearly
  smaller for Hutchens and Medusa. The name plates have no room for all 90 rows: 72 fit in the stats popup, 75 in the weapon skills
  popup, so the part ends 70 rows below the top of the head, wherever that is in the frame. The columns are chosen for the longest name
  (BT's, Wasilij Dobrovsky), which in the stats popup starts right of the head and ends 4 pixels from it; the level's text starts right of
  the shoulders. The weapon skills popup writes the name along the plate's lower edge, over the shoulders, as the original does over its frame.
- **Greyed by the shader** (`fragment_picture`): the greyed frame is the normal one's luminance with each hero's own brightness and contrast.
  A line fitted through the two frames' pixels gives it back within a few of 255 (`grey_line`), so it needs no picture of its own.
  The popups' portrait fades at its sides in the shader too, as they are not the large picture's.
- **Checking** these: `BattleGreyed.txt` at frame 1100 for the greyed one; the inventory for the popups' one, a click on each hero (`--repair-items "200;join Bt"` adds
  one the save's location has); `--log-bridge` tells each upscale made: one a hero and size.
- **Limits:** a GPU drawing over the interface (the game's fade, the quick-save toast) goes under a portrait, as under
  the letters. Not seen in a run: the unit cards' monster portraits. Checking:
  `INPUT=Source/Verify/Inputs/WideDialogueResize.txt Source/Verify/Repro/ReproBattle.sh --background --deterministic --quit-after-frames 770 --metal-scale 3 --save-screens DIR --screens-from 770 --screens-every 1`
  (the dialogue) against `--no-upscale-portraits`; `BattleAttackCards.txt` (with TestRuntime.sh's `--repair-items`) at
  frame 1270 for the bars over an acted hero; `InventoryBadges.txt` at 255 for the inventory;
  `--widescreen-width 854 --no-wide-menu` for the scaled panel.

## The items' icons
- **An item's set** (`icons\`, 83 sets, `Tools/Analysis/Scripts/ItemPictures.py`) has the large picture of the
  inventory's item box (frame 0, 65 to 229 pixels wide) and the icon drawn everywhere else (frame 1, 31 to 76 wide): the
  bag and hand slots, the panel's weapon slot, the item list, a carried item. They are separate renders: margins and
  scale differ (two to four large pixels an icon pixel), and a few items stand at another angle or proportion (axe,
  sabre, stiletto, yellow card), so no offset or scale fits all, and the large axe is cut off at its handle by its own
  frame. No other two-frame set of the game has such sizes.
- **Port** (`render/item_icons.rs`): the window draws the icon as a part of the large picture (`pictures.rs`, `Cut`, as the heroes' portraits), upscaled
  once for both, placed by the two shapes'
  bounds (the part may go over the large picture's sides: nothing is drawn there), as large as fits the icon's with its proportions kept (a scale that keeps the area instead pushes the shotgun
  over the bag's border). Below the large picture's own pixels (about 2 to 4×) it is averaged down, as MetalFX only
  enlarges; at 1× the icon itself is drawn.
- **The shadow** (`sprite_shadow_draw`, called by `fit_sprite_in_rect` after `draw_portrait` drew the icon) darkens the
  pixels beside the shape, 3 rows of the frame down to 3 below it: to 1/2 where the shape moved 1 right and down covers
  them, 5/8 for 2, 3/4 for 3. The window draws it from the large picture's shape, or it would show the icon's outline
  beside another one; in a picture that is read it is noted and taken out as the icon is.
- **An icon moved in the inventory** (dragged) leaves specks behind where its picture is read: the pixels of its old
  place that happen to equal the new picture's count as not written over. The inventory draws its opaque 640×480
  background first each time it draws, so that drops every portrait and icon kept or noted before it
  (`portraits::covered`).
- **Checking:** `InventoryBadges.txt` (frames 240 and 300, the item list at 1200), `InventoryDrag.txt` (340) and, at 854
  with `--no-wide-menu`, `WideInventoryBadges.txt`, with ReproBattle.sh, `--metal-scale 4 --save-screens`, against
  `--no-detailed-item-icons`; `--repair-items "180;weapon cw_axe.s Sullivan"` adds an item to look at.

## The status icons
- **The original's:** frames 2 to 11 of fighterinfo.spr (0 and 1 are the health bar), 16×16 each: the immunities (a flame,
  a bolt, an ear, a coil around a rod, a snowflake, a cloud with three Zs and a spray can: the bestiary's slots in order, so 1 is fire, 5
  freezing and 6 the tranquilizer), then the shields of the armour classes light, medium and heavy. At 16 pixels an upscaler finds no shape: MetalFX rounds the pixels' corners and the
  models change little but the shields' and the ear's colours.
- **Port** (`render/status_icons.rs`, its `drawing.rs`, `paint.rs`): our own drawings, painted from distances to shapes, given to the
  icons' looks as their finer picture, so the cards and tooltips show them wherever they are enlarged. The set is told by its frames' count and sizes, not its pixels,
  so a release with other letters on its shields would get L, M and H.
- **Check:** `BattleStunTwice.txt` (the light shield and the cloud on the spider's card), a weapon hovered in the item list
  (the three shields).

## The defeated enemies' pictures
- **The summary** (start `f_00451d70`, draw `f_00452120`) knows only how many of each kind a hero defeated (noted at
  each kill by `f_0048fd40`, at the hero's +0x24910) and shows the kind's 92×85 picture from `icons\` (`f_00451d30`, 39
  kinds; Lillith's two kinds share one), columns 85 pixels apart and rows 102, the name over the picture's top 6 rows.
  The enemies themselves are gone by then.
- **Port** (`render/enemy_pictures.rs`): so a kind's picture is made in the battle, the first time one of the kind
  stands idle on screen, by calling the game's character drawing again with its camera and the character's angle set for
  the picture. The draws are recorded after the smoothing and drawn apart (`renderer/apart.rs`) at 736×680 with the
  frame's shaders, 4× MSAA and the rim light. The summary's sprite then has it as its finer picture, as an item's icon
  has the large one.
- **The camera:** the view's points are stored z, y, x, and its near and far limits as 1 less the distance from the eye.
  Each battle sets its own limits (0.8 and −9.1 in the Trabant's, −6.3 and −12.1 in the courtyard's, where a model
  nearer than that is left out whole) and its own size of figure (about 0.5 to over 2 units a man), so a first shot from
  afar measures the figure and the picture's is placed by it, with limits of its own.
- **The size:** the largest figures (the Judge, the Puppet; from about one and a half times a man's height) fill the
  picture, the others are drawn smaller, in its middle, by the square root of their size: a man at about four fifths,
  the Judge's child, a seventh of that size, at two fifths. In true proportion the small ones would show no detail.
  Their true size is the size in the view over the location's one scale for all its characters (0x51e24c, 0.03 to 1.25)
  and the world transform's own (0.002 or 0.0057, by location): so measured, a kind is the same size in every battle,
  within its pose.
- **The light** is the game's, which is fixed in the world: all figures are turned the same way so that it falls on them
  alike. The rim light is the port's, red and from the right, stronger than the battle's.
- **Limits:** a kind has no new picture, and the summary shows the game's, if none of it stood idle on screen while the
  improved look was on, or if all of it were defeated before the save the battle was continued from. The pictures are
  not saved.
- **Checking:** `Source/Verify/Measure/EnemyPictures.sh` makes every kind's that a battle has, and a sheet of them,
  without fighting; any battle replay played to its end shows the summary, against `--no-detailed-enemy-pictures`.

## The interface drawn on the GPU
- **What** (`render/pictures.rs`, with `upscale-interface`; `--no-gpu-interface` paints the interface pass sharp): the
  interface's Locks and a wide frame's scaled panel are left unread (renderer.rs, `interface_blind`; but for the game
  over screen's still, `Widescreen.md`). Told apart by where they are taken (`empty_locks.rs`): the location's interface
  pass (dialogues, popups and the battle's panel are drawn in it) and the load and save menus' slot lie over a 3D
  picture; the inventory and the credits are all interface, over a black twin; the console goes over whatever its
  screen has noted. All the game draws into them is noted
  instead of written: each sprite (`draw_interface`; a portrait with its look), a sprite's soft shadow, a fill
  (`canvas_fill_rect`: the cutscene letterbox), a copied picture (`blit_surface_rect`: the slot's), the port's own pictures (`draw_own` and `fill`: the unit cards' bars,
  damage pulse and trail, the item list's stretched background, the heal button's face, the location caption's strip,
  the game's cursor where it draws it), the pixel fonts' letters (fonts.rs; a font without a replacement, such as the
  panel's small digits, as white pictures in its colour) and the sprite fonts' (the panel's HP: the letter's sprites
  handed back, `capture`, its colour read from their pixels). The Lock reads nothing and the Unlock reads, compares and
  paints nothing; the window draws the notes over the frame in the game's order (`next_order`).
- **A picture** is a part of a frame (`draw_sprite_frame`'s part is x, y, width and height within the frame, drawn with
  its corner at the call's x, y: a digit of the panel's 210×30 segment digit sheet, a bar partly filled), where that
  corner lies, its clip and a tint, or a fill's rectangle and colour. Its look (the frame and how its shape is made: a
  portrait's fade and finer frame, a shadow's alpha) is made once per decoded frame, and a frame is decoded once
  (`guest_frame`, cursor.rs: kept by where its data lies, with a copy of that data, since the game has no unload the
  port hooks and a set loaded later may take the same place), so a sprite drawn every frame costs a lookup and a
  comparison of its data.
- **The window** (display.rs, `picture_quads`) upscales each look once for each size drawn, the whole frame as a
  portrait's ("The portraits drawn again"), and draws a part by texture coordinates onto the whole window pixels its
  frame covers; a fill is a quad of its colour (a white texel). A frame's pictures lie in one vertex buffer, and a run
  of them with the same textures and no letter between is one draw. `--log-bridge` prints each upscale made
  (`picture upscaled`).
- **Each piece is its own picture**, as the game draws the panel (its background, the buttons' frames and shutters, the
  weapon icon, the wide panel's side pieces, the portraits, bars and digits): a battle or walking frame has 25 to 53
  pictures of 13 to 36 looks, a run 27 to 60 looks, so each look is upscaled once for each size and steady frames make
  no upscale, a shutter's animation frames included once seen. Pieces upscaled one by one join without a visible seam:
  against the panel's art put together into one picture first, the outlines differ by 3,300 pixels of 2.8 million at 640
  and 11,800 at 854 (DiffBmp threshold 40), along the shutters' edges, not visible at 2× zoom. In the surveyed runs no
  upscale is made in the last 200 frames (bars pulsing, the letterbox moving, items hovered, the scaled panel;
  `CompareGpuInterface.sh`'s `upscales` column, which also counts `--save-screens`' own window).
- **Soft shadows** (`sprite_shadow_draw`): the panel's weapon icon casts one every frame over the panel's sprites, the
  carried item over anything. Noted as a picture of its own, black with each darkened pixel's alpha (1/2, 5/8 or 3/4),
  in its place among the sprites (left to the game, the panel under it was painted sharp with a stepped dark edge). The
  darkening depends on the frame's shape alone (an item's icon: "The items' icons") and is worked out once per frame
  (`shadow_look`: the game's shadow drawn into a white scratch picture in guest memory, the drawing target and clip
  moved there for the call).
- **Direct3D's drawing over it** (the menu's flare and lenses over the slot's picture, the messages, F1's and quick
  save's, over any interface) would lie under what the window draws. All of it only lights up what is under it: it adds
  its colours or blends as a screen (one, one minus its colour). So it goes into a black layer of the twin's size
  instead (`light_pass`), blended the same way there, and the window blends the layer over the notes before it
  (`Shown::lights`): the same picture as drawing over them, as both ways of blending can be done in any grouping. A
  change between the two, or more interface, starts another layer. Any other blending goes into the twin, under the
  notes; the game has none there.
- **Memory is left as it is** at the interface Lock (nothing flipped with `MARK`): the twin is left lagging and marked
  unread (`Target::unread`), and the next background Lock of it, where the game blits its own background
  (`--no-upscale-whole-map`, `--filter sharp`), counts and paints every pixel (`all_written`), as the Z-buffer's skipped
  Lock does. Counted only where memory differed, a background pixel the game wrote unchanged kept the last frame's 3D
  picture (solid move ranges, smeared characters; `CompareGpuInterface.sh`'s `game-blit` and `sharp`). The plane (the
  default) refills memory at that Lock anyway. After F1 the twins are left the same way (`forget_painted`).
- **The scaled panel** (widescreen.rs, `draw_scaled`) is drawn into its own scratch picture as before, with everything
  noted (`fonts::panel_unread`) and nothing filled, scaled onto the frame, copied or scanned. The window gets its
  pictures and letters and no layer pixels, and draws them at the panel's scale at the panel's place in the game's
  drawing order (`Layer::order`, taken after the popups it covers): over all the pass drew before it, the popups
  included, and under the cursor and tooltips drawn after, with no holes. With `--no-gpu-interface` its picture is read
  as "Drawing over the panel layer" in `Runtime/Widescreen.md` says.
- **Saved pictures:** memory lacks the interface, so every picture kept of a frame is the window's drawing of it, made
  offscreen once (display.rs, `render_shown`): F2 and F3 at 2160 lines high in the frame's own aspect ratio (no black
  bars; the twin is upscaled as the window upscales it, so the detail is the twin's, the window's
  resolution), as wide as the frame was flipped (the active width is back at 640 when they are taken, after
  `draw_screen`), with the Mac's cursor drawn over it at the mouse point the frame was drawn with (the window shows it
  over the frame, so the frame lacks it), and with the interface and panel layers that frame's Flip kept for them (the
  keys are taken up before the frame is drawn: a key pressed after its Flip would find them gone); a battle replay's
  `picture.bmp` and a save's `N.wide.bmp` at the game's size (renderer.rs `shown_picture`: drawn at the whole multiple
  of the game's size nearest the twin's, blocks averaged), letters included. The save's 213×160 thumbnail is made from
  that picture by the hook on `capture_menu_thumbnail` (save_info.rs, 3×3 means of the middle 640 columns) instead of
  the game's every-third-pixel read of the screen: the game keeps it in a buffer of its own (0x55d3a0, rows of 426
  bytes) and its surfaces only point at their pixels (`surface_wrap` copies the pixel format, not the pixels), so the
  hook writes the buffer and makes both surfaces as the original does. The menu and a save then read it as the game's
  own. With no GPU frame (the Software Renderer, the original look, `--no-gpu-interface`) memory holds the whole
  interface and the game's shrink runs. The game allows no save in battle, so a thumbnail reaches a save only out of
  battle.
- **Screen copies and fades:** the game's copies of the screen (`screen_copy` and the two for fades) read a frame whose
  interface is in no memory, and the one after a battle is made inside the interface pass's own Lock. That Lock ends the
  pass as a read one: what the pass has noted so far becomes the twin's (left noted, it went to the next pass's twin),
  and memory gets the frame as the window would show it (renderer.rs `interface_into_memory`, the picture as a saved
  one's), so the copy holds the panel and the fade darkens it with the rest. A fade's frame (`fade_draw`) writes the
  whole picture from such a copy, so its Lock drops the twin's letters and pictures: nothing in memory tells that they
  were drawn over, and the two flipped twins keep different ones. Any other read Unlock drops each letter and picture of
  the pass most of whose rectangle the game wrote (fonts.rs, `Shown::unlock`; they have no pixels of their own to
  compare), and all of them on another screen than the pass's. The menu takes no Lock once no slot is shown, so there
  the skipped one drops them (`menu_without_interface`).
- **Checking:** `--check-interface-lock` reads both pictures all the same (the panel's filled first) and reports any
  pixel written into them: a drawing not noted, which the window would leave out. `CompareGpuInterface.sh` runs battle
  and wide cases with it and compares their `_shown` pictures with reference pictures its `--save` kept from a build
  known to be right (the runs are deterministic: an unchanged picture matches); keep a set from before a change to the
  interface's drawing.
- **Inputs:** `LoadSlots.txt` (frames 125, the flare over the slot's picture at 175, the console at 225),
  `Credits.txt` (400, the console at 600), `InventoryDrag.txt`, `InventoryCount.txt`.
- **Screen 5** (three pictures, `demo1.jpg` to `demo3.jpg`) takes the credits' place in the options menu when a flag is
  on that the full game leaves off (the demo's); its Lock is read.
