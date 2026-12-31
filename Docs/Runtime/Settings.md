# Settings and the launcher

## The settings file
- **Defined in code:** every setting (section, name, default, kind, description for players) is in the shared crate
  `Source/Settings` (`table.rs`), the one place the runtime, the launcher and the player's file take them from; nothing
  tracked lists them again. A setting is on or off (`true`/`false`; an improvement is `true` by default and `false` is
  the original's behaviour) or has a value; as switches, `--name`, `--no-name` and `--name VALUE`. Only `true` and
  `false` switch: `0`, `1` and `off` are values of value settings. main.rs reads every setting through `on` or
  `setting`: the first place on the command line, then the settings file's switches, then the default, so the command
  line wins; the code keeps no other default. **What a value setting accepts** is its kind (a list of choices, a whole
  number or number in a range, a folder, or text with its own check and presets): a value its kind or the setting's own
  parser in main.rs refuses is reported and the default taken. The runtime's `settings.rs` re-exports the crate and
  checks main.rs and `Features.md` against it.
- **The player's file is `Settings.ini` in the saves folder** (`Saves/Settings.ini`, untracked). A run in a window (not
  `--background`) and the launcher write it from the table whenever it differs: every section and setting with its
  description and default, settings this version doesn't know kept in an `[Other]` section (a newer worktree's, which
  shares `Saves/`) and warned of. Only a setting the player changed gets a value; the others are written empty
  (`name =`). A changed one keeps its value until it is reverted (the launcher's Revert, or emptied by hand), even when
  the value equals the default: builds with different defaults share the file (worktrees), and one whose default it is
  must not empty it for the others. Comments of the player's own are not kept. A setting left out or empty takes its
  default, so a newer setting, or a default a newer version changes, reaches the player without their doing anything.
  Without the file, the defaults. While it is missing, the values of the root's `Settings.ini` (the tracked file of
  older versions, now ignored by git) that differ from the defaults are taken over (it listed every setting with a
  value, so one at its default is no choice). Background runs, the tests' included, only read it: they write
  nothing to a saves folder's settings. The settings that equal their defaults give no switch, so the start-up line
  `from …/Settings.ini: …` shows only those that differ; an unknown name or a value a setting doesn't take is a warning.
