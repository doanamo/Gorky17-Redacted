# Performance

What the port costs on the CPU and GPU now, where the time goes, and how to measure it: a starting point for performance work. **Keep it current:** a change that moves a number replaces that number here. No history: how a change was made and verified goes in its commit and in `RUNTIME.md`; ideas still open are in `TODO.md`, Optimisation.

Numbers are from an Apple M-series Mac with `--background` and the defaults: a 3.5× window scale, 4× MSAA and MetalFX. **The GPU's clock varies from run to run** (the same work can be 3–6× slower in some runs), so compare runs from one session, two rounds each, and trust only differences of about a millisecond or more.

## How to measure

| Tool | Gives |
|---|---|
| `Source/Verify/Measure/ProfileTrabant.sh bridge NAME [options]` | Trabant battle, deterministic and unthrottled: median frame time, CPU wait for the GPU, GPU busy time and each command buffer's median, over the last 300 of 2000 frames. `TRAB_SCALE=…` sets the twin's scale |
| `Source/Verify/Measure/ProfileTrabant.sh sample` | 10 s CPU sample of the game thread, summary in `Build/Logs/Profile/Trab-summary.txt`; drill down with `Tools/Analysis/Scripts/SampleChildren.py`. `--profile-shadows` times the shadow stages, but waits for the GPU at each, so the sample then shows waits a normal run doesn't have |
| `SurveyHitch.sh WEAPON[:AMMO] ...`, `SampleHitch.sh` | Frames over 30 ms, and fonts made, while a hero fires each weapon in the first battle; a CPU sample through the first shot |
| `ProfileBridge.sh`, `ProfileRender.sh`, `ProfileShadows.sh` | The first-battle repro (`ReproBattle.sh`): bridge timing, ms a frame by resolution and MSAA, the shadow stages |
| `ProfilePower.sh`, `ProfileMenu.sh` | Real time at 60 Hz: CPU % of one core and GPU utilisation (`ioreg`, system-wide) |
| `ProfileVideo.sh NAME [options]` | The opening cutscene in real time: CPU % of one core for the whole process (ended threads too), GPU utilisation, a 6 s CPU sample, how long the game waited for pictures |
| `--dump-video FILE OUT --processed` (game option) | Every picture of a video through the video layer's filters as fast as possible: its wall time with and without a filter is that filter's cost |
| `CompareShadowFrames.sh`, `CompareWideInterfaceLock.sh`, `DiffBmp.py` | Pictures before and after a change, to prove a change keeps the picture |
| `--log-bridge` (game option) | Per frame: frame time, CPU wait, GPU busy, each command buffer's GPU time, painted pixels |
| `Source/Verify/Measure/ComparePlans.sh [BASELINE]` | Five battles played deterministically with this build and a baseline (another build, or `--no-plan-cache`): plans compared, and each side's enemy searches (`enemy ai: search took …`): count, total and longest time, distances asked and measured |
| `--log-pacing` (game option) | Per frame, in a visible window: game thread work and wait for the refresh, refreshes counted, how late the main thread counted one, the presenter's drawing time and its longest wait for a drawable, frames the window server showed and replaced unseen, mouse moves; window sizes. `pacing.rs` |
| `fps` console command / `--fps` | On-screen overlay: frames a second, longest frame, game thread CPU, GPU time |

