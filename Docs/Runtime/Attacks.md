# Attacks and damage

## Aim cancelled by a click on the battle panel
- **Original quirk:** in target-picking modes the game never asks the battle panel, so a left click on the panel hits
  the tile hidden behind it; only a right click cancels. The port cancels instead (`aim.rs`); in item modes a click on a
  hero portrait is still a target.
- **Not run:** only the attack aim is reachable in the scripted battle (`aim` group).

## Attacks: hit chance and damage
- **Range efficiency:** entering the aim, the weapon lists the tiles it reaches with a hit shape and a share of its
  damage (100% at its best range; `weapon_reach`). The crosshair's frame is that share in tenths, not a hit chance. The
  hit's base is share × damage / 100.
- **Reach patterns:** a weapon's reach is a pattern of tile steps its class's constructor writes into the weapon
  (`Item::reach_step`), each with its hit shape and efficiency; `weapon_reach` walks it from the attacker's tile, each
  line stopping at a unit or off the floor, and the planner (vtable +0x100), the aim and the roll (`weapon_reach_at`,
  `weapon_area`) all go through it. `Datamine.md`, "Reach", lists every enemy attack's (`ListEnemyReach.sh`,
  `--dump-reach`). The heroes' rifle and pistol hit at 100% to 3 squares, then 75%, 50% and 25% to 6; every enemy attack
  hits at 100% to its full reach (but Lucy's at 5 and the Puppet's), so the soldiers' guns (the Specnaz and Nato rifles,
  Kozov's and Lamare's pistols, to 6) outgun the heroes' beyond 3, and the planner, which adds the distance to the
  heroes to an attack square's score ("Enemy AI" in `Runtime/EnemyAI.md`), keeps them there.
- **Port, the soldiers' guns** (`gun_falloff.rs`, before `weapon_reach`): a weapon of `SOLDIER_GUN_KINDS` (126, 127) has
  its pattern's efficiencies set to the heroes' guns' by range distance (the larger of the x and y steps), once, as the
  pattern stays changed. The planner weighs the shot by it and the roll's base is that share, so the soldiers shoot from
  nearer and hit less from afar. Checked with `Source/Verify/Measure/CompareEnemyShots.sh` (the crossing and the lab's
  two soldier battles; it reads the square each shot is fired from in enemy_moves.rs's plan lines): with the falloff
  alone the Specnaz shot from 3–6 squares instead of 5–6, for about 16 damage a hit instead of 23; the soldiers'
  planning ("Enemy AI" in `Runtime/EnemyAI.md`) brings them to 3. `--dump-reach` after the enemies' first plans shows the
  soldiers' patterns as the heroes'. Off: `--no-soldier-gun-falloff`.
- **The heroes' stats** (the stats popup's rows; the level-up's points add 1 each, `level_up_accept`): **Health** raises
  the maximum (`max_hp`), not the current health. **Walk range** (`walk_range`) takes no points. **Luck** (`luck`, ≤ 100)
  is the critical chance below. **Accuracy** is the miss limit below. **Counter attack** is the counter chance
  ("Counter-attacks" in `Runtime/EnemyTurns.md`). **Calmness** shows `rage` / `max_rage`: each hit of more than 0 damage
  (`fighter_take_hit`) adds 1 to `rage` while `max_rage` is above 0, and at `max_rage` the fighter is enraged (1) and
  `rage` starts again from 0; a point raises `max_rage`, so more hits are needed. A hero's end of turn (`f_0048f790`)
  takes 1 off enraged, so rage from the enemies' turn lasts the hero's next turn (the pills' 2, used in its turn, that
  turn and the next). Enraged: half the hit chance, double damage; its attack on a square next to it zooms the camera
  in. The scripts' own `calmness` variable is read only into an unused field. Start values (first battle): Ovitz 150 HP,
  luck 25, `max_rage` 11; Sullivan 130, 30, 10; Trantigne 120, 20, 14; BT 100, 25, 12; all walk range 4.
- **Misses:** only 7 of the 72 weapon classes can miss (`Item::can_miss`, vtable +0xc4). Limit c = accuracy + exposure ×
  (100 − accuracy) / 10 (attacker's +0x248b4, target's +0x24a14, truncated), halved when the attacker is enraged; a roll
  of 0-100 above c misses, so (c + 1) / 101 hit. Every attack misses a unit of kind 0x12 unless the attacker stands on
  tile 10, 18.
- **Damage roll** (`weapon_attack_roll`; not attack kinds 9 and 0x12): skill s = 10 × the weapon's level (an enemy 100),
  capped at 100 before the roll; y = s / 100 ± (r / 100)^8 for a roll r of 0-100, kept in 0-1; damage (1 + y) / 2 ×
  base. The full spread is always 50-100% of the base, but the eighth power puts half the rolls within 0.4% of s and
  four in five (r ≤ 80) within ±0.168. Then a hero's hit above 3 is critical (1.2×) when two rolls fall below its
  critical chance (luck, +0x248b8); an enraged attacker doubles it.
- **The target** (`fighter_take_hit`): +2 from the side (over 0.2375 π off its facing), +4 from behind (over 0.7125 π),
  none for kind 5; 0 when immune to the weapon's damage type (8 types: the bestiary or its armour item; a hit reveals
  it); a hero subtracts its armour; an enemy's armour class 0-2 lets through 100 minus the weapon's light, medium or
  heavy share; half while defending, 1.5× while frozen. Further impacts of one attack vary by −17, −10, +10 or +17%. Two
  fighter classes have their own hit function. The Puppet's (fighter class 13, the `04__city_passing` boss;
  `f_004e1bb0`, read from the code, not seen in a run) does nothing while +0x3114 is set; otherwise, with an attacker,
  it measures the attacker's direction against its facing as the base does and, unless that is over 0.7125 π (the base's
  "from behind"), passes the base a tenth of the damage, at least 4. So only hits from behind (a cone of about 104°) do
  full damage, with the +4. The other class's hit function is not read.
