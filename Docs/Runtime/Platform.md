# The platform and the bridge

## Guest memory and the null guard
- **Layout:** the whole 4 GB guest space is one reservation (`bridge::windows::memory` has the map); the first 64 KB is
  inaccessible, as on Windows. One host page more is mapped past 4 GB, so a 16- or 32-bit access at the last addresses
  stays inside the mapping (the generated C and the bridge do no bounds checks), and the bridge cuts a Windows buffer at
  4 GB, so a game-supplied pointer and length can never reach past it.
- **Null guard:** macOS reports a protected-page access as SIGBUS, not SIGSEGV. A guest fault prints one line naming
  read/write and the recompiled function, exit code 2. A fault outside guest memory, an illegal or trap instruction, an
  arithmetic fault or an abort is a crash of our own code: the handler prints a line naming the signal and the function,
  then the system's default is put back and the crash happens again (a fault returns to the same instruction, an abort
  is raised again), so it ends as usual (SIGSEGV 139, SIGABRT 134) with macOS' crash report. Both hand their line to the
  crash report first. Written in C because it needs the arm64 `ucontext_t`. Check: `test_memory_guard.c` in
  `TestRuntime.sh`.
- **Limits:** no register dump, no guest instruction address; only the game thread has an alternate signal stack, so a
  native stack overflow on the loading thread is not reported.

## Crash reports
- **What is reported** (`crash_report.rs`): a panic (exit code 101, from the panic hook in `window.rs`), a guest memory
  fault (2, the null guard hands its line over before `_exit`), a fatal stop of the recompiled code (2, bridge
  `rt_fatal`) and a crash of our own native code (the null guard's other signals, before the system's end) each write
  `Crashes/<date>_<time>.txt` in the saves folder, once per run, and name it on stderr: what happened, the native stack
  (the recompiled game functions appear as `_f_<address>`, so a fault's guest call chain is there; lines come from
  `debug = "line-tables-only"`, which leaves the code as it is), the build (`Build.txt`), the command line, the battle
  point, the battle being entered and the replay being recorded (read without waiting for their locks), and the last 48
  KB of output. A native crash also gets macOS' own report (`~/Library/Logs/DiagnosticReports`); a stop the game itself
  chooses (`ExitProcess`, `--quit-after`) is no crash. Not caught: a native stack overflow on a thread without an
  alternate signal stack (all but the game thread), and a wild write inside guest memory, which is all mapped and never
  faults.
- **The output's tail:** from the start of `main`, stderr is a pipe; a thread passes every byte on to the real stderr
  and keeps the tail. A report, and `atexit`, put the real stderr back and wait up to a second for the thread to reach
  the pipe's end, so nothing printed is lost at exit (`_exit` in the guard comes after its report). stdout is not
  captured (nothing prints there).
