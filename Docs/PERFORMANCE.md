# Performance

What the port costs on the CPU and GPU today, where the time goes, and how it was measured. **Keep it current:** every performance fix or change updates the numbers and findings here (and the open items in `TODO.md`, Optimisation). History of earlier profiling sessions and their reasoning is in `RUNTIME.md` ("What a frame costs", "Power: what stays busy", "A location's frame", "Smooth models: the cost", "The shadow maps' cost").

Numbers are from an Apple M-series Mac, `--background`, 3.5× window scale, 4× MSAA, MetalFX (the defaults). **The GPU's clock varies from run to run** (the same work 3–6× slower in some runs, `RUNTIME.md`), so compare runs from one session, two rounds each, and trust differences of about a millisecond or more only.

## Where it stands (2026-11-25, end of the first performance session)

Trabant battle (`ProfileTrabant.sh`, 3.5×, defaults), unthrottled and deterministic, two rounds: **frame 5.0–5.3 ms (11–12 before), the CPU waits for the GPU 0 ms (3.8 before), GPU busy 6.6 ms (8.7 before)**. In real time at 60 Hz the battle repro takes about 31–32% of one core (39% before the changes of the last step; the first-step figures were 40–43%). GPU per frame now: background pass 0.9, shadow 3.2, 3D pass 3.2, flip 0.14 (ms, `--log-bridge`).