- **Any other file** (`--settings FILE`: a battle replay's `Settings.ini`, which lists every setting then in force) is
  only read, and a feature is on only where it says so: an on-or-off setting it leaves out or empty is off
  (`--no-name`), so a replay recorded before a feature existed plays without it. A value setting it leaves out or empty
  takes its default, except one whose own value is a feature, which takes the original game's (the crate's
  `ORIGINAL_VALUES`: `keep-replays` 0, nothing deleted). `--no-settings` reads none: every feature off, the original
  game. Checked: a replay whose `Settings.ini` lacks `stun-resistance` plays with `--no-stun-resistance`
  (`BattleStunTwice.txt`'s second dart stuns again); `--no-settings --stop-at-winmain` logs every feature off; the
  crate's unit tests (the player's file written with its unchanged settings empty, an older file's values kept, those equal to
  the defaults too, its missing settings at their defaults, a reverted setting emptied, the legacy file taken over, a replay's file read).
  Studies without the game (`--dump-video`) read no file.
- **Renamed settings:** every file is read with an old name as its new one (the crate's `RENAMED`), unless it also gives
  the new one, so a replay recorded before a rename keeps that feature as recorded and the player's file is written with
  the new name. A renamed value (`RENAMED_VALUES`: `neural-upscaler-model = nomos`, now `plksr`) is read as the new one;
  the kept pictures' file names still say `nomos` (`Model::kept`), so none is made again. A value that
  is now two settings' (`SPLIT_VALUES`: `start-look = hardware`, now `original` with
  `original-look = hardware`; `ai-upscaler = nomos`, now `neural-upscaler = true` with
  `neural-upscaler-model = plksr`) is read as both. The command line takes the old names and values too (`with_new_names`). A setting folded into another (`clean-loading-screen`, now part of widescreen)
  has no new name: it is warned of and changes nothing.
- **Which file:** `--settings FILE`, else `Settings.ini` in the saves folder (`--saves DIR` moves it too, so tests read
  their own, missing: the defaults); `--no-settings` reads none. The root is the parent of the exe's folder when an exe
  is given on the command line, as given, not where a link to the exe leads (a worktree's game folder holds links to the
  main checkout's files); without an exe the root is the current folder. `RunGame.sh`, the launcher and every test and
  repro give no exe: they run from the project's folder, and the scripts pass `--game-folder` (`Tools/GameFolder.sh`),
  since a test's own settings file (`--saves` elsewhere) has no folder chosen.
- **Folders:** `Saves/` and `Replays/` are in the root (`--saves`, `--replays` move them for tests). The game's files
  are in `game-folder` and GOG's soundtrack in `soundtrack-folder`, each from the root or a full path and empty until
  the player chooses it in the launcher, so the game may lie anywhere without moving the saves or the settings; an exe
  given on the command line wins over `game-folder`. No game folder, or one without `gorky17.exe`, stops the port at
  start with a message saying so; no soundtrack folder is the game's own music. The build, the tests and the analysis
  scripts take the game from the same setting (`Tools/GameFolder.sh`, which reads `Saves/Settings.ini`; the Python
  scripts through `GameFolder.py`).
- **Checks:** the crate's tests check that every setting has a section, a description and a kind that accepts its
  default, and that the file written lists every setting in order; the runtime's `settings.rs` tests check that every
  setting but the launcher's own (`LAUNCHER_ONLY`) is read by main.rs with its kind (a value setting also in its option
  values) and never by `flag` or `value`, which skip the default, that main.rs reads no setting the table lacks, and
  that `Features.md` names the same switches. A default that its parser refuses stops the game at start, so any run
  catches it.

## The launcher
- **`Build/Launcher`** (`Source/Launcher`, egui through eframe, chosen as the simplest cross-platform stack, drawn by
  wgpu: Metal on the Mac, Vulkan or DirectX elsewhere; its OpenGL renderer paces frames unevenly on the Mac, so
  scrolling looked like 30 fps, and wgpu needs the objc2 0.6 family of Metal bindings beside the game's 0.5 ones (winit
  0.30's)): the window "Gorky 17 Redacted Launcher v" with the version (named "Gorky 17 Launcher" in the Dock and menu
  bar), drawn with the game's own frames and logo ("The launcher's look" below) and egui's fonts. It has the Start tab,
  the Saves tab, tabs that group `Settings.ini`'s sections (Display: Display, Widescreen, Picture, Textures,
  Effects, Models, Shadows, Lighting, Motion; Gameplay: Content, AI, Difficulty, Battle pace, Fixes; Interface: General, Battle,
  Inventory, Input, Developer; Audio: Audio, Soundtrack; Video: Video, Enhanced video; the settings file lists the
  sections in the same order; the first section of Audio, Video and Replays shows as General, and Enhanced video as Enhanced)
  the Upscaler tab (section Neural upscaler) and Replays. In all of these but Start, Saves and Upscaler, each section of settings is closed until a click on its heading (a
  chevron on its left) opens it; which are open is not remembered once the launcher closes. A setting the
  player changed (even to its default's value, until it is reverted) has its name marked, the default shown and a Revert button; a section with changes has its heading marked,
  their number and a Revert button for the whole section on its right, open or closed, and its tab is marked too. The
  game and soundtrack folders are never marked or reverted (their default is none chosen), and Revert all keeps them.
  Names come from the settings' own (`smooth-camera`: "Smooth camera"), so the launcher, the file and the command line
  say the same (the upscaler's models have their quality and speed beside them in the launcher); each tab shows whole sections of the table. Inputs follow the setting's kind; text that the kind refuses
  is shown in red and not saved. It opens the player's `Saves/Settings.ini` as the game does (Source/Settings) and
  writes it at once, so the file lists every setting from the start; each change is saved at once. Settings in the
  crate's `MAC_ONLY` are hidden on other systems; those in `LAUNCHER_ONLY` (section Launcher, shown on the Start tab)
  are the launcher's own: the game is never given them and replays don't record them.
- **The game's folder comes first:** the launcher reads its look from the game folder each time it opens. While none is
  chosen, or the chosen one can't be read (no `gorky17.exe`, a missing or damaged archive), it shows only a plain screen
  that asks for the folder (typed, Browse… or the GOG installer; the reason in red when a folder chosen before fails)
  and remembers it once it holds the game. Changing the folder in the Start tab reads the look anew; one that can't be
  read leaves the look and turns Play red. `Build/Launcher --first-start` (also through `RunLauncher.sh`) shows this
  start as a new player sees it: settings of its own (`Build/LauncherFirstStart/Settings.ini`, the defaults anew each
  time), which Play gives the game too (`--settings`); the saves and replays are the player's.
- **The launcher's look** (`art.rs` reads the pictures, `skin.rs` draws with them; nothing of the game is built in or
  written anywhere): from `common/sprite.dat`, the battle summary's frame with its scroll bar, concrete, steel line and
  bottom bar (`raport.spr` 0: the stats and weapon skills popups' look, whose own frames are too narrow to widen), the
  stats popup's name plate and thin portrait frame (`herostats.spr` 17, 18: tabs and large buttons; fields and list
  rows), a message box's button without its screws (the lower right one cuts into the part taken, so the bright edges
  are continued over it to the corner) and its tick slot and tick (`ebox.spr` 1, 0, 3) and the weapon skills' scroll
  handle (`weaponskill.spr` 1); from `common/other.dat`, the main menu's logo `gorky.3df` at its size there (400 × 132
  points), with `gorky-light.3df` as its shadow. These sprite sets are the same in the English and Polish GOG releases.
  A game pixel is a point. Frames are drawn in nine parts, their middles repeated and mirrored every other time, so a
  side must take in every line that isn't to be repeated; the concrete's three rows are blended into one and stretched
  to the width, as repeating it sideways shows. egui's widgets draw no frames of their own (`skin::visuals`): each is
  added over a reserved shape that gets the frame once its place is known.
