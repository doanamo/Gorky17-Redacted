# The runtime

Hard facts about running the recompiled game on macOS that the code doesn't show: what the original game does and relies on, platform constraints, why an approach was chosen, known limits, and how to check each part. How our code does it: read the module named in each section. What the player gets and each feature's off switch: `FEATURES.md`. Costs: `PERFORMANCE.md`. The recompiler: `RECOMPILER.md`.


## How the runtime works

### Guest memory and the null guard
- **Layout:** the whole 4 GB guest space is one reservation (`bridge::windows::memory` has the map); the first 64 KB is inaccessible, as on Windows. One host page more is mapped past 4 GB, so a 16- or 32-bit access at the last addresses stays inside the mapping (the generated C and the bridge do no bounds checks), and the bridge cuts a Windows buffer at 4 GB, so a game-supplied pointer and length can never reach past it.
- **Null guard:** macOS reports a protected-page access as SIGBUS, not SIGSEGV. A guest fault prints one line naming read/write and the recompiled function, exit code 2; a fault outside guest memory crashes normally (139). Written in C because it needs the arm64 `ucontext_t`. Check: `test_memory_guard.c` in `TestRuntime.sh`.
- **Limits:** no register dump, no guest instruction address; only the game thread has an alternate signal stack, so a native stack overflow on the loading thread is not reported.

### The second thread and how threads run
- **The game's threading:** one extra thread, the loading animation, drawn straight onto the primary surface every 20 ms between scene changes and before combat. The game uses no locks: its C runtime is the single-threaded one and the threads talk through plain flag bytes. Thread handles are never closed.
- **Original-game hang:** the main thread's "wait until the thread is not mid-frame" loop was compiled into an endless loop when it finds the flag set; on Windows the game occasionally froze there. Unverified whether the port's thread switches can reach it.
- **One thread runs at a time** (`threads.rs`); the turn changes only inside Windows calls (`Sleep`, or any call once the 20 ms slice is used up). Why: no locks are needed in the runtime, and deterministic runs switch at the same calls every time.
- **Deterministic runs:** file reads take no virtual time, so the loading animation hardly shows. Real-time behaviour is unchecked.

### The heap
- **Only the statically linked C runtime calls the Windows heap and VirtualAlloc functions**; the game uses `malloc`/`new`. Small blocks come from the C runtime's own manager on VirtualAlloc regions, large ones from `HeapAlloc`.
- **Bookkeeping lives outside guest memory** so game overruns can't corrupt the allocator; overruns past a block are detected on free/resize and warned about. Windows semantics (zeroing only on request, in-place growth, unknown-block free fails) are kept. Check: unit tests in `heap.rs`.

### VirtualAlloc regions and file views
- **The C runtime relies on Windows' promise that newly committed pages are zero**; it decommits and releases 32 KB groups as blocks free up. Regions use Windows' 64 KB granularity.
- **Uncommitted memory is kept zero** at decommit time, and whole 16 KB macOS pages are remapped so their RAM goes back to macOS.
- **Limit:** commit state isn't tracked, so touching reserved-but-uncommitted memory works where Windows would fault (macOS pages are 16 KB, Windows commits 4 KB). File-view release is tested only via the region tests.

