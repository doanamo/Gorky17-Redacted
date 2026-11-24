# Datamining: content in the game's files that the game never uses

Findings about content that ships in `Game/` but is never reached in play. Each section names the script that proves it; its numbers are checked by `Tools/Analysis/Scripts/RunReports.sh` (`ok`/`DIFF`). Names in quotes are the installed (Polish) release's names from `lang.dat`'s `string.tab`, with an English translation (ours) in brackets.

## Items the game never hands out (2026-11-24)

**Asked (the user):** a number of weapons don't seem to be spawned anywhere.

**How items come into the game** (`Tools/Analysis/Scripts/UnusedItems.py`, run by `RunReports.sh`, log `Tools/Analysis/Output/Logs/UnusedItems.txt`):
- Every item is made from a **template script** in `Game/dat/common/other.dat`: `classes\cw_*.s` weapons, `classes\ca_*.s` ammo, `classes\ci_*.s` other items. A template sets `nameID` (its name in `string.tab`), `meshFile` (its model on the ground or in a hand), `spriteFile` (its picture in the inventory, in `common/sprite.dat`) and, for a weapon, damage, range and `ammoUsed` (the ammo's `nameID`).
- An **instance** is made by a script: `Weapon_New("instance", "cw_x.s"[, "Owner"])` or `Item_New("instance", "ci_x.s"[, "Owner"[, count]])`. Chests (`ci_box.s`) do it in `post_init_box` and list the instances in `itm_1`…; a hero's starting gear is in `post_init` of its `.hro` (`common/gamestart\sullivan.hro`, `ovitz.hro`, `trantigne.hro`; the heroes who join later in their location: `bt.hro` in `01_port`, `macfadden.hro` in `02_serwers`, `slavsky.hro` in `03_museum_observator`, `hutchens.hro` in `04__city_factoryentrance`). A location can also hold a file that is itself an instance (`01p_shotgun.wpn`: `#include cw_shotgun.s`): the engine creates every script file of a location's `other.dat`.
- The exe names no template: every item comes from the scripts. Every location that makes an instance is loaded by some level switch (`LEVEL_Load`, a dialogue's `LOADLEVEL`, or a battle's `backLevel`), so no item is hidden only by an unreachable location.

**65 templates, 38 of them weapons. 9 weapons and 3 other items are never created anywhere:**

| Template | Name | Model, picture | Stats |
|---|---|---|---|
| `cw_revolver.s` | "Rewolwer" (Revolver) | `rewolwer`, both present | damage 22–26, range 4 (max 6), ammo 81, one-handed: a finished weapon |
| `cw_flaregun.s` | "Rakietnica" (Flare Gun) | `flaregun`, both present | damage 22–24, range 4 (max 6), ammo 84, one-handed: a finished weapon |
| `cw_truncheon.s` | "Pałka" (Truncheon) | `truncheon`, both present | damage 17–20, range 1, melee |
| `cw_rock.s` | "Kamień" (Rock) | `rock`, both present | damage 8–10, range 2 (max 4), thrown |
| `cw_hammer.s` | "Młotek" (Hammer) | `hammer`, both present | only `max_damage=20`: placeholder stats |
| `cw_kduster.s` | "Kastet" (Knuckle Duster) | `kastet`, both present | only `max_damage=20` |
| `cw_stilleto.s` | "Sztylet" (Stiletto) | `sztylet`, both present | only `max_damage=20` |
| `cw_explosives.s` | "Mat. wybuchowe" (Explosives) | `explosives`, both present | only `max_damage=20`, no ammo |
| `cw_distractor.s` | "Wabik" (Decoy) | `destrdev`, both present | only `max_damage=20`; **not really cut**: the same id 1031 is the created `cw_actracting_device.s` (`04_city_garage`), so this is an older copy of the Decoy |
| `ci_money.s` | "Pieniądze" (Money) | picture only | |
| `ci_oil.s` | "Benzyna" (Petrol) | picture only | (the used "Butelka z benzyną", petrol bottle, is the weapon `cw_gasoline.s`) |
| `ci_unknown_drugs.s` | "Nieznany lek" (Unknown Drug) | picture only | |

- **All 9 weapons still have their model and picture**, so they would show and work if created. Items without a model are normal: 16 of the 18 `ci_` templates have none (they live only in the inventory).
- **Ammo for the Revolver and the Flare Gun is given, but always empty:** `ca_revolverammo.s` ("Amunicja do rewolweru") and `ca_flares.s` ("Race", flares) each have 7 instances, one per hero's starting gear with count 0 (`su_am_revolver`, `su_am_flaregun`, …), 0 rounds in all. The game gives every hero an empty stack of each ammo kind (the one stack per ammo kind that chests and the give add to; RUNTIME.md, chests); these two are what is left of the two cut guns.
- `common/variables\*.var` (`rewolwer.var`, `flaregun.var`, `hammer.var`, `kastet.var`, `sztylet.var`, `truncheon.var`, `rock.var`, …) hold saved variable sets with these ids, from the game's development; they create nothing.
- The weapons that are created come from chests (most), heroes' starting gear (pistol, rifle, bayonet, matches) and three location files (Shotgun `01_port`, Ion Rifle `04_city_factory`, Decoy `04_city_garage`); the full list with each instance's location, file and function is in the log.
