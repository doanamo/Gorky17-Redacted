# Performance

What the port costs on the CPU and GPU now, where the time goes, and how to measure it: a starting point for performance work. **Keep it current:** a change that moves a number replaces that number here. No history: how a change was made and verified goes in its commit and in `RUNTIME.md`; ideas still open are in `TODO.md`, Optimisation.

Numbers are from an Apple M-series Mac with `--background` and the defaults: a 3.5× window scale, 4× MSAA and MetalFX. **The GPU's clock varies from run to run** (the same work can be 3–6× slower in some runs), so compare runs from one session, two rounds each, and trust only differences of about a millisecond or more.

## How to measure

| Tool | Gives |
|---|---|
| `Source/Verify/Measure/ProfileTrabant.sh bridge NAME [options]` | Trabant battle, deterministic and unthrottled (`--log-frame-timing`): median frame time, CPU wait for the GPU, GPU busy time and each command buffer's median, over the last 300 of 2000 frames. `TRAB_SCALE=…` sets the twin's scale |
| `Source/Verify/Measure/ProfileTrabant.sh sample` | 10 s CPU sample of the game thread, summary in `Build/Logs/Profile/Trab-summary.txt`; drill down with `Tools/Analysis/Scripts/SampleChildren.py`. `--profile-shadows` times the shadow stages, but waits for the GPU at each, so the sample then shows waits a normal run doesn't have |
| `SurveyHitch.sh WEAPON[:AMMO] ...`, `SampleHitch.sh` | Frames over 30 ms, and fonts made, while a hero fires each weapon in the first battle; a CPU sample through the first shot |
| `ProfileBridge.sh`, `ProfileRender.sh`, `ProfileShadows.sh` | The first-battle repro (`ReproBattle.sh`): bridge timing, ms a frame by resolution and MSAA, the shadow stages |
| `ProfilePower.sh`, `ProfileMenu.sh` | Real time at 60 Hz: CPU % of one core and GPU utilisation (`ioreg`, system-wide) |
| `ProfileVideo.sh NAME [options]` | The opening cutscene in real time: CPU % of one core for the whole process (ended threads too), GPU utilisation, a 6 s CPU sample, how long the game waited for pictures |
| `--dump-video FILE OUT --processed` (game option) | Every picture of a video through the video layer's filters as fast as possible: its wall time with and without a filter is that filter's cost |
| `CompareShadowFrames.sh`, `CompareWideInterfaceLock.sh`, `CompareGpuInterface.sh`, `DiffBmp.py` | Pictures before and after a change, to prove a change keeps the picture |
| `--log-frame-timing` (game option) | Per frame (`bridge: timing`): frame time, CPU wait for the GPU, GPU busy, each command buffer's GPU time |
| `--log-bridge` (game option) | The timing line, and a line per Lock, Unlock and draw with the pixels changed and painted. Its counting costs about 1 ms a frame in a battle, enough to turn a GPU-bound frame CPU-bound: time with `--log-frame-timing` instead |
| `Source/Verify/Measure/ComparePlans.sh [BASELINE]` | Five battles played deterministically with this build and a baseline (another build, or `--no-plan-cache`): plans compared, and each side's enemy searches (`enemy ai: search took …`): count, total and longest time, distances asked and measured |
| `--log-pacing` (game option) | Per frame, in a visible window: game thread work and wait for the refresh, refreshes counted, how late the main thread counted one, the presenter's drawing time and its longest wait for a drawable, frames the window server showed and replaced unseen, mouse moves; window sizes. `pacing.rs` |
| `fps` console command / `--fps` | On-screen overlay: frames a second, longest frame, game thread CPU, GPU time |

