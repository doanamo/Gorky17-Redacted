# Turns: enemy moves and aiming ahead

## Enemy turn pauses
- **The original waits on fixed countdowns** in the enemies' turn (`enemy_turn_update` `f_00498650`, once per tick from
  `enemy_turn_mode_update` `f_00454c80`), ticks at 30 a second: 80 at the turn's start while "Enemy Turn" shows
  (0x6c4ea0; 90 after each time bomb or Incubus mine that explodes then, "Simultaneous enemy moves"), 80 after an enemy
  whose plan ends in an attack (0x6c4ea4, set by `enemy_plan` `f_00498d30`), 60 after each start- or end-of-turn effect
  on a unit (0x6c4ebc). Before an attack the enemy queues two wait actions, kind 0x32 (15 ticks) then 0x33 (45, the
  camera on the attacker and the target), counting down its +0x32bc. Between enemies it otherwise moves on the tick the
  last one's busy countdown (`unit_busy`, +0x319c) ends. The Invisible's attack (`attack_queue_steps`, class 0x78) has a
  pause of its own in the queue: after the hit and 40 ticks it fades out (draw state 6, over in about 17 ticks) and
  waits 80 ticks more, unseen for most of them, before the turn goes on.
- **Not pauses:** walking (action 0x11), turning (0x12) and the attack itself (its animation and the wait 0x16 from its
  start to the hit: "An attack's course") are animation time.
- **Port** (`enemy_turn.rs`): each countdown is cut to a share of its length (33% by default, at least 1 tick; the pause
  after an attacking enemy is removed by default, so the next enemy starts on the next tick as after any other enemy) on
  the first tick after the game sets it; the acting enemy's counter only while its action is 0x32 or 0x33, so heroes'
  actions keep their timing. The attacking enemy's wait between a call and a draw-state step (0x1f, 0x16, 0x2d: the
  Invisible's after its hit, standing seen) is cut to the share when it starts (39 ticks become 13). Its wait between a
  draw-state step and the end of the draw state (0x2e), the Invisible's after its fade-out, counts as the pause after an
  attacking enemy: it ends once the gap's share has run and the body is unseen (opacity 0), by default at the fade's end
  (79 ticks become 18).
- **Checking:** each cut logs `enemy turn: pause …`; run
  `--level 04__city_hotelentrance --skip-intro-videos --input Source/Verify/Inputs/BattleSqueaker.txt` with and without
  `--enemy-pauses 100 --enemy-gap 100`; the Invisible's cut is checked in the `cards` group
  (`BattleInvisibleAttack.txt`). `--enemy-pauses PERCENT` sets the share, `--enemy-gap PERCENT` the one after an
  attacking enemy; 100 is the original. The original also starts the next enemy at once after an attack when that pause
  is not set, with the damage number still fading.
- **Not checked on screen.**

## Turning
- **The original:** a character's angle moves toward its target by a fixed step each tick, the script property rotSpeed
  (read through a pointer at +0x24578; the step and the target at +0x31d8 and +0x31d4, the step's sign the shorter way
  round). A turn on the spot (action 0x12) is queued before every attack, among others; a walk step (0x11) sets a turn
  toward its next square and turns while it moves. Both step through `character_turn_step` (`f_00424d30`), which snaps
  to the target once it is within one step. The enemies' rotSpeed is 0.1 to 0.2 radians a tick in the battles measured
  (a half turn takes 16 to 31 ticks), the heroes' 0.8 (4 ticks).
- **A walk doesn't wait for its turn:** it ends on its last square however far the turn has come. In a one-square walk
  (13 ticks) with a half turn, a character with rotSpeed 0.2 ends about 0.5 radians short of its heading at the
  original's speed, and keeps that facing (which decides the side and back bonus) unless another turn follows.
- **The end of a turn:** `f_0048f790` (every hero at End Turn; whoever starts an attack, enemies too, before its queued
  turn to the target; a hero that defends, pushes or uses a healing item) calls `fighter_face` with the unit's own
  square and at_once set, which rounds its angle to the nearest quarter turn in one tick, so a unit that walked
  diagonally snaps by 45°. An attack (`attack_start`) and a push queue their turn to the target first and call it after,
  so a unit that walked diagonally and attacks the same way snaps away from its target, then turns back; using a healing
  item queues no turn.