- **The bestiary** (0x6d2070, keyed by the unit's kind id) keeps, per kind, the 8 immunities (1 immune, 2 immune and
  shown) and the armour class + 1 (negative until shown). `bestiary_known` only reads it (the icons under the name).
  `bestiary_reveal` (`f_004caa80`) answers an immunity (slots 1-8, the scripts' `pr*` order) for a hit's damage type, a
  state, a Decoy (`enemy_plan`, slot 3) and two energy weapons' hits (slot 4); the first time it finds one not yet shown
  it floats `string.tab` 800 + slot ("Osłona przed …"; 807's typo "Odłona" is corrected by `text_localization.txt`) over
  the unit and marks it shown, later times answer the same silently. **Port** (`immunity_messages.rs`): a shown immunity
  is put back to immune before the original runs, so the text floats every time. Checked: in the hotel entrance with a
  Decoy placed both Squeakers show "Osłona przed wabikami" in their first turn, one with `--no-immunity-messages`.
- **Hit shapes:** a reach step names one of the weapon's four hit shapes (`Item::area_tile`, offsets from the target
  tile; `weapon_area`), and `weapon_targets` lists each unit on the shape's tiles once, however many of them it stands
  on. `--dump-reach` prints every weapon's steps and shapes (`reach shapes` lines).
- **The Uzi's burst** (attack kind `BURST_GUN_KIND`, 25 damage as the rifle): it fires along the four straight lines
  only (no diagonals; 100% to 3 squares, then 75%, 50%, 25% to 6) and its hit covers three tiles side by side, the
  target's and the two beside it across the line of fire (shape 0 for a shot along y, 1 along x). It makes one impact,
  so in the original it pays only against enemies standing abreast: a large enemy on two or three of the tiles takes
  one rifle shot's damage. **Port** (`uzi_burst.rs`): while the Uzi's `weapon_hit` runs, a unit on several of the
  hit's tiles takes 80% of the rolled damage, and the same again for each further tile while the gun fires. The game
  queues a wait of 80 ticks for the attacker after the shot; the muzzle flashes for about its first half, then the gun
  comes down, so the last hit lands 45% into it (2 hits: ticks 0 and 36; 3 hits: 0, 18 and 36). Each later hit is a
  `weapon_hit` of its own from the location's tick, with its target list (`weapon_targets`) cut to that unit, so the
  side or back bonus, armour, rage, experience (floated 40 ticks after its hit) and a kill count as for any impact, but
  not as another use of the weapon. The hits stop when one takes the unit out. A unit on one tile takes the rolled
  damage. The aiming card shows the hits' sum. Off: `--no-uzi-hits-each-tile`. `aim` group: at the first battle's
  spider, on two of the tiles, the card reads 14-16 and it takes 2 hits of 8 (rolled 10); 9-11 with the switch.
- **Where the roll's efficiency comes from:** `attack_start` asks the weapon's reach method (vtable +0x104) whether the
  target tile is in reach. `weapon_attack_roll` then takes the efficiency `weapon_targets` returns, which is what the
  weapon's area method (vtable +0x108) returns; the aiming mode calls the same method every update to fill its blast
  tiles. For most classes these are `weapon_reach_at` and `weapon_area`, which look the tile up in the reach list. The
  air strikes (Missile, Thunderbolt) have their own: reach returns shape 0 for any tile, area fills the usual blast and
  returns 100. They list no reach tiles, and their roll and hit are the shared ones.
- **Obstacles in a battle:** barrels and breakable crates are `.obs` files (`Fighter.s` with `obs_barrel.ss` etc.: 1 HP,
  explosive with an `explodeWeapon`), placed on grid tiles like units, and an attack lists and hits them with the
  fighters. The preview leaves them out of its cards but keeps them in the miss roll's "first unit".
- **Several units:** the attack rolls once (miss and damage; the miss with the first unit's exposure), then every unit
  in the weapon's area around the target tile (grenades, flame throwers) takes that damage through its own
  `fighter_take_hit`. A few weapons deal no damage (only a state) or deal it only when their state takes hold.
- **The hover info** (`cursor_text_draw`, for units whose vtable +0x74 is true) is drawn from the mouse's position and
  TOOLTIP_TEXT (the name), so it can be drawn anywhere by setting both around the call. Only the battle's normal mode
  and the aiming mode call it. The normal mode draws the name only through it; the aiming mode then also draws
  TOOLTIP_TEXT at the mouse. In the normal mode heroes don't show it (as in the original). Its health bar is a sprite
  set (frame 0 the bar, frame 1 the red fill one pixel right, as wide as itself less one times the health's share,
  truncated); the port repaints a hero's fill green after the draw, each pixel scaled by its red against the fill's
  middle row so the light top and dark bottom rows stay. (The battle panel's strip under a portrait, behind the HP
  numbers, is teal, 33, 97, 107, not green.)
- **The Invisible is unseen** (kind 0x78; `05__lab_generatorentrance`'s five; the one in `04__city_mfd` is scripted, off
  the grid): a character's body is drawn only at opacity (+0x311c) 255, translucent in the late pass between, and
  placing a kind 0x78 fighter sets it to 0. `character_play_animation` fades it in (opacity 255, draw state 6 rising,
  "in_fadein.wav") for its `traf` (hit), `sm` (death) and `chod` (walk) animations, and out (draw state 6 falling,
  opacity 0 at its end) for any other but its idle and `atak`, so a hit that takes health shows it briefly and one that
  takes none (the Dart Gun) leaves it unseen. It stays on the grid, so aiming and attacks cover it. Its bestiary row
  starts with all eight damage types immune but not shown, yet grenades and pistols hurt it.
- **Port** (`unit_cards.rs`, `attack_preview.rs`): in a battle the hover info is a card beside its unit, not at the
  mouse. While aiming, each unit the hit covers gets one, with the damage for rolls 0-80 (with the bonus of a weapon
  level past 10, "Weapon levels"), the hit chance and the attacker's weapon level on its left; this excludes critical
  hits, the further impacts and the state-only weapons. An enemy's immunity and armour count only once the bestiary
  shows them; an unknown armour class leaves armour out and adds "?". Each card hangs below its unit's body (halfway
  from its place in the world, the middle of its tiles while it stands, to their lowest corner on the screen), centred
  across them, kept on the screen and moved only to clear another card. The unit's grid tiles are no anchor: a planned
  enemy is on its last square before it attacks and walks ("Simultaneous enemy moves" in `Runtime/EnemyTurns.md`), and the
  enemies' turn keeps showing the unit hovered when the heroes' turn ended (the normal mode's update, which picks it,
  doesn't run then, its draw does). Its screen rectangle is none either, not even as the start of the search for the
  tiles' screen point: it changes with every animation frame and is much larger than the body, and the game's picking
  takes whole pixels, so the search's end depends on its start by a few pixels (a Sphinx's card jumped while aimed at).
  A unit at opacity 0 (an unseen Invisible) gets no card, hovered, aimed at or attacked; an attack's target gets its
  card back while a hit shows it (`ReproInvisibleCards.sh`). `aim` group (`BattleAimPreview.txt`); the layout has a unit
  test.
- **A grid place on the screen:** battles draw with perspective (`models::PERSPECTIVE` set), so the tile picking
  (`screen_to_ground`) is not affine there. It hands the screen point plus the camera's view to `screen_to_world`
  (f_00496790: with perspective it truncates the point to whole pixels and casts the camera's ray to the ground at
  PICK_GROUND_Z), then divides the world point's offset from GRID_ORIGIN onto GRID_X_AXIS and GRID_Y_AXIS (tile x, y
  spans x to x + 1) and truncates. Without the truncation that is smooth, so a grid place's screen point is found by
  Newton's method from a nearby guess (three steps, the slope over 8 pixels; the widescreen zoom undone before and put
  back after). Checked: each unit's tile middle picks back to its own tile. A large monster stands on several tiles,
  each grid tile naming it as its unit; `tile_x`, `tile_y` is one of them.
