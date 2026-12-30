# Enemy AI, damage and health

## Enemy attack damage
- **Where it comes from:** an enemy's attack is a weapon whose `.wpn` file includes its attack template (`wp_*.ss`) in
  its `init`. The template sets `classType` and `max_damage` (some also `longAttack`, `secondaryWeapon`,
  `attackEffectDelay`); no `.wpn` file sets them again, and no template sets the armour shares (`lightArmor` etc., 0;
  they count only against enemies). `weapon_create` (`f_004b4c10`) makes the class `classType` names (one per monster
  attack, 0x65-0x7f and 0x3e9-0x3fc); `weapon_init` (`f_004cde30`) binds the variables by pointer, so the last
  assignment in `init` is the weapon's damage. Two templates can share a class and a name id: the Nato's and the
  Specnaz's rifles (0x7f, 98), Kozov's and Lamare's pistols (0x7e, 49).
- **The script text:** `script_compile` (`f_0044b8a0`) allocates 64 KB for a script's text, `script_preprocess_file`
  (`f_0044b570`) appends the file's lines to it, each `#include` or `#inherit` line replaced by that file's lines
  (recursively), then the text is compiled and freed.
- **What the classes do** (read from their constructors and hit methods; not each seen in a run): every reach tile does
  100% of the damage, except Lucy's Distant Attack (50% at 5 tiles) and the Puppet's (20% on part of its reach);
  Grandma's Mad Attack reaches every tile within 10. One tile per hit, except Garcia Long, Fatman Long, Stinger Short
  and Reverend Insect (2), Jet Elmer Long, Harvester and Medusa Long (4), the Squeaker (12) and a 9-tile blast for Fang
  Long, Sister of Mercy, SmokeRider, Stinger Long, Incubus, Schizo Gas and both Messiah attacks. The hit method (vtable +0xdc)
  starts a state before the damage: poisoned (Invisible), tranquilized (Needle, Medusa Short, Guard Attack 2, Schizo
  Tranq), flammable (Hornet), burning only on a flammable target, which stops being flammable (Garcia Long, Headnail,
  the human enemies' pistols and rifles; the heroes' weapons: "States and the status label" in `Runtime/Interface.md`). Reverend
  Insect (frozen) and Stinger Long (tranquilized) start their state and deal no damage; Schizo Gas starts none. Only the
  pistols and rifles can miss. Medusa Short recharges for 4 turns when used, as the Stun Gun ("Recharging" in
  `Runtime/Interface.md`; the port's count is longer). Every enemy attack's damage type is 6, which no armour or
  bestiary immunity covers, except Medusa Long (3) and the Nato captain's Energy Thrower (the heroes' class 7, type 11).
- **Port** (`enemy_damage.rs`): a `replace` hook on `script_preprocess_file` appends `max_damage = N;` after a template
  the table names (`enemy_damage.txt`, built in; `--enemy-damage FILE` another; `--no-stronger-weak-enemies` none) and
  prints `gorky17: enemy damage: wp_x.ss OLD -> N`. Saving is not offered during a battle, so a battle's weapons always
  come from the scripts. `--dump-items` prints each weapon's damage and the party's health.
- **Checking:** `ReproEnemyDamage.sh` (the port silos battle): the RC28's weapons have 25 with the table, 10 without,
  and an RC28 hits Trantigne for 25 instead of 11.