- **Port** (`turn_speed.rs`): in a battle the step is set for each call, so the snap works as before: the full speed is
  125% of the original's by default, reached over 3 ticks and left as evenly (a walk's next turn the same way keeps its
  speed). The ramps cost about 3 ticks a turn, so an eased turn of 90° takes about as long as the original's, a smaller
  one a tick or two longer, a half turn less; the one-square walk above ends about 0.17 radians short at the original's
  walking speed. A walk's turn is as much faster as the walk (`walk_speed.rs`), but the ramps keep their ticks, so at
  `--walk-speed 130` it ends a little shorter (0.07 radians in the one case a replay showed). Out of battle the
  original stays. At the end of the turn the angle is set at once as in the original, since the enemies' side and back
  bonus and the replays' snapshots read it, and only the drawing turns there, 45° in 9 ticks, with the same ramps; a
  queued turn would also come after an attack's own steps and turn the attacker back. A unit with a turn in its queue is
  not put straight (its angle stays until that turn sets it), so an attack or a push turns only from where the unit
  faces to its target.
- **Checking:** the end of the turn: `INPUT=Source/Verify/Inputs/BattleTurnEnd.txt` with `ReproBattle.sh` (its header)
  logs `turn end: …`, and `--log-camera` the angle and the one shown. An attack straight on after a diagonal walk:
  `BattleDiagonalAttack.txt` (its header) logs no `turn end` and the angle stays. Playing the turning animation (kind 3)
  there changes nothing in Sullivan's pictures. Each turn on the spot logs `turn speed: …`; the run of "Enemy turn
  pauses" with and without `--turn-speed 100 --no-smooth-turning`. How the feet go round with a turn, and why it is drawn
  a little behind: `Motion.md`, "Walking".

## Deaths in the enemies' turn
- **A death in the original** (`fighter_death` `f_00490570` → `character_die` `f_00425340`): the unit is marked dead at
  once (+0x3114, the bridge's `away`) and is off the battle grid from the same tick (its tile reads -1,-1 and no square
  holds it; its screen rectangle is still worked out), and an enemy's death checks for the battle's end there and then
  (victory_begin when no enemy is left alive), so the last kill's victory never waits for the body. The dead unit's
  action queue then plays the animation "death" (kind 0x13), waits for its end (0x1b), waits the tuning variable
  actor_fade_delay's ticks (`ACTION_WAIT`), and starts the fade (`ACTION_START_FADE`, 0x2c, done at once). From then on
  `character_update` (`f_004262d0`) takes fighter_fade_speed from the fade counter +0x311c (255 down to 0, the body's
  alpha, drawn only in the late pass) each tick and at 0 sets the object's +0x60, which takes it out of the location.
  Both variables come from `adjust.kdt`.