- **The fault handler's report runs in a signal handler**, which is not async-signal-safe (it allocates and reads
  files); the fault is synchronous, on the thread that touched the address, and the program ends right after, so a lock
  held at the fault (malloc's) is the only way it can hang. For a native crash a 5 s alarm then gives the report up and
  lets the system end the program.
- **Checks:** `--crash-test panic|fault|fatal|native|abort` stops at the 30th flipped frame that way (development only);
  the start group checks a panic's, a guest fault's and a native crash's report.

## The second thread and how threads run
- **The game's threading:** one extra thread, the loading animation, drawn straight onto the primary surface every 20 ms
  between scene changes and before combat. The game uses no locks: its C runtime is the single-threaded one and the
  threads talk through plain flag bytes. Thread handles are never closed.
- **Original-game hang:** the main thread's "wait until the thread is not mid-frame" loop was compiled into an endless
  loop when it finds the flag set; on Windows the game occasionally froze there. Unverified whether the port's thread
  switches can reach it.
- **One thread runs at a time** (`threads.rs`); the turn changes only inside Windows calls (`Sleep`, or any call once
  the 20 ms slice is used up). Why: no locks are needed in the runtime, and deterministic runs switch at the same calls
  every time.
- **Deterministic runs:** file reads take no virtual time, so the loading animation hardly shows. Real-time behaviour is
  unchecked.

## The heap
- **Only the statically linked C runtime calls the Windows heap and VirtualAlloc functions**; the game uses
  `malloc`/`new`. Small blocks come from the C runtime's own manager on VirtualAlloc regions, large ones from
  `HeapAlloc`.
- **Bookkeeping lives outside guest memory** so game overruns can't corrupt the allocator; overruns past a block are
  detected on free/resize and warned about. Windows semantics (zeroing only on request, in-place growth, unknown-block
  free fails) are kept. Check: unit tests in `heap.rs`.

## VirtualAlloc regions and file views
- **The C runtime relies on Windows' promise that newly committed pages are zero**; it decommits and releases 32 KB
  groups as blocks free up. Regions use Windows' 64 KB granularity.
- **Uncommitted memory is kept zero** at decommit time, and whole 16 KB macOS pages are remapped so their RAM goes back
  to macOS.
- **Limit:** commit state isn't tracked, so touching reserved-but-uncommitted memory works where Windows would fault
  (macOS pages are 16 KB, Windows commits 4 KB). File-view release is tested only via the region tests.

## The registry
- **The game uses one key, `Software\Metropolis\G17`**, under both hives. `HKLM` `src` (written by the installer) is the
  install folder; empty or missing → "Game not installed!", and videos are read from `src` + `avi\`. `dst` is never
  read. `HKCU` holds the options and `rmode`, the chosen graphics device.
- **Stored in `Saves/Registry.ini`** (`registry.rs`), readable INI, seeded with what GOG's installer writes (`src` =
  `dst` = `C:\GORKY17`, added to a file that lacks them). Each key is a section (`[Game]` HKCU, `[Install]` HKLM,
  `[Window]` ours, any other by its full name); a value's type shows in its text (`123` DWORD, `"text"` string, `hex:`
  the rest), so it round-trips exactly. The game's strings are written as text only when they are printable ASCII (the
  file stays UTF-8). A `Registry.reg` (REGEDIT4) of older builds beside it is read while the file is missing and renamed
  `Registry.reg.imported` at the first write.
- **Written whole** only when the game closes a changed key or the window's settings change: a run that changes nothing
  writes nothing.
- **Port settings** (window size/position, full screen) live in a `Mac` subkey the game never reads; the window thread
  and game thread share one locked registry so neither loses values. Check: unit tests in `registry.rs`.

## Files in `Saves/`
- **The saves lie directly in `Saves/`:** the game's saves folder `SaveGame\` is `Saves/` itself (`files.rs`). A
  `Saves/SaveGame/` of older builds is emptied into `Saves/` at start (a name already taken stays behind, with a
  warning).
- **How the game uses its saves:** it only probes them by name, never lists the folder. The load and save menus take
  each slot's time from `FindFirstFileA("SaveGame\N.sav")` (sorted with `CompareFileTime`; the newest is selected), its
  name from the first line of `N.sav` and its picture from `N.bmp`; loading reads `N.sav`, then `N.sav.dat`. `save_game`
  writes `N.sav`, then `N.sav.dat`, each opened, written whole and closed; the save menu's slot (and the quick save)
  writes `N.bmp` after it returns. The battle autosave writes `battle.sav` and `battle.sav.dat`, no picture. Check:
  `--trace`'s `CreateFileA` lines.
- **One archive per save** (the crate `save_file`, shared with the launcher): a zip in `Saves/` named after the save and
  the name typed for it (`3 - Lab.sav`, the quick save (slot 31) `quick.sav` and the battle autosave `battle.sav`
  without a number; characters Windows forbids become `_`, at most 60 of the name), holding the game's files and the
  port's under the game's names (`3.sav`, `3.sav.dat`, `3.bmp`, `3.wide.bmp`, `3.sav.txt`), each deflated. Zip because
  every system opens it without extra tools; unpacked into the original game's `SaveGame` folder it is a save the
  original loads. It is told from the game's own `.sav` by its first bytes (`PK\3\4`: a save is encoded text, whose
  first four bytes can't be that). `files.rs` shows a part of an archive to the game as the file it names: opened, it is
  read into memory; written, it goes into the archive when closed (the archive is written whole, a temporary file
  renamed, renamed after the save's new name). A `.sav` written starts the archive anew, as the game writes it first.
  `FindFirstFileA` in the saves folder also lists each archive's save as `N.sav` with the archive's size and time. The
  archive's parts are found by how their names end, whatever save they name, so an archive copied into another slot
  (`Tools/CopySave.sh`) or a replay's `start.sav` works as it is; parts inside a folder and macOS's `__MACOSX/` entries
  (an archive made with Finder) are read too, stored or deflated; times are the extended timestamp (MS-DOS times name no
  zone).
- **Loose saves** (the original's, or an older build's: `N.sav` that is no archive) are packed at start
  (`save_file::convert_loose`): the archive gets the `.sav`'s time, and the loose files move to `Saves/Backup/` (or
  `Backup/2/` … where a name there is taken), where the original game can still take them. An archive of the same save
  that is newer stays, and only the loose files move; an older one moves to `Backup/` too. Loose files that appear while
  the game runs are read as they are, as the loose save wins over an archive, until the game writes that save: its
  `.sav` moves them to `Backup/` first. Check: unit tests in `save_file` and `files.rs`; `TestRuntime.sh save` (the
  new game save is one archive the system's `unzip` reads).
- **Writers:** the C runtime (the saves, newest found by last-write time) and one developer tool in the game that
  rebuilds the data packs (command-line switch only).
- **The game folder is never changed:** reads try `Saves/` then the game folder; writes always land in `Saves/`,
  creating missing folders (the game never creates `SaveGame`), and an original opened for modification is copied first.
  Windows creation-mode semantics are kept. Check: unit tests in `files.rs`.
- **The game's sprite cache is never written:** the original never maps a location's sprite pack
  (`dat\<folder>\sprite.dat`, 0.2–19 MB; `dat\Common`'s is mapped directly) from the game folder: `location_data_load`
  copies it into one of the r-files `dat\r1.dat` to `r7.dat` and maps the copy. Each r-file ends in 300 bytes naming the
  pack it holds (`dat\<folder>\sprite.kdt`); a pack none holds is copied into the least recently used r-file big enough
  (the order is HKLM's `rlist`), so the r-files must exist: GOG ships `r1`–`r3` as zeros (5 MB, 19.1 MB, 19.1 MB), and
  without them no location loads (the game's "sprite data read/conversion error", then a crash). The copy is for CD
  installs and for converting a pack in place when its pixel format (its 160-byte entry `1.bin`) is not the screen's;
  every pack of the release has the same one, the 565 screen's the port always reports (`SpritePackFormats.py`, checked
  in `RunReports.sh`), so no conversion runs. The game's start also has code making `r1`–`r3` (5, 25 and 25 MB) when
  `r1` is missing, behind a flag set only while two other packs map, so it never runs. In the port `dat\r1.dat` reads as
  the loading location's pack followed by its name (`files.rs`, told by a hook on `location_data_load`), so the game
  finds it cached and maps the game folder's file; the other r-files are missing, the game folder's are never read and
  `Saves/dat/` gets nothing. Check: unit tests in `files.rs`; `TestRuntime.sh battle` (the battle's pack read through
  `dat\r1.dat`, no r-file written).
- **Limits:** writable file mappings are refused (the game's mapper can ask for one); a deleted original can't disappear
  (only matters for the developer tool); files in `Saves/` carry real Mac times even in deterministic runs.

## The deterministic clock
- **All time the game sees comes through Windows calls** (no `rdtsc`): mainly the performance counter (read as seconds);
  `GetSystemTimeAsFileTime` only for the C runtime's `clock()`, `GetLocalTime` only for debug-log stamps.
- **Deterministic mode:** virtual time from 2000-01-01 that advances a fixed step at each read and by `n` at `Sleep(n)`,
  so time depends only on what the game did. Consequence: animation speed is not real; the mode is for comparing runs.
  Check: two deterministic traced runs give identical logs (`TestRuntime.sh`).
- **The port's own timing reads the clock without moving it** (`Clock::now`), never through the game's readings
  (`ticks`, `counter`): each of those is a read that moves virtual time on, so a feature timing itself that way (one
  read per drawn frame) shifts everything the game does after it and changes deterministic runs' pictures. Only the
  Windows stand-ins (`platform/`) make such reads; check:
  `git grep -n 'clock\.\(ticks\|counter\)' Source/Runtime/src/game` prints nothing.

## The window (winit)
- **The game creates one borderless, screen-sized window** whose class has `CS_DBLCLKS`. It ignores messages until
  DirectDraw is set up, never waits for messages except in `WaitMessage` while inactive, and closes on unhandled
  `WM_CLOSE`. The port's `WaitMessage` sleeps until the window posts an event (no polling) and returns once one becomes
  a message or the quit state is set.
- **winit owns the main thread** (macOS requires window work there); the game runs on its own thread and the two only
  exchange requests and events — the game never runs inside a winit callback. Sent messages (`WM_CREATE`,
  `WM_SHOWWINDOW`, `WM_SIZE`) call the window procedure directly; focus is posted, and the close button sets the game's
  quit state (`QUIT`) instead of posting `WM_CLOSE`.
- **The game sees a 640×480 screen**, the display mode it sets.
- **Focus:** a run started from a terminal may not get focus; the game then pauses in `WaitMessage` until clicked.
  Deterministic and background runs ignore Mac focus and post one activation.
- **`GetProcAddress` finds nothing outside the exe's imports**, so the game falls back to its imported
  `DirectDrawEnumerateA`. The game's own title for its window differs between releases (the English GOG one's is
  "Odium"); the output's `window` line prints it (`TestRuntime.sh`' `start` group checks it), and the Mac window is
  always titled "Gorky 17 Redacted Unofficial v" with the version (`Source/Version.txt`).
- **The program's name** (`settings::app_name`, the game and the launcher): for a plain executable, not an app bundle,
  macOS shows the file's name (`Game`, `Launcher`) in the Dock, the menu bar, the app switcher and Force Quit. An
  Info.plist linked into the executable (`__TEXT,__info_plist`) does not change it, nor does the process name;
  LaunchServices' display name does, set through the private `_LSSetApplicationInformationItem` with
  `_kLSDisplayNameKey` once `NSApplication` exists (Chromium's way), looked up when it runs. winit's application menu
  ("Hide …", "Quit …") reads `NSProcessInfo.processName`, set before the event loop is built. Check:
  `lsappinfo info -only name <pid>` on a `--background` run says "Gorky 17". An app bundle (its `CFBundleName`) would
  need neither.

## How the game picks its graphics device
- **The game always shows a driver dialog** listing each Direct3D device × 640×480 mode; the registry `rmode` only
  preselects, Cancel quits. It adds a "Software Renderer" entry (a copy of a windowed software entry) first; without a
  640×480 mode it stops with "brak trybu graficznego 640x480".
- **After OK it saves `rmode` with full screen set**, then sets up the device; the Software Renderer flag is "chosen
  entry is the Software Renderer entry".
- **The port runs the dialog invisibly** (`dialog.rs`): it drives the game's dialog procedure and picks the first
  non-software device (Metal) or, on request, the Software Renderer. Check: `TestRuntime.sh` checks the saved `rmode`.

## The device list and DirectDraw's COM objects
- **The game keeps a device only if** it isn't Direct3D's Null device, the driver renders the mode's bit depth, and (for
  "can draw in a window") the driver has `DDCAPS2_CANRENDERWINDOWED` and the desktop's depth.
- **COM objects** are vtables of named placeholder addresses, so traces name every method call and a missing method
  stops the run with its name. `IDirectDraw`/`IDirectDraw4`/`IDirect3D3` are one object, as on Windows.
- **We report** one primary driver with stretching blits (the game's hardware zoom), a hardware device "Direct3D HAL"
  (unless software) plus "RGB Emulation", which the game turns into its Software Renderer, and a single mode: 640×480,
  16-bit RGB 565, 60 Hz, also the desktop's.

## COM, full screen and the message loop
- **COM:** the game uses only `CoInitialize`, `CoUninitialize` and `CoCreateInstance` (the DirectShow video player).
- **While applying the device the game drains its message queue**; in deterministic runs that is where the posted
  activation is delivered. The Mac window's size and full screen are independent of the game's full-screen switch.

## The renderer's setup
- **The game always sets up Direct3D, also for the Software Renderer**; only triangle drawing differs. It retries with
  another device if setup fails.
- **It always takes the full-screen path** (exclusive level, 640×480×16, primary with one back buffer, 16-bit Z-buffer).
  The exclusive level and `SetDisplayMode` are accepted without effect; the Mac's screen mode never changes.
  `TestCooperativeLevel` (each frame) always succeeds.
- **Surfaces are 16-bit pictures in guest memory**, because the game locks and writes them directly. With the Software
  Renderer, device and viewport only record state.

## The first frames
- **The original clears through Direct3D's `Clear2` during setup even for the Software Renderer**, because it clears
  before setting the Software Renderer flag; `Clear2` must work in both modes.
- **`Flip` swaps the memory of the two surface objects**, as Windows does; the game always passes `DDFLIP_WAIT`. Pacing:
  "Frames paced by the display link" in `Runtime/FramePacing.md`.
- **Gamma control is not offered**; the game goes on without brightness control. Frames are black until the first video.

## Frames through Metal (software picture)
- **Frames are uploaded as `B5G6R5Unorm`**, Metal's native RGB 565, so no CPU conversion; only the latest pending frame
  is shown.
- **The game also draws straight onto the screen without `Flip`** (videos, the loading thread), so unlocking the primary
  also presents; identical pictures are dropped.
- **The shader is compiled from source at runtime** by macOS's Metal compiler, so building needs no Xcode tools. Check:
  an off-screen unit test draws a test picture and checks colours and orientation (`display.rs`).

## The main menu
- **The menu is screen 3 of the game's screen switch**; every drawing helper branches between Direct3D and the game's
  own span code, but texture-wrap and specular render states are set through Direct3D regardless, so render states must
  be kept even for the Software Renderer.
- **The 1-pixel black border is the game's own**, and the menu has no background video.
- **The menu's font ("3d_menu") has lower-case letters and digits only** (no capitals, no punctuation; the menu's texts
  are all lower case): `draw_menu_text` draws a character it lacks as nothing, with no width. Its other characters are
  the Polish letters. Our labels on the menu (`version_label.rs`) are lower case, and a full stop or a dash is the top
  of the font's "i" (the letter's quad taken from `draw_sprite` and cut to its dot; a dash stretches it wide at the
  small letters' middle). The font's "f" reads as a long s and its "1" as an "l", so "F1" gets a capital F: the "l" with
  two such stretched dots as its bars. A percent sign is two small "o"s and a row of dots. The look's label is drawn in the window's original look too, but not in a
  screenshot's picture of it. The Software Renderer's menu draws no shadows (`draw_main_menu` skips them,
  `renderer_is_software`).
- **The menu's shadows:** an item's shadow is its text drawn white with blend mode 3 (darkening), before the items, at
  the point moved away from the mouse (`menu_shadow_offset`: (point − mouse) × strength / 256, clamped to a limit on
  each axis); the logo's comes after the items and darkens what is under it. Our labels (`version_label.rs`) draw their
  own shadow the same way, after the logo's last sprite (`LOGO_SPRITES`), so nothing of the menu's covers them.

## Mouse and keyboard
- **The game reads input only from window messages** (no DirectInput) and identifies keys by **Windows scan code** in
  lParam, so messages must carry real set-1 scan codes and Windows' lParam bits; keys map from Mac keys by position
  (`keys.rs`, checked against the game's key table).
- **Double-clicks** must be synthesised (the class has `CS_DBLCLKS`): Windows' 500 ms / 2 px rule. `TranslateMessage`
  produces `WM_CHAR` for ASCII and Latin-1. The window is the whole screen, so screen and client coordinates coincide.
- **The mouse's point** is the window's point turned into the shown frame's pixels (`window.rs`, by where
  `display::fit_picture` puts a frame of that width). When the shown frame's width changes (F1's switch of the look, a
  wide location in full screen) the mouse's last point is turned again and given to the game: Windows sends a move only
  when the mouse moves, and left at the old frame's point the game's cursor showed off by the frames' difference (in the
  original's look, drawn by the game) until it moved. A point on the black bars beside a 640 frame goes to the picture's
  edge, and the cursor trap (`trap.rs`) puts the Mac's cursor there. Every picture of the original's look (F1's fade,
  the look shown, F2) draws the game's cursor at the mouse's point of a 640 frame (`window::mouse_in_narrow`; without a
  window, the game's point less half the extra width): the fade shows that picture in the wide frame's middle 640 at the
  same scale, and with the game's point, still the wide frame's until the turned point reaches it on a tick, its cursor
  was a ghost half the extra width beside the Mac's, and jumped there for a tick or two where the original's look took
  over.
- **Check:** golden run (`GoldenRun.txt`, `TestRuntime.sh` `golden` group): menu navigation, input messages, picture
  hashes, identical logs.

## New game and the loading thread
- **New game** plays `introkon.asf`, loads the first location behind the loading thread, and shows the port with the
  opening dialogue. `EvictManagedTextures` before each level is accepted. Skipped startup videos look missing, as those
  absent from the GOG release do. Check: `TestRuntime.sh` `newgame` group. Not checked: real-time loading, where the
  animation should show.

## The first battle and run-time generated code
- **The game writes x86 code at run time:** its JPEG loader (`load_jpeg_to_surface`) and its texture upload build a
  pixel-format converter loop on the stack (identical formats use ready-made copy functions).
  `Source/Native/src/generated_code.c` recognises these converters from their bytes and runs them in C; any other call
  into non-game, non-Windows memory is unsupported. Before a converter that narrows 8 bits a channel to RGB 565 runs,
  the Windows layer hands the row's 8-bit colours to the runtime ("Full colour" in `Runtime/Direct3D.md`).
- **Entering a battle** from a location writes `SaveGame\battle.sav`, not a menu slot (`change_location`; "Battle
  replays" in `Runtime/Testing.md`). Repro scripts for the first battle: `NewGameSave.txt`, `Battle.txt`.
- **A game-thread panic exits with code 101** so unattended runs cannot hang in the event loop.

## The bridge and the hooks
- **Layers:** the generated C calls the runtime only through the bridge (`Source/Bridge`): hooks (`rt_replaced`,
  `rt_entered`) and Windows functions (`bridge::windows`: `rt_dispatch_external` decodes the call into a `WinCall`, its
  name, arguments and return, and hands it to the runtime's handler; Windows' structures are declared in
  `bridge::windows::types` and DirectX's in `bridge::windows::directx`, and the APIs' values (messages, keys, flags,
  error codes, GUIDs, interfaces' methods in vtable order) in a module per API (`user32`, `kernel32`, `errors`,
  `registry`, `com`, `directx`, `directshow`, `miles`), and pointer arguments come as typed handles, out values
  (`set_out`), strings and buffers (only this Windows data, `WindowsData`, is made from or turned into a plain address:
  game objects stay the handles the bridge's declarations give); memory the stand-ins hand out themselves, as surfaces'
  pixels, is reached through the same buffers). Game threads start in the bridge too (`run_program`, `run_thread`:
  registers, data block, stack). The bridge keeps the current game thread's `Cpu` (set at every entry from the C; each
  game thread keeps one `Cpu` for its life), so typed code calls the game without passing registers around.
- **Declarations** are plain Rust with the bridge's attributes (`Source/Bridge/macros`, a proc-macro crate the compiler
  runs while building the bridge; it never ends up in the game):
  `#[game_function(address, convention or untyped, sure/guess)]` on a body-less `pub fn`, `#[game_struct]` (a handle
  type with its fields by `#[at(offset)]`, a struct embedded in it by `#[at(offset, inline)]`, value arrays and struct
  arrays with a stride) with `#[vtable]` impls (`#[slot(offset)]` methods), and `Var` constants for globals. The
  attributes check what they can while building: offsets in order and not overlapping, argument counts against the
  convention. The runtime gets `Var`s and handles, never addresses: they have no public address or arithmetic, and the
  trait methods that read memory or turn a handle into a number take a `Token` only the bridge can make (their `Debug`
  output shows the address, for logs). A field not understood yet is still declared, with what is known. Where the
  runtime needs an object's identity (a key that outlives a frame, a log line) it gets a `Place` (`place(handle)`,
  `Var::place`): comparable and hashable, printable in hex, no arithmetic; `is_lasting` tells a heap or static place
  from one on the game's stack. What kind an object is, is asked of the bridge by its class (`WorldObject::is_fighter`,
  `is_actor`, `as_effect`, `as_character`: a vtable or one of its entries), not by vtable numbers in the runtime.