Deterministic runs are not paced (the virtual clock never waits), so their wall time is the work. The CPU wait counts the read-backs and the time the game thread blocks for a new command buffer: Metal holds it there while the queue is full of command buffers the GPU hasn't finished, which is how a GPU-bound frame shows. In such a frame the command buffers run side by side, so their GPU times and the busy time and span grow to several frames' worth and say nothing about cost: the frame time and the wait do. Even where the GPU keeps up, a command buffer's GPU time (start to end) overlaps the one before it, and the span holds the GPU's idle gaps while the CPU catches up: an empty full-screen pass after the 3D pass shows as 1.2 ms. **A GPU stage's cost** is the GPU-bound frame time (4.5×) with and without it. On a busy Mac, `/usr/bin/time -l`'s instructions retired tell two builds apart more steadily than frame times; its system time is not the game's work: the faster the game thread runs ahead of the window, the more window copies are made (`--log-bridge`'s `copies made`). Real-time runs are paced at 60 Hz and show utilisation, not cost. Real-time GPU utilisation is system-wide and follows the GPU's clock, so it does not tell settings apart.

## The Trabant battle

The reference scene: `--level 01__port_trabant` with `TrabantFacing.txt` (an idle battle, then a click that opens the facing arrows). Enemy attack turns (beams, lightning, tile effects) are not covered.

- **Frame 1.75–1.99 ms unthrottled, of which the game thread waits 0–0.27 ms for the GPU.** At the default 3.5× the GPU nearly keeps up: the frame is about the game thread's own work, 1.4–1.5 ms at 2.25× and below where the GPU keeps up, and longer when the Mac is busier; GPU savings at 3.5× shorten it little. `--msaa 1`: 1.56 ms, no wait. `--no-real-shadows`: 2.4–2.55 ms, no wait (CPU-bound). In a slower state of the Mac (other load) all times are longer; compare only within one session.
- **A walk** (`03_museum`, edge-scrolling the camera; no profiling script yet; with `--log-bridge`, whose own work it includes): about 3 ms a frame unthrottled, the same scrolling as standing still, GPU busy about 4 ms. About 18 draws a frame against the battle's 76.
- **Command buffers a frame:** the twin's pass (background, depths, 3D), the shadow map's (`shadow map`, `facing`, `smooth`), the shadow pass's light (and its upscale), the twin's next pass (the light applied, the interface), flip.
- **Real time at 60 Hz** (`ProfilePower.sh`, battle repro, in the battle): 18–21% of one core for the whole game. `--log-frame-timing` in a real-time run of the Trabant battle (no `--deterministic`): GPU busy about 7.9 ms a frame at 3.5×, 2.3 ms with `--no-real-shadows`, 5.9–6.6 ms with `--msaa 2` (6.4–6.65 with `--on-battery`, its default `battery-msaa` 2), 5.2 ms with `--msaa 1`. The GPU runs at a low clock there, so these are its time, not its cost at full speed; the light shader's own work is about 0.4 ms of them (a shader that returns at once still leaves 7.3–7.7 ms).
- **Widescreen 854:** frame 2.62–2.63 ms against 2.05–2.06 at 4:3 (`--no-widescreen`), GPU-bound like it: the twin is a third wider. At 2× (CPU-bound) 2.3–3.4 against 1.4–1.6 ms, on the CPU: the game draws more of the scene in the wider view, the Unlock paints wider rows, and the battle panel is scaled to the frame's width (`widescreen.rs`, `draw_scaled`: about 0.2 ms each time the panel is drawn, most of it `scale_onto`). Full screen's cost over a window is this, not the resolution: the render scale keeps the twin's height near a large window's.

**Where the game thread's time goes** (`ProfileTrabant.sh sample`):

| Share | What |
|---|---|
| ~43% | Inclusive, the game's own mesh drawing (`object_draw` `f_0044d310` → `mesh_part_draw` `f_004c65c0`): its mesh routines, its Direct3D calls and what they run in the runtime, of which the smooth models (`models::refine`, most of it `loop_subdivision::smooth`) are ~15%, the shadow map's face hook (`mesh_faces`, with the characters' facing) ~7.5%, `Renderer::draw` ~5% and the game's own recompiled code about 10% |
| ~22% | The Unlocks, inclusive: guest memory read (five 600 KB pictures a frame: the colour Locks, every Unlock; about 0.013 ms each), `paint_pixels` (~14% its own: the background's and the interface's paints), the comparisons with the depths' last picture (`memcmp`) and, row by row in 16 bits, with MetalFX's. Timed around each step: the background's Unlock 0.25 ms, the interface's 0.04 ms idle and up to 0.27 ms with the facing arrows, the Z-buffer's 0.02 ms, the Locks 0.05 ms in all |
| ~10% | With `--no-upscale-whole-map` only: the game's MMX copy (`f_0041c3a0`) blitting the background row by row (`f_004308b0`, about a thousand calls a frame): 8 bytes an iteration, bound by memory more than by its instructions (below, "Tried, not worth it"); the plane skips it |
| ~7% | `shadow_texture_upload` (`f_0040d150`), inclusive: the shadow map's pass |

By kind, about a third of the game thread is the game's recompiled code and about half the runtime's (render and the copies it makes); in a walk the runtime's share is larger (the background's paint and reads are the same, the 3D drawing smaller). In the recompiled code the general and x87 registers live in host registers within a function (`RECOMPILER.md`) and go through the `Cpu` struct only at calls and exits; `mem` is a constant to it, and an indirect call finds its function in a hash table.