- **The launcher's sounds** (`sound.rs`, setting `launcher-sounds`): the game's own, from `common/sound.dat`. As in its
  main menu ("Menu sounds" in `Runtime/Sound.md`), `menu1.wav` when the mouse moves onto another button, tab, tick box,
  list or heading (only while the window is active) and `click.wav` when one is chosen with the mouse or a key; but
  `itemchoose.wav` for a tick box, and `keyaccept.wav` for whatever starts the game (Play, Continue, a save's Load, a
  replay's Play and Watch), once it has started. They come with the look, so the screen that asks for the folder is silent until it is given the game;
  sounds that can't be read only leave the launcher silent. They follow the game's effects options (`mvolume` and
  `sound` in `Saves/Registry.ini`, read again when the window gets the focus). One place hears every widget: egui's
  click events and hovered widgets, texts and text fields left out, so a widget drawn by hand must report itself
  (`widget_info`). A thread of its own opens the device (`cpal`) for the first sound and closes it after 3 s of silence,
  so an open launcher keeps no device awake; the closing launcher waits for its last sound (at most 1.5 s), its window hidden
  first when the game was started.
- **The project's own logo** (`lettering.rs`: our redesign of the game's logo, not a copy of it: tall, very heavy
  capitals in its proportions, rounded G and O and its R facing left, drawn as polygons and shaded as brushed, bevelled
  steel with pits and patches of rust, smooth at any size) is for the players' page:
  `Build/Launcher --export-title FILE [HEIGHT]` writes "GOЯKY 17" with the subtitle "REDACTED" (`lettering/subtitle.rs`:
  worn off-white stencil capitals on a black felt marker's bar, rising 2° across the title's bottom right) as a PNG with
  transparency and opens no window (HEIGHT is the title's letters with their glow; the picture is higher by what the
  subtitle hangs below them); the page's logo is this export at its default height. The launcher shows it nowhere; its
  icon (window and Dock: "G17" in the same letters on a dark charcoal rounded square, `icon.rs`, `--export-icon FILE`)
  is ours too, as the icon must exist before any game folder is known.