- **Hooks:** a hooked function says so in its declaration (`hook = replace` or `hook = entry`; only then does it get
  `original` and `replace`, or `entry`); the recompiler builds the calls from those declarations and the bridge's build
  script lists them for the startup check (one scanner, `Source/Bridge/declared_hooks.rs`).
  `Source/Runtime/src/hooks.rs` gives each exactly one hook, and the bridge stops the program at startup when they
  disagree (a declared hook without a hook, a hook on an undeclared function, a wrong kind, a function hooked twice).
  The entry log names the function as declared (`entered win_main`), once per function, at its first call (some run
  every tick). Features sharing a function are called in order by its one hook.
- **Typed hooks** get the arguments as the convention passes them and return a `Flow`: `RunOriginal` (the bridge puts
  ecx and edx back first, as game calls inside the hook may change them) or `Done(result)` (eax set unless the function
  returns nothing, a float result pushed on the x87 stack; the return address popped, and the stack arguments too unless
  cdecl). A hook that changes an argument calls `original` with the new value and returns `Done`. `name::original(...)`
  calls the hooked function's own code once, past its hook. An entry hook gets no arguments and nothing is put back
  after it: game code it calls changes ecx and edx before the function's own code reads them (a thiscall's `this`: the
  end-of-turn mode then made a junk pointer the current mode), so a hook that calls game code is a replace hook.