## How a frame's Locks work

The bridge between the game's CPU drawing and the GPU, and the usual place a frame's time goes. In a Trabant frame (`location_frame` `f_004205b0`):
1. **Z-buffer Lock:** skipped when no background sprite is enabled (the Trabant battle): the plane's depths are drawn from the map's depths, upscaled once with the colours, on the GPU (`background_plane.rs`). With sprites the Lock stays for them: memory is filled (about 0.03 ms) and only their depths are painted. With the game's blit (`--no-upscale-whole-map`, the zoom) the game writes all 307,200 depths. No read-back and no read of memory; the Unlock repaints every depth, reusing last frame's values buffer when they are equal, and the shadow pass takes that buffer (`--no-skip-depth-lock` reads them back).
2. **Background colour Lock** (return address 0x420837): skipped like the Z-buffer's when no background sprite is enabled; the GPU draws the location's whole map, upscaled once per location with its depths (the observatory's 1920×1000 at 3×: about 3 ms on the CPU and 70 ms on the GPU, once; `04_city`'s 2600×1916 about 9 and 160, ); its colours cost the loading once on the CPU, on 4 threads: smoothing a .bkg's 16-bit colours (`deband.rs`) about 40 ms at 1280×960 and 155 ms for `04_city`, deblocking a JPEG (`deblock.rs`) about 36 ms at 640×480 and 70 at 1360×1280. With sprites, memory is filled (about 0.03 ms) and the Unlock paints only theirs (about 8,000 pixels in the port walk). With `--no-upscale-whole-map` (and while zoomed) the game blits the whole background on the CPU, and the Unlock paints it onto the twin, moved by the camera's fraction while it is between pixels (`camera.rs`; bilinear when upscaled, every pixel repainted): during the opening cutscene's pan no cost shows against whole-pixel steps (`--log-bridge` with `--log-camera`, median GPU time of the frames where the camera moves, which varies by about 1 ms from run to run, and a single run now and then by 5), nor for a still camera holding a fraction (the first battle at 768 after an edge scroll against `--whole-pixel-camera`, frames at that camera position). MetalFX's upscale is reused while the picture stays the same.
3. **About 76 GPU draws:** characters and shadows. Vertices and indices come from a 1 MB arena per pass, except the shadow pass's own buffers.
4. **Interface Lock** (0x420a3a): not read. With the interface on the GPU everything the pass draws is noted (render/pictures.rs, fonts.rs): memory is not touched (the next background Lock counts every pixel as written instead), nothing is read or compared, the game's drawing into memory is left out, and the Unlock paints nothing. With `--no-gpu-interface` memory keeps the background, flipped with `MARK`, the game writes about 39,000 pixels (the bottom rows) and the Unlock reads and paints them; `--no-skip-interface-lock` reads the twin back first. The twin is then "lagging": any other Lock of it (save thumbnail, screen copy), `sync` (zoom, screenshots, hashes) or a resize reads it back first.

