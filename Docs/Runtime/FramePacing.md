# Frame pacing, power and the fps overlay

Costs: `Performance.md`.

## Flip and the screen's refresh
- **The game flips with wait-for-refresh every frame**: on Windows it draws at most one frame per refresh, and its menu
  animations assume that pace. We report a 60 Hz mode.
- **Videos** draw without `Flip` and keep their own stream clock.

## Frames paced by the display link
- **`vsync.rs`:** `CADisplayLink` from the view needs macOS 14; it follows the window across displays. Without refreshes
  for 50 ms we fall back to a 60 Hz timer so the game never hangs on the display.
- **Run loop mode:** add the link with Foundation's `NSRunLoopCommonModes` object; a `"kCFRunLoopCommonModes"` string is
  a separate mode that never runs (no refreshes).

## Low Power Mode
- **Caps at 30 fps** and drops the edge smoothing, SMAA or multisampling; the filter stays the one asked (MetalFX by default). Standard mode
  caps at 60 fps on battery and 120 fps on AC power (IOKit power source, looked at about once a second), and on battery
  multisampling (`--no-smaa`) is at most `battery-msaa` times (2 by default). Each change of power makes the renderer again (multisampling
  is part of its pipelines), so a game started on battery makes it twice at its first frame. `--on-battery` draws as on
  battery whatever the power source (the frame rate still follows the real one).
- **The window's Metal layer is opaque:** every pixel the presenter draws has alpha 1, so the window server need not
  blend it, and in full screen it may show the frames without compositing. Not measurable in background runs: check the
  window server's CPU in Activity Monitor with a visible window.
- **Not checked:** toggling the Mac's own setting while playing.

## Painting only what changed
- **Why:** the game redraws its whole background on the CPU every frame, and guest memory holds colours with the mark
  bit flipped, so nearly every pixel looks changed. With the background drawn as a plane ("The location's background" in
  `Runtime/Direct3D.md`) the game no longer writes it; the rest of this section is the blit's way (`--no-upscale-whole-map`,
  other filters).
- **MetalFX differs slightly** from a full repaint (its output depends a little on the whole picture); the sharp filter
  is identical. `ComparePaint.sh`.
- **Battles** repaint about half the screen (GPU-blended grid tiles).
- **The same background again:** with the camera still the game writes the same colours every frame, and the twin needs
  them all again after the last frame's 3D drawing and shadow pass. A paint over all the rows whose masks and colours
  equal its twin's last one (each twin keeps its own: the two alternate) draws from that paint's values buffer instead
  of filling one, its bookkeeping set as the paint would leave it. Not every pixel counts as written: about 90 a frame
  hold the colour memory had under the mark, and the interface's paint changes which pixels the twin already shows, so
  the masks are made every time and only the filter's growth and the values are saved. `--no-repeat-paint` fills them
  anew; the pictures are byte-identical either way.
- **What the GPU drew over** is queued per twin and marked only when a paint needs it; anything that covers the whole
  twin (the shadow pass, every location frame) drops the queue. A screen drawn only on the GPU (the main menu) never
  paints, so a long queue is marked at once.

## The window's own command queue
- **Why:** on one shared queue the present waits for the display and the game's next shrink queues behind it.
  `ProfileBridge.sh`.

## Pools on our threads
- **A thread we start has no autorelease pool,** so what Apple's frameworks hand out autoreleased (command encoders, the
  layer's drawables) stays until the thread exits. Every thread that calls Metal again and again needs its own:
  `autorelease.rs`.
- **The drawables cost more than memory:** each one a displayed window presents holds a kernel shared event
  (`IOSurfaceSharedEvent`), and macOS has 65,535 for all programs together. Without a pool the presenter keeps one for each
  frame shown. Once they run out, `newSharedEvent` gives nil in every process and another copy of the game ends at its
  start with "no Metal event", until the game that holds them closes. Plain events (`newEvent`) still work then.
- **A hidden window never shows it:** its presents are dropped and take no events, so `--background` runs stay level with or
  without the pool. Check it with a shown window: `Source/Verify/Measure/WatchSharedEvents.sh` beside the game (it only reads the
  kernel's counts). A game holds its own two (`metal()`) and a few for the window's drawables, however long it runs.

## Filters and multisampling
- **Separate settings:** `filter` (MetalFX by default) for the location background and the main menu;
  `upscale-interface` for the interface ("The interface upscaled" in `Runtime/Interface.md`), sharp without it;
  `upscale-portraits` for the portraits ("The portraits drawn again" in `Runtime/Interface.md`); with the interface the
  sprites and letters over the 3D picture ("The interface drawn on the GPU" in `Runtime/Interface.md`); `upscale-cursor`
  for the Mac cursor ("The cursor" in `Runtime/Interface.md`). `CompareFilters.sh` (sharp, MetalFX with a sharp interface, both
  upscaled).
- **Known gap:** the in-game Escape menu is the same screen as the main menu, so it keeps MetalFX.
- **MSAA** (`--no-smaa`): 8x hardly differs from 4x. `CompareMsaa.sh`.

## Background: 10 frames a second and the sound fade
- **Visibility is winit's `Occluded`** (minimised, hidden, covered), not focus. A hidden window is told inactive, so the
  game waits in `WaitMessage` and pauses; visible but unfocused draws 10 fps while logic stays at 30 ticks.
- **Sound** fades to silence over 0.6 s whenever the window is not the active one. While the game runs (visible,
  unfocused) its voices play on, so music resumes where it has got to.
- **Sound in the background** (`background-sound`, off by default): no fade, and a hidden window is not told inactive.
  Leaving the mixer on alone would not do: a game waiting in `WaitMessage` starts no sound and changes no track, and
  speech runs ahead of its dialogue (next point). The hidden game draws at the same 10 fps, paced by `background_pause`,
  as the display link stops there. The log says at each hiding whether the game pauses or plays on.
- **Paused sound** (`pause-sound`): a hidden window pauses the game in `WaitMessage`, where nothing of it runs, the
  dialogue's timer included (it counts ticks, "Tests and repros" in `Runtime/Testing.md`). The game never stops its sounds
  there, so they play on (silently in the port) and a line's speech can be over before the player returns while the
  dialogue still waits for its time. The port pauses the mixer there: it notes every voice's place, fades out over 0.1
  s, puts the voices back and stays silent until `WaitMessage` returns, then fades in from there; `AIL_quick_status` and
  a running video's time move on by the pause. A `WaitMessage` that finds a message already waiting is no pause. Check:
  the mixer's unit test; hearing it needs a real run (a background run never waits).
- **Not checked on screen.**

## Menus at 60 frames a second
- **Menus are game screen 3** (main and Escape; 0 is start-up). Only the rate is capped. **Not checked:** the link's
  rate on a visible window.

## The fps overlay
- **The game has its own counter:** tuning variable `fps` prints a line in locations only (`Datamine.md`, "The developer
  console" in `Runtime/Testing.md`; `FpsGame.txt`). Console commands are tried before variables, so our `fps` command hides it;
  `fps game` toggles the game's.
- **GPU time is time, not load:** at a low GPU clock the same work takes longer.
- **Why repeats aren't re-presented:** in deterministic runs the video player hands over the same picture ~3000 times a
  second (real time waits for the next picture, "DirectShow multimedia streams" in `Runtime/Video.md`); presenting each
  starved the window thread of the video-skip keys.
- **Known gap:** `level 03_museum` typed in the main menu does not leave it.
