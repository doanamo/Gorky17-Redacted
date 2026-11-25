# Project history

What used to be in `PROJECT.md` and is now finished: the Phase 0–3 checklists, the Phase 1 go/no-go summary, the answered open questions and the status lines up to 2026-11-15. Kept verbatim as a record; `PROJECT.md` has the current plan. Details of each step are in the results files (`ANALYSIS.md`, `RECOMPILER.md`, `RUNTIME.md`).

## Roadmap checklist, Phases 0–3 (all done)

### Phase 0 — Setup
- [x] Extract the GOG installer to `Game/`
- [x] First look at the exe: sections, imports, compiler
- [x] Project guide (this file)
- [x] `git init` + `.gitignore` (no commits by Claude)
- [x] SHA-256 baseline of `Game/` + `Tools/Analysis/Scripts/VerifyGame.sh`
- [x] Cargo project for the Rust analyzer: `Tools/Analysis/Analyzer/` (Step 8)
- [x] Split this file (2026-11-14): the Phase 1 step results moved to `ANALYSIS.md`, the Phase 2 milestone results to `RECOMPILER.md`

### Phase 1 — Static analysis *(done 2026-11-13; see the Phase 1 summary)*
**Results of every step ("Step N" in this file refers to them): `ANALYSIS.md`.**
- [x] Install the analysis tools: Ghidra 12.2 + JDK 25; the headless analyzer runs
- [x] Headless Ghidra import + auto-analysis of `gorky17.exe` (Step 1)
- [x] Export the function list (`Functions.json`) and vtable candidates (`VTables.json`) to `Tools/Analysis/Output/` (Step 2)
- [x] Register the vtable targets (and pushed callback addresses) as functions, then re-measure coverage (72.7% → 86.5%)
- [x] ~~146 functions removed~~: not real. It was a counting artifact; `getFunctionCount()` includes the 147 imported functions (checked with `CheckCreated.java` + a before/after export diff)
- [x] Explain the 28 KB of orphan code: 81% is startup code for global objects + exception handler stubs (Step 4)
- [x] Create functions for the startup stubs/chains and exception handler stubs (Step 5): 99.6% of decoded code is now inside functions
- [x] Split the 5 constructors absorbed into their startup stubs; checked the 21 unreferenced vtables (Step 7): **function discovery done, 8,351 functions**
- [x] Explain the 112 KB of undefined bytes: 48% padding, 49% dead code (an unreachable island), 3% section tail (Step 6)
- [x] ~~Export cross-references and jump tables~~: not needed separately; switch tables are resolved in the analyzer, references via `CallGraph.json`
- [x] Identify the statically linked C runtime and libraries (Step 9): game 0x401000–0x4e4cdf, **libjpeg 6b** 0x4e4ce0–0x4f6162, **MSVC C runtime** 0x4f6163–end
- [x] Export the call graph (`CallGraph.json`)
- [x] Coverage report: every byte of `.text` classified (Steps 1–7)
- [x] Indirect calls/jumps: vtables (231), callbacks (944), startup table (961), switch tables (79 resolved, 47 left) (Steps 2–8)
- [x] Usage report: imports by caller, run-time loading, COM, video, display mode (Steps 9, 11); DirectDraw method details deferred to Phase 3 logging
- [x] Independent cross-check with our own Rust analyzer (`iced-x86`): 99.8% match (Step 8); instruction inventory (Step 10)
- [x] Go/no-go review for Phase 2: **go** (Phase 1 summary)

### Phase 2 — Recompiler *(design approved 2026-11-13: `Tools/Recompiler/Design.md`; done 2026-11-14)*
- [x] Design proposal written (2026-11-13)
- [x] Decisions: **plain C** (revised 2026-11-14), x87 as `double`, ~~instruction tests against Unicorn~~ (dropped with M6), continuations via `setjmp`/`longjmp`
- [x] M1: skeleton, simple functions emitted, compiled and run (2026-11-14; see M1 results)
- [x] M2: all integer instructions + flags; every function emitted (2026-11-14; see M2 results)
- [x] M3: control flow: switch tables, shared code, calls into the middle of functions, the dispatch table (2026-11-14; see M3 results)
- [x] M4: x87 FPU, MMX, string instructions, `cpuid` (2026-11-14; see M4 results)
- [x] M5: exception prototype (one `throw`/`catch` end to end) (2026-11-14; see M5 results)
- [x] ~~M6: instruction tests for all 128 mnemonics against Unicorn~~ **dropped** (2026-11-14): covered by the Rosetta tests of M2–M5; running the game finds the rest (decision log)
- [x] M7: link with a stub runtime; the program reaches `WinMain` (2026-11-14; see M7 results)
- [x] After M7: pointer-only code (86 functions added) and the 20 copied routines as hand-written C (2026-11-14)

**Results of every milestone: `RECOMPILER.md`.**


### Phase 3 — Runtime (in Rust) *(plan revised 2026-11-14: software renderer first; done 2026-11-15: the game is playable, the user finished the first battle; the items left open moved to Phase 4, see the decision log)*
**First iteration: the game draws everything itself.** The runtime makes the game pick its "Software Renderer" device, so triangles go through the game's own span routines (already C, `copied_spans.c`) into DirectDraw surfaces. DirectDraw is then just memory surfaces shown in a window. Direct3D gets only stand-ins for what setup calls (`QueryInterface(IDirect3D3)`, `EnumDevices`, `FindDevice`, `EnumZBufferFormats`; logging shows the rest). Direct3D 6 on Metal is Phase 4b.