- **Composing hooks:** a feature that wraps another's work (widescreen.rs moving the mouse or the drawing target around
  the panel's code, the item list's or the tooltip's) takes it as a closure, so one typed hook composes them.
- **Game memory the runtime passes:** strings and rectangles the game's functions take are made on the game thread's
  stack for the length of a closure (`with_game_str`, `sprites::with_rect`); the game's fixed text buffers are
  `TextBuffer`s (cut to their size). A field that may hold junk (another kind of object, not set yet) is read with
  `get_checked` (None below 64 KB and from 2 GB on: the game is not large-address-aware, and a word such as -1 followed
  as a pointer would read past the end of guest memory). Float arguments are passed as their bits. A float result comes
  in st0 and is declared `f64`, as the emulator holds it (a double): x87 results are not always exact in `f32`, and an
  `f32` result is refused at build time. Memory the game keeps is allocated with its own allocator and never freed
  (`GameStr::lasting` for a string a menu item keeps, `allocate` on menu fonts, console commands and script arguments);
  the game's file object is made on the stack around a closure (`canvas::with_game_file`). A callback the game calls by
  an address we hand it (the main menu's "continue" button) is a placeholder address in the Windows layer's table
  (`bridge::windows::placeholder`), dispatched by name in `platform::call` like a Windows function. The studies that
  look at memory by its addresses (pixel search, saved globals, the camera pipeline's words, an object's bytes) are
  `bridge::study`'s; the runtime's testing/studies.rs only parses the options and prints. `bridge::caller()` gives a
  typed hook's return address as a `Caller`, for traces and to compare with the call sites the bridge declares
  (`characters::BODY_DRAW`, `software::SPAN_PATCH_SLIP`, `models::is_mesh_part_draw`); a register a game function leaves
  for its callees is read by a bridge function named for what it holds (`characters::body_owner`). The generated C's
  calls into our code other than hooks are the bridge's too (`rt_shadow_texels`, which hands each row to the handler the
  runtime registers with `shadows::set_shadow_texels`).