## Enemy AI
- **No rules, only a score:** `enemy_plan` (`f_00498d30`) tries every path the enemy's walk range allows (step 1.0
  straight, 1.5 diagonal, standing still included; `enemy_plan_step` `f_00498ed0`), scores the square each path ends on
  (`enemy_plan_score` `f_00499170`, or a class's copy) and keeps the best; a tie goes to the shorter path. If the
  winning square has an attack, the enemy attacks after the walk.
- **Score** = aicAttack × best attack − aicDefense × threat ∓ aicPlayerDist × walking distance to the nearest hero.
  - **Best attack:** over the enemy's attack patterns from that square, the hit cells summed: a hero (`is_hero`, so the
    `.hro` allies such as Hutchens too) counts (strength + 5) × the cell's weight (the reach tile's range efficiency,
    from `weapon_reach`), doubled for a hero of fighting kind 5 (`Unit::kind`); any other unit counts −5 times that (no
    friendly fire); the `aiTarget` hero in mode 1 counts 100 times. No state of the target and nothing the attack's hit
    does counts: a flammable hero that Garcia's Long Attack would set on fire counts as any other. Scored only when the
    enemy can attack (no `attackLock`, not frozen or tranquilized) and is not heading to a Decoy (below).
  - **The Decoy stops attacks:** at each enemy turn the game lists the grid's units of type 0x1d (vtable +0x2c), which
    only the Decoy's `Distractor` is, as points to go to (`GOAL_POINT_COUNT`). A fighter's `heading_to_points` is set
    when it is put in the object list (`fighter_start` `f_0048e840`, vtable +0x20; its constructor clears it), so while
    a Distractor stands, an enemy that has not reached it scores no attack at all and walks to it (the distance to the
    nearest one weighs 10000 times as much). `enemy_plan` first clears the flag for an enemy that resists distraction
    (bestiary resistance 3, the script's `prDist`; the check is `bestiary_reveal`, so it floats "Osłona przed wabikami"
    over the enemy (in the original only the first time per kind) and the card's icon follows: set for the Squeaker,
    Lilith, Lucy, the Harvester, the Invisible, the Stinger, the Incubus, the SmokeRider, the Guard, Fatman, Grandma,
    the Judge, the cripple and the children, Medusa and the bosses; not for the Garcia, Hound, Headnail, Jet Elmer,
    Cutter Pill, Fang, Hornet, Needle, Pain God, RC28, Reverend Insect, Siner, Sister of Mercy, Sphinx or the soldiers),
    and the commit clears it when the nearest Distractor is within one square of the enemy's first square (walking
    distance below 2), so an enemy that starts its turn beside a Decoy spends that turn on the Decoy and attacks from
    the next. `hero_turn_reset` (`f_0048f6f0`, at the heroes' turn starts) sets it again only on the party, so each
    enemy follows a Decoy at most once a battle.
  - **Where the Decoy fails in the original:** with no free way to any Distractor from a square (other units around it
    or in a passage) `path_distance` gives -1 and the square counts 100, so when no square has a way the pull is gone
    and, with no attack scored, the threat alone moves the enemy (it backs off or shuffles). The pull is aicPlayerDist ×
    distance × -10000 in 32 bits: with the Hornet's aicPlayerDist 3000 a no-way square's 100 overflows to a large
    positive score, so a lured Hornet prefers squares with no way to the Decoy. The 13 classes with their own score
    (vtable 0xe0, such as `garcia_plan_score` `f_004dfe40`; `character_create` picks them by `classType`) never read the
    flag or the points, so they ignore the Decoy; all of them resist it but the Garcia's (`classType` 1, class 0x50de58:
    the shared fighter class with its own destructor and a score that picks the short or long attack by its health), so
    a lured Garcia shows no immunity and attacks as usual. The Garcia's copy also lacks the shared score's + 5 on a
    hero's strength and its doubling for a hero in state 5. Seen in `01__port_park` (`BattleDecoyPull.txt` with
    `--no-weaker-decoy`).
  - **Garcia's two attacks:** `garcia_plan_score` weighs an attack whose `secondaryWeapon` is set (only
    `wp_garcialong.ss` among Garcia's) only while Garcia's health is below half its maximum (the double 0.5 at
    0x508cc8), and the others (the Short Attack) only from half up: a healthy Garcia never uses its Long Attack, a
    wounded one never its Short Attack. Only this copy and one other class's read `secondaryWeapon` (also set by
    `wp_guard1.ss`, `wp_guard3.ss`, `wp_stingershort.ss`). The planner lists as the enemy's attacks the weapons in play
    whose owner is its name (`.wpn` files: Garcia's Long Attack in place 10, the Short Attack in its hand, 11).
  - **Threat:** per hero, for every cell, how hard that hero could hit it next turn after walking (`hero_threat_map` for
    each hero, max per cell, one layer per hero, up to 32); the score sums the layers (`threat_at`).
  - **Distance:** a breadth-first walk to a cell next to the hero (`path_distance`, through `grid_cell_free`: floor with
    nobody on it); no path counts 100. The walk queues squares in a FIFO with no bound (8 bytes each from 0x6b75d0: x
    and y bytes, the distance as a float) and marks one in a 50×50 visited map (0x6b6c08) when it is taken, not when
    queued, so a square is queued once per neighbour; steps go north, east, south, west (1.0), then NW, NE, SE, SW
    (1.5), each allowed when `grid_cell_free` answers for the edge cells of the unit's 1×1, 2×2 or 3×3 footprint
    (`f_0049a110`, up to 60 asks a square). It answers the distance of the first square taken whose box (the footprint
    and one cell around) holds the target, which with diagonals at 1.5 is not always the shortest, and -1 after walking
    every reachable cell when none does.
  - **Cost:** the search scores a square once for every path that reaches it, distance included: in the hotel entrance a
    search asks 50–410 distances for 25–85 squares and targets, and a hero with no way to it costs a walk over the whole
    reachable floor each time. **Its sign flips:** with no attack it is subtracted (move closer), with an attack it is
    added, so an attacker picks the attack square farthest from the heroes.
- **Per-monster script variables** (each monster's `.ss` in `other.dat`): `aicAttack`, `aicDefense`, `aicPlayerDist`,
  `aicGuardDist`; `aiMode` 0 hunts the nearest hero, 1 only `aiTarget`, 2 stands still (no plan at all), 3 guards
  `aiGuardX`/`aiGuardY` (distance to that point × aicGuardDist instead of the heroes'); `moveLock` stops the walk
  search, `attackLock` the attack scoring. Most monsters use 2/10/100 (defense/attack/player distance); the Kozov, NATO
  and Specnaz soldiers 20/100/100.
- **Why distant enemies back off:** out of attack range only threat and distance count, and squares several heroes can
  reach next turn cost more than many steps of distance earn, so the best square is often outside the heroes' reach,
  away from the fight. The same happens when no hero can be reached (every square's distance is 100), which other units
  standing in the way cause: the distance walk treats any occupied cell as a wall.
- **Read from Ghidra's decompilation and the scripts;** the port's logs confirm the search, the weights and that other
  units block the distance walk (in the hotel entrance's battle most enemies had no free way to any hero).
- **Port** (`enemy_ai.rs`): when the plan has no attack, the game's own search (`enemy_plan_step`) runs again before
  `enemy_plan_commit` queues the plan, with the threat capped at one square of distance (aicPlayerDist / aicDefense),
  aicAttack ×100 (any attack wins), and a hero with no free way measured through the heroes and enemies (lifted off the
  grid for that walk; crates and walls still block) + 2, else straight + 10. The plan is kept when it attacks, in aiMode
  2 and 3, or with moveLock. The game's pause after an attacking enemy is set as `enemy_plan` would.
- **Port, the soldiers' best shot** (`enemy_ai.rs`): when the plan's attack is a soldier's gun (`SOLDIER_GUN_KINDS`: the
  Specnaz, the Nato soldiers, Kozov, Lamare; aiMode 0 or 1, no moveLock), the search runs again with aicAttack ×100,
  aicPlayerDist 0 and aicDefense 1, and the `threat_at` hook answering the threat × the soldier's aicDefense, less
  aicPlayerDist for each square of range distance (the larger of the x and y steps) to the nearest hero of the score's
  list (only the aiTarget unit in aiMode 1) up to `--soldier-max-distance` (4), plus 100 × aicPlayerDist for each square
  beyond it. Why: with their 2–3 squares of walk and aicDefense 20, the threat near the heroes outweighed the difference
  between a 50% and a 100% shot, so with the falloff (`gun_falloff.rs`) they still shot from 5–6 squares and stepped
  back. Now the strongest shot within the walk wins, and the walk ends as far back as it allows up to the distance kept
  (a square beyond it costs more than any threat, less than a step of efficiency). If the search ends without an attack,
  the game's plan is kept; every other enemy keeps it too. Checked with `Source/Verify/Measure/CompareEnemyShots.sh`
  (logs `enemy ai: … soldier's shot: the game's from … -> from …`, distances to the nearest hero): in the crossing most
  shots now come from 3 squares (from 5–6 in the original) and most walks end at 4. Off: `--no-soldier-best-shots`.
- **Port, the planner's cost** (`enemy_ai.rs`, on in every search, the game's and the second): `path_distance`'s answers
  are kept for the search by square and target. The search moves only the enemy it plans (`unit_grid_move`) and scores a
  square right after moving it there, and nothing else changes the grid meanwhile, so a distance from a square is the
  same each time it is asked. `grid_cell_free` is not hooked: the way through the heroes and enemies lifts them off the
  grid's cells for that walk (the cell's unit cleared and put back, `BattleGrid::with_units_lifted`), which the walk
  then reads as the game does; a replace hook on it cost more in the bridge's dispatch than the check itself, on every
  one of its calls. Each search logs `enemy ai: search took N ms: A distances asked, M measured`. `--no-plan-cache`
  measures every distance anew; `--check-plan-cache` measures each kept answer again and logs any that differs.
  Checking: `Source/Verify/Measure/ComparePlans.sh` (its header) plays five battles (the hotel entrance, the crossing,
  the port park's Decoys, the Incubus, the museum's monuments) against a baseline build and compares every plan line and
  turn file; cost: `Performance.md`, "Hitches".
- **Port, the Decoy** (`enemy_ai.rs`): a lured enemy (`heading_to_points` while a Distractor stands; aiMode 0, 1 or 3,
  no moveLock) gets the same second search, its way to the Decoy always measured through the heroes and enemies (lifted
  off the grid likewise; walls and crates still block), with no margin, else straight + 10: the Decoy lures for one
  turn, so a lured enemy takes the short way and stops behind the units in it rather than walk a long way round. The
  threat cap and attack boost apply only when the enemy AI change is on. A Garcia's search runs with the shared fighter
  class's vtable on the unit (`Unit::with_shared_score`, only for a class that differs from it in the score and the
  destructor alone), so `enemy_plan_score` scores it and the Decoy holds it. After the commit the plan's last step
  (`ACTION_RUN_END`) becomes an `ACTION_TURN` to the nearest Distractor (angle atan2 of the world y and x differences
  from the last walk step's point, as a walk step faces; the turn's angle is the queued step's float at +4) and a new
  `ACTION_RUN_END` follows it, so a lured enemy that stops short still faces the Decoy (a walk otherwise ends facing its
  last step). **The Decoy lures for one enemies' turn:** the game lets an enemy go only when its walking distance to the
  Decoy is below 2 (the commit's check) and the Distractor has no lifetime (`ft_distractor.ss`: 1000 health, an empty
  update), so one whose way stays blocked would never attack again, and the item is back in the bag for every battle.
  Once let go, an enemy follows no later Decoy in that battle (only the heroes get the flag again), so a Decoy placed
  beside an enemy (as beside a hero in melee) loses that enemy for every later one; after the commit of a lured enemy's
  plan the flag is set again, and the expiry is the only release. At the start of `enemy_turn_end` each Distractor in
  the goal list is taken off the grid (`unit_grid_remove`), set away and given `ACTION_START_FADE`: the fade counts down
  only for a character both away and fading (`character_update`), then marks it deleted and the location tick removes
  it; GOAL_POINT_COUNT is set to 0. The rings around the Decoy are an effect of their own (sprite "disturb", made on the
  tile by the throw, not by the Distractor): every 32 ticks a ring starts in a free slot (5), grows and fades, and the
  effect never ends by itself, so it outlives the Distractor; the nearest to each Distractor is marked (a high bit in
  its tick count) and its hooked tick then starts no new ring and deletes it once the growing ones have ended. An enemy
  that acts twice stays lured for both actions. The item stays disabled until the battle ends, as the game keeps it.
  `--no-weaker-decoy` turns all of this off, with the Decoy's click check (empty_attack.rs).
- **Checking:** each second search logs `enemy ai: … -> …` (`lured` for a lured enemy); run
  `--level 04__city_hotelentrance --skip-intro-videos --input Source/Verify/Inputs/BattleSqueaker.txt` with and without
  `--no-aggressive-enemies`. The `decoy` group places three Decoys in `01__port_park` in three turns
  (`BattleDecoyPull.txt`): a Hornet walks to the first, another waits behind the units in its way and then stands beside
  the second (without the flag set again it attacks in the third's turn), a Garcia comes near without attacking and
  every lured plan ends turning to the Decoy (`turns to the Decoy`, 18 in all); at each turn's end the Decoy fades out
  (`has had its turn`), its rings die out (`have died out`) and after the third they fight; with `--no-weaker-decoy` a
  Hornet walks away and the Garcia and, from the third turn, the other Hornet attack. Its screens (`--save-screens`)
  show the lured enemies facing the Decoy; `--dump-items` showed the Distractor gone from the object list after the
  fade.
- **Port, the fire combo** (`fire_combo.rs`): the attacks whose hit sets a flammable target burning
  (`IGNITING_ATTACK_KINDS`: Garcia Long and the Headnail's) go for the flammable heroes. Only the Hornet makes heroes
  flammable, and only `01__port_park` puts Hornets with Garcias (no battle has Hornets with Headnails). While an enemy
  plans with a flammable hero on the grid whose armour does not stop the fire (only with
  `--no-flammable-beats-immunity` can it: `Interface.md`, "States and the status label"), a healthy enemy's
  igniting attack that `secondaryWeapon` would leave out has it cleared until the plan is committed, and `weapon_reach`
  of an igniting attack gives each reach tile whose hit (`Item::hit_tiles`) covers such a hero efficiency 255 (2.55
  times the usual 100, the most the byte holds) in the planner's list, and an attack let in that way 0 on its other
  tiles, so it counts only for the combo. The plan keeps only the tile's x, y and nothing else reads `secondaryWeapon`,
  but `enemy_plan_commit` rolls the attack (`attack_start`) inside `enemy_plan`, and the roll's efficiency comes through
  `weapon_area`, `weapon_reach_at` and so `weapon_reach` too: left on, the boost multiplied the strike's damage by 2.55
  (Garcia's Long Attack 70 and more instead of about 30). So the changes end with the search, in the commit's hook after
  the second search and before the original commit. `hit_tiles` goes through `weapon_area`, `weapon_reach_at` and
  `weapon_reach` again, and the score asks for the same list again for each tile's hit, so the changes are worked out
  once per attack and square in a plan. `--no-garcia-flammable-ai` turns it off.
- **Checking:** each enemy planned while a flammable hero stands logs `fire combo: NAME …` with the commit's rolled
  damage, and `setting a flammable hero on fire` or `hitting a flammable hero without fire`. Without `--enemy-damage` in
  the run below, the Long Attack rolls 29.
  `--level 01__port_park --skip-intro-videos --deterministic --input Source/Verify/Inputs/BattleFireCombo.txt --enemy-damage Source/Verify/Inputs/FireComboDamage.txt --repair-items "900;state Sullivan 4" --quit-after-frames 6000`:
  the first Garcia sets Sullivan on fire with its Long Attack (kind 102); with `--no-garcia-flammable-ai` it slashes him
  (101) without fire. Without the repair, Hornets make the heroes flammable and the combo comes in the sixth enemy turn
  (18000 frames); a temporary log there showed Sullivan's burning at 3 and his flammable count cleared after the hit.
  The other Garcia stays on its square all battle in both runs, with no attack from there.

## The Stinger's battle
- **The original's places:** a battle's `.lev` places every fighter in `restore` (`PlaceActor("name", x, y)`, the unit's
  lowest column and row). In `03__museum_stinger` (8 × 17 squares, row 16 nearest the camera) the heroes stand in rows
  2-4, the far end, and the Stinger, 3 × 3, from row 12, near the camera: the other way round than the way they come
  from and the fence it jumps from in the cutscene (`Stingermus.avi`). At the start the game turns each side toward the
  other by itself.
- **The opening camera:** `camera_centre_party` holds the camera on the party every tick from the battle's opening to the
  end of its dialogue, and not again in the battle. From the original's places that shows the Stinger too, whose stare
  and eyes the heroes talk about.
- **Its Long Attack is unfinished:** its reach steps name a hit shape for each direction (0 up the rows, 1 right, 2
  down, 3 left), but only shape 0 has tiles, the 3 × 3 blast, so aimed any other way it hits nothing and the planner
  never picks it. The game's other blasts use shape 0 in every direction. From the original's place the heroes are up
  the rows, which hides it until they walk round the Stinger. `--dump-reach` shows it (`reach shapes`, `stingerlong`).
- **Port** (`stinger_sides.rs`): the rows in the `.lev`'s lines are mirrored in the script text (the same lines in the
  English and Polish releases), and before `weapon_reach` every step of the Long Attack gets shape 0. The opening
  camera is held higher, at the map's top, so that both sides are in the picture. Off: `--no-swap-stinger-sides`, all as
  the original.
- **Checking:** `--level 03__museum_stinger` logs `stinger sides: …`, and the replay it records has the squares
  (`base/`) and the plans (`replay.txt`). With the turns ended at once, the Stinger's plans mirror the original's turn
  for turn: the Long Attack from the first turn on, from the same distance. `--log-camera` shows the opening camera's
  place.

## Enemy health
- **Health is script data:** a fighter's health and maximum are its script variables `hp` and `max_hp` (the fighter
  constructor `f_0048e0a0` binds +0x248a8 and +0x248ac to them), set by its template (`ft_*.ss`, included in the `init`
  of its `.ftr` or `.hro`) when the battle's level loads. Nothing else in the scripts reads or sets an enemy's health. A
  `.hro` may set its own after the template (the wounded Lamare of the last battle: 30 of 100).
- **Boss fights are marked by the game:** every level has the script variable `bossmonsterLevel` (the level constructor
  `level_init` `f_004b4620` binds it at +0x394, a pointer); the `.lev` init of 10 battles sets it to 1 (`Datamine.md`,
  "Combat encounters"), and `change_location` picks the boss music by it. The last battle (`05__lab_thelastbattle`,
  Mutated Dobrovsky) does not set it.
- **No saving in a battle:** the Escape menu offers "save" only outside battles, so a battle always starts from its
  level's files. `enemy_turn_start` (`f_00498310`, cdecl, one byte) is called with its opening flag only in some battles
  (not in the first or the Stinger's), so it is no battle-start signal. A level's objects are made right after
  `level_init`, before the location's next tick.
- **Characters met earlier are carried:** every hero and character the party has met (the party, and those met but not
  in it: Kozov, BT, Slavsky and Medusa in the museum) is carried from location to location as the same object with its
  health, together with the items in the bags, and stays in every battle's object list (disabled when not in the party).
  When `level_init` starts, the object list holds only these (the last location's own objects are gone); the new level's
  objects are added after. Loading a save does not run `level_init`: its objects come from the save. Nor does
  entering the port (`--level 01_port`); `change_location` runs for every arrival. A new game started
  by the console (`--level`) has met nobody yet, so a battle loaded that way holds only the party. Seen in a played
  game's Stinger battle (quick save in the observatory, walking into `fight_stinger`): Kozov (max 390), BT (670) and
  Slavsky (260) were in its list.
- **Sides:** a character from a `.hro` file is of the heroes' class (and `is_hero`) before it joins too: Medusa in the
  corner battle (locked in place, `moveLock` and `attackLock`), the Singing Mutant on the barge, Hutchens at the factory
  entrance, the wounded Lamare of the last battle, and the characters met earlier. All of them show info, and `is_enemy`
  (vtable +0xd8, what `enemy_turn_update` asks for the enemies' turn) is 0 for them and the party and 1 for every enemy,
  `.ftr` Lamare (`05__lab_lamare`) and crazed Medusa (`03md_medusa1`) included: the allies are units the enemies go for
  (Garcia attacks the Singing Mutant). Seen with `--level` in the battles named under Checking. The corner battle's
  `medusa.hro` joins in the observatory (`HERO_EnableEnumerate`) as that object, so she keeps the health she ended the
  battle with; her crazed fight has its own `.ftr` (`03md_medusa1`).
- **The museum terminal** (`03mm_monitor.hro` in `03__museum_monitor`, "Monitory", 75 HP, armour 0) is what the party
  protects there (the dialogue's note: "protecting the monitors"): placed amid the party, locked in place (`moveLock`,
  `attackLock`), and the enemies go for it. Its `classType` 5, set by no other `.hro` or `.ftr`, makes
  `character_create` build a class of its own (0x50df40): the heroes' class with its own drawing (vtable +0x50 is
  0x4bcf90, not `character_draw`), so it is neither in the bridge's fighter list nor a character to `as_character`; its
  `hp` and `max_hp` are bound as any fighter's. Its `is_hero` and `shows_info` (vtable +0x64, +0x74) are the heroes'
  methods, both 1, so `cursor_text_draw` draws its info as a hero's (the port's card: a green bar). Not checked: whether
  the battle is lost when it dies (no script says so).
- **Port** (`enemy_health.rs`): the first location tick after a level is made, in a battle, multiplies the health and
  maximum of every fighter on the enemies' side (`is_enemy`) by `--enemy-health`, a boss's by `--boss-health`
  (both 1.0 by default); a value a factor other than 1 changes is rounded up to a multiple of 10 (at 1.3: 60 → 80, 100 → 130). The bosses are
  the enemies with the battle's highest maximum in a marked battle, and `schizo` in the last one; Lamare in his own
  battle is scaled as any enemy. Crazed Medusa is left out by her object name; in the corner battle she is an ally, so
  she joins with her own health. The museum terminal (by its class) gets 115 times `--enemy-health` instead of its 75
  (the enemies there hit harder than the original's); `--no-tougher-enemies` leaves it at 75. The Singing Mutant on the
  barge (by his object name, `01bg_msm`) is an ally but scaled by `--enemy-health` as the Garcias he has to survive (90
  → 120 at 1.3). He is met only there, so no later battle scales him again.
- **Checking:** each fighter logs `enemy health: …` (the terminal and the Singing Mutant `(protected)`); seen with `--level` for
  03__museum_monitor, 01__port_citadel, 01__port_store, 01__port_truck, 01__port_barge, 03__museum_stinger,
  03__museum_corner, 03__museum_guard, 03__museum_medusa'sdeath, 04__city_crossing, 05__lab_incubus, 05__lab_lamare,
  05__lab_thelastbattle, walking into the first battle (`ReproBattle.sh`), and walking into the Stinger's battle from a
  played game's observatory (the characters met earlier left out).
- **Health raised in saves:** builds that scaled every fighter not in the party raised the characters met earlier in
  every battle, and allies who join (Hutchens) by one step; saves keep it. Levelling does not raise a hero's maximum (a
  museum party with thousands of experience each is at its files' `max_hp`), and characters who travelled with the party
  a while have experience (BT 212, Slavsky 1385), so experience cannot tell a raised maximum. The raise can: ×1.3
  rounded up to tens each time, so a raised maximum lies on its file value's chain (BT 100, 130, … 670; Kozov 95 … 390;
  Slavsky 150, 200, 260). `Tools/RepairSaveHealth.sh SAVES` repairs a saves folder once (a development tool, nothing at
  run time): it loads the newest save, gives every `.hro` character on its file value's chain that value back
  (`--repair-items` `health`, health in proportion) and quick-saves to slot 31. Saves are compressed, so the game does
  the repair. Seen with a museum save: Kozov 390, BT 670 and Slavsky 260 back to 95, 100 and 150, kept when loaded
  again.
