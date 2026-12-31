# Items and loot

## The item list in a grid
- **The original list shows four items with a scroll bar**; the port lays more entries out in up to three columns,
  filled and scrolled row by row (`item_list.rs`), built from the game's own sprite. The grid and its scroll range count
  an empty cell after the last entry: a full grid looked as if more followed. It takes the columns it needs at five
  rows, then only the rows it needs in them (at least the original's four), so the first row's place on screen depends
  on the count: input scripts that click a cell go by it.
- **The game shows charges only for the weapon in hand**; the list draws them per cell the same way.
- **Ammo:** the battle panel's weapon slot shows a weapon's ammo (frame 0x2c and the number where the charges go) when
  its ammo id is above 0; the count is the hero's own stack of that id (`find_owner_item_stack` `f_0047d880`), refreshed
  every 16th panel update, and keeps its last value when the hero has no stack. The list draws it per weapon cell, 0
  without a stack, and leaves the ammo entries out.
- **What the game lists:** `item_list_fill_and_sort` (`f_004b1510`) takes the bag's healing items (kind 0x14), armour
  (kind 0x1e, the three vests), ammo above 0 and weapons. Each entry's flag is `hero_weapon_listed` (`f_00481f50`): a
  table of two heroes (Hutchens, id 29, and id 24) with the weapons they can't use (the Uzi, Shotgun, Rocket Launcher,
  flame and nitrogen throwers, Napalm Launcher, Ion Rifle, Blaster, Time Bomb; the Rifle for Hutchens only). The list
  marks those with frame 0x2b, and a click only puts them in hand.
- **Armour does nothing from the list:** both use modes (out of battle `f_00450af0`, in battle `f_00453ce0` through
  `f_0047ba50`) apply only kind 0x14 to a hero; armour is worn only from the inventory screen's armour slot.
- **The give button opens the same list:** `f_004b23d0` (the panel's give button, and two callers outside the panel)
  opens it and sets `ITEM_PICKING`; the item list button toggles it without. Ammo and armour are listed only while that
  flag is set, so they can still be given; the weapons the hero can't use are always listed, with their mark, so the
  player sees them.
- **Making an item in a test:** `--repair-items "FRAME;ammo ci_vest.s HERO 1"` makes any item with `Item_New`; `weapon`
  (`Weapon_New`) with a non-weapon script fails ("Variable classType not found") and the game quits.
- **Not run:** a charge count above 0, the list out of battle, a hero with weapons it can't use (listed with the mark).
  `items` group (the give list, the plain one, the plain one with two vests, with and without the switch, and 34 entries
  in three columns scrolled a row with the trackpad); `ItemListShot.sh` saves pictures
  (`SCRIPT=Source/Verify/Inputs/BattleItemListPlain.txt` for the plain one).

## The order of the item lists
- **The game fills both lists from the location's object list** (bag items of the hero, one entry per item id, counted;
  ammo by its rounds), so within a part the order is the objects', about when each was made or picked up. The battle
  panel's list (`item_list_fill_and_sort` `f_004b1510`: weapons, ammo with rounds, kinds 0x14 and 0x1e) puts each weapon
  right before its ammo, then the other ammo, then the rest. The inventory screen fills one tab at a time
  (`inventory_bag_fill` `f_0042f370`: 0 weapons and ammo with rounds, 1 kinds 0x14 and 0x1e, 2 the rest) into a list of
  items and a list of counts side by side, and orders only tab 0, the same way. Both run again whenever the list may
  have changed (the inventory after each drop).
- **Groups:** a template's `classType` is the weapon's class (`attack_kind`), `type` its kind number, `nameID` its item
  id. Kind 0x14 is every healing item, antidotes included (`hp`, 0 for the gas antidote); 0x1e the three vests. Classes:
  10 the melee weapons and 21 the Matches; 11 Grenade and Explosives, 12 Throwing Knife, 15 Molotov, 18 Decoy, 20 the
  two bottles, 22 and 23 the stun and gas grenades; 8 the one-use strikes (Missile, Thunderbolt, Energy Generator); 9
  the Time Bomb; the rest guns (1-3, 5, 13, 14, 16) and charge weapons (4, 6, 7, 19, 24). The Explosives share their
  class with the Grenade, so `item_order.rs` picks them out by item id.
