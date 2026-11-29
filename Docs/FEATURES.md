# Features

What the port adds to or changes in the original game, and the switch that brings the original back. Read and edit this file only when work adds, changes or removes a feature (`AGENTS.md`). How a feature works goes in `RUNTIME.md` (grep the module's name); what it costs goes in `PERFORMANCE.md`. Every switch is parsed in `Source/Runtime/src/main.rs`.

**Entry format:** one line of at most 300 characters, with no dates and no history (git keeps those):
`- **Name**: what the player gets. `module.rs`. Off: `--original-…` (tuning switches).`
"Off: none" means there is no way back to the original. A new fix of the original game's behaviour must add an off switch (`PROJECT.md`, decisions).

## Window and pacing
- **Mac window**: any size, locked to 4:3 (bars only in full screen); size, position and full screen remembered in `Saves/Registry.reg`. `window.rs`. Off: none (`--fullscreen`, `--windowed`).
- **Display-paced frames**: frames follow the display's refreshes, at most 120 a second on AC power, 60 on battery, 30 in Low Power Mode (which also drops multisampling), 60 at most in the menus. `vsync.rs`. Off: `--timer-flip` (`--low-power`).
- **Background window**: a visible window that is not active runs at 10 frames a second with the sound faded out; a hidden window pauses the game. `vsync.rs`. Off: `--keep-background-rate` (rate only).
- **Mac cursor**: the Mac's own cursor shows the game's cursor frames, without lag. `cursor.rs`. Off: `--software-cursor`.
- **Cursor held in the window** while playing, free in the menus. `trap.rs`. Off: `--free-cursor`.

## Drawn between ticks
The game ticks 30 times a second; these are drawn at the display's rate, blended between the last two ticks.
- **Interface at the mouse**: drawn where the mouse is now. `ui_mouse.rs`. Off: `--tick-mouse`.
- **Frames timed by the display**: everything between ticks is blended at the time of the refresh each frame waits for, not when its drawing starts, so steady moves step evenly. `frame_time.rs`. Off: `--fraction-at-draw`.
- **Camera**: smooth between whole pixels on Direct3D, scripted pans (DOLLY, glides) and the follow included, its speed changing smoothly across ticks; cuts are not blended. `camera.rs`. Off: `--tick-camera` (`--whole-pixel-camera`).
- **Characters**: position and angle. `characters.rs`. Off: `--tick-characters`.
- **Selection brackets** around the active hero follow the hero as drawn. `selection_brackets.rs`. Off: `--tick-brackets`.
- **Projectiles and effects**: their points are blended; sprite frames stay per tick. `effects.rs`. Off: `--tick-effects`.
- **Zoom** (Lucky's critical hits): the game's hardware zoom drawn on Metal at the window's size, blended. `zoom.rs`. Off: `--software-zoom`, `--tick-camera`.
- **Facing arrows** pulse by game time. `facing_arrows.rs`. Off: `--frame-arrows`.
- **Screen shake** by game time. `screen_shake.rs`. Off: `--frame-shake`.
- **Side popups and level-up screen** slide on a timed curve (0.73 s) shaped like the original's, starting gently and stopping without its snap. `popup_slide.rs`. Off: `--original-popup-slide`.

## Picture
- **Direct3D on Metal** (default): 3D at the window's size with 4x MSAA, perspective-correct; the backgrounds and main menu upscaled by MetalFX, the interface with the sharp filter. `render/renderer.rs`, `display.rs`. Off: `--software` (`--msaa`, `--filter`, `--affine-textures`).
- **Render scale**: 3D drawn at about 1440 lines (960 in Low Power Mode), upscaled bicubic; the interface stays native. `render/scale.rs`. Off: `--render-scale off` (`auto|RATIO|HEIGHTp`, `--metal-scale`).
- **Upscaled textures**: 3D textures 4x by MetalFX with mipmaps. `render/textures/upscale.rs`. Off: `--original-textures` (`--texture-scale 1|2|4`).
- **Smooth models**: characters and some animated scenery as curved surfaces (Loop subdivision), sharp edges rounded, colours shaded smoothly. `render/models/mod.rs`, `loop_subdivision.rs`. Off: `--original-models` (`--smooth-*`, `--no-smooth-shading`).
- **Shadow maps** (default): characters shade themselves, each other and the scenery, with a soft edge. `render/shadows/map.rs`. Off: `--original-shadows` (`--no-shadow-maps`, `--shadow-strength`, `--shadow-body`).
- **Better game shadows** (with `--no-shadow-maps`): a 512² texture and a soft edge growing from the feet. `render/shadows/resolution.rs`, `render/shadows/penumbra.rs`. Off: `--original-shadows` (`--shadow-texture`, `--shadow-penumbra`).
- **Sharp 3D text**: turn texts, floating battle texts and status labels with smooth letter edges at any size, prepared while loading so the first damage number doesn't stall; the pixel fonts stay. `text_edges.rs`. Off: `--original-text-edges`.
- **New facing-arrow texture**: smooth and symmetrical, in the game's style. `render/textures/arrow.rs`. Off: `--original-arrows`.
- **Clean picture edges**: no light line along the menu's edges or bright edge rows in fades. `render/renderer.rs`. Off: `--original-picture-edges`.
- **Blood spray**: many small drops, a mist and heavy drops; splats fade over ten seconds. `blood.rs`. Off: `--original-blood`.
- **Electrified fade-out**: the current over a stunned character fades out over its last 0.4 s, still moving, and is gone when the original cuts it, instead of vanishing in one frame (Metal). `shock_fade.rs`. Off: `--original-shock-end`.

## Widescreen (full screen)
- **Wide locations**: drawn at the screen's width; narrow maps zoomed to fit; popups, bars, fades and texts follow. `widescreen.rs`. Off: `--no-widescreen` (`--widescreen WIDTH`).
- **Wide battle panel**: scaled to the width as a window layer. `widescreen.rs`. Off: `--centred-hud`.
- **Wide menus**: main and Escape menus with a slowly panning background. `wide_menu.rs`. Off: `--original-menu`.
- **Mouse over the whole width**: edge scrolling and ground clicks right of x 640. `widescreen.rs`. Off: `--original-mouse-bounds`.
- **Camera centred** on the character in a wide frame, also in scripted moves. `widescreen.rs`. Off: `--original-camera-centre`.
- **Tile picking under the cursor** in a battle zoomed to fit. `widescreen.rs`. Off: `--original-tile-picking`.
- **Sounds centred** on the wide frame. `widescreen.rs`. Off: `--original-sound-centre`.
- **Loading screen** without the previous picture's sprite beside the spinner, and no blank screen between the squeeze and the loading screen. `widescreen.rs`. Off: `--original-loading-spinner`.
- **Centred dialogue box**, following a change of width mid-dialogue. `widescreen.rs`. Off: `--original-dialogue-box`.
- **Centred turn texts**. `widescreen.rs`. Off: `--original-turn-text`.
- **Centred battle summary**. `widescreen.rs`. Off: `--original-battle-summary`.
- **Centred victory text**. `widescreen.rs`. Off: `--original-victory-text`.
- **Level-up screen** slides in to the middle. `widescreen.rs`. Off: `--original-level-up`.

## Video and sound
- **Video layer**: cinematics and start-up videos at their own shape, as wide as the screen, upscaled by MetalFX, deblocked, denoised, with fine grain. `display.rs`. Off: `--original-video-lines` (`--video-filter`, `--video-deblock`, `--video-lookahead`, `--video-nlmeans`, `--video-grain`).
- **Video skip**: one key or click skips all the start-up videos; cinematics skip with Escape only. `video_skip.rs`. Off: `--original-video-skip`.
- **Video volume** follows the effects volume. `amstream.rs`. Off: `--original-video-volume`.
- **GOG soundtrack** plays instead of the game's music when present, at the game's loudness. `soundtrack.rs`. Off: `--original-music` (`--soundtrack`, `--soundtrack-levels`).
- **Music off and on**: Cmd+M fades the music out or back in over a quarter of a second; effects, speech and videos keep playing. `audio.rs`. Off: none.

## Interface
- **Continue** in the main menu: loads the newest save. `continue_game.rs`. Off: none.
- **Quick save and load**: F5/Cmd+S and F9/Cmd+L, slot 31, with a fading toast, in the release's language. `quick_save.rs`. Off: none.
- **Item grid** in the battle panel: up to 30 items; weapons show their ammo or charges as the weapon slot does; ammo and armour are listed only when picking what to give. `item_list.rs`. Off: `--original-item-list-entries` (all listed; the grid stays).
- **Item order** in the battle panel's item list and the inventory's bag: weapons, ammo, one-use strikes and bombs, throwables, Decoy, melee weapons, Matches, utility, healing; strongest first in each, ammo in its weapons' order. `item_order.rs`. Off: `--original-item-order`.
- **Item list stays open** when the active hero changes. `panel_hero.rs`. Off: `--original-item-list-switch`.
- **Trackpad scrolling**: two fingers on the trackpad (or a mouse wheel) scroll the list under the pointer, following the fingers a row at a time: the load and save menus, the inventory's bag, the item grid, the weapon skills popup and the battle summary. `scroll_pan.rs`. Off: none.
- **Item tooltips** show damage, level, shields or HP. `item_tooltip.rs`. Off: none.
- **Weapon badges** on item pictures (inventory, battle panel's weapon slot, item grid): damage in red at the upper left (none for the Decoy, which deals none), the hero's level in yellow at the lower right; the hand slots also show how many the hero has, as the bag does. `item_badges.rs`. Off: `--original-item-badges`.
- **Tooltip at the right edge** goes left of the cursor, not over it. `item_tooltip.rs`. Off: `--original-tooltip-edge`.
- **Portraits marked** in the battle panel while in the inventory. `portrait.rs`. Off: none.
- **Click cancels a target mode** without the panel acting on it. `aim.rs`. Off: none.
- **Heal button**: out of battle the panel's shut push button heals the party in one click without wasting a point, at most 20 HP short a hero where that keeps a strong item, as evenly as can be (MacFadden's bonus counted); its tooltip shows the total. `walk_heal.rs`. Off: `--original-push-button`.
- **Hidden panel comes back** when a battle or cutscene starts or ends and after a location loads. `hud_restore.rs`. Off: `--original-hud`.
- **Unit info on the unit**: in a battle, a hovered unit's health, name and known immunities show as a card just below the unit's feet instead of at the mouse; heroes' health bars are green. Cards stay put while the unit animates or the mouse moves, and never overlap each other. `unit_cards.rs`. Off: `--original-unit-info`.
- **Attack preview**: while aiming, each unit the hit would cover (all of a grenade's blast) gets a card; on its left are the damage it would take ("?" while its armour is unknown), the hit chance and the attacker's level with the weapon. The part of its health bar the most damage would take pulses (all of it when the hit could kill). `attack_preview.rs`, `texts.txt`. Off: `--original-unit-info`.
- **No attacks on empty ground**: while aiming, a click that would hit no enemy or barrel (empty ground, only heroes) only plays the refusal sound; a blast reaching an enemy goes off, heroes in it too. `empty_attack.rs`. Off: `--original-empty-attacks`.
- **Decoy for one turn**: a taken tile is refused; enemies that don't resist, Garcias too, go the short way to each Decoy, facing it, and it fades after that turn. The original wastes it there and lures each enemy once, often forever. `empty_attack.rs`, `enemy_ai.rs`. Off: `--original-decoy`.
- **Targets' cards during an attack**: while an attack plays, each unit it hits (the museum terminal too) keeps its card below it, a killed one below its body; the health a hit takes shows in the preview's dim colour, then shrinks away. `attack_cards.rs`. Off: `--original-unit-info`.
- **Immunities said every time**: an enemy's immunity floats its "Osłona przed …" text (a damage type, a state, the Decoy) each time it holds, not only the first time its kind shows it. `immunity_messages.rs`. Off: `--original-immunity-messages`.
- **Frozen in the status label**: a frozen character's label says so ("frozen", "zamrożony", in the release's language), alone or after its other states. `status_label.rs`, `texts.txt`. Off: `--original-status-label`.
- **Typos fixed** in the game's own texts, certain ones only (Polish: the immunity and armour lines' "Osłona", "Środki medyczne…", "Shoggoth", eight dialogue lines, a Missile description). `texts.rs`, `texts.txt`. Off: `--original-texts`.
- **Loading spinner** shows at least two full turns. `loading.rs`. Off: none.
- **Developer console** opens with F11 or ` ~ without the developer switch. `console.rs`. Off: `--original-console`.
- **Timing overlay**: console command `fps` (frames a second, longest frame, CPU and GPU time). `fps_overlay.rs`. Off: none (`--fps`).

## Gameplay fixes
- **Chest ammo kept** when the hero has no stack of it. `chest_take.rs`. Off: `--original-chests`.
- **Held item kept** when the inventory closes. `inventory_close.rs`. Off: `--original-inventory`.
- **Next bandage stays picked** after an item is used out of battle. `item_reuse.rs`. Off: `--original-item-use`.
- **Gas antidote cures poison**, as its description says, without healing (the original used it up doing nothing). `gas_antidote.rs`. Off: `--original-gas-antidote`.
- **A leaving hero's items go to the leader** (Medusa's do not), also when the hero dies in a cutscene. `party.rs`. Off: none.
- **Enemies join the fight**: an enemy out of reach closes in, taking the safest of the nearest squares, and queues behind units in its way; one that can attack does, even outnumbered. `enemy_ai.rs`. Off: `--original-enemy-ai`.
- **Fire combo**: Garcias (and Headnails) aim their fire-starting attack at a hero a Hornet made flammable, setting them ablaze; a healthy Garcia, which the original lets use only its slashes, uses its Long Attack for that. `fire_combo.rs`. Off: `--original-fire-combo`.
- **One Stun Gun**: the museum observatory's chest holds a stack of 5 darts instead of its Stun Gun when the party already has one (two let a party with Medusa keep enemies stunned); a party that missed the first still finds it. `stun_guns.rs`. Off: `--original-stun-guns`.
- **One-turn stuns**: darts, stun grenades, the stun gun and the liquid nitrogen thrower stun an enemy for its next turn only (the original: two). `stun_turns.rs`. Off: `--original-stun-turns`.
- **Simultaneous enemy moves**: the next enemy is planned while the last one moves; walks whose ways do not cross play together, a few ticks apart, move ranges shown at once; attacks one by one; reinforcements and poison and fire effects together. `enemy_moves.rs`. Off: `--original-enemy-moves`.
- **Shorter enemy-turn pauses**: the waits at the enemy turn's start, before an enemy's attack and after turn effects cut to a third, none before the next enemy; walking and attacks keep their timing. `enemy_turn.rs`. Off: `--original-enemy-pauses` (`--enemy-pauses`, `--enemy-gap PERCENT`).
- **Faster turning in battles**: heroes and enemies turn round half as fast again, before attacks and while walking; out of battle the original speed stays. `turn_speed.rs`. Off: `--original-enemy-pauses` (`--turn-speed PERCENT`).
- **No wait for fading bodies**: in the enemies' turn, a unit killed by a poison or fire effect holds the turn only for its death animation; the next effect starts while the body fades. `death_wait.rs`. Off: `--original-death-wait`.
- **Tougher enemies**: every enemy, the minions of boss fights too, starts a battle with 30% more health, rounded up to tens; the bosses and Medusa keep theirs, and so does everyone not on the enemies' side (the party, the characters met earlier, a battle's allies such as Hutchens). The museum terminal the party protects has 150 instead of 75. `enemy_health.rs`. Off: `--original-enemy-health` (`--enemy-health SCALE`, `--boss-health SCALE`).
- **Balanced enemy damage**: 23 enemy attacks deal the damage of a built-in table, `enemy_damage.txt`: those weak for their stage of the game hit harder (RC28 and Garcia's slashes 25, Needle 20), bosses only a little more, the Fang's blast less. `enemy_damage.rs`. Off: `--original-enemy-damage` (`--enemy-damage FILE`).
- **Damage at both strikes**: Garcia's two-slash attack and the Squeaker's double strike deal half their damage at each strike, with a number for each, instead of all of it at the first. `double_hit.rs`. Off: `--original-double-hits`.
- **Weapon levels to 20**: weapon levels go on past 10 (33 hits for 11, 103 for 20), damage rising 5% of the weapon's own a level as up to 10 (125% at 15, 150% at 20), shown in the aiming cards; the inventory keeps the base damage. `weapon_levels.rs`. Off: `--original-weapon-levels`.
- **Software Renderer span patch**: the right patcher at 0x43d506 (the original stops at the copy check). `span_patch.rs`. Off: `--original-span-patch`.

## Less work for the same picture
- **Empty locks skipped and the menu border not drawn**. `empty_locks.rs`. Off: `--original-locks`, `--original-border`.
- **Unlock paints only changed pixels**. `render/renderer.rs`. Off: `--paint-all`.
- **Depth lock without a read-back**. `render/renderer.rs`. Off: `--original-depth-lock`.
- **Interface lock without a read-back**. `render/renderer.rs`. Off: `--original-interface-lock`.