- **What waits:** not the heroes. An attacker's busy countdown (`unit_busy`) ends after its own attack whatever happens
  to the target, so the player can act while the body still falls. The enemies' turn does: its two effect phases
  (`enemy_turn_update` `f_00498650`: start-of-turn effects on the enemies, then end-of-turn ones on the heroes: poison,
  burning) set ACTING_ENEMY to the unit whose effect shows and return early while that unit is dead. Only `fighter_tick`
  (`f_0048e970`) clears it, on the tick its +0x60 is set, so every unit an effect kills holds the turn through its
  animation, actor_fade_delay and the whole fade; the main phase (an enemy's own moves and attacks) lets a dead acting
  enemy go at once.
- **Port** (`death_wait.rs`, called first from the hook on `enemy_turn_mode_update`): a dead ACTING_ENEMY is cleared
  once its death animation is over (its step is the `ACTION_WAIT` before `ACTION_START_FADE`, the fade has started, or
  its queue is empty), as `fighter_tick` would at the fade's end. The turn moves to the next effect while the body waits
  and fades on its own. `--no-skip-death-wait` keeps the original. With simultaneous enemy moves the turn does not wait
  for the animation either ("Simultaneous enemy moves"), so this applies with `--no-simultaneous-enemies`.
- **Checking:**
  `--level 04__city_hotelentrance --skip-intro-videos --skip-dialogues --deterministic --input Source/Verify/Inputs/BattlePoisonDeaths.txt --trace-game --no-simultaneous-enemies`
  (the console's `weaken poison` kills every enemy by poison at the start of their turn): each death logs
  `death wait: NAME fallen` on the tick its animation ends, and the next effect follows two frames later; with
  `--no-skip-death-wait` it follows the end of the fade. A screen saved during the next effect shows the last body still
  fading.
- **Poison without a poisoner:** a fighter's +0x248d8 (who started its last state, `Character::state_attacker`) is not
  set before a state starts, and a state's fatal damage calls a method on it, so setting a state's turns by hand without
  it crashes; `weaken poison` clears it.
- **Grandma's children (`01__port_citadel`):** a Grandma Child's death (`grandma_child_die` `f_004e08d0`, vtable +0xc4
  of class 0x50dba0) looks up `"grandma"` (`f_0042b140`) and calls `grandma_child_died` (`f_004e35b0`) with the child's
  last direct attacker (+0x24aec, set in `fighter_hit` when attacker is non-null, so fire and poison leave the hero who
  last hit it). `grandma_child_died` sets Grandma's vengeance target (`Grandma::target`, +0x24af8, which
  `grandma_plan_score` `f_004e3110` targets exclusively) and unconditionally calls `end_turn_button` (`f_0045b490`).
  During the heroes' turn that ends the turn at once so Grandma retaliates; during the enemies' turn (e.g. a child dying
  from fire or poison at the turn's start) it switches `CURRENT_MODE` back to `END_TURN_MODE`, so the next tick runs the
  heroes' end-of-turn (`f_0048f790`), shows "Enemy Turn" (`enemy_turn_text`) again and calls `enemy_turn_start` anew
  (restarting the 80-tick pause, resetting `effects_done` and `acted`, and ticking down hero statuses and bomb timers
  again); it also ends the heroes' turn if Grandma is already dead (`away` set) while her body still fades. **Fix**
  (`grandma_turn.rs`, `--no-fix-grandma-turn`): when `ENEMY_TURN_RUNNING` or Grandma's `away` is set, sets
  `Grandma::target` without calling `end_turn_button`. Checked: the `01__port_citadel` replay (`--from "1 enemies"` and
  full from `start`): `pause turn start` runs once per enemies' turn instead of repeating after each burning child dies,
  Grandma still targets the child's killer, and `--no-fix-grandma-turn` restores the original.

## Simultaneous enemy moves
- **The original's main phase** (`enemy_turn_update`): when no enemy acts it lists the enemies in play whose turn's
  action (`acted`) is not done (fighter classes 0xb and 0xc, the Incubus and the Cripple, act twice: `acted` 2 after the
  second action), takes the first, plans it (`enemy_plan`, `enemy_plan_commit`) and waits until its busy countdown
  (`unit_busy`) ends before it lists them again. After the last it runs the level's `CombatEnemiesAppear`, the enemies
  appearing, and the end-of-turn effects on the heroes.
- **The commit settles the whole plan before any of it plays.** The queue it fills: kind 1 (`queue_running`, busy held
  at 3), 0x31, one walk step a square (`ACTION_WALK`, a world point); at the attack's step `ACTION_PLACE` (the attack
  square), the enemy put there on the grid at once, the waits 0x32 and 0x33, `attack_start` (the roll, the turn and the
  animation) and `ACTION_AWAIT_COUNTERS`; at the end `ACTION_PLACE` (the last square) and kind 2. The grid never follows
  the walk itself. The attack can come before the walk's end (the Squeakers and the Reverend Insect attack, then walk
  on).
- **What a plan reads:** the units on the grid, the heroes' threat maps and the attacks' damage, with the museum
  terminal (class 5) counted twice; not health or states (`enemy_plan_score`). So an earlier enemy's attack changes a
  later plan only through a death, a unit leaving or entering the grid (a barrel, a spawn), or a state that stops an
  enemy acting.