- **Reordered after the fill** (`item_order.rs`): the item list's entry pointers, the bag's items and counts with the
  same permutation; a stable sort, so the game's order breaks ties; the ammo of the weapon in the hero's hand comes
  first. The list's other users (scroll position, clicks, the bag's cells) read the reordered lists.
- **Checking:** `--trace-game` prints each list's item ids when its order changes (`item order: …`; the game's own with
  `--no-sorted-items`); the `items` group checks the new game save's list; `ReproWeapons.sh` with
  `INPUT=Source/Verify/Inputs/BattleItemListPlain.txt GIVE=800 … --background --deterministic --trace --quit-after-frames 1150`
  lists every weapon and ammo. The inventory and item list repro scripts click cells by position, so they follow this
  order.

## Scrolling lists with the trackpad
- **The game reads no scrolling:** its window procedure hands only the messages up to 0x209 to its input queue
  (`input_message_handler`), so WM_MOUSEWHEEL (0x20a) never reaches it. Its lists move with their scroll bars and keys,
  and the menus also by hovering.
- **The scroll bar widget** (`scroll_widget_update` `f_004aea50`; every one is vertical; its setup `f_004ae790` keeps
  the track's length less the handle's height, so code that grows a track sets that, or the handle runs past the end): a
  click on the track, or within 16 pixels of it, moves the position a step (1; the port's item grid: a row) toward the
  click, the handle drags, the up and down keys move the handle 10 pixels. Its users: the inventory's bag, the weapon
  skills popup (three rows 69 apart; in the inventory screen too, beside the bag), the battle summary (three heroes 102
  apart) and the item list.
- **The bag** (16 cells 70 x 46 in two columns): entry `position + k` goes in cell rectangle `k` (a table in `.data`,
  down the left column, then the right), read through `scroll_widget_position` (`f_004ae970`) by the bag's drawing
  (`f_0042ed90`) and the click on a cell (`f_0042f7a0`). In the original a step is one entry, so it moves every item one
  cell, from the right column's top to the left's bottom. Its range (count − 16 entries) is set only when the screen
  opens or the hero changes (`f_0042dc10`), not when a tab or a drop changes the count. The port (`bag_rows.rs`) puts
  the rectangles in row order at startup and counts the bar in rows: its range is set each tick before the game's update
  to the rows that the current entries and an empty cell after them don't fit, and the position hook gives the bag's
  readers row × 2, so the handle, track, keys and trackpad move whole rows. Check: the `items` group (`ScrollPanels.txt`
  scrolls the bag) and the bag's badges; `--no-bag-rows` gives the original.
- **Menus** (`main_menu_update` `f_00415ad0`): a menu shows its rows from its first one shown; the up and down keys move
  the selection, wrapping round, and the rows with it; the selection notifier (`f_00415a50`) runs first in every tick. A
  selected first or last row shown that is also under the mouse scrolls the list on by itself (a timer from 1.0, down
  0.15 a tick: a row every 7 ticks), but not at the list's own ends.
- **Here** (`scroll_pan.rs`): the trackpad's movement in the game's pixels (the window's, by the picture's scale) or a
  wheel's lines (a row each) wait for the next tick, which hands them to the list under the mouse, or drops them. The
  list moves a row per row's height, so it follows the fingers in whole rows; a menu's selection is kept off the first
  and last rows shown, or the game's hover timer above would scroll the list back.
- **Check:** the `items` group (`ScrollPanels.txt`: the load menu, the bag and the item list, with 32 weapons from
  `--repair-items`); `--trace-game` prints each move (`scroll pan: …`); a unit test turns a wheel's lines into rows
  (`input.rs`). Not run: the weapon skills popup with more than three rows (the new game save's heroes have no skills
  yet), the battle summary scrolled (three heroes fit), a real trackpad or wheel (scripts give pixels): check them on
  screen.

## The item list across a hero change
- **The game always closes the item list on a hero change** (other popups are reopened for the new hero); the port keeps
  it open and refills it (`panel_hero.rs`). Repro: `ItemListSwitch.txt`.

## Item tooltips
- **The game's tooltip is one line:** name, plus healing amount or weapon level, white letters with a 1-pixel shadow
  straight over the picture. Damage and armour percentages exist only in the inventory's item box; the port adds them
  (`item_tooltip.rs`). The game's text has only `<yellow>` and `<cyan>` colour tags.
- **Every tooltip** (items, the panel's buttons, the heal button) goes through `tooltip_draw`, so the port's box under
  the text is drawn there, before the letters: 3 pixels round the rows. It darkens to ⅜ of the brightness by the soft
  shadow's shifts and masks (`pictures::darken`): a black fill at ⅝ alpha for the window, or in a picture that is read the pixels
  darkened in place.
- **Not run:** a weapon without a level, the clamp at the right/bottom edges.

## Weapon badges on item pictures
- **The game draws an item's picture** with `fit_sprite_in_rect` (`f_0047d7b0`) into fixed rectangles: the inventory
  screen's hand slot and its 16 bag cells (entries from the bag's scroll position on), the battle panel's weapon slot
  (with no weapon, the panel's own empty picture). The badges (`item_badges.rs`) are drawn in that call, so they follow
  the panel when it is moved or scaled in a wide frame and stay under the dragged item and the tooltip. The item list
  draws them itself.
- **Free corners:** the badges use the ammo number's font (2): the damage over the middle of the ammo icon, the level at
  the ammo number's height; the bag and the list show stack counts at the upper right (the bag's drawn by the inventory
  screen's draw through `draw_text`, font 3, at the cell's right less 10 and top plus 7; the port draws every count as
  "x13", the digits where the game puts them), the panel and the list ammo or charges at the lower left; the panel's
  "can't use" mark (frame 0x2b) is drawn over the badges.
- **The level text is the game's** string 0x241 ("Lv." in English, "Poz." in Polish). A weapon with damage 0 (one in the
  new game save's bag) gets no damage badge.
- **The game counts only the bag:** `item_list_fill_and_sort` (`f_004b1510`) counts items with place 1 (bag) by id (ammo
  by their counts), and the hand slots show no count. The badges' hand count adds the hand's item to the bag's of its
  id. The bag never holds the hand's item.
- **Not seen:** the armour slot (no stats), the chest screen (`f_00456c60`, not badged). `ItemBadgesShot.sh` saves
  pictures.

## Items: the game's item objects
- **The level's object list holds every object type**, not only items; check the "is an item" method before reading item
  fields.
- **Using ammo never deletes the stack** (stops at 0); a thrown weapon deletes itself and equips another of the same id.
- **Moving counts between heroes does nothing if either side lacks a stack.**
- Study tools: `Tools/Analysis/Scripts/CompareItems.py`, `ItemsByOwner.py`,
  `Tools/Analysis/Ghidra/Scripts/FindFieldUse.java`.

## Ammo taken from a chest
- **Original bug:** taking ammo from a chest adds it to the hero's existing stack of that id and deletes the chest item
  either way, so ammo the hero has no stack for is lost. The port routes such items through the normal ownership path
  (`chest_take.rs`). Every hero's starting gear holds a stack of every ammo id (`Datamine.md`, "Ammo"), so how a hero
  comes to lack one in play is not known (not Medusa: she cannot be picked to take items). Repro: `ReproChest.sh`
  (`--level 01_port_store`, Sullivan's rifle and Uzi stacks deleted with `--repair-items`, then the store's chest: four
  rifle ammo items and one Uzi ammo).
- **Not determined:** how Cole's darts stack vanished from the save where this was found; a likely cause, not tested, is
  the inventory bug below followed by a location change.

## Empty chests drawn steady
- **The original's highlight:** `item_draw` (`f_004adb20`) pulses a ground item's alpha with the clock (|sin|) while its
  script's `visible` (+0x3a0 points at it, 0 before `class_init`) is non-zero and a hero is near (+0x2d4, set by the
  item's tick every 10 ticks within a fixed distance of any hero). It ignores `funcID`, so a chest (`ci_box.s`, which
  sets `visible`) pulses once open and empty as well. A chest's `funcID` is 1 closed, 7 open with items, 2 open and
  empty; `chest_take_items` sets it to 2 and `cnt_itm` to 0 once every row is taken, and `Open` sets 2 on a chest whose
  `cnt_itm` is 0. Only chests have `cnt_itm`.