Milestones, in order; each is done when its check is in `TestRuntime.sh`:
- [x] Loader: map the exe image into the 4 GB block and resolve imports to our stubs (M7, `loader.rs`)
- [x] **R0 Foundations** (no picture yet)
  - [x] Interface between recompiled C and the Rust runtime: plain C-compatible functions (`extern "C-unwind"`) for every import and COM method; follow `Tools/Recompiler/Design.md` section 15. The runtime routes `RaiseException`, `RtlUnwind` and `RT_NESTED_HANDLER` to the C in `native.o` (done in M7); COM vtables in guest memory with placeholder addresses
  - [x] **Guest null pointers crash** (2026-11-14): guest addresses 0x0–0xffff are inaccessible, as on Windows; a touch there stops the program with the guest address, read or write, and the function (`Source/Native/src/memory_guard.c`; details in `RUNTIME.md`)
  - [x] A real heap (2026-11-14): `heap.rs`, freed blocks reused, best fit with merging, bookkeeping outside guest memory, overruns reported (details in `RUNTIME.md`)
  - [x] `VirtualAlloc`/`VirtualFree` and file views (2026-11-14): regions reused, uncommitted memory always zero, RAM given back to macOS (`virtual_memory.rs`)
  - [x] **The registry** (2026-11-14): `registry.rs`, kept in `Saves/Registry.reg` (Windows' `.reg` text format); starts with what GOG's installer writes (`src`, the install folder, without which the game stops); details in `RUNTIME.md`
  - [x] **Writing files to `Saves/`** (2026-11-14): new files and their folders are created in `Saves/`, originals are copied there before they change, `Game/` is never touched; `FindFirstFileA` reports file times (the newest save is picked by them); details in `RUNTIME.md`
  - [x] **Thread model** decided (2026-11-14): a real second thread, like Windows. Built when the game first calls `CreateThread` (loading, R3), so it can be tested on the real thing
  - [x] **Deterministic clock** (2026-11-14): `clock.rs` holds every clock the game reads; `--deterministic` gives a virtual clock (starts 2000-01-01, 1 ms per reading, `Sleep` advances it); two runs to `WinMain` print the same log (details in `RUNTIME.md`)
  - [ ] *(moved to Phase 4)* **Deterministic mode, the rest:** ~~input from a script~~ (done 2026-11-15: `--input`, by frame), ~~a hash of every shown frame in the log~~ (done with R2: `frame N` and `screen N` lines), ~~the loading-screen thread~~ (done 2026-11-15: one thread at a time, `threads.rs`). Two runs must print the same log
  - [ ] *(moved to Phase 4)* Optional, needs Rosetta reinstalled once (ask first): save the real-x86 results of the flag, string and x87 tests as a committed answer file, so the 19 skipped checks run again without Rosetta. The answers are facts about the CPU, not game data
- [x] **R1 Window** (2026-11-14): `winit` 0.30; its event loop owns the main thread, the game runs on its own thread (`window.rs`); USER32 window class, window, messages, cursor (`user32.rs`). A 640×480 window opens and the first missing function is `DDRAW.DLL!DirectDrawEnumerateA` (details in `RUNTIME.md`). Not yet exercised: the message loop itself (the run stops before it)
- [x] **R2 DirectDraw, first picture:** how the game picks its device (open question); device and mode enumeration; surfaces as memory (16-bit), lock, blit, flip, shown in the window through Metal; gamma can wait. **Every method call is logged**, which answers the open question about the DirectDraw/Direct3D methods used. Done when the first frame appears and its hash is checked
- [x] **R3 Main menu:** *(2026-11-15: the menu is reached and drawn, mouse and keyboard work, the golden run plays it: `RUNTIME.md`, "The main menu" and "Mouse and keyboard"; the loading thread runs one at a time with the main thread, `threads.rs`, "New game")* mouse and keyboard (`GetAsyncKeyState`, `GetCursorPos`, messages), the thread, **the menu's background video** (needs R5's player first; decision log 2026-11-14). Done when a scripted run reaches the main menu: the **golden run**, its frame hashes checked by the test from then on
- [x] **R4 Sound** *(2026-11-15: Miles' 8 functions answered, WAV and MP3 decoded, mixed and played through `cpal`; the dialogue waits for its speech; `--save-sound` records deterministic runs: `RUNTIME.md`, "Sound"; the videos' sound too, lined up with their pictures: "The videos' sound"; left: the registry volumes, listening on the Mac)*: replace the stand-in with real sound behind the same 8 Miles "quick" functions:
  - `AIL_quick_startup` (digital, no MIDI, 44.1 kHz, 16-bit, stereo; called again after each video), `AIL_quick_shutdown`; `AIL_quick_load_mem` (a sound file in memory → a handle), `AIL_quick_unload`; `AIL_quick_play` (loop count), `AIL_quick_halt`, `AIL_quick_set_volume` (volume and pan, 0–127), `AIL_quick_status` (the game waits for 3)
  - find which formats the game hands to `AIL_quick_load_mem` (WAV likely; the registry option `mp3` suggests MP3 music) and decode them in Rust
  - mix in Rust; output through `cpal` (Core Audio) on its own audio thread (crate download: ask first)
  - deterministic mode: no audio device; playing positions and `AIL_quick_status` follow the virtual clock, so a run stays repeatable
  - *(moved to Phase 4)* the volumes the game keeps in the registry (`mvolume`, `cvolume`, `vvolume`, `sound`)
  - video sound is separate (DirectShow, with the videos)
  - done when the log says "Miles initialization successful", the first sounds play, and two deterministic runs still match