- **Exceptions:** a game exception may `longjmp` over a hook that calls game code (`Tools/Recompiler/Design.md`, section
  15), so such hooks keep no `Drop` values or lock guards across those calls: what must outlive the call waits in a
  static slot (`enemy_moves.rs`, `item_reuse.rs`, `attack_preview.rs`, the widescreen panel's layer) or a fixed array
  (`chest_take.rs`, `unit_cards.rs`), and the `script_preprocess_file` hooks drop the file's path before calling the
  game, whose errors there `object_load` catches and goes on.
- **The check** (`--log-exceptions`, off by default: it costs a little on every hook and game call): the bridge notes
  every replace hook it runs and every call the runtime makes into game code, with the guest stack pointer at its entry.
  `rt_continue` tells it before it jumps (`rt_continuing`); when the jump leaves any of them, it logs
  `gorky17: exception: continuing in f_… at … jumps over the runtime's hook on … > call of …`, forgets them and puts
  `caller()` back to the outermost one's caller. It sees calls through vtables and function pointers, which a static
  call graph doesn't (most of the game's resuming try blocks call that way), but only the exceptions a run throws. The
  bridge test `continuations_drop_the_waits_they_jump_over` checks the bookkeeping.
- **Checks:** the startup check above; the bridge's unit tests (smoke: each convention's arguments, result and stack on
  a stand-in for guest memory and the generated code; buffers cut at 4 GB) and its declaration attributes' (what they
  refuse to build); `CheckBoundary.sh` (smoke) for every runtime module (no game addresses, offsets, registers or guest
  memory; `unsafe` allowed only on the platform modules, in main.rs, each with its reason), whose list of host-only
  modules may only shrink; `CheckFunctionNames.py` (smoke) for the game function declarations (format, real entries,
  unique names and addresses, address order in each module) and their counts as `RunReports.sh` expects them; the
  `build` group checks that the generated code calls our code at exactly the declared hooks (read by FunctionNames.py,
  apart from the build's own scanner).
