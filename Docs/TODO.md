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
- **Bridge**: the layer between the generated C and the runtime (`Source/Bridge/`)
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

- Mutated Dobrovsky's "Schizo Attack 2 Gas" starts no state: unlike the gas grenades, it poisons nobody (`RUNTIME.md`, "Enemy attack damage") [Gameplay · Low]
- The fight with the "mine" boss can be triggered earlier by walking into the teleporter [Gameplay · Low]
- An animation change (`animation_blend` `f_0044fdc0`, mode 2) holds the new animation's first keyframe for a tick at its end, and most changes (p7 from -1/9) start with a small step back; blending it over the whole change needs each change's start (17 of 77 start at p7 = 0), so a stretch that assumes -1/9 is wrong; no visible stop measured with Garcia [Frame rate · Low]

### In the port

- The attack preview (`attack_preview.rs`) shows the base damage for hits on the Puppet (`04__city_passing`), whose own hit function deals a tenth of it (at least 4) unless the attacker is behind it (`RUNTIME.md`, "Attacks: hit chance and damage"): it should show the cut damage, and the unit card could mark the Puppet's back as its weak side [Interface · Medium]
- The attack preview (`attack_preview.rs`) shows damage for the Decoy (class 18) on a unit's tile ("22 damage, 100% hit" on Ovitz in `BattleDecoy.txt`), though its hit deals none (it calls no base hit; Ovitz keeps 150 with `--original-decoy`) and such a click is now refused, and the item tooltip (`item_tooltip.rs`) shows it "20 DMG" (its template's `max_damage`): show no damage for weapons whose hit does none, as the weapon badges (`item_badges.rs`) do [Interface · Low]
- The item tooltip (`item_tooltip.rs`) shows every plain item's healing value as "+N HP": +10 HP for the tranquilizer antidote and +0 HP for the gas antidote, which heal nothing and cure a state instead (`RUNTIME.md`, "Healing items"); show what they cure [Interface · Low]
- The quick save toast times itself with `Clock::ticks` (`quick_save.rs`, at the save and on each frame it is drawn), which is `GetTickCount`'s reading and moves the deterministic clock on by 1 ms each time: a deterministic run with a toast shifts the game's timing from there. Read `Clock::now` instead, which leaves the clock where it is; the `QuickSave` checks' values may move [Runtime · Low]
- `RunReports.sh` fails in a worktree with its default output folder: Ghidra's headless analyzer refuses a project path with an element starting with `.` (`.worktrees`), and the absolute path fails too as it holds a space and `$logs` is unquoted. Workaround: pass a symlink without dot or space to `Tools/Analysis/Output` as the output folder [Analysis · Medium]
- The shadow map's per-object code (`render/shadows/map.rs`: caster test, feet depth samples) takes the drawn object from the location's current object (0x592868), which the late drawing pass leaves at the main pass's last object, so a dying enemy's fade-out could be taken for that object (a hero, say, whose shadow then gains the fading body). Check with `ReproDeath.sh` and `--log-shadow`, and take the character as `render/models/mod.rs` does if so [Graphics · Low]
- After leaving full screen and coming back (render scale on), taking a drawable waits 7–8 ms on average on the presenter thread and about 1 frame in 10 is replaced before the window shows it (454 of 503); the game keeps 120. Find why the window server holds the drawables longer then (not at the first full screen: under 1 ms) [Frame rate · Medium]


## Runtime

- Split `render/renderer.rs` (the Direct3D path on Metal, one `Renderer` with an impl of about 1,800 lines) into modules by job: set-up and pipelines, textures and their copies, the draw path, locks and the picture's paint, the frame's end; the helpers and tests follow what they serve [Medium]
- Hooks an exception can cross: list the hooked functions (`hook = replace` or `entry`) that sit between a game `throw` and its `catch` (`ExceptionUsage.py` against the bridge's declared hooks), check their hooks keep no `Drop` values or locks across game calls (`Design.md`, section 15, rule 2), and make that list a check so a new hook on one is noticed [Low]
- Check whether any cutscene sets a unit's +0x3114 (the bridge's `away`): `character_die` sets it for good at a death, and the enemy turn, the hit code and the victory check read it as "dead"; if only deaths set it, rename it `dead` [Low]
- Mod support: a way for others to add hooks and data without rebuilding the port (from the Phase 5b roadmap) [Low]
- Tests: the `newgame` group skips the start-up videos, so its opening never has the Direct3D bridge's marked black under the video (`RUNTIME.md`, "Video layer"); add a run that plays them briefly (`--skip-videos-after 3`) and checks the opening's video layer [Low]

## Frame rate