- [x] **R5 Video** *(needed for the main menu, so before or with R3)*: the 15 `.asf` files (`Tools/Analysis/Scripts/AsfInfo.py`): 14 are **MS-MPEG-4 v3 video (`MP43`) with WMA v1 sound**, one (`incubus.asf`) MS-MPEG-4 v1 (`MPG4`) with MP3 sound; 640×180 (13), 640×320, 480×256; sound 44.1 kHz stereo. macOS can't decode these (AVFoundation has no ASF/WMV), so FFmpeg's libraries decode them (decided).
  - The game's side: DirectShow's multimedia stream (`CoCreateInstance` in `f_00436940`, then `IAMMultiMediaStream`, `IDirectDrawMediaStream`, a stream sample on a DirectDraw surface); the player `f_00436ae0` locks that surface each frame and copies it into its picture itself. So our part is the DirectShow subset plus decoding into the surface; it needs DirectDraw surfaces first (R2)
  - video sound plays while Miles is shut down (the player stops Miles before a video and restarts it after); without sound (until R4) the video plays silently
  - **Decoding: FFmpeg's libraries, unmodified** (decision log, 2026-11-14): `libavformat` (ASF) and `libavcodec` (MS-MPEG-4 v3 and v1, WMA v1, MP3), **linked dynamically**, so the LGPL only asks us to ship its license, credit, its source (or an offer) and keep it replaceable. For the release, a **minimal LGPL-only build** of FFmpeg (only the ASF reader and these four decoders), not a general one: a GPL build (Homebrew's, for example) would put the whole program under the GPL, the game's recompiled code included. **Built** by `BuildFFmpeg.sh` from FFmpeg 9.0.2 (`RUNTIME.md`, "FFmpeg, built from the official release"). Rust calls it directly through generated, committed bindings (`Tools/Bindings`); linked, version-checked at start-up
  - **Checks:** decoded frames saved as images and looked at, their hashes fixed in the tests once right, the frame count and timing matched to the file's duration
- [x] **R6 Into the game:** new game, the first location and the first battle with the software 3D path; extend the golden run. **Measure speed here** (frame time in the menu and in battle); only if it's too slow do the recompiler's speed items (registers in locals) come up