### The registry
- **The game uses one key, `Software\Metropolis\G17`**, under both hives. `HKLM` `src` (written by the installer) is the install folder; empty or missing → "Game not installed!", and videos are read from `src` + `avi\`. `dst` is never read. `HKCU` holds the options and `rmode`, the chosen graphics device.
- **Stored in `Saves/Registry.reg`** (REGEDIT4, hand-editable), seeded with what GOG's installer writes (`src` = `dst` = `C:\GORKY17`); written only when the game closes a changed key.
- **Port settings** (window size/position, full screen) live in a `Mac` subkey the game never reads; the window thread and game thread share one locked registry so neither loses values. Check: unit tests in `registry.rs`.

### Files in `Saves/`
- **Writers:** the C runtime (saves under `SaveGame\`, newest found by last-write time) and one developer tool in the game that rebuilds the data packs (command-line switch only).
- **`Game/` is never changed:** reads try `Saves/` then `Game/`; writes always land in `Saves/`, creating missing folders (the game never creates `SaveGame`), and an original opened for modification is copied first. Windows creation-mode semantics are kept. Check: unit tests in `files.rs`.
- **Limits:** writable file mappings are refused (the game's mapper can ask for one); a deleted original can't disappear (only matters for the developer tool); files in `Saves/` carry real Mac times even in deterministic runs.

### The deterministic clock
- **All time the game sees comes through Windows calls** (no `rdtsc`): mainly the performance counter (read as seconds); `GetSystemTimeAsFileTime` only for the C runtime's `clock()`, `GetLocalTime` only for debug-log stamps.
- **Deterministic mode:** virtual time from 2000-01-01 that advances a fixed step at each read and by `n` at `Sleep(n)`, so time depends only on what the game did. Consequence: animation speed is not real; the mode is for comparing runs. Check: two deterministic traced runs give identical logs (`TestRuntime.sh`).
- **The port's own timing reads the clock without moving it** (`Clock::now`), never through the game's readings (`ticks`, `counter`): each of those is a read that moves virtual time on, so a feature timing itself that way (one read per drawn frame) shifts everything the game does after it and changes deterministic runs' pictures. Only the Windows stand-ins (`platform/`) make such reads; check: `git grep -n 'clock\.\(ticks\|counter\)' Source/Runtime/src/game` prints nothing.

### The window (winit)
- **The game creates one borderless, screen-sized window** whose class has `CS_DBLCLKS`. It ignores messages until DirectDraw is set up, never waits for messages except in `WaitMessage` while inactive, and closes on unhandled `WM_CLOSE`. The port's `WaitMessage` sleeps until the window posts an event (no polling) and returns once one becomes a message or the quit state is set.
- **winit owns the main thread** (macOS requires window work there); the game runs on its own thread and the two only exchange requests and events — the game never runs inside a winit callback. Sent messages (`WM_CREATE`, `WM_SHOWWINDOW`, `WM_SIZE`) call the window procedure directly; focus is posted, and the close button sets the game's quit state (`QUIT`) instead of posting `WM_CLOSE`.
- **The game sees a 640×480 screen**, the display mode it sets.
- **Focus:** a run started from a terminal may not get focus; the game then pauses in `WaitMessage` until clicked. Deterministic and background runs ignore Mac focus and post one activation.
- **`GetProcAddress` finds nothing outside the exe's imports**, so the game falls back to its imported `DirectDrawEnumerateA`. The English GOG release names its window "Odium"; the port titles it "Gorky17". Check: `TestRuntime.sh` `start` group.

### How the game picks its graphics device
- **The game always shows a driver dialog** listing each Direct3D device × 640×480 mode; the registry `rmode` only preselects, Cancel quits. It adds a "Software Renderer" entry (a copy of a windowed software entry) first; without a 640×480 mode it stops with "brak trybu graficznego 640x480".
- **After OK it saves `rmode` with full screen set**, then sets up the device; the Software Renderer flag is "chosen entry is the Software Renderer entry".
- **The port runs the dialog invisibly** (`dialog.rs`): it drives the game's dialog procedure and picks the first non-software device (Metal) or, on request, the Software Renderer. Check: `TestRuntime.sh` checks the saved `rmode`.

### The device list and DirectDraw's COM objects
- **The game keeps a device only if** it isn't Direct3D's Null device, the driver renders the mode's bit depth, and (for "can draw in a window") the driver has `DDCAPS2_CANRENDERWINDOWED` and the desktop's depth.
- **COM objects** are vtables of named placeholder addresses, so traces name every method call and a missing method stops the run with its name. `IDirectDraw`/`IDirectDraw4`/`IDirect3D3` are one object, as on Windows.
- **We report** one primary driver with stretching blits (the game's hardware zoom), a hardware device "Direct3D HAL" (unless software) plus "RGB Emulation", which the game turns into its Software Renderer, and a single mode: 640×480, 16-bit RGB 565, 60 Hz, also the desktop's.

### COM, full screen and the message loop
- **COM:** the game uses only `CoInitialize`, `CoUninitialize` and `CoCreateInstance` (the DirectShow video player).
- **While applying the device the game drains its message queue**; in deterministic runs that is where the posted activation is delivered. The Mac window's size and full screen are independent of the game's full-screen switch.

### The renderer's setup
- **The game always sets up Direct3D, also for the Software Renderer**; only triangle drawing differs. It retries with another device if setup fails.
- **It always takes the full-screen path** (exclusive level, 640×480×16, primary with one back buffer, 16-bit Z-buffer). The exclusive level and `SetDisplayMode` are accepted without effect; the Mac's screen mode never changes. `TestCooperativeLevel` (each frame) always succeeds.
- **Surfaces are 16-bit pictures in guest memory**, because the game locks and writes them directly. With the Software Renderer, device and viewport only record state.

### The first frames
- **The original clears through Direct3D's `Clear2` during setup even for the Software Renderer**, because it clears before setting the Software Renderer flag; `Clear2` must work in both modes.
- **`Flip` swaps the memory of the two surface objects**, as Windows does; the game always passes `DDFLIP_WAIT`. Pacing: "Frames paced by the display link".
- **Gamma control is not offered**; the game goes on without brightness control. Frames are black until the first video.

### Frames through Metal (software picture)
- **Frames are uploaded as `B5G6R5Unorm`**, Metal's native RGB 565, so no CPU conversion; only the latest pending frame is shown.
- **The game also draws straight onto the screen without `Flip`** (videos, the loading thread), so unlocking the primary also presents; identical pictures are dropped.
- **The shader is compiled from source at runtime** by macOS's Metal compiler, so building needs no Xcode tools. Check: an off-screen unit test draws a test picture and checks colours and orientation (`display.rs`).

### The main menu
- **The menu is screen 3 of the game's screen switch**; every drawing helper branches between Direct3D and the game's own span code, but texture-wrap and specular render states are set through Direct3D regardless, so render states must be kept even for the Software Renderer.
- **The 1-pixel black border is the game's own**, and the menu has no background video.

### Mouse and keyboard
- **The game reads input only from window messages** (no DirectInput) and identifies keys by **Windows scan code** in lParam, so messages must carry real set-1 scan codes and Windows' lParam bits; keys map from Mac keys by position (`keys.rs`, checked against the game's key table).
- **Double-clicks** must be synthesised (the class has `CS_DBLCLKS`): Windows' 500 ms / 2 px rule. `TranslateMessage` produces `WM_CHAR` for ASCII and Latin-1. The window is the whole screen, so screen and client coordinates coincide.
- **Check:** golden run (`GoldenRun.txt`, `TestRuntime.sh` `golden` group): menu navigation, input messages, picture hashes, identical logs.

### New game and the loading thread
- **New game** plays `introkon.asf`, loads the first location behind the loading thread, and shows the port with the opening dialogue. `EvictManagedTextures` before each level is accepted. Skipped startup videos look missing, as those absent from the GOG release do. Check: `TestRuntime.sh` `newgame` group. Not checked: real-time loading, where the animation should show.

### Tests independent of the game's language
- **`Game/` may hold the English or Polish release**; speech lengths differ, so `newgame` and `cursor` checks test behaviour within limits, not exact counts or lengths.
- **`TestRuntime.sh` sets `LC_COLLATE=C`**: in some locales `sort -u` ignores `::` and merges method names.

## Frame pacing, power and the fps overlay
Costs: `PERFORMANCE.md`.

### Flip and the screen's refresh
- **The game flips with wait-for-refresh every frame**: on Windows it draws at most one frame per refresh, and its menu animations assume that pace. We report a 60 Hz mode.
- **Videos** draw without `Flip` and keep their own stream clock.

### Frames paced by the display link
- **`vsync.rs`:** `CADisplayLink` from the view needs macOS 14; it follows the window across displays. Without refreshes for 50 ms we fall back to a 60 Hz timer so the game never hangs on the display.
- **Run loop mode:** add the link with Foundation's `NSRunLoopCommonModes` object; a `"kCFRunLoopCommonModes"` string is a separate mode that never runs (no refreshes).

### Low Power Mode
- **Caps at 30 fps** and drops to no multisampling plus the sharp filter. Standard mode caps at 60 fps on battery and 120 fps on AC power (IOKit power source, looked at about once a second).
- **Not checked:** toggling the Mac's own setting while playing.

### Painting only what changed
- **Why:** the game redraws its whole background on the CPU every frame, and guest memory holds colours with the mark bit flipped, so nearly every pixel looks changed.
- **MetalFX differs slightly** from a full repaint (its output depends a little on the whole picture); the sharp filter is identical. `ComparePaint.sh`.
- **Battles** repaint about half the screen (GPU-blended grid tiles).

### The window's own command queue
- **Why:** on one shared queue the present waits for the display and the game's next shrink queues behind it. `ProfileBridge.sh`.

### Filters and multisampling
- **MetalFX** only for the location background and the main menu; everything else is sharp. `CompareFilters.sh`.
- **Known gap:** the in-game Escape menu is the same screen as the main menu, so it keeps MetalFX.
- **MSAA:** 8x hardly differs from 4x. `CompareMsaa.sh`.

### Background: 10 frames a second and the sound fade
- **Visibility is winit's `Occluded`** (minimised, hidden, covered), not focus. A hidden window is told inactive, so the game waits in `WaitMessage` and pauses; visible but unfocused draws 10 fps while logic stays at 30 ticks.
- **Sound** fades to silence but voices keep playing, so music resumes where it was.
- **Not checked on screen.**

### Menus at 60 frames a second
- **Menus are game screen 3** (main and Escape; 0 is start-up). Only the rate is capped. **Not checked:** the link's rate on a visible window.

### The fps overlay
- **The game has its own counter:** tuning variable `fps` prints a line in locations only (`DATAMINE.md`, "The developer console"; `FpsGame.txt`). Console commands are tried before variables, so our `fps` command hides it; `fps game` toggles the game's.
- **GPU time is time, not load:** at a low GPU clock the same work takes longer.
- **Why repeats aren't re-presented:** in deterministic runs the video player hands over the same picture ~3000 times a second (real time waits for the next picture, "DirectShow multimedia streams"); presenting each starved the window thread of the video-skip keys.
- **Known gap:** `level 03_museum` typed in the main menu does not leave it.

## The picture: Direct3D on Metal

The game's Direct3D 6 drawing runs on Metal (`render/renderer.rs`) at the window's resolution; this is the default, the Software Renderer the alternative. Tests and repro scripts use the Software Renderer except the `direct3d` group.

### What the game draws through Direct3D
- **Pretransformed vertices only:** the game transforms and lights everything itself; Direct3D only rasterizes, so scaling the picture means scaling screen x and y.
- **Little of the API is used:** indexed triangle lists (characters), 4-vertex fans (effects, the menu's flare), line lists; D3D5-style render states only. No vertex buffers, texture stages, transforms or lights.
- **Textures** are 8×8 to 256×256 (plus a 1024×1024 shadow), mostly RGB565, a few ARGB 4444 (3D fonts, blood). The game makes no mipmaps and uses no colour key: RGB565 transparency comes from blend modes where black adds nothing or white changes nothing.
- **Mixed CPU and GPU drawing:** background, panel, portraits, text and cursor are drawn by the game's own code into the same back buffer and Z-buffer, through several `Lock`s a frame, before and after the 3D scene. Only characters and effects are 3D.
- **The driver dialog** picks the first device that isn't "Software Renderer", so the hardware device is reported first.

### Twins, Locks and Flips
- **Why twins:** the game reads and writes 640×480 16-bit surfaces on the CPU, so each GPU target has a high-resolution twin; a `Lock` after GPU drawing must shrink the twin into guest memory (the only CPU waits), and an `Unlock` paints back only the pixels the game changed.
- **Colour marking:** shrunk colours have their low bits flipped so a game write of the same colour still counts as a change; the game reads colours at most one step off. Without it, old frames survived under redrawn pixels.
- **Depth:** guest memory holds only one 16-bit depth per game pixel; pixels whose twin depths differ are repainted on every Z-buffer write, or the battle grid's tiles z-fight.
- **Ordering:** both threads share one Metal device and queue, so the GPU runs work in submission order without fences.
- **Tracing** needs the real picture in memory, so it reads back at every flip. Costs: `PERFORMANCE.md`, "How a frame's Locks work".

### Resolution and multisampling
- **Twins follow the window** (640×480 up to 8×, lowered by the render scale), are remade on resize, and are shown 1:1; MSAA defaults to 4×. The game interrupts its scene several times a frame, so the multisampled targets persist between passes and resolve at each pass's end.

### How triangles are drawn
- **Pixel centres:** Direct3D 6 has them at whole coordinates, Metal at .5: every vertex moves half a pixel.
- **Depth** is rounded to 16 bits as the original Z-buffer stored it, and clamped rather than clipped.
- **Perspective-correct** by default; the original turns perspective correction off.
- **Main menu brightness:** art multiplied onto a grey clear (DESTCOLOR, ZERO). Metal follows Direct3D's definition; the Software Renderer comes out about 1.7× brighter, so the Metal menu is darker. Not checked against Windows.
- **Translucency** is smooth where the Software Renderer dithers.

### Characters behind scenery: the Z-buffer calibration
- **How the game hides characters:** per pixel, not with layers: every frame it writes each background pixel's depth from the location's depth picture, then draws characters with LESSEQUAL. A GPU background would have to carry that depth picture.
- **Calibration:** while a location loads, the game draws 256×256 one-pixel triangles at known depths and reads the Z-buffer back into a depth → Z table; if the table is uniform after 10 tries it quits with "DirectX initialization failure". At most window sizes the shrink missed these tiny triangles and characters showed in front of walls, so `depth_calibration.rs` answers that Lock with an exact CPU rasterization under Direct3D 6's rules.
- **Repro:** `ReproSave.sh`; quick save slot 31 (Cole by a wall and lamp post).

### The game's own pixels: filters
- **No hidden detail:** a location's scenery is a single 640×480 picture (no high-resolution backgrounds in the data), reaching the screen 1:1; drawing it ourselves could smooth scrolling but adds no detail.
- **MetalFX spatial** (macOS 13+, FSR-1-like) is the default upscaler of the game's pixels, called through the Objective-C runtime; sharp bilinear if unavailable. The temporal scaler and frame interpolation need motion vectors and depth: useless for a 2D picture.
- Compare: `CompareFilters.sh`.

### Textures through MetalFX
- **Measured:** characters' skins land near one texel per screen pixel at 3.5×; the logo, fonts, flare glow and some objects are stretched far more. Study: `StudyTextures.sh`.
- **Upscaled only once stable** for a couple of flips; textures rewritten every frame (the shadow) never are. Mipmaps are generated because the game has none and shrunk textures shimmer.
- **MetalFX outputs no alpha** (alpha 1) and keeps pure black black, so blend-based transparency survives, but alpha textures take alpha from the original texture. Repro: `BattleTurnText.txt`; `CompareTextures.sh`.

### Picture edges
- **Edge slivers:** Direct3D 6 covers an edge pixel whole or not at all, by its centre; finer sampling sees the uncovered part. The main menu's meshes end at 0.64/639.36 and 0.48/479.52 (a light line along the edges) and the location fade misses the top row and left column. Vertices within a pixel of the picture's edge are therefore snapped just past it, inside interpolated from the triangle's plane.
- **Columns past a 640 frame** in a wide surface are ignored: the game writes into columns 640–643 itself (the flare), which lit the last column. Repro: `ReproWidescreen.sh` with `WideEscapeMenu.txt`.
- **The main menu's black frame** is not drawn by either renderer (`TODO.md`, original bugs 4). On the Software Renderer the bottom and right lines stay black only because the mesh leaves them uncovered. A location's dark bottom row is the panel's own edge.
- Studies: `MenuEdge.txt`, `EdgeProfile.py`.

### Locks that skip the read-back
- **Measured** (`StudyLockReads.sh`: fill memory with two colours, compare): at every Z-buffer Lock the game writes all depths; colour Locks only write, except the carried item's soft shadow (`sprite_shadow_draw` `f_0041bdb0`, seen in the battle item list run), which darkens the pixels under the item to ½, ⅝ or ¾ per channel by reading them.
- **So** Z-buffer Locks and the location's interface pass don't read back, and the interface pass paints over the twin. Inside the rectangles `sprite_shadow_draw` was called for in that Lock (hooked: its frame moved 3 rows down, the only pixels it writes), a written pixel that is exactly such a darkening of what memory held is painted as black with alpha over the twin, darkening the GPU's picture (`shadow_alpha`), and left out of the interface layer. Painted as a colour, it showed the background without the 3D and the GPU's shadows: bright pixels under the item over characters and in dark places. Tested everywhere, any interface colour that happened to equal such a darkening of memory's background (often dark over dark) let the GPU's picture through: specks in the level-up screen over fire. A colour drawn over the shadow's rectangle that happens to equal one is still taken as shadow. Check: carry an item over the party and compare the strip under it with `--original-interface-lock` (`CompareBmp.py`); the level-up screen over a bright 3D background shows no specks.
- **Skipped Locks** (`empty_locks.rs`): the main menu's Lock when no visible item draws anything, the console's when it is closed, and the 1-pixel black border (original bug). A skipped Lock returns failure and the game skips that drawing, so the main menu frame is pure GPU work. Repro: `CompareMenuLocks.sh`.

### Render scale and the interface layer
- **Render scale** (`render/scale.rs`): the twins (MetalFX, shadows, 3D) can be smaller than the window and are upscaled at the end. Costs: `PERFORMANCE.md`, "Render scale".
- **Interface layer:** pixels the game writes in the interface pass are also drawn at output size, so text stays sharp under a render scale; any later write into the twin that frame falls back to the twin's copy to keep order. Unverified: a fade between locations. Compare: `CompareWideInterfaceLock.sh`.
- **Layer textures are never rewritten while a recorded frame may still read them** (`display.rs`, `LayerTextures`): the window's command buffer for a Direct3D frame waits on the game's queue and can run after the next frame's layers are uploaded. With one texture that frame showed the next frame's interface over its own picture, which held the interface where it was a frame before: a carried item and its text left a faint trail at fast mouse moves, in full screen only. `--save-screens` composes each frame on the spot and never showed it; check on screen.

### Sharp edges for the 3D text
- **Scope:** only the 3D battle text (`3d_msg`: a 256×256 ARGB 4444 texture, white letters ~25 texels tall in a grey outline, shape in alpha). Pixel fonts stay pixelated; `3d_menu` has no alpha and is left to MetalFX.
- **Method** (`text_edges.rs`): signed distance fields for fill and outline, drawn one screen pixel sharp at any size; letters read bolder than the original's blurred ones. The game's texture is black outside its letters, and the status labels over characters (`character_status_draw`) draw additively (ONE, ONE), which ignores alpha; for a blend whose source factor is not the source's alpha the shader premultiplies the colour by the coverage, or each letter's square showed as a box (checked by setting a character's stunned flag +0x248f4 before its draw; no console command sets a status). Fields are built ahead on worker threads (`PERFORMANCE.md`, "Hitches"). Repro: `BattleTurnText.txt`.

### The game's other per-frame work on this path
- **Shadow fill skipped:** with shadow maps nothing reads the game's CPU shadow buffer, so filling it is skipped; its settings are still made.
- Profiling: `ProfileRender.sh`, `ProfileBridge.sh`, `ProfileMenu.sh`.

### Software Renderer: the wrong span patch
- **Original-game bug 2** (`TODO.md`): in the span drawer (`f_0043ca40`), the multi-level-texture branch for lit, textured, translucent triangles with depth test and write both off calls the wrong patcher (`f_0043d880` instead of `f_0043d8d0`) on the shared span routine. On Windows this corrupts that code for good; here the copied-code check would stop the program. `span_patch.rs` redirects only that call.
- **Never seen reached**, in any test run; which draws trigger it is unknown. Check: `TestCopiedCode.sh`.

## Drawing between ticks

The game decides everything in ticks (30 a second) and draws on every refresh in between, given the elapsed fraction of a tick. The port sets the game's values to the blend at that fraction for the drawing only and restores the tick's values afterwards, so the game's decisions see the original's state. The picture is up to one tick behind, as the game's own pose blending already is. Player view and switches: `FEATURES.md`.

### The tick and draw loop

- **Ticks:** input reaches the game only on a tick; UI logic runs at 30 Hz too. Drawing runs at the display rate.
- **The fraction** (`main_loop`): ticks fall on a fixed grid from the tick timer's start (tick n due n / 30 s after it, run at the loop's first look after that), and just before drawing the game takes ((clock − zero) × 30) mod 1. A drawing starts a varying time after the refresh `Flip` waited for (the game thread's wake-up, the window's messages, on some frames a whole tick), but the display shows frames at even intervals, so blended at the drawing's time a steady move draws uneven steps (an edge scroll of 23 pixels a tick: 9.9 to 13.2 a frame for an even 11.5). The port computes the fraction the game's way from the refresh's time instead (`frame_time.rs`: the display link's `timestamp`, or the timer's refresh), 0 when the last tick fell between the refresh and the drawing, the game's own for a frame more than a tick late and in deterministic runs; the game's value is put back after the drawing. `--fraction-at-draw` keeps the game's.
- **The game's blending:** only model poses are blended by the fraction (between keyframes, and into the next animation). The hold at the end of an animation change is the original's (`TODO.md`).
- **Deterministic runs:** the location takes two refreshes per frame, because the virtual clock moves on every timer read.
- **Debug turbo:** key 8 gives one tick per drawn frame, key 7 restores 30.
- **Entry point:** `ui_mouse.rs` hooks the game's draw step and calls `frame_time.rs`, then `camera.rs`, which runs the rest on the location screen.

### The mouse between ticks

- **Original:** the game's mouse position updates only on a tick, so dragged items, tooltips and highlights lag the Mac cursor in 33 ms steps.
- **Port:** the drawing uses the newest queued position (the one the next tick would set anyway); hit-testing and clicks still wait for the tick.
- **Repro:** `Source/Verify/Inputs/InventoryDrag.txt`: with the original behaviour each drag picture repeats twice; blended, every one differs.

### The camera

- **Original:** the camera position is whole map pixels and moves only on ticks; every mover truncates before `camera_move_to`: a DOLLY's straight line (`zoom_step`: start × (1 − p) + goal × p, p growing by 1 / (0.3 × time) a tick, the script's time in hundredths of a second), a glide's quarter sine over 15 ticks (`camera_glide_update`), the follow of the party (`camera_centre_party`, also in cutscenes) or of a unit, edge scrolling. The 3D projection and 2D world drawing are rebuilt from it on every draw, so at 60 Hz the scenery stands still every other frame, then jumps by uneven whole pixels, and a slow pan goes 1, 1, 0, 1 pixels a tick.
- **Port:** each tick's position between pixels: exact for a DOLLY (from its state) and a glide (its tick, hooked), checked against the truncated camera; otherwise a tracker (a position and a speed toward the middle of the tick's pixel, never leaving it, since the mover's meant position lies there); at the map's edge and once stopped, the whole pixel. Blended between the last two ticks along a cubic curve whose speed at each tick is the step that led there (limited so it never overshoots: a steady move stays straight, a start eases in), so a slowing move's speed changes smoothly instead of once a tick; big moves, map changes and a camera or zoom changed without a tick are cuts, and several ticks at once (a slow frame) show the last one as it is, the tracker carrying on at its speed. Shake applies on top.
- **Drawn between pixels** (Direct3D only): the game draws at the whole pixel below and the renderer moves the world by the rest times the zoom: the paints into the render target and its depths, the zoom's stretch (its source rectangle) and every 3D vertex, from the drawing's start to the location's interface pass. Pinned turn texts stay; the shadow pass maps pixels back without the shift; uncovered edge pixels repeat the picture's edge; a changed shift repaints every pixel. The Software Renderer, `--original-locks` (the renderer can't tell its interface pass) and `--whole-pixel-camera` round to whole pixels.
- **Limits:** the tracker aims at the middle of the tick's pixel, so a move of whole pixels a tick (edge scrolling) is drawn up to half a pixel ahead and settles back over a few ticks once it stops (a slow move up to about a second); a stopped camera within 1/64 pixel of its pixel is put on it, as any shift repaints the whole picture. The interface pass's world-anchored sprites (the selection brackets) stay on the whole pixel, up to a pixel off while the camera moves. A screen-anchored 3D draw other than a turn text would move with the world (none seen). The deterministic Metal pictures depend by a few faint pixels on where earlier frames drew the camera.
- **Checking:** `--log-camera` prints each drawing's position between pixels, where the tick's came from (`dolly`, `glide`, `tracked`) and the refresh's time; the step from frame to frame over the refreshes' times should stay even. Real-time runs: the Trabant battle (`--level 01__port_trabant`) with the mouse held at each screen edge (edge scrolling, 23 pixels a tick), the new game's opening (the pontoon's arrival, party follow) and the arrival cutscene's DOLLYs (click through its dialogue); `--save-screens` with `--screens-every 1` frames move by the logged amounts. Deterministic test runs don't exercise the blending.

### Characters between ticks

- **Original:** characters (battles included) and ground items move only on ticks (about 5 units a tick walking; units ≈ map pixels); poses are blended, positions and facing are not.
- **Port:** position and angle (shorter way round) are blended; a big move or turn in one tick is a placement. After slow frames (2–8 ticks) the move is spread over the gap; this is covered by a unit test only, and camera and effects still restart their tracks after a gap.

### The selection brackets

- **Original:** the four corner brackets around the active hero are sprites at the hero's screen rectangle, which the game works out only on a tick (`character_screen_rect`, vtable +0x5c, called per object by the location's tick) from the tick's position and camera. The brackets and the hero both moved on ticks, so they matched.
- **Problem with blending:** with the characters and the camera drawn between ticks, the rectangle runs up to a tick ahead of the drawn hero (a few pixels walking) and jumps 30 times a second.
- **Port:** the brackets' draw is hooked; inside a blended drawing it calls the game's rectangle function again for the hero, so it projects what this drawing shows, draws the brackets there, then puts back the tick's rectangle and nearest depth (+0x325c, also written by the function). The function restores the attachments' offset points itself.
- **Checking:** `--log-camera` prints a `brackets:` line per drawing with the tick's rectangle and the one drawn; walking in `Source/Verify/Inputs/Battle.txt` (frames 210–330) shows them apart by up to about 10 pixels. Not checked on screen (`TODO.md`).

### Projectiles and effects between ticks

- **Original:** effects draw in a late pass, each class with its own draw and layout (`Tools/Analysis/Scripts/ObjectClasses.py`). All projectiles share one base class and move on ticks.
- **Two kinds of draws:** many effects pass a pointer to a persistent point to three shared draw functions; these are hooked and heap points blended by address (stack and globals aren't persistent). Others compute their point on the stack; these are blended per class in the object before drawing.
- **Tick-locked by design:** frames chosen by a counter or the tick count (explosions, fire), the burning-ground grid, lightning's random bolts, integer-counter growth, the enemies' growing beam (new jittered point each tick).
- **Battle messages** (damage numbers, `message_update`/`message_draw`): stage 1 fades in (+0x308 is the alpha), stage 2 flashes opaque (+0x308 is a colour mix falling from 1 to 0, and the draw skips it at 0), stage 3 holds at alpha 1 and rises, stage 4 fades out. The value changes meaning with the stage, so it is blended only between ticks of one stage: across 2→3 the blend of the flash's last ~0 with the hold's 1 drew the text nearly transparent for a tick.
- **Repro setup:** ammo must be made as an item, not with `Weapon_New` (that ends the game). The first battle has no enemy projectiles (melee only).
- **Checking:** `TestRuntime.sh rocket`; `Source/Verify/Measure/SurveyWeapon.sh`.
- **Not checked** (`TODO.md`): enemy attack effects on screen; which enemy uses which attack kind is unread.

### The facing arrows

- **Original:** the arrows' pulse phase advances one radian per **drawn frame**, so it speeds up with the frame rate (about 4.8 pulses/s at 30 fps, 9.5 at 60). Arrows show in step mode, entered by clicking the hero's tile.
- **Port:** phase is driven by ticks plus fraction: the original speed at 30 fps, smooth at any rate.
- **Game texture:** 32×32 ARGB4444, binary alpha, a symmetrical arrow with a dark brown drop shadow on the right and bottom only. The game samples with wrap addressing, so our replacement (`render/textures/arrow.rs`, generated) keeps its edge texels clear.
- **Smooth models:** an arrow's quad must never be taken for a pending character part; the general leak of a noted part is a bug in `TODO.md`.
- **Repros:** `Source/Verify/Inputs/TrabantFacing.txt` (frame 1330); `Source/Verify/Inputs/BattleFacing.txt` via `ReproBattle.sh` (frame 1170).

### The screen shake

- **Sources:** the scriptlet `EARTHQUAKE(n)` (tunnel blast, and probably Sullivan's rocket at the hotel doors) and the Squeaker's attack.
- **Original:** counts down once per **drawn frame** with a fresh `rand()` offset (right and down only) each frame, disabling map clamping while drawing. `EARTHQUAKE(50)` lasts 1.7 s at 30 fps but 0.42 s at 120; fades between locations also step it.
- **Port:** counts down per tick, offsets from a hash of the tick (no `rand()` call, so the game's random sequence doesn't depend on frame rate), blended between ticks.
- **Repro:** `Source/Verify/Inputs/BattleSqueaker.txt` with level `04__city_hotelentrance`: five attacks, each counting 30 down one tick at a time.
- **Not checked:** the two `EARTHQUAKE` cutscenes (no save near them).

### The side popups and the level-up slide

- **Original:** the weapon skills and stats popups (the stats one is also the level-up screen) slide in x once per tick: each tick moves a sixth of the whole-pixel distance to the state's target (an int table per state) and snaps onto it under 4 pixels, after a long slowing tail. Reaching the target in the closing state (weapon skills 0, stats 9) closes the popup. The stats popup slides only with +0x18 set and not while its +0x50 counter runs. The draws read the float x every frame, so at 60–120 fps a place also repeats two to four times. The weapon skills update places its weapon list in whole pixels, 117 off the popup.
- **Openings** set x to the start (-150 for weapon skills, 700 for stats) and the open state (1, 10).
- **Port** (`popup_slide.rs`): every slide runs 22 updates (0.73 s of game time, the original weapon skills opening with its snap) on `cubic-bezier(0.2, 0, 0, 1)`: a gentle start over about two ticks, then most of the way in the first third and a long slowing tail like the original's, stopping on the target without a snap. A new target, or x moved by the game, starts a new slide from x. Each update the game's own slide is made to land on the curve's whole pixel (x there and the open state's target there for that update, so a closing popup doesn't close early; both put back afterwards), so the list and the mouse tests follow the curve. Drawings put x on the curve at the updates plus the fraction of a tick, the list with it. The widescreen level-up shift is computed from that x.
- **Known limit:** a state change made by the update itself (the level-up's Accept starts closing) is kept; any other state the game sets to the open one during an update would be put back.
- **Checking:** `--log-camera` prints a `popup:` line per drawing during a slide; `ReproWidescreen.sh 1 1000 854 --level-up 600` with `INPUT=Source/Verify/Inputs/WideLevelUp.txt` logs the level-up's drawn x (`level-up popup x … drawn at`). `--original-popup-slide` gives the original.
- **Not checked on screen.**

### The zoom

- **Original:** one zoom factor (1.0–2.0) steps once per tick toward a target, set by the battle camera (e.g. Lucky's critical hits), the scriptlet `ZOOM` and debug keys. The `combat_zoom_*` and `zoom_disable` config names are registered but never read.
- **Two paths:** if the driver reports stretch-blit (and "Disable hardware zoom" is off), the game draws the background unscaled into an offscreen surface and stretch-`Blt`s the visible rectangle; otherwise it stretches on the CPU, nearest neighbour. Depths are always stretched on the CPU.
- **Port:** reports stretch-blit on the Direct3D path and supports only the game's one `Blt` form, drawn on the GPU. The game truncates the visible rectangle to whole pixels; we use the exact one the 3D projection uses so the background sits under the characters. The factor is blended between ticks.
- **Checking:** `Source/Verify/Repro/ReproZoom.sh`; no test run zooms, so this path is checked only on screen.

## Shadows

Direct3D (Metal) only; the Software Renderer draws the game's shadows unchanged. Entry points: `render/shadows/map.rs` (default), `render/shadows/resolution.rs` and `render/shadows/penumbra.rs` (the game's shadows, sharper and soft-edged). Effect: `FEATURES.md`; costs: `PERFORMANCE.md`, "The shadow pass".

### How the game draws its shadows

- **Real silhouettes:** per caster the game projects the bounding box from the light onto the ground to claim cells of an 8 × 8 screen grid, then rasterises the caster's mesh triangles from the light into a byte buffer (0/1 per point) covering the whole screen.
- **Texture:** once a frame, after the 3D scene, each used cell's 2 × 2 buffer blocks become one texel of five grey levels; the cells are drawn as textured squares (depth test on, no depth writes) after the characters. The buffer side is twice the texture side; at 256² a texel is about 2.5 × 1.9 screen pixels, and the only softening is the 2 × 2 shrink and texture filtering. The texture is recreated at half size on a display-mode change.
- **Culling:** Direct3D culls nothing; the game drops back faces itself before submitting, so only camera-facing triangles reach Direct3D. Shadow maps therefore hook the game's face loops to see every face.
- The per-frame double object draw is read from the decompile only, not run-tested.

### The game's shadows sharper and soft-edged (`--no-shadow-maps`)

- **Resolution:** raising the texture size argument is enough; everything downstream (buffer, fill scale, shrink routine, cell coordinates) follows it.
- **Rewrites:** the game relocks the shadow texture every frame, so a stale texture must never be refilled while an earlier draw of the open pass still reads it.
- **Soft edge:** grows with distance from the caster's feet (bottom-centre of its box); levels 0x40..0xff reproduce the game's texels exactly, and under half a texel of radius the texel is the game's.
- **Known gap:** a soft edge reaching a cell the game did not mark used is cut at the cell border (cells cover the projected box, not the blur).
- **Check:** a penumbra just above 0 must give the same pictures as 0.

### Shadow maps

- **Depends on the penumbra hook** for the casters' feet; with penumbra 0 there are no shadow maps.
- **Character depth** is linear: screen z = 0.998 × camera depth, so screen points map back to camera space exactly. Battles use a perspective camera, walks an orthographic one.
- **The walk is a flattened world:** characters stand on a plane at depth ≈ 0.50 facing the camera (height toward the camera); painted ground behind that plane lies ≈ 0.02 deeper, so a shadow there can land up to ~30 px from where the game's flat world would put it. The walk light is effectively a direction (sun); the battle light a single point.
- **Scenery depth has no known encoding:** the game writes each location's depth picture as A · value / 65536 + B with A, B from the location settings, but the first battle (no settings) encodes it differently and nothing in the data gives the line. It is therefore measured at run time from the Z-buffer under each caster's feet before it draws, and restarts per location load.
- **Depth pictures have ~8 bits** of precision (3–4 px steps), hence the edge-preserving smoothing before use.
- **Second-depth mapping:** only faces turned away from the light go into the map, so bodies don't shade themselves from their own far side while heads, shoulders and other characters still cast.
- **Map cracks:** a model's animated pieces leave gaps up to 4 texels; the map is morphologically closed. Pixels outside the map count as lit, so the light view is widened by the widest soft edge.
- **Scenery bias stays tiny** (the map holds only casters); a larger bias opens a gap between feet and shadow.
- **Characters' own lighting:** the original lights bodies evenly. The walk's matrices share no space with true angles (a plain scale times an isometric projection), so n · L is computed in model space. The light is the previous frame's.
- **Depth twin shrink** must take exactly the twin pixels whose centres lie in the game pixel, or stale character depth shows as lit specks.
- **Checks:** the `direct3d` group of `TestRuntime.sh`; `StudyShadowMap.sh` (battle with shadow logging), `CompareShadowFrames.sh`, `ProfileShadows.sh`; street battle/walk via `ReproSave.sh 31` [unverified: slot 31 is a local save].
- **Known gap:** silhouette pixels with no match in the facing buffer (1–2 px) miss the characters' own lighting.

## Smooth models
Characters' models drawn as curved surfaces (`render/models/mod.rs`, `loop_subdivision.rs`; Metal only). Costs: PERFORMANCE.md; open work: TODO.md.

### The models' shapes
- **Characters:** one body mesh (≈176–640 faces) plus 1–7 small parts (12–54 faces); other objects are small and boxy.
- **Clean meshes:** each edge has one or two faces, no degenerate faces, one consistent winding. Several vertices on one position are texture seams, so neighbours must be found by position, not vertex.
- **Vertex animation:** poses are written into the positions every frame, so normals change each frame; topology does not.
- **No facet/crease gap:** bends spread evenly from 0° to over 100° (median ≈30°); an angle alone can't tell a modelled crease from a coarse curve. Check: `Source/Verify/Measure/StudyMeshes.sh`.

### Which parts are smoothed
- **Only the game's object-part draw:** the mesh routines also draw enemy attack effects and facing arrows; those must stay untouched, so the caller is checked (`Source/Verify/Measure/SurveySmoothCallers.sh` counts per call site).
- **Whose body:** the character is `character_draw_model`'s own (its this, still in edi when it calls `object_draw` for the body), not the location's current object (0x592868). The location sets that only in its main pass; a dead enemy is drawn only in the late pass (class entry +0x54, `character_status_draw` → `character_draw_fading`) while its fade-out counter +0x311c falls from 255, with blend mode 2 and alpha +0x311c / 255, and there 0x592868 still names the main pass's last object (an item on the ground in the first battle). Repro: `ReproDeath.sh`, then `--wireframe-characters` (a smoothed part draws as lines).
- **Body only:** weapons in hands (mostly right angles, they would inflate) and items on the ground are left alone.
- **By class:** only heroes and fighters (`.hro`, `.ftr`); the shared character draw also draws scenery. (`CharacterClasses.py`).
- **Named actors:** actors (`.act`, animated scenery) include people, creatures, corpses and the pontoon, which are smoothed by name; props (pipes, logs, machines, barriers, bathtubs) are not. `ListActors.py` lists all 44 actors. Unverified in a run: thieves, hounds, museum soldiers, Spetsnaz, corpses.
- **Named models:** the barrel (sides curve, rims stay creases; never seen on screen) and the sphinx (large flat plates at 90–150° that swell, so a lower sharp angle and less size correction).

### Effect passes over a model
- **Frozen and electrified** are drawn by `character_draw` (`f_0042a2e0`) as a second pass over each mesh part: it sets a callback (0x64ea14) that the part draw (`f_0044e3e0`) runs instead of its plain draw, once the part's vertices and indices are built. The callback draws the triangles, then again with the effect's texture (`f_0040aa30`).
- **Frozen:** an ice level (+0x3268, 0-4) eases toward +0x3264 (capped at 4; `fighter_start_state` sets 100) one step every other tick; level L uses `(5 - L).3df`. **Electrified** (state 2 in +0x3120, started by a queued action) uses `current.3df`, its coordinates tiled by 0x5928fc and offset by the frame count (u by t, v by cos 2t), so the pattern moves.
- **The second pass:** on Direct3D additive (blend mode 1), depth as for the body, stage 0 reading the vertices' second coordinate set (TEXCOORDINDEX 1) with wrapping, set back after; in the Software Renderer at 0.6 alpha (blend mode 2) without depth writes. A model vertex is 40 bytes: position, rhw, diffuse, specular, then two coordinate pairs; the second is the model's second set times (0x51c9bc, 0x51c9c0) plus (0x54b194, 0x54b198), where the electrified tiling and scroll go.
- **On Metal:** stage 0's coordinate set (TEXCOORDINDEX) picks which pair of a vertex is read (`ddraw.rs`), and its addressing is kept as render states 44 and 45, which are the same setting in Direct3D 6 (the game sets both ways). The smooth models curve a draw straight after a refined part with the same indices and screen positions (the pass) the same way, its coordinates from the new set; else the coarse pass fails the depth test under the curved body. With `--smooth-method loop` the faces the game culled still take the first set. Repros: `ReproFreeze.sh`, `ReproShock.sh` (the stun gun).
- **Electrified fade-out** (`shock_fade.rs`): a stun gun's hit (`f_00491920`, weapons 0x34, 0x37, 0x5c) queues on the target four steps: draw state 2, the hit animation, a wait of 0x6b6864 ticks (kind 0x16: `f_00424df0` takes one from its count each tick and is done at 0), then the end of the state (0x2e); the current vanishes on the tick the wait runs out. The time left is therefore known while the wait is the current step (+0x24568) and the step at the queue's read index (+0x30cc) ends the state: the count less the tick fraction. Over its last 0.4 s the port scales that pass's vertex colours down (additive: black adds nothing), so the fade ends when the original's cut happens and the effect lasts no longer. Not with the Software Renderer (a fixed 0.6 alpha there). Repro: `ReproShock.sh`, the fade in frames 1782-1800, the cut at 1804.

### Finding the part's draw
- **One triangle per visible face:** the game culls faces itself and writes the visible faces, in order, into an index list; the next indexed draw is the part, triangle t = visible face t. The triangle count alone is not proof: a clipped draw can match it, so corners are checked too.
- **Clipped at the screen edge:** the game clips faces against the view planes into fans with new vertices; corners are then recovered from the game's vertex cache, and faces not wholly recoverable are treated as culled. A part with no whole face on screen is drawn as the game made it.
- **Back to the screen:** the draw's projection is fitted to its vertices; any miss over 0.02 px keeps the game's draw.

### Loop subdivision
- **Default method;** sharp edges after Hoppe et al. (1994). New points lie in the old hull, so nothing swells, but plain Loop thins bodies; a few rounds of size correction move the originals out so the surface passes through them. Too few rounds open gaps between overlapping shells (armpits, collar).
- **Layout fixed at first drawing:** sharp edges are chosen from the first pose so they don't switch mid-animation.
- **Culled neighbours drawn:** the curved surface turns culled faces along the outline toward the camera, leaving holes; those faces are drawn too, but only pieces wound toward the camera (else the backs of open plates show).

### PN triangles with rounded bands
- **Alternative method** (Vlachos et al. 2001). PN pushes out along normals, so plates at 90–150° swell; Phong tessellation swells the same and is not built.
- **Crack-free:** shared edge points are computed from one side, bit for bit; sharp edges get rounded bands tangent to both faces.

### Smooth shading
- The game lights per vertex with hard-edge corners split, so each face has its own shade; corners are averaged over their smooth group to remove the steps.

### Checking
- `Source/Verify/Measure/CompareSmooth.sh`; `FrameOutliers.py` finds one-frame fallbacks to the coarse mesh.
- `direct3d` test group hashes include smoothing; `TEST_OPTIONS=--no-smooth-models` runs without.
- **Not done:** the shadow map and shadow-light character lighting use the coarse faces.

## Widescreen

In full screen the location (walks and battles) and the main menu are as wide as the display's shape, never showing scenery past what 4:3 shows; the interface keeps its 4:3 layout, scaled or centred. Code: `widescreen.rs`, `wide_menu.rs`, `width` lines in `hooks.txt`; behaviour and switches: `FEATURES.md`.

### Widths: surfaces, frames, window
- **Surfaces are sized once,** at start-up for the widest display (up to 960); each frame uses only the width it needs.
- **Only the location and main menu widen;** other screens stay 640, centred with bars. A window always shows exactly the original.
- **The game recomputes the view centre while drawing** from the renderer's own width, so that width changes along with the projection's and Lock's.
- **Between frames the active width is 640 again:** mouse, sound and update code use the last drawn frame's width.

### Where the game assumes 640×480
- `Tools/Analysis/Scripts/FindScreenSize.py` (checked by `RunReports.sh`) lists every use of 640/480, the screen-size globals and 320/240 camera constants.

### The location's view
- **The game's own clamp does the work:** it caps the view at 640×480 and keeps it inside the map; raising the cap keeps a wide view inside the scenery on any map at least that wide.
- **The CPU zoom buffer is 640 wide** in the original and is replaced, or zoomed frames stay 640.

### Battles and narrow maps: zoom to fit
- **Battle backgrounds:** 34 of 44 are wider than 640 (up to 1640); 10 are exactly 640. They are separate art, not cut-outs of the location (`FindCrop.py`), so nothing can be borrowed from beside them.
- **Narrow maps use the game's critical-hit zoom** (scales scenery and characters, not the interface); at 854 it shows 640 × 360 and the camera pans vertically.
- **The base zoom lives in the game's zoom value** because picking, projection and battle code read it; the game resets it to 1.0 and clamps targets to 1.0–2.0, so it is re-applied before every tick and draw.

### Tile picking under the zoom
- **Ground picking ignores the zoom in the original** (it only zooms for critical hits, when nothing is picked), so it would miss by (mouse − middle) × (zoom − 1); it now undoes it as unit picking does.

### Width patches
- **Mechanism:** a `width` line adds the frame's extra width (optionally scaled) to one instruction's immediate; `TestRecompiler.sh` checks them.
- **The mouse reaches the game unclamped past 640,** but edge-scroll, ground clicks and cursor text assume 640; they are patched. Inputs `WideEdge.txt`, `WideClick.txt`.

### The battle panel
- **Scaled:** the game draws the panel for a 640 screen into a wide scratch picture (magenta 0xf81f is see-through), plus a closed small button each side (718 wide), scaled to the frame width and aligned to the bottom. The window scales it once as a sharp layer; saved frames and fade copies keep a baked-in copy, so fade frames get no layer. Side buttons do nothing.
- **Rows below the map:** the game lets the camera go 50 rows below the map and nothing draws there, so the scaled panel needs proportionally more (59 at 854).
- **Centred mode:** the panel stays unscaled, with strips of closed small buttons (frame 9 of `game_box.spr`) that slide away with it.
- **Not moved:** other modes' own windows, the location caption, the developer console; none looked wrong in a full play-through.
- **Unverified:** the unscaled fallback (target or canvas outside the locked picture) has not been seen.

### Side popups and the level-up screen
- **Popups are placed from the screen edges** (skills left, stats right), so they are drawn unscaled at the frame's edges.
- **Level-up:** the stats popup slides in from x 700 and eases out in ever smaller steps, which a wide frame would show; it ends centred and starts fully off the right edge. No test group covers it; input `WideLevelUp.txt`.

### Drawing over the panel layer
- **The layer hides later draws** (tooltips, the quick-save toast, cursor text, software cursor), so it is cleared under the pixels they change, plus one for smoothing. Input `WideTooltip.txt`.

### Camera centre
- **The game centres with 320/240 constants,** and the projection reads the camera's position, so the constants change rather than the camera shifting.
- **Script camera moves** use −320 immediates a patch can't change; their x argument is adjusted. The scriptlet path is not reached in any repro.

### Screen texts and boxes
- **Fixed at 320 (or x 10) in the original:** turn texts, victory text, battle summary, dialogue box, game-over texts; all move by half the extra width and are placed per frame. Repro `ReproWidthChange.sh`.
- **Game over** copies the screen after a 90-tick wait, during which the width can change; the copy is drawn centred.
- **Gaps:** the opening's typed caption starts at x 0; the dialogue's x-100 layout is not seen.

### Fades, the squeeze and the loading spinner
- **Location changes and fades draw outside the normal frame** into 640-wide buffers (patched); these frames keep the location's width until the loading screen, which stays 640.
- **MMX fades step 4 pixels,** so MMX is disabled around them when the width isn't a multiple of 4 (854); the flag is shared with sprite code, so only inside those calls. The cross-fade's MMX path is not seen.
- **Loading spinner:** drawn straight to the screen centred on 640, never clearing the rest, so the wide centre's box is blacked out first. That Unlock is shown at once, but the thread draws nothing until loading has got far enough (the loading functions switch its drawing off, around the depth calibration among others), so the same Lock also switches the frame to 640 and draws the animation's current frame where the thread will: without it a walk-in's squeeze was followed by one black screen without a spinner. `LitColumns.py` measures lit columns (`-` for a blank picture).

### Cutscene letterbox
- **The bars are 640 wide** (patched); the panel layer leaves out rows wholly under the bottom bar.

### Shadows (Direct3D path)
- **The 8×8 shadow cells are built once for 640×480** while casters follow the projection's width, so the cells are spread every frame. Software shadows need nothing.

### Positional sounds
- **The game measures from camera + 320/240** with full volume and no pan within 320 pixels, so every on-screen 4:3 sound is full and centred; the centre and both distances grow by half the extra width.

### Main menu
- **Background is a 3D mesh** seen as x ±320, y ±240; wide frames keep x and narrow y, shown by a slow vertical pan.
- **Logo** is centred, but eases back to its 4:3 place in load/save menus, where the slot picture sits right of it. Lens flares mirror the mouse through the frame centre.
- **Check:** `ReproMenuWidths.sh`; `ReproWidescreen.sh 1 1500 854` with `INPUT=Source/Verify/Inputs/WideMenu.txt RENDERER=--metal`.

### Study switches and repros
- `ReproWidescreen.sh`, `ReproBattle.sh --widescreen 854` (with `--original-menu` for scripts made for the 640 menu); inputs `Source/Verify/Inputs/Wide*.txt`.
- **Gap:** test groups run in the background at 640; widescreen is covered only by unit tests and repros.

## Sound and video

### Miles Sound System: what the game calls
Entry points: `miles.rs`, `audio.rs`, `ffmpeg.rs`.
- **Quick API only:** the game starts Miles at 44.1 kHz, 16-bit stereo, no MIDI, and shuts it down around every video. Shutdown stops sounds but keeps them loaded.
- **Formats:** effects are WAV (mono, 22,050 Hz, 16-bit); music is MPEG-1 Layer III 44.1 kHz; dialogue speech is MPEG-2 Layer III mono. All loaded whole from memory.
- **Status follows the clock**, not the device: the dialogue waits on "is playing", so status must be identical in every deterministic run.

### Mixer and output
- **Voices add like Miles':** samples can clip where voices overlap; this is the original's behaviour.
- **Stopping fades out over 10 ms:** the game routinely starts and immediately halts sounds (e.g. the click when loading a save); a hard cut would click.
- **Music off and on (Cmd+M)** fades only the mixer's music voices (0.25 s), so the game keeps playing and crossfading its tracks unaware, and the music comes back where it has got to. A music voice is any sound Miles loads while `load_music` (`f_0040eed0`) runs: the game loads every track there and nothing else, and speech and video sound stay audible. The setting is not saved. Cmd+M is free: winit's menu has no Minimize item (Cmd+M usually minimises a Mac window). Check: the mixer's unit test; input scripts can't send Cmd+M, so hearing it needs a real run.
- **Deterministic and background runs open no device.** Recordings of the same deterministic run are byte-identical (`TestRuntime.sh golden`).

### Volume options
- **The game applies its own volumes** from the registry (`mvolume` effects master, `cvolume` music, `vvolume` speech).
- **The `sound` switch only mutes effects;** music and speech keep playing. Original behaviour, kept.
- **Videos follow the effects master:** the original never sets a volume on the video's audio and plays it at full level. The options screen can't open during a video, so reading the level at start suffices.
- **Check:** `TestRuntime.sh golden` and `newgame` (all volumes 0: silence).

### Music: GOG's soundtrack
Entry point `soundtrack.rs`.
- **The game's music:** 22 tracks, 128 kbps, clipped at mastering, in `dat/common/voice.dat`, plus `screenoff4`, a short mono loading sting.
- **GOG's OST:** the same pieces at 320 kbps, mastered 1.5–7.5 dB louder; not a better master (neither has content above 16 kHz), just fewer codec artefacts. 10 tracks differ in length by up to 1.7 s; the game never reads track lengths, so only loop points shift.
- **Loudness** is matched to the game's track RMS without exceeding full scale.
- **Not checked:** `screenoff4` loaded through the music path.

### The game's videos
`AsfInfo.py` (log `Logs/Videos.txt`).
- **15 ASF files:** 14 MS-MPEG-4 v3 + WMA v1; `incubus.asf` MS-MPEG-4 v1 + MP3. All 15 fps, sound 44.1 kHz stereo. **AVFoundation can't decode ASF/WMV;** hence FFmpeg.
- **Start-up:** `logo1`, `monolith`, `presents` are missing from GOG's release and the game skips them.

### DirectShow multimedia streams (`amstream.rs`)
- **What the game uses:** `IAMMultiMediaStream` with the primary video on its DirectDraw object and audio on the default renderer; it pulls pictures with sample `Update`, polls `GetTime` against `GetDuration`, and copies rows from a locked first-version surface onto the screen itself.
- **No `Flip` during videos:** pictures reach the window only on unlocks of the primary; identical pictures are dropped so window events aren't starved.
- **The original player never waits:** `play_video` (`f_00436ae0`) loops `Update`, copy, unlock without a pause, so a new picture every 1/15 s is copied onto the screen thousands of times a second (a whole core). In real time `Update` sleeps when no new picture is due, until the next one, at most one refresh; deterministic runs keep the busy loop (their timing and screen counts stay as they are).
- **Sound starts late in some files:** `topware` and `introkon` start audio 0.2 s after the first picture; the offset must be kept.
- **FFmpeg's log is silenced:** its messages contain memory addresses that break deterministic logs.
- **Check:** `TestRuntime.sh` (video log lines with sound length and start).

### Decoder thread
- **Never skips a picture:** it waits instead, so output matches a single-threaded run. Measure with `ProfileVideo.sh` (`PERFORMANCE.md`).

### Video layer
- **The cinematics are letterboxed 16:9 by line doubling:** the game writes each of 180 rows to every other screen row (rows 60–418), leaving black lines. The source is not interlaced (a 360-row render shrunk to 180), so the missing rows exist nowhere and must be upscaled.
- **`topware` and `logo` are drawn 1:1, centred.**
- **The game never clears the rows between:** they keep what the screen held. After the Direct3D bridge has drawn, that is its black as left in memory, marked (`0x0821`, `render/renderer.rs`), not 0; whether and when it shows depends on timing (the opening after played start-up videos, at full speed). The layer takes both as black; without the layer the window shows the raw interlaced 640 picture.
- **Check:** `StudyVideos.sh`, `ReproVideo.sh`; `newgame` group.
- **Not checked on screen:** the 12 in-game cinematics other than the opening.

### Denoise, deblocking and grain
- **The source grain** is ~3× stronger in dark areas and mostly carried over in still shots (the codec copies unchanged blocks until refresh, which flickers). It is almost all in luma.
- **Why filter at all:** MetalFX sharpens raw grain into a zigzag texture and MS-MPEG-4 blocks (8×8, no in-loop deblocking) into a grid; so deblock, then temporal average where still, then non-local means, then add grain **after** MetalFX.
- **Non-local means runs on the GPU** (a compute kernel on its own queue, the worker waiting for it): on the CPU it was the cutscenes' main cost, about two cores. Its pictures match the CPU filter's except ±1 in about 0.1% of luma values (float rounding, `exp`).
- **Check:** `StudyVideos.sh` (`--processed` dumps; `Video*.py` scripts). Costs: `PERFORMANCE.md`.
- **Not checked on screen:** the 12 in-game cinematics other than the opening.

### Skipping videos
Entry point `video_skip.rs`.
- **The original:** skips on Escape, Space or an unidentified combined key; mouse buttons don't count. One skip during start-up skips all remaining start-up videos.
- **The port:** start-up videos skip on any key or mouse button (clicks cleared so they don't reach the menu); in-game videos skip only on Escape, so stray Space presses don't lose cutscenes.
- **Check:** `ReproVideoSkip.sh`; `TestRuntime.sh` (scripted Escape skips the cutscene).

### Background runs
- **`window.rs`:** never activated, window never shown, no sound device, Mac input ignored, game treated as active. All `TestRuntime.sh` and repro runs use it.

### FFmpeg build
`Source/BuildGame.sh`; FFmpeg source never enters the repository.
- **Pinned tarball by SHA-256;** GPG isn't available, so the checksum proves consistency, not authenticity of the first download.
- **Minimal LGPL 2.1+ build:** only ASF, the two MS-MPEG-4 decoders, WMA v1, MP3, plus libswscale/libswresample; shared, `@rpath` libraries so users can replace them.
- **`configure` links CoreFoundation, CoreVideo, CoreMedia on every Mac** even with autodetect off.

### FFmpeg bindings and the version check
- **Bindings are generated by `Tools/Bindings` and committed,** so building the game needs neither bindgen nor libclang; rerun only when FFmpeg's version changes.
- **Version rule (FFmpeg ABI):** same major, at least the bindings' minor.micro; anything else stops the run. Keeps libraries replaceable, as the LGPL requires.
- **Struct rule:** the ABI covers fields, not sizes; FFmpeg-allocated structs are only created and freed by FFmpeg.
- **Check:** `TestRuntime.sh` (version line, search path, bindings regenerate byte for byte).

## Interface, gameplay and tests

### Window size and full screen
- **4:3 lock is off by a pixel:** the Mac's aspect lock works in whole points, so windows end up 1–2 pixels off 4:3; gaps that small are stretched over rather than shown as bars (`display.rs`, `window.rs`).
- **Full screen** is winit's borderless full screen, a macOS space of its own.
- **The black ring around menu pictures is the game's:** the outermost rows/columns of the menu screens are black in the game's own frame (other screens: a dark bottom row). Cause not studied.

### The first battle and run-time generated code
- **The game writes x86 code at run time:** its JPEG loader builds a pixel-format converter loop on the stack (identical formats use ready-made copy functions). `Source/Native/src/generated_code.c` recognises these converters from their bytes and runs them in C; any other call into non-game, non-Windows memory is unsupported.
- **The first battle** writes its own `SaveGame\battle.sav`, not a menu slot. Repro scripts: `BattleSave.txt`, `Battle.txt`.
- **A game-thread panic exits with code 101** so unattended runs cannot hang in the event loop.

### The bridge and the hooks
- **Layers:** the generated C calls the runtime only through the bridge (`Source/Bridge`): hooks (`rt_replaced`, `rt_entered`) and Windows functions (`bridge::windows`: `rt_dispatch_external` decodes the call into a `WinCall`, its name, arguments and return, and hands it to the runtime's handler; Windows' structures are declared in `bridge::windows::types` and DirectX's in `bridge::windows::directx`, and the APIs' values (messages, keys, flags, error codes, GUIDs, interfaces' methods in vtable order) in a module per API (`user32`, `kernel32`, `errors`, `registry`, `com`, `directx`, `directshow`, `miles`), and pointer arguments come as typed handles, out values (`set_out`), strings and buffers (only this Windows data, `WindowsData`, is made from or turned into a plain address: game objects stay the handles the bridge's declarations give); memory the stand-ins hand out themselves, as surfaces' pixels, is reached through the same buffers). Game threads start in the bridge too (`run_program`, `run_thread`: registers, data block, stack). The bridge keeps the current game thread's `Cpu` (set at every entry from the C; each game thread keeps one `Cpu` for its life), so typed code calls the game without passing registers around.
- **Declarations** are plain Rust with the bridge's attributes (`Source/Bridge/macros`, a proc-macro crate the compiler runs while building the bridge; it never ends up in the game): `#[game_function(address, convention or untyped, sure/guess)]` on a body-less `pub fn`, `#[game_struct]` (a handle type with its fields by `#[at(offset)]`, a struct embedded in it by `#[at(offset, inline)]`, value arrays and struct arrays with a stride) with `#[vtable]` impls (`#[slot(offset)]` methods), and `Var` constants for globals. The attributes check what they can while building: offsets in order and not overlapping, argument counts against the convention. The runtime gets `Var`s and handles, never addresses: they have no public address or arithmetic, and the trait methods that read memory or turn a handle into a number take a `Token` only the bridge can make (their `Debug` output shows the address, for logs). A field not understood yet is still declared, with what is known. Where the runtime needs an object's identity (a key that outlives a frame, a log line) it gets a `Place` (`place(handle)`, `Var::place`): comparable and hashable, printable in hex, no arithmetic; `is_lasting` tells a heap or static place from one on the game's stack. What kind an object is, is asked of the bridge by its class (`WorldObject::is_fighter`, `is_actor`, `as_effect`, `as_character`: a vtable or one of its entries), not by vtable numbers in the runtime.
- **Hooks:** a hooked function says so in its declaration (`hook = replace` or `hook = entry`; only then does it get `original` and `replace`, or `entry`); the recompiler builds the calls from those declarations and the bridge's build script lists them for the startup check (one scanner, `Source/Bridge/declared_hooks.rs`). `Source/Runtime/src/hooks.rs` gives each exactly one hook, and the bridge stops the program at startup when they disagree (a declared hook without a hook, a hook on an undeclared function, a wrong kind, a function hooked twice). The entry log names the function as declared (`entered win_main`), once per function, at its first call (some run every tick). Features sharing a function are called in order by its one hook.
- **Typed hooks** get the arguments as the convention passes them and return a `Flow`: `RunOriginal` (the bridge puts ecx and edx back first, as game calls inside the hook may change them) or `Done(result)` (eax set unless the function returns nothing, a float result pushed on the x87 stack; the return address popped, and the stack arguments too unless cdecl). A hook that changes an argument calls `original` with the new value and returns `Done`. `name::original(...)` calls the hooked function's own code once, past its hook.
- **Composing hooks:** a feature that wraps another's work (widescreen.rs moving the mouse or the drawing target around the panel's code, the item list's or the tooltip's) takes it as a closure, so one typed hook composes them.
- **Game memory the runtime passes:** strings and rectangles the game's functions take are made on the game thread's stack for the length of a closure (`with_game_str`, `sprites::with_rect`); the game's fixed text buffers are `TextBuffer`s (cut to their size). A field that may hold junk (another kind of object, not set yet) is read with `get_checked` (None below 64 KB and from 2 GB on: the game is not large-address-aware, and a word such as -1 followed as a pointer would read past the end of guest memory). Float arguments are passed as their bits. A float result comes in st0 and is declared `f64`, as the emulator holds it (a double): x87 results are not always exact in `f32`, and an `f32` result is refused at build time. Memory the game keeps is allocated with its own allocator and never freed (`GameStr::lasting` for a string a menu item keeps, `allocate` on menu fonts, console commands and script arguments); the game's file object is made on the stack around a closure (`canvas::with_game_file`). A callback the game calls by an address we hand it (the main menu's "continue" button) is a placeholder address in the Windows layer's table (`bridge::windows::placeholder`), dispatched by name in `platform::call` like a Windows function. The studies that look at memory by its addresses (pixel search, saved globals, the camera pipeline's words, an object's bytes) are `bridge::study`'s; the runtime's testing/studies.rs only parses the options and prints. `bridge::caller()` gives a typed hook's return address as a `Caller`, for traces and to compare with the call sites the bridge declares (`characters::BODY_DRAW`, `software::SPAN_PATCH_SLIP`, `models::is_mesh_part_draw`); a register a game function leaves for its callees is read by a bridge function named for what it holds (`characters::body_owner`). The generated C's calls into our code other than hooks are the bridge's too (`rt_shadow_texels`, which hands each row to the handler the runtime registers with `shadows::set_shadow_texels`).
- **Exceptions:** a game exception may `longjmp` over a hook that calls game code (`Tools/Recompiler/Design.md`, section 15), so such hooks keep no `Drop` values or lock guards across those calls: what must outlive the call waits in a static slot (`enemy_moves.rs`, `item_reuse.rs`, `attack_preview.rs`, the widescreen panel's layer) or a fixed array (`chest_take.rs`, `unit_cards.rs`), and the `script_preprocess_file` hooks drop the file's path before calling the game, whose errors there `object_load` catches and goes on.
- **The check** (`--log-exceptions`, off by default: it costs a little on every hook and game call): the bridge notes every replace hook it runs and every call the runtime makes into game code, with the guest stack pointer at its entry. `rt_continue` tells it before it jumps (`rt_continuing`); when the jump leaves any of them, it logs `gorky17: exception: continuing in f_… at … jumps over the runtime's hook on … > call of …`, forgets them and puts `caller()` back to the outermost one's caller. It sees calls through vtables and function pointers, which a static call graph doesn't (most of the game's resuming try blocks call that way), but only the exceptions a run throws. The bridge test `continuations_drop_the_waits_they_jump_over` checks the bookkeeping.
- **Checks:** the startup check above; the bridge's unit tests (smoke: each convention's arguments, result and stack on a stand-in for guest memory and the generated code; buffers cut at 4 GB) and its declaration attributes' (what they refuse to build); `CheckBoundary.sh` (smoke) for every runtime module (no game addresses, offsets, registers or guest memory; `unsafe` allowed only on the platform modules, in main.rs, each with its reason), whose list of host-only modules may only shrink; the `build` group checks that the generated code calls our code at exactly the declared hooks (read by FunctionNames.py, apart from the build's own scanner).

### The cursor
- **The game draws its cursor into the frame** (sprite set `mouse.spr`), so it lags a frame; by default the port takes those draws and shows them as the Mac's cursor instead (`cursor.rs`). Deterministic and background runs keep the game's.
- **The main menu's cursor is a 3D lens flare**, not a sprite; it stays the game's.
- **Check:** the only mismatch between predicted and drawn cursor pixels is during a fade to black (the fade darkens the cursor too). `cursor` group.

### Holding the cursor inside the window
- **Why:** in a window the mouse leaves the picture before the game's edge scrolling fires. The original clipped the cursor itself via `ClipCursor`; that has no macOS equivalent (`trap.rs`).
- **Platform:** winit has no confine mode on macOS and a window gets no mouse events once the mouse is outside, so the position is polled and warped back once per refresh; without `CGSetLocalEventsSuppressionInterval(0)` the Mac ignores the mouse briefly after each warp. On the very edge row the Mac shows its own arrow, hence the inset.
- **Not held** in the main/Escape menu (one screen) or at start-up. Unverified: which screen the videos run under.

### The loading spinner
- **The game drops the spinner as soon as loading ends**, so on a fast Mac it only flashes; the port holds it for two full turns (`loading.rs`, capped at 10 s). Checked by the `newgame` group.

### Aim cancelled by a click on the battle panel
- **Original quirk:** in target-picking modes the game never asks the battle panel, so a left click on the panel hits the tile hidden behind it; only a right click cancels. The port cancels instead (`aim.rs`); in item modes a click on a hero portrait is still a target.
- **Not run:** only the attack aim is reachable in the scripted battle (`aim` group).

### Attacks: hit chance and damage
- **Range efficiency:** entering the aim, the weapon lists the tiles it reaches with a hit shape and a share of its damage (100% at its best range; `weapon_reach`). The crosshair's frame is that share in tenths, not a hit chance. The hit's base is share × damage / 100.
- **Misses:** only 7 of the 72 weapon classes can miss (`Item::can_miss`, vtable +0xc4). Limit c = accuracy + exposure × (100 − accuracy) / 10 (attacker's +0x248b4, target's +0x24a14, truncated), halved when the attacker is enraged; a roll of 0-100 above c misses, so (c + 1) / 101 hit. Every attack misses a unit of kind 0x12 unless the attacker stands on tile 10, 18.
- **Damage roll** (`weapon_attack_roll`; not attack kinds 9 and 0x12): skill s = 10 × the weapon's level (an enemy 100), capped at 100 before the roll; y = s / 100 ± (r / 100)^8 for a roll r of 0-100, kept in 0-1; damage (1 + y) / 2 × base. The full spread is always 50-100% of the base, but the eighth power puts half the rolls within 0.4% of s and four in five (r ≤ 80) within ±0.168. Then a hero's hit above 3 is critical (1.2×) when two rolls fall below its critical chance (+0x248b8); an enraged attacker doubles it.
- **The target** (`fighter_take_hit`): +2 from the side (over 0.2375 π off its facing), +4 from behind (over 0.7125 π), none for kind 5; 0 when immune to the weapon's damage type (8 types: the bestiary or its armour item; a hit reveals it); a hero subtracts its armour; an enemy's armour class 0-2 lets through 100 minus the weapon's light, medium or heavy share; half while defending, 1.5× while frozen. Further impacts of one attack vary by −17, −10, +10 or +17%. Two fighter classes have their own hit function. The Puppet's (fighter class 13, the `04__city_passing` boss; `f_004e1bb0`, read from the code, not seen in a run) does nothing while +0x3114 is set; otherwise, with an attacker, it measures the attacker's direction against its facing as the base does and, unless that is over 0.7125 π (the base's "from behind"), passes the base a tenth of the damage, at least 4. So only hits from behind (a cone of about 104°) do full damage, with the +4. The other class's hit function is not read.
- **The bestiary** (0x6d2070, keyed by the unit's kind id) keeps, per kind, the 8 immunities (1 immune, 2 immune and shown) and the armour class + 1 (negative until shown). `bestiary_known` only reads it (the icons under the name). `bestiary_reveal` (`f_004caa80`) answers an immunity (slots 1-8, the scripts' `pr*` order) for a hit's damage type, a state, a Decoy (`enemy_plan`, slot 3) and two energy weapons' hits (slot 4); the first time it finds one not yet shown it floats `string.tab` 800 + slot ("Osłona przed …"; 807's typo "Odłona" is corrected by `texts.txt`) over the unit and marks it shown, later times answer the same silently. **Port** (`immunity_messages.rs`): a shown immunity is put back to immune before the original runs, so the text floats every time. Checked: in the hotel entrance with a Decoy placed both Squeakers show "Osłona przed wabikami" in their first turn, one with `--original-immunity-messages`.
- **Where the roll's efficiency comes from:** `attack_start` asks the weapon's reach method (vtable +0x104) whether the target tile is in reach. `weapon_attack_roll` then takes the efficiency `weapon_targets` returns, which is what the weapon's area method (vtable +0x108) returns; the aiming mode calls the same method every update to fill its blast tiles. For most classes these are `weapon_reach_at` and `weapon_area`, which look the tile up in the reach list. The air strikes (Missile, Thunderbolt) have their own: reach returns shape 0 for any tile, area fills the usual blast and returns 100. They list no reach tiles, and their roll and hit are the shared ones.
- **Obstacles in a battle:** barrels and breakable crates are `.obs` files (`Fighter.s` with `obs_barrel.ss` etc.: 1 HP, explosive with an `explodeWeapon`), placed on grid tiles like units, and an attack lists and hits them with the fighters. The preview leaves them out of its cards but keeps them in the miss roll's "first unit".
- **Several units:** the attack rolls once (miss and damage; the miss with the first unit's exposure), then every unit in the weapon's area around the target tile (grenades, flame throwers) takes that damage through its own `fighter_take_hit`. A few weapons deal no damage (only a state) or deal it only when their state takes hold.
- **The hover info** (`cursor_text_draw`, for units whose vtable +0x74 is true) is drawn from the mouse's position and TOOLTIP_TEXT (the name), so it can be drawn anywhere by setting both around the call. Only the battle's normal mode and the aiming mode call it. The normal mode draws the name only through it; the aiming mode then also draws TOOLTIP_TEXT at the mouse. In the normal mode heroes don't show it (as in the original). Its health bar is a sprite set (frame 0 the bar, frame 1 the red fill one pixel right, as wide as itself less one times the health's share, truncated); the port repaints a hero's fill green after the draw, each pixel scaled by its red against the fill's middle row so the light top and dark bottom rows stay. (The battle panel's strip under a portrait, behind the HP numbers, is teal, 33, 97, 107, not green.)
- **Port** (`unit_cards.rs`, `attack_preview.rs`): in a battle the hover info is a card beside its unit, not at the mouse. While aiming, each unit the hit covers gets one, with the damage for rolls 0-80 (with the bonus of a weapon level past 10, "Weapon levels"), the hit chance and the attacker's weapon level on its left; this excludes critical hits, the further impacts and the state-only weapons. An enemy's immunity and armour count only once the bestiary shows them; an unknown armour class leaves armour out and adds "?". Each card hangs below its unit's tiles (halfway from their middle, where the feet are, to their lowest corner on the screen), centred across them, kept on the screen and moved only to clear another card. Its unit's screen rectangle is no anchor: it changes with every animation frame and is much larger than the body. `aim` group (`BattleAimPreview.txt`); the layout has a unit test.
- **A grid place on the screen:** battles draw with perspective (`models::PERSPECTIVE` set), so the tile picking (`screen_to_ground`) is not affine there. It hands the screen point plus the camera's view to `screen_to_world` (f_00496790: with perspective it truncates the point to whole pixels and casts the camera's ray to the ground at PICK_GROUND_Z), then divides the world point's offset from GRID_ORIGIN onto GRID_X_AXIS and GRID_Y_AXIS (tile x, y spans x to x + 1) and truncates. Without the truncation that is smooth, so a grid place's screen point is found by Newton's method from a nearby guess (three steps, the slope over 8 pixels; the widescreen zoom undone before and put back after). Checked: each unit's tile middle picks back to its own tile. A large monster stands on several tiles, each grid tile naming it as its unit; `tile_x`, `tile_y` is one of them.
- **An attack's course:** `attack_start` (`f_0047c120`, thiscall, `ret 1Ch`: attacker, its tile, the target tile, the weapon and a flag, 1 from the aiming mode; `this` holds the grid pointer first) serves heroes and enemies alike and returns 0 once the attack has started: rolled and the attacker's actions queued. A hero's click queues the turn (0x12) and the attack's animation (0x16) at once. An enemy's `attack_start` comes when its plan is committed, before any of it plays: the walk (0x11), the waits 0x32 and 0x33, the turn, then the animation (about 2 s later in the first battle), and its busy countdown stays up until the whole queue is done. A melee hit lands inside the animation (the spider's bite about 0.9 s into 2.5 s); a projectile's after it (a rocket's about 0.6 s after). A hit target may play a short action of its own. After the click the aiming mode cancels back to the normal mode, whose draw (`f_004556b0`) shows only the hovered unit's info. `location_mode_draw` (`f_0045ac10`, cdecl, no arguments) calls the current mode's draw in every mode, so it is the one place to draw on top of any battle mode.
- **Port** (`attack_cards.rs`): every fighter on the attack's area tiles, and the museum terminal, gets a plain card (name, health, icons; no preview rows), merged with the cards the modes draw, from the first tick the attacker's current action is the animation until it has ended, a target's health has changed (or 2 s have passed: a miss) and the living targets stop acting, then 1 s. The attacker's later actions and busy countdown do not count. When a target's health drops, the part of its bar the hit took is painted right of the game's fill in the attack preview's dim colour (the bar's red or green at the pulse's darkest), stays 0.35 s and shrinks to the fill over 0.35 s, so it ends within the 1 s after the hit; the cards never end while it shrinks. A second hit before it is gone starts it again from what it shows. A killed target keeps its card, below the tiles it last stood on (the game takes it off the grid at once), without holding the attack up; in the first battle the rocket that kills the spider leaves its card below the body until the cards end (`ReproDeath.sh`). In the first battle a rocket at the spider shows the card 3.18 s, the spider's bite at Sullivan 3.68 s (`aim` group, `BattleAttackCards.txt`). In `03__museum_monitor` the enemies' attacks at the terminal (tile 10,9) show its card, 150 health then less after the hit (`ReproTerminalCards.sh`). Not run: several targets in one blast, a miss, an enemy that acts after its attack.
- **Not run:** several cards at once (the first battle's and the hotel entrance's units never stood in one blast), widescreen, a weapon that can miss, a known armour class, an immune enemy, a side or back hit. Seen: the spider (rocket launcher, grenade from beside it, hovered in the normal mode), a hero in a grenade's blast (green bar).