- **A read-back costs about 3.4 ms**, mostly as a synchronisation point: its command buffer waits behind the 3D pass and the MSAA resolve. The shrink shader's own work is about 0.2 ms, so a cheaper shader doesn't help; only skipping the read-back does.
- **The one known reader of the picture under the interface** is the carried item's soft shadow (`sprite_shadow_draw` `f_0041bdb0`). No read-back for it: the Unlock recognises its darkened pixels and darkens the twin by the same factor on the GPU (`render/renderer.rs`, `shadow_alpha`). A read-back on every frame with a carried item drops a 120 Hz frame rate to 60 (user report).
- **With the blit (`--no-upscale-whole-map`), `paint_pixels` repaints about 305,000 of 307,200 pixels every frame**, because the shadow pass covers the whole twin. The background's paint costs about 0.2 ms on the CPU (Trabant battle, timers around its steps): the changed and needed masks 0.05, the growth by the filter's reach 0.02, the values 0.12, written straight into the pass's values buffer (no copies), each row's game colours compared with MetalFX's last picture. With the camera still the game writes the same background every frame and the paint repeats the twin's last one (`repeat_paint`): about 0.13 ms (median 124–129 µs against 198–205 with `--no-repeat-paint`, Trabant battle at 2×), the masks made and compared with the kept paint's 0.08, the twin's bookkeeping set 0.04. Only a changed picture is widened into MetalFX's input buffer (the GPU copies it into MetalFX's texture). Its per-pixel loops must stay vectorised: zipped loops or `bool` logic (`&&`, `if` on a `bool` slice) keep them scalar and two to three times slower; selects by masks of 0 or all ones, over slices cut to one length, vectorise (check a loop on its own with `rustc -O --emit asm`).
- **Coverage of the draws** (which game pixels the GPU drew over) is only queued at each draw and marked at the next paint; the shadow pass's whole-twin cover drops the queue, so in a location frame the triangles' coverage is never worked out (marking it costs about 3% of the battle's game thread in `memset` alone).
- **Main menu:** no read-back at all. Empty Locks are skipped and the border isn't drawn; GPU 2.0 ms a frame.

## The shadow pass

- **The light goes into a texture of its own** (R32Float, one sample a twin pixel): the pass doesn't load, store and resolve the multisampled twin, which costs about as much as the shader where both run together. The twin's next pass, which loads and stores it anyway, multiplies it by the light as its first draw; the same blend on the same values, so with `--shadow-light-scale 1` the pictures are byte-identical to multiplying in the shadow pass (`CompareShadowFrames.sh`, with and without MSAA). `--shadow-debug` colours go straight into the twin as before.
- **The light at half resolution** (`--shadow-light-scale`, 2 by default; 1 the full size): the shader runs for every second twin pixel each way, a quarter of the pixels, and a second pass scales it up by depth (`fragment_light_upscale`, about 0.1 ms at 4.5×). At 4.5× 3.30 → 2.79 ms a frame, at 3.5× 2.06–2.08 → 1.89–1.99 (there CPU-bound). The pictures differ in scattered pixels of the characters' own shading, where it changes fastest; a third of the resolution gains another 0.06–0.07 ms and changes more.
- **The shader's cost** at full resolution, 4.5× (GPU-bound frame, the pass cut short at each stage): an empty pass 2.36–2.44 ms a frame, the depth read +0.1, the point's position, normal and light-space setup +0.35–0.45, the early-out test about +0.05, the rest (the owners' 5 × 5 search, the feet, the 25 taps, for the pixels the early-out doesn't skip) +0.55–0.8; in all 3.4–3.7 ms, measured with the debug branches still compiled into the light shader (without them the full shader is 3.22–3.23).
- **The shader is bound by its registers, not by its instructions:** the light shader is compiled with `--shadow-debug`'s branches taken out (a constant 0), which alone saved 0.15–0.25 ms at 4.5× though none of them runs; cutting the shader short with an extra early return made it slower, not faster. Its live values, not its instruction count, set its cost.
- `fragment_shadow` returns early where the closed map's min-depth pyramid (`min_map`) has no texel within the taps' reach nearer than the point.
- The map is 1024², fitted to the casters in the light's view.
- The scenery's depths come from the renderer's depth cache. The map's triangles, facing points and feet go into pooled buffers.
- What is left: the shader's per-pixel work (above), and the shadow texture upload on the CPU.

## Cinematics

The opening (`introkon`, 640×180, 15 pictures a second) with the defaults (`ProfileVideo.sh`):
- **About a third of one core** in all, the GPU 20–30% utilised (system-wide).
- **Non-local means on the GPU: about 6 ms a picture**, the worker waiting for it (`--dump-video` of `guard2`, 553 pictures: about 4.2 s, 1.0 s with `--video-nlmeans 0`, both without deblocking and look-ahead). The kernel computes each 5×5 patch distance in full (25 lookups an offset).
- **The rest is CPU:** the look-ahead denoise (`denoise_window_with`) and its 3×3 means are the biggest part, about a third of the total, with fresh threads for every picture; then FFmpeg's decoding and conversions, and the Unlock's painting of the video's frames.
- **The game's thread** sleeps between pictures in real time (`RUNTIME.md`, "DirectShow multimedia streams"); in deterministic runs it copies the same picture thousands of times a second.

## Cost of the options

The GPU's work a frame is the frame time where it is GPU-bound (`ProfileTrabant.sh bridge`, two rounds each):

| Option | 4.5× frame (CPU wait) | 3.5× frame (CPU wait) |
|---|---|---|
| defaults | 2.67–2.79 (1.21) | 1.75–1.99 (0–0.27) |
| `--no-real-shadows` | 2.69, 2.84 (0); GPU busy 1.65–1.84 | 2.4–2.55 (0) |
| `--msaa 2` | 2.79, 3.17 (1.24, 1.33) | 1.78, 2.01 (0.05, 0.19) |
| `--msaa 1` | 2.31, 2.54 (0.85, 0.94) | 1.56 (0) |

- **Real shadows are most of the GPU's work:** without them the GPU is busy under 2 ms at 4.5×, with them it limits the frame at about 2.7–2.8 ms ("The shadow pass").
- **4× MSAA costs about 1 ms at 4.5× and 0.6–0.8 ms at 3.5×** against none: the twin's passes load, store and resolve four samples a pixel.
- **Smooth models** (`--no-smooth-models`) make no measurable difference. The smooth status (`screen_rects.rs`) projects each character showing a state once more a frame: about 0.15 ms of the game thread a frame with one burning hero (`ProfileTrabant.sh bridge NAME --repair-items "1200;state Sullivan 1"`, against `--no-smooth-status`).
- **Whole-map scenery** (`--no-upscale-whole-map`): frame 1.54–1.61 ms against 1.56–1.68 with the blits, GPU span 6.12–6.51 against 6.40–6.67 (3.5×, three sessions, two rounds each): a small gain, within the GPU clock's noise. In the Trabant battle both background Locks go, with the game's blits, the depths' and the background's paints and the shadow pass's read of the Z-buffer; a scrolling camera no longer upscales the picture every frame (not measured). The map is held for the location: about 270 MB for the largest (`04_city` at 3×: colours 180, fine depths 90).
- **Interface on the GPU** (`--no-gpu-interface`, the interface painted sharp): frame 1.59–1.60 ms against 1.61–1.62 at 3.5× (Trabant battle, alternating, two rounds each, machine load about 3), 2.08 against 2.11–2.16 at `--widescreen-width 854`: GPU-bound, the CPU waits longer for the GPU instead. The interface pass and the scaled panel are neither read, compared nor painted, and the game's drawing into memory is left out; at 854 the scaled panel's drawing is 2.9 % of the game thread (116 of 4005 samples, the game's own `battle_panel_draw` 75 of them; `ProfileTrabant.sh sample`). Decoding, looks and shadows are made once per frame of a sprite set; the window upscales each look once per size and draws a frame's pictures from one vertex buffer.
- **Light from the scenery** (`--no-scenery-light`): no measurable difference at 3.5× (Trabant battle, 1.50–1.51 ms with and without; a walk with animated scenery, 1.60–1.62 against 1.61–1.65, its slowest twentieth alike). A lit draw gathers 72 cells and 12 small groups of the map's pixels on the CPU; the map's cells are made once per location, and anew under a background sprite near the view when its frame changes.
- **Upscaled portraits** (`--no-upscale-portraits`): no measurable difference in the Trabant battle; timed around the hook, a portrait costs about 25 µs of the game thread when drawn and 7 µs at an Unlock (a battle draws one to three a frame), plus one MetalFX upscale per portrait and window size, on the window's queue.

**Battle recording** (`record-battles`, on by default) costs a snapshot at each turn boundary: in the hotel entrance (9 units, 64 items) capturing the state and writing what differs from the base takes 1.0 ms on the game thread (a turn file of about 1 KB), and 2.2 ms at the start, which also writes the base (60 KB, three quarters of it items), well inside one refresh, so it stays there. Between boundaries the `rand` hook and the per-tick turn check cost nothing measurable: the hotel entrance with `BattleSqueaker.txt` (11000 deterministic frames) ran 39.5–39.7 s recording and 40.0–40.8 s with `--no-record-battles`. Measure: each `replay: turn` line gives its turn file's size and the time; time the same deterministic run with and without `--no-record-battles`.

Hook dispatch (`rt_replaced`: a binary search over the hooks, a boxed call and two thread-locals per hooked call; `draw_sprite_frame`, `draw_menu_char` and the mesh hooks run thousands of times a frame) stays under the 0.5% self-time cut of the Trabant sample (`ProfileTrabant.sh sample`).

## Render scale

Up to 3× the GPU keeps up and the frame is the CPU's (1.3–1.6 ms); from 3.5× on the GPU sets more of it, and at 4.5× all of it. `TRAB_SCALE=… ProfileTrabant.sh bridge`, two rounds each, ms a frame (busy and span only where the GPU keeps up, "How to measure"):

| Twin (`--metal-scale`) | Frame | CPU wait | GPU busy | GPU span |
|---|---|---|---|---|
| 4.5 (2880×2160) | 2.67–2.79 | 1.21 | | |
| 3.5 (2240×1680) | 1.75–1.99 | 0–0.27 | | |
| 3 (1920×1440) | 1.57 | 0.01 | | |
| 2.25 (1440×1080) | 1.37, 1.49 | 0 | 2.78, 2.76 | 1.11, 1.10 |
| 2 (1280×960) | 1.36, 1.50 | 0 | 2.27, 2.37 | 0.88, 0.94 |
| 1.5 (960×720) | 1.32, 1.44 | 0 | 2.11, 2.36 | 0.83, 0.93 |

- **`--render-scale 0.667`** (1440 internal from a 4.5× output, the default `auto` there): frame 1.69–1.73 ms against 2.67–2.79 at full scale, no CPU wait.
- **`--render-scale 0.5`:** frame 1.6–1.7 ms, the GPU keeping up (busy 2.85–2.90 ms, span 1.15–1.18, as the 2.25× twin).
- **Not measured:** the window's present pass (bicubic upscale, estimated 0.1 ms) and the interface layer (estimated 0.1–0.2 ms GPU, 0.1 ms CPU). The twin still gets its own overlay paint, so the layer adds to the cost.
- **Picture:** at 0.667 bicubic is hard to tell from native; 0.5 is a little softer; bilinear is softer than bicubic.

## Frame pacing

A frame shows at the display refresh after its `Flip`: the game thread works, then waits for the next refresh, which the display link counts on the main thread (`vsync.rs`). At 120 Hz the game thread's work is 3–4 ms in a location. Measure on screen with `--log-pacing`: a late frame shows either as `work` past a refresh or as 2 `refreshes` in one wait.

- **The window draws on its own thread** (`display.rs`, the presenter). Taking a drawable (`nextDrawable`) blocks until one of the layer's 3 is free; the wait holds up neither the main thread's refresh count nor the game, and a game frame that comes while the presenter still waits is skipped. Measure: a visible `--log-pacing` run with `Source/Verify/Inputs/Fullscreen.txt` (its header has the command).

## Hitches

- **3D fonts:** each font's distance fields take 34–37 ms on worker threads; drawing Oswald's letters into the cells and the field of their shape add about 40 % (`3d_msg`'s two textures started together at start-up: about 113 ms each against 80 with `--no-battle-text-font`, timed around `font_fields`). They are made ahead when the game makes the font and at each loading screen, so the first damage number doesn't stall. A font not made ahead draws the game's way until its fields are ready.
- **Enemy planning** (`enemy_ai.rs`): each enemy's plan is one or two searches on the game thread, in the frame it is planned. A search takes 0.4–4 ms (the five battles of `ComparePlans.sh`: longest 3–7 ms a battle), 4–5 times less than measuring every distance (`--no-plan-cache`: longest 16–29 ms, as each search asks 4–5 times as many distances as there are). In real time (the hotel entrance, `BattleSqueaker.txt`, `--log-pacing`) a planning frame's work is 8–14 ms, against about 7 ms for the frames around it, and none of the run's frames goes over 16 ms; with the game's planning and a replace hook on `grid_cell_free`, planning frames took 20–45 ms, dropping one or two refreshes at 60 Hz for each enemy. **A replace hook on a small function called in a loop costs more than the function:** `rt_replaced`'s dispatch (the hook's lookup, the wait frame, the arguments read, thread-locals) ran about two and a half times as long as `grid_cell_free` itself, even when the hook only answered `RunOriginal`; such a function is better left unhooked and its callers hooked. Measure: `ComparePlans.sh`; a visible or `--background` run with `--log-pacing` for the frames.
## Tried, not worth it

- **Marking fewer pixels as drawn over** (a bound from the Z-buffer and the casters): 55% fewer painted pixels, but the frame got 0.5 ms slower, because `paint_pixels`' loops cover the whole picture anyway. MetalFX's output also depends on the whole picture. To pay, `paint_pixels` must skip unchanged rows.
- **The background's paint in bands on several threads** (`std::thread::scope`, 4 bands of rows; the paint's loops are row by row): its values loop banded took the paint from about 0.25 to 0.21–0.24 ms a call (battle and walk, a timer around it), the mask loop banded as well gained nothing more: starting the threads (about 20–30 µs a group on this Mac) eats most of what the bands save, and every frame then starts threads twice. Finishing the paint on a worker while the game draws on would hide more, but the pass is encoded at the Unlock and MetalFX's reuse of the last upscale depends on the finished values (a reused picture would then cost a GPU copy or an upscale every frame).
- **The casters' own lighting on a thread of its own** (the face hook's corner groups and normal sums, about 80% of its 3% of the battle's game thread, sent per mesh part through a channel and awaited before the facing buffer is drawn): the same pictures, but the Trabant frame 0.1 ms slower, as each part's job wakes the thread (dozens a frame) at a cost above the work it moves. Sending a character's parts at once would leave about 0.05 ms, inside the frame's noise.
- **The background's rows copied in one go** (a replace hook on the MMX copy `f_0041c3a0`: one memmove, the registers, mm0 and the x87 state set as the game's code leaves them, checked equal on every call of both scenes): 2.5% fewer instructions retired, but no faster, with the CPU time of the Trabant battle 0.2–0.5 s higher in each of three alternating pairs of 2000 frames. The rows are about a thousand calls a frame; the hook's cost per call (`rt_replaced`, the argument and thread-local work) takes what memmove saves, and memmove itself is about half the loop's time, as the copy waits on memory.
- **Smooth models kept from frame to frame:** in a real-time battle only about 6% of the parts refined are drawn with the same vertices (all their fields) and indices as the frame before, as the poses are blended at every refresh; not measured further.
- **Skipping the light shader where no shadow can fall** (tiles, a scissor): a light shader that returns at once still leaves 7.3–7.7 ms of the 7.9 ms GPU busy time in a real-time Trabant frame, so at most about 0.4 ms is to be had.
- **Fewer shadow taps** (9 before 25): no measurable gain, since the early-out already skips most pixels, and it changed about 30 pixels a frame.
- **A cheaper shrink shader:** about 0.2 ms of a read-back's cost; the rest is waiting (above).
- **Compiler options:** `-O3` for the generated C, and fat LTO with one codegen unit for the runtime: no measurable change in the Trabant frame.
- **Inlining across the game's functions** (LTO on the generated C, which `ld -r` accepts: ThinLTO makes native code in about 10 s, full LTO stays bitcode until the program's link, 34 s longer): ThinLTO inlines about 2,300 calls and makes the code 10% larger. Neither is faster: the Trabant battle's CPU time was the same or 0.1–0.2 s higher in two alternating pairs of 2000 frames each, with the same instructions retired (ThinLTO) or 1–2% fewer (full LTO). The game code's time is in its loops and memory, not in its calls.

## Not measured

Enemy attack turns, widescreen scenes other than the Trabant battle, dialogues and other location screens, and the real-time feel in a visible window.