- Smooth the scripted camera pan (cutscene and scriptlet moves, e.g. `DOLLY`): it moves in whole-pixel steps (`camera_move_to`, `f_00430200`, position in whole pixels, 30 ticks a second), which the user can feel as jumps. Move it by fractions between ticks, or draw it interpolated [Medium]
- Frame rate cap: capped by power: 120 a second on AC power, 60 on battery, 30 in Low Power Mode, menus at most 60 (`vsync.rs`). Still to check with `--fps` on screen that a ProMotion display reaches 120 on AC and drops to 60 when unplugged, that 30 is held in Low Power Mode, that the game's speed does not depend on the frame rate, and whether to offer an option to change the cap (60, 120, off) [Medium]
- Check on screen that the weapon skills, stats and level-up popups slide smoothly at 60 and 120 frames a second, opened, closed and switched between heroes, and tune the slide's length and curve (`popup_slide.rs`, 22 updates, `cubic-bezier(0.2, 0, 0, 1)`) [Medium]
- Check on screen that the selection brackets stay on the walking hero at 60 and 120 frames a second, in locations and battles, and with widescreen (`selection_brackets.rs`; against `--tick-brackets`) [Medium]
- Check on screen in a wide window that walking into a battle keeps the spinner up from the squeeze into the loading screen, with no black frame between them (`widescreen.rs`, `before_loading`; seen so far only in `--save-screens` pictures of background runs) [Medium]

## Interface