What was done, each with its measurements under "Changes made": the Z-buffer Lock without a shrink, the interface Lock without a read-back (the biggest: the CPU's wait at the Lock was a third of a frame), `paint_pixels`' buffers and loops, the MetalFX upscale cache, the depth values cache, the vertex arena. Each keeps the picture (byte-identical where it is a pure cache; the interface Lock and the Z-buffer Lock differ in a few pixels, listed there) and has an `--original-…` switch where the picture changes.

What costs most now (sample of the game thread, `ProfileTrabant.sh sample`): **the shadow pass** (the CPU wait of 15% was the profiler; 2.3 ms of GPU now; a topic of its own, `TODO.md`), **the game's own drawing** (`object_draw` → `mesh_part_draw`, about 20%: the game's code), `Renderer::draw` 6%, the Unlock 7%, `memmove` 4–6% (the paints' value copies, `TODO.md`). The first attack's hitch (the 3D text's fields, 235 ms a font) is fixed, see "Changes made". Not measured: enemy attack turns, widescreen, other location screens.

## How to measure

| Tool | Gives |
|---|---|
| `Source/Runtime/ProfileTrabant.sh bridge NAME [options]` | Trabant battle, deterministic and unthrottled: median frame time, CPU wait for the GPU, GPU busy time, over the last 300 of 2000 frames |
| `Source/Runtime/ProfileTrabant.sh sample` | 10 s CPU sample of the game thread (+ `--profile-shadows`), summary in `Build/Logs/Profile/Trab-summary.txt`; drill down with `Tools/Analysis/Scripts/SampleChildren.py` |
| `SurveyHitch.sh WEAPON[:AMMO] ...`, `SampleHitch.sh` | Frames over 30 ms and fonts made while a hero fires each weapon in the first battle; a CPU sample through the first shot |
| `ProfileBridge.sh`, `ProfileRender.sh`, `ProfileShadows.sh` | The first-battle repro (`ReproBattle.sh`): bridge timing, ms a frame by resolution and MSAA, the shadow stages |
| `ProfilePower.sh`, `ProfileMenu.sh` | Real time at 60 Hz: CPU % of one core and GPU utilisation (`ioreg`, system-wide) |
| `--log-bridge` (game option) | Per-frame timing: frame, CPU wait, GPU busy, and each command buffer's GPU time |
| `fps` console command / `--fps` | On-screen overlay: frames a second, longest frame, game thread CPU, GPU time |

Deterministic runs are not paced (the virtual clock never waits), so wall time is the work. Real-time runs are paced at 60 Hz and show utilisation, not cost.

## The Trabant battle (2026-11-25)

Scene: `--level 01__port_trabant`, `TrabantFacing.txt` (idle battle, then a click that opens the facing arrows). Idle plus arrows only: **enemy attack turns (beams, lightning, tile effects) are not measured.**

**A frame cost about 11 ms before the changes in "Changes made"** (11.2 and 12.2 in two rounds), of which the GPU was busy about 8.7 ms and the game thread waited for it about 3.8 ms. It is well under the 16.7 ms of 60 Hz and over the 8.3 ms of 120 Hz. Everything in this section up to "Open items" is that starting point; the current numbers are in "Changes made".

### GPU, per frame (`--log-bridge`, medians)

| Stage | ms |
|---|---|
| Shrink of the 3D picture into the game's 640 × 480 memory | 3.7 |
| Shadow (map, closing, facing buffer, Z-buffer smoothing) | 3.1 |
| 3D draw passes | 0.3–0.6 and 0.9–1.0 |
| MetalFX upscale | 0.4 |
| Flip | 0.2 |
| Busy in all (6 command buffers) | 8.7, span 10 |

The shrink exists because the game locks the render target every frame (`lock_render_target`, `f_00407f50`) and wants the picture in CPU memory.

### CPU, game thread (sample, 6298 samples)

| Share | What |
|---|---|
| 43% | Waiting in `waitUntilCompleted`, almost all in `Renderer::lock` → `shrink_into_memory` (36.5%): the GPU's shrink and 3D work showing as CPU wait, not work the CPU could skip |
| ~20% | `Unlock` (`unlock_render_target`, `f_004081e0`) → `paint_pixels` (18%, of which ~10% is one `Vec` collect building a per-pixel record each frame), `paint_depths` ~2% |
| ~17% | The game's own mesh drawing (`object_draw` `f_0044d310` → `mesh_part_draw` `f_004c65c0`): Direct3D calls ~10%, mesh routines ~6% |
| 13% | `shadow_texture_upload` (`f_0040d150`): the game rewrites the shadow texture every frame and we convert and upload it |
| ~16% | All of `shadow_map` (984 samples, overlaps the upload above) |
| 7% | `Renderer::draw` |
| 2.8% | `smooth_models` |

`--profile-shadows`: shadows cost 1.85 ms a frame: mesh faces 0.29 (CPU), map and closing 0.68 (GPU, waited), Z-buffer smoothing 0.30 (GPU), facing buffer 0.23 (GPU), Z-buffer read 0.18, pass encoding 0.11, map triangles 0.06.

### Settings (frame / CPU wait / GPU busy, ms; two rounds)

| Setting | Frame | CPU wait | GPU busy |
|---|---|---|---|
| default | 11.24, 12.17 | 3.81, 3.87 | 8.73, 8.88 |
| `--no-smooth-models` | 11.26, 12.00 | 3.87, 3.89 | 8.85, 8.87 |
| `--no-shadow-maps` | 10.96, 11.02 | 2.61, 2.47 | 5.13, 4.77 |
| `--no-smooth-models --no-shadow-maps` | 10.28, 10.43 | 2.27, 2.56 | 4.46, 5.02 |
| `--msaa 1` | 10.91, 11.00 | 3.06, 3.11 | 6.70, 6.89 |
| `--filter sharp` | 11.36, 11.48 | 3.68, 3.69 | 7.84, 7.81 |

### What it says

- **The frame time does not follow the GPU's busy time:** shadows off take 3.8 ms off the GPU but about 0.3 ms off the frame. [INFERENCE] The CPU-side chain limits the frame: the game's draw code, the `paint_pixels` collect, the shadow upload, and the Lock → shrink → Unlock round trip that makes the CPU and GPU take turns.
- **Largest single costs:** the per-frame Lock round trip (3.7 ms of GPU shrink plus the CPU wait), then the shadow maps (3.1 ms GPU, 13% CPU for the texture upload).
- **Smooth models cost nothing measurable here** (2.8% of the thread, no frame difference).
- **MSAA 4× is about 2 ms of GPU time** and 0.3 ms of frame time.

## Other measurements (older, other scenes: see `RUNTIME.md` for method)

- First-battle repro, 3.5× with 4× MSAA and MetalFX: GPU about 3.5 ms a frame after one MetalFX upscale a frame instead of two; CPU 40–43% of one core at 60 Hz; `--low-power` 16% GPU against 49%.
- Smooth models (detail 3, band step 30°): about 1.1 ms a frame in the first battle; 13.2 µs a part, ~42 parts a frame.
- Shadow texture side 256 / 512 / 1024: 7.95 / 7.57 / 10.44 ms a frame (1024 about +2.7 ms, the upload).
- Main menu: GPU busy 2.0 ms a frame, no Lock.

## Open items and cautions

- Real-time utilisation in the Trabant battle gave CPU 43–49% of one core and GPU 47–59% for every setting including `--no-shadow-maps` and `--low-power`: the readings did not separate settings, so they are not recorded as findings. Needs a better method before use.
- **What the game does with the Lock in a Trabant frame** (`--log-bridge` log, `location_frame` `f_004205b0` decompiled, 2026-11-25): (1) Z-buffer Lock: the game writes the background's depths (all 307,200, `RUNTIME.md`); (2) colour Lock, GPU has drawn nothing yet (no shrink): the game blits the whole background on the CPU (about 305,000 pixels), Unlock paints it onto the twin; (3) about 76 GPU draws (characters, shadows); (4) colour Lock after the 3D, **the only one that shrinks** (one a frame: 1,973 of 2,000 frames): the objects' overlay pass (vtable +0x44), the border lines, `f_0045ac10`, `f_00493940`, `f_0040fee0`, 39,029 pixels in 68 rows at the bottom (the interface) written, Unlock paints them over the twin. `StudyLockReads` run on this scene (`--study-lock-fill 0821` and `f7de`, 1500 frames, 1474 Locks, 233,812 written pixels): **0 pixels blended**, so the game only writes there. The only known reader is the item list's darkening (`RUNTIME.md`, "Does the interface read the picture under it?"). So in this battle the readback is not needed for the game's sake; it exists as the baseline `unlock` compares against and for rare readers.
- **The shrink's depth half is not its cost** (2026-11-25, step 0): a colour-only shrink shader (`fragment_shrink_color`, no depth reads, one attachment) still takes 3.4 ms GPU in the Trabant frame (3.6 ms with the depths). [INFERENCE] The 3.4–3.7 ms is mostly the shrink's command buffer waiting for the 3D pass and MSAA resolve before it (its GPU start is when it is queued behind them), not the shrink's own work (about 18M reads in the shader are small for this GPU). So the Lock's cost is the **synchronisation point**, which only skipping the colour shrink (the write-only interface Lock) removes.
- **The one reader found: the item carried on the mouse** (`BattleItemList.txt`, lock study, frames 1200–1400, rect 229,183–285,200, 125 pixels). After the item list picks an item (frame 1150) its icon, a bayonet, and name follow the cursor, drawn in the post-3D interface Lock. The icon's opaque pixels are written as they are; a one-to-two-pixel fringe along its lower and left edges is a soft shadow: each such pixel is the pixel already there darkened to 50%, 60% or 73% (dark fill 0000, light fill `7bef`, `94d2`, `b5d6`), so the game reads the picture under it. The function that does it is not identified (the item class's vtable +0x44 is a no-op, so it is one of the interface routines in that pass). Any such read-modify-write interface drawing needs the real picture or a GPU-side equivalent; the Trabant battle without a carried item has none.
- Candidate fixes: all in `TODO.md`, Optimisation (the shadow pass, the paints' value copies, the cheaper `fragment_shrink` where it is still used, the Lock changes' unchecked screens).

## Changes made

### The Z-buffer's Lock without a shrink, and colour shrinks without depths (2026-11-25)

- **What:** the Z-buffer's Lock no longer shrinks the depths into memory: the game writes all 307,200 of them (`--study-depth-fill`: 1,473 of 1,473 Z-buffer Locks in the Trabant battle and 1,353 of 1,353 in the first-battle repro walk and battle), so the Lock marks every block mixed and the Unlock paints every depth (`depth_repaint`, direct3d.rs `lock`/`unlock`), also if memory happens to equal it. A colour Lock's shrink uses `fragment_shrink_color`, without the depths (one attachment, no `getBytes` of the RG32Float texture, no 640×480 conversion). `--original-depth-lock` gives the old behaviour.
- **Trabant battle** (`ProfileTrabant.sh bridge`, two rounds each, new / `--original-depth-lock`, ms a frame): frame 10.29, 10.15 / 11.10, 10.87; CPU wait 3.32, 3.24 / 3.78, 3.69; GPU busy 8.02, 7.81 / 8.48, 8.26. About **0.7 ms of frame, 0.45 ms of CPU wait and 0.45 ms of GPU busy** saved. The shrink stage stays at 3.4 ms (see above).
- **Pictures:** not identical to the old way: about 40 of 307,200 pixels differ (threshold 24) in 640×480 frames of the Trabant battle and the first-battle repro, scattered near the tiles and characters. Cause [INFERENCE, not checked]: depth fighting where the battle grid's tiles lie exactly on the ground: the old way kept the twin's unrounded depth where memory already equalled the game's value, the new one paints the game's 16-bit value everywhere, as the original's Z-buffer held it. `TestRuntime.sh smoke direct3d`: all 13 checks ok. Not checked: location screens other than the walk and battle (dialogues, the inventory).

### The interface Lock without a read-back (2026-11-25)

- **What** (`--original-interface-lock` gives the old way): `location_frame` (`f_004205b0`) Locks the render target twice a frame, before the 3D for the background (return address 0x420837: the game writes the whole picture) and after it for the interface (0x420a3a). `empty_locks.rs` (the `lock_render_target` hook) tells the renderer which is which (`next_lock_is_background`, `next_lock_is_interface`). The interface Lock (direct3d.rs `lock`) no longer shrinks the twin into memory and waits: memory keeps the background the game wrote before the 3D, flipped with `MARK` so any write the game makes differs from it (`xor_picture`). At the Unlock only the pixels the game wrote are painted over the twin, **blended** (`fragment_paint_overlay`, premultiplied; the taps the game did not write count as transparent, so at an edge the twin's own 3D picture shows through, not memory's background; no neighbour repainting, no MetalFX). The twin is then `lagging` (memory lacks its 3D picture): any other Lock of it (the save thumbnail, a screen copy) and `sync` (zoom, screenshots, hashes) and a resize shrink it first as before; only the background Lock skips that.
- **Not used:** with `--study-lock-fill`, with `--original-locks`, and for any other Lock.
- **A cheaper shrink shader gains nothing** (2026-11-25, widescreen 854, where the interface Lock still shrinks; `ProfileTrabant.sh bridge`, two rounds each; throwaway change, reverted): the colour shrink buffer takes 2.36, 2.39 ms with `fragment_shrink_color` as it is and 2.19, 2.18 ms with a shader that reads one twin pixel instead of the 12 it averages (wrong picture, only to measure); frame 9.50, 9.77 against 9.53, 9.48, CPU wait 2.66, 2.72 against 2.52, 2.46. The shader's own work is about 0.2 ms: the rest of the buffer is waiting behind the 3D pass, as in "The shrink's depth half is not its cost", so only skipping the shrink (the write-only interface Lock) helps. Widescreen was the case left for that: it now has the write-only interface Lock (below).
- **Trabant battle** (`ProfileTrabant.sh bridge`, unthrottled, two rounds each, new / `--original-interface-lock`, ms a frame): frame **6.66, 6.93 / 10.11, 10.95**; CPU wait **0.00 / 3.25, 3.28**; GPU busy 8.39, 7.79 / 7.82, 7.96. The CPU no longer waits at all; the frame is now limited by the GPU (about 8 ms busy), so it will not fall below that in an unthrottled run. 5 command buffers a frame instead of 6 (no shrink).
- **In real time at 60 Hz** (`ReproBattle.sh`, 3.5×, 2400 frames, `--log-bridge`): frame 16.5 ms median, CPU wait 0.0 / 6.8 ms, GPU busy 10.6 / 16.5 ms (the old way's GPU clock state was the slower one this run: unreliable), the window done 2399 of 2400, 1 copy made: the CPU running ahead did not make the window fall behind. `ProfilePower.sh` (battle repro, two rounds, new / old): CPU 37, 42% / 39, 41% of one core (unchanged: the game is paced by the timer), GPU utilisation 52, 48% / 58, 57%.
- **Pictures** (new vs `--original-interface-lock`, deterministic): the location walk and the fade (Battle.txt at 3×, 640×480 frames every 20 from 120 to 1000): 0 to 66 pixels differ by more than 40 (sum of channels; counted with `DiffBmp.py`); the battle at 3.5× (several scripts, frames 1000–1750): about 1,900 pixels of 307,200 differ by more than 40, along the interface panel's edges and the cursor (zoomed side by side at full size no difference is visible at the panel's corner). Full-size frames differ in about 1% of the pixels scattered over the whole picture by small amounts (threshold 8): the old way repainted neighbours of the interface from the shrunk 565 picture, the new one leaves the GPU's picture alone [INFERENCE]. The carried item with its shadow (BattleItemList.txt frame 1300) looks the same side by side at full size. Tests: `smoke direct3d` 13 of 13, `battle cursor aim items rocket` 20 of 20.
- **Known difference (accepted by the user):** the carried item's soft shadow (see above) reads memory, which now holds the background without the 3D picture: its fringe is the background darkened, not the 3D picture darkened. Not visible in the scenes looked at.
- **Not checked:** dialogues and other location screens beyond the walk, enemy attack effects, the fade between locations in real time.

### The interface Lock without a read-back in widescreen (2026-11-25)

- **What:** the `!widescreen::enabled()` condition is gone from the overlay in `lock` (direct3d.rs), so a wide frame's interface pass also writes over the background in memory and paints only the written pixels over the twin. `--original-interface-lock` gives the old way there too.
- **Trabant battle, `--widescreen 854`** (`ProfileTrabant.sh bridge`, unthrottled, `--metal-scale 3.5`, two rounds each, new / old): frame **5.99, 6.12 / 9.50, 9.77** ms; CPU wait **0.00, 0.00 / 2.66, 2.72**; the shrink buffer (2.4 ms GPU) is gone. A frame is now about 1.4 ms above the 4:3 one (4.63), the twin being 854/640 wider.
- **Pictures** (`CompareWideInterfaceLock.sh`, new, 854 at 3×, battle repro save, deterministic, a picture every 50th of 1400 frames, new against `--original-interface-lock`, threshold 40): turn, tooltip, level-up, victory, battle step, scaled panel, skills and stats popups, dialogue resize, inventory drag and walking left: at most **219 pixels** of 410,000 in any 640-wide-frame picture differ (28 pictures per script); Trabant battle at 3.5× (`TrabantFacing.txt`): about 1,300 of 410,000 at 640 size, scattered (the same scattered small differences as in 4:3). `--render-scale 0.5` (full-size frame, the panel's rows enlarged): the panel and tooltip look the same as the old way.
- **Not checked:** the carried item, enemy attack effects and the fade between locations in widescreen; other screens beyond the scripts above.

### `paint_pixels` without new buffers and with tighter loops (2026-11-25)

- **What:** after the interface Lock change the Unlock was 40% of the game thread (2,313 of 5,972 samples, `paint_pixels`: 1,097 in the one `Vec` collect, the rest its own loops). Its work buffers (`changed`, `needed`, the grown mask and its middle step, the 640×480 values, MetalFX's opaque copy) are now the renderer's (`PaintScratch`, `opaque_scratch`) and kept between calls: no page faults and zeroing of fresh 0.3–1.2 MB vectors. The loops are per row over slices and branch-free where it matters (the compare, the colour with the mark taken off, one pass for the values and the painted pixels' bookkeeping); rows with nothing written are skipped; an overlay visits only the changed rows; `grow` ORs shifted copies of each row (vector operations) and skips empty rows. No `--original-…` switch: the pictures are unchanged.
- **Pictures:** byte-identical to the build before it: 90 of 90 frames (640×480 and full-size, the location walk, the fade and the battle, `Battle.txt` at 3×, every 20 frames from 120 to 1000, `cmp`). Tests: `smoke direct3d battle items` 19 of 19 (the unit tests of `grow` and `changed_rows` among them).
- **Cost per frame** (temporary timers, removed; Trabant battle, `paint_pixels` of the background pass, µs): compare 408 → 133, `grow` 239 → 76, values 542 → 238, the pass's copies and encoding 202 → 234 (unchanged); about 1.4 ms → 0.68 ms. The overlay call is about 0.15 ms.
- **Trabant battle** (`ProfileTrabant.sh`): frame 6.7–6.9 → **5.9, 6.2 ms** unthrottled (cpu wait 0); the Unlock 2,414 → 1,567 samples of the game thread, `paint_pixels` self time 22–25% → 12.8%. Still in `paint_pixels`: the background pass paints about 305,000 of 307,200 pixels every frame (`--log-bridge`: "painted 305007 pixels") and MetalFX upscales it; [INFERENCE, not checked] because the shadow pass multiplies the twin, which marks every pixel drawn.

### The 3D text's fields: the first-attack hitch (2026-11-25)

- **Seen:** the user: a hitch the first time enemies are attacked, more than once. **Cause:** `font_look` (direct3d.rs, `text_edges.rs`) made a 3D font's two distance fields (2048² values each, from the 256² texture) on the game thread the first time a character of that font was drawn: **about 235 ms each**. The floating damage number is the first text drawn in a battle after the turn texts; the game has two font textures (`3d_msg`'s pages, fill 0.98 and 0.97) and each is made at its first character, which can be frames or seconds apart. `SampleHitch.sh` (sample of frames 1325 on of `BattleFire.txt`): `text_edges::distance_field` and its callees 40% of the samples, the rest the log writes of `--log-bridge`.
- **Surveyed** (`SurveyHitch.sh`, Sullivan fires each weapon at the spider in the first battle, frames over 30 ms from frame 1000, deterministic, before the change): grenade: 249 ms at frame 1460 and 233 ms at frame 1522 (one font each, 62 frames apart); rocket launcher: 247 ms at 1456 and 234 ms at 1518; flame thrower, shocker, baseball bat: one frame of 473-479 ms at 1341 (both fonts at once). Pistol, shotgun and thrown knives did not fire in the repro (ammo names), so they are not measured. The hitch is the same whatever the weapon: it is the first draw of each font. Only Sullivan was tried: the fonts do not depend on the hero.
- **Change 1, the fields' arithmetic** (`text_edges.rs`): the same operations in the same order, on all cores: bands of rows on threads (`bands`), a transposed copy so the distance transform's columns are contiguous, no allocation per line (`Scratch`), the Gaussian's vertical pass a row at a time, the two fields and the two distance transforms side by side. **235 to 34-37 ms a font** (12 cores); the fields are byte-identical (`smoke` and `direct3d` pictures equal a run before the change, 19 checks with `--baseline`).
- **Change 2, made ahead** (the user: the fonts are known, make them while loading): the game makes its 3D fonts with `menu_font_new` (`f_0047ad40`): `3d_msg` once at its start-up load (`load_interface_sprites`), `3d_menu` with the main menu. Each has two texture numbers (+0xc, +0x10) whose surfaces `set_texture` only makes at their first use, through `texture_load` (`f_004090c0`): so the renderer saw them first at the first damage number. A replacement hook on `menu_font_new` (`text_edges::font_new`) notes the textures, loads them with `texture_load` as that first use would, and starts their fields on a thread (macOS utility priority, `utility_priority`); every loading screen (`start_loading_animation`) does the same for any font texture not started yet (`precache_fonts`). The renderer keeps the fields by the hash of the texels for the run (`Renderer::fonts`), so a texture made again (another surface, the same texels) finds them, and `font_look` only looks them up. A font that was not started ahead still works: its fields are started at its first character and the letters are drawn the game's way until they are ready; deterministic runs wait for them. `3d_menu`'s textures have no alpha (the sharp edges never apply to it), so only `3d_msg_1.3df` and `3d_msg_2_pl.3df` are started. **Measured** (`SurveyHitch.sh`, deterministic): both started at frame 4 (the start-up load; that frame 45-49 ms, 46 before the change); grenade and flame thrower: no frame over 8 ms at the first damage numbers (frames 1460 and 1522; 1341), the fields found ready by their hash.
- **Not measured:** other frames over 40 ms in the repro (frames 4, 22, 117, 119, 345 and 347: 46, 281, 100, 516, 68 and 186 ms, before the first attack; no font is made there), and the real-time feel in a visible window (the repro's script does not reach the attack in real time).

### MetalFX upscale cache, depth buffer cache, vertex arena (2026-11-25)

- **MetalFX upscale cache** (`upscaled`, `UpscaleCache`): the picture MetalFX upscales (the opaque 640×480 values) is kept with its output; the same picture again (the background while the camera stands still) takes the last output: no CPU copy into MetalFX's input (that copy was the driver's texture tiling, `agxsTwiddleAddressCommon`, 266 samples = 4.8% of the game thread) and no upscale on the GPU. MetalFX's spatial scaler is a function of its input, so the output is the same.
- **Depth values cache** (`paint_depths`, `depth_cache`): when every depth is painted (the Z-buffer Lock without a shrink) and they equal the last frame's, the last values buffer is used again (never written after it is made, so the GPU may still read it): no 640×480 `Vec<f32>` and no copy. `paint_depths` 176 → 15 samples (its compare); the hit rate was not counted. The whole Unlock is now 402 samples of the game thread (7%; it was 2,414 = 40% before the `paint_pixels` work).
- **Vertex arena** (`arena_slice`): every draw made two Metal buffers (`newBufferWithBytes`: vertices and indices), a kernel call each (about 320 samples = 5.6% of the thread in `Renderer::draw`). They are now slices of a 1 MB shared buffer per pass (offsets multiples of 256), given out again when the GPU has finished the pass that used it; a draw above 1 MB gets a buffer of its own. The shadow pass (`shadow_map.rs`) still makes its own.
- **Pictures:** byte-identical to the build before the three: 90 of 90 frames at each step (same `Battle.txt` run as above). Tests: `smoke direct3d battle cursor aim items rocket` 32 of 32.
- **Trabant battle** (`ProfileTrabant.sh bridge`, unthrottled, two rounds): frame **5.5, 5.7 ms** (5.9, 6.2 before), CPU wait 0, **GPU busy 6.6 ms (8.5 before: the upscale is gone, about 1.2–1.5 ms)**, 4 command buffers a frame (pass, shadow, pass, flip). In real time at 60 Hz (`ProfilePower.sh`, battle repro, two rounds, new / all three `--original-…` switches of today): CPU **32, 31% / 39, 39%** of one core; GPU utilisation 51, 52% / 53, 51% (the reading is system-wide and the GPU clock follows the load, so it does not show the 2 ms less busy time).
- **What the shadow pass costs on the CPU now** (sample of the Trabant battle, 5,522 samples; the shadow pass is a topic of its own, `TODO.md`): `shadow_pass_instead` waits for the GPU (`waitUntilCompleted`, 15% of the thread) and builds a `Vec<f32>` (7.7%); `shadow_texture_upload` is about 20% inclusive; its `drawn_over` of the whole twin (direct3d.rs, the end of the shadow pass) is why `paint_pixels` paints the whole background every frame, which was an inference before and is now read from the code.


## Shadow pass optimisation (2026-11-25)

Baseline (Trabant battle, `ProfileTrabant.sh bridge`, two rounds): frame 5.49, 5.61 ms; GPU busy 8.5, 8.3; buffers: pass 2.3, **shadow 3.0–3.1**, shadow map 1.08, facing 0.08, smooth 0.06. With `--shadow-debug 3` (no shading) the shadow buffer is still 1.7–1.9 ms: that is the pass's fixed cost (MSAA load, store, resolve), which this work did not touch. **The CPU's "wait 15%" came from `ProfileTrabant.sh sample` forcing `--profile-shadows`** (it waits at each stage); normal runs never wait. The sample no longer passes it.

Changes (every picture byte-identical, 144 of 144 frames of `CompareShadowFrames.sh`: Trabant at 3.5× every 100 frames to 2000, walk and first battle at 3× every 20 to 1000):
- **CPU:** the scenery values come from the renderer's depth cache (no per-frame `Vec<f32>`, no 307,200 `rd16` calls); the map's triangles, the facing points and the feet go straight into pooled buffers (or `setFragmentBytes`); the smoothing is skipped while the Z-buffer is the same buffer; `vertex_facing` and `mesh_faces` keep their hash and vectors. Frame 5.5 → 5.0–5.3 ms.
- **GPU:** a min-depth pyramid of the closed map (`min_map`, built in `Gpu::close`) lets `fragment_shadow` return at once where no map texel within the taps' reach is nearer than the point. Shadow buffer 3.0 → 2.3 ms, GPU busy 8.4 → 7.0 ms.
- The shadow map's own command buffers (`shadow map`, `facing`, `smooth`) now show in `--log-bridge`; `ProfileTrabant.sh bridge` prints the median of each.

### Shadow pass: second round, bounding the repaint (tried, removed)
Idea: mark as drawn over only the 3D's pixels and the 8×8 blocks of scenery where the map can matter (a CPU bound from the Z-buffer, the light view and an occupancy grid of the casters' depths), so the next background paint skips the rest. Result in the Trabant battle: painted pixels 307,000 → 139,000 and GPU `pass` 2.1 → 1.5 ms, **but the frame got 0.5 ms slower** (A/B with the bound switched off, three rounds each: 5.0–5.4 vs 5.6–5.9 ms) and `paint_pixels`' own CPU time did not fall: its loops cover the whole picture whatever the painted count. The bound itself cost 0.3 ms after optimising. In the walk, pixels skipped by the paint differ slightly from a whole repaint, because MetalFX's output at a pixel depends on the whole picture (a static pixel flickered in the baseline too, with shading off). Removed. A fix for the repaint would have to make `paint_pixels` skip unchanged rows, not mark fewer pixels. Fewer taps: see below.

### Fewer shadow taps (tried 2026-11-25, removed)
`fragment_shadow` looked up the 9 taps two apart first and took their answer for all 25 where they agree (none or all shadowed), behind `--original-shadow-taps`. **No measurable gain:** shadow buffer 2.29, 2.45, 2.41 ms (9 taps) against 2.27, 2.33, 2.37 ms (25), frame 5.0–5.4 ms both. The early-out already skips most pixels, and what is left is the pass's fixed cost (MSAA load, store, resolve), so the taps are not what the GPU spends its time on. It also changed about 30 pixels of 307,200 per frame (up to 40 of 765). Removed: a trade of exactness for nothing.

### Shadow map 1024² instead of 2048² (2026-11-25)
The map is fitted to the casters in the light's view (not aligned to the camera), so its texels cover only the characters and their soft-edge margin. At 1024² the map and its closing take **0.7 ms of GPU instead of 1.1** (Trabant battle, `shadow map` buffer 0.69, 0.75 against 1.08, 1.09); the frame stays 4.7–5.0 ms (CPU-bound), GPU busy 6.7 → 6.0–6.2 ms. Pictures are no longer byte-identical: pixels differing by more than 24 (sum of channels) at 640×480: Trabant frame 1500 576, battle frames 600 and 300 68 and 92. The user compared frames and the game and chose to keep it ("mostly good"). Walk and shadow strength unchanged; the closing's 2 texels now cover twice the world distance.

## Render scale (2026-11-25)

The twins (the GPU's pictures, `direct3d.rs`) can be smaller than the window's picture rectangle: `--render-scale auto|off|RATIO|HEIGHTp` (`render_scale.rs`, default auto: about 1440 high, 960 in Low Power Mode, off when that would keep more than 0.8 of the output; left alone with `--metal-scale`), upscaled by the window's present pass (`fragment_upscale`: bicubic, `--upscale-filter bilinear|bicubic`, `--upscale-sharpness 0-1`). Plan: `RUNTIME.md`; decision: `DECISIONS.md`.

### Measured: GPU cost against the twin's size (Trabant battle, `TRAB_SCALE=… ProfileTrabant.sh bridge`, unthrottled, 4× MSAA, two rounds each, ms a frame)

| Twin (`--metal-scale`) | Frame | GPU busy | GPU span |
|---|---|---|---|
| 4.5 (2880×2160, 4K high) | 4.81, 5.23 | 8.54, 8.47 | 4.75, 4.77 |
| 3.5 (2240×1680) | 4.73, 5.20 | 6.36, 6.59 | 3.00, 3.16 |
| 3 (1920×1440) | 4.77, 5.43 | 5.76, 6.39 | 2.74, 3.07 |
| 2.25 (1440×1080) | 4.75, 5.29 | 3.80, 4.21 | 1.72, 2.10 |
| 2 (1280×960) | 4.73, 5.05 | 4.31, 5.00 | 1.87, 2.24 |
| 1.5 (960×720) | 4.64, 4.89 | 3.66, 3.65 | 1.52, 1.53 |

- **The frame does not change** (4.6–5.4 ms at every size, CPU wait 0): the CPU chain limits it, as before. What falls is the GPU's busy time and span. From these `--metal-scale` runs: **4K-high → 1440 internal: busy −25 to −32%, span −37%; → 1080 internal: busy −50 to −55%, span −55%.** The 1440 figure is confirmed through the option itself (below), the 1080 one is not. The floor is about 3.7 ms busy (the shadow map's 0.6–0.8, the passes' fixed costs), so about 55–60% of the busy time at 4K-high follows the twins' pixel count, not 90%.
- The plan's linear model (13.1 ms at 4.5) overstated the absolute numbers (8.5 measured); the savings in per cent are about as modelled.
- At 4.5 / 3: `--msaa 1` 6.5 / 5.5–5.9 busy, `--msaa 2` 6.5 / 6.1 (against 8.5 / 5.8–6.4 with 4×): MSAA is 2 ms of 8.5 at 4K-high, little at 3. `--no-shadow-maps`: 2.4–2.7 / 1.4 busy (the shadow pass is 6 ms of 8.5 at 4K-high).
- **The option itself** (`TRAB_SCALE=4.5 --render-scale R`, three rounds alternating off / 0.667 / 0.5 / off, busy / span in ms): off 7.86 / 3.98, 7.87 / 3.86, 7.85 / 4.02, 7.51 / 3.57, 8.07 / 5.14, 7.74 / 3.87; **0.667 (1440): 5.83 / 2.77, 5.90 / 2.80, 6.17 / 2.90 (−21 to −29% busy, −25 to −45% span, frame 4.7–4.9 against 4.7–5.8)**; **0.5 (1080): 5.82 / 2.64, 5.76 / 2.60, 5.79 / 2.66**. So 0.667 matches the sweep, but 0.5 stays at 5.8 where the sweep's 2.25 gave 3.8–4.2: [INFERENCE, not looked into] something in the option's runs does not shrink with the twin; the −50% for 1080 is therefore from the sweep only. The GPU clock moves between runs (the first one-round try read off 7.27): compare within a run only.
- **Not included:** the window's present pass (bicubic, about 9 fetches a pixel at the output's size: estimated 0.1 ms, not measured: `--background` does not draw the window) and the interface layer (a 1.2 MB copy and upload a frame plus one more full-rectangle pass with a discard: estimated 0.1–0.2 ms GPU, 0.1 ms CPU, not measured). The twin still gets its own overlay paint, so the layer adds to the old cost instead of replacing it.
- **Pictures** (Trabant frame 1500, 4.5 output, `frame_N_shown.bmp`, crops of a character joined side by side): 0.667 bicubic is hard to tell from native; 0.5 is a little softer; bilinear at 0.667 is softer than bicubic.