- **Port** (`empty_chests.rs`): for an item whose script has `funcID` 2 and `cnt_itm` 0, the game's draw runs with +0x2d4
  cleared and the flag is put back after: the chest is drawn solid. A closed chest, empty or not, still pulses (it can
  still be opened). `--no-steady-empty-chests` keeps the original. Checked with `StoreChest.txt`'s input
  (`--level 01_port_store`, Take All) and F3 shots after it: drawn solid, see-through with the switch.

## Weapons lying in a location
- **The original** draws an item on the ground from its 3D model (`meshFile`), placed by a point and one angle, round the
  vertical (`item_draw`). Weapon models are made as they are held, so one lies as its place suits that: the Ion Rifle
  in a hole in the factory's wall and the Decoy on the garage's car look right, the Shotgun on the port's walkway
  (`01p_shotgun`) stood on its edge, its flat sides upright.
- **A model's own turn and offset** (`Model::turned_x` to `turned_z`, `offset`) are applied before the item's place and
  angle, the turn round z first, then the offset, in the model's units (× its `size` × `MODEL_SCALE` in the world). A
  weapon's fit it to a hand, and the same model is drawn there.
- **Port** (`lying_weapons.rs`): for the item's draw only, the Shotgun is rolled a quarter round its barrel (z) and moved
  so that its lower side is at the walkway's height, where Ovitz's feet stand (48; the item's own z is 50).
  `--no-lying-weapons` keeps the original. Seen with `--background --deterministic --skip-videos --skip-dialogues
  --level 01_port --repair-items "1000;run end_of_bridge UseItem decha Sullivan"` and pictures from frame 1200 to 1400
  (before frame 900 the arrival's scene, `port-arriv_at_port`, can cut the plank's off).

## Dynamic loot
- **Aim:** the chests' amounts of ammo, throwables and healing follow what the party has, so a hoarder finds less and a
  party in need more; the same items stay in the same chests. `dynamic_loot.rs` (its header has the rule) changes a
  chest when the player first looks into it, by `loot-difficulty`, and prints the party's stock, the targets and each
  row's amounts (`gorky17: loot: …`).
- **A need, not a factor:** scaling a chest by how low the party is gives most from the fullest chests, and a boost per
  ammo type rewards using one gun up. So a chest tops the stock up to a target, and one gun fills only a share of it.
- **The yardstick** is the enemies' health in a normal battle of the original (`BattleHealth.py`, checked in
  `RunReports.sh`; bosses and allies left out): port 214, sewers 190 (one battle), museum 349, city 392, laboratory 400.
  It is constant: the enemy health settings don't change the loot.
