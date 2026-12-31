# Datamining: the game's content, from its files

Everything we have found in the game's data files: locations, combat encounters, monsters and their attacks, characters, dialogues, weapons, ammo and items. **Cut content is marked `**cut**`** (or "unused", "never runs") and summarised first. Every table comes from `Tools/Analysis/Scripts/GameContent.py`, run by `RunReports.sh`, which checks the counts here (`ok`/`DIFF`); its log is `Tools/Analysis/Output/Logs/GameContent.txt`.

Names in quotes are the installed (Polish) release's names from `lang.dat`'s `string.tab`; the English in brackets is our translation (the `ENGLISH` table in the script). Names already in English in `string.tab` (most monsters and attacks) are shown as they are.

## How the game's content is stored

- **Scripts, not code:** the exe names no item, weapon or monster (except three fighters below). Each location's `dat/<location>/other.dat` and `common/other.dat` hold script files as text (an archive: a 32-byte header with the file count, then 128 bytes per file: offset, size, time, name); `common/lang.dat` holds the texts (`string.tab`: names by id; `items.inf`: item descriptions; `*.dlg`: dialogues). `Tools/Analysis/Scripts/ShowScript.py LOCATION [PATTERN] [--names]` prints a location's script files; `ShowStrings.py [--file NAME | --all] [PATTERN]` prints lang.dat's texts in UTF-8.
- **Typos in the Polish texts** (certain ones; the other releases not read), all corrected by the port (`text_localization.txt`): string.tab 568 and 807 "Odłona" (Osłona), 554 "Srodki" (Środki), 117 "Shoggoh" (Shoggoth); items.inf, the Missile (1040): "armaggedon" (armagedon); the dialogues: "stad" (stąd, `03__museum_chopper2`), "Popołudniu" (Po południu, `05__lab_rightlowercorner`), "z nikąd" (znikąd, `city-macfadden_deathb`), "Nie łatwo" (Niełatwo, `port_meet_bt`), "Właściwe" (Właściwie, `sewers-macfaddena`), "Tragntine" (`lab-enter`) and "Trangtine" (`port_bodyfound`, `port_deska`) for Trantigne, "Dobrosky" (`lab-lamare_dying`), "Jospeh" (`04__city_mfd`). Left as they are: "Rosyjskiej" capitalised (`lab-the_end`) and the credits' "Poznanski" (perhaps Poznański).
- **Templates** are in `common/other.dat` under `classes\`: `cw_*.s` weapons, `ca_*.s` ammo, `ci_*.s` other items, `ft_*.ss` fighters (each includes an `act_*.ss` with its name id and model), `wp_*.ss` fighters' attacks. A template's `nameID` is its name in `string.tab`.
- **Animations** are in `common/other.dat` under `gfx_3d\\` as `<mesh>.ani` (binary): the count, then per animation its name (length-prefixed), first and last frame, a speed (float) and its sounds, each a name, the frame it plays at and a volume byte (100). The actor templates name the animations (`RegisterAnimation`); attacks play a frame a tick.
- **Captions** are pictures, not text: `common/sprite.dat`'s `intro.spr` holds one 640×40 strip for each (Polish release: frame 0 "gdzieś w Rosji, 25 września 2008" under the opening cinematic, drawn by the video player; frame 1 "gdzieś w Polsce, 14 sierpnia 2009", shown by `Signature(1)` in `01_port.lev`, the only script that shows one; `SIGNATURE_OFF` in a scriptlet ends it).
- **Textures** are 3Dfx Glide `.3df` files in `common/other.dat` under `gfx_3d\textures\`: four text lines (`3df v1.1`, the format, `lod range: SMALL LARGE`, `aspect ratio: W H`), then for `p8` a palette of 256 four-byte entries (0, R, G, B) and the mipmaps' indices, largest first (LARGE wide). `yiq` has instead a table of 40 big-endian shorts (16 Y, then 4 × 3 for I and 4 × 3 for Q, as R, G, B) and a byte a pixel: 4 bits Y, 2 bits I, 2 bits Q, their three entries added and clamped (`every_picture.rs`). The main menu's logo is `gorky.3df` (256 × 128, black keyed out, drawn 400 × 132) over its glow `gorky-light.3df` (128 × 64, added);
- **JPEGs** in the sprite packs (`background\<name>.jpg` and small pictures): 71, all baseline; 47 backgrounds 4:2:0 at about IJG quality 90, 12 backgrounds 1×1 nearly lossless, 12 pictures 112 wide (4:2:0, luma DC step 12). `JpegBackgrounds.py`.
- **Items** are made by `Weapon_New("instance", "cw_x.s"[, "Owner"])` and `Item_New(..., count)`: chests (`ci_box.s`) in `post_init_box`, heroes' starting gear in their `.hro`; or a location holds a file that includes a template (the engine creates every script file of a location's `other.dat`).
- **Locations** are folders `NN_name` (exploration) and `NN__name` (battles). A battle's `.ftr` files (and a `.hro` for a fighting character) include an `ft_*.ss`; its `.wpn` files include a `wp_*.ss` and set `Owner` to their fighter.
- **Ways between locations** are in the scripts. A door is an `.are` file with an `areaName` and a `LevelSwitch()` that calls `LEVEL_Load` (or `LEVEL_LoadAB`), and then `PlaceHeroes` or `PlaceActor` with the place of arrival; else the party arrives at `capt_start`. A battle starts in the `.lev`'s `update()`, some in an `.are` or `.itm`: `if (readyF01 && HeroInArea("fight1_place"))` sets the variable to 0, so that it comes once only, and calls `LEVEL_Load`, or `StartScriptlet` or `SetAddonScriptlet` with a scriptlet of common that has `LOADLEVEL` (as a dialogue can have). A battle's `.lev` names where it leads back to (`backLevel`), which can be another location than it came from (`01__port_park` to `01_port_silos`, `04__elevator_messiah` to `05_laboratory`). The places' outlines are in the location's `.ar`, in the map's pixels.
- **Cutscenes** are scriptlets (`common`'s `scriptlets\*.scr`), started by `StartScriptlet("…")` or chained (`SetAddonScriptlet`, `ADDONSCRIPTLET`); `DOLLY("point", time, zoom)` moves the camera in a straight line until a point of the scriptlet's `.pts` file is in the screen's middle, over `time` hundredths of a second (0: a cut), zooming to `zoom` percent (100–200 at the same pace). **Dialogues** are shown whole (`DialogInit("section", "file.dlg")` then `StartDialog()` in a location script; a battle's own `<battle>.dlg`, which the exe loads as `"%s.dlg"`; the heroes' idle talk, `"idle_%s_01"`) or page by page by a scriptlet (`DIALOG_INIT`, then `DIALOG_DISPLAY(n)`; a page is a speaker's block, split again at each line `-`).
- `common/variables\*.var` are saved variable sets from the game's development; they create nothing, but they place the animated scenery: the `.ba` or `.aba` of the same name takes `pos_x` and `pos_y` from there (`Runtime/Direct3D.md`, "A location's pictures without loading it"). They also keep the ids of some cut items.

## Cut content

### Weapons never created (9 of 38)

No script creates these 9 weapon templates (`GameContent.py`, "item templates never created"). **All 9 still have their model and picture**, so they would show and work if created.

| Template | Name | Stats |
|---|---|---|
| `cw_revolver.s` | "Rewolwer" (Revolver) | damage 22–26, range 4–6, revolver ammo, one-handed: a finished weapon |
| `cw_flaregun.s` | "Rakietnica" (Flare Gun) | damage 22–24, range 4–6, flares, one-handed: a finished weapon |
| `cw_truncheon.s` | "Pałka" (Truncheon) | damage 17–20, range 1, melee |
| `cw_rock.s` | "Kamień" (Rock) | damage 8–10, range 2–4, thrown |
| `cw_hammer.s` | "Młotek" (Hammer) | only `max_damage=20`: placeholder stats |
| `cw_kduster.s` | "Kastet" (Knuckle Duster) | only `max_damage=20` |
| `cw_stilleto.s` | "Sztylet" (Stiletto) | only `max_damage=20` |
| `cw_explosives.s` | "Mat. wybuchowe" (Explosives) | only `max_damage=20`, no ammo |
| `cw_distractor.s` | "Wabik" (Decoy) | only `max_damage=20`. **Not really cut:** the same id 1031 is `cw_actracting_device.s`, created in `04_city_garage`, so this is an older copy of the Decoy |

- **Revolver and Flare Gun ammo is given, but always empty:** `ca_revolverammo.s` and `ca_flares.s` each have 7 instances, one in each hero's starting gear, with count 0 (`su_am_revolver`, `su_am_flaregun`, …): 0 rounds in all. Every hero gets an empty stack of each ammo kind (the stack chests and the give add to); these two are what is left of the two cut guns.

### Other items

- **Templates never created (3):** `ci_money.s` "Pieniądze" (Money), `ci_oil.s` "Benzyna" (Petrol; the used petrol bottle is the weapon `cw_gasoline.s`), `ci_unknown_drugs.s` "Nieznany lek" (Unknown Drug). They have a picture and no model, like most `ci_` templates (items that exist only in the inventory).
- **Names with no template at all** (only in `string.tab`, and in a development `.var`): "Granat oślepiający" (Flash Grenade, `grenade_dazzling.var`), "Granat obronny" (Defensive Grenade), "Granat paraliżujący" (Paralysing Grenade), "Granat z gazem łzaw." (Tear Gas Grenade), "Szabla" (Sabre, `sabre.var`), "Strzykawka" (Syringe, `strzykawka.var`). The full list of names no script uses is in the catalogue ("Names with no object"); some are not cut (the pontoon and barrels are scenery without a name id; 31 "Nothing").

### Monsters and attacks

- **The Shoggoth** (`ft_shogoth.ss`, "Shoggoh", model `shoggoth`, 130 HP) is never placed. Its battle, `02__sewers_shogoth`, still has its name but holds a Fang and three Hounds; its two attacks, "Shoggoth Tail Attack" and "Shoggoth Fire Attack" (ids 1015, 1016), exist only as names (no attack template).
- **`ft_nato.ss`** (Nato, 160 HP, armour 5, no model of its own): never placed; the Nato soldiers in battle are `ft_c_nato.ss` (100 HP).
- **`ft_c_hutchens.ss`** (Anna Hutchens as an enemy or computer-controlled fighter, 100 HP, no attack): never placed; she joins as a hero instead (`hutchens.hro`).
- **Attacks never given:** `wp_grandma_std.ss` ("Grandma Attack"; Grandma uses her Mad Attack) and `wp_smokeridershort.ss` ("SmokeRider Short Attack"; SmokeRider uses his Long Attack).
- **Attack names with no template:** Sphinx Short Attack (id 68; the used one is 73), Cutter Pill Long, Fang Short, RC28 Long, Hound Long, Headnail Long and Short (the used one is "Headnail Attack", 1059), Puppet Short, Incubus Short, and **"BT Gas"** (1080: BT was to attack with gas). Two more "SmokeRider" names (111, 112) beside the used 110.
- **Made by the engine, not cut:** `ft_time_bomb.ss`, `ft_time_bomb_large.ss`, `ft_distractor.ss` and `wp_timebomb_explode.s` are named in the exe: a placed time bomb or decoy becomes a fighter on the grid.

### Dialogues

Of 85 dialogues, **3 are never shown and 1 is partly shown** (21 pages never shown); every dialogue a script names exists. The lines below are our translations.

- **`03__museum_child2.dlg`** ("…and after the child mutates…"): MacFadden: "It's only a bad dream." Ovitz: "Oh no, a demon has been born on Earth!" Sullivan: "Fire! Fire!" No battle `03__museum_child2` exists to load it, and no script names it.
- **`03__museum_chopper2.dlg`** ("after fourth turn!!!"), a radio call during the helicopter battle: Sullivan: "Damn, where is that helicopter? Cover me! Now!" / "This is Sullivan. Where's that helicopter? We'll be dead any minute! Over!" HQ: "The helicopter will be there soon, sir." Sullivan: "Soon we won't be here! Get me the general! Over!" HQ: "Hold your position. The helicopter is on its way." Sullivan: "They'll kill us first! We have to pull out right now, over! Over! Is anybody there?! Hello?! Over! Damn it…" / "This is bad. I've lost contact. Blast a way out for me and let's get out of here!" / "Come on! Move!"
- **`port-sewers.dlg`** (section `bt_leaving`, 8 pages): an earlier version of BT's farewell before the sewers; the game shows `port-out bt.dlg` (10 pages, the same section name) instead. It begins: BT: "The sewers are close now. You'll find the main valve easily." / "They're probably down there…" / "I couldn't protect the others… I'm sorry, but I have to go now…"
- **`port_deska.dlg`**, partly: its scriptlet `port-deska` shows pages 0–5; pages 6–7 are never shown: Ovitz: "Well, well… what's this?" / "Ahhh!!! F***!!!"

### Cutscenes (scriptlets) never started (9)

- **`st_port-one_sphinx`, `st_port-two_sphinx`, `st_port-garcia_castle`:** intros to the port battles `01__port_bulldozer`, `01__port_heavy`, `01__port_castlegate` (the monster walks in, the camera follows, then `LOADLEVEL`); the battles are started straight from `01_port`'s script instead.
- **`port-meet_bt_g`:** a shorter version of the meeting with BT (it shows fewer of the dialogue's pages than the used `port-meet_bt`).
- **`museum-roof`, `museum-roofa`:** earlier versions of the museum roof cutscene (`museum-roofB` is used); `museum-roofa` names a section `after_first_battle` that `museum-roof.dlg` does not have.
- **`gateopen1`** (the port gate opening with dialogue; the game starts `gateopen`), **`corpses`** and **`dialog_test`** (both name `port.dlg`, which does not exist): development leftovers.

### Locations and encounters

Every location (23) and every battle (44) is loaded by some script that runs; none is cut.

### The developer console

A console left in the exe, closed in normal play (read from the decompiled code and opened in the port):
- **Opened** by `console_keys_update` (`f_00417d20`, from `screen_update` `f_00406040` every tick), only while the debug flag 0x54c466 is set (the command-line switch `anch760722`, as for the developer keys): game key 0x0b (**F11**, scan code 0x57) or 0x60 (**the ` ~ key**, scan code 0x29) opens and closes it (this + 0x76dc). While it is open the screen's own update does not run.
- **Drawn** by `console_lines_draw` (`f_00417f40`): text lines at the top left over every screen. Typed keys, Enter runs the line (`console_execute_line` `f_004179e0`), Backspace, Tab completes, page up/down scroll, up/down recall earlier lines.
- **Commands** (`console_command_register` `f_00418ca0`, run by `console_run_command` `f_004177f0`), among them `heal`, `level`, `LogicRateF`, `gamma`, `vid_mode`, `vid_describemodes`, `mvol`, `svol`, `GUI_Lang`, `shadow_intensity`, `setAmbient`, `setDirectional`, `Dialog_SetBlending`, `invalltex`, `showVals`, `list`, `help`, `index`.
  - `heal` (`console_heal` `f_00410920`): the active hero's health back to full. No command gives items, experience or levels, or makes monsters (the game's scripts can: `Item_New`, `Weapon_New`, but the console does not run script commands).
  - `level NAME` (`console_level` `f_00405c30`): starts a new game (`new_game_start` `f_00411800`: the game's state reset, the GameStart script, the start location), then goes to NAME, a folder of `dat/` (a location such as `03_museum`, or a battle such as `01__port_bulldozer`, the default with no name). The party is the new game's; the target's scripts may expect story progress that is not there. Seen in the port: `level 03_museum` (`Runtime/Testing.md`, "The developer console").
- **Variables** (`console_variable_register` `f_00418120`, read or set by `console_run_variable` `f_00417750`): hundreds of tuning values (menu flare and lens, effect timings and sizes, zoom speeds, `show_bounding_boxes`, `disable_shadows`, `fps`, the balance values `cfcHpGain`, `cfcHpLoss`, `cfcSkillGain`, `cfcExpGain`, ...). The first registration loads their values from `adjust.dat` or, failing that, the encrypted `adjust.kdt` (records of a 32-bit length and that many bytes, each byte XORed with its index × 0x65 + the record's length × 0x1f; a record is a line such as `float attack_ion_start_level = 465.000000;`); the game ships `adjust.kdt`, and `Tools/Analysis/Scripts/ReadAdjust.py [PATTERN]` prints its values.
  - `fps` (0x592794): the game's own frame counter, at the top left of a location (`fps_counter_draw` `f_0040fee0`: "%dfps, tm: %.1f MB (%d) %d, %d,  snd:%d", and a count at x 400). In the port our command `fps` (a timing overlay) hides it; `fps game` reaches it (`Runtime/FramePacing.md`, "The fps overlay").
- **In the port** it opens by default without the switch (`console.rs`; `Runtime/Testing.md`, "The developer console"); `GetCommandLineA` (`kernel32.rs`) still answers `gorky17.exe`, so the rest of the developer mode stays off.

## Catalogue

Generated: the output of `GameContent.py` from "Locations" on (regenerate with `python3 -I Tools/Analysis/Scripts/GameContent.py` and replace everything below this line).

### Locations

| Location | Entered from | Battles started here | Chests | Items made | Characters (.hro) |
|---|---|---|---|---|---|
| `01_port` | `01_port_castle` (LevelSwitch), `01_port_chief` (LevelSwitch), `01_port_citadel` (LevelSwitch), `01_port_store` (LevelSwitch), `01_port_tunnel` (LevelSwitch), `01_port_worker` (LevelSwitch), scriptlet `01_port_wybuch` | 8 | 4 | 40 | bt |
| `01_port_castle` | `01_port` (LevelSwitch) | 0 | 1 | 10 | - |
| `01_port_chief` | `01_port` (LevelSwitch) | 0 | 0 | 9 | - |
| `01_port_citadel` | `01_port` (LevelSwitch) | 0 | 1 | 13 | - |
| `01_port_silos` | `01__port_park` (init) | 0 | 1 | 7 | - |
| `01_port_store` | `01_port` (LevelSwitch) | 0 | 1 | 13 | - |
| `01_port_tunnel` | `01_port` (LevelSwitch), scriptlet `01_port_wybuch` | 0 | 1 | 8 | - |
| `01_port_worker` | `01_port` (LevelSwitch) | 0 | 0 | 0 | - |
| `02_serwers` | `01_port_silos` (LevelSwitch) | 1 | 2 | 34 | macfadden |
| `03_museum` | `03_museum_forgotten` (LevelSwitch), `04_city` (LevelSwitch) | 4 | 3 | 24 | - |
| `03_museum_forgotten` | `02_serwers` (LevelSwitch), `03_museum` (LevelSwitch) | 3 | 3 | 27 | - |
| `03_museum_observator` | `03_museum_oldship` (LevelSwitch) | 3 | 4 | 46 | slavsky |
| `03_museum_oldship` | `03_museum_observator` (LevelSwitch), `03_museum` (LevelSwitch) | 2 | 2 | 22 | girl |
| `04_city` | `03_museum` (LevelSwitch), `04_city_entrance` (LevelSwitch), `04_city_entrance` (dach), `04_city_factory` (LevelSwitch), `04_city_garage` (LevelSwitch), `04_city_shop` (LevelSwitch), `04_city_tenement` (LevelSwitch) | 7 | 6 | 61 | kozov |
| `04_city_elevator` | `04_city_entrance` (piwnica) | 0 | 1 | 12 | - |
| `04_city_entrance` | `04_city` (LevelSwitch) | 1 | 0 | 0 | - |
| `04_city_factory` | `04_city` (LevelSwitch) | 0 | 0 | 2 | - |
| `04_city_garage` | `04_city` (LevelSwitch) | 0 | 1 | 8 | - |
| `04_city_shop` | `04_city` (LevelSwitch) | 0 | 1 | 13 | - |
| `04_city_tenement` | `04_city` (LevelSwitch) | 0 | 1 | 4 | - |
| `05_laboratory` | `04__elevator_messiah` (init), `04_city_elevator` (LevelSwitch), `04_city_garage` (LevelSwitch), `05_laboratory_duty` (LevelSwitch), `05_laboratory_reactor` (LevelSwitch), scriptlet `05l_ciuchcia` | 4 | 5 | 48 | - |
| `05_laboratory_duty` | `05_laboratory` (LevelSwitch) | 0 | 0 | 0 | - |
| `05_laboratory_reactor` | `05_laboratory` (LevelSwitch) | 0 | 0 | 0 | - |

### Combat encounters

| Battle | Enemies | Count | Started from (function) | Status |
|---|---|---|---|---|
| `01__port_barge` | Garcia ×2, Śpiewający mutant (Singing Mutant) | 3 | `01_port` (update) | used |
| `01__port_bulldozer` | Sfinks (Sphinx) | 1 | `01_port` (update); scriptlet `st_port-one_sphinx` (never runs) | used |
| `01__port_bulldozer2` | Cutter Pill, Fang, Sfinks (Sphinx) | 3 | scriptlet `port-deska` | used |
| `01__port_castlegate` | Garcia ×3, Sfinks (Sphinx) | 4 | `01_port` (update); scriptlet `st_port-garcia_castle` (never runs) | used |
| `01__port_citadel` | Grandma, Grandma Child ×3 | 4 | `01_port` (update) | used |
| `01__port_courtyard` | SmokeRider | 1 | `01_port` (update) | used |
| `01__port_heavy` | Sfinks (Sphinx) ×2 | 2 | `01_port` (update); scriptlet `st_port-two_sphinx` (never runs) | used |
| `01__port_park` | Garcia ×2, Hornet ×4 | 6 | scriptlet `port-out bt` | used |
| `01__port_silos` | Cutter Pill ×2, Hound ×3, RC28 ×2 | 7 | scriptlet `port-silos_hounds` | used |
| `01__port_store` | Judge, Judge Child ×4 | 5 | `01_port` (update) | used |
| `01__port_trabant` | Cutter Pill, Garcia ×2, Sfinks (Sphinx) ×2 | 5 | scriptlet `port-meet_bt_g` (never runs); scriptlet `port-meet_bt` | used |
| `01__port_truck` | Garcia ×3, RC28 ×2, Sfinks (Sphinx) | 6 | `01_port` (update) | used |
| `02__sewers_shogoth` | Fang, Hound ×3 | 4 | `02_serwers` (update) | used |
| `03__museum_child` | Dziewczynka (Little Girl), Jet Elmer ×2 | 3 | scriptlet `museum-meet_child` | used |
| `03__museum_chopper` | Pain God ×9 | 9 | `03_museum_observator` (update) | used |
| `03__museum_corner` | Cutter Pill, Jet Elmer, Meduza (Medusa) | 3 | `03_museum` (update); scriptlet `museum-slavsky_out` | used |
| `03__museum_fatman` | Fatman, Hound ×3 | 4 | `03_museum_forgotten` (BattleFatman) | used |
| `03__museum_guard` | Guard, Lucy ×2 | 3 | `03_museum` (Guard) | used |
| `03__museum_lumber` | Cutter Pill ×2, Jet Elmer ×2 | 4 | `03_museum_forgotten` (update) | used |
| `03__museum_medusa'sdeath` | Lilith, Meduza (Medusa), Pain God ×2 | 4 | scriptlet `museum-medusa_crazy` | used |
| `03__museum_monitor` | Fang, Garcia ×3, Headnail ×2, Hound, Jet Elmer | 8 | `03_museum` (ExitEnable); scriptlet `03m_dooropen` | used |
| `03__museum_monuments` | Sfinks (Sphinx) ×4, Siner ×3 | 7 | `03_museum_forgotten` (update) | used |
| `03__museum_orangecard` | Headnail ×2, Lilith ×3 | 5 | `03_museum_oldship` (walka) | used |
| `03__museum_osdn` | Fang, Headnail, Hound, Jet Elmer, RC28, Siner ×2 | 7 | `03_museum_oldship` (update) | used |
| `03__museum_redcard` | Headnail ×2, Jet Elmer, Pain God ×2 | 5 | `03_museum_observator` (walka) | used |
| `03__museum_stairs` | Garcia, Headnail, Hound ×3, Jet Elmer, Sfinks (Sphinx) ×2 | 8 | `03_museum` (update) | used |
| `03__museum_stinger` | Stinger | 1 | `03_museum_observator` (update) | used |
| `04__city_backofvideoshop` | Cripple | 1 | `04_city` (update) | used |
| `04__city_crossing` | Kozov, Specnaz ×7 | 8 | scriptlet `city-kozov` | used |
| `04__city_factoryentrance` | Jet Elmer ×3, Squeaker ×3 | 6 | `04_city` (update) | used |
| `04__city_highway` | Lucy ×2, Reverend Insect ×2 | 4 | `04_city` (update) | used |
| `04__city_hotelentrance` | Needle ×3, Reverend Insect, Squeaker ×2 | 6 | `04_city` (LevelSwitch) | used |
| `04__city_hotelroof` | Pain God, Reverend Insect | 2 | `04_city_entrance` (dach) | used |
| `04__city_mfd` | Garcia ×2, Invisible | 3 | scriptlet `city-macfadden_death_a` | used |
| `04__city_passing` | Puppet | 1 | `04_city` (update) | used |
| `04__city_streentotenenment` | Garcia ×2, Needle ×2, Reverend Insect, Squeaker | 6 | `04_city` (update) | used |
| `04__city_trapatthetruck` | Needle ×4, Sister of Mercy | 5 | `04_city` (update) | used |
| `04__elevator_messiah` | Messiah | 1 | scriptlet `city-leaving_city_hutchens`; scriptlet `city-leaving_city_medusa`; scriptlet `city-leaving_city_slavsky` | used |
| `05__lab_generatorentrance` | Invisible ×5 | 5 | `05_laboratory` (update) | used |
| `05__lab_group3` | Nato ×5 | 5 | `05_laboratory` (update); scriptlet `lab-nato_group3` | used |
| `05__lab_incubus` | Incubus ×2, Reverend Insect ×2 | 4 | `05_laboratory` (update) | used |
| `05__lab_lamare` | Lamare, Nato ×3 | 4 | scriptlet `lab-meet_lamare` | used |
| `05__lab_rightlowercorner` | Harvester ×2, Sister of Mercy ×2 | 4 | `05_laboratory` (update) | used |
| `05__lab_thelastbattle` | Lamare, Zmutowany Dobrovsky (Mutated Dobrovsky) | 2 | scriptlet `lab-lamare_dying` | used |

Boss fights (their `.lev` sets `bossmonsterLevel = 1`; the game plays boss music for them): `01__port_citadel`, `01__port_courtyard`, `01__port_store`, `03__museum_fatman`, `03__museum_guard`, `03__museum_stinger`, `04__city_backofvideoshop`, `04__city_passing`, `04__elevator_messiah`, `05__lab_incubus`

### Monsters and enemies

| Template | Name | Model | HP | Level | Armor | Moves | Attacks | Placed (in battles) | Status |
|---|---|---|---|---|---|---|---|---|---|
| `ft_c_hutchens.ss` | Anna Hutchens | hutchens | 100 | 1 | 1 | 4 | - | 0 in 0 | **cut** |
| `ft_c_kozov.ss` | Kozov | Kozov | 100 | 1 | 1 | 3 | Pistolet | 1 in 1 | placed |
| `ft_c_lamare.ss` | Lamare | lamar | 100 | 1 | 1 | 3 | Pistolet | 2 in 2 | placed |
| `ft_c_nato.ss` | Nato | nato | 100 | 1 | 1 | 3 | Karabin, Miotacz energii | 8 in 2 | placed |
| `ft_c_specnaz.ss` | Specnaz | specnaz | 60 | 1 | 1 | 3 | Karabin | 7 in 1 | placed |
| `ft_child.ss` | Dziewczynka (Little Girl) | girl | 75 | 1 | 1 | 3 | Lilith Attack | 1 in 1 | placed |
| `ft_cripple.ss` | Cripple | cripple | 400 | 1 | 1 | 4 | Cripple Attack | 1 in 1 | placed |
| `ft_cutterpill.ss` | Cutter Pill | @#cutter_pill | 50 | 1 | 1 | 3 | Cutter Pill Short Attack | 7 in 5 | placed |
| `ft_distractor.ss` | Wabik (Decoy) | - | 1000 | - | - | - | - | 0 in 0 | made by the engine |
| `ft_fang.ss` | Fang | fang | 70 | 1 | 2 | 2 | Fang Long Attack | 4 in 4 | placed |
| `ft_fatman.ss` | Fatman | fatman | 250 | 1 | 2 | 3 | Fatman Long Attack, Fatman Short Attack | 1 in 1 | placed |
| `ft_garcia.ss` | Garcia | garcia | 60 | 1 | 1 | 3 | Garcia Long Attack, Garcia Short Attack | 20 in 9 | placed |
| `ft_grandma.ss` | Grandma | grandma | 200 | 1 | 1 | 3 | Grandma Mad Attack | 1 in 1 | placed |
| `ft_grandma_child.ss` | Grandma Child | wnuczek | 25 | 1 | 0 | 3 | Grandma Child Attack | 3 in 1 | placed |
| `ft_guard.ss` | Guard | guard | 350 | 1 | 2 | 3 | Guard Attack 1, Guard Attack 2, Guard Attack 3 | 1 in 1 | placed |
| `ft_harvester.ss` | Harvester | harvester | 100 | 1 | 2 | 3 | Harvester Attack | 2 in 1 | placed |
| `ft_headnail.ss` | Headnail | headnail | 50 | 1 | 1 | 3 | Headnail Attack | 8 in 5 | placed |
| `ft_hornet.ss` | Hornet | hornet | 50 | 1 | 1 | 3 | Hornet Attack | 4 in 1 | placed |
| `ft_hound.ss` | Hound | hound | 40 | 1 | 0 | 3 | Hound Short Attack | 14 in 6 | placed |
| `ft_incubus.ss` | Incubus | incubus | 150 | 1 | 2 | 3 | Incubus Long Attack | 2 in 1 | placed |
| `ft_invisible.ss` | Invisible | invisible | 40 | 1 | 1 | 3 | Invisible Attack | 6 in 2 | placed |
| `ft_jetelmer.ss` | Jet Elmer | jet_elmer | 100 | 1 | 1 | 3 | JetElmer Long Attack, JetElmer Short Attack | 12 in 8 | placed |
| `ft_judge.ss` | Judge | @#judge2 | 200 | 1 | 1 | 3 | Judge Short Attack | 1 in 1 | placed |
| `ft_judge_child.ss` | Judge Child | @#judgeBslave | 20 | 1 | 0 | 3 | Judge Child Short Attack | 4 in 1 | placed |
| `ft_lilith.ss` | Lilith | lilith | 75 | 1 | 1 | 3 | Lilith Attack | 4 in 2 | placed |
| `ft_lucy.ss` | Lucy | lucy | 100 | 1 | 1 | 3 | Lucy Distant Attack, Lucy Short Attack | 4 in 2 | placed |
| `ft_medusa.ss` | Meduza (Medusa) | medusa | 120 | 1 | 1 | 3 | Meduza (Daleki Atak), Meduza (Krótki Atak) | 2 in 2 | placed |
| `ft_messiah.ss` | Messiah | mess2 | 170 | 1 | 1 | 3 | Messiah Long Attack, Messiah Short Attack | 1 in 1 | placed |
| `ft_msm.ss` | Śpiewający mutant (Singing Mutant) | Madsingingmutant | 90 | 1 | 0 | 3 | - | 1 in 1 | placed |
| `ft_nato.ss` | Nato | - | 160 | 1 | 5 | 3 | - | 0 in 0 | **cut** |
| `ft_needle.ss` | Needle | needle | 70 | 1 | 1 | 3 | Needle Attack | 9 in 3 | placed |
| `ft_paingod.ss` | Pain God | paingod | 50 | 1 | 0 | 3 | Paingod Attack | 14 in 4 | placed |
| `ft_puppet.ss` | Puppet | puppet | 450 | 1 | 2 | 3 | Puppet Long Attack | 1 in 1 | placed |
| `ft_rc28.ss` | RC28 | rc28 | 75 | 1 | 0 | 3 | RC28 Short Attack | 5 in 3 | placed |
| `ft_reverendinsect.ss` | Reverend Insect | revered_insect | 80 | 1 | 2 | 3 | Reverend Insect Attack | 7 in 5 | placed |
| `ft_schizo.ss` | Zmutowany Dobrovsky (Mutated Dobrovsky) | shizofamily | 500 | 1 | 2 | 3 | Schizo Attack 1 Tranq, Schizo Attack 2 Gas, Schizo Attack 3 Rifle | 1 in 1 | placed |
| `ft_shogoth.ss` | Shoggoh (Shoggoth) | shoggoth | 130 | 1 | 0 | 3 | - | 0 in 0 | **cut** |
| `ft_siner.ss` | Siner | sinner3 | 70 | 1 | 0 | 3 | Siner Short Attack | 5 in 2 | placed |
| `ft_sisterofmercy.ss` | Sister of Mercy | sister | 100 | 1 | 2 | 3 | Sister of Mercy Attack | 3 in 2 | placed |
| `ft_smokerider.ss` | SmokeRider | smokerider | 300 | 1 | 1 | 3 | SmokeRider Long Attack | 1 in 1 | placed |
| `ft_sphinx.ss` | Sfinks (Sphinx) | sfinks | 40 | 1 | 0 | 3 | Sfinx Short Attack | 14 in 8 | placed |
| `ft_squeaker.ss` | Squeaker | squeaker | 110 | 1 | 2 | 3 | Squeaker Attack | 6 in 3 | placed |
| `ft_stinger.ss` | Stinger | stinger | 400 | 1 | 1 | 3 | Stinger Long Attack, Stinger Short Attack | 1 in 1 | placed |
| `ft_time_bomb.ss` | Bomba zegarowa (Time Bomb) | - | 1000 | - | - | - | - | 0 in 0 | made by the engine |
| `ft_time_bomb_large.ss` | Bomba zegarowa (Time Bomb) | - | 1000 | - | - | - | - | 0 in 0 | made by the engine |

### Monster attacks

Min dmg is None (not set) in every used template: an attack's damage is its Max dmg, and its reach, area and state come from its class in the exe (`Runtime/EnemyAI.md`, "Enemy attack damage"). The port changes some of them (`enemy_damage.txt`).

**Reach** (the reach pattern each weapon class's constructor writes, `Item::reach_step`; `Source/Verify/Measure/ListEnemyReach.sh` dumps it in every battle of the table below). Range distance is the larger of the x and y steps; every enemy attack hits at 100% across its whole reach, except where noted:

| Reach | Enemy attacks (boss fights in italics) |
|---|---|
| 11 | *Grandma* |
| 7 | *SmokeRider*, *Cripple* |
| 6 | Specnaz and Nato rifles, Kozov's and Lamare's pistols, Jet Elmer Long Attack, Garcia Long Attack (only below half health); *Incubus*, *Fatman Long Attack*, *Stinger* (its 5-damage attack), *Puppet* (20% nearer than 6) |
| 5 | Fang, Lucy Distant Attack (100% to 4, 50% at 5) |
| 4 | Sister of Mercy, *Guard Attack 3* (from 2), the Mutated Dobrovsky of the last battle (three attacks) |
| 1–3 | the rest: most monsters 2, Hound, Lilith, Pain God, Invisible, Medusa, Lucy Short Attack, Nato captain's Energy Thrower and the Judge's and Grandma's children 1, *Stinger*'s other attack 3 |

The heroes' guns are the other way round: the starting rifles and pistols reach 6 but hit at 100% only to 3, then 75%, 50% and 25%; bayonets, matches and Medusa's two attacks reach 1. The port gives the soldiers' guns the heroes' drop (`Runtime/Attacks.md`, "Port, the soldiers' guns").

| Template | Name | Min dmg | Max dmg | Range | Max range | Given | Status |
|---|---|---|---|---|---|---|---|
| `wp_barrel_explode.ss` | Barrel Explosion | None | 40 | None | None | 22 | used |
| `wp_c_kozov.ss` | Pistolet (Pistol) | None | 30 | None | None | 1 | used |
| `wp_c_lamare.ss` | Pistolet (Pistol) | None | 30 | None | None | 1 | used |
| `wp_c_nato.ss` | Karabin (Rifle) | None | 25 | None | None | 7 | used |
| `wp_c_nato_cpt.ss` | Miotacz energii (Energy Thrower) | None | 70 | None | None | 1 | used |
| `wp_c_specnaz.ss` | Karabin (Rifle) | None | 20 | None | None | 7 | used |
| `wp_cripple.ss` | Cripple Attack | None | 35 | None | None | 1 | used |
| `wp_cutterpillshort.ss` | Cutter Pill Short Attack | None | 25 | None | None | 7 | used |
| `wp_fanglong.ss` | Fang Long Attack | None | 35 | None | None | 4 | used |
| `wp_fatmanlong.ss` | Fatman Long Attack | None | 40 | None | None | 1 | used |
| `wp_fatmanshort.ss` | Fatman Short Attack | None | 20 | None | None | 1 | used |
| `wp_garcialong.ss` | Garcia Long Attack | None | 30 | None | None | 20 | used |
| `wp_garciashort.ss` | Garcia Short Attack | None | 15 | None | None | 20 | used |
| `wp_grandma_child.ss` | Grandma Child Attack | None | 15 | None | None | 3 | used |
| `wp_grandma_mad.ss` | Grandma Mad Attack | None | 40 | None | None | 1 | used |
| `wp_grandma_std.ss` | Grandma Attack | 16 | 22 | 4 | 6 | 0 | **cut** |
| `wp_guard1.ss` | Guard Attack 1 | None | 20 | None | None | 1 | used |
| `wp_guard2.ss` | Guard Attack 2 | None | 5 | None | None | 1 | used |
| `wp_guard3.ss` | Guard Attack 3 | None | 20 | None | None | 1 | used |
| `wp_harvester.ss` | Harvester Attack | None | 20 | None | None | 2 | used |
| `wp_headnail.ss` | Headnail Attack | None | 10 | None | None | 8 | used |
| `wp_hornet.ss` | Hornet Attack | None | 20 | None | None | 4 | used |
| `wp_houndshort.ss` | Hound Short Attack | None | 10 | None | None | 14 | used |
| `wp_incubus.ss` | Incubus Long Attack | None | 50 | None | None | 2 | used |
| `wp_invisibleattack.ss` | Invisible Attack | None | 25 | None | None | 5 | used |
| `wp_jetelmer_long.ss` | JetElmer Long Attack | None | 15 | None | None | 12 | used |
| `wp_jetelmer_short.ss` | JetElmer Short Attack | None | 15 | None | None | 12 | used |
| `wp_judge_child.ss` | Judge Child Short Attack | None | 10 | None | None | 4 | used |
| `wp_judgeshort.ss` | Judge Short Attack | None | 35 | None | None | 1 | used |
| `wp_lilith.ss` | Lilith Attack | None | 30 | None | None | 5 | used |
| `wp_lucylong.ss` | Lucy Distant Attack | None | 30 | None | None | 4 | used |
| `wp_lucyshort.ss` | Lucy Short Attack | None | 15 | None | None | 4 | used |
| `wp_medusalong.ss` | Meduza (Daleki Atak) (Medusa Long Attack) | None | 25 | None | None | 2 | used |
| `wp_medusashort.ss` | Meduza (Krótki Atak) (Medusa Short Attack) | None | 20 | None | None | 2 | used |
| `wp_messiahleft.ss` | Messiah Short Attack | None | 20 | None | None | 1 | used |
| `wp_messiahright.ss` | Messiah Long Attack | None | 20 | None | None | 1 | used |
| `wp_needle.ss` | Needle Attack | None | 10 | None | None | 9 | used |
| `wp_paingod.ss` | Paingod Attack | None | 15 | None | None | 14 | used |
| `wp_puppet.ss` | Puppet Long Attack | None | 30 | None | None | 1 | used |
| `wp_rc28short.ss` | RC28 Short Attack | None | 10 | None | None | 5 | used |
| `wp_reverendinsect.ss` | Reverend Insect Attack | None | 0 | None | None | 7 | used |
| `wp_schizo1.ss` | Schizo Attack 1 Tranq | None | 15 | None | None | 1 | used |
| `wp_schizo2.ss` | Schizo Attack 2 Gas | None | 30 | None | None | 1 | used |
| `wp_schizo3.ss` | Schizo Attack 3 Rifle | None | 50 | None | None | 1 | used |
| `wp_sinershort.ss` | Siner Short Attack | None | 20 | None | None | 5 | used |
| `wp_sisterofmercy.ss` | Sister of Mercy Attack | None | 35 | None | None | 3 | used |
| `wp_smokeridergun.ss` | SmokeRider Long Attack | None | 35 | None | None | 1 | used |
| `wp_smokeridershort.ss` | SmokeRider Short Attack | 30 | 35 | 2 | 3 | 0 | **cut** |
| `wp_sphinxshort.ss` | Sfinx Short Attack | None | 10 | None | None | 14 | used |
| `wp_squeaker.ss` | Squeaker Attack | None | 30 | None | None | 6 | used |
| `wp_stingerlong.ss` | Stinger Long Attack | None | 5 | None | None | 1 | used |
| `wp_stingershort.ss` | Stinger Short Attack | None | 30 | None | None | 1 | used |
| `wp_timebomb_explode.s` | Barrel Explosion | None | 40 | None | None | 0 | made by the engine |

### Characters with an inventory (.hro)

| Location | File | Name | Max HP | Fights as |
|---|---|---|---|---|
| `01__port_barge` | 01bg_msm | - | None | `ft_msm.ss` |
| `01_port` | bt | Wasilij Dobrovsky | 100 | - |
| `02_serwers` | macfadden | Joan McFadden | 90 | - |
| `03__museum_corner` | medusa | - | 120 | `ft_medusa.ss` |
| `03__museum_monitor` | 03mm_monitor | Monitory (Monitors) | 75 | - |
| `03_museum_observator` | slavsky | Slavsky | 150 | - |
| `03_museum_oldship` | girl | Dziewczynka (Little Girl) | 100 | - |
| `04__city_factoryentrance` | hutchens | Anna Hutchens | 100 | - |
| `04_city` | kozov | Kozov | 95 | - |
| `05__lab_thelastbattle` | 05lb_lamare1 | - | None | `ft_c_lamare.ss` |
| `common` | ovitz | Jarek Owicz | 150 | - |
| `common` | sullivan | Cole Sullivan | 130 | - |
| `common` | trantigne | Thiery Trantigne | 120 | - |

### Dialogue speakers

| Speaker | Lines |
|---|---|
| Sullivan | 211 |
| Ovitz | 95 |
| Trantigne | 38 |
| Lamar | 34 |
| BT | 33 |
| MacFadden | 25 |
| Hutchens | 13 |
| Slavsky | 12 |
| Medusa | 11 |
| l_Nato1 | 6 |
| Kozov | 5 |
| HQ | 4 |
| Nato1 | 3 |
| Bt | 2 |
| Thief_A | 2 |
| Thief_B | 1 |
| Party_member | 1 |

### Dialogues

| File | Section | Pages | Status | Pages never shown | Shown by |
|---|---|---|---|---|---|
| `01__port_barge.dlg` | 01__port_barge | 3 | used | - | engine: battle |
| `01__port_bulldozer.dlg` | 01__port_bulldozer | 2 | used | - | engine: battle |
| `01__port_bulldozer2.dlg` | 01__port_bulldozer2 | 3 | used | - | engine: battle |
| `01__port_castlegate.dlg` | 01__port_castlegate | 2 | used | - | engine: battle |
| `01__port_citadel.dlg` | 01__port_citadel | 4 | used | - | engine: battle |
| `01__port_courtyard.dlg` | 01__port_courtyard | 3 | used | - | engine: battle |
| `01__port_heavy.dlg` | 01__port_heavy | 3 | used | - | engine: battle |
| `01__port_park.dlg` | 01__port_park | 3 | used | - | engine: battle |
| `01__port_silos.dlg` | 01__port_silos | 0 | used | - | engine: battle |
| `01__port_store.dlg` | 01__port_store | 3 | used | - | engine: battle |
| `01__port_trabant.dlg` | 01__port_trabant | 4 | used | - | engine: battle |
| `01__port_truck.dlg` | 01__port_truck | 5 | used | - | engine: battle |
| `02__sewers_shogoth.dlg` | 02__sewers_shogoth | 5 | used | - | engine: battle |
| `03__museum_child.dlg` | 03__museum_child | 2 | used | - | engine: battle |
| `03__museum_child2.dlg` | 03__museum_child_2 | 3 | **unused** | 0, 1, 2 | - |
| `03__museum_chopper.dlg` | 03__museum_chopper | 1 | used | - | engine: battle |
| `03__museum_chopper2.dlg` | 03__museum_chopper_2 | 8 | **unused** | 0, 1, 2, 3, 4, 5, 6, 7 | - |
| `03__museum_corner.dlg` | 03__museum_corner | 6 | used | - | engine: battle |
| `03__museum_fatman.dlg` | 03__museum_fatman | 3 | used | - | engine: battle |
| `03__museum_guard.dlg` | 03__museum_guard | 2 | used | - | engine: battle |
| `03__museum_lumber.dlg` | 03__museum_lumber | 4 | used | - | engine: battle |
| `03__museum_medusa'sdeath.dlg` | 03__museum_medusa'sdeath | 3 | used | - | engine: battle |
| `03__museum_monitor.dlg` | 03__museum_monitor | 5 | used | - | engine: battle |
| `03__museum_monuments.dlg` | 03__museum_monuments | 4 | used | - | engine: battle |
| `03__museum_orangecard.dlg` | 03__museum_orangecard | 2 | used | - | engine: battle |
| `03__museum_osdn.dlg` | 03__museum_osdn | 4 | used | - | engine: battle |
| `03__museum_redcard.dlg` | 03__museum_redcard | 1 | used | - | engine: battle |
| `03__museum_stairs.dlg` | 03__museum_stairs | 1 | used | - | engine: battle |
| `03__museum_stinger.dlg` | 03__museum_stinger | 3 | used | - | engine: battle |
| `04__city_backofvideoshop.dlg` | 04__city_backofvideoshop | 4 | used | - | engine: battle |
| `04__city_crossing.dlg` | 04__city_crossing | 0 | used | - | engine: battle |
| `04__city_factoryentrance.dlg` | 04__city_factoryentrance | 3 | used | - | engine: battle |
| `04__city_highway.dlg` | 04__city_highway | 2 | used | - | engine: battle |
| `04__city_hotelentrance.dlg` | 04__city_hotelentrance | 4 | used | - | engine: battle |
| `04__city_hotelroof.dlg` | 04__city_hotelroof | 5 | used | - | engine: battle |
| `04__city_mfd.dlg` | 04__city_mfd | 6 | used | - | engine: battle |
| `04__city_passing.dlg` | 04__city_passing | 3 | used | - | engine: battle |
| `04__city_streentotenenment.dlg` | 04__city_streentotenenment | 6 | used | - | engine: battle |
| `04__city_trapatthetruck.dlg` | 04__city_trapatthetruck | 3 | used | - | engine: battle |
| `04__elevator_messiah.dlg` | 04__elevator_messiah | 4 | used | - | engine: battle |
| `05__lab_generatorentrance.dlg` | 05__lab_generatorentrance | 5 | used | - | engine: battle |
| `05__lab_group3.dlg` | 05__lab_group3 | 2 | used | - | engine: battle |
| `05__lab_incubus.dlg` | 05__lab_incubus | 2 | used | - | engine: battle |
| `05__lab_lamare.dlg` | 05__lab_lamare | 0 | used | - | engine: battle |
| `05__lab_rightlowercorner.dlg` | 05__lab_rightlowercorner | 3 | used | - | engine: battle |
| `05__lab_thelastbattle.dlg` | 05__lab_thelastbattle | 3 | used | - | engine: battle |
| `city-kozov_dead.dlg` | kozov_dead | 13 | used | - | scriptlet city-kozov_dead |
| `city-leaving_city_hutchens.dlg` | leaving_city_hutchens | 5 | used | - | scriptlet city-leaving_city_hutchens |
| `city-leaving_city_medusa.dlg` | leaving_city_medusa | 8 | used | - | scriptlet city-leaving_city_medusa |
| `city-leaving_city_slavsky.dlg` | leaving_city_slavsky | 8 | used | - | scriptlet city-leaving_city_slavsky |
| `city-macfadden_deatha.dlg` | macfadden_diesa | 3 | used | - | scriptlet city-macfadden_death_a |
| `city-macfadden_deathb.dlg` | macfadden_diesb | 9 | used | - | scriptlet city-macfadden_death_b |
| `city-meet_hutchens.dlg` | meet_hutchens | 18 | used | - | scriptlet city-meet_hutchens |
| `city-meet_kozov.dlg` | meet_kozov | 15 | used | - | scriptlet city-kozov |
| `idle_ov_01.dlg` | idle_ov_01 | 1 | used | - | engine: idle talk |
| `idle_su_01.dlg` | idle_su_01 | 1 | used | - | engine: idle talk |
| `idle_tr_01.dlg` | idle_tr_01 | 1 | used | - | engine: idle talk |
| `lab-after_teleport.dlg` | lab-after_teleport | 2 | used | - | 05_laboratory/05_laboratory |
| `lab-bt_again.dlg` | lab_bt_again | 30 | used | - | scriptlet lab-bt_again |
| `lab-enter.dlg` | lab_enter | 10 | used | - | scriptlet lab-enter |
| `lab-lamare_dying.dlg` | lab-lamare_dying | 12 | used | - | scriptlet lab-lamare_dying |
| `lab-meet_lamare.dlg` | lab-meet_lamare | 11 | used | - | scriptlet lab-meet_lamare |
| `lab-nato_group3.dlg` | lab_nato_group3 | 10 | used | - | scriptlet lab-nato_group3 |
| `lab-teleport_dev.dlg` | lab_telep_dev | 6 | used | - | scriptlet lab-teleport_dev |
| `lab-the_end.dlg` | lab-the_end | 32 | used | - | scriptlet lab-the_end |
| `museum-child.dlg` | child_appears | 7 | used | - | scriptlet museum-meet_child |
| `museum-crazy_medusa.dlg` | crazy_medusa | 10 | used | - | scriptlet museum-medusa_crazy |
| `museum-fakenato.dlg` | fake_nato | 13 | used | - | scriptlet museum-fakenato |
| `museum-medusa.dlg` | museum_medusa | 10 | used | - | scriptlet museum-medusa |
| `museum-roof.dlg` | museum_roof | 9 | used | - | scriptlet museum-roofb |
| `museum-slavsky_in.dlg` | slavsky_in | 4 | used | - | scriptlet museum-slavskya |
| `museum-slavsky_out.dlg` | slavsky_out | 5 | used | - | scriptlet museum-slavsky_out |
| `museum-slavsky_saved.dlg` | slavsky_saved | 13 | used | - | scriptlet museum-slavsky |
| `port-arriving.dlg` | arriving_at_the_port | 15 | used | - | scriptlet ponton_out, scriptlet port-arriv_at_port |
| `port-out bt.dlg` | bt_leaving | 10 | used | - | scriptlet port-out bt |
| `port-sewers.dlg` | bt_leaving | 8 | **unused** | 0, 1, 2, 3, 4, 5, 6, 7 | - |
| `port-silos_exit.dlg` | exit_without_matrix | 1 | used | - | 01_port/silos_enter_are, 03_museum/03m_exit2city, 04_city/04c_exit2entrance |
| `port-thieves.dlg` | meeting_the_looters | 17 | used | - | scriptlet port-thievesa |
| `port-tunnel.dlg` | tunnel | 1 | used | - | scriptlet 01_port_wybuch |
| `port_bodyfound.dlg` | first_sighting_of_group_one | 15 | used | - | scriptlet port-bodyfound |
| `port_deska.dlg` | deska | 8 | **partly unused** | 6, 7 | scriptlet port-deska |
| `port_meet_bt.dlg` | first_meeting_with_old_man | 30 | used | - | scriptlet port-meet_bt |
| `sewers-macfaddena.dlg` | meeting_joan | 14 | used | - | scriptlet sewers-macfadden_found |
| `sewers-third_body.dlg` | th_member | 4 | used | - | scriptlet port-silos |
| `weak_women.dlg` | weak_women | 1 | used | - | 02_serwers/02s_zawor1_are, 02_serwers/02s_zawor2_are |

### Dialogue pages never shown

`03__museum_child2.dlg` (03__museum_child_2):
- 0 MacFadden: To tylko zły sen.
- 1 Ovitz: O nie, demon narodził się na Ziemi!
- 2 Sullivan: Ognia! Ognia!

`03__museum_chopper2.dlg` (03__museum_chopper_2):
- 0 Sullivan: Cholera, gdzie jest ten helikopter. Osłaniajcie mnie! Teraz!
- 1 Sullivan: Tu Sullivan. Gdzie jest ten helikopter? Za chwilę będzie po nas! Odbiór!
- 2 HQ: Helikopter wkrótce tam będzie, sir.
- 3 Sullivan: Wkrótce nas nie będzie! Dajcie mi generała! Odbiór!
- 4 HQ: Pozostańcie na swojej pozycji. Helikopter jest już w drodze.
- 5 Sullivan: Prędzej nas pozabijają! Musimy się natychmiast wycofać, odbiór! Odbiór! Jest tak ktoś?! Halo?! Odbiór! Niech to szlag...
- 6 Sullivan: Nie jest dobrze. Straciłem łączność. Wywalcie dla mnie przejście i spadamy stad!
- 7 Sullivan: No już! Ruszcie się!

`port-sewers.dlg` (bt_leaving):
- 0 BT: Kanały są już blisko. Z łatwością znajdziecie główny zawór.
- 1 BT: Oni prawdopodobnie są tam na dole...
- 2 BT: Nie mogłem ochronić innych... Przykro mi, ale teraz muszę odejść...
- 3 Sullivan: Dlaczego? Potrzebujemy twojej pomocy. Ochronimy cię.
- 4 BT: Przykro mi, ale nie mogę wam pomóc. Muszę iść. Muszę.
- 5 Sullivan: Stój!
- 6 Ovitz: Zostaw go, szefie. Niech idzie. Stuknięty drań.
- 7 Trantigne: Dziwny człowiek.

`port_deska.dlg` (deska):
- 6 Ovitz: Proszę, proszę... Co to jest?
- 7 Ovitz: Ahhh!!! Kurwa!!!

### Animated scenery and people (.act)

| Location | File | Name | Model |
|---|---|---|---|
| `01__port_castlegate` | 01cg_pipe1 | - | - |
| `01__port_courtyard` | smoke_pilot_1 | - | - |
| `01__port_courtyard` | smoke_pilot_2 | - | - |
| `01__port_heavy` | 01h_pipe1 | - | - |
| `01__port_park` | 01pr_a_logs1 | - | - |
| `01_port` | ponton | ? | ponton |
| `01_port` | singingmutant | Śpiewający mutant (Singing Mutant) | Madsingingmutant |
| `01_port` | thief_a | Stary złodziej (Old Thief) | thiefA |
| `01_port` | thief_b | Paskudny złodziej (Nasty Thief) | thiefB |
| `01_port_silos` | 01ps_hound1 | - | - |
| `01_port_silos` | 01ps_hound2 | - | - |
| `01_port_silos` | 01ps_trup1 | Zwłoki | denat |
| `03_museum` | nato1 | Kapitan Nato (Nato Captain) | cpt |
| `03_museum` | nato2 | - | - |
| `03_museum` | nato3 | - | - |
| `03_museum` | nato4 | - | - |
| `03_museum` | nato5 | - | - |
| `04__city_crossing` | 04cc_a_automat1 | - | - |
| `04__city_crossing` | 04cc_a_automat2 | - | - |
| `04__city_crossing` | 04cc_a_barrier1 | - | - |
| `04__city_crossing` | 04cc_a_barrier2 | - | - |
| `04__city_crossing` | 04cc_a_barrier3 | - | - |
| `04__city_hotelentrance` | 04ct_a_barrier1 | - | - |
| `04__city_hotelentrance` | 04ct_a_barrier2 | - | - |
| `04__city_hotelentrance` | 04ct_a_barrier3 | - | - |
| `04__city_mfd` | 04mf_a_automat1 | - | - |
| `04__city_streentotenenment` | 04st_a_barrier1 | - | - |
| `04__city_streentotenenment` | 04st_a_barrier2 | - | - |
| `04_city` | specnaz1 | Specnaz | specnaz |
| `04_city` | specnaz2 | Specnaz | specnaz |
| `04_city` | specnaz3 | Specnaz | specnaz |
| `04_city` | specnaz4 | Specnaz | specnaz |
| `04_city` | specnaz5 | Specnaz | specnaz |
| `04_city` | specnaz6 | Specnaz | specnaz |
| `04_city` | specnaz7 | Specnaz | specnaz |
| `05__lab_generatorentrance` | 05ge_a_corpse1 | - | - |
| `05__lab_group3` | 05g3_a_bathtub1 | - | - |
| `05__lab_incubus` | 05in_a_bathtub1 | - | - |
| `05__lab_incubus` | 05in_a_corpse1 | - | - |
| `05_laboratory` | l_nato1 | Kapitan Nato (Nato Captain) | cpt |
| `05_laboratory` | l_nato2 | - | - |
| `05_laboratory` | l_nato3 | - | - |
| `05_laboratory` | l_nato4 | - | - |
| `05_laboratory` | l_nato5 | - | - |

### Weapons

| Template | Name | Damage | Range | Ammo | Hands | Made | Where (not starting gear) | Starting gear of | Status |
|---|---|---|---|---|---|---|---|---|---|
| `cw_actracting_device.s` | Wabik (Decoy) | up to 20 | - | - | 1 | 1 | 04_city_garage | - | used |
| `cw_axe.s` | Topór (Axe) | up to 20 | - | - | 1 | 1 | 01_port | - | used |
| `cw_baseball.s` | Kij (Baseball Bat) | up to 15 | - | - | 1 | 1 | 01_port | - | used |
| `cw_bayonet.s` | Bagnet (Bayonet) | up to 10 | - | - | 1 | 3 | - | Ovitz, Sullivan, Trantigne | used |
| `cw_blaster.s` | Miotacz energii (Energy Thrower) | up to 70 | - | - | 2 | 1 | 05_laboratory | - | used |
| `cw_bomb_stun.s` | Granat ogłuszający (Stun Grenade) | up to 5 | - | - | 1 | 11 | 01__port_courtyard ×3, 01_port_silos ×2, 03_museum_observator ×3, 04_city_garage ×3 | - | used |
| `cw_chaingun.s` | Uzi | up to 25 | long | Amunicja do Uzi (Uzi Ammo) | 1 | 2 | 01_port_castle, 01_port_store | - | used |
| `cw_crowbar.s` | Łom (Crowbar) | up to 15 | - | - | 1 | 2 | 01_port, 03_museum_forgotten | - | used |
| `cw_dartgun.s` | Pistolet na strzałki (Dart Gun) | up to 0 | - | Strzałki (Darts) | 1 | 3 | 01__port_park, 01_port_citadel, 03_museum | - | used |
| `cw_distractor.s` | Wabik (Decoy) | up to 20 | - | - | 1 | 0 | - | - | **cut** |
| `cw_energy_beam.s` | Generator energii (Energy Generator) | up to 200 | - | - | 1 | 1 | 04_city_shop | - | used |
| `cw_explosives.s` | Mat. wybuchowe (Explosives) | up to 20 | - | - | 1 | 0 | - | - | **cut** |
| `cw_flame_thrower.s` | Miotacz ognia (Flame Thrower) | up to 30 | - | - | 2 | 2 | 01_port, 04_city_tenement | - | used |
| `cw_flaregun.s` | Rakietnica (Flare Gun) | 22–24 | 4–6 | Race (Flares) | 1 | 0 | - | - | **cut** |
| `cw_gas_grenade.s` | Granat z gazem bojowym (Combat Gas Grenade) | up to 15 | - | - | 1 | 9 | 04_city ×3, 04_city_shop ×6 | - | used |
| `cw_gasoline.s` | Butelka z benzyną (Petrol Bottle) | up to 5 | - | - | 1 | 2 | 03_museum_oldship ×2 | - | used |
| `cw_grenade.s` | Granat (Grenade) | up to 30 | - | - | 1 | 29 | 01_port ×3, 01_port_chief ×4, 01_port_citadel ×2, 03_museum ×3, 03_museum_forgotten ×2, 03_museum_observator ×4, 04_city ×8, 04_city_elevator ×3 | - | used |
| `cw_hammer.s` | Młotek (Hammer) | up to 20 | - | - | 1 | 0 | - | - | **cut** |
| `cw_ion_rifle.s` | Karabin jonowy (Ion Rifle) | up to 100 | - | - | 2 | 1 | 04_city_factory | - | used |
| `cw_kduster.s` | Kastet (Knuckle Duster) | up to 20 | - | - | 1 | 0 | - | - | **cut** |
| `cw_knife_throwing.s` | Nóż do rzucania (Throwing Knife) | up to 20 | - | - | 1 | 17 | 01_port_citadel ×8, 02_serwers ×5, 03_museum_observator ×4 | - | used |
| `cw_lighting_strike.s` | Grom (Thunderbolt) | up to 200 | - | - | 1 | 2 | 04_city, 04_city_factory | - | used |
| `cw_matches.s` | Zapałki (Matches) | up to 0 | - | - | 1 | 2 | - | Ovitz, Sullivan | used |
| `cw_missile.s` | Pocisk (Missile) | up to 200 | - | - | 1 | 1 | 01_port_tunnel | - | used |
| `cw_molotov.s` | Koktajl Mołotowa (Molotov Cocktail) | up to 20 | - | - | 1 | 9 | 01_port ×2, 02_serwers ×2, 03_museum_forgotten ×3, 03_museum_observator ×2 | - | used |
| `cw_napalm_launcher.s` | Wyrzutnia napalmu (Napalm Launcher) | up to 30 | - | Napalm | 2 | 1 | 01_port_tunnel | - | used |
| `cw_nitrogen_thrower.s` | Miotacz ciekłego azotu (Liquid Nitrogen Thrower) | up to 0 | - | - | 2 | 2 | 04_city_garage, 05_laboratory | - | used |
| `cw_pistol.s` | Pistolet (Pistol) | up to 15 | - | Amunicja do pistoletu (Pistol Ammo) | 1 | 4 | - | MacFadden, Ovitz, Sullivan, Trantigne | used |
| `cw_revolver.s` | Rewolwer (Revolver) | 22–26 | 4–6 | Amunicja do rewolweru (Revolver Ammo) | 1 | 0 | - | - | **cut** |
| `cw_riffle.s` | Karabin (Rifle) | up to 25 | - | Amunicja do karabinu (Rifle Ammo) | 2 | 3 | - | Ovitz, Sullivan, Trantigne | used |
| `cw_rock.s` | Kamień (Rock) | 8–10 | 2–4 | - | 1 | 0 | - | - | **cut** |
| `cw_rocket_launcher.s` | Wyrzutnia rakiet (Rocket Launcher) | up to 70 | - | Rakiety (Rockets) | 2 | 2 | 04_city, 05_laboratory | - | used |
| `cw_shocker.s` | Paralizator (Stun Gun) | up to 0 | - | - | 1 | 2 | 01_port_chief, 03_museum_observator | - | used |
| `cw_shotgun.s` | Strzelba (Shotgun) | up to 30 | - | Amunicja do strzelby (Shotgun Ammo) | 2 | 1 | 01_port | - | used |
| `cw_stilleto.s` | Sztylet (Stiletto) | up to 20 | - | - | 1 | 0 | - | - | **cut** |
| `cw_time_bomb.s` | Bomba zegarowa (Time Bomb) | up to 80 | - | - | 1 | 10 | 03_museum ×3, 04_city ×3, 05_laboratory ×4 | - | used |
| `cw_truncheon.s` | Pałka (Truncheon) | 17–20 | 1–1 | - | 1 | 0 | - | - | **cut** |
| `cw_vodka.s` | Butelka wódki (Vodka Bottle) | up to 5 | - | - | 1 | 5 | 01_port_castle ×3, 03_museum_forgotten ×2 | - | used |

### Ammo

| Template | Name | Made | Where (not starting gear) | Starting gear of | Status |
|---|---|---|---|---|---|
| `ca_chaingun_ammo.s` | Amunicja do Uzi (Uzi Ammo) | 14 | 01_port_castle, 01_port_store, 03_museum_forgotten, 03_museum_oldship, 04_city ×2, 05_laboratory | Bt, Hutchens, MacFadden, Ovitz, Slavsky, Sullivan, Trantigne | used |
| `ca_darts.s` | Strzałki (Darts) | 14 | 01__port_park, 01_port, 02_serwers, 03_museum, 03_museum_oldship, 04_city_tenement, 05_laboratory | Bt, Hutchens, MacFadden, Ovitz, Slavsky, Sullivan, Trantigne | used |
| `ca_flares.s` | Race (Flares) | 7 | - | Bt, Hutchens, MacFadden, Ovitz, Slavsky, Sullivan, Trantigne | **cut** (only empty stacks) |
| `ca_napalm.s` | Napalm | 12 | 01_port_tunnel, 03_museum_observator, 04_city_elevator, 04_city_garage, 05_laboratory | Bt, Hutchens, MacFadden, Ovitz, Slavsky, Sullivan, Trantigne | used |
| `ca_pistolammo.s` | Amunicja do pistoletu (Pistol Ammo) | 15 | 01_port, 01_port_citadel, 02_serwers ×2, 03_museum_forgotten, 03_museum_oldship, 04_city, 04_city_elevator | Bt, Hutchens, MacFadden, Ovitz, Slavsky, Sullivan, Trantigne | used |
| `ca_revolverammo.s` | Amunicja do rewolweru (Revolver Ammo) | 7 | - | Bt, Hutchens, MacFadden, Ovitz, Slavsky, Sullivan, Trantigne | **cut** (only empty stacks) |
| `ca_riffleammo.s` | Amunicja do karabinu (Rifle Ammo) | 25 | 01__port_park ×2, 01_port, 01_port_store ×4, 03_museum, 03_museum_forgotten, 03_museum_observator ×2, 04_city ×3, 04_city_shop, 05_laboratory ×3 | Bt, Hutchens, MacFadden, Ovitz, Slavsky, Sullivan, Trantigne | used |
| `ca_rockets.s` | Rakiety (Rockets) | 10 | 04_city, 05_laboratory ×2 | Bt, Hutchens, MacFadden, Ovitz, Slavsky, Sullivan, Trantigne | used |
| `ca_shotgun_ammo.s` | Amunicja do strzelby (Shotgun Ammo) | 15 | 01_port, 01_port_chief, 03_museum ×2, 03_museum_forgotten, 04_city, 05_laboratory ×2 | Bt, Hutchens, MacFadden, Ovitz, Slavsky, Sullivan, Trantigne | used |

### Other items

| Template | Name | Made | Where (not starting gear) | Starting gear of | Status |
|---|---|---|---|---|---|
| `ci_adhesive_tape.s` | Plaster (Adhesive Tape) | 40 | 01__port_park ×3, 01_port ×3, 01_port_store ×6, 02_serwers ×4, 03_museum ×3, 03_museum_oldship ×4, 04_city ×8, 05_laboratory ×6 | Ovitz, Sullivan, Trantigne | used |
| `ci_bandage.s` | Bandaż (Bandage) | 59 | 01__port_park ×3, 01_port ×7, 01_port_castle ×4, 02_serwers ×2, 03_museum ×4, 03_museum_observator ×4, 04_city ×11, 05_laboratory ×11 | MacFadden, Ovitz, Sullivan, Trantigne | used |
| `ci_box.s` | Skrzynia (Box) | 38 | 01_port ×4, 01_port_castle, 01_port_citadel, 01_port_silos, 01_port_store, 01_port_tunnel, 02_serwers ×2, 03_museum ×3, 03_museum_forgotten ×3, 03_museum_observator ×4, 03_museum_oldship ×2, 04_city ×6, 04_city_elevator, 04_city_garage, 04_city_shop, 04_city_tenement, 05_laboratory ×5 | - | used |
| `ci_bullet_proof_vest.s` | Kamizelka kuloodporna (Bulletproof Vest) | 2 | 01__port_park, 04_city | - | used |
| `ci_crazy_tablets.s` | Szalone tabletki (Crazy Tablets) | 3 | 04_city ×3 | - | used |
| `ci_drugs.s` | Pigułki (Pills) | 3 | 04_city ×3 | - | used |
| `ci_food.s` | Żywność (Food) | 35 | 01_port ×2, 01_port_tunnel ×4, 02_serwers ×3, 03_museum_forgotten ×5, 03_museum_observator ×5, 03_museum_oldship ×5, 04_city_elevator ×6 | MacFadden, Ovitz, Sullivan, Trantigne | used |
| `ci_gas_antidotes.s` | Odtrutka na gaz bojowy (Combat Gas Antidote) | 6 | 03_museum ×2, 05_laboratory ×4 | - | used |
| `ci_healing_ointment.s` | Maść lecznicza (Healing Ointment) | 4 | 03_museum_forgotten ×2, 03_museum_observator ×2 | - | used |
| `ci_kevlar_vest.s` | Kamizelka kevlarowa (Kevlar Vest) | 3 | 04_city, 04_city_garage, 05_laboratory | - | used |
| `ci_key.s` | Klucz (Key) | 1 | 04_city_tenement | - | used |
| `ci_money.s` | Pieniądze (Money) | 0 | - | - | **cut** |
| `ci_oil.s` | Benzyna (Petrol) | 0 | - | - | **cut** |
| `ci_painkiller.s` | Środki przeciwbólowe (Painkillers) | 14 | 01_port_chief ×3, 01_port_silos ×3, 03_museum_forgotten ×5, 03_museum_observator ×3 | - | used |
| `ci_tranqualizing_antidotes.s` | Odtrutka na śr. usyp. (Tranquilizer Antidote) | 2 | 03_museum_observator ×2 | - | used |
| `ci_ultrahealer.s` | Zestaw medyczny (Medical Kit) | 18 | 03_museum_oldship ×6, 04_city ×4, 04_city_shop ×4, 05_laboratory ×4 | - | used |
| `ci_unknown_drugs.s` | Nieznany lek (Unknown Drug) | 0 | - | - | **cut** |
| `ci_vest.s` | Kamizelka (Vest) | 3 | 01_port, 01_port_silos, 03_museum | - | used |

### Items made by one location (no template)

| Location | File | Name |
|---|---|---|
| `01_port` | decha | Deska (Plank) |
| `01_port` | diary | Dziennik (Diary) |
| `01_port` | grandhand | Łapa (Paw) |
| `01_port` | nota1 | Notatka (Note) |
| `01_port` | nota3 | Notatka (Note) |
| `01_port` | tlen | Butle z tlenem (Oxygen Cylinders) |
| `01_port_castle` | nota2 | Notatka (Note) |
| `01_port_store` | matrix | Macierz dyskowa (Disk Array) |
| `01_port_worker` | gloves | Rękawice (Gloves) |
| `03_museum_forgotten` | 03mf_beczka | ? |
| `03_museum_forgotten` | 03mf_cardyellow | Żółta karta (Yellow Card) |
| `03_museum_forgotten` | 03mf_matrix | Macierz dyskowa (Disk Array) |
| `03_museum_observator` | 03mob_cardred | Czerw. karta (Red Card) |
| `03_museum_oldship` | 03mo_cardorange | Pomar. karta (Orange Card) |
| `04__city_mfd` | 04mf_invisible1_a | Invisible Attack |
| `04_city` | 04c_adv_rocket | Specjalna rakieta (Special Rocket) |
| `04_city` | 04c_matrix | Macierz dyskowa (Disk Array) |
| `04_city_tenement` | 03ct_matrix | Macierz dyskowa (Disk Array) |
| `common` | gs_fist_all | Pięść (Fist) |
| `common` | gs_transmitter_s | Nadajnik (Transmitter) |

### Names with no object

| Id | Name |
|---|---|
| 31 | Nic (Nothing) |
| 32 | Ponton (Pontoon) |
| 36 | Granat oślepiający (Flash Grenade) |
| 37 | Granat obronny (Defensive Grenade) |
| 38 | Granat paraliżujący (Paralysing Grenade) |
| 39 | Granat z gazem łzaw. (Tear Gas Grenade) |
| 51 | Szabla (Sabre) |
| 53 | Strzykawka (Syringe) |
| 65 | Ponton (Pontoon) |
| 68 | Sfinx Short Attack |
| 89 | Cutter Pill Long Attack |
| 90 | Fang Short Attack |
| 93 | RC28 Long Attack |
| 95 | Hound Long Attack |
| 111 | SmokeRider |
| 112 | SmokeRider |
| 1000 | Beczka (Barrel) |
| 1001 | Beczka (Barrel) |
| 1015 | Shoggoth Tail Attack |
| 1016 | Shoggoth Fire Attack |
| 1018 | Headnail Long Attack |
| 1019 | Headnail Short Attack |
| 1067 | Puppet Short Attack |
| 1069 | Incubus Short Attack |
| 1080 | BT Gas |