- **The Start tab** opens with the introduction for players (`intro.txt`, the user's to write), then the game and
  soundtrack folders, each typed or chosen with Browse… (the system's folder picker, `rfd`: NSOpenPanel on the Mac; a
  folder inside the project is written from its folder, as the defaults are) and checked: the game folder must hold
  `gorky17.exe` (nothing more: releases differ by store and language; the note names the game's language, or says it is
  unknown: "The port's own texts" in `Runtime/Interface.md`), the soundtrack folder at least one `.mp3` (the runtime takes GOG's
  names and players' own; with none, or `soundtrack` off, the game plays its own music, so it is only reported). Beside
  the game folder's Browse…, "Extract from GOG installer…" asks for GOG's Windows installer
  (`setup_gorky_17_<version>.exe`, its `-1.bin` beside it), extracts the game into the chosen game folder, or the
  project's `Game/` (git-ignored) while none is chosen (the folder must be missing or empty, so a game there is never
  overwritten), on a thread of its own without running the installer, and makes that the game folder (`installer.rs`).
  It runs innoextract (on the PATH or in Homebrew's `/opt/homebrew/bin` or `/usr/local/bin`, as an app started from the
  Finder doesn't get the shell's PATH; a missing one is reported with how to install it) and shows a progress bar with
  innoextract's own percentage: with `--progress=1` it writes its bar to the standard output about ten times a second
  even into a pipe, each drawn over the last after a carriage return. The extraction is followed on every tab. Each GOG
  release holds one language: the game files carry one tag (`en-US`, `pl-PL`; the installer's own language list is only
  for its screens), the most common among them outside the installer's `[temp]` files is the one extracted. Then "All
  settings": how many settings are changed, "Revert all" and "Original game" (every improvement off and
  `ORIGINAL_VALUES`; a setting that has that value already isn't marked as changed; the folders and the launcher's own
  settings are kept); last "Startup": full screen, intro videos,
  the look the game starts in (as if F1 were pressed at the start) and whether the launcher stays open once the game
  starts.
- **Where things are:** the root is the current folder when it is the project's (it holds `RunGame.sh`), else the
  launcher's folder's parent (`Build/..`); the program is `Game` beside the launcher. Play starts it from the root with
  no exe (the runtime then takes the current folder as its root) and closes the launcher unless `keep-launcher-open` is
  on. Continue, beside it, does what the Saves tab's Load does with the save written last, the quick save included (the
  one the game's own Continue takes); it is greyed out without a save. Close, at the bottom right, closes it without
  starting the game; between them the bar shows the game's build and "Commit <hash> v<version>" (`Build.txt` beside the
  program; saves and replays show their commit the same way, without the version when they lack one). Play and Continue
  are green while the game folder holds `gorky17.exe` and red (their tooltip saying why) while not, and then refuse to
  start; the game must be built already, and a missing program is reported. The game's output (every `gorky17:` line, a
  panic's or guest fault's message) goes to `Saves/Logs/Game.txt`, the run before kept as `Game-previous.txt`, and a
  thread waiting on the game ends it with `launcher: the game ended: exit code N` (101 a panic, 2 a guest fault) or
  `signal N`; a game the launcher starts has no terminal, so without the file a stop leaves nothing behind (macOS writes
  a crash report only for a signal). A replay's game logs into `Build/LauncherReplay/Saves/Logs/`.