- **An attack's course:** `attack_start` (`f_0047c120`, thiscall, `ret 1Ch`: attacker, its tile, the target tile, the
  weapon and a flag, 1 from the aiming mode; `this` holds the grid pointer first) serves heroes and enemies alike and
  returns 0 once the attack has started: rolled and the attacker's actions queued. The attack's steps
  (`attack_queue_steps` `f_004896b0`, by the weapon's class) are `ACTION_ATTACK_BEGIN` (5), the turn (0x12), the
  animation (`ACTION_PLAY`, 0x14: done at once, the animation plays on), an `ACTION_WAIT` (0x16) of a tuning variable's
  ticks, the hit (`ACTION_CALL`, 0x1f, of `attack_effect_start`) with its effects (`ACTION_EFFECT`, 0x20: the muzzle
  flash at "two_hands") and short waits, then `ACTION_ATTACK_END` (6); the soldiers' rifle: "attack_sniper", 59 ticks to
  the hit, the shot's sound at frame 50. A hero's click queues them at once. A hero's attack on a neighbouring square
  that is critical or made enraged first queues the camera's close-up (0x29, about 20 ticks, when attacker and target
  fit the frame), and the hero is not busy until it is over. An enemy's `attack_start` comes when its plan is committed,
  before any of it plays: the walk (0x11), the waits 0x32 and 0x33, then the attack's steps (about 2 s later in the
  first battle), and its busy countdown stays up until the whole queue is done. The hit is timed by the wait, not by the
  animation's frames: a melee hit lands inside the animation (the spider's bite about 0.9 s into 2.5 s); a projectile's
  after it (a rocket's about 0.6 s after). A hit target may play a short action of its own. After the click the aiming
  mode cancels back to the normal mode, whose draw (`f_004556b0`) shows only the hovered unit's info.
  `location_mode_draw` (`f_0045ac10`, cdecl, no arguments) calls the current mode's draw in every mode, so it is the one
  place to draw on top of any battle mode.
- **Port** (`attack_cards.rs`): every fighter on the attack's area tiles, and the museum terminal, gets a plain card
  (name, health, icons; no preview rows), merged with the cards the modes draw, from the first tick the attacker's
  current action is the attack's own wait to the hit (the first `ACTION_WAIT` among the steps `attack_start` queues)
  until the attacker is past that attack's waits (some classes queue more after the hit: the spider's wind-down, the
  Invisible's poisoning), a target's health has changed (or 2 s have passed: a miss) and the living targets stop acting,
  then 1 s. The attacker's later actions and busy countdown do not count. The attack is found by its queue index, not by
  the attacker's current action: an enemy's attack starts when its plan is committed, simultaneous enemies commit the
  next plans before it plays (so several attacks are followed at once), and their steps held back leave the attacker
  with no current action for a while. When a target's health drops, the part of its bar the hit took is painted right of
  the game's fill in the attack preview's dim colour (the bar's red or green at the pulse's darkest), stays 0.35 s and
  shrinks to the fill over 0.35 s, so it ends within the 1 s after the hit; the cards never end while it shrinks. A
  second hit before it is gone starts it again from what it shows. A killed target keeps its card, below its body (the
  game takes it off the grid at once), without holding the attack up. An enemy hit in its own turn (a counter-attack)
  keeps its queued actions while the level-up screen that hit opened is up, so its card stays until the 15 s limit. The
  cards belong to the board: while a screen over it is the current mode (level-up, victory, battle summary, game over)
  or a panel popup is open (not while aiming), all of them, the hovered unit's too, are drawn before the mode's draw,
  which covers them; the normal mode itself draws its panel and popups first and the hover info last
  (`BattleCardsPopup.txt`). In the first battle the rocket that kills the spider leaves its card below the body until
  the cards end (`ReproDeath.sh`). In the first battle a rocket at the spider shows the card 3.18 s, the spider's bite
  at Sullivan 2.98 s (it winds up during its waits: "Aiming ahead" in `Runtime/EnemyTurns.md`) (`cards` group,
  `BattleAttackCards.txt`); in `05__lab_generatorentrance` an Invisible that walks up and attacks Jarek shows his card
  6.25 s, through the poisoning (`BattleInvisibleAttack.txt`). In `03__museum_monitor` the enemies' attacks at the
  terminal (tile 10,9) show its card, 150 health then less after the hit (`ReproTerminalCards.sh`). Not run: several
  targets in one blast, a miss, an enemy that acts after its attack.
- **Not run:** several cards at once (the first battle's and the hotel entrance's units never stood in one blast),
  widescreen, a weapon that can miss, a known armour class, an immune enemy, a side or back hit. Seen: the spider
  (rocket launcher, grenade from beside it, hovered in the normal mode), a hero in a grenade's blast (green bar).

## Melee weapons and the Pistol
- **Original:** of the melee weapons the game gives (attack kind 10), the Axe has 20 damage, the Baseball Bat and the
  Crowbar 15, the Bayonet 10; the Pistol has 15 (`Datamine.md`, "Weapons"). The Pistol can miss, needs ammo and loses
  damage beyond 3 squares; a melee weapon always hits (its class, vtable 0x50c4ec, answers 0 to `Item::can_miss`),
  needs none and reaches 1 square. Against medium and heavy armour each of them loses at least as much as the Pistol
  (15% and 25%; the Bayonet the same, the Axe 20% and 30%). They all gain levels alike ("Weapon levels"), and a weapon
  used every turn gains them faster than one kept for its ammo.
- **Port** (`hero_weapon_damage.rs`): Axe 18, Baseball Bat 14, Crowbar 12; the Bayonet keeps 10. The Axe stays above the
  Pistol on purpose, as a weapon a hero can specialize in: it still hits less hard than the Rifle (25) at the same
  level and only next to the enemy. `max_damage` is a script variable of the weapon's object and saves keep it, so it is
  set on the objects once `change_location` or `load_game` is through, and to the original's with
  `--no-balanced-melee-damage`, also in a save made without it. A replay recorded without the setting keeps the
  original's.
- **Checking:** `--level 01_port --dump-items 300` (the three lie in the location) lists their damage;
  `gorky17: weapon damage: …` lines name each weapon changed.

## The bottles
- **Original:** the Petrol and the Vodka Bottle are the same weapon (class 20, one use): 5 damage and a flammable target.
  They differ only in what armour stops: petrol loses 20% to medium and 40% to heavy armour, vodka 30% and 60%.
- **Port** (`hero_weapon_damage.rs`): the Petrol Bottle deals 10, set as the melee weapons' damage is (above), and the
  original's 5 with `--no-stronger-petrol-bottle`.
- **Checking:** `--level 03_museum_oldship --dump-items 300` (two lie in its chests) lists their damage.

## The Time Bomb's two weapons
- **Original:** the item (`cw_time_bomb.s`: 80 damage, medium armour stops 15%, heavy 20%) only places the bomb, an
  object that keeps who placed it. As it goes off (`Runtime/EnemyTurns.md`, "Explosions at the turn's start") it makes a
  weapon of its own from `wp_timebomb_explode.s`: 40 damage, the name and damage of a barrel's explosion, and no armour
  percentages, so armour classes stop nothing. The item's numbers reach the item box and never the blast. Both weapons
  are attack kind 9, which skips the damage roll: weapon level, critical hits and rage change nothing. Whoever placed
  the bomb gets the credit for its hits. The target's side still counts (`fighter_take_hit`).
- **On the grid** the placed bomb is a unit (class 0x50e3c8, built on the fighters' base, 1000 HP), so a line of fire ends at
  it. Its hit method (vtable +0xcc) is empty and it refuses every state, so nothing but its count (2, drawn over it)
  sets it off. Only its class's explode method (+0xe8) counts down, at each enemies' turn's start, and explodes at 0.
- **The large bomb** of `03__museum_redcard` (the script's `PutLargeTimeBomb(5,8)`, the only call in the game) is a
  class of its own (0x50e4b4) with the same empty hit method and a count of 6; at 0 it kills every fighter, which loses
  the battle.
- **Port, shot bombs** (`time_bombs.rs`): `weapon_reach` runs with the heroes' bombs off the grid when its lines end at
  units, so shots pass over them (the enemies' planner asks it too) while a bomb's own square stays in reach. A hit
  with damage sets a bomb off 4 ticks later through the game's own explode method, its count put to 1 first: the
  blast, whose kills they are and the wait for the attacker stay the original's, and a bomb in the blast follows 4
  ticks after. `ENEMY_MAIN_PHASE` is 0 meanwhile, as at the turn's start where the original's bombs explode: else a hero
  hit could roll a counter-attack at the bomb. A state alone (gas grenade, Matches) never reaches the hit method. The
  large bomb is told apart by its explode method and left alone. `--no-shoot-time-bombs` turns it off.
- **Checking the shot bombs:** the `bomb` group: a pistol shot over a bomb at the spider (out of reach with the switch
  off), one bomb shot and setting off another, and the museum battle, whose bomb shrugs off a shot and goes off in the
  sixth enemies' turn. `gorky17: time bomb: …` lines name each bomb hit and going off.
- **Port** (`bomb_damage.rs`): the item gets the blast's numbers, set on the objects where `hero_weapon_damage.rs`
  sets its own, as saves keep them; the blast is untouched. `--no-real-bomb-damage` sets the original's, also in a save made
  without it. All the game's Time Bombs are made as their location loads (the museum, the city, the laboratory).
- **Checking:** `--level 03_museum --dump-items 300` lists the damage and armour percentages of the three in its chests;
  `gorky17: bomb damage: …` lines name each one changed.

## Weapon levels
- **Original:** a hero's weapon list (up to 50 entries of item id, level, hits) gives its level with each weapon; a
  weapon not in it is level 1, and a fighter that is not a hero counts as 10 (`item_level_for_hero`). After an impact's
  targets, `weapon_hit` counts one hit (`hero_weapon_hit`) when the impact listed at least one unit (a hero or an
  obstacle counts too), the roll did not miss and the attack's class is not 0x11; damage and kills go to the hero's own
  experience instead. The hits are never reset: level n goes up when they reach entry n of the table at 0x528c8c, 2, 4,
  6, 9, 12, 15, 19, 23, 28 for levels 2-10, then 1,000,000, so 10 is the cap. Level-ups past 10 would read the text that
  follows the table. A level-up shows the message 0x209. The heroes' set-up and a script command's handler set levels
  directly (`hero_set_weapon_level`).
- **The level's only effect** is the damage roll's skill (10 × level, capped at 100): the damage clusters at (1 + level
  / 10) / 2 of the base, 55% at level 1 to 100% at 10, a straight line. At level 10 half the rolls give the full damage
  and the Rifle (25) averages 23.9; a weapon type a hero has not used starts at 55%, so a well-used weak weapon can
  outdo a new stronger one for its first hits.
- **Port** (`weapon_levels.rs`): from level 10 on the hits go on to levels 11-20 at 33, 39, 45, 52, 59, 67, 75, 84, 93,
  103 (the original's step continued; a weapon that reached 10 with more hits goes up one level a hit until caught up).
  The damage goes on along the original's line, 5% of the weapon's damage a level, never a flat amount, so that a
  well-used weak weapon does not outclass a newer, stronger one: for a hero's attack with a weapon past 10, the rolled
  damage is multiplied by (10 + level) / 20 after the original roll (rounded; 125% at 15, 150% at 20). That equals
  lifting both caps to the level: the roll keeps its shape and bad rolls, and critical hits and rage, multipliers too,
  come out the same. A miss and a hit of 0 stay; attack kinds 9 and 0x12 get nothing. The aiming cards scale their range
  the same way; the inventory keeps the weapon's own damage. A weapon type new to a hero still starts at level 1: no
  levels are carried over from other weapons. `--no-higher-weapon-levels` turns it off.
- **Checking:** `cards` group: `--repair-items "…;level Sullivan 12 44"` gives Sullivan level 12 with the rocket
  launcher and 44 hits; the rocket at the spider rolls 70 × 22/20 = 77 (69, 76 with `--no-record-battles`, which keeps
  the animations' random numbers in the game's sequence: "Battle replays" in `Runtime/Testing.md`), the card shows 70-77 (64-70
  with `--no-higher-weapon-levels`) and the hit raises him to 13 (`weapon level: …` lines with `--trace`).

## Attacks on empty ground
- **Original:** `attack_start` refuses only a tile off the grid, a tile out of the weapon's reach (message 0x202 and the
  "battle_noammo" sound) and a weapon without ammo; the target tile's unit is never required. So a click in the aim on
  any tile in reach spends the hero's action, a unit there or not.
- **Every hero weapon aims** through `enter_aim_mode` (vtable +0x6c is 1 for all 24 hero classes);
  `target_ground_mode_update` (`f_00452ac0`, panel button 4) is the push: it moves a unit next to the hero one tile on.
  The base hit (`weapon_hit`) touches only the units `weapon_targets` lists on the area tiles (fighters and obstacles).
- **What still acts on an empty tile** (read in Ghidra, not each seen in a run):
  - **Time Bomb** (class 9): reach is the four tiles straight next to the hero that are walkable and have no unit; the
    hit (effect kind 0x25) creates `TimeBomb%d` from `ft_time_bomb.ss` there. Its area is the 8 tiles around the target,
    the hero's own among them.
  - **Decoy** (class 18, `cw_actracting_device.s`): reach is the four tiles next to the hero, a unit's tile among them;
    its area is the target tile alone. Its hit (`f_004b9750`) calls `f_004bdb40`, which creates `Distractor%d` from
    `ft_distractor.ss` only on a tile whose floor bit is set and that has no unit (grid cell +0xc, away or not), then
    empties the item's place and the owner's held weapon either way and disables the item (`enabled` 0); it is not
    marked deleted and keeps its owner, so when the battle ends it is enabled again and back in the owner's bag: the
    Decoy can be used once in every battle. Seen with `BattleDecoy.txt`, `--victory 1750` and `--dump-items`: place 0
    and disabled after the hit, place 1 and enabled in the location after the summary. Seen in a run (the new game save,
    `BattleDecoy.txt`, `--no-weaker-decoy`): on Ovitz's tile the hero's action is spent, no `Distractor` object appears,
    Ovitz takes no damage and the item leaves the hand and the bag (place 0); on a free tile `Distractor1` appears and
    the decoy stands there.
  - **Napalm Launcher** (class 16): after the base hit its method +0xf4 sets each of its 3×3 area tiles burning (tile
    byte +5 = 3; `grid_tile_ignite`), counted down about once a round from the enemy turn's update, and makes the one
    `BurningGround` that draws them (`Fire.md`); a fighter on a burning tile catches fire
    at its turn's start and after an action.
- **Tile fire from other weapons:** the pistol, rifle, Uzi, shotgun, flame thrower, rocket launcher, grenade and Molotov
  call a method (+0xf8) that lights an area tile only when its fuel byte (+4) is set. Nothing found sets it: the grid's
  setup and the fire only write 0, and the petrol puddle effect's creator has no callers (cut). Not checked: whether a
  location's data copies it in. The petrol and vodka bottles only make a unit flammable, the gas grenade only poisons
  units; neither leaves anything on the ground.
- **Port** (`empty_attack.rs`, after aim.rs in the `aim_mode_update` hook): a left click on a tile in reach whose area
  tiles hold no enemy and no obstacle (attack_preview.rs's list without units away; heroes, the museum terminal
  and a time bomb the hit does nothing to don't count) is cleared from `MOUSE_PRESSED` before the original runs, so the aim stays, and `battle_noammo` plays as
  `attack_start` plays it (`sound_slot_play` at the interface's sound place, volume 1). A blast that reaches an enemy
  goes off with heroes in it too. A tile off the reach is left to the game (its message and the same sound). Classes 9,
  16 and 18 are left to the game, except a Decoy click on a tile in reach without room for it (no floor or a unit there,
  as its hit checks): refused the same way. `--no-refuse-empty-attacks` turns off the empty and party-only checks,
  `--no-weaker-decoy` the Decoy's (and the Decoy's other changes, enemy_ai.rs), each alone. `aim` group: a fists click
  on an empty tile, a rocket whose blast covers only the party (ignored) and one at an empty tile whose blast reaches
  the spider (fired), the Decoy on Ovitz's tile (ignored, also with `--no-refuse-empty-attacks`) and then on a free one
  (placed), and with `--no-weaker-decoy` used up on Ovitz's tile.

## Delayed blasts
- **The Incubus's attack (kind 1008) throws a blast instead of hitting:** its steps wait `attack_incubus_delay` (15
  ticks), start effect kind 0x2a of `attack_effect_start` (`f_004863c0`; `incubus_mine_create`), then wait
  `attack_incubus_delay2` (90). The effect is an object (vtable 0x50adf8, "KulaExpl", type 3, `f_004a5840`) that holds
  the weapon, the attacker, the target square and a count: a glowing ball held at the attacker's hands for a count of
  ticks (+0x3b4; the middle of its model's attachments `kula1` and `kula2` in the pose of the moment,
  `character_attachment_point`), which then flies to the square and floats there, its count set on landing to
  attack_ball_exp + 3 (3, at least 2). Each enemies' turn's start counts it down while above 1 (vtable +0xc0), and the
  turn's explosions ("Simultaneous enemy moves" in `Runtime/EnemyTurns.md`) call +0xc4 (`f_004a61d0`), which at 1 calls the
  weapon's `weapon_hit` with the stored attacker and square (the weapon's last roll; no hit once the Incubus's body is
  gone), plays `kula_explo.wav` and ends the object: it goes off at the start of the enemies' turn after next. Effect
  kind 0x2c (`f_004a6460`) makes one in the mode that hits on arrival; whose attack that is was not checked. Seen in a
  replay of `05__lab_incubus`: the blasts of the enemies' turn 2 went off at the start of turn 4
- **No planner knows where blasts lie**, the game's and ours alike, so an Incubus can walk onto its own or another
  Incubus's; in that replay one killed itself (50 damage). Port (`incubus_blast.rs`): a hit by the Incubus's attack kind
  on a unit of the attacker's kind (every Incubus is one) deals nothing; `gorky17: incubus blast: …` is logged.

## Double attacks
- **One impact deals the damage:** `attack_effect_start` (`f_004863c0`) calls the weapon's `weapon_hit` (`f_004cf210`,
  vtable +0xf0) when the effect starts; melee kinds at once. Unless the rolled damage (+0x1a9c) is below 0, it lists the
  units in the hit area anew (`weapon_targets`, vtable +0xe8: the reach from the attacker's square, each line stopping
  at the first unit on the grid) and hits each with the rolled damage (vtable +0xdc, mostly `fighter_hit`, which skips a
  unit that is away or dead, +0x3114), then varies the damage for a further impact. A missed roll (+0x1a94 set) floats
  string 0x208 ("Pudło"/"Miss") over each listed unit instead and plays `miss01` or `miss02`. The reach's lines stop
  after the first square whose grid cell holds a unit (`weapon_reach`'s stop flag, which `weapon_reach_at` sets; nothing
  on the unit itself is read). With the target out of reach at the impact (a unit on the line since the roll), the list
  is empty and nothing shows, neither the hit nor the miss: in the original nothing moves between the roll and the
  impact.
- **Three animations strike twice:** Garcia's Short Attack (class 0x65) and the Sphinx's (0x6d) make a second impact
  (effect kind 7 after 5) 19 ticks after the first with `apply` 0, which shows the hit and deals nothing; the Squeaker
  (class 0x6f, effect kind 0x1b: the impact and a screen shake) makes none for its second strike.
- **Timing from the animation's sounds:** each model's `gfx_3d\<mesh>.ani` (`Datamine.md`) lists its animations' frames
  and the sounds played at given frames, and an attack plays a frame a tick. The Squeaker's `atakL` plays `sqattack.wav`
  at frames 422 and 449, its impact 2 ticks after the first; Garcia's `atakost` plays `gsword2.wav` and `gsword.wav` at
  382 and 408, its second impact on the second sound. The Sphinx's `atak` (from frame 398) plays `Sfattack1.wav` and
  `Sfattack2.wav` at 400 and 431, but its impacts come 28 and 47 ticks in, as the jaws close: go by the picture there,
  not the sounds. A temporary log in `sound_slot_play` (`f_004327f0`) with the tick count shows when sounds start;
  `Tools/Analysis/Scripts/CropGrid.py` lays saved frames out side by side.
- **Port** (`double_hit.rs`): the first impact deals the rolled damage's larger half; the rest lands at Garcia's or the
  Sphinx's own second impact, made a damaging one, or 27 ticks after the Squeaker's first, from the location's tick. Its
  damage numbers go a line below the first blow's (battle messages: class 0x50925c, y at +0x300 rising a pixel a tick
  once their flash is over), which have risen too little to clear them: the digits are 23 pixels high, a line is 26. `--no-split-double-hits` turns it off.
- **Armour counts twice:** a hero's armour and the side or back bonus apply to each blow, so against armour the attack
  does less in total than one hit (Garcia's 25 against Kevlar's 7: 11 instead of 18; the Sphinx's 10, two bites of 5,
  does nothing from the front to a Bulletproof Vest's 5). Accepted as a side effect.
- **Checking:** `--level 01__port_barge` (Garcia on the Singing Mutant, 13 + 12), `--level 01__port_bulldozer` (the
  Sphinx on Sullivan, 5 + 4, 130 to 121) and `--level 04__city_hotelentrance` (the Squeaker on Trantigne, 15 + 15, 120
  to 90) with `--input Source/Verify/Inputs/BattleSqueaker.txt`; each blow logs `double hit: …`, `--dump-items` shows
  the health.