- **What a round is worth:** every gun uses one round per attack (the weapon classes share `f_004ce2c0`, vtable-only:
  ammo less one, or a thrown weapon marked deleted). Rifle, Uzi and shotgun lose 10% to medium armour, the pistol 15%,
  grenades and knives 15% (heavy: 15-30%).
- **When:** a location makes all its chests' items when it is first built, so only the chest's window
  (`chest_window_open`) sees the stock the player opens the chest with. It opens again at every look.
- **A chest's list:** the window finds a row's items by the names in the script's string `itm_N`, split at commas with
  `strtok`, which reads over empty names; taking a row empties its string. So a list ending in a comma still works and
  marks the chest as changed, and a save keeps it with the script's other variables. A row fits at most 12 items, a
  limit for throwables and healing items, an object each; ammo keeps its count in one object. Items made without an
  owner by `Item_New` and `Weapon_New` lie in the chest as its own do (place -1).
- **A row's line in a save** is `itm_N=name,name,...`, at most 127 characters without the line end. A save writes a
  script's variables as such lines (through a 256-byte buffer on the stack), and loading reads each into 128 bytes with
  the terminator, dropping the rest: the last name is broken, looking into the chest finds no such item, and the
  original shows a message box, which the port doesn't have (it stops). So items made for a chest get names of 6
  characters, and a row still too long has its last items made anew under such names. The names come from the row's
  first item, as heroes carry the items through the whole game.