- **Counter-attacks** (`fighter_take_hit`): a hero hit for damage above 0 while ENEMY_MAIN_PHASE is set, holding a
  weapon (vtable 0x6c; not the item ids 0x21, 0x22, 0x2d, 0x34, 0x37, 0x401, 0x407) and able to attack
  (`unit_can_attack`: no attackLock, not frozen or tranquilized), counters when `rand() % 1000` is at most 10 ×
  `counterAttack` (10 for Sullivan, Trantigne and Ovitz, 5 for the other heroes' scripts). It sets `counter_pending` and
  counts COUNTER_REQUESTS; the attack's `ACTION_AWAIT_COUNTERS` then sets COUNTERS_DUE and waits; the main phase hands
  each hero over (`counter_attack_start`: its "defend_end" animation, then the aim mode with its weapon or fists) and
  the player picks the target, or declines with a right click (`aim_mode_cancel`); the enemies' turn waits for either. A
  hit that lands while the turn is outside the main phase rolls nothing: in the original, the pause after an attacking
  enemy (0x6c4ea4) is such a time. The `--level` party holds nothing, so no hero counters there unless given a weapon
  (`--repair-items "900;equip cw_axe.s Sullivan"`).
- **The overlays** (`battle_overlays_draw`, from the battle's draw): the commit fills one list each: the move range from
  the enemy's square, and at the attack square the attack's reach, the attacker's squares and the hit area (the planner
  overwrites the area while it searches). The queued steps switch them: 0x31 the move range, 0x32 the reach and the
  attacker's squares (move range off), 0x33 the hit area too, both off when its 45-tick wait ends.
- **Commits of their own:** three fighter classes (vtables 0x50d290 the Messiah, 0x50d378 the Schizo, 0x50d718 the
  Puppet, each a single boss of one battle) have their own vtable 0xe4 commit instead of `enemy_plan_commit`: 0x4df8e0
  queues an "atakB" animation after the attack, 0x4e0d70 can queue two attacks, 0x4e17b0 puts the enemy on its last
  square at the commit and queues no last `ACTION_PLACE`.
- **The camera on an attack** (`enemy_turn_camera`): while the attack's waits show it (the countdown 0x6c4eac), the
  camera eases between the acting enemy and the square it attacks (`ENEMY_CAMERA_TARGET_X`, `_Y`), which
  `enemy_plan_commit` and the Messiah's commit copy from the plan's target. The Schizo's (the Mutated Dobrovsky,
  `05__lab_thelastbattle`) and the Puppet's (`04__city_passing`) never set it (original-game bug), so their attacks are
  framed with the square an earlier attack left: (0, 0), the map's top corner, when none has, and the camera swings to
  the room's top middle, the attack at the screen's edge or off it, in every look. **Fix** (`attack_camera.rs`,
  `--no-fix-boss-attack-camera`): after `enemy_plan`, a class that commits its own way and attacks gets the plan's
  target there. Checked: the player's replay of the last battle from its third enemies' turn (768 wide): the camera ends
  at 55,0 without the fix, framing the attack (192,206, the map's right edge) with it; the turns play as recorded. The
  Puppet's commit is known from its code only (no run reached its attack).
- **Enemies appearing:** the level's `CombatEnemiesAppear` calls `AIEnemyAppear(name, from x, y, to x, y)`
  (`appear_pending`, `appear_x`, `appear_y`); the turn queues one enemy's walk in a tick (one walk step along the whole
  way, then "appearEnd"), puts it on its target square at once, and waits until no enemy or hero is busy before the
  next; `CombatEnemiesAppearEnd` follows the last. The entry square can be off the grid (-2, -5).
- **Start- and end-of-turn effects** (f_004903d0 with 1): one shows when poisoned or burning (15, 10 and 5 health as its
  count falls from 3, none at 4) or `poisoned_too` (20 a turn, never counted down) is above 0.
- **Explosions at the turn's start** (before the start-of-turn effects; not in the battle's first turn):
  `enemy_turn_start` counts every object down (vtable +0xc0), then the update goes through the object list in order:
  each time bomb (kind 0x1c, +0xe8) and Incubus blast (kind 3, +0xc4; "Delayed blasts" in `Runtime/Attacks.md`) not done this
  turn, the camera set to its square first. One that explodes pauses the turn 90 ticks (0x6c4ea0) with the camera on it,
  and the update after the pause goes on to the next. Each Incubus acts twice a turn and throws a blast with each
  attack, so from the third turn several go off one after the other.