### Phase 4b — finished items (moved from PROJECT.md, 2026-11-16)
- [x] Log what the Direct3D path calls (2026-11-16): `--direct3d`, a "Direct3D HAL" device, record-only stand-ins and a census. Pretransformed vertices (FVF 0x2c4) only; 3D = characters and effects, the rest is CPU-drawn; ~5 Locks per frame; the Z-buffer is written by the CPU and read back (`measure_zbuffer_depths`). `RUNTIME.md`
- [x] Decide how CPU drawing and high-resolution Metal drawing combine (2026-11-16, layers; decision log)
- [x] Implement that subset on Metal (2026-11-16, `direct3d.rs`): high-resolution twins of the back buffer and Z-buffer, read back on Lock, the game's pixels painted in on Unlock; perspective-correct; scale follows the window. `RUNTIME.md`
- [x] Compare with the Software Renderer's picture (2026-11-16): battle the same (sharper, smooth translucency); main menu darker (its multiply blend: the Software Renderer's own routine is ~1.7× brighter; Metal follows Direct3D)
- [x] Metal the default, `--software` for the Software Renderer, `--metal-scale` (was `--direct3d-scale`) (2026-11-16; the user hasn't looked at it on screen yet)

## Roadmap summary (moved from PROJECT.md, 2026-11-17, when the roadmap section was removed)

- **Phase 0 — Setup** (2026-11-12/13)
- **Phase 1 — Static analysis** (done 2026-11-13, verdict go): 8,351 functions, every byte of `.text` classified. `ANALYSIS.md`; summary below
- **Phase 2 — Recompiler** (done 2026-11-14): M1–M5, M7 (M6 dropped); every instruction translates. `RECOMPILER.md`
- **Phase 3 — Runtime in Rust** (done 2026-11-15): R0–R6, the game is playable. `RUNTIME.md`
- **Phase 4 — Playable** (done 2026-11-17): Mac window, cursor, menus, quick save, the user's fixes; the open items about the game moved to `TODO.md`, the rest dropped
- **Phase 4b — Direct3D 6 on Metal** (done 2026-11-17): Metal the default, 4x MSAA, MetalFX, camera and characters drawn between ticks
- **Phase 5 (re-implement in Rust) and 5b (modding):** dropped 2026-11-17, progressive hooking instead (`PROJECT.md`, decisions)
- **Phase 6 — Release:** its items moved to `TODO.md` (Release), 2026-11-17
- **Option (undecided), web version via WebAssembly:** moved to `TODO.md` (Release)

## Answered open questions

- [x] ~~Which DirectDraw/Direct3D methods does the Direct3D path use?~~ (2026-11-16, Phase 4b step 1, `--direct3d` census): `DrawIndexedPrimitive`/`DrawPrimitive` with pretransformed vertices (FVF 0x2c4) only, `SetTexture`, `SetRenderState` (D3D5-style states), `BeginScene`/`EndScene`, `Clear2`, surface `Lock`/`Unlock`, `GetDDInterface`, `IDirect3DTexture2`. No vertex buffers, transforms, lights or texture stage states. Details in `RUNTIME.md`.
- [x] ~~What does `CoCreateInstance` create?~~ `CLSID_AMMultiMediaStream` / `IAMMultiMediaStream`: DirectShow multimedia streaming, which plays the 15 `.asf` cutscenes into DirectDraw surfaces (Step 11)
- [x] **Code copied into `.data` and run there** (found 2026-11-14, done: hand-written C, see "Pointer-only code and copied code results"; corrects Step 10's "no self-modifying code"): `.text` is never written, but the game copies **20 routines** out of it into fixed, 32-byte-aligned buffers in `.data` (which Windows 98 executes), **patches** them and calls the copies through pointers. Study: `analyzer code-copies` (`Tools/Analysis/Analyzer/src/code_copies.rs`, log `Logs/CodeCopies.txt`, 14 checks in `RunReports.sh`).
  - **Who copies:** `f_0043b500` 16 routines (0x43b6c0…0x43c780, 190–526 bytes, pointers in 0x63e0a4…0x63e0e0); `f_0040cba0` one of 3 by color depth (0x40ca20 / 0x40caa0 / 0x40cb20, pointer in 0x53d0e0, buffer 0x53d100, set up once by `f_0040cc30`); `f_00481090` the MMX routine 0x480f90 (249 bytes, pointer in 0x6b4c60, buffer 0x6b4b40).
  - **What's patched:** all 20, **147 patches**: 58 immediates and 73 displacements (constants and table addresses burned into instructions: shift counts, masks, pitches, sizes), 12 ModRM bytes (0x480f90: each `psrlw`/`psllw mm, n` is switched between right and left shift by the pixel format), and **4 that land on opcodes**: at 0x43d506 the game applies 0x43bd00's patcher (`f_0043d880`) to the 0x43be40 copy and then runs it (`f_0043a550`). On Windows that would corrupt the copy: a game bug on a path that probably never runs (unconfirmed).
  - **When:** the 16 table routines are patched right before each use by small patcher functions (`f_0043d6a0`…`f_0043db00`, `f_0043c920`/`9e0`/`a10`) with per-call values (positions, sizes, colors), then passed as argument 4 to 8 drawing functions that `call [esp+N]` (`f_00438eb0`, `f_004393e0`, `f_00439840`, `f_00439ca0`, `f_00439fa0`, `f_0043a550`, `f_0043a9d0`, `f_0043ae50`). The other 4 are patched at setup and called directly (`call [0x53d0e0]` at 0x40d2e7, `call [0x6b4c60]` at 0x4818d8). So the patched bytes are really the routines' **parameters**: this is how the game specializes its 16-bit drawing routines (565 vs 555 pixel formats, clipping, sizes). The 16 table routines are the span loops of the game's own triangle rasterizer, the "Software Renderer" (Step 12 correction).
  - **Safe to move:** no routine has a relative jump or call that leaves it (0).
  - Unexplained: one "passed as argument 7" to `f_0043d790` (likely a push sequence across a branch; doesn't change the picture).
  - **Decided: option B**, hand-written C (decision log). Options considered: (A) the recompiler translates each routine as a **template** whose patched bytes are read from the copy at run time (`M32(copy + 0x9a)` instead of a constant; a ModRM switch becomes an `if`), and the runtime runs the template when the game calls a buffer address; before running, it compares the copy's unpatched bytes with the original and stops with a message if anything else changed (catches the 4 opcode patches if that path ever runs). Patch offsets come from the study, kept as a committed list. (B) hand-written C for each of the 20 routines (1,891 instructions, some MMX) reading the same patched values: more work, easy to get wrong. (C) an x86 interpreter for the copies: rejected direction (no emulation).
- [x] ~~Run-time loading?~~ `winmm.dll!timeGetTime`, `user32.dll!MessageBoxA`/`GetActiveWindow`/`GetLastActivePopup`, `DDRAW.DLL!DirectDrawEnumerateExA`, `KERNEL32!IsProcessorFeaturePresent`. Nothing that could modify code (Step 11)
- [x] ~~Which video player runs?~~ **Always the DirectShow/ASF player** (Step 13):
  - The intro sequence (FUN_0040fa10) and FUN_00413380 play videos through **FUN_0045d620**, which builds `<game folder>avi\<name>`, lower-cases it, **replaces `.avi` with `.asf`**, and calls the DirectShow player **FUN_00436ae0**.
  - Around each video it shuts Miles down and restarts it with `AIL_quick_startup(1, 0, 44100, 16, 2)` = **44.1 kHz, 16-bit, stereo**.
  - The old AVIFile player (FUN_0045d240 → FUN_0045cfb0) is **dead code**: it's referenced nowhere. The AVIFile/`ICLocate`/`ICSendMessage` imports are only used by it, so they get logging stubs.
- [x] ~~Window, input and sound library~~ **winit and purpose-built crates** (decision log, 2026-11-14).
- [x] **Miles Sound System until R4:** **decided, "no sound"** (decision log, 2026-11-14): `AIL_quick_startup` fails and the game runs silently on its own path; sound is planned in R4 (checklist).
- [x] **How do we decode the videos?** **Decided: FFmpeg's libraries, unmodified and linked dynamically** (decision log, 2026-11-14; replaces the same day's "our own decoders").
- [x] **How does the runtime call FFmpeg?** **Decided: from our own Rust code**, no C glue, no `ffmpeg-next` (decision log, 2026-11-14).
- [x] **How are the Rust declarations of FFmpeg made?** **Decided: generated by `Tools/Bindings` (bindgen) and committed** (decision log, 2026-11-14).
- [x] **How does winit fit the game's own message loop?** **Decided: the winit way** (decision log, 2026-11-14): winit's event loop owns the main thread, the game runs on its own thread; window events go into a queue that `PeekMessageA` reads, and game code never runs inside a winit callback.
- [x] **How the game's one thread runs** (found in the plan review, 2026-11-14). **Decided: like Windows, a real second thread** (decision log, 2026-11-14). It is the loading screen between scene changes and before combat (confirmed by the user). `f_00410ef0` (called from `f_0041f090` and 0x41fe1b) creates it; `f_00410f50` is its body: while a flag is set and the game's window is in front (`GetForegroundWindow`), it calls `f_004080c0`, `f_0040be30`, `f_0041b920`, `f_004081c0` and sleeps; it ends with `ExitThread`. The main thread stops it and waits in `f_004110a0` (`Sleep` loop). They coordinate through plain bytes at 0x54c78b–0x54c794. It looks like a loading-screen animation (inferred from the call pattern, not confirmed). Why it matters:
  - a second thread would draw, while macOS wants window work on the main thread;
  - the runtime's state (`static mut STATE`) is single-thread only;
  - two real threads sharing plain variables is fragile in optimized C on arm64 (the compiler may keep a value in a register; arm64 orders memory writes more loosely than x86).
  - **Studied 2026-11-14** (`ThreadStudy.py`, details in `RUNTIME.md`): no synchronization functions at all; `Sleep` is called only by the three thread functions; the main thread pauses the animation around its loading work. **The original game can hang:** `f_0041cc00` reads the busy byte once and then loops forever if a frame is half drawn.
  - Considered and set aside for now: one thread at a time, switching at `Sleep` plus a 20 ms rule (the main thread never calls `Sleep` while loading, so `Sleep` alone would never run the thread); never running the thread.
- [x] How does the game choose its graphics device? **Answered (2026-11-14, `RUNTIME.md`, R2):** both. `WinMain` always shows the game's own driver dialog (template 0x65, procedure `f_00401730`); `rmode` in the registry only preselects, and OK saves the choice there (full screen on). "Software Renderer" is the first list entry, a copy of a 640×480 software device that can draw in a window; with no such device the game stops. **Decided: the runtime answers the dialog itself** (decision log, 2026-11-14).
- [x] ~~**Deterministic mode with a real second thread:**~~ **Settled 2026-11-15:** threads run one at a time in every mode (decision log), so deterministic runs switch at fixed calls. when the loading screen draws its frames depends on timing, so frame hashes would differ between runs. Option: in deterministic mode only, run the thread one step at a time at fixed points (or not at all). Decide with the deterministic mode (R0).
- [x] ~~Does the main menu play a video in the background?~~ **No** (2026-11-15): the menu draws a still picture with a moving lens flare, its code calls no video player, and no video played in 59,000 menu frames (`RUNTIME.md`, "The main menu"). The user doesn't recall it being a real video (perhaps a picture with an animated effect). The decision log's 2026-11-14 reason for doing videos first stands corrected; the videos were needed anyway (start-up, cutscenes).
- [x] ~~Should `Flip` wait for the screen's refresh?~~ **Yes, done 2026-11-15** (decision log): it waits for the next of 60 refreshes a second, virtually in deterministic mode; the menu now runs at 60 frames a second (it ran at about 320 virtual ones before, and in real time as fast as the CPU allowed).

## Phase 1 summary: go/no-go for the recompiler (2026-11-13)
**Verdict: go.** `gorky17.exe` is a good candidate for static recompilation.

**What we know:**
- **Code map:** 8,351 functions; every byte of `.text` classified.
  - 88.8% is code in functions, cross-checked by an independent decoder (99.8% identical boundaries).
  - ~5% is dead code, ~5% padding.
  - Parts: game 833 KB, libjpeg 6b 70 KB, MSVC C runtime 53 KB. All three get translated.
- **How code is reached:** direct calls, 231 vtables, 944 callbacks, a 961-entry startup table, 373 exception handler stubs, 79 resolved switch tables, shared code (jumps into the middle of functions), tail calls.
- **Instructions:** 289,583 reachable, 128 mnemonics. Almost all 386 integer code, plus x87 FPU (7.5%), a handful of MMX, a CPU check with `cpuid`. No self-modifying code in `.text` (but 20 routines are copied into `.data` and patched there: found 2026-11-14, see the open questions).
- **C++ features:** exceptions on (35 throw sites, 29 catch blocks, 552 unwind pieces, `fs:[0]` chain); no RTTI.
- **Windows surface:** 136 imported functions in use (80 by the game, 49 by the C runtime, 7 both; the AVIFile ones only by dead code), plus 4 loaded at run time. COM: DirectShow's multimedia stream (ASF cutscenes). **Graphics: DirectDraw + Direct3D 6 at 640×480, 16-bit.** Sound: 8 Miles "quick" functions, 44.1 kHz 16-bit stereo.

**What the recompiler (Phase 2) must handle:**
- all integer x86 with exact flags
- the x87 FPU incl. rounding/control words
- `rep` string instructions
- `fs:[0]`
- MMX moves and an emulated `cpuid`
- indirect calls and jumps through a dispatch table, with a run-time check that logs unknown targets
- jumps into the middle of functions
- tail calls
- C++ exception unwinding (in our runtime)

**Still open (none blocks Phase 2):** the exact DirectDraw/Direct3D 6 methods used (answer by logging in Phase 3). Answered since: 16-bit color, rendering = DirectDraw + Direct3D 6 (implemented on Metal), video = DirectShow/ASF only, every unresolved indirect jump explained (Steps 12–13).

**Rebuild:** `Tools/Analysis/Scripts/RebuildAnalysis.sh` rebuilds the Ghidra state; the read-only steps (8–11) are re-run with the commands in their sections.

## Status lines up to 2026-11-15

- **Done:** Phase 0 (setup), Phase 1 (analysis; verdict: go), Phase 2 (recompiler: M1–M5 and M7; M6 dropped), pointer-only code and copied code, the Step 12 correction, Phase 3 (runtime: R0–R6, the game is playable).
- **Where the game is:** 8,439 functions, every instruction translates. `Build/gorky17` is a native Mac program that **plays the game**: start-up videos with sound, the main menu, a new game with its cutscene, the first location's dialogue, saving and loading, and battles (the user finished the first one), all drawn by the game's own Software Renderer in a 640×480 window, with mouse, keyboard and sound (Miles on `cpal`, video sound through FFmpeg). Code the game copies or generates at run time runs as hand-written C.
- **Checks, all ok:** `RebuildAnalysis.sh` 29, `RunReports.sh` 179, `TestRecompiler.sh` 54 (19 more skipped without Rosetta), `TestCopiedCode.sh` 59, `TestRuntime.sh` 92, `BuildFFmpeg.sh` 12.
- **Plan reviewed and revised (2026-11-14):** Phase 3 starts with the game's own Software Renderer and has milestones R0–R6; Direct3D 6 on Metal moved to Phase 4b; new open questions (thread, device choice, reference, exe versions, prebuilt binaries). Window and input: `winit`. This file was split (results moved to the two `RESULTS.md` files).
- **Thread study done and decided:** the second thread is the loading screen; it runs as a real thread, like Windows (built in R3, when the game first creates it); reconsidered in the rewrite.
- **Left open on purpose** (decide when the milestone needs it): the crates beside winit, how winit fits the game's message loop, deterministic mode with the real thread.
- **R0 started:** guest null pointers now crash with a report (guest address, read or write, function); `RUNTIME.md` holds the runtime's detailed results.
- **R0: a real heap** (`heap.rs`): freed blocks are reused; the startup ends with 18 blocks, 189,540 bytes in use.
- **R0: regions** (`virtual_memory.rs`): `VirtualAlloc`/`VirtualFree` and file views reuse address space; uncommitted memory is always zero.
- **R0: the registry** (`registry.rs`): kept in `Saves/Registry.reg`; starts with the installer's values, so the game finds its install folder.
- **R0: writing files** (`files.rs`): everything the game writes lands in `Saves/` (originals copied first); folder searches report file times.
- **R0: the deterministic clock** (`clock.rs`): all time comes from one place; `--deterministic` makes two runs see the same times. Scripted input and frame hashes come with R1 and R2; the COM tables of the interface item with R2's first DirectDraw object.
- **R1 done: the window** (`winit` 0.30, `window.rs`, `user32.rs`): winit owns the main thread, the game runs on its own; the game's window opens (640×480) and the run reaches DirectDraw.
- **R2 started: how the game picks its device** is known: an always-shown driver dialog, preselected from `rmode`; "Software Renderer" is its first entry.
- **R2: the device list and the driver dialog work** (`ddraw.rs`, `dialog.rs`): DirectDraw objects are COM objects in guest memory whose methods are traced like Windows functions; the game lists "Software Renderer", the runtime chooses it, the game saves `rmode`. The run now stops at the Miles Sound System (`MSS32.DLL`), before the device is applied.
- **R2: no sound until R4** (`miles.rs`): Miles' start-up fails on purpose and the game goes on silently; R4 is planned in detail. The run now stops at `OLE32.DLL!CoInitialize` (COM, for the DirectShow videos).
- **R2: COM and full screen** (`ole32.rs`, `user32.rs`): COM starts; the game applies "Software Renderer", switches to full screen and runs its message loop; its renderer's DirectDraw setup begins. The videos (DirectShow, `CoCreateInstance`) aren't reached yet.
- **Videos studied:** the main menu needs one (user), so video moves before or with R3; the files are MS-MPEG-4 v3 + WMA v1 (one MS-MPEG-4 v1 + MP3); how to decode them is open. The Mac window stays a window for now.
- **Video decoding decided:** FFmpeg's libraries, unmodified and dynamically linked (a minimal LGPL-only build for the release). The project will be open source, probably MIT.
- **FFmpeg built** (`BuildFFmpeg.sh`, called by `BuildGame.sh`): FFmpeg 9.0.2 downloaded from ffmpeg.org, checksum recorded, built with only the ASF reader and the videos' decoders; 5 libraries, under 4 MB, "LGPL version 2.1 or later".
- **FFmpeg linked** (`ffmpeg.rs`): the runtime calls it from Rust through `ffmpeg_bindings.rs`, which our tool `Tools/Bindings` (bindgen) generates and we commit; at start-up the runtime checks each loaded library is compatible with the bindings (same major version, at least as new), so users can swap in later compatible releases. Nothing is decoded yet (R5).
- **R2: the renderer's setup studied** (`RUNTIME.md`): six steps in `renderer_setup` (`f_004377b0`): cooperative level, Direct3D's device search and Z-buffer formats, display mode and surfaces (primary, back buffer), Z-buffer, Direct3D device, viewport. Even the Software Renderer needs this Direct3D setup (not its drawing): 4 new interfaces, 14 methods.
- **R2: the renderer's setup answered** (`ddraw.rs`): surfaces are 16-bit pictures in guest memory; 4 new interfaces, 16 methods; every setup call succeeds and the first frame begins.
- **R2: the first frames** (`ddraw.rs`): clear, flip (front and back buffers swap memory), device caps, texture formats, lock; 12 black frames with picture hashes in the trace, then the first video. The mouse stays at the centre until input is connected.
- **R2: frames in the Mac window through Metal** (`display.rs`): RGB 565 texture, one triangle, nearest sampling; proved by an off-screen read-back test; `--test-picture` shows color bars.
- **R5: the video player studied:** DirectShow's multimedia stream with one sample on a DirectDraw surface; the game locks it and copies the rows itself.
- **R5: the start-up videos play** (`amstream.rs`, `ffmpeg::Video`): DirectShow's multimedia stream on FFmpeg; the game draws them straight onto the screen; video sound silent until R4. Unfocused, the game pauses (`WaitMessage`) like on Windows.
- **R3: the main menu shows** (`ddraw.rs`): the Software Renderer draws it itself; the run only lacked the render states two helpers set without asking which renderer draws. New `--quit-after-frames` for exact deterministic ends; the copied span code is traced once per address.
- **R3: mouse and keyboard** (`input.rs`, `keys.rs`): the Mac's input reaches the game as Windows messages; the menu reacts (the flare follows the mouse, clicks and Escape work). **The golden run** (`GoldenRun.txt`, `--input`) plays the menu in every TestRuntime run. Not yet tried by hand in the real window.
- **Screen refresh:** `Flip` waits for the next of 60 refreshes a second (`clock.rs`), as `DDFLIP_WAIT` does on Windows; the menu runs at 60 frames a second and its background's wave animation now shows. Real-time pacing not yet watched in the window.
- **R6: new game to the first location** (`threads.rs`, `RUNTIME.md`, "New game"): the cutscene plays, the loading thread runs (one thread at a time, 20 ms slices), the first location shows with its opening dialogue. New `--skip-intro-videos` for quicker runs. Not yet tried: the dialogue's end, control and the first battle.
- **R4: sound** (`miles.rs`, `audio.rs`): Miles starts, the game's WAV effects and MP3 music and speech play through `cpal`; Miles' status numbers (3 = playing) read from the game's code; `--save-sound` records a deterministic run (a recording was sent to the user). Left: the videos' sound, the registry volumes; not yet heard on the Mac itself.
- **R4: the videos' sound** (`amstream.rs`): each video's sound stream is decoded by FFmpeg and played through the mixer with its pictures (topware's and the cutscene's start 0.2 s after the first picture). Left for R4: the registry volumes; not yet heard on the Mac itself.
- **R6: the first battle** (`RUNTIME.md`, "The first battle"): through the dialogue to control, a save in slot 1 from the in-game menu, then south-west into the first battle; a hero moves in it. The battle's JPEG loading picture needed the game's **run-time generated pixel converters** (`generated_code.c`, decision log), plus `OutputDebugStringA` (the game's debug lines are printed) and `CompareFileTime` (the load menu). `ReproBattle.sh` starts at the battle from a kept save. Not yet tried: fighting (weapons, attacks, enemy turns), the north-east path, real-time play in the window.
- **Phase 3 done (2026-11-15):** the user finished the first battle in the real window; game speed right (60 frames a second, capped by `Flip`), sound good. Items left open moved to Phase 4 (decision log).
- **Phase 4: any window size and full screen** (`display.rs`, `window.rs`, decision log): resizable window, 4:3 picture with black bars, sharp bilinear scaling, full screen (green button, Ctrl+Cmd+F, `--fullscreen`), mouse mapped through the picture's rectangle. Checked by unit tests (fit, the mouse, Metal into a wide window) and a clean full-screen start; not yet looked at by the user.
- **Phase 4: skipping videos, background runs** (`RUNTIME.md`, "Skipping videos and background runs"): the game's player stops on Escape; input scripts can press a key during a video (`video`), so repros skip the cutscene; repeated pictures no longer go to the window (the video player's redraws flooded the window's thread, delaying keys and full screen); `--background` runs without window, focus or sound, used by every TestRuntime run and for repros. Real keys during videos not yet checked on screen.
- **Phase 4: the cursor, step 1** (`RUNTIME.md`, "The cursor and replacement hooks"): the cursor is `mouse.spr` (17 frames) drawn into the picture by `draw_sprite_frame` (`f_0041b920`); replacement hooks (`Source/Native/hooks.txt`, decision log) let the runtime take that over; `--trace-cursor` shows the pointer and the battle's crosshairs. A panic now ends the program instead of hanging it.
- **Phase 4: the Mac's cursor** (`RUNTIME.md`, "The Mac's cursor with the game's pictures"): the game's cursor frames become the Mac's own cursor, sharp at any size, hidden in videos; decoding checked against the game's drawing; the main menu's lens flare stays the game's. Not yet looked at by the user.

## Status lines 2026-11-16/17 (moved from PROJECT.md, 2026-11-17)

- **Checks, all ok:** `RebuildAnalysis.sh` 29, `RunReports.sh` 191, `TestRecompiler.sh` 54 (19 skipped without Rosetta), `TestCopiedCode.sh` 59, `TestRuntime.sh` 7 (smoke) / 112 (all), `BuildFFmpeg.sh` 12.
- **Phase 4 so far:** window sizes and full screen, video skipping, `--background`, replacement hooks, the Mac cursor and cursor hold, the loading spinner, the user's fixes (`TODO.md`). Not yet looked at by the user: full screen, keys during videos, the Mac cursor, the cursor hold, the six untested target-mode cancels.
- **Phase 4b (2026-11-16):** the census, then Direct3D on Metal (`direct3d.rs`, the default since the same day; `--software` for the old picture): battle and menu drawn by the GPU at the window's size, 4x multisampling. The inventory's smear fixed; the UI follows the mouse every frame (the game's 30 ticks a second stay); characters no longer show in front of scenery at odd window sizes (the Z-buffer calibration answered exactly, `depth_calibration.rs`). `TestRuntime.sh all` 112 ok (new `direct3d` group).
- **2026-11-17:** the camera and the characters drawn between ticks (`camera.rs`, `characters.rs`): scenery and characters move on every frame instead of every other one (`RUNTIME.md`, "The camera between ticks", "The characters between ticks"); the characters not yet seen by the user.
- **Next:** the user tries the camera and Metal on screen; then the background as a GPU plane (fractional camera positions).

## Status lines up to 2026-11-23 (moved from PROJECT.md, 2026-11-23, when the status section was removed)

- **Done:** Phases 0–4 and 4b. `Build/gorky17` plays the game natively: Direct3D on Metal by default (`--software` for the game's own renderer), resizable window and full screen, Mac cursor, sound and video, smooth camera and characters, quick save, "continue", and the user's fixes.
- **Checks, all ok (last full runs):** `RebuildAnalysis.sh` 29, `RunReports.sh` 196, `TestRecompiler.sh` 58 (19 skipped without Rosetta), `TestCopiedCode.sh` 59, `TestRuntime.sh` 6 (smoke) / 116 (all, 2026-11-20), FFmpeg's checks in `BuildGame.sh` 12.
- **Performance (2026-11-20):** a profile of a location: the characters' cost is our per-draw work and the game's own shadow fill, not their triangles; three cuts made (`RUNTIME.md`, "A location's frame"). Skipping the Lock's wait for the GPU was tried and taken out: it saved no CPU time; the GPU's work (about 7 ms a frame at 3.5×) is the larger cost now.
- **Smooth models (2026-11-21):** on by default (the user's choice); adds about 1.1 ms a frame (battle, 3x; `RUNTIME.md`, "Smooth models" sections). Not yet: the shadow map from the smoothed faces, the work on the GPU.
- **Smooth models by Loop subdivision (2026-11-23):** the default (one step, sharp from 150°, size kept, smooth shading, culled faces along the outline drawn; the sphinx its own 90° and one round); seen by the user in saved frames of the battle, not yet in play; the other creatures, the soldiers and the pontoon not yet checked; the shadow map still from the coarse faces.
- **Next:** free-form tasks from `TODO.md` (bugs first, then features); not yet seen on screen by the user: the characters between ticks, the facing arrows' speed, full screen, the six untested target-mode cancels, the HUD panel shown again after battles and location changes (cutscenes not seen at all yet), the item list kept open when switching heroes, the panel flash and zoom jump after a widescreen battle, the next item of the same kind kept picked.

## Widescreen decisions in detail (moved from PROJECT.md, 2026-11-19)

- Widescreen (in progress): the game draws the location the screen's width; per-frame active width through Lock, projection, renderer width and 3D centre; `camera_update_view` replaced (`widescreen.rs`, `--widescreen WIDTH` for tests; full screen only, later) (2026-11-17). Maps narrower than the screen (10 battles are 640 wide) are zoomed to fit with a base zoom inside the game's own zoom (`sync_zoom`, `zoom_to` hook) (2026-11-18). Shown in full screen only: surfaces as wide as the widest display, frames of the full screen's shape, 640 in a window; window and Metal show the frame's first columns (`--no-widescreen`) (2026-11-18). The game's fixed 640s for the mouse are recompiler patches (hooks.txt `width` lines, `rt_frame_extra`) (2026-11-18). The interface is centred as in 4:3: the battle panel's draw and mouse functions run shifted by half the extra width (`widescreen::interface`); other screens are 640 frames shown centred (2026-11-18). Shadows (the shadow cells spread over the frame) and the fades between locations (width patches with multipliers `x2`/`x960`) are wide too (2026-11-18). The strips beside the centred panel are rows of its small buttons, closed (`panel_sides`), covering the rows below the map that the panel hid in 4:3 (2026-11-18); now `--centred-hud`: by default the panel, with a closed button each side, is scaled to the width (a 718 scratch picture scaled on, and drawn sharply by the window as its own layer; the mouse mapped back) and the camera's limit below the map scales with it (2026-11-18). The panel's side popups (weapon skills, stats) are drawn apart, unscaled, at the frame's left and right edges, their updates given the frame's mouse (2026-11-18). The level-up screen (the stats popup as the mode) is drawn moved so it comes from the frame's edge and ends centred (`level_up_draw`; `--level-up FRAME` to see it) (2026-11-18). The cutscene letterbox bars span the frame (two width patches; `--panorama FRAME` to see them) (2026-11-18). The game over screen's still is copied as wide as the frame into a buffer for the widest frame, its texts centred (`game_over_start`, `game_over_text`; `--game-over FRAME`) (2026-11-18). The squeeze's sprite no longer shows beside the loading spinner (`before_loading`) (2026-11-18). Positional sounds use the wide frame's centre and half width (`sound_centre`) (2026-11-18). The walking camera centres the character in the wide frame (`camera_centre_sync`), and so do the game's camera glides and the scriptlet's camera jump (`camera_move`) (2026-11-18). Tooltips, cursor text and the game's own cursor show over the scaled panel (`over_panel`: holes in the window's panel layer) (2026-11-18). The battle summary is centred and the cross-fade after it reads the wide pictures (2026-11-18). The turn texts and the dialogue box are centred (`screen_message_init`, `dialogue_load`) (2026-11-18). The level-up screen centres its card and slides out without lingering (2026-11-18). On Metal, Direct3D geometry ending inside the picture's two outermost pixels is extended to its border (no light line along the main menu's edges) (2026-11-18).

## Notes on reproducing the analysis

- `RebuildAnalysis.sh` re-imports the exe and replays every step that changes the Ghidra project. **After each step it runs that stage's read-only reports** (some documented numbers describe intermediate states, e.g. step 4's orphan code after step 3).
- `RunReports.sh` builds the Rust analyzer if needed and re-runs every report of steps 8–14.
- Both compare each number with the value documented here and print `ok` or `DIFF` (shared helper `Tools/Analysis/Scripts/Expect.sh`). They exit with code 1 if anything differs.
- Both take one optional output folder (default `Tools/Analysis/Output`), which receives everything: the Ghidra project in `GhidraProject/`, logs and step reports in `Logs/`, and the exports. For a test: `RebuildAnalysis.sh Tools/Analysis/Backup/RebuildTest`, then `RunReports.sh Tools/Analysis/Backup/RebuildTest` (retested 2026-11-14 after moving the project out of `Tools/Analysis/Ghidra/`: 29 + 49 checks ok, identical function list).
- Full test from scratch on 2026-11-13: extraction identical to `Game/`, **29 + 39 checks ok**, rebuilt function list and call graph identical to the originals. Step 14 added later: rebuild in a separate folder, **29 + 49 checks ok**.
- Supporting checks that used to be one-off commands are now scripts: `FindReferences.py` ("who refers to this address"), `OrphanBreakdown.py` (step 4), `DeadCodeCheck.py` (step 6), `UnreferencedTables.py` (step 7), `CheckSelfModifying.py` (step 10). They share the PE reader `ReadPE32.py`.