- **One chest of the original is too long itself:** `01_port_citadel`'s 8 throwing knives take 165 characters, so there any save
  made before they are taken loses two of them and breaks a third. `mend` makes the list fit at every look, with the
  loot switched off too, and finds the items a cut list has lost by their names, also those that earlier builds
  added as `<first item>_more<i>`. `ChestLists.py` (checked in `RunReports.sh`) puts every row together for every
  number of items a difficulty can give: none is over 127, and no made name is used twice.
- **Rows added:** the window has room for 13 rows in memory and centres those it shows with its three buttons, 5 at most
  on the screen (no chest of the game has more than 4). It reads `itm_1` to `itm_N`, N being `cnt_itm`. The game can't
  add a variable to a compiled script, so every chest's script declares two rows more than its own (`spare_ammo.rs`).
- **A save sets a script's variables by name**; one the script doesn't declare is skipped, so saves load across builds
  that declare other rows.
- **Spare ammo:** the original's chests hold a sort of ammo only where its makers put it, so a gun run dry can stay so
  for many chests, whatever the party's need. `spare_ammo.rs` (its header has the rule) may add a few rounds for such
  guns, at random, fewer for the better ones. The chest's own rows don't pay for them; the odds, and two sorts of ammo a
  chest at most, keep the total near the original's.
- **Other containers:** the chief's safe (`.are`) and the three battle boxes (`.obs_i`) have the same `itm_N`, `cnt_itm`
  and `funcID` and open the same window (`f_0045b350`, `f_00457340`), so they change too. The park battle's `01pr_box2`
  lists its first rifle ammo item twice and its second never: the original gives the first one's 6 rounds twice, and the
  port counts 12.
- **How much loot the game has:** all its ammo and throwables are worth about half the health of all its enemies (at 55%
  of the listed damage a hit), yet a save at the end of the game with every chest emptied still held 1914 of firepower
  and 1605 of healing. So the player deals about 35% of the enemies' health with them (the rest with melee, weapons with
  charges and the rare heavy ones), and a stock of one battle's health lasts about three battles.
- **What the difficulties are for:** normal is a challenge at the original's enemy health; hard is one there too, and
  with 30% more (`--enemy-health 1.3`) for players who know the game.