- Add camera panning with two fingers on the trackpad [Medium]
- Allow panning all scroll panels with two-finger trackpad motion [Medium]
- On clicking a monster, also show its potential attack range, not only its possible movement [Medium]
- Check on screen the item list (`item_list.rs`) out of battle (the backpack button and the give button there: ammo and armour hidden, then listed), for a weapon whose hero has no stack of its ammo (the cell shows 0), and with Hutchens owning a weapon he can't use (listed with the "can't use" mark) [Low]
- Check the heal button (`walk_heal.rs`) with medical kits in the bag (a hero 80 down with two tapes keeps the kit), with MacFadden in the party (each heal is hers: a bandage should give 41), with a full late-game bag and many badly hurt heroes (no stutter when the tooltip first shows; the log says when the plan's search was cut short) and in another GOG release (its face is taken from fixed places in game_box.spr) [Low]
- Check on screen the item order (`item_order.rs`) in the battle panel's item list and the inventory's three tabs with a full late-game bag (strikes, throwables, melee weapons, vests, healing items), and after a drop and a give [Low]
- Show the weapon badges (damage and level, `item_badges.rs`) in the chest screen's item rows too (`f_00456c60` draws each picture with `fit_sprite_in_rect` in a rectangle on its stack; the hook needs that screen's rectangles) [Low]
- Check on screen that a click while aiming that would hit no enemy (empty ground or only the party) does nothing but the refusal sound (`empty_attack.rs`), that a blast reaching an enemy and a hero still goes off, and that the Time Bomb, Decoy (refused on a taken tile) and Napalm Launcher, a barrel and an air strike still work [Medium]
- Check on screen the unit cards, attack preview and attack cards (`unit_cards.rs`, `attack_preview.rs`, `attack_cards.rs`) with several enemies in one blast (their layout, and that every one keeps its card while the attack plays), a missed attack (the cards should still stay until it ends), the lost health's shrink with several targets and with two strikes (Garcia, the Squeaker), an enemy that moves after its attack (its target's card should go a second after the attack, not at the move's end), in widescreen, the health bar's pulsing part in Metal and the Software Renderer, with an air strike (compare its 100% efficiency range with real hits), with a weapon that can miss, an enemy whose armour class is known, an immune enemy and a hit from behind, and compare the shown range with the damage numbers of a few hits [Medium]
- Add tooltips to UI elements, many of which don't explain what they do (to evaluate further) [Medium]
- Show a short on-screen note ("Interface hidden: press Space") while the panel is hidden: Space flips the "panel shown" byte 0x5247d0 in `game_keys_update` (`f_0045a870`) with no message, and the HUD looked lost after accidental presses; `hud_restore.rs` already restores it at battles, cutscenes and location changes [Low]
- Move the quick save toast's texts ("quick save" and the others, `quick_save.rs`, English only) into `texts.txt` with all six languages [Low]
- Check our German, Spanish, French and Russian lines of `texts.txt` against those releases (only English and Polish have been compared with their release's own texts): their style next to the game's own status labels (string.tab 526-530), and that the Russian release's fonts draw Windows-1251 Cyrillic [Low]
- Show a hero hidden behind an enemy's body (e.g. behind the Puppet, whose back is its only weak side) as a see-through outline drawn over the enemy, in every battle; off with an `--original-…` switch [Medium]

## Gameplay

- Add two active weapon slots that can be switched between quickly [Medium]
- Check in a playthrough that the museum observatory's chest holds darts for a party carrying the port chief's Stun Gun, and the Stun Gun for one without (`stun_guns.rs`; `RUNTIME.md`, "The observatory's Stun Gun") [Low]
- Check on screen, in several battles, that enemies close in and attack with the new planning (`enemy_ai.rs`): no enemy backs away or waits out of reach while it could come closer, the ones in a passage queue up behind each other, and the safety they still keep looks sensible; tune its margins [Medium]
- Check on screen, in a few battles, that the enemies' extra health (`enemy_health.rs`) shows in their unit cards and health bars, that the allies keep theirs (Hutchens joins with 100, the Singing Mutant and the wounded Lamare are not scaled), and tune the default 1.3 against how long fights take (the rounding up to tens adds most to the weakest: 25 becomes 40); in `03__museum_monitor`, that the terminal's 150 stands the battle with some margin [Medium]
- Check on screen that the shorter enemy-turn pauses (`enemy_turn.rs`) still let the player follow each enemy (the "Enemy Turn" text, the target shown before an attack, the damage after it) and tune the default share (33%); see whether the heroes' own attacks have pauses worth the same [Medium]
- Check on screen that the faster turning in battles (`turn_speed.rs`) looks natural with the models' turning animations, and tune the default 150% [Low]
- Check on screen, in several battles, the enemies' simultaneous moves (`enemy_moves.rs`): walks that play together never meet (and side-by-side or corner-cutting walks do not wait for each other), no enemy is hit where it has not walked to yet, attacks come one at a time with their target shown, a counter-attack starts with everyone standing still, reinforcements walk in together; then make the camera show the group of moving enemies (zoom out to enclose them) [Medium]
- Narrow the kill estimate that makes an enemy's attack hold the turn (`enemy_moves.rs`: armour and defending left out), so turns against weakened heroes stay simultaneous; it is now the most common hold [Low]
- Add a counter-attack to a test run: an armed hero and a successful roll (`enemy_moves.rs` gives back the roll made at the commit; `RUNTIME.md`, "Simultaneous enemy moves") [Low]
- Lured enemies should close in on the Decoy even when no way reaches it (`RUNTIME.md`, "The Decoy stops attacks"): the score's pull is the walking distance to the nearest Distractor, and with no way every square counts 100, so the pull vanishes and they wander. Measure it as `enemy_ai.rs` measures a hero with no way (through the units, else straight plus a margin) [Medium]
- Lured enemies should show a "Distracted" status from the moment the Decoy is placed until they stop following it (resistant ones never; Polish could be "Zwabiony", after the Decoy's "Wabik"), in the unit cards with the other state icons and in `texts.txt` [Medium]
- The Decoy should vanish once it stops working, when no enemy in play still follows it (all reached it or resist it) [Medium]
- Check on screen that a Decoy floats "Osłona przed wabikami" (`string.tab` 803) over the first resistant enemy of a kind at its turn, as the resisted states do, and the card then shows its icon (`RUNTIME.md`, "The Decoy stops attacks"); the game shows each immunity once, when it is first found, and the Polish lines say "Osłona przed …", not "Odporność na …". Fix the game's typo in 807 ("Odłona przed środkami trującymi") in `texts.txt` [Low]
- Tranquilized human enemies should play the kneel animation, as when they defend [Low]
- Invisible enemies should be introduced earlier in the game [Low]

## Balance

- Playtest the enemy damage table (`enemy_damage.txt`, `--enemy-damage FILE` to try values) and tune it: mainly the museum chopper battle (9 Pain Gods at 20), Garcia's two slashes at 25 against the port's light armour, the city crossing (7 Specnaz at 25), the Lamare battle that leads into the last one without healing (Nato at 28) and the boss raises [Medium]
- Playtest weapon levels past 10 (`weapon_levels.rs`): whether a main weapon reaches 11-15 by the game's end at 5-7 hits a level and whether 5% of the weapon's damage a level is felt [Low]
- Rebalance weapon armor penetration: many weapons have similar values. Low-caliber weapons should still do good damage to lightly armored enemies, and large calibers should be saved for armored ones [Medium]
- Redesign stat distribution: players dump every point into Luck, because it is unclear what each stat does and why there is a choice. Make each stat's effect clear and give the choice a real trade-off [Medium]
- The flammable status effect should last longer than one player turn [Medium]
- Items that make enemies flammable (e.g. vodka) do almost nothing: the status should clearly raise fire damage, also on enemies already weak to fire, and on flame-resistant enemies (where it now has no effect) it could remove or reduce the resistance instead of being cancelled by it [Medium]
- Soften the Puppet's front (`04__city_passing`): its own hit function passes on a tenth of the damage (at least 4) unless the attacker is behind it (`RUNTIME.md`, "Attacks: hit chance and damage"), so most hits feel like none, and fighting from behind hides the hero behind its body. Let the front and sides take e.g. half and keep the back as the weak spot (a hook on `f_004e1bb0`, off with an `--original-…` switch) [Medium]

## Settings

- Check that every option the game offers is kept between runs (`Saves/Registry.reg`) (from the Phase 4 roadmap) [Low]
- Change `Saves/Registry.reg` into a readable config file (INI, JSON or similar) [Medium]
- Offer the enemies' planning (aggressive by default, `enemy_ai.rs`; the original with `--original-enemy-ai`) in a settings screen; it is a start-up switch now [Low]
- Offer the enemies' and bosses' health scales (`enemy_health.rs`, `--enemy-health`, `--boss-health`) in a settings screen [Low]
- Remember the music's Cmd+M off/on state between runs (`audio.rs`), and show a toast when it changes [Low]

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