- **Full screen** (on the Start tab and first in the Display tab's Display section) is the window's remembered state
  (`[Window]` `fullscreen` in `Saves/Registry.ini`): the launcher shows it and writes only that line before starting the
  game, or passes `--fullscreen` while the file or line doesn't exist yet.
- **Saves:** the load menu's saves in `Saves/` (archives, and the original's loose files until the game packs them:
  "Files in `Saves/`" in `Runtime/Platform.md`), the quick save (slot 31, the port's own) on top as in the load menu, then slots
  1-30 newest first (the battle autosave `battle.sav` is left out, as the game's load menu never shows it), as the
  replays are listed: the screen as it was saved (`N.wide.bmp`, at least 150 points high; a save from before the port
  wrote it shows the load menu's 4:3 picture `N.bmp`, 213 × 160, the screen's middle shrunk), the name typed for it (not
  for the quick save, whose name is the game's own text for it: it shows as Quick save), its slot and chapter, when it
  was saved and the build that wrote it (`built`, `commit`, `port-version`). A save is text with each byte XORed with
  the low 8 bits of its offset × 0x65 (the game's save stream, used when saves are encoded, as the release's are): its
  first line is the typed name, its second the chapter (`04_city`), which the launcher reads as the load menu does
  (names in Windows-1250, the Polish release's code page). The save records neither when nor by which build it was
  written, so `save_info.rs` (a hook on `save_game`, which the menu's slots and the quick save go through) writes that
  into its archive as `N.sav.txt`, and the screen as `N.wide.bmp` at the game's size (640 × 480, wider in widescreen): a
  hook on `capture_menu_thumbnail` (`f_004133c0`, which takes `N.bmp`'s picture as the menu is entered in a running game
  and before a quick save) keeps the screen first, the frame last flipped (synced back from Metal, without the panel's
  layer of the frame being drawn), at that frame's width, not the width of the one being drawn; a save without one shows
  how long ago its file was written. The list is read as the launcher opens, by Refresh and each time its window gets
  the focus, so a save made meanwhile is there for Continue too. Load starts the game with
  `--skip-intro-videos --load NAME`: on the main menu's first tick the runtime loads `SaveGame\NAME.sav` as a click on
  its load slot does and leaves the menu (`console.rs`); a missing save leaves the menu up. Delete asks to confirm, then
  removes the save's archive (or its loose files). Delete all in the Replays tab (not in Saves) asks to confirm, then
  removes every replay listed. Open folder in the Saves, Replays and Upscaler tabs shows that folder in the system's file manager
  (`open`, `explorer` or `xdg-open`).
- **The Upscaler tab** (`upscaler.rs`, and `settings::upscaler`, which it shares with the runtime) opens with an explanation for
  players (`upscaler.txt`). It calls the drawing's own enlarging (`filter` and others, in the Display tab only) the first pass, the
  neural upscaler ("Upscaled by a model instead" in `Runtime/Direct3D.md`) the second, and what they enlarge assets. How many are upscaled is told
  from the cache's file names against the list that comes with the port (`Data/upscaler_assets.txt`), so opening the tab starts nothing. "Upscale everything now"
  starts a hidden run of the game's program (`--neural-upscaler-cache fill`). Its time is estimated from the tiles left, the model's times on an M6 (`MODELS`) and
  this computer's speed, which the first such run measures (`Saves/Cache/Speed.txt`); while it runs, more and more from its own pace. The run ends when the
  game or a replay is started and with the launcher, by a pipe to
  its standard input (`--quit-with-input`), so a launcher that crashes leaves none behind; what is done is kept, and its output is in
  `Saves/Logs/Upscaler.txt`. With another model or precision chosen, the tab tells how much of the cache is of no use now and suggests deleting it.
- **Replays:** `Replays/` newest first, each with its `picture.bmp` (a blank "No screenshot" of the same size when it
  has none), level, recording time, the game build that recorded it (`built`, `commit` and `port-version`, when the
  replay has them) and a turn to start at: Play restores that turn and hands the battle over
  (`--replay-from T --replay-to T --replay-then play`), Watch plays the replay on from it. As `ReplayBattle.sh` does,
  the replay is copied into `Build/LauncherReplay/` first (the player's folder is only read) and played with its own
  `Settings.ini`, saves of its own there, `--level` for a battle that began a new game, the current game folder,
  `--skip-dialogues` and every video skipped.
- **The lists' pictures** are as high as the row's text and buttons beside them: the height the row took when last laid
  out (a frame is laid out again when it changes).
- **Checks:** its unit tests, the tests' `launcher` group (the folders' checks, the installer's language, the extraction's folder
  and progress, a replay's turns, the saves' list, the full screen line, the sounds' reading, mixing and when each plays, its archives' and pictures' decoding). Checked
  on screen with a build that screenshots itself (egui's `ViewportCommand::Screenshot`, window off screen and inactive)
  and feeds itself mouse and key events (`App::raw_input_hook`): the look at the default and smallest window sizes, the
  screen that asks for the folder (none chosen, one that is gone, a wrong one typed, then the right one), the scroll
  bar's handle, track and arrows, the folders' checks (a missing soundtrack folder reported), the tabs' marks, a changed
  setting's Revert, a section's heading opening and closing it and its Revert (clicked in frames rendered without a
  window), the replays' and saves' pictures. Continue was clicked in frames rendered without a window, with a stand-in
  for the game: greyed out without a save, the right options with one, the launcher closing or staying as set. The
  replay launch's command line played the lab generator entrance replay from `1h` to the end with no difference (with
  `--replay-then quit --background`). The extraction took the Polish and the English GOG installer into an empty folder
  (the same `gorky17.exe`), its bar drawn on the first screen and in the Start tab (frames rendered without a window:
  `App::ui` in egui's `run_ui`, drawn by `egui_wgpu`'s renderer into a texture). Not checked: Play and Continue starting
  the real game, the replay buttons and the extraction's button clicked in a visible window (they open the game or the
  system's pickers), and the pickers themselves (they need a click).