- **They are drafted on a model** (`LootBalance.py`, checked in `RunReports.sh`): the game's battles and containers in
  order, played by a typical player (35% of the enemies' health by ammo and throwables, 30% healed: ends as that save),
  a thrifty one (25%, 20%) and a wasteful one (50%, 42%), who may be lopsided too and always fire the strongest gun that
  has rounds. Normal leaves the wasteful player nearly all of the original's loot and the typical one a bit over half of
  the original's final surplus; hard about a third of it, and a wasteful player runs short in some battles, fewer with
  the spare rounds, which a player who doesn't run dry never sees; easy keeps the typical player near the original and
  gives the wasteful one more, who then never runs out. The targets alone don't tell normal from hard before the city:
  the starting ammo keeps the port's stock above both, and the museum's battles bring it below both. So each has its own
  least (what a stocked party finds); the most (what a party in need finds) tells easy from the other two. The model
  knows no order of battles within a part and no missed chests, and fights the original's enemies: play decides.
- **Checking:** `ReproLoot.sh` (the port store's chest and the chief's safe changed, saved, loaded on another difficulty
  and taken; the city shop's with grenades added, also left full, saved and loaded; the citadel's with its long list;
  the silos' chest with spare rounds in two rows; the switches); the unit tests hold the agreed amounts.

## Items of heroes who leave or die
- **The game drops a leaving hero's items**; the port gives them to the leader (`party.rs`). It does not repair saves
  where a hero already left (`save_repair.rs` can).
- **Medusa has nothing to give:** only her own attacks.
- **Death is a deletion, not a departure:** scripts `DELETEOBJECT` the hero; the party flag stays 0. A level load does
  not go through the removal path. Repro: `ReproParty.sh` (Ovitz leaves in 01_port), `ReproMacFadden.sh` (MacFadden
  joins and is deleted in 02_serwers); both start from `--level` and act with `--repair-items` as the script commands
  do.
- **Not determined:** items found owned but at place 0 and position 0,0,0, which vanish at the next location change; one
  known cause is below, `Item_SetPlace` is another candidate.

## The dialog asking how many to give
- **The original** (`count_dialog_open` `f_004b2fb0`, `_update` `f_004b3110`, `_draw` `f_004b3330`, `_close`
  `f_004b3280`, `item_count_transfer` `f_004b3630`): opened for ammo, or when the hero has more than one of the item. The
  inventory screen runs it itself; opened by a give from the battle panel it is the current mode and draws the panel
  first, at 260, 140 in any frame width. The count starts at 1 and goes from 0 to all of them; Accept with 0 gives
  nothing and closes. Its buttons and texts have their places in a table, moved by 260, 140 at the first opening, and
  `giveman.spr` has the panel (147 × 168) and its four buttons pressed.
- **Here** (`count_dialog.rs`): the update and the drawing are replaced; opening, giving and closing stay the game's. The
  panel is put together once per loaded set from frame 0's columns and rows, the item's box wider and the count's box
  wider and taller (the pressed looks of - and + with it). Frame 0's dark insides have marks that show as a pattern when
  repeated, so both boxes are filled from the inventory's background (frame 0 of `inventory.spr`), which has the same
  material in large pieces: its description box and its bag. The slider's handle is the metal of the scroll bars'
  (frame 1 there, its rows 2-26 and columns 3-11) turned sideways. Both by our own reference, as the game loads that set
  only while the inventory is open. The dialog keeps the giving and the receiving hero, whose small portraits (frame 2
  of the hero's portrait set, as on the battle panel) are drawn left and right of the item. The receiver's number counts
  items as the dialog's opening counts the giver's: those of the same id and owner, wherever they are (for ammo, their
  counts).
- **Limit:** the slider's handle moves over 96 pixels, so with more items than that it skips some counts; - and + reach
  them.
- **Check:** `INPUT=Source/Verify/Inputs/InventoryCount.txt Source/Verify/Repro/ReproBattle.sh --headless --deterministic --trace-game --quit-after-frames 520 --dump-items 510`:
  a `count dialog:` line per button and change of the slider, then 3 Pistol Ammo left with the first hero and 9 more
  with the second.

## The heroes' counts while giving
- **The original** has two give modes, objects of their own that `enter_give_item_mode` (out of battle) and
  `enter_battle_give_item_mode` make current with the item picked in the list; the item is in the mode's object, at 0x68
  out of battle and at 0x6c in one (0x68 is there the mode before). The mode ends before the count dialog opens. In the
  inventory the item dragged is `HELD_ITEM`, which still belongs to its hero until it is dropped on another.
- **Here** (`give_counts.rs`): the numbers count as the count dialog does, so the giver's includes the item on the mouse.
  The inventory draws the portraits, their marks, then the item's description, the bag and last the held item; the
  numbers go in before the description, so the held item covers them.
- **Check:** `INPUT=Source/Verify/Inputs/InventoryCount.txt` as above, or `BattleItemList.txt` with `--quit-after-script 60`:
  a `give counts:` line per hero whose number changes.

## An item held on the mouse when the inventory closes
- **Original bug:** closing the inventory (Escape) with an item on the mouse leaves it at place 0, lost; the port puts
  it back in the bag (`inventory_close.rs`). Repro:
  `INPUT=Source/Verify/Inputs/InventoryEscape.txt Source/Verify/Repro/ReproBattle.sh --background --deterministic --quit-after-frames 420 --dump-items 415 [--no-return-held-item]`
  (from the new game save: Cole's pistol picked up, then Escape); fixed: the log line and the pistol at place 1; original:
  no line, place 0.

## The observatory's Stun Gun
- **The game has two Stun Guns:** the port chief's safe (`01_port_chief`, `sejf_are.are`) and chest
  `box01_observatory_itm.itm` in `03_museum_observator` (`Datamine.md`, "Weapons"). A chest's `init` names its rows
  (`itm_1`…, a row's instance names joined by commas, `cnt_itm` rows) and `post_init_box` makes the items (`Weapon_New`,
  `Item_New`).
- **How the hook sees script files:** `script_preprocess_file` gets a location's own file as `name?location`
  (`box01_observatory_itm.itm?03_museum_observator`, also a template made by `Weapon_New`,
  `cw_shocker.s?03_museum_observator`), an `#include`d one as its bare name (`ci_box.s`).
- **When the chest is made,** the carried heroes and their items are already objects of the level, the heroes with their
  party flags, but the party list (`PARTY`) is still empty: it is rebuilt after the level's objects. So the party is
  judged by the heroes' flags.
- **Loading a save compiles the chest's script too:** `load_game` (`f_00472400`) rebuilds every location of the save
  before it returns, compiling each object's script again, the save's current location first (with the heroes in the
  object list), then every other location (with no heroes in the list). The chest's items then come from the save as
  objects of their own: `post_init_box` makes nothing.
- **Port** (`stun_guns.rs`, chained in front of enemy_damage.rs on the same hook): when a hero with party flag 0 owns an
  undeleted Stun Gun (item id 52), the chest's row and its `Weapon_New` line are rewritten after the original appends
  the file: one stack of darts (`03mob_darts1`, 5). Logs `gorky17: stun guns: …` either way. Inside `load_game` (hooked
  to mark it) the chest is left alone, without a log. `--no-stun-gun-darts` keeps the Stun Gun.
- **Saves from before:** `Tools/RepairSaveStunGun.sh SAVES` takes `03mob_shocker01` out of the newest save and adds 5 to
  its owner's darts (`save_repair.rs`, `replace`), then quick-saves to slot 31; the Stun Gun must be in the bag, not in
  a hand. Checked on a copy of a museum save (Trantigne's, darts 3 to 8; a second run finds nothing to replace).
- **Checked:** `--level 03_museum_observator` (a new game's party, no Stun Gun) logs "the party has none" and the chest
  makes `03mob_shocker01` (`--dump-items`); with the condition forced in a temporary build, it makes `03mob_darts1`
  (count 5) and no Stun Gun. Loading a save in `05_laboratory` whose Sullivan holds the port chief's Stun Gun logs
  nothing about stun guns. Unit test: the rewrite.
- **Not run end to end:** reaching the observatory with a Stun Gun needs a save or a playthrough. `--level` starts a new
  game; the Stinger's battle reached by `--level` stays on its grid after the summary (no level to return to); in
  `03_museum_oldship` the one exit marker on screen leads to `03_museum`.

## Using items one after another
- **The original ends use mode after each item** (each bandage is its own object); out of battle the port picks up the
  next of the same id (`item_reuse.rs`). Repro: `ReproItemReuse.sh`.
- **Battles keep the original:** a use is the hero's turn action; chaining would allow every item in one turn.

## Healing items
- **What a use does** (`hero_apply_healing_item` `f_0048ff50`, on the target hero, with the item and its user;
  `use_healing_item` `f_0047b900` then uses the item up whatever happened): nothing at all when the item's healing value
  (`hp` in its script) is 0. Otherwise, by item id: 1044 (combat gas antidote) clears the poisoned count and heals
  nothing; 1047 (tranquilizer antidote) clears tranquilized and heals nothing (its `hp = 10` only gets it past the
  check); 83 (painkillers) clears enraged and 1043 (pills, "a medical agent with a side effect") sets it to 2, both then
  heal; 1049 (the cut unknown drug) acts as 1043, 1044, 1045 or 1047 at random; every other item heals by its value,
  plus ceil(value × 0.15) when the user's id is 0x18 (MacFadden: the C runtime's `ceil`, op code 0xc, then truncated),
  capped at the maximum. `use_healing_item` (cdecl: user, target, item) then unequips the item from the user only, so an
  item in another hero's bag is used up where it lies.
- **The kind 0x14 items** (`HealingItems.py`, checked in `RunReports.sh`): food (id 69) 20, adhesive tape (72) 30,
  bandage (71) 35, painkillers (83) 10, crazy tablets (1042) 40, healing ointment (1045) 50, medical kit (1048) 80,
  pills (1043) 100, unknown drug (1049) 120, gas antidote (1044) 0, tranquilizer antidote (1047) 10. Hero ids: Sullivan
  20, Ovitz 21, Trantigne 22, BT 23, MacFadden 24, Slavsky 26, Kozov 27, Hutchens 29.
- **The gas antidote does nothing in the original:** its script (`ci_gas_antidotes.s`) sets `hp = 0`, so its case never
  runs, though its description says it removes gas poisoning. The count it clears is the one gas grenades and the
  Invisible's attack start (`fighter_start_state` kind 3). A second poisoned count (kind 8, also labelled "poisoned") is
  started only by the hit method of attack class 125, which no template uses; the antidote leaves it.
- **Port** (`gas_antidote.rs`): the antidote's value is 1 during the original's call and 0 again after it, so the game's
  own case runs: the poison is cleared and nothing is healed. The script's value stays 0. Checking:
  `ReproGasAntidote.sh` (Sullivan poisoned and given an antidote with `--repair-items`, then the antidote used on him in
  the first battle); the fix logs `gas antidote: sullivan poisoned 3 -> 0` and the label is gone; with
  `--no-working-gas-antidote` he stays poisoned. Both use the antidote up.

## Inventory screen redraws
- **The game draws the whole screen each time**, its opaque background first, at 30 fps while flipping at 60. The
  window draws it from the game's sprites and texts ("The interface drawn on the GPU" in `Interface.md`), so nothing of
  the frame before can stay.
- **Check:** `InventoryFastDrag.txt` with `--check-interface-lock --metal-scale 2 --save-screens` reports nothing, and at
  frames 326 to 332 `_shown` has no scraps at the tooltip's edges, with the neural upscaler too. The model's own
  pictures are drawn only without `--deterministic`.
- **Where the picture is read** (the original look) only changed pixels are repainted: filtered output must repaint
  neighbours as far as the filter reads, or tooltip and drag fringes stay (`render/renderer.rs`).
  `Tools/Analysis/Scripts/CheckTwin.py` compares a saved twin (`frame_N_full.png`) with its game picture scaled by the
  sharp filter.