### Weapon levels
- **Original:** a hero's weapon list (up to 50 entries of item id, level, hits) gives its level with each weapon; a weapon not in it is level 1, and a fighter that is not a hero counts as 10 (`item_level_for_hero`). After an impact's targets, `weapon_hit` counts one hit (`hero_weapon_hit`) when the impact listed at least one unit (a hero or an obstacle counts too), the roll did not miss and the attack's class is not 0x11; damage and kills go to the hero's own experience instead. The hits are never reset: level n goes up when they reach entry n of the table at 0x528c8c, 2, 4, 6, 9, 12, 15, 19, 23, 28 for levels 2-10, then 1,000,000, so 10 is the cap. Level-ups past 10 would read the text that follows the table. A level-up shows the message 0x209. The heroes' set-up and a script command's handler set levels directly (`hero_set_weapon_level`).
- **The level's only effect** is the damage roll's skill (10 × level, capped at 100): the damage clusters at (1 + level / 10) / 2 of the base, 55% at level 1 to 100% at 10, a straight line. At level 10 half the rolls give the full damage and the Rifle (25) averages 23.9; a weapon type a hero has not used starts at 55%, so a well-used weak weapon can outdo a new stronger one for its first hits.
- **Port** (`weapon_levels.rs`): from level 10 on the hits go on to levels 11-20 at 33, 39, 45, 52, 59, 67, 75, 84, 93, 103 (the original's step continued; a weapon that reached 10 with more hits goes up one level a hit until caught up). The damage goes on along the original's line, 5% of the weapon's damage a level: for a hero's attack with a weapon past 10, the rolled damage is multiplied by (10 + level) / 20 after the original roll (rounded; 125% at 15, 150% at 20). That equals lifting both caps to the level: the roll keeps its shape and bad rolls, and critical hits and rage, multipliers too, come out the same. A miss and a hit of 0 stay; attack kinds 9 and 0x12 get nothing. The aiming cards scale their range the same way; the inventory keeps the weapon's own damage. `--original-weapon-levels` turns it off.
- **Checking:** `aim` group: `--repair-items "…;level Sullivan 12 44"` gives Sullivan level 12 with the rocket launcher and 44 hits; the rocket at the spider rolls 69 × 22/20 = 76, the card shows 70-77 (64-70 with `--original-weapon-levels`) and the hit raises him to 13 (`weapon level: …` lines with `--trace`).

### Attacks on empty ground
- **Original:** `attack_start` refuses only a tile off the grid, a tile out of the weapon's reach (message 0x202 and the "battle_noammo" sound) and a weapon without ammo; the target tile's unit is never required. So a click in the aim on any tile in reach spends the hero's action, a unit there or not.
- **Every hero weapon aims** through `enter_aim_mode` (vtable +0x6c is 1 for all 24 hero classes); `target_ground_mode_update` (`f_00452ac0`, panel button 4) is the push: it moves a unit next to the hero one tile on. The base hit (`weapon_hit`) touches only the units `weapon_targets` lists on the area tiles (fighters and obstacles).
- **What still acts on an empty tile** (read in Ghidra, not each seen in a run):
  - **Time Bomb** (class 9): reach is the four tiles straight next to the hero that are walkable and have no unit; the hit (effect kind 0x25) creates `TimeBomb%d` from `ft_time_bomb.ss` there. Its area is the 8 tiles around the target, the hero's own among them.
  - **Decoy** (class 18, `cw_actracting_device.s`): reach is the four tiles next to the hero, a unit's tile among them; its area is the target tile alone. Its hit (`f_004b9750`) calls `f_004bdb40`, which creates `Distractor%d` from `ft_distractor.ss` only on a tile whose floor bit is set and that has no unit (grid cell +0xc, away or not), then empties the item's place and the owner's held weapon either way and disables the item (`enabled` 0); it is not marked deleted and keeps its owner, so when the battle ends it is enabled again and back in the owner's bag: the Decoy can be used once in every battle. Seen with `BattleDecoy.txt`, `--victory 1750` and `--dump-items`: place 0 and disabled after the hit, place 1 and enabled in the location after the summary. Seen in a run (the battle save, `BattleDecoy.txt`, `--original-decoy`): on Ovitz's tile the hero's action is spent, no `Distractor` object appears, Ovitz takes no damage and the item leaves the hand and the bag (place 0); on a free tile `Distractor1` appears and the decoy stands there.
  - **Napalm Launcher** (class 16): after the base hit its method +0xf4 sets each of its 3×3 area tiles burning (tile byte +5 = 3), counted down about once a round from the enemy turn's update; a fighter on a burning tile catches fire at its turn's start and after an action.
- **Tile fire from other weapons:** the pistol, rifle, Uzi, shotgun, flame thrower, rocket launcher, grenade and Molotov call a method (+0xf8) that lights an area tile only when its fuel byte (+4) is set. Nothing found sets it: the grid's setup and the fire only write 0, and the petrol puddle effect's creator has no callers (cut). Not checked: whether a location's data copies it in. The petrol and vodka bottles only make a unit flammable, the gas grenade only poisons units; neither leaves anything on the ground.
- **Port** (`empty_attack.rs`, after aim.rs in the `aim_mode_update` hook): a left click on a tile in reach whose area tiles hold no enemy and no obstacle (attack_preview.rs's list without units away; heroes and the museum terminal don't count) is cleared from `MOUSE_PRESSED` before the original runs, so the aim stays, and `battle_noammo` plays as `attack_start` plays it (`sound_slot_play` at the interface's sound place, volume 1). A blast that reaches an enemy goes off with heroes in it too. A tile off the reach is left to the game (its message and the same sound). Classes 9, 16 and 18 are left to the game, except a Decoy click on a tile in reach without room for it (no floor or a unit there, as its hit checks): refused the same way. `--original-empty-attacks` turns off the empty and party-only checks, `--original-decoy` the Decoy's (and the Decoy's other changes, enemy_ai.rs), each alone. `aim` group: a fists click on an empty tile, a rocket whose blast covers only the party (ignored) and one at an empty tile whose blast reaches the spider (fired), the Decoy on Ovitz's tile (ignored, also with `--original-empty-attacks`) and then on a free one (placed), and with `--original-decoy` used up on Ovitz's tile.

### Enemy attack damage
- **Where it comes from:** an enemy's attack is a weapon whose `.wpn` file includes its attack template (`wp_*.ss`) in its `init`. The template sets `classType` and `max_damage` (some also `longAttack`, `secondaryWeapon`, `attackEffectDelay`); no `.wpn` file sets them again, and no template sets the armour shares (`lightArmor` etc., 0; they count only against enemies). `weapon_create` (`f_004b4c10`) makes the class `classType` names (one per monster attack, 0x65-0x7f and 0x3e9-0x3fc); `weapon_init` (`f_004cde30`) binds the variables by pointer, so the last assignment in `init` is the weapon's damage. Two templates can share a class and a name id: the Nato's and the Specnaz's rifles (0x7f, 98), Kozov's and Lamare's pistols (0x7e, 49).
- **The script text:** `script_compile` (`f_0044b8a0`) allocates 64 KB for a script's text, `script_preprocess_file` (`f_0044b570`) appends the file's lines to it, each `#include` or `#inherit` line replaced by that file's lines (recursively), then the text is compiled and freed.
- **What the classes do** (read from their constructors and hit methods; not each seen in a run): every reach tile does 100% of the damage, except Lucy's Distant Attack (50% at 5 tiles) and the Puppet's (20% on part of its reach); Grandma's Mad Attack reaches every tile within 10. One tile per hit, except Garcia Long, Fatman Long, Stinger Short and Reverend Insect (2), Jet Elmer Long, Harvester and Medusa Long (4), the Squeaker (12) and a 9-tile blast for Fang Long, Sister of Mercy, SmokeRider, Stinger Long, Incubus, Schizo Gas and both Messiah attacks. The hit method (vtable +0xdc) starts a state before the damage: poisoned (Invisible), tranquilized (Needle, Medusa Short, Guard Attack 2, Schizo Tranq), flammable (Hornet), burning only on a flammable target, which stops being flammable (Garcia Long, Headnail, the pistols and rifles). Reverend Insect (frozen) and Stinger Long (tranquilized) start their state and deal no damage; Schizo Gas starts none. Only the pistols and rifles can miss. Medusa Short sets a counter of 4 when used and is unavailable until it is back to 0 (counted down by vtable +0xc0; per turn, not checked). Every enemy attack's damage type is 6, which no armour or bestiary immunity covers, except Medusa Long (3) and the Nato captain's Energy Thrower (the heroes' class 7, type 11).
- **Port** (`enemy_damage.rs`): a `replace` hook on `script_preprocess_file` appends `max_damage = N;` after a template the table names (`enemy_damage.txt`, built in; `--enemy-damage FILE` another; `--original-enemy-damage` none) and prints `gorky17: enemy damage: wp_x.ss OLD -> N`. Saving is not offered during a battle, so a battle's weapons always come from the scripts. `--dump-items` prints each weapon's damage and the party's health.
- **Checking:** `ReproEnemyDamage.sh` (the port silos battle): the RC28's weapons have 25 with the table, 10 without, and an RC28 hits Trantigne for 25 instead of 11.

### Double attacks
- **One impact deals the damage:** `attack_effect_start` (`f_004863c0`) calls the weapon's `weapon_hit` (`f_004cf210`, vtable +0xf0) when the effect starts; melee kinds at once. Unless the roll missed (rolled damage +0x1a9c below 0), it lists the units in the hit area (`weapon_targets`, vtable +0xe8) and hits each with the rolled damage (vtable +0xdc, mostly `fighter_hit`, which skips a unit that is away or dead, +0x3114), then varies the damage for a further impact.
- **Two animations strike twice:** Garcia's Short Attack (class 0x65) makes a second impact 19 ticks after the first with `apply` 0, which shows the hit and deals nothing; the Squeaker (class 0x6f, effect kind 0x1b: the impact and a screen shake) makes none for its second strike.
- **Timing from the animation's sounds:** each model's `gfx_3d\<mesh>.ani` (`DATAMINE.md`) lists its animations' frames and the sounds played at given frames, and an attack plays a frame a tick. The Squeaker's `atakL` plays `sqattack.wav` at frames 422 and 449, its impact 2 ticks after the first; Garcia's `atakost` plays `gsword2.wav` and `gsword.wav` at 382 and 408, its second impact on the second sound. A temporary log in `sound_slot_play` (`f_004327f0`) with the tick count shows when sounds start; `Tools/Analysis/Scripts/CropGrid.py` lays saved frames out side by side.
- **Port** (`double_hit.rs`): the first impact deals the rolled damage's larger half; the rest lands at Garcia's own second impact, made a damaging one, or 27 ticks after the Squeaker's first, from the location's tick. Its damage numbers go a line below the first blow's (battle messages: class 0x50925c, y at +0x300 rising a pixel a tick), which have risen too little to clear them. `--original-double-hits` turns it off.
- **Armour counts twice:** a hero's armour and the side or back bonus apply to each blow, so against armour the attack does less in total than one hit (Garcia's 25 against Kevlar's 7: 11 instead of 18). Accepted as a side effect.
- **Checking:** `--level 01__port_barge` (Garcia on the Singing Mutant, 13 + 12) and `--level 04__city_hotelentrance` (the Squeaker on Trantigne, 15 + 15, 120 to 90) with `--input Source/Verify/Inputs/BattleSqueaker.txt`; each blow logs `double hit: …`, `--dump-items` shows the health.

### The item list in columns
- **The original list shows four items with a scroll bar**; the port lays more entries out in columns (`item_list.rs`), built from the game's own sprite.
- **The game shows charges only for the weapon in hand**; the list draws them per cell the same way.
- **Ammo:** the battle panel's weapon slot shows a weapon's ammo (frame 0x2c and the number where the charges go) when its ammo id is above 0; the count is the hero's own stack of that id (`find_owner_item_stack` `f_0047d880`), refreshed every 16th panel update, and keeps its last value when the hero has no stack. The list draws it per weapon cell, 0 without a stack, and leaves the ammo entries out.
- **What the game lists:** `item_list_fill_and_sort` (`f_004b1510`) takes the bag's healing items (kind 0x14), armour (kind 0x1e, the three vests), ammo above 0 and weapons. Each entry's flag is `hero_weapon_listed` (`f_00481f50`): a table of two heroes (Hutchens, id 29, and id 24) with the weapons they can't use (the Uzi, Shotgun, Rocket Launcher, flame and nitrogen throwers, Napalm Launcher, Ion Rifle, Blaster, Time Bomb; the Rifle for Hutchens only). The list marks those with frame 0x2b, and a click only puts them in hand.
- **Armour does nothing from the list:** both use modes (out of battle `f_00450af0`, in battle `f_00453ce0` through `f_0047ba50`) apply only kind 0x14 to a hero; armour is worn only from the inventory screen's armour slot.
- **The give button opens the same list:** `f_004b23d0` (the panel's give button, and two callers outside the panel) opens it and sets `ITEM_PICKING`; the item list button toggles it without. Ammo and armour are listed only while that flag is set, so they can still be given; the weapons the hero can't use are always listed, with their mark, so the player sees them.
- **Making an item in a test:** `--repair-items "FRAME;ammo ci_vest.s HERO 1"` makes any item with `Item_New`; `weapon` (`Weapon_New`) with a non-weapon script fails ("Variable classType not found") and the game quits.
- **Not run:** 3–5 columns, a charge count above 0, the list out of battle, a hero with weapons it can't use (listed with the mark). `items` group (the give list, the plain one, the plain one with two vests, with and without the switch, and 34 entries scrolled a column with the trackpad); `ItemListShot.sh` saves pictures (`SCRIPT=Source/Verify/Inputs/BattleItemListPlain.txt` for the plain one).

### The order of the item lists
- **The game fills both lists from the location's object list** (bag items of the hero, one entry per item id, counted; ammo by its rounds), so within a part the order is the objects', about when each was made or picked up. The battle panel's list (`item_list_fill_and_sort` `f_004b1510`: weapons, ammo with rounds, kinds 0x14 and 0x1e) puts each weapon right before its ammo, then the other ammo, then the rest. The inventory screen fills one tab at a time (`inventory_bag_fill` `f_0042f370`: 0 weapons and ammo with rounds, 1 kinds 0x14 and 0x1e, 2 the rest) into a list of items and a list of counts side by side, and orders only tab 0, the same way. Both run again whenever the list may have changed (the inventory after each drop).
- **Groups:** a template's `classType` is the weapon's class (`attack_kind`), `type` its kind number, `nameID` its item id. Kind 0x14 is every healing item, antidotes included (`hp`, 0 for the gas antidote); 0x1e the three vests. Classes: 10 the melee weapons and 21 the Matches; 11 Grenade and Explosives, 12 Throwing Knife, 15 Molotov, 18 Decoy, 20 the two bottles, 22 and 23 the stun and gas grenades; 8 the one-use strikes (Missile, Thunderbolt, Energy Generator); 9 the Time Bomb; the rest guns (1-3, 5, 13, 14, 16) and charge weapons (4, 6, 7, 19, 24). The Explosives share their class with the Grenade, so `item_order.rs` picks them out by item id.
- **Reordered after the fill** (`item_order.rs`): the item list's entry pointers, the bag's items and counts with the same permutation; a stable sort, so the game's order breaks ties; the ammo of the weapon in the hero's hand comes first. The list's other users (scroll position, clicks, the bag's cells) read the reordered lists.
- **Checking:** `--trace` prints each list's item ids when its order changes (`item order: …`; the game's own with `--original-item-order`); the `items` group checks the battle save's list; `ReproWeapons.sh` with `INPUT=Source/Verify/Inputs/BattleItemListPlain.txt GIVE=900 … --background --deterministic --trace --quit-after-frames 1150` lists every weapon and ammo. The inventory and item list repro scripts click cells by position, so they follow this order.

### Scrolling lists with the trackpad
- **The game reads no scrolling:** its window procedure hands only the messages up to 0x209 to its input queue (`input_message_handler`), so WM_MOUSEWHEEL (0x20a) never reaches it. Its lists move with their scroll bars and keys, and the menus also by hovering.
- **The scroll bar widget** (`scroll_widget_update` `f_004aea50`; every one is vertical): a click on the track, or within 16 pixels of it, moves the position a step (1; the port's item grid: a column) toward the click, the handle drags, the up and down keys move the handle 10 pixels. Its users: the inventory's bag (two columns of eight cells 46 high, filled down the first and on into the second, so a step moves every entry one cell), the weapon skills popup (three rows 69 apart; in the inventory screen too, beside the bag), the battle summary (three heroes 102 apart) and the item list.
- **Menus** (`main_menu_update` `f_00415ad0`): a menu shows its rows from its first one shown; the up and down keys move the selection, wrapping round, and the rows with it; the selection notifier (`f_00415a50`) runs first in every tick. A selected first or last row shown that is also under the mouse scrolls the list on by itself (a timer from 1.0, down 0.15 a tick: a row every 7 ticks), but not at the list's own ends.
- **Here** (`scroll_pan.rs`): the trackpad's movement in the game's pixels (the window's, by the picture's scale) or a wheel's lines (a row each) wait for the next tick, which hands them to the list under the mouse, or drops them. The list moves a row per row's height, so it follows the fingers in whole rows; a menu's selection is kept off the first and last rows shown, or the game's hover timer above would scroll the list back.
- **Check:** the `items` group (`ScrollPanels.txt`: the load menu, the bag and the item list, with 32 weapons from `--repair-items`); `--trace` prints each move (`scroll pan: …`); a unit test turns a wheel's lines into rows (`input.rs`). Not run: the weapon skills popup with more than three rows (the battle save's heroes have no skills yet), the battle summary scrolled (three heroes fit), a real trackpad or wheel (scripts give pixels): check them on screen.

### The item list across a hero change
- **The game always closes the item list on a hero change** (other popups are reopened for the new hero); the port keeps it open and refills it (`panel_hero.rs`). Repro: `ItemListSwitch.txt`.

### Item tooltips
- **The game's tooltip is one line:** name, plus healing amount or weapon level. Damage and armour percentages exist only in the inventory's item box; the port adds them (`item_tooltip.rs`). The game's text has only `<yellow>` and `<cyan>` colour tags.
- **Not run:** a weapon without a level, the clamp at the right/bottom edges.

### Weapon badges on item pictures
- **The game draws an item's picture** with `fit_sprite_in_rect` (`f_0047d7b0`) into fixed rectangles: the inventory screen's hand slot and its 16 bag cells (entries from the bag's scroll position on), the battle panel's weapon slot (with no weapon, the panel's own empty picture). The badges (`item_badges.rs`) are drawn in that call, so they follow the panel when it is moved or scaled in a wide frame and stay under the dragged item and the tooltip. The item list draws them itself.
- **Free corners:** the badges use the ammo number's font (2): the damage over the middle of the ammo icon, the level at the ammo number's height; the bag and the list show stack counts at the upper right, the panel and the list ammo or charges at the lower left; the panel's "can't use" mark (frame 0x2b) is drawn over the badges.
- **The level text is the game's** string 0x241 ("Lv." in English, "Poz." in Polish). A weapon with damage 0 (one in the battle save's bag) gets no damage badge.
- **The game counts only the bag:** `item_list_fill_and_sort` (`f_004b1510`) counts items with place 1 (bag) by id (ammo by their counts), and the hand slots show no count. The badges' hand count adds the hand's item to the bag's of its id. The bag never holds the hand's item.
- **Not seen:** the armour slot (no stats), the chest screen (`f_00456c60`, not badged), bag entries past the first column. `ItemBadgesShot.sh` saves pictures.

### Quick save and quick load
- **The game has a debug quick save** (`game1.sav`) only behind the debug flag; not used (`quick_save.rs` adds slot 31).
- **The save thumbnail exists only while the menu is up**, and so does the menu font; quick save captures/creates them itself. The menu font has lowercase letters only.
- **Not determined:** which condition refuses F5 in the first battle. **Not seen:** real-keyboard keys, quick load in battle. Repro: `ReproQuickSave.sh`, `QuickBattle.txt`.

### Items: the game's item objects
- **The level's object list holds every object type**, not only items; check the "is an item" method before reading item fields.
- **Using ammo never deletes the stack** (stops at 0); a thrown weapon deletes itself and equips another of the same id.
- **Moving counts between heroes does nothing if either side lacks a stack.**
- Study tools: `Tools/Analysis/Scripts/CompareItems.py`, `ItemsByOwner.py`, `Tools/Analysis/Ghidra/Scripts/FindFieldUse.java`.

### Ammo taken from a chest
- **Original bug:** taking ammo from a chest adds it to the hero's existing stack of that id and deletes the chest item either way, so ammo the hero has no stack for is lost. The port routes such items through the normal ownership path (`chest_take.rs`). Every hero's starting gear holds a stack of every ammo id (`DATAMINE.md`, "Ammo"), so the bug needs Medusa (who owns only her attacks) or a stack lost another way. Repro: `ReproChest.sh` (`--level 01_port_store`, Sullivan's rifle and Uzi stacks deleted with `--repair-items`, then the store's chest: four rifle ammo items and one Uzi ammo).
- **Not determined:** how Cole's darts stack vanished from the save where this was found; a likely cause, not tested, is the inventory bug below followed by a location change.

### Items of heroes who leave or die
- **The game drops a leaving hero's items**; the port gives them to the leader (`party.rs`). It does not repair saves where a hero already left (`save_repair.rs` can).
- **Medusa has nothing to give:** only her own attacks.
- **Death is a deletion, not a departure:** scripts `DELETEOBJECT` the hero; the party flag stays 0. A level load does not go through the removal path. Repro: `ReproParty.sh` (Ovitz leaves in 01_port), `ReproMacFadden.sh` (MacFadden joins and is deleted in 02_serwers); both start from `--level` and act with `--repair-items` as the script commands do.
- **Not determined:** items found owned but at place 0 and position 0,0,0, which vanish at the next location change; one known cause is below, `Item_SetPlace` is another candidate.

### An item held on the mouse when the inventory closes
- **Original bug:** closing the inventory (Escape) with an item on the mouse leaves it at place 0, lost; the port puts it back in the bag (`inventory_close.rs`). Repro: `INPUT=Source/Verify/Inputs/InventoryEscape.txt Source/Verify/Repro/ReproBattle.sh --background --deterministic --quit-after-frames 420 --dump-items 415 [--original-inventory]` (from the battle save: Cole's pistol picked up, then Escape); fixed: the log line and the pistol at place 1; original: no line, place 0.

### The observatory's Stun Gun
- **The game has two Stun Guns:** the port chief's safe (`01_port_chief`, `sejf_are.are`) and chest `box01_observatory_itm.itm` in `03_museum_observator` (`DATAMINE.md`, "Weapons"). A chest's `init` names its rows (`itm_1`…, a row's instance names joined by commas, `cnt_itm` rows) and `post_init_box` makes the items (`Weapon_New`, `Item_New`).
- **How the hook sees script files:** `script_preprocess_file` gets a location's own file as `name?location` (`box01_observatory_itm.itm?03_museum_observator`, also a template made by `Weapon_New`, `cw_shocker.s?03_museum_observator`), an `#include`d one as its bare name (`ci_box.s`).
- **When the chest is made,** the carried heroes and their items are already objects of the level, the heroes with their party flags, but the party list (`PARTY`) is still empty: it is rebuilt after the level's objects. So the party is judged by the heroes' flags.
- **Port** (`stun_guns.rs`, chained in front of enemy_damage.rs on the same hook): when a hero with party flag 0 owns an undeleted Stun Gun (item id 52), the chest's row and its `Weapon_New` line are rewritten after the original appends the file: one stack of darts (`03mob_darts1`, 5). Logs `gorky17: stun guns: …` either way. `--original-stun-guns` keeps the Stun Gun.
- **Saves from before:** `Tools/RepairSaveStunGun.sh SAVES` takes `03mob_shocker01` out of the newest save and adds 5 to its owner's darts (`save_repair.rs`, `replace`), then quick-saves to slot 31; the Stun Gun must be in the bag, not in a hand. Checked on a copy of a museum save (Trantigne's, darts 3 to 8; a second run finds nothing to replace).
- **Checked:** `--level 03_museum_observator` (a new game's party, no Stun Gun) logs "the party has none" and the chest makes `03mob_shocker01` (`--dump-items`); with the condition forced in a temporary build, it makes `03mob_darts1` (count 5) and no Stun Gun. Unit test: the rewrite.
- **Not run end to end:** reaching the observatory with a Stun Gun needs a save or a playthrough. `--level` starts a new game; the Stinger's battle reached by `--level` stays on its grid after the summary (no level to return to); in `03_museum_oldship` the one exit marker on screen leads to `03_museum`.

### Using items one after another
- **The original ends use mode after each item** (each bandage is its own object); out of battle the port picks up the next of the same id (`item_reuse.rs`). Repro: `ReproItemReuse.sh`.
- **Battles keep the original:** a use is the hero's turn action; chaining would allow every item in one turn.

### Healing items
- **What a use does** (`hero_apply_healing_item` `f_0048ff50`, on the target hero, with the item and its user; `use_healing_item` `f_0047b900` then uses the item up whatever happened): nothing at all when the item's healing value (`hp` in its script) is 0. Otherwise, by item id: 1044 (combat gas antidote) clears the poisoned count and heals nothing; 1047 (tranquilizer antidote) clears tranquilized and heals nothing (its `hp = 10` only gets it past the check); 83 (painkillers) clears enraged and 1043 (pills, "a medical agent with a side effect") sets it to 2, both then heal; 1049 (the cut unknown drug) acts as 1043, 1044, 1045 or 1047 at random; every other item heals by its value, plus ceil(value × 0.15) when the user's id is 0x18 (MacFadden: the C runtime's `ceil`, op code 0xc, then truncated), capped at the maximum. `use_healing_item` (cdecl: user, target, item) then unequips the item from the user only, so an item in another hero's bag is used up where it lies.
- **The kind 0x14 items** (`HealingItems.py`, checked in `RunReports.sh`): food (id 69) 20, adhesive tape (72) 30, bandage (71) 35, painkillers (83) 10, crazy tablets (1042) 40, healing ointment (1045) 50, medical kit (1048) 80, pills (1043) 100, unknown drug (1049) 120, gas antidote (1044) 0, tranquilizer antidote (1047) 10. Hero ids: Sullivan 20, Ovitz 21, Trantigne 22, BT 23, MacFadden 24, Slavsky 26, Kozov 27, Hutchens 29.
- **The gas antidote does nothing in the original:** its script (`ci_gas_antidotes.s`) sets `hp = 0`, so its case never runs, though its description says it removes gas poisoning. The count it clears is the one gas grenades and the Invisible's attack start (`fighter_start_state` kind 3). A second poisoned count (kind 8, also labelled "poisoned") is started only by the hit method of attack class 125, which no template uses; the antidote leaves it.
- **Port** (`gas_antidote.rs`): the antidote's value is 1 during the original's call and 0 again after it, so the game's own case runs: the poison is cleared and nothing is healed. The script's value stays 0. Checking: `ReproGasAntidote.sh` (Sullivan poisoned and given an antidote with `--repair-items`, then the antidote used on him in the first battle); the fix logs `gas antidote: sullivan poisoned 3 -> 0` and the label is gone; with `--original-gas-antidote` he stays poisoned. Both use the antidote up.

### The panel's buttons
- **15 buttons** (rectangles at 0x52b388, moved to the panel's place at its init): 0 inventory, 1 give, 2 the weapon slot, 3 the item list, 4 push, 5 defend, 6-11 the party's places, 12 end of turn, 13 weapon skills, 14 character stats. `battle_panel_update` hovers (0x52b380, with the button's tooltip, string.tab 502-511) and presses (0x52b384) only the buttons `panel_button_available` (`f_004b18a0`) offers, and acts on release; `battle_panel_draw` draws a pressed one's frame (game_box.spr 35-42; 38 the push, at the rectangle + 4, 1).
- **Shutters:** a table at 0x6c6038 (28 bytes a button: sprite set, closed flag, open and closed frame, place, current frame as a float); each tick a shutter moves a frame toward closed (9) or open (4) by the button's availability, and the draw puts it over the button last. Out of battle 4, 5 and 12 are never offered, so their shutters stay shut.
- **Keys:** the battle's normal mode (`f_00455340`) acts for buttons 0, 1, 5 and 4 on game keys 0x69, 0x67, 0x64 and 0x70 (by their numbers likely I, G, D, P; not tried), each only when offered; the walk mode's keys (`f_00451510`) have only those of 0 and 1, so the push has no key out of battle.
- **The push button's face** in the panel picture (frame 0) is x 190-219, y 22-60 (a 1-pixel bevel around a dark green field); its icon covers x 192-215, y 29-57. The pressed frame is a render of its own, not a shifted copy.
- **Port** (`walk_heal.rs`): out of battle button 4 is a heal button, offered while its plan heals anyone (the plan and the drawing: the module's header). Its face is the release's own push face with the icon patched out (fixed coordinates in game_box.spr), with a raised cross drawn on it. Checking: `ReproWalkHeal.sh` (`hurt 60` leaves Sullivan 70/130, Ovitz 90/150, Trantigne 60/120, then a click: 6 items, +170 HP, Trantigne two tapes to 120, Sullivan and Ovitz a bandage and a food each to 125 and 145, the most the bag can heal without waste; the shutter shuts once nothing more fits; nothing with `--original-push-button`). The centred and scaled panels at 854 were looked at once (WalkHeal.txt with the button at 310,450 and 288,444). Unverified: MacFadden's bonus in play, and other releases' pictures (only the Polish release has been seen).

### The interface panel after a hidden state
- **The game re-shows the panel (Space toggles it) almost never**, so an accidental hide persists everywhere; the port shows it again when a battle or cutscene starts/ends and after every load (`hud_restore.rs`). Repro: `ReproHud.sh`. Not seen: a cutscene start or end.

### The fade after a battle
- **The fade after a battle copies a frame that already has the widescreen panel in it**, so the separate panel layer must be dropped for fade frames (`widescreen.rs`).
- **A location change must be a camera cut** of both position and zoom, or the previous location's zoom is blended in (`camera.rs`).
- **The game's MMX cross-fade is slightly off** (blue one step high on every 5th step); left as is.
- Repro: `WideVictory.txt` with `ReproBattle.sh`; `PrintBrightness.py`.

### Inventory screen redraws
- **The inventory repaints only changed pixels**, at 30 fps while flipping at 60; filtered output must repaint neighbours as far as the filter reads, or tooltip and drag fringes stay behind (`render/renderer.rs`).
- **Check:** `Tools/Analysis/Scripts/CheckTwin.py` compares a saved twin (`frame_N_full.bmp`) with its game picture scaled by the sharp filter; a drag of `InventoryDrag.txt` leaves no stale pixel, in widescreen and in real time too.

### Blood from a hit
- **The game's rand() sequence also decides hits**, so the original particle init must still run; the extra drops use our own generator (`blood.rs`).
- **Fade timing is shared by all particle systems**, so it is changed only while a hit's particles tick or draw.
- Repro: `ReproBlood.sh`; the `rocket` group.

### Enemy turn pauses
- **The original waits on fixed countdowns** in the enemies' turn (`enemy_turn_update` `f_00498650`, once per tick from `enemy_turn_mode_update` `f_00454c80`), ticks at 30 a second: 80 at the turn's start while "Enemy Turn" shows (0x6c4ea0; 90 after a spawning unit's turn), 80 after an enemy whose plan ends in an attack (0x6c4ea4, set by `enemy_plan` `f_00498d30`), 60 after each start- or end-of-turn effect on a unit (0x6c4ebc). Before an attack the enemy queues two wait actions, kind 0x32 (15 ticks) then 0x33 (45, the camera on the attacker and the target), counting down its +0x32bc. Between enemies it otherwise moves on the tick the last one's busy countdown (`unit_busy`, +0x319c) ends.
- **Not pauses:** walking (action 0x11), turning (0x12) and the attack itself (0x16: a countdown of its animation's length, the hit and the damage inside it) are animation time.
- **Port** (`enemy_turn.rs`): each countdown is cut to a share of its length (33% by default, at least 1 tick; the pause after an attacking enemy is removed by default, so the next enemy starts on the next tick as after any other enemy) on the first tick after the game sets it; the acting enemy's counter only while its action is 0x32 or 0x33, so heroes' actions keep their timing.
- **Checking:** each cut logs `enemy turn: pause …`; run `--level 04__city_hotelentrance --skip-intro-videos --input Source/Verify/Inputs/BattleSqueaker.txt` with and without `--original-enemy-pauses`. `--enemy-pauses PERCENT` sets the share, `--enemy-gap PERCENT` the one after an attacking enemy. The original also starts the next enemy at once after an attack when that pause is not set, with the damage number still fading.
- **Not checked on screen.**

### Turning
- **The original:** a character's angle moves toward its target by a fixed step each tick, the script property rotSpeed (read through a pointer at +0x24578; the step and the target at +0x31d8 and +0x31d4, the step's sign the shorter way round). A turn on the spot (action 0x12) is queued before every attack, among others; a walk step (0x11) sets a turn toward its next square and turns while it moves. Both step through `character_turn_step` (`f_00424d30`), which snaps to the target once it is within one step. In the hotel entrance's battle the characters' rotSpeed is 0.1 or 0.18 radians a tick: a half turn takes 31 or 17 ticks.
- **Port** (`turn_speed.rs`): in a battle the step is scaled for each call (150% by default), so the snap works as before. The enemies' turns gain little (a 514-tick turn becomes 502), as their turns mostly overlap their walks; the gain is in the turns on the spot before an attack. Out of battle the original speed stays.
- **Checking:** each turn on the spot logs `turn speed: …`; the run of "Enemy turn pauses" with and without `--original-enemy-pauses`. Not checked on screen: how the model's turning animation looks cut shorter.

### Deaths in the enemies' turn
- **A death in the original** (`fighter_death` `f_00490570` → `character_die` `f_00425340`): the unit is marked dead at once (+0x3114, the bridge's `away`) and is off the battle grid from the same tick (its tile reads -1,-1 and no square holds it; its screen rectangle is still worked out), and an enemy's death checks for the battle's end there and then (victory_begin when no enemy is left alive), so the last kill's victory never waits for the body. The dead unit's action queue then plays the animation "death" (kind 0x13), waits for its end (0x1b), waits the tuning variable actor_fade_delay's ticks (`ACTION_WAIT`), and starts the fade (`ACTION_START_FADE`, 0x2c, done at once). From then on `character_update` (`f_004262d0`) takes fighter_fade_speed from the fade counter +0x311c (255 down to 0, the body's alpha, drawn only in the late pass) each tick and at 0 sets the object's +0x60, which takes it out of the location. Both variables come from `adjust.kdt`.
- **What waits:** not the heroes. An attacker's busy countdown (`unit_busy`) ends after its own attack whatever happens to the target, so the player can act while the body still falls. The enemies' turn does: its two effect phases (`enemy_turn_update` `f_00498650`: start-of-turn effects on the enemies, then end-of-turn ones on the heroes: poison, burning) set ACTING_ENEMY to the unit whose effect shows and return early while that unit is dead. Only `fighter_tick` (`f_0048e970`) clears it, on the tick its +0x60 is set, so every unit an effect kills holds the turn through its animation, actor_fade_delay and the whole fade; the main phase (an enemy's own moves and attacks) lets a dead acting enemy go at once.
- **Port** (`death_wait.rs`, called first from the hook on `enemy_turn_mode_update`): a dead ACTING_ENEMY is cleared once its death animation is over (its step is the `ACTION_WAIT` before `ACTION_START_FADE`, the fade has started, or its queue is empty), as `fighter_tick` would at the fade's end. The turn moves to the next effect while the body waits and fades on its own. `--original-death-wait` keeps the original.
- **Checking:** `--level 04__city_hotelentrance --skip-intro-videos --deterministic --input Source/Verify/Inputs/BattlePoisonDeaths.txt --trace` (the console's `weaken poison` kills every enemy by poison at the start of their turn): each death logs `death wait: NAME fallen` on the tick its animation ends, and the next effect follows two frames later; with `--original-death-wait` it follows the end of the fade. A screen saved during the next effect shows the last body still fading.
- **Poison without a poisoner:** a fighter's +0x248d8 (who started its last state, `Character::state_attacker`) is not set before a state starts, and a state's fatal damage calls a method on it, so setting a state's turns by hand without it crashes; `weaken poison` clears it.

### Simultaneous enemy moves
- **The original's main phase** (`enemy_turn_update`): when no enemy acts it lists the enemies in play whose turn's action (`acted`) is not done (classes of kind 0xb and 0xc act twice: 2 after the first), takes the first, plans it (`enemy_plan`, `enemy_plan_commit`) and waits until its busy countdown (`unit_busy`) ends before it lists them again. After the last it runs the level's `CombatEnemiesAppear`, the enemies appearing, and the end-of-turn effects on the heroes.
- **The commit settles the whole plan before any of it plays.** The queue it fills: kind 1 (`queue_running`, busy held at 3), 0x31, one walk step a square (`ACTION_WALK`, a world point); at the attack's step `ACTION_PLACE` (the attack square), the enemy put there on the grid at once, the waits 0x32 and 0x33, `attack_start` (the roll, the turn and the animation) and `ACTION_AWAIT_COUNTERS`; at the end `ACTION_PLACE` (the last square) and kind 2. The grid never follows the walk itself. The attack can come before the walk's end (the Squeakers and the Reverend Insect attack, then walk on).
- **What a plan reads:** the units on the grid, the heroes' threat maps and the attacks' damage, with the museum terminal (class 5) counted twice; not health or states (`enemy_plan_score`). So an earlier enemy's attack changes a later plan only through a death, a unit leaving or entering the grid (a barrel, a spawn), or a state that stops an enemy acting.
- **Counter-attacks** (`fighter_take_hit`): a hero hit for damage above 0 while ENEMY_MAIN_PHASE is set, holding a weapon (vtable 0x6c; not the item ids 0x21, 0x22, 0x2d, 0x34, 0x37, 0x401, 0x407) and able to attack (`unit_can_attack`: no attackLock, not frozen or tranquilized), counters when `rand() % 1000` is at most 10 × `counterAttack` (10 for Sullivan, Trantigne and Ovitz, 5 for the other heroes' scripts). It sets `counter_pending` and counts COUNTER_REQUESTS; the attack's `ACTION_AWAIT_COUNTERS` then sets COUNTERS_DUE and waits; the main phase hands each hero over (`counter_attack_start`: its "defend_end" animation, then the aim mode with its weapon or fists) and the player picks the target. A hit that lands while the turn is outside the main phase rolls nothing: in the original, the pause after an attacking enemy (0x6c4ea4) is such a time. The `--level` party holds nothing, so no hero counters there unless given a weapon (`--repair-items "900;equip cw_axe.s Sullivan"`).
- **The overlays** (`battle_overlays_draw`, from the battle's draw): the commit fills one list each: the move range from the enemy's square, and at the attack square the attack's reach, the attacker's squares and the hit area (the planner overwrites the area while it searches). The queued steps switch them: 0x31 the move range, 0x32 the reach and the attacker's squares (move range off), 0x33 the hit area too, both off when its 45-tick wait ends.
- **Commits of their own:** three fighter classes (vtables 0x50d290 the Messiah, 0x50d378 the Schizo, 0x50d718 the Puppet, each a single boss of one battle) have their own vtable 0xe4 commit instead of `enemy_plan_commit`: 0x4df8e0 queues an "atakB" animation after the attack, 0x4e0d70 can queue two attacks, 0x4e17b0 puts the enemy on its last square at the commit and queues no last `ACTION_PLACE`.
- **Enemies appearing:** the level's `CombatEnemiesAppear` calls `AIEnemyAppear(name, from x, y, to x, y)` (`appear_pending`, `appear_x`, `appear_y`); the turn queues one enemy's walk in a tick (one walk step along the whole way, then "appearEnd"), puts it on its target square at once, and waits until no enemy or hero is busy before the next; `CombatEnemiesAppearEnd` follows the last. The entry square can be off the grid (-2, -5).
- **Start- and end-of-turn effects** (f_004903d0 with 1): one shows when poisoned, `poisoned_too` (5, 10 or 15 health by level) or burning (20) is above 0.
- **Port** (`enemy_moves.rs`): after each commit the plan is noted and the enemy put on its last square (an attack before the walk's end has its queued `ACTION_PLACE` moved there), and `unit_busy` tells the turn the acting enemy is free, so the next enemy is planned against where the others will stand. The counter-attack roll of each hero in the hit area that the game would roll for (the weapon and ability tests above) is made at the commit and handed back by the `rand` hook at `COUNTER_ROLL`; a hero without them holds nothing back. An enemy whose last squares are in the hit area of an earlier attack still to play stays on its first square instead and is a barrier: the hit takes whoever stands on the area's squares when it lands, so it would be hit (and frozen, say) before it has walked in, then slide there. A plan is a barrier, holding the planning until it is over, when its attack may kill (health at most 1.2 × the roll + 8, × 1.5 frozen: armour and defending left out), hits a unit that is not a hero (an enemy, a barrel, itself), brings a counter-attack, or the enemy acts again. `unit_action_start` holds the first walk step while an earlier plan's way (or a walking later one's) crosses it, an attack under way covers it, or it ends on an earlier attack's squares (the attacker's square, the hit area, the line between); and the attack's first wait while an earlier attack is not over or a walking enemy's way crosses its squares (an enemy stopped at an attack in the middle of its walk is not walking: it waits for this one); a barrier attack waits for every other plan to end. Walks and attacks overlap wherever their squares do not cross: making walks wait for attacks made the turns about a third longer. Ways count the squares a unit covers; a one-square unit's diagonal step passes a unit standing on its corner (the game's paths do that too: a plan's path cuts past enemies already on their squares), and only two diagonal steps crossing one block make a wait; a bigger unit's diagonal step also takes its two corner squares. The main phase stays open while plans play (else hits would roll no counter and a due one would never be handed over). While more enemies are to appear, the ones walking in are not waited for, their ways kept apart the same way. A shown effect's pause is cut to a tick while another unit of the phase has one due, and a unit it killed falls on its own. The camera (`enemy_turn_camera`) eases between the attacker and the target while an attack plays, else follows the first walking enemy. A walk that is clear while others walk starts after a stagger of 0 to 8 ticks (a hash of the plan's order, not `rand`), so the enemies do not move in step. Each plan keeps its commit's lists; the overlays' draw shows the union of the move ranges of the plans walking up to their attack (none after it, as the game's 0x32 switches it off) and the lists of the attack in its waits 0x32 and 0x33, whose squares are taken out of the move ranges (the game draws the move range last, over the others), then puts the game's lists and switch back. An enemy of a class with its own commit is not planned while other plans play (the turn holds its main phase), and the turn waits for it as the original does.
- **Checking:** each plan, hold, release and turn length is logged (`enemy moves: …`; `the enemies' turn took N ticks` with `--original-enemy-moves` too). `--level 04__city_hotelentrance --skip-intro-videos --deterministic --input Source/Verify/Inputs/BattleSqueaker.txt --quit-after-frames 11000`: the turns after the first take 243, 426 and 514 ticks instead of 433, 729 and 870; in the last, the weakened Trantigne makes the Squeakers' attacks barriers. `03__museum_monuments` (two Siners walk in together), `03__museum_fatman`, `01__port_silos`, `03__museum_monitor`, `01__port_barge` run through. `BattlePoisonDeaths.txt` shows the five poison deaths together. In `05__lab_incubus` (frames 16000), a Reverend Insect planned to end in the Incubus's hit area waits on its square until that attack is over. `--save-screens` from frame 2540 of the hotel run shows the walking enemies' move ranges together; around frame 4325, a Squeaker's reach, squares and hit area. With `--repair-items "900;equip cw_axe.s Sullivan;equip cw_crowbar.s Trantigne;equip cw_hammer.s Ovitz"` the hits on Trantigne take the rolls made at the commit; with every roll forced to 0 (a local build) the attack waited for the other plans, the counter-attack started, and the turn went on after it.
- **Limits:** not checked on screen (the camera shows one unit or one attack, not the group). The random numbers come in another order than the original's (the counter rolls, the animations overlapping), so a deterministic run plays differently. Explosions beyond the hit area (a barrel's) are not reserved, but a barrel in the area makes a barrier. A state an earlier attack starts on a hero is not seen by a later plan's threat map. A turn with weakened heroes falls back to one enemy at a time, and so does a turn with an enemy of a class with its own commit (which battles have them is not known).

### Enemy AI
- **No rules, only a score:** `enemy_plan` (`f_00498d30`) tries every path the enemy's walk range allows (step 1.0 straight, 1.5 diagonal, standing still included; `enemy_plan_step` `f_00498ed0`), scores the square each path ends on (`enemy_plan_score` `f_00499170`, or a class's copy) and keeps the best; a tie goes to the shorter path. If the winning square has an attack, the enemy attacks after the walk.
- **Score** = aicAttack × best attack − aicDefense × threat ∓ aicPlayerDist × walking distance to the nearest hero.
  - **Best attack:** over the enemy's attack patterns from that square, the hit cells summed: a hero (`is_hero`, so the `.hro` allies such as Hutchens too) counts (strength + 5) × the cell's weight, doubled for a hero in state 5; any other unit counts −5 times that (no friendly fire); the `aiTarget` hero in mode 1 counts 100 times. Scored only when the enemy can attack (no `attackLock`, not frozen or tranquilized) and is not heading to a Decoy (below).
  - **The Decoy stops attacks:** at each enemy turn the game lists the grid's units of type 0x1d (vtable +0x2c), which only the Decoy's `Distractor` is, as points to go to (`GOAL_POINT_COUNT`). A fighter's `heading_to_points` is set when it is put in the object list (`fighter_start` `f_0048e840`, vtable +0x20; its constructor clears it), so while a Distractor stands, an enemy that has not reached it scores no attack at all and walks to it (the distance to the nearest one weighs 10000 times as much). `enemy_plan` first clears the flag for an enemy that resists distraction (bestiary resistance 3, the script's `prDist`; the check is `bestiary_reveal`, so it floats "Osłona przed wabikami" over the enemy (in the original only the first time per kind) and the card's icon follows: set for the Squeaker, Lilith, Lucy, the Harvester, the Invisible, the Stinger, the Incubus, the SmokeRider, the Guard, Fatman, Grandma, the Judge, the cripple and the children, Medusa and the bosses; not for the Garcia, Hound, Headnail, Jet Elmer, Cutter Pill, Fang, Hornet, Needle, Pain God, RC28, Reverend Insect, Siner, Sister of Mercy, Sphinx or the soldiers), and the commit clears it when the nearest Distractor is within one square of the enemy's first square (walking distance below 2), so an enemy that starts its turn beside a Decoy spends that turn on the Decoy and attacks from the next. `hero_turn_reset` (`f_0048f6f0`, at the heroes' turn starts) sets it again only on the party, so each enemy follows a Decoy at most once a battle.
  - **Where the Decoy fails in the original:** with no free way to any Distractor from a square (other units around it or in a passage) `path_distance` gives -1 and the square counts 100, so when no square has a way the pull is gone and, with no attack scored, the threat alone moves the enemy (it backs off or shuffles). The pull is aicPlayerDist × distance × -10000 in 32 bits: with the Hornet's aicPlayerDist 3000 a no-way square's 100 overflows to a large positive score, so a lured Hornet prefers squares with no way to the Decoy. The 13 classes with their own score (vtable 0xe0, such as `garcia_plan_score` `f_004dfe40`; `character_create` picks them by `classType`) never read the flag or the points, so they ignore the Decoy; all of them resist it but the Garcia's (`classType` 1, class 0x50de58: the shared fighter class with its own destructor and a score that picks the short or long attack by its health), so a lured Garcia shows no immunity and attacks as usual. The Garcia's copy also lacks the shared score's + 5 on a hero's strength and its doubling for a hero in state 5. Seen in `01__port_park` (`BattleDecoyPull.txt` with `--original-decoy`).
  - **Threat:** per hero, for every cell, how hard that hero could hit it next turn after walking (`hero_threat_map` for each hero, max per cell, one layer per hero, up to 32); the score sums the layers (`threat_at`).
  - **Distance:** a breadth-first walk to a cell next to the hero (`path_distance`, through `grid_cell_free`: floor with nobody on it); no path counts 100. **Its sign flips:** with no attack it is subtracted (move closer), with an attack it is added, so an attacker picks the attack square farthest from the heroes.
- **Per-monster script variables** (each monster's `.ss` in `other.dat`): `aicAttack`, `aicDefense`, `aicPlayerDist`, `aicGuardDist`; `aiMode` 0 hunts the nearest hero, 1 only `aiTarget`, 2 stands still (no plan at all), 3 guards `aiGuardX`/`aiGuardY` (distance to that point × aicGuardDist instead of the heroes'); `moveLock` stops the walk search, `attackLock` the attack scoring. Most monsters use 2/10/100 (defense/attack/player distance); the Kozov, NATO and Specnaz soldiers 20/100/100.
- **Why distant enemies back off:** out of attack range only threat and distance count, and squares several heroes can reach next turn cost more than many steps of distance earn, so the best square is often outside the heroes' reach, away from the fight. The same happens when no hero can be reached (every square's distance is 100), which other units standing in the way cause: the distance walk treats any occupied cell as a wall.
- **Read from Ghidra's decompilation and the scripts;** the port's logs confirm the search, the weights and that other units block the distance walk (in the hotel entrance's battle most enemies had no free way to any hero).
- **Port** (`enemy_ai.rs`): when the plan has no attack, the game's own search (`enemy_plan_step`) runs again before `enemy_plan_commit` queues the plan, with the threat capped at one square of distance (aicPlayerDist / aicDefense), aicAttack ×100 (any attack wins), and a hero with no free way measured through the heroes and enemies (`grid_cell_free` lets fighters through; crates and walls still block) + 2, else straight + 10. The plan is kept when it attacks, in aiMode 2 and 3, or with moveLock. The game's pause after an attacking enemy is set as `enemy_plan` would.
- **Port, the Decoy** (`enemy_ai.rs`): a lured enemy (`heading_to_points` while a Distractor stands; aiMode 0, 1 or 3, no moveLock) gets the same second search, its way to the Decoy always measured through the heroes and enemies (`grid_cell_free` lets fighters through; walls and crates still block), with no margin, else straight + 10: the Decoy lures for one turn, so a lured enemy takes the short way and stops behind the units in it rather than walk a long way round. The threat cap and attack boost apply only when the enemy AI change is on. A Garcia's search runs with the shared fighter class's vtable on the unit (`Unit::with_shared_score`, only for a class that differs from it in the score and the destructor alone), so `enemy_plan_score` scores it and the Decoy holds it. After the commit the plan's last step (`ACTION_RUN_END`) becomes an `ACTION_TURN` to the nearest Distractor (angle atan2 of the world y and x differences from the last walk step's point, as a walk step faces; the turn's angle is the queued step's float at +4) and a new `ACTION_RUN_END` follows it, so a lured enemy that stops short still faces the Decoy (a walk otherwise ends facing its last step). **The Decoy lures for one enemies' turn:** the game lets an enemy go only when its walking distance to the Decoy is below 2 (the commit's check) and the Distractor has no lifetime (`ft_distractor.ss`: 1000 health, an empty update), so one whose way stays blocked would never attack again, and the item is back in the bag for every battle. Once let go, an enemy follows no later Decoy in that battle (only the heroes get the flag again), so a Decoy placed beside an enemy (as beside a hero in melee) loses that enemy for every later one; after the commit of a lured enemy's plan the flag is set again, and the expiry is the only release. At the start of `enemy_turn_end` each Distractor in the goal list is taken off the grid (`unit_grid_remove`), set away and given `ACTION_START_FADE`: the fade counts down only for a character both away and fading (`character_update`), then marks it deleted and the location tick removes it; GOAL_POINT_COUNT is set to 0. The rings around the Decoy are an effect of their own (sprite "disturb", made on the tile by the throw, not by the Distractor): every 32 ticks a ring starts in a free slot (5), grows and fades, and the effect never ends by itself, so it outlives the Distractor; the nearest to each Distractor is marked (a high bit in its tick count) and its hooked tick then starts no new ring and deletes it once the growing ones have ended. An enemy that acts twice stays lured for both actions. The item stays disabled until the battle ends, as the game keeps it. `--original-decoy` turns all of this off, with the Decoy's click check (empty_attack.rs).
- **Checking:** each second search logs `enemy ai: … -> …` (`lured` for a lured enemy); run `--level 04__city_hotelentrance --skip-intro-videos --input Source/Verify/Inputs/BattleSqueaker.txt` with and without `--original-enemy-ai`. The `aim` group places three Decoys in `01__port_park` in three turns (`BattleDecoyPull.txt`): a Hornet walks to the first, another waits behind the units in its way and then stands beside the second (without the flag set again it attacks in the third's turn), a Garcia comes near without attacking and every lured plan ends turning to the Decoy (`turns to the Decoy`, 18 in all); at each turn's end the Decoy fades out (`has had its turn`), its rings die out (`have died out`) and after the third they fight; with `--original-decoy` a Hornet walks away and the Garcia and, from the third turn, the other Hornet attack. Its screens (`--save-screens`) show the lured enemies facing the Decoy; `--dump-items` showed the Distractor gone from the object list after the fade.

### Enemy health
- **Health is script data:** a fighter's health and maximum are its script variables `hp` and `max_hp` (the fighter constructor `f_0048e0a0` binds +0x248a8 and +0x248ac to them), set by its template (`ft_*.ss`, included in the `init` of its `.ftr` or `.hro`) when the battle's level loads. Nothing else in the scripts reads or sets an enemy's health. A `.hro` may set its own after the template (the wounded Lamare of the last battle: 30 of 100).
- **Boss fights are marked by the game:** every level has the script variable `bossmonsterLevel` (the level constructor `level_init` `f_004b4620` binds it at +0x394, a pointer); the `.lev` init of 10 battles sets it to 1 (`DATAMINE.md`, "Combat encounters"), and `change_location` picks the boss music by it. The last battle (`05__lab_thelastbattle`, Mutated Dobrovsky) does not set it.
- **No saving in a battle:** the Escape menu offers "save" only outside battles, so a battle always starts from its level's files. `enemy_turn_start` (`f_00498310`, cdecl, one byte) is called with its opening flag only in some battles (not in the first or the Stinger's), so it is no battle-start signal. A level's objects are made right after `level_init`, before the location's next tick.
- **Characters met earlier are carried:** every hero and character the party has met (the party, and those met but not in it: Kozov, BT, Slavsky and Medusa in the museum) is carried from location to location as the same object with its health, together with the items in the bags, and stays in every battle's object list (disabled when not in the party). When `level_init` starts, the object list holds only these (the last location's own objects are gone); the new level's objects are added after. Loading a save does not run `level_init`: its objects come from the save. A new game started by the console (`--level`) has met nobody yet, so a battle loaded that way holds only the party. Seen in a played game's Stinger battle (quick save in the observatory, walking into `fight_stinger`): Kozov (max 390), BT (670) and Slavsky (260) were in its list.
- **Sides:** a character from a `.hro` file is of the heroes' class (and `is_hero`) before it joins too: Medusa in the corner battle (locked in place, `moveLock` and `attackLock`), the Singing Mutant on the barge, Hutchens at the factory entrance, the wounded Lamare of the last battle, and the characters met earlier. All of them show info, and `is_enemy` (vtable +0xd8, what `enemy_turn_update` asks for the enemies' turn) is 0 for them and the party and 1 for every enemy, `.ftr` Lamare (`05__lab_lamare`) and crazed Medusa (`03md_medusa1`) included: the allies are units the enemies go for (Garcia attacks the Singing Mutant). Seen with `--level` in the battles named under Checking. The corner battle's `medusa.hro` joins in the observatory (`HERO_EnableEnumerate`) as that object, so she keeps the health she ended the battle with; her crazed fight has its own `.ftr` (`03md_medusa1`).
- **The museum terminal** (`03mm_monitor.hro` in `03__museum_monitor`, "Monitory", 75 HP, armour 0) is what the party protects there (the dialogue's note: "protecting the monitors"): placed amid the party, locked in place (`moveLock`, `attackLock`), and the enemies go for it. Its `classType` 5, set by no other `.hro` or `.ftr`, makes `character_create` build a class of its own (0x50df40): the heroes' class with its own drawing (vtable +0x50 is 0x4bcf90, not `character_draw`), so it is neither in the bridge's fighter list nor a character to `as_character`; its `hp` and `max_hp` are bound as any fighter's. Its `is_hero` and `shows_info` (vtable +0x64, +0x74) are the heroes' methods, both 1, so `cursor_text_draw` draws its info as a hero's (the port's card: a green bar). Not checked: whether the battle is lost when it dies (no script says so).
- **Port** (`enemy_health.rs`): the first location tick after a level is made, in a battle, multiplies the health and maximum of every fighter on the enemies' side (`is_enemy`) by `--enemy-health` (1.3), a boss's by `--boss-health` (1.0); a value a factor other than 1 changes is rounded up to a multiple of 10 (60 → 80, 100 → 130). The bosses are the enemies with the battle's highest maximum in a marked battle, and `schizo` in the last one; Lamare in his own battle is scaled as any enemy. Crazed Medusa is left out by her object name; in the corner battle she is an ally, so she joins with her own health. The museum terminal (by its class) gets no scale but 150 health and maximum instead of 75; `--original-enemy-health` leaves it at 75.
- **Checking:** each fighter logs `enemy health: …` (the terminal `(protected)`); seen with `--level` for 03__museum_monitor, 01__port_citadel, 01__port_store, 01__port_truck, 01__port_barge, 03__museum_stinger, 03__museum_corner, 03__museum_guard, 03__museum_medusa'sdeath, 04__city_crossing, 05__lab_incubus, 05__lab_lamare, 05__lab_thelastbattle, walking into the first battle (`ReproBattle.sh`), and walking into the Stinger's battle from a played game's observatory (the characters met earlier left out).
- **Health raised in saves:** builds that scaled every fighter not in the party raised the characters met earlier in every battle, and allies who join (Hutchens) by one step; saves keep it. Levelling does not raise a hero's maximum (a museum party with thousands of experience each is at its files' `max_hp`), and characters who travelled with the party a while have experience (BT 212, Slavsky 1385), so experience cannot tell a raised maximum. The raise can: ×1.3 rounded up to tens each time, so a raised maximum lies on its file value's chain (BT 100, 130, … 670; Kozov 95 … 390; Slavsky 150, 200, 260). `Tools/RepairSaveHealth.sh SAVES` repairs a saves folder once (a development tool, nothing at run time): it loads the newest save, gives every `.hro` character on its file value's chain that value back (`--repair-items` `health`, health in proportion) and quick-saves to slot 31. Saves are compressed, so the game does the repair. Seen with a museum save: Kozov 390, BT 670 and Slavsky 260 back to 95, 100 and 150, kept when loaded again.

### States and the status label
- **States** start in `fighter_start_state` (`f_004900f0`, kind and attacker) when the fighter's resistance and armour allow: burning (fire, 3 turns), frozen (freeze, 2; it can neither move nor attack, and takes more damage), poisoned (gas, 3), flammable, tranquilized (2; it can neither move nor attack); most are a count of turns on the character, one more when started in the enemies' turn (0x6c4e88, set from enemy_turn_start to enemy_turn_end). The weapon's `effect_time` (dart gun 1, stun grenade 2, nitrogen thrower 3) is never read. The liquid nitrogen thrower freezes; the dart gun, the stun grenade and the stun gun (weapon type 9) tranquilize.
- **Counting down** (`f_004903d0` with 2): every count goes down by one at the end of the fighter's own side's turn: the heroes' as the enemies' turn starts, the enemies' as it ends. A fighter misses its side's turns while the count is above 0. So an enemy stunned in the player's turn misses its next 2 turns (seen in a run); by the same rule a hero stunned in the player's turn would miss 1 and one stunned by an enemy (count 3) 3 (not checked).
- **Port** (`stun_turns.rs`): frozen or tranquilized started on an enemy in the player's turn is set to 1: it misses only its next turn (and stays frozen, taking the extra damage, until that turn ends). Heroes and states started in the enemies' turn keep the original's counts. Checking: each logs `stun turns: …`; `ReproShock.sh` with end-turn clicks (the spider stays one enemy turn instead of two; `equip cw_nitrogen_thrower.s Sullivan` for frozen), with and without `--original-stun-turns`.
- **The label over a character** (`character_status_draw` `f_004dc700`) joins string.tab 526-530 (tranquilized, poisoned twice, flammable, enraged; the bridge's declaration has the fields) with " + " and draws the line once, unless it is empty. It never reads the frozen count, and neither the English nor the Polish string.tab has a text for it (the others not seen), so the original shows nothing over a frozen fighter.
- **Port** (`status_label.rs`): while a frozen character's label is drawn, the `draw_menu_text` hook adds " + " and the frozen text to the game's line; frozen alone, it draws the text with the same font, place, colour and blending. Repro: `ReproFreeze.sh` (`STATES="2 4"` for two states).

### The port's own texts
- **`texts.txt`** (`texts.rs`) holds texts the game lacks, keyed, in the six languages GOG sells (English, German, Spanish, French, Polish, Russian; one release each, same exe). The language is the first `languages` entry of `Game/goggame-1207658744.info` (`pl-PL`); with none, or a language without a line, English is shown.
- **Corrections of the game's texts:** a `correction` line replaces a wrong text by the right one in its language's release only. The game reads every text file a line at a time with `game_file_read_line` (`f_00403050`, a thiscall on the game file object, at most size − 1 bytes, CR LF made LF): string.tab (`f_0040f470`), items.inf (`f_0047d420`), the dialogues (`f_00458910`, when a dialogue starts) and the scripts. The hook corrects the line in the game's buffer before the game parses it, so one mechanism covers all of lang.dat; since the scripts pass through it too, a wrong text must be found nowhere else (`Tools/Analysis/Scripts/CheckCorrections.py` lists where each is found in lang.dat and every other.dat). Checked: the inventory's "+" tab tooltip (string.tab 554) draws "Środki" with its accent and the `04__city_mfd` battle's dialogue says "Joseph" ("Srodki", "Jospeh" with `--original-texts`).
- **Code pages:** the game draws its texts' bytes as they are: Polish string.tab is Windows-1250 and its fonts draw it, so a text is encoded to Windows-1250 (Polish), 1251 (Russian) or 1252 (the others). Texts drawn with the main menu's font (status label, quick save) are lower case: that font has no capital letters (a test checks it). Only the English and Polish texts have been seen in their release.

### The developer console
- **The game's debug flag comes only from a secret command-line switch** and also arms developer keys and a log file; the port sets it only while the console runs (`console.rs`). See `DATAMINE.md`. Developer keys read from the decompiled code, not each tried.
- `--level` starts a level with the new game's party and writes no save.
- **Our own commands** go at the head of the game's command list (`console.rs`, `add_command`): `fps` (the timing overlay), `hurt N` (`hurt.rs`: every party hero loses N health, at least 1 left; the game's `heal` refills only the active hero) and `weaken` (`weaken.rs`: every enemy fighter left at 1 health point, so the next hit kills it by the game's own death: fall, fade-out, removal; `weaken poison` also poisons them, so the start of their next turn kills them). Health is an int behind the pointer at +0x248a8, its maximum behind +0x248ac. Repros: `BattleKill.txt` with `ReproDeath.sh`, `BattlePoisonDeaths.txt` ("Deaths in the enemies' turn").
- Repro: `ConsoleOpen.txt` with `ReproSave.sh`.

### Tests and repros
- **`TestRuntime.sh`:** no argument runs the smoke test; `all` runs every group in parallel. Picture hashes are not committed; compare with `--baseline`. Run only the groups touching the change.
- **Deterministic runs are not paced**; only fewer frames make a test quicker.
- **Videos:** test runs skip intros and cut videos short; `video_skip.rs` lists which keys skip which videos.
- **Repro saves** live in `Build/Repro/`, never `Saves/` (`ReproBattle.sh`, `ReproSave.sh`).
- **Worktrees:** `LinkWorktree.sh` links the main checkout's game files, analysis output and FFmpeg.