Deterministic runs are not paced (the virtual clock never waits), so their wall time is the work. On a busy Mac, `/usr/bin/time -l`'s instructions retired tell two builds apart more steadily than frame times; its system time is not the game's work: the faster the game thread runs ahead of the window, the more window copies are made (`--log-bridge`'s `copies made`). Real-time runs are paced at 60 Hz and show utilisation, not cost. Real-time GPU utilisation is system-wide and follows the GPU's clock, so it does not tell settings apart.

## The Trabant battle

The reference scene: `--level 01__port_trabant` with `TrabantFacing.txt` (an idle battle, then a click that opens the facing arrows). Enemy attack turns (beams, lightning, tile effects) are not covered.

- **Frame about 4.0 ms unthrottled, CPU wait 0, GPU busy 6.0–6.6 ms, span about 3 ms.** The frame is limited by the CPU side, not the GPU: GPU savings don't shorten it. Busy sums the command buffers, which overlap; the span (first start to last end) is the GPU's real time. In a slower state of the Mac (other load, all times about 1.6 times longer) the frame is 6.6 ms; compare only within one session.
- **A walk** (`03_museum`, edge-scrolling the camera; no profiling script yet): about 3 ms a frame unthrottled, the same scrolling as standing still, GPU busy about 4 ms. About 18 draws a frame against the battle's 76.
- **Command buffers a frame:** background pass, shadow, 3D pass, flip, plus the shadow map's own (`shadow map` 0.7, `facing` 0.08, `smooth` 0.06 ms). The shadow buffer is 2.3 ms, of which 1.7–1.9 ms is the pass's fixed cost (MSAA load, store, resolve).
- **Real time at 60 Hz** (`ProfilePower.sh`, battle repro): 31–32% of one core.
- **Widescreen 854:** frame 5.5–5.7 ms, about 0.9–1.0 ms over 4:3, on the CPU (the frame is CPU-bound; the twin's extra width only adds GPU busy time). The game draws more of the scene in the wider view, the Unlock paints wider rows, and the battle panel is scaled to the frame's width (`widescreen.rs`, `draw_scaled`: about 0.2 ms each time the panel is drawn, most of it `scale_onto`). Full screen's cost over a window is this, not the resolution: the render scale keeps the twin's height near a large window's.

**Where the game thread's time goes** (`ProfileTrabant.sh sample`):

| Share | What |
|---|---|
| ~51% | Inclusive, the game's own mesh drawing (`object_draw` `f_0044d310` → `mesh_part_draw` `f_004c65c0`): its mesh routines, its Direct3D calls and what they run in the runtime, of which the smooth models (`models::refine`) are ~11%, the shadow map's face hook (`mesh_faces`) ~2.5% and `Renderer::draw`'s own work ~1% |
| ~20% | The Unlocks, inclusive: guest memory read (five 600 KB pictures a frame: the colour Locks, every Unlock), `paint_pixels` (~13% its own: the background's and the interface's paints), the comparisons with the depths' last picture (`memcmp`) and, row by row in 16 bits, with MetalFX's |
| ~11% | The game's MMX copy (`f_0041c3a0`) blitting the background row by row (`f_004308b0`, about a thousand calls a frame): 8 bytes an iteration, bound by memory more than by its instructions (below, "Tried, not worth it") |
| ~4% | `shadow_texture_upload` (`f_0040d150`), inclusive: the shadow map's pass |

By kind, about a third of the game thread is the game's recompiled code and about half the runtime's (render and the copies it makes); in a walk the runtime's share is larger (the background's paint and reads are the same, the 3D drawing smaller). In the recompiled code the general and x87 registers live in host registers within a function (`RECOMPILER.md`) and go through the `Cpu` struct only at calls and exits; `mem` is a constant to it, and an indirect call finds its function in a hash table.

## How a frame's Locks work

The bridge between the game's CPU drawing and the GPU, and the usual place a frame's time goes. In a Trabant frame (`location_frame` `f_004205b0`):
1. **Z-buffer Lock:** the game writes all 307,200 depths. No read-back and no read of memory; the Unlock repaints every depth, reusing last frame's values buffer when they are equal, and the shadow pass takes that buffer (`--no-skip-depth-lock` reads them back).
2. **Background colour Lock** (return address 0x420837): nothing drawn on the GPU yet, so no read-back. The game blits the whole background on the CPU, and the Unlock paints it onto the twin, moved by the camera's fraction while it is between pixels (`camera.rs`; bilinear when upscaled, every pixel repainted): during the opening cutscene's pan no cost shows against whole-pixel steps (`--log-bridge` with `--log-camera`, median GPU time of the frames where the camera moves, which varies by about 1 ms from run to run, and a single run now and then by 5), nor for a still camera holding a fraction (the first battle at 768 after an edge scroll against `--whole-pixel-camera`, frames at that camera position). MetalFX's upscale is reused while the picture stays the same.
3. **About 76 GPU draws:** characters and shadows. Vertices and indices come from a 1 MB arena per pass, except the shadow pass's own buffers.
4. **Interface Lock** (0x420a3a): no read-back. Memory keeps the background, flipped with `MARK`, and only the pixels the game writes (about 39,000, the bottom rows) are blended over the twin (`--no-skip-interface-lock` reads it back). The twin is then "lagging": any other Lock of it (save thumbnail, screen copy), `sync` (zoom, screenshots, hashes) or a resize reads it back first.

- **A read-back costs about 3.4 ms**, mostly as a synchronisation point: its command buffer waits behind the 3D pass and the MSAA resolve. The shrink shader's own work is about 0.2 ms, so a cheaper shader doesn't help; only skipping the read-back does.
- **The one known reader of the picture under the interface** is the carried item's soft shadow (`sprite_shadow_draw` `f_0041bdb0`). No read-back for it: the Unlock recognises its darkened pixels and darkens the twin by the same factor on the GPU (`render/renderer.rs`, `shadow_alpha`). A read-back on every frame with a carried item drops a 120 Hz frame rate to 60 (user report).
- **`paint_pixels` repaints about 305,000 of 307,200 pixels every frame**, because the shadow pass covers the whole twin. The background's paint costs about 0.2 ms on the CPU (Trabant battle, timers around its steps): the changed and needed masks 0.05, the growth by the filter's reach 0.02, the values 0.12, written straight into the pass's values buffer (no copies), each row's game colours compared with MetalFX's last picture. Only a changed picture is widened into MetalFX's input buffer (the GPU copies it into MetalFX's texture). Its per-pixel loops must stay vectorised: zipped loops or `bool` logic (`&&`, `if` on a `bool` slice) keep them scalar and two to three times slower; selects by masks of 0 or all ones, over slices cut to one length, vectorise (check a loop on its own with `rustc -O --emit asm`).
- **Coverage of the draws** (which game pixels the GPU drew over) is only queued at each draw and marked at the next paint; the shadow pass's whole-twin cover drops the queue, so in a location frame the triangles' coverage is never worked out (marking it costs about 3% of the battle's game thread in `memset` alone).
- **Main menu:** no read-back at all. Empty Locks are skipped and the border isn't drawn; GPU 2.0 ms a frame.

## The shadow pass

- `fragment_shadow` returns early where the closed map's min-depth pyramid (`min_map`) has no texel within the taps' reach nearer than the point.
- The map is 1024², fitted to the casters in the light's view.
- The scenery's depths come from the renderer's depth cache. The map's triangles, facing points and feet go into pooled buffers.
- What is left: the pass's fixed cost (above), and the shadow texture upload on the CPU (`TODO.md`).

## Cinematics

The opening (`introkon`, 640×180, 15 pictures a second) with the defaults (`ProfileVideo.sh`):
- **About a third of one core** in all, the GPU 20–30% utilised (system-wide).
- **Non-local means on the GPU: about 6 ms a picture**, the worker waiting for it (`--dump-video` of `guard2`, 553 pictures: about 4.2 s, 1.0 s with `--video-nlmeans 0`, both without deblocking and look-ahead). The kernel computes each 5×5 patch distance in full (25 lookups an offset).
- **The rest is CPU:** the look-ahead denoise (`denoise_window_with`) and its 3×3 means are the biggest part, about a third of the total, with fresh threads for every picture; then FFmpeg's decoding and conversions, and the Unlock's painting of the video's frames.
- **The game's thread** sleeps between pictures in real time (`RUNTIME.md`, "DirectShow multimedia streams"); in deterministic runs it copies the same picture thousands of times a second.

## Cost of the options

At a 4.5× twin (4K-high, 2880×2160) the GPU is busy about 8.5 ms. There, the shadow pass is about 6 ms of it (`--no-real-shadows`: 2.4–2.7 ms busy) and 4× MSAA about 2 ms (`--msaa 1` or `2`: 6.5 ms). At 3× MSAA costs little. Smooth models make no measurable difference to the Trabant frame. The smooth status (`screen_rects.rs`) projects each character showing a state once more a frame: about 0.15 ms of a 6.3 ms frame with one burning hero (`ProfileTrabant.sh bridge NAME --repair-items "1200;state Sullivan 1"`, against `--no-smooth-status`).

**Battle recording** (`record-battles`, on by default) costs a snapshot at each turn boundary: in the hotel entrance (9 units, 64 items) capturing the state and writing what differs from the base takes 1.0 ms on the game thread (a turn file of about 1 KB), and 2.2 ms at the start, which also writes the base (60 KB, three quarters of it items), well inside one refresh, so it stays there. Between boundaries the `rand` hook and the per-tick turn check cost nothing measurable: the hotel entrance with `BattleSqueaker.txt` (11000 deterministic frames) ran 39.5–39.7 s recording and 40.0–40.8 s with `--no-record-battles`. Measure: each `replay: turn` line gives its turn file's size and the time; time the same deterministic run with and without `--no-record-battles`.

Hook dispatch (`rt_replaced`: a binary search over the hooks, a boxed call and two thread-locals per hooked call; `draw_sprite_frame`, `draw_menu_char` and the mesh hooks run thousands of times a frame) stays under the 0.5% self-time cut of the Trabant sample (`ProfileTrabant.sh sample`).

## Render scale

The GPU's busy time follows the twin's size; the frame doesn't (4.6–5.4 ms at every size, CPU wait 0). `TRAB_SCALE=… ProfileTrabant.sh bridge`, two rounds each, ms a frame:

| Twin (`--metal-scale`) | Frame | GPU busy | GPU span |
|---|---|---|---|
| 4.5 (2880×2160) | 4.81, 5.23 | 8.54, 8.47 | 4.75, 4.77 |
| 3.5 (2240×1680) | 4.73, 5.20 | 6.36, 6.59 | 3.00, 3.16 |
| 3 (1920×1440) | 4.77, 5.43 | 5.76, 6.39 | 2.74, 3.07 |
| 2.25 (1440×1080) | 4.75, 5.29 | 3.80, 4.21 | 1.72, 2.10 |
| 2 (1280×960) | 4.73, 5.05 | 4.31, 5.00 | 1.87, 2.24 |
| 1.5 (960×720) | 4.64, 4.89 | 3.66, 3.65 | 1.52, 1.53 |

- About 55–60% of the busy time at 4K-high follows the pixel count. The floor is about 3.7 ms (the shadow map and the passes' fixed costs).
- **`--render-scale 0.667`** (1440 internal from a 4.5× output, the default `auto` there): busy 5.8–6.2 ms (−21 to −29%), span 2.8–2.9 ms.
- **`--render-scale 0.5`:** busy stays at 5.8 ms, where the 2.25× twin gives 3.8–4.2. [INFERENCE, not looked into] Something in the option's runs doesn't shrink with the twin.
- **Not measured:** the window's present pass (bicubic upscale, estimated 0.1 ms) and the interface layer (estimated 0.1–0.2 ms GPU, 0.1 ms CPU). The twin still gets its own overlay paint, so the layer adds to the cost.
- **Picture:** at 0.667 bicubic is hard to tell from native; 0.5 is a little softer; bilinear is softer than bicubic.

## Frame pacing

A frame shows at the display refresh after its `Flip`: the game thread works, then waits for the next refresh, which the display link counts on the main thread (`vsync.rs`). At 120 Hz the game thread's work is 3–4 ms in a location. Measure on screen with `--log-pacing`: a late frame shows either as `work` past a refresh or as 2 `refreshes` in one wait.

- **The window draws on its own thread** (`display.rs`, the presenter). Taking a drawable (`nextDrawable`) blocks until one of the layer's 3 is free. Sometimes (render scale on) the presenter falls into waiting about one refresh for each (8 ms median at 120 Hz, up to 24 ms) and stays there, frame after frame, until a later full-screen toggle; otherwise it waits under 1 ms, with no slow frames between. It begins at a full-screen entry (which one varies from run to run, the first from a window included) or on its own in a window. On the main thread such waits delayed the refresh count, `Flip` missed every other refresh, and 120 frames a second fell to 80; on the presenter the game keeps 120 (no missed refreshes) and about 1 game frame in 100 is skipped, the presenter still waiting when the next one came. Every drawable presented reaches the screen (its presented handler's `presentedTime` is set). Why the presenter falls into those waits is not known; load from other processes may tip it (it was measured with other game runs going on). Measure: a visible `--log-pacing` run with `Source/Verify/Inputs/Fullscreen.txt` (its header has the command).

## Hitches

- **3D fonts:** each font's distance fields take 34–37 ms on worker threads. They are made ahead when the game makes the font and at each loading screen, so the first damage number doesn't stall. A font not made ahead draws the game's way until its fields are ready.
- **Enemy planning** (`enemy_ai.rs`): each enemy's plan is one or two searches on the game thread, in the frame it is planned. A search takes 0.4–4 ms (the five battles of `ComparePlans.sh`: longest 3–7 ms a battle), 4–5 times less than measuring every distance (`--no-plan-cache`: longest 16–29 ms, as each search asks 4–5 times as many distances as there are). In real time (the hotel entrance, `BattleSqueaker.txt`, `--log-pacing`) a planning frame's work is 8–14 ms, against about 7 ms for the frames around it, and none of the run's frames goes over 16 ms; with the game's planning and a replace hook on `grid_cell_free`, planning frames took 20–45 ms, dropping one or two refreshes at 60 Hz for each enemy. **A replace hook on a small function called in a loop costs more than the function:** `rt_replaced`'s dispatch (the hook's lookup, the wait frame, the arguments read, thread-locals) ran about two and a half times as long as `grid_cell_free` itself, even when the hook only answered `RunOriginal`; such a function is better left unhooked and its callers hooked. Measure: `ComparePlans.sh`; a visible or `--background` run with `--log-pacing` for the frames.
- **Frames over 40 ms before the first attack** in the first-battle repro (frames 4, 22, 117, 119, 345, 347: 46 to 516 ms) are not explained yet (`TODO.md`).

## Tried, not worth it

- **Marking fewer pixels as drawn over** (a bound from the Z-buffer and the casters): 55% fewer painted pixels, but the frame got 0.5 ms slower, because `paint_pixels`' loops cover the whole picture anyway. MetalFX's output also depends on the whole picture. To pay, `paint_pixels` must skip unchanged rows.
- **The background's paint in bands on several threads** (`std::thread::scope`, 4 bands of rows; the paint's loops are row by row): its values loop banded took the paint from about 0.25 to 0.21–0.24 ms a call (battle and walk, a timer around it), the mask loop banded as well gained nothing more: starting the threads (about 20–30 µs a group on this Mac) eats most of what the bands save, and every frame then starts threads twice. Finishing the paint on a worker while the game draws on would hide more, but the pass is encoded at the Unlock and MetalFX's reuse of the last upscale depends on the finished values (a reused picture would then cost a GPU copy or an upscale every frame).
- **The casters' own lighting on a thread of its own** (the face hook's corner groups and normal sums, about 80% of its 3% of the battle's game thread, sent per mesh part through a channel and awaited before the facing buffer is drawn): the same pictures, but the Trabant frame 0.1 ms slower, as each part's job wakes the thread (dozens a frame) at a cost above the work it moves. Sending a character's parts at once would leave about 0.05 ms, inside the frame's noise.
- **The background's rows copied in one go** (a replace hook on the MMX copy `f_0041c3a0`: one memmove, the registers, mm0 and the x87 state set as the game's code leaves them, checked equal on every call of both scenes): 2.5% fewer instructions retired, but no faster, with the CPU time of the Trabant battle 0.2–0.5 s higher in each of three alternating pairs of 2000 frames. The rows are about a thousand calls a frame; the hook's cost per call (`rt_replaced`, the argument and thread-local work) takes what memmove saves, and memmove itself is about half the loop's time, as the copy waits on memory.
- **Fewer shadow taps** (9 before 25): no measurable gain, since the early-out already skips most pixels, and it changed about 30 pixels a frame.
- **A cheaper shrink shader:** about 0.2 ms of a read-back's cost; the rest is waiting (above).
- **Compiler options:** `-O3` for the generated C, and fat LTO with one codegen unit for the runtime: no measurable change in the Trabant frame.
- **Inlining across the game's functions** (LTO on the generated C, which `ld -r` accepts: ThinLTO makes native code in about 10 s, full LTO stays bitcode until the program's link, 34 s longer): ThinLTO inlines about 2,300 calls and makes the code 10% larger. Neither is faster: the Trabant battle's CPU time was the same or 0.1–0.2 s higher in two alternating pairs of 2000 frames each, with the same instructions retired (ThinLTO) or 1–2% fewer (full LTO). The game code's time is in its loops and memory, not in its calls.

## Not measured

Enemy attack turns, widescreen scenes other than the Trabant battle, dialogues and other location screens, and the real-time feel in a visible window.
