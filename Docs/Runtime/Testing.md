# Battle replays, the console and tests

## Battle replays
- **What is recorded** (`testing/battle_replay`; on with `record-battles`, the default): every battle, from the moment
  BATTLE_RUNNING is set, into `Replays/<YYYY-MM-DD_HH-MM>_<8 random capital letters and digits>/` beside `Saves/` (the
  level is in `replay.txt`) (`--replays DIR`; with `--saves DIR`, `DIR/Replays`). As a new replay's folder is claimed,
  before anything is written into it, the oldest are deleted beyond the newest `keep-replays` (10; the new one counted;
  0 or left out keeps all), but never one written to in the last hour, which another game may still be recording.
  Several games can record into one folder at once (a worktree's build shares the main checkout's `Replays/`): a
  replay's folder is claimed by creating it, which the system grants to one game only, and a name already taken is tried
  again with new random characters (from the system's randomness, never the game's `rand`). `ReplayBattle.sh latest`
  takes the replay whose `replay.txt` was written last, since names order only to the minute. `replay.txt` (the action
  log; format in `format.rs`; its header names the level, how the battle was entered, when it was recorded, and the
  build: `built`, `commit` and `port-version`, when the program was built, from which commit (`+changes` when the
  checkout had uncommitted changes, as `Build/Build.txt` beside the program gives them) and the port's version compiled
  into it; the launcher shows them on each replay), `base/` (the state at the battle's start, split so a reader takes
  only what it needs: `battle.txt` with the seed, active hero, Distractors made and bestiary, `heroes.txt`,
  `enemies.txt` with every fighter that is not a hero, `items.txt`, `objects.txt` with the rest that has a script,
  barrels and other obstacles too), `turns/NNN-side.txt` (each turn boundary's state as only what differs from the
  base), `Settings.ini` (every setting's value in force), `RunReplay.sh` (lists the turns recorded, in play order, one a
  line as `1h - 1 hero turn`, `1e - 1 enemy turn` … (codes the replay options take too), then asks how to go on, and
  runs `ReplayBattle.sh` on its folder `--from` the turn picked, or named as its argument,
  `--then play --skip-dialogues`: `play` (the default; `--to` that turn too) opens the game at that turn and hands the
  battle over, enemies acting by their own choices from an enemies' turn; `watch` (`RunReplay.sh 2h watch`) plays the
  replay on from there in the window to its end, every action as recorded, and hands over a battle still going on; it
  runs the recording checkout's script while that exists, else that of the checkout holding the folder), `start.sav`
  (the autosave's archive; a replay recorded before saves were archives has the loose `start.sav` and `start.sav.dat`,
  which playback packs as it copies them in as `replay.sav`) and `picture.bmp` (the battle at a glance: the first frame
  flipped onto the screen after the first heroes' turn starts and the location's fade-in has ended (a battle entered
  from a save starts during it: the frame would be a third as bright), as the window shows it, at the game's size:
  640×480, wider in widescreen with the panel's layer over it; `ddraw.rs` saves it as BMP, keeping the replay thumbnail
  format, after syncing the frame back from Metal; the game's battle autosave has no picture, and the screen as it saves shows the
  location left, not the battle). Lines are flushed one by one and snapshot files written whole (a temporary file
  renamed): a replay is complete up to a crash. In `replay.txt`, lines indented or starting with `#` are for reading
  only: each enemy's committed plan (its last square, target, weapon, score), each hit with the health it left, and per
  turn the game's rand calls by caller (`rand N: caller×count …`), which show where two runs used random numbers
  differently.
- **The start:** `change_location(name, 0, 0)` saves the game as `SaveGame\battle.sav` (titled with the battle's name)
  when it enters a battle folder (`NN__name`) from a loaded location outside battle, before leaving; that save is the
  start (`entered save`). Playback loads it as `replay.sav` from the main menu (`continue_game::load_save`), then calls
  `change_location` with the battle itself. A battle started with `--level` (a new game) has no such save
  (`entered new-game`; playback needs `--level`, which `ReplayBattle.sh` passes). At the battle's start the recorded
  seed is set, and the count of the Decoys' Distractors made before in the recording program's run (a counter at
  0x6c7ea8, never saved or reset, that numbers a new one's name `Distractor<n>`; a replay recorded without it keeps the
  playback's own count).
- **Turn boundaries:** the heroes' turn N starts on the first location tick with BATTLE_RUNNING set, ENEMY_TURN_RUNNING
  clear, the normal mode current (NORMAL_MODE, its update `battle_mode_update` `f_00454fb0`) and no fighter busy; the
  enemies' turn N starts when the end-of-turn mode's update (`end_turn_mode_update` `f_00454d60`) moves on, which it
  does once no hero of the party is busy, before each hero's end of turn (`f_0048f790`) and the enemies' start. Every
  way of ending the heroes' turn (the panel's button, a key, a script command) enters that mode through
  `end_turn_mode_enter` (`f_00454d50`). "Fighters" here are those in play (enabled), on the grid and not away: the first
  battle holds BT (`bt`, a hero out of play) with a busy countdown stuck at 5.
- **Actions, where they end** (the one game function each player action calls; playback calls the same): walk
  `hero_walk_to` (`f_0048f610`, thiscall hero, x, y; the normal mode's ground click), attack `aim_mode_act`
  (`f_00452660`: `attack_start` with the aim mode's weapon, the mode cancelled when it starts; in the enemies' turn it
  is a counter-attack, the aim mode entered by `counter_attack_start`), decline a counter-attack `aim_mode_cancel`
  (`f_00452a00`, the right click, in the enemies' turn; `aim_mode_act` calls it too, once its attack has started), use
  an item `battle_use_healing_item`, push `battle_push` (`f_0047bb60`), facing `fighter_face` (`f_0048f110`: the hero
  turned toward a square, a quarter turn at a time; only from the facing mode's call `0x452fd0`, entered by clicking the
  active hero: the game also turns heroes itself), defend `defend_button` (`f_004b2400`, also the battle's key), end of
  turn `end_turn_mode_enter`. Selecting a hero is not an action: each action names its hero, who is selected first
  (`set_active_hero`). Only a selection the turn ends with is noted, as `select HERO` before `end`, when the player's
  click on a hero (`normal_mode_click_object`) or a portrait (`battle_panel_update`) left another hero active than
  playback would have: the active one at the turn's start and at each action's start, or one the game selected by itself
  since (the defend button selects the next hero; `set_active_hero` is hooked to tell its callers apart). The enemies'
  turn starts with that hero, and a level-up in it shows that hero. Giving items, the inventory screen and the item list
  change only items (the battle's give, `f_0047d810` and its mode, sets the owner and place, or opens the count dialog
  for ammo, and spends no action points): they are noted as their result, `item NAME owner O place P count C [deleted]`,
  `hand HERO ITEM|-`, `armour HERO ITEM|-`, before the next action and at the turn's end. So playback applies them when
  the game is ready for that next action, not when the units are idle: in the enemies' turn the attacker stays busy
  until a counter-attack and the level-up it brings are over, and a hero's attack can start with the attacker not busy,
  the round still to be taken (the camera's close-up, "An attack's course"). A used-up item (thrown, a healing item
  used) is deleted by its action and removed by the location's tick, often before its `deleted` line plays, which then
  has nothing left to do. **A level-up** comes at the end of the attack that brings the experience (a weapon's method,
  `f_004cf490`, calls `hero_add_experience` on the attacker): the stats popup opens as the current mode with 5 points a
  level, for the active hero; for 150 ticks it takes no clicks, then each stat row 1-6 (health, walk range without
  buttons, luck, accuracy, counter attack, calmness) has - and + (`level_up_take_point`, `level_up_add_point`: a point
  either way costs one, within the stat's limits) and OK (`level_up_accept` adds the points to the stats, then the
  update plays "invgive" and starts the closing slide, which puts the previous mode back). It is noted at OK as `levelup
  HERO P1 … P6`, the points in each row; playback, once the screen takes clicks, puts them in through the same functions
  and does what OK does. A replay recorded before level-ups were noted has no such line: its level-up is accepted with
  no points spent (logged), so the playback goes on and the next boundary shows the stats the player chose. No mouse or
  key input is recorded or made.
- **The snapshot** is one property a line (`burning 2`, `hand repair_0_cw_axe`, `var hp 116`), in a block per object
  (`hero`, `enemy`, `item`, `object` and its name) after the battle-wide lines. A turn file holds the point and seed,
  then only the properties whose value differs from the base (`- KEY` for one an object no longer has), an object not in
  the base in full (marked `# new`), and `gone KIND NAME` for one no longer in the level's list; reading it puts it over
  the base (`snapshot.rs`). Nothing repeats between turns: items, most of the base (each carries its type's whole
  script: meshes, damage, resistances), appear in a turn file only when one changes (owner, place, count, used up).
  Enemies appearing are objects of the level already (`AIEnemyAppear`) and a chest's items are item objects whose owner
  changes, so neither adds blocks; the Decoy's `Distractor` does. What is kept: per object of the level's list, by name,
  every script variable: an object's script instance (+8) keeps a list at +0x90 of entries (next +8, a number equal to
  the type +0xc, the name as an offset into the game's pool of names at 0x659120 +0x10, the type +0x14: 1 int, 2 float,
  3 a function, 4 a string; the value +0x18, which the fields the game binds point at). Health and maximum, a hero's
  action points (`walk_range`), experience and level, place and angle (`x`, `y`, `z`, `angle`), ammo counts and the AI's
  settings are variables; a name can occur twice in one script (an included template's and its own): the second is
  `NAME@2`. Beside them: a unit's grid square, flags (away, enabled, deleted), the states' turn counts and their
  attacker, defending, `acted` (enemies only: in a hero it is uninitialized memory), effects, counter and appear fields,
  hand and armour, a hero's action cost, turn record, pending experience and weapon levels; an item's owner, place,
  deleted, enabled, and the turns a weapon still recharges; an obstacle's grid square and away (it can be pushed;
  `object` blocks of older replays lack them, and a restore then leaves it on its first square); battle-wide the seed,
  the active hero, the Distractors made
  (`distractors`, also written back by a restore) and the bestiary. A property that names an object (attacker, hand,
  armour, the active hero) is written only when its pointer is one of the level's objects, else as `-`: the game sets
  a fighter's state attacker nowhere but in `fighter_start_state` (`f_004900f0`), not when the fighter is built, so
  until its first state the field holds what its memory held before: zero in a game just started, anything in a block
  freed earlier in the run (a second battle's fighters). Such a word can be the address of a class's vtable in the
  exe, which reads as an object whose own vtable pointer is that class's first method, and a method called on it runs
  code bytes as an address (a fatal stop at the second battle's start). `WorldObject::has_class` therefore takes only
  a vtable pointer into the exe's read-only data, where the vtables lie and no code does, but only the level's list
  says that a pointer is an object at all (`BattleAfterBattle.txt` enters a second battle whose Grandma's children
  hold such junk). No Rust state outlives a turn boundary
  (`enemy_moves.rs` clears its plans when the enemies' turn ends; the other battle modules keep only an attack's or a
  search's scratch).
- **Restoring** (`--replay-from`): at the fresh battle's first heroes' turn, while nothing is busy: variables and fields
  written back, squares first, through `unit_grid_remove`/`unit_grid_place` (what the snapshot lacks and all units that
  change squares off, then each placed: leaving clears a square whoever stands there, and both clear a hero's action
  cost), hands through `hero_update_held`, owners through `set_item_owner`; an object the snapshot lacks is marked
  deleted (a fighter or an obstacle also away and off the grid), as the game itself does with an exploding barrel
  (`fighter_death` sets the mark at once; the blast is a call of its own, so a restore makes none), and an item also
  loses its owner and place, as a used-up one does: `hero_threat_map` counts every weapon whose owner is the hero,
  deleted or not, so a thrown knife still his would change the enemies' plans. A unit dying at the boundary (away, no
  health, its body still there) is put at the end of its fade-out, so the next tick removes it: its queue of death steps
  is not recorded, and without them the body would stand there for good. The game never checks that a unit it takes off
  the grid is on it: for one that is not (-1, -1), `unit_grid_remove`, and `unit_grid_move`, which starts with it, clear
  a word before the grid's memory, whatever lies there (a model's faces: the Software Renderer then stops at a null
  pointer). For an enemies' point the heroes' turn is then ended with `end_turn_button`, so the enemies' start runs as
  the game does, and nothing of that heroes' turn is played again: its item lines would undo later ones the snapshot
  holds (a hand changed twice). Every unit's squares are then checked to hold it, and every field is read back and
  compared. The location's tick removes a deleted object (one also enabled) a tick or more later, after the enemies'
  turn may have begun, so every comparison counts an object marked deleted as gone.
- **Why a turn plays the same:** the seed is set at each boundary and before each action. The game's own rand calls that
  only decide looks are made as often as time passes: a character's next animation (`character_pick_animation`,
  `f_00422f90`, when an animation ends), an animation's transition (`animation_player_tick`, `f_0044fae0`), a
  rocket's smoke trail (`smoke_trail_update`, three calls a puff, living on after the attack), and the sprites of a
  flamethrower's or a hand spray's stream (`hand_stream_draw`, `hand_spray_draw`, three calls a particle each frame,
  only while no simulated flame takes their place). Their number depends on how long the player thinks or a replay
  waits, and they shared the sequence with every hit roll, so a turn from the same state and seed played differently.
  With recording on they take numbers of their own in a battle (the same formula on a seed of its own) and the sequence
  advances only with the battle's rolls: turns play back exactly, with or without `--deterministic`. A new such call,
  found through the replay's `rand` lines, joins them. `--no-record-battles` keeps the original's shared sequence (the
  `cards` group's rocket rolls 69 instead of 70). Playback also waits, before each action, until no fighter has a
  current action: an enemy still turning on the spot is not busy, but its facing (which side and back hits use) is still
  changing.
- **Limits:** objects made during a battle (the Decoy's `Distractor`, an Incubus's delayed blasts, items a script or
  `--repair-items` makes) are not in the start save and can't be made again by a restore or playback, which report them
  missing; give a test's items before the battle, so its start save holds them. Games sharing a saves folder (the main
  build and a worktree's, through `LinkWorktree.sh`) share the game's own `SaveGame\battle.sav` too: two battles entered
  at nearly the same moment can each overwrite it before the other copies it, so a replay's `start.sav` may be the other
  game's (the games overwrite each other's `battle.sav` anyway). String variables are written down, compared by eye,
  never written back (addresses; an empty one reads "" or "(null)"). An action the player made while a unit was still
  turning plays after it has turned. A push needs a unit whose `movable` variable is set (no unit of the first battle or
  the hotel entrance has it). A hero's counter-attack is recorded and played like an attack (playback waits for the aim
  mode `counter_attack_start` enters), and `decline HERO` when the player makes none. The attacker's
  `ACTION_AWAIT_COUNTERS` waits for that choice without limit, so playback declines a counter-attack the replay has no
  line for (one recorded before `decline` was, or one the recorded battle did not have) and says so in the log. A battle
  the player left by no action of its own (a save loaded, a new game, the console's `level`) ends in `over left` like
  one a script leaves, and nothing played makes it end: at that line the playback is done once the game waits for the
  player (`takes_input`).
- **Checking:** the `replay`, `levelup` and `hotel` groups (the first battle with `BattleReplay.txt` and a rocket
  launcher given before the battle; the port's heavy battle, whose restore shows a stray write before the grid as a
  crash, and the hotel entrance, both with `BattleEndTurns.txt`): played from the start and from each
  turn, every boundary as recorded and the playback's own `replay.txt` the same.
  `Source/Verify/Repro/ReplayBattle.sh REPLAY|latest [--from P] [--to P] [--then quit|play] [--resync]` plays one (from
  a copy, so also a replay a playback recorded in its own work folder; every video skipped,
  `--skip-intro-videos --skip-videos-after 0`: the Incubus battle opens with `incubus.asf`, which ends at once and
  leaves the playback as recorded) (`latest`: the newest in the main checkout's `Replays/`, which `LinkWorktree.sh`
  links into worktrees); a run logs `replay: turn P: as recorded` or each difference, and the folder of its own replay
  to diff with the original. To try something else from a turn, edit a copy: change or drop the actions after it (seeds
  may be left out), or change a value by adding a block at the end of the turn file (`hero ovitz`, then
  `  var movable 1`: two blocks of one object both apply), then play it `--from` that turn; the group checks use (with
  the used item's `deleted` line), walk, push (Ovitz made movable that way) and facing, and that an item line added to
  turn 1's heroes' turn is not played from `1 enemies`; a level-up (`BattleLevelUp.txt`, Sullivan one point of
  experience short of his next level through `--repair-items "…;experience Sullivan 1"`) is noted and played back, as is
  the selection of Ovitz the turn ends with (`select ovitz`); in `01__port_silos`, an edited turn with a barrel gone,
  another on its square and an enemy dying restores so, and Ovitz can push that barrel; edited copies of it check a
  counter-attack that raises the level (`var counterAttack f100` makes it certain, `var hp 30` lets the spider outlast it) and the ammo of a shot with the
  close-up (`enraged 1`); a copy whose base says 3 Distractors were made before plays back with that count.

## The developer console
- **The game's debug flag comes only from a secret command-line switch** and also arms developer keys and a log file;
  the port sets it only while the console runs (`console.rs`). See `Datamine.md`. Developer keys read from the
  decompiled code, not each tried.
- `--level` starts a level with the new game's party and writes no save.
- **A wrong location name** crashes the original's `level`, so the port checks that `dat/NAME/sprite.dat` exists:
  `--level` ends the program at the start (exit code 1, `gorky17: fatal: --level: …`), the console's `level` does nothing
  (`gorky17: error: console command level ignored: …`). Without a name, the console's goes to the default battle.
- **Our own commands** go at the head of the game's command list (`console.rs`, `add_command`): `fps` (the timing
  overlay), `hurt N` (`hurt.rs`: every party hero loses N health, at least 1 left; the game's `heal` refills only the
  active hero), `control NAME` (`control.rs`: the party's hero whose name contains NAME becomes the active one) and
  `weaken` (`weaken.rs`: every enemy fighter left at 1 health point, so the next hit kills it by the
  game's own death: fall, fade-out, removal; `weaken poison` also poisons them, so the start of their next turn kills
  them). Health is an int behind the pointer at +0x248a8, its maximum behind +0x248ac. Repros: `BattleKill.txt` with
  `ReproDeath.sh`, `BattlePoisonDeaths.txt` ("Deaths in the enemies' turn" in `Runtime/EnemyTurns.md`).
- Repro: `ConsoleOpen.txt` with `ReproSave.sh`.

## Tests and repros
- **`TestRuntime.sh`:** no argument runs the smoke test; `merge` with the groups that cover a change tests a
  branch (it reads from git whether the fresh build and the recompiler's tests are needed); `all` runs every group and
  the recompiler's tests, a few at a time (`TEST_JOBS`), and builds the game from nothing once for both. On battery
  `all` puts itself and all it starts, the builds too, on the efficiency cores (`taskpolicy -b`): the same deterministic
  run takes about a fifth of the energy there and three times as long, compiling the runtime about five times as long,
  with the same pictures. `merge` is waited for and stays on the normal cores. macOS also delays such work's timers (an
  8 ms sleep can pass 50 ms), so the runtime's unit tests run outside it. Fewer groups side by side on those cores take
  longer for the same energy, so `TEST_JOBS` keeps its default. (Measured as each process's `ri_energy_nj`,
  `proc_pid_rusage`.) Picture hashes are not committed; compare with `--baseline`. When to run what: `Testing.md`.
- **Deterministic runs are not paced**, so a test takes what its frames and its log cost. `--trace` prints every Windows
  call (most of them render states) and can take as long as the game itself; `--trace-game` prints only the port's own
  messages and each frame's picture hash. A run whose checks read no Windows call uses `--trace-game`.
- **Input scripts wait for the game, not for a frame** (`input.rs`, `script_events.rs`): `wait turn` until the heroes'
  next turn starts, `wait ready` until the game takes the player's input (in a battle no unit acting, elsewhere where
  the Escape menu offers "save"); the frames after a wait count from its end. So a script neither idles nor breaks when
  speech or an enemies' turn takes longer. `--quit-after-script N` ends the run N frames after its last line (with
  `--quit-after-frames` as the limit: a wait that never ends is then a difference), and `--repair-items "turn;…"` acts as
  the first heroes' turn starts. `ready` never comes once a battle is won, nor under the level-up screen: there a script
  counts frames. A script's clicks are at fixed places of the picture, so `TestRuntime.sh` and the repros that walk a
  hero in a battle turn the walk camera off and have a hero selected centred as in the original (`--walk-camera` and
  `--select-camera` given to them turn them on). Scripts whose checks look at pictures of fixed frames (the `direct3d` group's) keep to frames.
- **Every test is deterministic.** Only runs that stop before the game starts read the real clock (`start` checks it). A
  replay in real time is checked by hand with `ReplayBattle.sh`.
- **Videos:** test runs skip intros and cut videos short; `video_skip.rs` lists which keys skip which videos.
- **Dialogues** move on by a left click or by their speech: once a tick, `dialogue_tick` (`f_00459a20`) adds 1/30 s and,
  when the shown part's share of the line's speech is up, calls `dialogue_next` (`f_004593c0`), which is the call a
  click makes. A line without speech, or with speech off, waits for a click. The same timer runs for a whole dialogue (a
  location's or a battle's, from the mode's update `dialogue_update`, where Space ends the whole dialogue) and for a
  cutscene's `DIALOG_DISPLAY` page (the scriptlet's wait, state 8, ends when `dialogue_next` says the page is over). So
  `--skip-dialogues` (`dialogue_skip.rs`) hooks that timer: a part shown for half a second gets `dialogue_next`.
  Checked: the new game's arrival (cutscene pages) and the first battle's opening (a whole dialogue).
- **Repro saves** live in `Build/Repro/`, never `Saves/` (`ReproBattle.sh`, `ReproSave.sh`).
- **A problem in a battle the user fought:** its replay is in the main checkout's `Replays/`;
  `ReplayBattle.sh latest --from "last enemies"` replays the last enemies' turn ("Battle replays").
- **Worktrees:** `LinkWorktree.sh` links the main checkout's game files, analysis output and FFmpeg.

## Tests independent of the game's language
- **The game folder may hold the English or Polish release**; speech lengths differ, so `newgame` and `cursor` checks
  test behaviour within limits, not exact counts or lengths. `TestRuntime.sh merge save GROUP ... --game-folder DIR`
  runs groups on the other release (`save` makes the save they start from with it).
- **`TestRuntime.sh` sets `LC_COLLATE=C`**: in some locales `sort -u` ignores `::` and merges method names.

## Background runs
- **`window.rs`:** never activated, window never shown, no sound device, Mac input ignored, game treated as active. All
  `TestRuntime.sh` and repro runs use it.
- **The light picture** (`light_picture.rs`, off with `--full-picture`): its switches stand between the command line's
  and the settings file's, so what a run names wins over them and they win over a replay's own settings. A replay
  recorded in such a run keeps the settings without them. The real shadows, the smooth models, the whole-map scenery and
  the interface pass stay on: without them the game's own slower ways do the work on the CPU. Its `--no-soft-shadows` is
  for runs with `--no-real-shadows`, whose soft edge is worked out on the CPU. Nothing is drawn into the hidden window.
  Its threads have macOS's utility priority, which leaves the fast cores to other programs and costs no measurable time;
  the lower background priority (`taskpolicy -b`) makes a run about three times as long.
- **Headless** asks `object_draw` for none of a model's parts instead of leaving out more, because the game relies on
  the rest of its drawing in three ways: `object_draw` says whether the object is in view, without which a click finds no
  chest; each animated sprite in view reads the clock, which moves the deterministic clock on (without them a location's
  frames take one refresh instead of two, and the battle after it another random seed); and the main menu's drawing
  needs what its model's leaves behind (a null pointer otherwise). Checked against `--full-picture --no-metal`: scripts with
  clicks, menus, the inventory, saves and battles have the same refresh at every frame and the same turn files, and
  battle replays the same turns as with Metal too.
- **Metal and the Software Renderer differ in random numbers** where the original draws an effect with `rand` that the
  port draws its own way on Metal. Within a replay the seed is set at every turn and action, so its turns are the same.
