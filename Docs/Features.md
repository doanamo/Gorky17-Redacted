# Features

What the port adds to or changes in the original game, and the switch that brings the original back. Read and edit this file only when work adds, changes or removes a feature (`AGENTS.md`). How a feature works goes in `Docs/Runtime/` (grep the module's name there); what it costs goes in `Performance.md`. Every switch is parsed in `Source/Runtime/src/main.rs`, and every one listed here is also a setting, defined in `Source/Settings/src/table.rs` with its default and a description for players (shown in `Saves/Settings.ini` and the launcher) (a `--no-…` switch is its setting set to `false`; a switch with no setting is for development only, for comparing with the original; `settings.rs`' tests check that the two files and `main.rs` agree).

**Entry format:** one line of at most 300 characters, with no dates and no history (git keeps those):
`- **Name**: what the player gets. `module.rs`. Off: `--no-…` (tuning switches).`
Every feature has a setting: an improvement is on by default and its `--no-…` brings the original back (`Settings.md`); an opt-in reads "On: `--…`". Only the port's own groundwork ("Mac port") has "Off: none"; `settings.rs`' tests check it.

## Mac port
- **Mac window**: titled "Gorky 17 Redacted Unofficial v" and the version, named "Gorky 17" in the Dock and menu bar, any size, locked to 4:3 (bars only in full screen); size, position and full screen remembered in `Saves/Registry.ini`. `window.rs`. Off: none (`--fullscreen`, `--windowed`).
- **Look and version in the menu**: "redacted improved - toggle with F1" (or "original hardware", "original software") in the game's language in the bottom left corner and the version ("v" and the number) in the bottom right of the menu screen, with the menu's shadows. `version_label.rs`. Off: none.
- **Three looks**: F1 fades from the improved look to the original software one (its Software Renderer), the original hardware one (its Direct3D, no improvements, the 2D sharp) and back. `original_look.rs`. Off: none (`--start-look improved|software|hardware`, `--hardware-look-resolution 640x480…1600x1200`).
- **Comparison screenshots**: F2 saves the look you see, F3 all three, interface and cursor unless Space hid them, as PNG into `Saves/Screenshots/` (`_improved` at 2160p in the frame's aspect ratio, `_hardware`, `_software`). `comparison_shots.rs`. Off: none.
- **Settings file**: `Saves/Settings.ini`, written by the game and the launcher, explains each setting and its default; only changed ones get a value, so the rest follow new defaults. `--no-settings`: the original game; the command line wins. `settings.rs`, `registry.rs` (`Registry.ini`). Off: none.
- **Launcher**: `Build/Launcher`, drawn with the game's own menu frames and logo (read from the player's copy: it asks for the game's folder first, and again when that can't be read), checks the game and soundtrack folders, shows the game's language, extracts the game from GOG's Windows installer into the chosen game folder, or the project's `Game/` while none is chosen (through innoextract, with a progress bar), shows the settings in tabs, in sections that open with a click, marks those changed with a Revert button each and one for their section (not the folders), starts the game (full screen or a window; the setting `keep-launcher-open` keeps the launcher open), continues the newest save with a button beside Play, loads or deletes a save from its Saves tab (loading skips the intro videos and the main menu; each save shows the screen as it was saved, widescreen too, its name, time and the build that wrote it, its commit followed by the port's version) and plays a battle replay from any turn. `Source/Launcher`. Off: none.
- **Launcher sounds**: the launcher plays the game's own menu sounds, as the mouse moves onto a button, on a click, for a tick box and as the game starts, at the game's effects volume. `Source/Launcher`'s `sound.rs`. Off: the setting `launcher-sounds`.
- **Game and soundtrack folders**: the game's files and GOG's soundtrack may lie anywhere, chosen in the launcher (from the project's folder or a full path; none until chosen); the saves and settings stay put. `main.rs`. Off: none (`--game-folder`, `--soundtrack-folder`).
- **Crash reports**: a game that stops on an error or crashes writes `Saves/Crashes/<date>_<time>.txt` (what happened, the stack, the build, the battle, its last output); the launcher keeps the game's output in `Saves/Logs/Game.txt`. `crash_report.rs`. Off: none.
- **Saves in one folder**: the saves lie directly in `Saves/`, not in a `SaveGame` folder inside it (older ones are moved up at start). `files.rs`. Off: none.
- **One file per save**: each save is one zip named after its slot and name (`3 - Lab.sav`, the quick save `quick.sav`) that unzips to the original's files; the original's saves are packed at start, their files kept in `Saves/Backup`. `save_file`, `files.rs`. Off: none.
- **No sprite cache on disk**: each location's sprites are read straight from the game folder instead of being copied first into the game's cache files (`dat\r1.dat` to `r7.dat`), so `Saves/` gets no 5–19 MB copies and the game folder needs no cache files. `files.rs`. Off: none.

## Display
- **Display-paced frames**: frames follow the display's refreshes, at most 120 a second on AC power, 60 on battery (with 2x multisampling at most), 30 in Low Power Mode (which also drops multisampling), 60 at most in the menus. `vsync.rs`. Off: `--no-vsync` (`--low-power`, `--battery-msaa`).
- **Background window**: a visible window that is not active runs at 10 frames a second with the sound faded out; a hidden window pauses the game. `vsync.rs`. Off: `--no-background-limit` (rate only).
- **Mac cursor**: the Mac's own cursor shows the game's cursor frames, without lag. `cursor.rs`. Off: `--no-mac-cursor`.
- **Cursor held on the picture** while playing (not on black bars beside it), free in the menus. `trap.rs`. Off: `--no-confine-cursor`.

## Motion
The game ticks 30 times a second; these are drawn at the display's rate, blended between the last two ticks.
- **Interface at the mouse**: drawn where the mouse is now. `ui_mouse.rs`. Off: `--no-smooth-mouse`.
- **Frames timed by the display**: everything between ticks is blended at the time of the refresh each frame waits for, not when its drawing starts, so steady moves step evenly. `frame_time.rs`. Off: `--fraction-at-draw`.
- **Camera**: smooth between whole pixels on Direct3D, scripted pans (DOLLY, glides) and the follow included, its speed changing smoothly across ticks; cuts are not blended. `camera.rs`. Off: `--no-smooth-camera` (`--whole-pixel-camera`).
- **Characters**: position and angle, and a character lifted by another (the Cutter Pill's claw). `characters.rs`. Off: `--no-smooth-characters`.
- **Object motion blur**: characters, weapons and moving 3D objects blur along their motion as on film, at any frame rate; the scenery, texts, interface and whoever the camera follows stay sharp (Metal). `motion_blur.rs`. Off: `--no-object-motion-blur` (`--object-motion-blur-strength`).
- **Selection brackets** around the active hero follow the hero as drawn. `screen_rects.rs`. Off: `--no-smooth-brackets`.
- **Flames and state labels** over characters (burning, poisoned, ...) follow them as drawn, also while the camera moves. `screen_rects.rs`. Off: `--no-smooth-status`.
- **Projectiles and effects**: their points are blended; sprite frames stay per tick. `effects.rs`. Off: `--no-smooth-projectiles`.
- **Zoom** (cutscenes, critical hits): drawn from the whole map as the unzoomed picture is, so as sharp and its water as smooth, blended between ticks. `zoom.rs`, `background_plane.rs`. Off: `--no-sharp-zoom`, `--no-smooth-camera`.
- **Eased zoom**: the zoom, and a cutscene's camera move with it, starts and stops gently, in the original's time, and goes straight to its final place instead of being pushed along the map's edge on the way. `camera.rs`. Off: `--no-eased-zoom`.
- **Camera back after cutscenes**: glides from the cutscene's last view to the selected character instead of jumping there; cutscenes that end on a dark screen still cut. `camera_return.rs`. Off: `--no-smooth-camera-return`.
- **Interaction markers**: the pulsing arrows on places to examine or use grow and shrink smoothly, centred on their place (Metal). `area_markers.rs`. Off: `--no-smooth-markers`.
- **Active hero's square**: the light running around it in battles is one smooth glowing line instead of separate dots, as thick on all four sides (Metal). `square_marks.rs`. Off: `--no-smooth-square-outline`.
- **Screen shake** by game time. `screen_shake.rs`. Off: `--no-steady-shakes`.
- **Side popups and level-up screen** slide on a timed curve (0.73 s) shaped like the original's, starting gently and stopping without its snap. `popup_slide.rs`. Off: `--no-smooth-popups`.

## Picture
- **Direct3D on Metal** (default): 3D at the window's size with 4x MSAA, perspective-correct; the backgrounds and main menu upscaled by MetalFX (the interface: "Upscaled interface"). `render/renderer.rs`, `display.rs`. Off: `--no-metal` (`--msaa`, `--filter`, `--no-perspective-textures`).
- **Render scale**: 3D drawn at about 1440 lines (960 in Low Power Mode), upscaled bicubic; the interface stays native. `render/scale.rs`. Off: `--render-scale off` (`auto|RATIO|HEIGHTp`, `--metal-scale`, `--upscale-filter`, `--upscale-sharpness`).
- **Whole-map scenery**: each location's background and depths upscaled once at load (MetalFX, colour-guided depths), animations (water) once per frame, drawn between pixels: steady scrolling and zooming, smooth cuts behind scenery (antialiased with multisampling); F1 keeps the game's. `background_plane.rs`. Off: `--no-upscale-whole-map`.
- **Full colour**: scenery and 3D textures in their files' 8-bit colours (JPEG scenery, texture palettes) instead of 16-bit; scenery and animations stored in 16 bits smoothed within their steps, zoomed too: no bands in dark gradients. `full_colour.rs`, `deband.rs`. Off: `--no-full-colour`.
- **Deblocked scenery**: with full colour, the JPEG scenery's 8×8 block edges and ringing smoothed once at load, each block kept within its file's quantization steps, so no grid shows in flat and dark areas. `full_colour.rs`, `background_plane.rs`. Off: `--no-deblock-scenery`.
- **Scenery detail**: fine grain, smaller than the game's pixels, added once at load to the scenery's rough surfaces (gravel, brick), fixed to the map; smooth and dark areas and the brightness stay; F1 keeps the game's. `scenery_detail.rs`. Off: `--no-scenery-detail` (`--scenery-detail-strength`).
- **Smooth scenery animation**: the location's animated scenery (water), with the whole-map scenery, crossfaded from each picture to the next over as long as the last one lasted, smooth at any frame rate. `background_plane.rs`. Off: `--no-smooth-scenery-animation`.
- **Upscaled textures**: 3D textures 4x by MetalFX with mipmaps. `render/textures/upscale.rs`. Off: `--no-upscale-textures` (`--texture-scale 1|2|4`).
- **Sharp 3D text**: turn texts, floating battle texts and status labels with smooth letter edges at any size, prepared while loading so the first damage number doesn't stall. `text_edges.rs`. Off: `--no-crisp-text`.
- **Battle text font**: the sharp 3D text's letters are Oswald's, a condensed font in the game's style, at the size and place of the game's, so diagonals and curves no longer show steps. `text_edges.rs`. Off: `--no-battle-text-font`.
- **Smooth fonts**: the game's pixel letters and digits (dialogues, tooltips, inventory, level-up, battle, credits) and two captions redrawn in place at the screen's resolution in matching fonts (Jura, Josefin Sans, TT2020); F1: the original's. `fonts.rs`, `caption.rs`. Off: `--no-smooth-fonts`.
- **Upscaled interface**: the interface (battle panel, menus over the 3D scene, inventory, map, dialogues, load and save, loading spinner) upscaled by MetalFX with smooth outlines, apart from the portraits and the background. `renderer.rs`, `pictures.rs`, `loading.rs`. Off: `--no-upscale-interface`.
- **Upscaled cursor**: the Mac cursor's picture of the game's cursor upscaled by MetalFX with smooth outlines, apart from the interface. `cursor.rs`. Off: `--no-upscale-cursor`.
- **Upscaled portraits**: character portraits upscaled by MetalFX to the screen's pixels, with smooth outlines, fading out where the frame cuts off the shoulders; the battle panel's cut from the finer dialogue portraits; what the game draws over them stays on top; F1 shows the original's. `render/portraits.rs`. Off: `--no-upscale-portraits`.
- **Detailed item icons**: items' icons (the inventory's bag and hand slots, the battle panel, the item list, an item on the mouse) and their shadows drawn from the large pictures of the inventory's item box, 2 to 4 times as fine; F1 shows the original's. `render/item_icons.rs`. Off: `--no-detailed-item-icons`.
- **Detailed enemy pictures**: the defeated enemies on the battle summary shown as detailed pictures of their 3D models, with upscaled textures and a red light from the right, instead of the game's small ones; F1 shows the original's. `render/enemy_pictures.rs`. Off: `--no-detailed-enemy-pictures`.
- **New facing-arrow texture**: smooth and symmetrical, in the game's style. `render/textures/arrow.rs`. Off: `--no-smooth-arrows`.
- **Fluid blood**: hits spill a simulated liquid that flies in threads and drops, splashes, runs into puddles and cracks, dries and stays for the rest of the battle, under characters and texts; larger creatures spill more, people half (Metal). `render/blood.rs`. Off: `--no-fluid-blood`.
- **Scorch marks**: in battles, rockets, grenades, time bombs and barrels leave a burned mark on the ground that fades over twenty seconds, only on scenery at its own height, under characters and shadows (Metal). `render/scorch.rs`. Off: `--no-scorch-marks`.
- **Electrified fade-out**: the current over a stunned character fades out over its last 0.4 s, still moving, and is gone when the original cuts it, instead of vanishing in one frame (Metal). `shock_fade.rs`. Off: `--no-fading-shock`.

## Models
- **Smooth models**: characters, barrels, oxygen cylinders and some animated scenery as curved surfaces (Loop subdivision), sharp edges rounded, colours shaded smoothly, textures undistorted, the barrel's label unbroken, Garcia's cement blocks kept square and his gun in shape, with soft edges, the Judge's and the Hornet's spikes kept pointed. `render/models/`. Off: `--no-smooth-models` (`--smooth-*`, `--no-smooth-shading`).
- **Whole fades**: items pulsing near a hero and dying enemies' bodies, with the weapons in their hands, fade as one solid shape, without their hidden faces showing through and in the same light, mist and fire glow as before (Metal). `whole_fade.rs`. Off: `--no-whole-fades`.

## Shadows
- **Shadow maps** (default): characters shade themselves, each other and the scenery, with a soft edge. `render/shadows/map.rs`. Off: `--no-real-shadows` (`--shadow-strength`, `--shadow-body`).
- **Better game shadows** (with `--no-real-shadows`): a 512² texture and a soft edge growing from the feet. `render/shadows/resolution.rs`, `render/shadows/penumbra.rs`. Off: `--no-soft-shadows` (`--shadow-texture`, `--shadow-penumbra`).

## Lighting
- **Light from the scenery**: characters, their weapons and items on the ground take the scenery's light and colour: darker in shadow (the legs most; hardly on ground only a little dim), brighter and tinted on lit ground, brighter in ground mist. `render/scenery_light.rs`. Off: `--no-scenery-light` (`--scenery-light-strength`).
- **Rim light**: a thin, soft back-light along characters, their weapons, chests, barrels and oxygen cylinders, on the side of the strongest light and in its colour: bright close to it, none in the dark. `render/scenery_light.rs`. Off: `--no-rim-light` (`--rim-light-strength`).
- **Cloud shadows**: shadows of large billowing clouds, thin at the rim and dark in the core, drift slowly from right to left, slower than the ground mist, and change shape on the way, over the outdoor locations and all that stands there, bending over walls and darkening characters, a little weaker where lamps light the ground (Metal). `render/clouds.rs`. Off: `--no-cloud-shadows` (`--cloud-shadow-strength`).
- **God rays**: bundles of thin, faint shafts of moonlight stand in the air over the ground mist, in the gaps between the clouds' shadows, and drift with them, seen in the upper part of the screen, outdoors (Metal, with cloud shadows). `render/clouds.rs`. Off: `--no-god-rays` (`--god-ray-strength`).
- **Ground mist**: banks of mist drift low over the ground and around what stands there, most in the silos while exploring and in the sewers, then by the shore (the port), less inland (the museum's grounds, the city streets) and in the museum's halls, a trace in rooms, more in fights outside the city and the silos, fast in the port, a little calmer in the city, slow in large interiors and slowest in small rooms, lit by scenery, moonlight, attacks and fire, its banks shading each other and staying visible in the clouds' shadows; walkers tread paths into it, shots, blows and blasts blow it apart, and the dead push it aside as they hit the ground, larger ones more (Metal). `render/mist.rs`. Off: `--no-ground-mist` (`--ground-mist-strength`).
- **Floating dust**: specks of dust float in the air of the small rooms with no ground mist (the port's castle and store, the city's shop and garage), brightest in the light; the air swirls behind who walks through (Metal). `render/dust.rs`. Off: `--no-floating-dust` (`--floating-dust-strength`).
- **Volumetric fire**: simulated 3D fire on burning characters and napalm's squares, from flamethrowers, Molotovs and explosions (with black smoke); lights what is near, in battles. `--fire-quality`. `fire*.rs`, `ground_fire.rs`, `flame_jet.rs`. Off: `--no-volumetric-fire`.
- **Embers after explosions**: explosions scatter embers, a few large and many tiny, that bounce, break up, burn on where they land and go out one by one within ten seconds, in battles (Metal). `render/embers.rs`. Off: `--no-explosion-embers`.
- **Fires after explosions**: explosions leave small fires standing apart on the squares they hit, which burn down within ten seconds and do no damage, in battles (with volumetric fire). `render/blast_fire.rs`. Off: `--no-explosion-fires`.
- **Flames behind characters**: the game's own flame, where it is drawn, burns behind those standing in front of it and softly over those it stands or has fallen before, instead of cutting through them, also while a dying one fades. `render/flame.rs`. Off: `--no-flame-behind-characters`.

## Widescreen (full screen)
- **Wide locations**: drawn at the screen's width; narrow maps zoomed to fit, where the party walks as at 640; popups, bars, fades and texts follow. `widescreen.rs`. Off: `--no-widescreen` (`--widescreen-width WIDTH`).
- **Wide battle panel**: scaled to the width as a window layer. `widescreen.rs`. Off: `--no-wide-battle-panel`.
- **Wide menus**: main and Escape menus with a slowly panning background. `wide_menu.rs`. Off: `--no-wide-menu`.
- **Mouse over the whole width**: edge scrolling and ground clicks right of x 640. `widescreen.rs`. Off: `--no-wide-mouse`.
- **Camera centred** on the character in a wide frame, also in scripted moves. `widescreen.rs`. Off: `--no-centred-camera`.
- **Floor in zoomed rooms**: a room no taller than the 640 screen, zoomed to fit, keeps the camera at its bottom, so the floor shows above the panel; the top edge still scrolls up. `widescreen.rs`. Off: `--no-floor-in-zoomed-rooms`.
- **Tile picking under the cursor** in a battle zoomed to fit. `widescreen.rs`. Off: `--no-exact-tile-picking`.
- **Sounds centred** on the wide frame. `widescreen.rs`. Off: `--no-fix-positional-audio`.
- **Centred dialogue box**, following a change of width mid-dialogue. `widescreen.rs`. Off: `--no-centred-dialogue-box`.
- **Centred turn texts**. `widescreen.rs`. Off: `--no-centred-turn-text`.
- **Centred battle summary**. `widescreen.rs`. Off: `--no-centred-battle-summary`.
- **Centred victory text**. `widescreen.rs`. Off: `--no-centred-victory-text`.
- **Level-up screen** slides in to the middle. `widescreen.rs`. Off: `--no-centred-level-up`.

## Videos and music
- **Video layer**: cinematics and start-up videos at their own shape, as wide as the screen, upscaled by MetalFX from the game's own lines, the dark scenes' dither weave removed, deblocked, denoised with their fine detail kept, with fine grain, the streaks in their last rows left out. `display.rs`. Off: `--no-enhanced-videos` (`--video-filter`, `--no-video-remove-dither`, `--video-deblock`, `--video-lookahead`, `--video-nlmeans`, `--video-detail`, `--video-grain`).
- **Video skip**: one key or click skips all the start-up videos; cinematics skip with Escape only. `video_skip.rs`. Off: `--no-easy-video-skip` (`--skip-intro-videos` shows no start-up video, `--skip-videos` no video at all).
- **Video volume** follows the effects volume. `amstream.rs`. Off: `--no-videos-follow-volume`.
- **Sound paused with the game**: while a hidden window pauses the game, speech, music and sounds stop where they are and fade back in from there, so a dialogue line isn't over before you see it. `audio.rs`. Off: `--no-pause-sound`.
- **Music goes on where it stopped**, fading in: exploration music after a battle, each side's battle music at its next turn; a loaded save and a new battle start afresh. Places without a track play their area's. `resume_music.rs`. Off: `--no-resume-music`.
- **GOG soundtrack** plays instead of the game's music when present, at the game's loudness. `soundtrack.rs`. Off: `--no-high-quality-soundtrack` (`--soundtrack-folder`, `--no-match-soundtrack-volume`).

## Input
- **Music off and on**: Cmd+M fades the music out or back in over a quarter of a second; effects, speech and videos keep playing. `audio.rs`. Off: `--no-music-toggle`.
- **Quick save and load**: F5/Cmd+S and F9/Cmd+L, slot 31, with a fading toast, in the release's language. `quick_save.rs`. Off: `--no-quick-save` (no slot 31 either).
- **Trackpad scrolling**: two fingers on the trackpad (or a mouse wheel) scroll the list under the pointer, following the fingers a row at a time: load and save menus, the bag, the item grid, weapon skills, the battle summary. `scroll_pan.rs`. Off: `--no-trackpad-scrolling`.

## Interface
- **Continue** in the main menu: loads the newest save. `continue_game.rs`. Off: `--no-continue-entry`.
- **Item grid** in the battle panel: up to 14 items in at most three columns, filled and scrolled row by row, always with an empty slot at the end, so it's plain that nothing follows, and no taller than its items need; weapons show their ammo or charges as the weapon slot does; ammo and armour are listed only when picking what to give. `item_list.rs`. Off: `--no-usable-items-only` (all listed; the grid stays).
- **Bag in rows**: the inventory's bag fills its two columns row by row and scrolls a whole row at a time, so the items shown keep their places instead of each moving one cell on; scrolled to its end, it shows an empty slot. `bag_rows.rs`. Off: `--no-bag-rows`.
- **Item order** in the battle panel's item list and the inventory's bag: weapons, ammo, one-use strikes and bombs, throwables, Decoy, melee weapons, Matches, utility, healing; strongest first in each, ammo in its weapons' order. `item_order.rs`. Off: `--no-sorted-items`.
- **Item list stays open** when the active hero changes. `panel_hero.rs`. Off: `--no-keep-item-list`.
- **Next bandage stays picked** after an item is used out of battle. `item_reuse.rs`. Off: `--no-keep-item-picked`.
- **Item tooltips** show damage, level, shields or HP. `item_tooltip.rs`. Off: `--no-item-stats` (the original's name, level or HP).
- **Weapon badges** on item pictures (inventory, battle panel's weapon slot, item grid): damage in red at the upper left (none for the Decoy, which deals none), the hero's level in yellow at the lower right; the hand slots also show how many the hero has, as the bag does; stack counts read "x13", apart from the ammo, charges, damage and level numbers. `item_badges.rs`. Off: `--no-item-badges`.
- **Tooltip at the right edge** goes left of the cursor, not over it. `item_tooltip.rs`. Off: `--no-tooltip-left-at-edge`.
- **Tooltip shadow**: a dark see-through box under every tooltip's text, so it reads over bright scenery. `item_tooltip.rs`. Off: `--no-tooltip-shadow`.
- **Empty chests stay still**: a chest that is open and empty no longer pulses as if there were something left to take. `empty_chests.rs`. Off: `--no-steady-empty-chests`.
- **No ring under the speaker**: the pulsing green ring on the ground under the character who speaks in a dialogue is gone; the original looks keep it. `speaker_ring.rs`. Off: `--no-hide-speaker-ring`.
- **Turn marks** on the battle panel's portraits, as the inventory has them: bars once a hero has moved or acted, greyed when out of action points. `portrait.rs`. Off: `--no-turn-marks`.
- **Click cancels a target mode** without the panel acting on it. `aim.rs`. Off: `--no-click-cancels-aim`.
- **Space hides the whole interface**: with the panel go the cursor, the hero's brackets, the arrows on usable spots, the walk target's ring, battle squares, frames and arrows, unit info and cards, tooltips, state labels, damage and turn texts. `bare_screen.rs`. Off: `--no-space-hides-interface`.
- **Cursor on the game over screen**, where the mouse picks the answer. `widescreen.rs`. Off: `--no-game-over-cursor`.
- **Hidden panel comes back** when a battle or cutscene starts or ends and after a location loads. `hud_restore.rs`. Off: `--no-panel-returns`.
- **Unit info on the unit**: in a battle, a hovered unit's health, name and known immunities show as a card just below the unit's feet instead of at the mouse; heroes' health bars are green. Cards stay put while the unit animates or the mouse moves, follow it as it walks, and never overlap each other. An unseen Invisible gets no card, whether hovered, aimed at or attacked, until a hit makes it reappear. `unit_cards.rs`. Off: `--no-unit-cards`.
- **Attack preview**: while aiming, each unit the hit would cover (all of a grenade's blast) gets a card; on its left are the damage it would take ("?" while its armour is unknown), the hit chance and the attacker's level with the weapon. The part of its health bar the most damage would take pulses (all of it when the hit could kill). `attack_preview.rs`, `text_localization.txt`. Off: `--no-unit-cards`.
- **No attacks on empty ground**: while aiming, a click that would hit no enemy or barrel (empty ground, only heroes) only plays the refusal sound; a blast reaching an enemy goes off, heroes in it too. `empty_attack.rs`. Off: `--no-refuse-empty-attacks`.
- **Targets' cards during an attack**: while an attack plays, each unit it hits (the museum terminal too) keeps its card below it, a killed one below its body; the health a hit takes shows dim, then shrinks away. Screens and popups cover cards. `attack_cards.rs`. Off: `--no-unit-cards`.
- **Immunities said every time**: an enemy's immunity floats its "Osłona przed …" text (a damage type, a state, the Decoy) each time it holds, not only the first time its kind shows it. `immunity_messages.rs`. Off: `--no-immunity-messages`.
- **Loading spinner** shows at least two full turns. `loading.rs`. Off: `--no-full-loading-spinner`.
- **Developer console** opens with F11 or ` ~ without the developer switch. `console.rs`. Off: `--no-easy-console`.
- **Timing overlay**: console command `fps` (frames a second, longest frame, CPU and GPU time). `fps_overlay.rs`. On: `--fps` (off by default).

## Gameplay
- **Enemies join the fight**: an enemy out of reach closes in, taking the safest of the nearest squares, and queues behind units in its way; one that can attack does, even outnumbered. `enemy_ai.rs`. Off: `--no-aggressive-enemies`.
- **Soldiers' guns lose range**: the Specnaz and Nato rifles and Kozov's and Lamare's pistols hit as the heroes' guns do, full strength to 3 squares, then 75%, 50% and 25%, so a shot from 6 hurts a quarter as much. `gun_falloff.rs`. Off: `--no-soldier-gun-falloff`.
- **Soldiers take their best shot**: the Specnaz, Nato, Kozov and Lamare step into the range where their gun hits hardest, shoot, then back off to at most 4 squares, instead of a weak shot from 6 or more. `enemy_ai.rs`. Off: `--no-soldier-best-shots` (`--soldier-max-distance SQUARES`).
- **Fire combo**: Garcias (and Headnails) aim their fire-starting attack at a hero a Hornet made flammable, setting them ablaze; a healthy Garcia, which the original lets use only its slashes, uses its Long Attack for that. `fire_combo.rs`. Off: `--no-flammable-combo`.
- **Uzi against large enemies**: the Uzi's burst, three tiles wide, hits an enemy once for each of those tiles it stands on, spread over the burst from its first shot to its last, each hit 80% of the damage with its own number and side or back bonus; the aiming card shows the sum. The original hits each unit once. `uzi_burst.rs`. Off: `--no-uzi-hits-each-tile`.
- **Decoy for one turn**: a taken tile is refused; enemies that don't resist, Garcias too, go the short way to each Decoy, facing it, and it fades after that turn. The original wastes it there and lures each enemy once, often forever. `empty_attack.rs`, `enemy_ai.rs`. Off: `--no-weaker-decoy`.
- **Incubi spared by Incubus blasts**: an Incubus's delayed blast no longer hurts any Incubus, so one can't kill itself by walking onto one; everyone else in the blast is hit as before. `incubus_blast.rs`. Off: `--no-incubus-self-immunity`.
- **One stun of each kind**: an enemy can be frozen once and tranquilized once a battle, then resists that stun: its card shows the stun's immunity icon and a further one floats the immunity text, so stuns can't keep a boss out of the fight. `stun_resistance.rs`. Off: `--no-stun-resistance`.
- **One-turn stuns**: darts, stun grenades, the stun gun and the liquid nitrogen thrower stun an enemy for its next turn only (the original: two). `stun_turns.rs`. On: `--short-stuns`.
- **One-turn stuns on bosses**: stuns hold a boss (as `enemy_health.rs` counts them) for its next turn only (the original: two); other enemies keep two unless `--short-stuns`. `stun_turns.rs`. On: `--short-boss-stuns`.
- **Dynamic loot**: a chest's ammo, throwables and healing items depend on what the party has when it is first opened: fewer with plenty, more in need (easy: up to 1.5 times the original's). Guns, armour and keys stay. `dynamic_loot.rs`. Off: `--no-dynamic-loot` (`--loot-difficulty easy|normal|hard`).
- **Tougher enemies**: every enemy, the minions of boss fights too, starts a battle with 30% more health, rounded up to tens; the bosses and Medusa keep theirs, and so does everyone not on the enemies' side (the party, the characters met earlier, a battle's allies such as Hutchens). The Singing Mutant the party saves on the barge gets the same increase (120 instead of 90), and the museum terminal it protects has 150 instead of 75 (115 times the enemies' scale). `enemy_health.rs`. Off: `--no-tougher-enemies` (`--enemy-health SCALE`, `--boss-health SCALE`).
- **Balanced enemy damage**: 22 enemy attacks deal the damage of a built-in table, `enemy_damage.txt`: those weak for their stage of the game hit harder (RC28 and Garcia's slashes 25, Needle 20), bosses only a little more (not the Cripple, which attacks twice a turn), the Fang's blast less. `enemy_damage.rs`. Off: `--no-stronger-weak-enemies` (`--enemy-damage FILE`).
- **Weapon levels to 20**: weapon levels go on past 10 (33 hits for 11, 103 for 20), damage rising 5% of the weapon's own a level as up to 10 (125% at 15, 150% at 20), shown in the aiming cards; the inventory keeps the base damage. `weapon_levels.rs`. Off: `--no-higher-weapon-levels`.

## Battle
- **Simultaneous enemy moves**: enemies plan as others move, walk together if ways don't cross, aim ahead; attacks one by one (risky last, Incubus throws free); effects, arrivals together, blasts 0.3, effect deaths 0.4 s apart; fallen not awaited. `enemy_moves.rs`. Off: `--no-simultaneous-enemies`.
- **Camera on the group**: while enemies act at the same time, the camera shows the middle of them, each attack well inside the picture and the last one centred, moves gently and holds still while they are near its middle, instead of swinging from one to the next. `group_camera.rs`. Off: `--no-group-camera`.
- **Shorter enemy-turn pauses**: the waits at the enemy turn's start, before an attack, after turn effects and after the Invisible's hit cut to a third, none before the next enemy or once the Invisible has faded out. `enemy_turn.rs`. Off: `--enemy-pauses 100`, `--enemy-gap 100`.
- **Smoother, faster turning in battles**: heroes and enemies turn round up to a quarter faster, before attacks and while walking, gathering speed and slowing down gently, a unit left facing diagonally turns straight when its turn ends (the original snaps it), and one that attacks or pushes turns only toward its target (the original snaps it straight first, away from a diagonal target); out of battle the original stays. `turn_speed.rs`. Off: `--turn-speed 100`, `--no-smooth-turning`.
- **No wait for fading bodies**: in the enemies' turn, a unit killed by a poison or fire effect holds the turn only for its death animation; the next effect starts while the body fades. `death_wait.rs`. Off: `--no-skip-death-wait`.

## Fixes of the original game
- **Chest ammo kept** when the hero has no stack of it. `chest_take.rs`. Off: `--no-keep-chest-ammo`.
- **Held item kept** when the inventory closes. `inventory_close.rs`. Off: `--no-return-held-item`.
- **Gas antidote cures poison**, as its description says, without healing (the original used it up doing nothing). `gas_antidote.rs`. Off: `--no-working-gas-antidote`.
- **A leaving hero's items go to the leader** (Medusa's do not), also when the hero dies in a cutscene. `party.rs`. Off: `--no-items-to-leader`.
- **One Stun Gun**: the museum observatory's chest holds a stack of 5 darts instead of its Stun Gun when the party already has one (two let a party with Medusa keep enemies stunned); a party that missed the first still finds it. `stun_guns.rs`. Off: `--no-stun-gun-darts`.
- **Damage at both strikes**: Garcia's two slashes, the Sphinx's two bites and the Squeaker's double strike deal half their damage at each strike, with a number for each, instead of all of it at the first. `double_hit.rs`. Off: `--no-split-double-hits`.
- **Lifted with the claw**: a character the Cutter Pill or the Hornet lifts in its attack goes up and down with the claw or the sting; in the original it rose after the claw and was back on the ground while the claw was still up. `claw_lift.rs`. Off: `--no-fix-claw-lift`.
- **No getting stuck at corners**: a character walking round a blocked corner slides along it; in the original it could stand there refusing every click, even the exit's (the port chief's office, near the safe). `walk_corners.rs`. Off: `--no-fix-corner-walking`.
- **Companions follow between levels**: where a location has two walkable levels (the port's gantry, the laboratory's walkway, the museum's old ship), a companion left on the other one takes the way up or down to the hero; in the original they walked about below or above. `party_level.rs`. Off: `--no-party-follows-levels`.
- **Boss attacks in view**: the camera frames the Mutated Dobrovsky's and the Puppet's attacks between the boss and its target, not toward the top of the room. `attack_camera.rs`. Off: `--no-fix-boss-attack-camera`.
- **Grandma's children don't restart the enemies' turn**: a child dying during the enemies' turn (from fire, poison, explosions or counter-attacks) or after Grandma is dead still sets Grandma's target without calling End Turn again; in the original each death re-entered the enemies' turn, repeating "Enemy Turn" and re-running start-of-turn effects. `grandma_turn.rs`. Off: `--no-fix-grandma-turn`.
- **Shots from the gun**: the heroes' flamethrower flame starts at the muzzle and the Ion Rifle beam at the gun's height, not at a fixed height that misses it by a different amount in each battle (doubled in Lucky's zoom). `gun_height.rs`. Off: `--no-fix-weapon-effects`.
- **Heal button**: out of battle the shut push button heals the party in one click, wasting no point (up to 20 HP short to keep a strong item), evenly, MacFadden's bonus counted, from the bags with most of each item; its tooltip shows the total. `walk_heal.rs`. Off: `--no-auto-heal-button`.
- **Frozen in the status label**: a frozen character's label says so ("frozen", "zamrożony", in the release's language), alone or after its other states. `status_label.rs`, `text_localization.txt`. Off: `--no-frozen-label`.
- **Typos fixed** in the game's own texts, certain ones only (Polish: the immunity and armour lines' "Osłona", "Środki medyczne…", "Shoggoth", eight dialogue lines, a Missile description). `texts.rs`, `text_localization.txt`. Off: `--no-fixed-texts`.
- **Facing arrows at a steady speed**: the arrows around a hero being turned pulse as fast as the original at 30 frames a second, smooth between ticks, at any frame rate and in F1's original look (the original's sped up with the frame rate). `facing_arrows.rs`. Off: `--no-steady-arrow-pulse`.
- **Software Renderer span patch**: the right patcher at 0x43d506 (the original stops at the copy check). `span_patch.rs`. Off: `--no-span-patch`.

## Replays
- **Battle replays**: every battle is recorded in `Replays/` (start, actions, combat state each turn; newest 10 kept, 0: all) to play back from any turn; its `RunReplay.sh` starts the game at a turn you pick, to play on from there or to watch the replay play itself to its end. `battle_replay`. Off: `--no-record-battles` (`--keep-replays N`, `--replay`, `--replays`).

## Less work for the same result
- **Empty locks skipped and the menu border not drawn** (with Metal). `empty_locks.rs`. Off: `--no-skip-empty-locks`, `--no-skip-menu-border`.
- **Unlock paints only changed pixels**. `render/renderer.rs`. Off: `--no-paint-changes-only`.
- **Depth lock without a read-back**. `render/renderer.rs`. Off: `--no-skip-depth-lock`.
- **Interface lock without a read-back**. `render/renderer.rs`. Off: `--no-skip-interface-lock`.
- **Interface drawn on the GPU** (with the upscaled interface): the location's interface and the wide panel (sprites, shadows, fills, letters, the port's own pictures) drawn by the window in the game's order from frames upscaled once, never read back. `render/pictures.rs`. Off: `--no-gpu-interface`.
- **Quick enemy planning**: an enemy plans its move in a few milliseconds, so the enemies' turn no longer stutters as each one plans; the plans are the same. `enemy_ai.rs`. Off: `--no-plan-cache`.