- **Port** (`enemy_moves.rs`): after each commit the plan is noted and, unless it is a barrier (below), the enemy put on
  its last square (an attack before the walk's end has its queued `ACTION_PLACE` moved there), and `unit_busy` tells the
  turn the acting enemy is free, so the next enemy is planned against where the others will stand. The counter-attack
  roll of each hero in the hit area that the game would roll for (the weapon and ability tests above) is made at the
  commit and handed back by the `rand` hook at `COUNTER_ROLL`; a hero without them holds nothing back. An enemy whose
  last squares are on the squares of an earlier attack still to play (the attacker's square, the hit area, the line
  between) stays on its first square instead and is a barrier: the hit takes whoever stands on the area's squares when
  it lands, so it would be hit (and frozen, say) before it has walked in, then slide there; and the impact lists its
  targets anew along lines that stop at the first unit ("One impact deals the damage" in `Runtime/Attacks.md`), so on the line
  it would stop the shot, a hit dealing nothing and a miss showing no text. No shot passes a unit, a hero's or an
  enemy's, but a hero's Time Bomb (`time_bombs.rs`). A plan is a barrier, holding the planning until it is over, when its attack may kill (health at most 1.2 ×
  the roll + 8, × 1.5 frozen: armour and defending left out), hits a unit that is not a hero (an enemy, a barrel,
  itself), brings a counter-attack, or the enemy acts again (but the Incubus, below). Such a plan (not an enemy's that
  acts again, nor one whose queue is not laid out as expected), including one that ends on an earlier attack's squares,
  is undone while another enemy is still to plan, once a turn, and the enemy planned again after the others: the commit
  leaves nothing else behind before its steps play (its steps dropped from the queue, the enemy back on its first
  square, `acted` as before the pick: 0, or 2 for the second action of a class that acts twice; no pause after it), and
  the turn's pick sees it as done (`acted` 1) while the update runs. The enemies after it then walk at once rather than
  waiting for its attack, and what that attack does changes no plan made before it. A barrier keeps the original's
  places: the turn waits for it while it stands on the grid where it is drawn, so a counter-attack aims at the square it
  is seen on (a Squeaker countered at its attack, before it walks on). `unit_action_start` holds the first walk step
  while an earlier plan's way (or a walking later one's) crosses it, an attack under way covers it, or it ends on an
  earlier attack's squares (the attacker's square, the hit area, the line between); and the attack's first wait while an
  earlier attack is not over or a walking enemy's way crosses its squares (an enemy stopped at an attack in the middle
  of its walk is not walking: it waits for this one); a barrier attack waits for every other plan to end. The Incubus's
  attack only throws a mine, which hits nothing when it plays: its plan needs only the Incubus's own squares, rolls no
  counter-attack and holds nothing; the throw neither waits for earlier attacks nor makes later ones wait, and the
  camera and overlays show another attack under way first. Its second action is planned at once from the first's last
  square: the commit appends its steps to the queue after the first's (its turns and attack steps are queued too,
  nothing is set at once), so they play after them. Walks and attacks overlap wherever their squares do not cross:
  making walks wait for attacks made the turns about a third longer. Ways count the squares a unit covers; a one-square
  unit's diagonal step passes a unit standing on its corner (the game's paths do that too: a plan's path cuts past
  enemies already on their squares), and only two diagonal steps crossing one block make a wait; a bigger unit's
  diagonal step sweeps the half of each of the block's two other corner squares towards its middle: a unit standing on
  such a square is in the way, a body sweeping the square's other half on the same line is not (the hotel entrance's two
  Squeakers stepping side by side), and the attacks' squares count the square whole. The main phase stays open while
  plans play (else hits would roll no counter and a due one would never be handed over). While more enemies are to
  appear, the ones walking in are not waited for, their ways kept apart the same way. A shown effect's pause is cut to a
  tick while another unit of the phase has one due, and a unit an effect killed falls on its own (ACTING_ENEMY cleared
  at once). After such a death the turn holds its update 12 ticks (0.4 s) before the next effect, as units of a kind die
  with the same sounds, which blur into one when played together (`--enemy-pauses` does not cut this wait). After
  the last effect's pause the enemies plan and walk while the body falls and fades, without `death_wait.rs`'s wait for
  the death animation. When the turn's start has set off an Incubus mine and more are due
  (`turns_left` 1), the pause is cleared and the turn holds its update 9 ticks (0.3 s) before the next: they explode in
  quick succession, the camera on the middle of their squares, and only the last pause is kept (a time bomb before a
  mine in the list keeps its own pause). The camera shows the enemies together (below). A walk that is clear while others walk starts after a
  stagger of 0 to 8 ticks (a hash of the plan's order, not `rand`), so the enemies do not move in step. Each plan keeps
  its commit's lists; the overlays' draw shows the union of the move ranges of the plans walking up to their attack
  (none after it, as the game's 0x32 switches it off) and the lists of the attack in its waits 0x32 and 0x33 and on to
  its hit ("Aiming ahead"; the draw switches them on after the waits), whose squares are taken out of the move ranges
  (the game draws the move range last, over the others), then puts the game's lists and switches back. An enemy of a
  class with its own commit is not planned while other plans play (the turn holds its main phase), and the turn waits
  for it as the original does.
- **Checking:** each plan, hold, release and turn length is logged (`enemy moves: …`; `the enemies' turn took N ticks`
  with `--no-simultaneous-enemies` too).
  `--level 04__city_hotelentrance --skip-intro-videos --deterministic --input Source/Verify/Inputs/BattleSqueaker.txt --quit-after-frames 11000`:
  the turns after the first take 145, 383 and 441 ticks instead of 423, 725 and 849; in the fifth
  (`--quit-after-frames 11500`), the weakened Trantigne makes both Squeakers' attacks barriers: both are planned again
  after the Reverend Insect and the Needles (`… would hold the turn …, planned again after the others`), which all walk
  by frame 7194; the Squeakers then attack one after the other once everyone stands still. `03__museum_monuments` (two
  Siners walk in together), `03__museum_fatman`, `01__port_silos`, `03__museum_monitor`, `01__port_barge` run through.
  `BattlePoisonDeaths.txt` (its header) shows the six poison deaths 12 ticks apart (`effect on … killed it, the next one
  follows in 12 ticks`). In `05__lab_incubus` (the hotel run's input,
  `--quit-after-frames 16000`), both Incubi throw their mines while the Reverend Insects walk and attack, each Incubus's
  second plan made at once (`plan 1 incubus2 goes on by itself`), and the turns take 393, 341, 378 and 386 ticks (1067,
  935, 1041 and 1016 with `--no-simultaneous-enemies`); the mines thrown in the first turn go off 9 ticks apart at the
  third turn's start (`… a mine of the Incubus explodes at …, the next in 9 ticks`, one 30-tick pause instead of four),
  and three at each turn after; `--save-screens` from frame 1060 shows both Incubi winding up and throwing while the
  camera shows the Reverend Insect's attack; `--save-screens` from frame 5530 shows the four blasts starting a few
  frames apart and the same damage numbers as the original's one by one. In two players' crossing replays
  (`ReplayBattle.sh … --from "last enemies"`, the Specnaz soldiers), a Specnaz would end on an earlier one's line of
  fire: it is planned again after the others (`… ends in the attack of plan …`), in one ends there again and waits on
  its first square, and the earlier shot hits Ovitz in one and Sullivan in the other (with the enemy put on the line,
  the shot did nothing). A Squeaker burnt to death alone at the start of the hotel entrance's enemies' turn (a replay,
  `--from "2 enemies" --trace`) logs `effect on … killed it` and the first plan follows the effect's 20-tick pause, not
  the fall (about 150 frames sooner). `--save-screens` from frame 2540 of the hotel run shows the walking enemies' move
  ranges together; around frame 4325, a Squeaker's reach, squares and hit area. With
  `--repair-items "900;equip cw_axe.s Sullivan;equip cw_crowbar.s Trantigne;equip cw_hammer.s Ovitz"` the hits on
  Trantigne take the rolls made at the commit; with every roll forced to 0 (a local build) the attack waited for the
  other plans, the counter-attack started, and the turn went on after it; the Squeakers countered at their attack before
  walking on stood on the grid on their attack squares ((2, 22), (0, 22)), and on their last squares after the walk.
- **The camera on the group** (`group_camera.rs`, `--no-group-camera`): the game's follow goes a sixth of the way a
  tick from the first tick on, so given one enemy after another (the attack under way, else the first one walking) it
  swings across the battle at every change. Instead one goal is worked out from all enemies with something left to do:
  their average, the attacker and its target weighing more and always kept well inside the picture; when they don't fit
  in one picture, the part that holds the most. An attack that is all that is left is centred between the attacker and
  its target, and those that are done stop counting then: they would hold it at the picture's edge, or draw the camera
  back after it. A critically damped spring goes there. Most of the calm comes from not moving:
  the picture holds while the enemies' middle is near its own, and those that are done keep counting while all the
  others are seen (without this the camera slides after the last one acting). An enemy's place is taken ahead toward
  its walk's end, or its attack square while the attack is to come. Once all are done it stays, as `ACTING_ENEMY` is still
  the last one planned. The effects, explosions and bosses with a commit of their own keep the game's camera. To
  check: `ReplayBattle.sh … --resync --deterministic --log-camera` with `--group-camera` (a replay recorded before a
  setting existed plays without it) and with `--no-group-camera`; the turns play the same.
- **Limits:** The random numbers come in
  another order than the original's (the counter rolls, the animations overlapping), so a deterministic run plays
  differently. Explosions beyond the hit area (a barrel's) are not reserved, but a barrel in the area makes a barrier. A
  state an earlier attack starts on a hero is not seen by a later plan's threat map. A turn whose enemies' attacks are
  mostly barriers (weakened heroes) still plays those one at a time, after the others; so does a turn with an enemy of a
  class with its own commit (which battles have them is not known). Putting an enemy back changes the order the enemies
  act in from the original's (the object list), as an enemy planned later sees the others' plans.

## Aiming ahead
- **Animation players** (`AnimationPlayer`, 15 words: the body's at character +0x24588, one in each of the four
  attachments at +0x2e64, 0x44 apart, at their +8): `animation_player_tick` (`f_0044fae0`) moves the frame (+0x24) on
  one a tick, whatever the `.ani` file's speed (Kozov's pistol has 0.8 and plays as fast), and plays the sounds of the
  frame it leaves. While its word +0x34 is set it moves nothing, no sound playing; `fighter_update` (`f_0048e940`) sets
  the body's to "frozen" before each `character_update`, nothing clears the attachments'. **The pose drawn** (+4) is
  written only by `animation_blend` (`f_0044fdc0`, between the keyframe poses +8 and +0xc), which only the mesh draw
  calls and which does nothing while held: a model off screen keeps the pose of its last drawing (a new animation also
  blends in from it), and a held one keeps whatever pose it had then (the held tick makes +8 the frame's pose +0xc, but
  nothing draws it). An animation that has not ended keeps `character_pick_animation` from choosing an idle one
  (+0x30de, set by `ACTION_PLAY`, is cleared only when the animation ends), so a held attack animation stays. Asked for
  the animation it already plays, `animation_player_set` (`f_0044f910`) lets it go on (during its blend-in it starts it
  again at once): only another animation starts afresh.
- **An attack's animation blends in:** `ACTION_PLAY` starts the attack animation blended from the pose before
  (`animation_player_set`), and its frames start moving only after about 10 ticks; the wait to the hit counts from the
  step itself. So the soldiers' rifle (`attack_rifle_hit_delay` 59) hits on frame 49, with the gunshot sound at 50, and
  Kozov's pistol (40) on frame 30, the sound at 29: in the original the muzzle flash and hit come with the bang. A wait
  cut by frames instead of ticks misses by the blend: early, the hit lands before the rifle is raised and the attack's
  last steps (`ACTION_RUN_END`, the standing animation) end the animation before its gunshot plays.
- **Port** (`aim_ahead.rs`, part of the simultaneous enemy moves): at an attack's first wait (0x32), its turn and
  `ACTION_PLAY` step are moved ahead of the waits (only for the usual steps: the waits, 5, the turn, the animation, then
  one or more waits and the hit within three steps; Garcia's attack has two waits in a row (45 ticks in all), the Fang's
  too (22 and 35) and no flash, its hit launching its blob of poison; the Invisible's has two steps done at once after the
  animation, `fighter_set_opacity` 255 and its fade-in (0x2d), which move with it, so it appears while its target shows
  instead of after), so it winds up while its reach and hit area show. The ticks the animation runs are counted (the
  blend included); the waits to the hit are set to the ticks it has still to run (the first takes them, any later one
  1), so the hit, the flash and the gunshot come on the original's frames, and the reach and hit area show until the hit
  (the overlays' draw switches them on again after the end of 0x33 clears them). An enemy that acts twice can start its
  second attack while its first one's animation still plays, the pauses between being cut: the Incubus's runs about 150
  ticks with its blend, its attack's steps 105. The game's animation step would let it go on, so the second hit came in
  the first's follow-through: the mine, held at the hands, appeared thousands of units off where the flung hands'
  attachments were, flew in as the idle animation blended in, and was thrown from the idle stance. So when the animation
  still playing is that enemy's earlier attack's of the turn, the players forget it before the step, which then starts
  it again blended in from the pose of the moment, as after the original's pauses. An attack whose turn has come winds
  up during its waits, which are cut each tick to end at the latest `LEAD` (2) ticks before the hit: they add no time of
  their own, and the target shows for the wind-up (25 ticks for RC28, 40 for the Invisible, 45 for Garcia, 57 for the
  Fang, 59 for the soldiers' rifle, 74 for Lucy). A gun attack held at its first wait for an earlier one
  (`GUN_ATTACK_KINDS`, the Fang's shot among them: not Jet Elmer's rockets, fired from the body, which do not look right
  held) aims while it waits: the body and the animated attachments are held `LEAD` ticks before the hit, their drawn
  pose set to the frame's (an enemy off screen when it aimed would otherwise be drawn in its stance from before until
  the hold ends, and fire from it); when its turn comes, the waits play in full (the camera moves to the attack, the
  reach and the hit area show), then the hold ends. Deterministic: no random numbers.
- **Checking:** `aim ahead: … winds up during its waits, its hit at N`, `… aims, to be held 2 ticks before its hit at N`
  and `… attacks, M ticks to the hit instead of N` lines; `enemy moves: plan … aims ahead while it waits: …`.
  `--level 04__city_crossing --skip-intro-videos --deterministic --input Source/Verify/Inputs/BattleCrossing.txt --quit-after-frames 4000`:
  the first Specnaz winds up during its waits (38 ticks of its 59 left after them), two aim during its attack, the
  enemies' turns take 202 and 201 ticks (635 and 630 with `--no-simultaneous-enemies`); with the original pauses and
  turning (`--enemy-pauses 100 --enemy-gap 100 --turn-speed 100`) the first's waits end 2 ticks before its hit.
  `--trace` and `--save-screens` from frame 1240 every 10th: it raises its rifle from frame 1204 while its reach and
  target show, still aims with them at 1290, after its waits, and they go off at its shot (about 1320). A temporary log
  of a soldier's animation frame and step each tick showed the blend and the hit frames above. Also run:
  `04__city_highway` (Lucy held, the Reverend Insect winding up), `05__lab_group3` (Nato and the captain's Energy
  Thrower), `03__museum_monitor` (Jet Elmer's rockets and Garcia wind up, never held), `03__museum_osdn` (the Fang aims
  while the RC28 attacks, from about frame 4206 with `BattleCrossing.txt`, its arm level at the target, and its shot
  leaves at about 4416, just after its hold ends at 4408), `01__port_silos` (RC28), the hotel entrance (the Squeakers
  and the Reverend Insect wind up), the replay of a player's turn in the crossing
  (`ReplayBattle.sh … --from "last enemies"`: all seven soldiers that wait aim ahead; in another, Specnaz 2 aims while
  off screen and is drawn waiting and firing with its rifle at the shoulder, not at the hip). A player's
  `05__lab_incubus` replay (`--from "last enemies"`), where the Incubus's second plan attacks while the first throw's
  animation is at frame 703 of 601-742: `… earlier attack animation still plays (frame 703), started again`, and
  `--save-screens` from frame 940 shows the second mine appear at its hands and leave with the throw; a temporary log of
  the mine (its point +0x39c, its count in the hands +0x3b4) and of the body's animation player each tick showed the
  mine about 3600 units from the hands until the attack animation ended.
- **Limits:** a wind-up shorter than the waits shows the target only as long as the wind-up. A held enemy shows its aim
  wherever it stands; the camera shows only the attack under way.
