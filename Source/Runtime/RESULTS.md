# Runtime results (Phase 3)

What each Phase 3 milestone found, in detail. `PROJECT.md` has the summary. Every number here is checked by `Source/Runtime/TestRuntime.sh`. The M7 results (reaching `WinMain`) are in `Tools/Recompiler/RESULTS.md`.

## R0 Foundations

### Guest null pointers crash (2026-11-14)
**Problem.** The 4 GB guest memory was one `mmap`, readable and writable everywhere. A game bug that read guest address 0 got zeros and carried on. On Windows the same bug stops the program, because Windows never maps the lowest 64 KB. Such a bug would have shown up much later as strange game behaviour, with no clue where it came from.

**What was done.** `Source/Native/src/memory_guard.c` (hand-written C, called once by `loader.rs` right after the reservation):
- `mprotect` makes guest addresses 0x0–0xffff inaccessible (4 pages of 16 KB on Apple Silicon).
- A signal handler for SIGBUS and SIGSEGV (macOS reports a protected page as SIGBUS) runs on its own stack. If the faulting address lies inside guest memory, it prints one line and exits with code 2, like `rt_fatal`:
  `gorky17: fatal: guest read at guest address 0x00000010 (null pointer) in null_read+0xc (native pc …)`.
  - **Read or write** comes from the arm64 exception syndrome (data abort, bit 6 "WnR").
  - **The function** comes from `dladdr` on the native PC. A recompiled function is named after its guest address (`f_0040a710+0x3c`), so the report points straight at the game code.
- A fault outside guest memory is a crash of our own code: the handler restores the default and the program crashes as usual (SIGSEGV, exit code 139, with the macOS crash report).

**Why C:** the handler needs the exact layout of macOS's crash information (`siginfo_t`, `ucontext_t`, the arm64 registers and syndrome), which the C headers give. In Rust it would be copied by hand.

**Checks** (`TestRuntime.sh`, a test program `Source/Native/tests/test_memory_guard.c` that touches guest memory through `guest.h`'s macros, one access per run):
- a read at 0x10 stops with the report above (exit code 2);
- a write at 0xffff, the last guarded byte, stops with "guest write";
- a read at 0x10000, the first free address, works;
- a native null pointer (not guest memory) is the system's crash: exit code 139;
- the program exports all **8,439** game functions, which `dladdr` needs to name them.
- The game's startup touches nothing below 0x10000: it still reaches `WinMain` and stops at `USER32.DLL!LoadCursorA`, as before.

**Not covered:** there is no registers dump in the report (the handler doesn't know where the guest `Cpu` is). The guest code address is not printed either. The native function name gives the guest function, but not the instruction.

### The game's second thread: what it does and how it talks to the main thread (2026-11-14)
Study: `Tools/Analysis/Scripts/ThreadStudy.py` (raw bytes and the call graph), log `Logs/ThreadStudy.txt`, 10 checks in `RunReports.sh`.

**The whole surface is tiny.** `CreateThread` 1 call (in `f_00410ef0`), `ExitThread` 1 (in the thread body `f_00410f50`), `Sleep` 4, all inside these two and the waiter `f_004110a0`; no other code in the game calls `Sleep`. **No** synchronization function at all (critical sections, events, mutexes, `WaitFor…`, TLS, `Interlocked…`): the statically linked C runtime is the single-threaded one, and the two threads talk only through plain bytes.

**The protocol** (from the generated C of the three functions):

| Address | Meaning | Written by |
|---|---|---|
| `0x54c790` | the thread is alive | the thread: 1 at its start, 0 before `ExitThread` |
| `0x54c78d` | stop request | the main thread: cleared before `CreateThread`, set by the waiter |
| `0x54c78b` | drawing enabled | the main thread: cleared by the creator and the waiter; 5 times cleared and 5 times set again in 3 loading functions (`f_0041cc70`, `f_0041d720`, `f_0041dca0`) |
| `0x54c78c` | busy drawing a frame | only the thread body |
| `0x54c794` | frame counter | the thread, once per loop |

- **The thread** (`f_00410f50`, 64 KB stack): while no stop is requested, if drawing is enabled, an animation is loaded (`0x54c528`) and the game's window is in front (`GetForegroundWindow` = `[0x535880]`), it sets busy, draws one frame of the animation centred on the 640×480 screen (`f_004080c0`, `f_0040be30`, `f_0041b920`, `f_004081c0`: 11 functions in all through direct calls; their DirectDraw calls are COM methods, which the call graph doesn't follow), clears busy, then `Sleep(20)`. On a stop request it clears "alive" and calls `ExitThread`. Started from `f_0041f090` and stopped from there and from 0x41fe1b: a **loading animation** (inferred from this pattern; not yet seen running).
- **Creator** `f_00410ef0`: waits (`Sleep(0)` loop) until an old thread is gone, then `CreateThread`. The handle is thrown away.
- **Waiter** `f_004110a0`: disables drawing, requests the stop, then `Sleep(0)` until busy is clear and the thread is gone.
- **Pausing the animation:** the loading functions clear "drawing enabled", call `f_0041cc00` (12 call sites in 2 functions) to make sure no frame is half drawn, do their work, and set it again.

**A hang in the original game.** `f_0041cc00` reads the busy byte **once**. If it is set, it jumps to itself forever (`0x41cc09: jmp 0x41cc09`): the compiler turned `while (busy) {}` on a plain variable into an endless loop. On Windows the game freezes whenever the main thread gets there while the thread is in the middle of a frame (a short window, so it was rare). This is exactly the risk of two real threads sharing plain variables (PROJECT.md, open question on threads).

**Decision (2026-11-14, user):** the thread runs like on Windows, as a real second thread, and is reconsidered in the Phase 5 rewrite. It is the loading screen shown between scene changes and before combat. What the runtime needs for it: a `Cpu`, a data block (`fs:[0]`) and a 64 KB guest stack per thread (the exception C already keeps its resume points and handler chain per `Cpu`); a lock around the Rust runtime's state (`static mut STATE` is single-thread today); the window and screen updated only from the main thread. Built when the game first calls `CreateThread`.

### A real heap (2026-11-14)
**Who allocates:** the game uses 8 Windows memory functions (`HeapCreate`, `HeapDestroy`, `HeapAlloc`, `HeapFree`, `HeapReAlloc`, `HeapSize`, `VirtualAlloc`, `VirtualFree`), called by **10 functions, all in the statically linked C runtime** (0x4f6efe–0x4fc239), **none in game code** (`Tools/Analysis/Scripts/ImportCallers.py`, log `Logs/MemoryCallers.txt`, 3 checks in `RunReports.sh`). The game uses `malloc`/`new`; the C runtime serves small blocks from its own small-block manager (whose regions come from `VirtualAlloc`) and passes large ones to `HeapAlloc`.

**Before:** a bump allocator: each block came after the previous one and `HeapFree` did nothing, so nothing was ever reused. Fine for reaching `WinMain`, but every scene change or battle that frees its bitmaps would have grown the heap without limit.

**Now:** `Source/Runtime/src/heap.rs`, on guest addresses 0x10000000–0x40000000 (768 MB):
- free space is a set of free ranges, ordered by address (merging neighbours when a block is freed) and by size (the smallest range that fits: best fit);
- the bookkeeping is in Rust, outside guest memory, so a game overrun can't damage the allocator;
- each block is 16-byte aligned and followed by slack (rounded size + 16 bytes) filled with the marker 0xfd; a changed marker on free or resize means the game wrote past the end: a warning (Windows wouldn't notice either), to go into the known-bugs table if it happens;
- like Windows: `HEAP_ZERO_MEMORY` zeroes, a reused block keeps its old contents otherwise, `HeapReAlloc` grows in place when the space after the block is free (`HEAP_REALLOC_IN_PLACE_ONLY` respected), freeing an unknown block returns FALSE (with a warning), `HeapDestroy` frees exactly that heap's blocks.

**Checks** (`TestRuntime.sh`): 8 unit tests (`cargo test`: reuse, merging, best fit, zeroing, resizing in place and by moving, overrun and unknown-block reports, `HeapDestroy`, too-large requests). The startup to `WinMain` still makes 965 Windows calls, among them 150 `HeapReAlloc` (the C runtime's exit-function table growing, one static initializer at a time), and ends with **18 blocks in use, 189,540 bytes, 0 warnings**.

**Not yet:** no lock (needed when the second thread runs). Free ranges are now shared with the regions (`free_ranges.rs`, next section).

### Regions: VirtualAlloc, VirtualFree and file views (2026-11-14)
**How the C runtime uses them** (the generated C of its three call sites): its small-block manager reserves **1 MB** (`VirtualAlloc(0, 0x100000, MEM_RESERVE)`), commits **32 KB groups** inside it (`MEM_COMMIT`), decommits a group when all its blocks are free (`VirtualFree(…, 0x8000, MEM_DECOMMIT)`) and releases the empty region (`MEM_RELEASE`). Windows promises that committed pages start as zeros.

**Before:** every reserve took new address space and `VirtualFree` did nothing: no reuse, and a group decommitted and committed again kept its old contents. `MapViewOfFile` used the same allocator and `UnmapViewOfFile` did nothing, so every mapped file stayed in memory.

**Now:**
- `Source/Runtime/src/free_ranges.rs`: the free-range bookkeeping (best fit with alignment, taking an exact range, merging on give-back), moved out of the heap so the heap and the regions share it.
- `Source/Runtime/src/virtual_memory.rs`, on guest addresses 0x40000000–0x7ff00000:
  - regions in steps of 64 KB (Windows' allocation granularity), anywhere or at a requested address; released regions are reused;
  - **rule: memory that isn't committed is zero.** Decommitting or releasing resets the pages at once, so committing needs no work. Whole macOS pages (16 KB) get fresh pages mapped over them (`mmap` with `MAP_FIXED`), which gives their RAM back to macOS; the parts before and after are cleared byte by byte;
  - an address outside any region fails (NULL / FALSE, `ERROR_INVALID_ADDRESS`) with a warning.
- `UnmapViewOfFile` releases the view's region.

**Checks** (`TestRuntime.sh`): 6 new unit tests (1 for free ranges, 5 for regions: 64 KB rounding and reuse, reserving at an address, decommitted and released pages are zero while neighbours survive, **a decommitted page leaves RAM** (`mincore`), addresses outside regions fail), 14 unit tests in all. At startup the C runtime reserves its region at **0x40000000** and commits the first group there; the startup is otherwise unchanged (965 calls, heap state as before).

**Not covered:** which pages are committed isn't tracked: touching a reserved but uncommitted page works here, where Windows would stop the program. Protecting them like the null guard would need tracking in 16 KB units (Windows commits 4 KB pages). The file views' release is tested only through the regions' unit tests; the game hasn't mapped a file yet.

### The registry (2026-11-14)
**What the game keeps there** (`ImportCallers.py`, `ShowCallArguments.py`, Ghidra's decompiled `Decompiled/Registry.c` and `Video.c`; 12 checks in `RunReports.sh`, logs `Logs/RegistryCallers.txt`, `Logs/RegistryValues.txt`): 4 ADVAPI32 functions (`RegCreateKeyExA`, `RegQueryValueExA`, `RegSetValueExA`, `RegCloseKey`), called only by **8 small game functions** (0x4170d0–0x417290): open a key, set a number / text / bytes, get a number / text / bytes, close. Every one of the 8 opening calls with a name uses **`Software\Metropolis\G17`**; the opener's first argument picks the hive (`-0x7ffffffe - (arg != 0)`: 1 = `HKEY_CURRENT_USER`, 0 = `HKEY_LOCAL_MACHINE`).

| Hive | Value | Type | Who |
|---|---|---|---|
| `HKEY_LOCAL_MACHINE` | `src` | text | the installer; read at startup (0x40fa10) as the install folder. **Empty or missing: the game stops with "Game not installed!"** It builds the video folder from it (`%savi\` = `src` + `avi\`) |
| `HKEY_LOCAL_MACHINE` | `dst` | text | the installer; the game never reads it |
| `HKEY_LOCAL_MACHINE` | `rlist` | 7 bytes | the game (0x41d9b0 writes, 0x41da40 reads) |
| `HKEY_CURRENT_USER` | `gamma`, `mvolume` | text | the game's options (0x4110f0 writes, 0x411240 reads) |
| `HKEY_CURRENT_USER` | `shadow`, `dialog`, `sound`, `cvolume`, `vvolume`, `mp3` | number | the game's options (same functions; defaults when missing: shadow 0, dialog 1, sound 1, cvolume 0x55, vvolume 100, mp3 0) |
| `HKEY_CURRENT_USER` | `rmode` | 0x84 bytes | the game (0x401420, 0x405470, 0x4056f0); probably the display mode and device (the open question on how the game picks its device, R2) |

GOG's installer (`Game/goggame-1207658744.script`) creates both keys and sets `src` and `dst` to the install folder.

**Now:** `Source/Runtime/src/registry.rs`.
- Until the game writes anything, the registry holds what GOG's installer writes: both keys, with `src` = `dst` = `C:\GORKY17` (the install folder as Windows paths name it, `files.rs`).
- It's kept in **`Saves/Registry.reg`**, in Windows' own `.reg` text format (REGEDIT4: `"shadow"=dword:00000001`, `"gamma"="…"`, `"rmode"=hex:…`), readable and editable by hand. The file is written when the game closes a key it changed (written as a new file, then renamed over the old one, so a crash never leaves half a file); nothing is written until then.
- Key and value names ignore case; `RegQueryValueExA` without a buffer reports the size, with a too-small one `ERROR_MORE_DATA`, as on Windows.

**Checks:** 3 unit tests (`cargo test`, 17 in all): the installer's values and nothing written without a change; every value type written and read back from the file, names in any case, quotes and backslashes escaped; unknown handles, a bad line in the file (a warning), a key under an opened key. The startup to `WinMain` doesn't touch the registry (unchanged: 965 calls, no `Saves/` folder); neither does the run on to `LoadCursorA` (checked with `--trace`): the registry is first used after that.

**Files the game writes** (found on the way, `Logs/WriteCallers.txt`, `Logs/FindFiles.txt`): the Windows functions that write (`WriteFile`, `DeleteFileA`, `CreateDirectoryA`, `SetEndOfFile`, `FlushFileBuffers`, `SetFileAttributesA`) are called only by the C runtime (`fopen`/`fwrite`) and by one game function, **0x40ff70, a developer tool** that rebuilds the data packs from a `dat.txt` list (started by a command-line switch). Saves are **`SaveGame\<n>.sav`** (and `SaveGame\<name>.sav`/`.bmp`) relative to the game's folder, so they go to `Saves/SaveGame/`. 0x412f70 finds the newest save by its **last-write time** (`FindFirstFileA` + `CompareFileTime`): our `FindFirstFileA` reports zero times so far, which the file-writing step must fix.

### Writing files to `Saves/` (2026-11-14)
**Who writes:** the C runtime (`fopen`, `fwrite` and the like, through `CreateFileA`, `WriteFile`, `FlushFileBuffers`, `SetEndOfFile`, `SetFileAttributesA`, `DeleteFileA`) and the developer tool 0x40ff70 (`CreateDirectoryA`, `DeleteFileA`); see "Files the game writes" above. The C runtime function that calls `CreateFileA` (call site 0x4f866f, decompiled) uses all five creation modes of `CreateFileA`.

**Now** (`Source/Runtime/src/files.rs`):
- **Reading only:** the file as found, `Saves/` first, then `Game/` (unchanged).
- **Writing always happens in `Saves/`:** a new file is created there together with any missing folders on its way (the game never creates its `SaveGame` folder, it expects the installer to have made it, and GOG's `Game/` has none); an original from `Game/` opened for writing without truncation is **copied to `Saves/` first** and the copy changes ("copy on write"); since `Saves/` is searched first, the copy is the file from then on.
- The five creation modes as on Windows: `CREATE_NEW` fails on an existing file (`ERROR_FILE_EXISTS`), `OPEN_EXISTING` and `TRUNCATE_EXISTING` on a missing one, `CREATE_ALWAYS` and `TRUNCATE_EXISTING` start empty, `OPEN_ALWAYS` creates when missing.
- `WriteFile` writes straight to the Mac file (nothing to flush); `SetEndOfFile` cuts at the current position; `SetFileAttributesA` succeeds and changes nothing (Mac files have no such flags).
- `DeleteFileA` deletes only files in `Saves/`; an original in `Game/` is refused (`ERROR_ACCESS_DENIED`, with a warning), since `Game/` is never changed. `CreateDirectoryA` makes the folder in `Saves/`; it fails if the name exists in either folder or the parent exists in neither.
- **`FindFirstFileA`/`FindNextFileA` report file times** (the Mac's last-write time, as a Windows FILETIME, in all three time fields), so the game's search for the newest save (0x412f70) works.

**Checks** (`TestRuntime.sh`): 4 new unit tests (21 in all): new files land in `Saves/` with their folders and are found again in any case and through `C:\GORKY17\…`; an original is copied before it changes, and truncating it doesn't touch it either; deleting an original is refused, folders are created in `Saves/`; FILETIME conversion. Run to `LoadCursorA`: still nothing written.

**Not covered yet:** a writable file mapping (`CreateFileMappingA` with `PAGE_READWRITE`, which the game's mapper 0x44a430 can ask for) is still refused; a deleted original can't disappear (no "deleted" marker in `Saves/`), which only matters for the developer tool.

### The deterministic clock (2026-11-14)
**The clocks the game reads** (`ImportCallers.py`, Ghidra's `Decompiled/Time.c`; 6 checks in `RunReports.sh`, log `Logs/TimeCallers.txt`): 5 imported time functions, called by 6 game functions and 2 in the C runtime.
- **The game's clock** is the performance counter: 0x402c70 sets it up (`QueryPerformanceCounter` + `QueryPerformanceFrequency`; only if they fail does it load `timeGetTime` from `winmm.dll`, which is why Step 11 lists `timeGetTime` among the functions looked up at run time), and 0x402c00 reads it as seconds (counter / frequency).
- `GetSystemTimeAsFileTime`: only the C runtime's `clock()` (0x4f71df stores the start, 0x4f719c returns milliseconds since then).
- `GetLocalTime`: only time stamps in a debug log (0x437440, next to `OutputDebugStringA`).
- `Sleep`: the three loading-screen thread functions (thread study above). `GetTickCount` isn't imported (it can be looked up with `GetProcAddress`).
- The CPU's own time counter (`rdtsc`) is never read: the game has no such instruction (only 3 `cpuid`, `Instructions.json`). So every time the game sees comes through a Windows function, and all of them are now in one Rust module; the generated C is untouched.

**Now:** `Source/Runtime/src/clock.rs` holds all of them (moved out of `kernel32.rs`), plus `GetLocalTime` (the Mac's time zone, from the C library's `localtime_r`) and `Sleep`.
- **Real** (default): the Mac's clock; the counter counts microseconds since the runtime started.
- **Deterministic** (`--deterministic`): a virtual clock that starts at **2000-01-01 00:00:00** (UTC, also as local time) and moves only when the game looks: **every reading returns the time and then moves the clock on by 1 ms** (`STEP`); `Sleep(n)` moves it on by n ms without waiting. A loop that waits for time to pass still gets there, and how far time moves depends only on what the game did, never on how fast the Mac is. Consequence: game time per frame depends on how often the game reads the clock in a frame, not on real time, so animation speed in deterministic mode isn't the real one (it doesn't need to be: the mode is for comparing runs).

**Checks** (`TestRuntime.sh`, 23 checks): 3 unit tests (24 in all): virtual time moves only when read or slept and is the same for two clocks; real time moves by itself; calendar dates (1970, a leap day in 2000, end of 2026, days of the week). Two runs to `WinMain` with `--deterministic --trace` print **byte-for-byte the same log**, with the virtual times `GetSystemTimeAsFileTime -> 125911584000000000` (2000-01-01) and `QueryPerformanceCounter -> 1000` (1 ms later); two real runs differ.

**Not covered yet:** scripted input (with the message queue, R1) and frame hashes (with the first picture, R2); the loading-screen thread in deterministic mode (open question); file times of files the game writes in `Saves/` come from the Mac, so a run that saves and then lists its saves sees real times (`FindFirstFileA`).

## R1 Window

### The window, with winit (2026-11-14)
**What the game does** (Ghidra's `Decompiled/Window.c`, 8 checks in `RunReports.sh`; 42 USER32 and GDI32 functions imported, all called by game code):
- `f_00401020` (from `WinMain`) registers **one window class** whose window procedure is **`f_00403da0`**, and creates **one window**: normally borderless (`WS_POPUP`) and the size of the screen (`GetSystemMetrics`), with the `debug` switch 640×480 with a title bar (style 0xc70000). Then `ShowWindow` and `UpdateWindow`.
- The window procedure runs a list of handlers (up to 64, added with `f_00403c60`), then `DefWindowProcA`; `WM_CLOSE` with no handler taking it sets the quit flag 0x535888. The main handler `f_004011b0` ignores every message until `WinMain` sets 0x530f40 (after the window and the DirectDraw setup); then `WM_ACTIVATEAPP` sets the "active" flag 0x53d0d0 and confines the cursor (`ClipCursor`).
- The game's own loop (`f_00403d00`) takes every waiting message with `PeekMessageA(…, PM_REMOVE)` and passes it on with `TranslateMessage` and `DispatchMessageA`; it never waits for messages.
- Right after the window, `f_00406700` looks for DirectDraw (`f_00438200`): `GetModuleHandleA("DDRAW.DLL")` (not loaded: "DirectX not detected", by a C++ exception), then `DirectDrawEnumerateExA` if `GetProcAddress` finds it, else the imported `DirectDrawEnumerateA`.

**Decision: the winit way** (user, 2026-11-14): winit's event loop (`run_app`) owns the main thread, which macOS needs for window work, and **the game runs on a thread of its own** ("game", 64 MB host stack). That's how winit is meant to be used: its documentation says of the polling alternative (`pump_app_events`) that you "almost certainly shouldn't use this API", and asks that drawing be done inside its callbacks (macOS draws in `drawRect`). So in R2 the game thread will hand each finished picture to the main thread, which shows it on `RedrawRequested`.

**Now:**
- `Source/Runtime/src/window.rs` (main thread): the winit application. It creates the window when the game asks (hidden, with a title bar, the inner size the game asked for, not resizable), shows it, hides the cursor; the close button and focus changes become events in a queue. Requests travel from the game thread over winit's `EventLoopProxy`; creating the window waits for the answer, as `CreateWindowExA` does.
- `Source/Runtime/src/user32.rs` (game thread): window classes, `CreateWindowExA`, `ShowWindow`, `PeekMessageA`, `DispatchMessageA`, `SendMessageA`, `PostMessageA`, `DefWindowProcA`, `GetSystemMetrics`, `ShowCursor`, `GetForegroundWindow` and a few small ones; GDI32's `GetStockObject`.
  - **The screen is 640×480** (`GetSystemMetrics`), the display mode the game sets with DirectDraw, so the borderless window is 640×480. On the Mac it gets a title bar; the size is the inside.
  - Messages Windows *sends* are sent the same way here, by calling the window procedure from Rust (arguments and a return address pushed on the game's stack, then `dispatch`): `WM_CREATE` (with a `CREATESTRUCTA` on the game's stack) while creating, `WM_SHOWWINDOW` and `WM_SIZE` while showing. Messages Windows *posts* go into a queue that `PeekMessageA` reads: the close button (`WM_CLOSE`) and focus changes (`WM_ACTIVATEAPP`, `WM_ACTIVATE`). Calling game code from Rust follows Recompiler Design section 15 (nothing needing cleanup alive meanwhile).
  - Deterministic mode ignores focus changes (they come from the user) and posts one activation when the window is first shown; `GetForegroundWindow` always reports the game's window.
- `GetModuleHandleA` now knows every DLL the exe imports (all loaded at startup on Windows), so the game finds DirectDraw. `GetProcAddress` still gives nothing for other DLLs, so the game takes its imported fallback `DirectDrawEnumerateA`.

**Checks** (`TestRuntime.sh`, 27 checks): a run opens the window **"Gorky17", 640×480** (the title is the game's; the English GOG version renames its "Odium" window), the window procedure 0x403da0 gets `WM_CREATE`, `WM_SHOWWINDOW` (shown) and `WM_SIZE` (640×480), `GetModuleHandleA("DDRAW.DLL")` succeeds and the run stops at the first missing function: **`DDRAW.DLL!DirectDrawEnumerateA`**, R1's goal. Two `--deterministic` runs that far print the same log.

**Not covered yet:** the close event hasn't run in the game yet (the message loop has since: R2, "COM, the switch to full screen and the message loop"); mouse and keyboard come with R3; the window is a fixed 640×480 (no scaling or full screen yet). When the loading-screen thread comes (R3), it needs its own alternate signal stack for the null guard (`memory_guard.c` sets one up for the thread that calls it, now the game thread).

## R2 DirectDraw, first picture

### How the game picks its graphics device (2026-11-14)
**What the game does** (Ghidra's `Decompiled/Device.c`, 13 checks in `RunReports.sh`):
- `WinMain` builds the device list (`f_00406700`) and then **always shows a driver dialog** (`f_00401420`): `DialogBoxParamA` with the exe's dialog template 0x65 and the dialog procedure `f_00401730`. The registry doesn't skip it; it only preselects. **Cancel ends the game.**
- **The device list** (`f_00406700`, from DirectDraw's and Direct3D's enumeration): one 0x10c-byte entry per Direct3D device and 640×480 display mode with more than 8 and at most 16 bits per pixel, linked by +0x6c. Entry: +0x00 name ("driver device"), +0x54/+0x58/+0x5c width, height, bits per pixel, +0x60 "hardware" and +0x64 "can draw in a window" (from the enumeration's device record, below), +0x68 = 1 for Direct3D's RGB software device (hidden from the dialog), +0x70 the display mode's description, +0xec/+0xfc the driver's and device's GUIDs.
- **The "Software Renderer" entry** (0x53d538) is a copy of the entry `f_00406b40(0, 1)` picks: 640×480, +0x64 set, +0x60 clear. It gets the name "Software Renderer" and goes **first** in the list. With no such entry the game stops with "brak trybu graficznego 640x480" ("no 640x480 graphics mode"). So our enumeration must report at least one device like that.
- **The dialog** (`f_00401730`): `WM_INITDIALOG` fills the list box (control 1000) with `LB_ADDSTRING`, one item per entry with +0x68 = 0 (the item is the entry's address; its name is at +0), preselects with `LB_SELECTSTRING` (0x18c, searching the whole list for the preselected entry), and sets the "Disable hardware zoom" check box (0x3e9). OK, or a double click on the list, reads `LB_GETCURSEL` into 0x51bf40 and the check box into 0x54b178, and ends the dialog with 1; Cancel ends it with 2.
- **The preselection** (`f_00401420`): the entry named in the registry value `rmode` (0x84 bytes in `HKEY_CURRENT_USER\Software\Metropolis\G17`; it must match name, width, height, bits per pixel and +0x64), else the first hardware entry (+0x60), else the first entry, which is the Software Renderer.
- **After OK** `f_00401420` saves the choice as `rmode`: +0x00 name, +0x54…+0x64 the entry's numbers, **+0x70 = 1 (full screen)**, +0x71 the check box. `f_0040fa10` then calls `f_00405470`, which reads `rmode`, finds the entry, sets the chosen device 0x54b144 and calls `f_00405850` (full screen: borderless screen-sized window; else the window with a title bar, at the place +0x74…+0x80 remember, which `f_004056f0` saves on the way out). That calls `f_00406e10`, which sets up DirectDraw and Direct3D and **sets the Software Renderer flag 0x54b150 = (chosen entry == 0x53d538)**.
- The exe also holds the DirectX SDK framework's "change device" dialog (`f_004389f2`, `DialogBoxIndirectParamA`); nothing calls it.

**What the runtime needs:** a stand-in for `DialogBoxParamA` and the dialog functions it leads to (`SetWindowTextA`, `SetDlgItemTextA`, `SendDlgItemMessageA`, `CheckDlgButton`, `IsDlgButtonChecked`, `EndDialog`), and an enumeration that reports at least one device `f_00406b40` accepts. **Decided: it chooses automatically** (decision log, 2026-11-14).

**Now** (`Source/Runtime/src/dialog.rs`): `DialogBoxParamA` runs the game's dialog procedure without showing anything. It sends `WM_INITDIALOG` (the game fills its list box and preselects), selects the item named exactly "Software Renderer", and sends `WM_COMMAND` with IDOK, as a click on OK would. The game's code then reads the selection (`LB_GETCURSEL`), saves `rmode` and ends the dialog; `DialogBoxParamA` returns `EndDialog`'s result. Without a "Software Renderer" item the game's preselection stays (with a warning). The list box (`LB_ADDSTRING`, `LB_SELECTSTRING`, `LB_GETCURSEL`, `LB_GETCOUNT`), the check box (`CheckDlgButton`, `IsDlgButtonChecked`; left unchecked) and the texts (`SetWindowTextA`, `SetDlgItemTextA`; only traced) are kept per dialog. A run prints `gorky17: dialog 0x65: chose "Software Renderer" (item i of n)`.

**Checks:** a unit test of the list box (adding, prefix search ignoring case and wrapping around, exact choice); `TestRuntime.sh` 27 checks ok, 25 unit tests. Checked in the game since the enumeration works (next section).

### The device list: DirectDraw's objects and the enumeration (2026-11-14)
**What the game does** (Ghidra's `Decompiled/Device.c`, 5 more checks in `RunReports.sh`):
- `f_00438200` calls `DirectDrawEnumerateA` with the callback `f_00438780`, which hands each display driver to `f_00438270`: `DirectDrawCreate`, `QueryInterface(IDirectDraw4)`, `QueryInterface(IDirect3D3)` on that, `GetCaps` (hardware and emulation `DDCAPS`, 0x17c bytes), then `EnumDevices` with the callback `f_00438400`. A driver with no usable device is dropped; the others are kept in a list (0x63c3a0).
- Per Direct3D device `f_00438400` skips Direct3D's Null device and, on any driver but the primary display, software devices. "Hardware" (+0x138 of its 0x150-byte record, +0x60 in the device list) is set when the hardware description has a color model. It enumerates the display modes (`EnumDisplayModes`, callback `f_00438650`) and reads the desktop's mode (`GetDisplayMode`). "Can draw in a window" (+0x140, +0x64 in the device list) needs the driver's `DDCAPS2_CANRENDERWINDOWED` (0x80000), the primary display, and a mode with the desktop's bit depth.
- `f_00438650` keeps a mode of 16, 24 or 32 bits only if the device renders that depth (`dwDeviceRenderBitDepth`: 16 bits need `DDBD_16`, 0x400), and prefers 640×480×16.
- `f_004387a0` then picks a default device (hardware that can draw in a window first, software last); `f_00438940` checks the desktop's mode once more through a plain `IDirectDraw` (`GetDisplayMode` with the older 0x6c-byte description).

**Now** (`Source/Runtime/src/ddraw.rs`):
- **COM objects:** an object is 8 bytes of guest memory holding its vtable pointer; the vtable holds placeholder addresses named after the methods ("DDRAW.DLL!IDirectDraw4::GetCaps"), like the exe's imports. A method call therefore takes the same road as a Windows function: `--trace` logs every one, and a missing method stops the run with its name. `IDirectDraw` (23 methods), `IDirectDraw4` (28) and `IDirect3D3` (12) exist so far; `QueryInterface` gives any of the three from any of them (on Windows they're one object), `AddRef`/`Release` count references (a released object is never reused).
- **What we report:** one driver (the primary display, "Primary Display Driver"), one Direct3D device (Microsoft's software "RGB Emulation", which the game copies into its Software Renderer entry), one display mode, **640×480 at 16 bits (RGB 565)**, also the desktop's. The driver can draw in a window. The device's description says only what the game checks so far (RGB color model, renders 16 bits); more comes when the game needs it.
- Calling game code from the runtime (window procedures, the dialog, these callbacks) now goes through one helper, `call_guest` in `main.rs`, which also puts the stack pointer back.

**Checks** (`TestRuntime.sh`, 33 checks, 26 unit tests): the run reports the driver, the device and the mode to the game's three callbacks (0x438780, 0x438400, 0x438650) and uses 12 DirectDraw functions and methods; the game lists one dialog entry, "Software Renderer", the runtime chooses it, the dialog returns OK, and the game saves `rmode` in `Saves/Registry.reg`: "Software Renderer", 640, 480, 16 bits, not hardware, can draw in a window, full screen, hardware zoom off. The dialog stand-in (previous section) is now checked in the game. A unit test checks the GUIDs and the method slots the game calls.

**Where the run stopped then:** `MSS32.DLL!_AIL_quick_startup@20`, the **Miles Sound System** (sound, planned for R4), called by `f_0040fa10` before it applies the chosen device. If it fails, the game logs "Miles initialization failure" and clears its sound flag (0x54c47c).

### Miles Sound System, until R4 (2026-11-14)
**What the game does** (Ghidra's `Decompiled/Sound.c`, `Video.c`, `VideoPlay.c`; 6 checks in `RunReports.sh`): it uses Miles' "quick" API only, 8 functions from 18 game functions. `f_0040fa10` starts it with `AIL_quick_startup(1, 0, 44100, 16, 2)` (digital sound, no MIDI, 44.1 kHz, 16 bits, stereo) and keeps the result in the sound flag 0x54c47c; the video player `f_0045d620` shuts Miles down before a video and starts it again afterwards, the same way. Sounds are loaded (`AIL_quick_load_mem`, the only source of sound handles) by `f_0040eed0`, `f_0040f180` and `f_00450340`, and all three check the flag first; every other Miles call takes a handle and is skipped when it's 0.

**Decided: no sound until R4** (PROJECT.md, decision log). `Source/Runtime/src/miles.rs` makes `AIL_quick_startup` fail and prints `gorky17: sound: Miles Sound System not available yet (R4): the game runs silently`. The game then logs "Miles initialization failure", clears the flag and loads nothing. The other 7 functions have no stand-in on purpose: a call to one would stop the run with its name. R4's plan is in PROJECT.md (checklist).

**Checks** (`TestRuntime.sh`, 35 checks): the run prints the line above, calls no Miles function but `AIL_quick_startup`, reads the rest of its options from the registry (`gamma`, `shadow`, `dialog`, `sound`, `mvolume`, `cvolume`, `vvolume`, `mp3`: none there yet, so the defaults) and stops at **`OLE32.DLL!CoInitialize`**, COM's start-up, which DirectShow (the game's videos) needs.

### COM, the switch to full screen and the message loop (2026-11-14)
- **COM** (`Source/Runtime/src/ole32.rs`): the game imports three OLE32 functions: `CoInitialize` in its setup (`f_0040fa10`), `CoUninitialize` on the way out (`f_0040fdc2`) and `CoCreateInstance` in the video player (`f_00436940`, DirectShow). The first two now count COM's starts; `CoCreateInstance` isn't reached yet, so the videos' handling is still open.
- **Applying the device:** right after `CoInitialize`, `f_00405470` finds "Software Renderer" from `rmode` and `f_00405850` switches to full screen: `SetWindowLongA` (style `WS_POPUP`), `SetWindowPos` to the screen's size (640×480, the size the window already has), then its resize listeners, and `f_00406e10` sets up the renderer. `user32.rs` now keeps each window's style, extended style and user data (`GetWindowLongA`/`SetWindowLongA`, also the window procedure), `SetWindowPos` keeps a new size and sends `WM_SIZE` (the Mac window keeps its size for now; real full screen comes with the picture), `InvalidateRect` does nothing (the game draws with DirectDraw).
- **The message loop runs:** while applying the device the game empties its message queue (`f_00403d00`). In deterministic mode it dispatches the activation posted when the window was shown, `WM_ACTIVATEAPP` and `WM_ACTIVATE` (active). In a normal run started from a terminal the Mac window may not get the focus, and then the game is told it's inactive (`WM_ACTIVATEAPP` 0): worth watching once the picture runs.
- **The renderer's setup** (`f_004378d0`, Step 12) starts: `DirectDrawCreate`, `QueryInterface(IDirectDraw4)`, and stops at **`IDirectDraw4::SetCooperativeLevel`**, the start of DirectDraw proper (display mode, surfaces).

**Checks** (`TestRuntime.sh`, 38 checks): COM starts, the full-screen calls, the activation dispatched by the message loop (deterministic run), and the new first missing function. The window procedure's first three messages are still checked in a normal run; the focus messages after them depend on the Mac's focus, so they're checked in deterministic mode.

### The renderer's setup: what DirectDraw and Direct3D must answer (2026-11-14)
Where the run stops (`IDirectDraw4::SetCooperativeLevel`) is the second step of the renderer's setup. The whole setup, read from the decompiled code (`Tools/Analysis/Output/Decompiled/RendererSetup.c`), the call graph (`Tools/Analysis/Scripts/Callers.py`) and the disassembly; 10 checks in `RunReports.sh` ("the renderer's DirectDraw and Direct3D setup"). Phase 1 (Step 12) already found that the renderer always sets up Direct3D, also for the Software Renderer: only the triangle drawing differs. So R2 needs this Direct3D setup answered too, but not Direct3D's drawing.
- **Called from** `apply_device` (`f_00406e10`) as `renderer_open` (`f_00437740`)`(renderer, window, device+0xec, device+0xfc, device+0x70, flags)`; called a second time with another device if the first fails. Flags (in `ebp`): **6 in a window, 7 full screen**. Bit 1 = full screen, bit 2 = the primary surface isn't a Direct3D target, bit 4 = a Z-buffer. `device+0x70` is the display mode's description.
- **The steps** (`renderer_setup` (`f_004377b0`), in this order; any failure ends the setup and `renderer_release` (`f_00437680`) releases everything):
  1. `renderer_create_directdraw` (`f_00437830`): **`DirectDrawCreate`**, `QueryInterface(IDirectDraw4)`, `Release` of the first interface, **`IDirectDraw4::SetCooperativeLevel(window, level)`**: full screen 0x813 (`DDSCL_EXCLUSIVE | DDSCL_ALLOWREBOOT | DDSCL_FULLSCREEN | DDSCL_FPUSETUP`), in a window 0x808 (`DDSCL_NORMAL | DDSCL_FPUSETUP`).
  2. `renderer_setup_direct3d` (`f_004378d0`): `IDirectDraw4::QueryInterface(IDirect3D3)`, **`IDirect3D3::FindDevice`** (hardware or software description; decides whether textures go to system or video memory), **`IDirect3D3::EnumZBufferFormats`** (callback `zbuffer_format_callback` (`f_00437a20`) takes the first 16-bit format).
  3. `renderer_create_surfaces` (`f_00437a60`), the surfaces. **Full screen:** **`IDirectDraw4::SetDisplayMode`** with the mode's size, **`CreateSurface`** for the primary (a flipping chain), **`IDirectDrawSurface4::GetAttachedSurface`** (`DDSCAPS_BACKBUFFER`) for the back buffer. **In a window:** `GetClientRect`/`ClientToScreen` (clamped to 640×480), `CreateSurface` for the primary, `CreateClipper`, `IDirectDrawClipper::SetHWnd`, `IDirectDrawSurface4::SetClipper`, `CreateSurface` for an off-screen back buffer. Either way the back buffer becomes the render target (`AddRef`).
  4. `renderer_create_zbuffer` (`f_00437d80`) (flag 4, unless the device's caps have bit 0x8000 at +0xbc): `CreateSurface` for the **Z-buffer** (`DDSCAPS_ZBUFFER`, the format from step 2), `IDirectDrawSurface4::AddAttachedSurface` to the render target.
  5. `renderer_create_device` (`f_00437e40`): **`IDirectDraw4::GetDisplayMode`** (needs more than 8 bits per pixel), **`IDirect3D3::CreateDevice`** on the render target.
  6. `renderer_create_viewport` (`f_00437eb0`): **`IDirect3D3::CreateViewport`**, **`IDirect3DDevice3::AddViewport`**, **`IDirect3DViewport3::SetViewport2`**, **`IDirect3DDevice3::SetCurrentViewport`**.
- **So R2's next stand-ins:** 4 new interfaces (`IDirectDrawSurface4`, `IDirectDrawClipper`, `IDirect3DDevice3`, `IDirect3DViewport3`) and 14 methods for the setup, before the game draws anything. The run should take the full-screen branch (the saved `rmode` has full screen on); the trace will confirm it. The Mac window stays a window (decided): `SetDisplayMode` and the exclusive level are accepted without changing the Mac's screen.

### Answering the renderer's setup (2026-11-14)
`ddraw.rs` now answers the whole setup studied above; the game's first frame begins. 4 new interfaces (`IDirectDrawSurface4` 45 methods, `IDirectDrawClipper` 9, `IDirect3DDevice3` 42, `IDirect3DViewport3` 21; vtable slots checked against the offsets the game calls, unit test `interfaces_and_guids`) and 16 new methods.
- **What the run does** (`TestRuntime.sh`, 3 new checks, 44 in all): the **full-screen branch**: cooperative level **0x813**, display mode **640×480×16**, a primary surface with one back buffer, a 16-bit Z-buffer, the Direct3D device, a **640×480 viewport**. Every DirectDraw call of the setup returns `DD_OK`.
- **Surfaces** are 16-bit pictures in guest memory (`pitch × height` bytes from the guest heap, 614,400 for 640×480); Rust keeps their size, caps, pixel format and what's attached (`Surface`). The three made: the primary (caps 0x2238: front buffer, flip chain, 3D device), its back buffer (0x201c), the Z-buffer (0x20800: Z-buffer in system memory, because the software device has an empty hardware description, so the game asks for system memory).
- **Accepted without effect** (the Mac window stays a window, decided): the exclusive level, `SetDisplayMode` (any mode but 640×480×16 is refused), the clipper's window. **Recorded only:** the viewport. `FindDevice` answers with our one device ("RGB Emulation", empty hardware description); `EnumZBufferFormats` offers one 16-bit depth format; `CreateDevice` accepts only that device on one of our surfaces.
- `TestCooperativeLevel` (the game asks whether it still owns the screen, at the start of each frame) always answers `DD_OK`.
- **Where the run stops:** `IDirect3DViewport3::Clear2`, the first frame clearing the back buffer and the Z-buffer through Direct3D's viewport.

### The first frames, up to the first video (2026-11-14)
After the setup, `apply_device` (`f_00406e10`) clears and shows the screen three times, reads the device's capabilities, and the start-up goes on until its first video. 9 more methods in `ddraw.rs`, 3 more functions in `user32.rs`; `TestRuntime.sh` 3 more checks (47), unit tests 29.
- **Clearing:** `clear_screen` (`f_00408710`) clears through Direct3D's **`IDirect3DViewport3::Clear2`** when the Software Renderer flag 0x54b150 is 0, and with its own code otherwise. Here the flag is still 0: `apply_device` clears (0x406fcd…0x406fe3) before it sets the flag (0x407004). So the original game also clears through Direct3D here, even for the Software Renderer. Our `Clear2` fills the rectangles of the render target (the color as RGB 565) and of its Z-buffer (the depth as 16 bits).
- **Showing:** `renderer_present` (`f_00437f50`) calls **`Flip`** in full screen (`Blt` from the back buffer in a window). Like Windows, `Flip` swaps the memory of the front and back buffer objects. Each flip counts a frame; `--trace` prints its **picture hash** (FNV-1a over the 640×480 pixels), so tests can check what would be on screen. Nothing is shown on the Mac yet (Metal: next).
- **Capabilities:** `read_device_caps` (`f_00407560`): `IDirect3DDevice3::GetCaps` (as `FindDevice` reports the device), **`EnumTextureFormats`**: we offer RGB 565, ARGB 1555 and ARGB 4444, the 16-bit formats of Microsoft's software device; `find_texture_format` (`f_00407760`) looks up four formats and takes the closest when one is missing. The primary surface is asked for `IDirectDrawGammaControl` (brightness): not offered yet, and the game goes on without it. Then `GetSurfaceDesc`, `GetRenderTarget`, and a **`Lock`/`Unlock`** of the render target (`Lock` gives the pixels' address, at a rectangle's corner if one is given).
- **The mouse:** `GetCursorPos` reports the centre (320,240) until mouse input is connected (one warning); `ScreenToClient`/`ClientToScreen` leave coordinates as they are (the game's window is its whole screen).
- **Up to the first video:** **12 frames, all black** (the hash of 614,400 zero bytes, proved by a unit test), the sound data loaded (`dat\common\sound.dat`, `voice.dat`), then `create_video_stream` (`f_00436940`) calls **`CoCreateInstance`** for DirectShow's player: the run's stop.
- 7 functions named (`FunctionNames.txt`: 46).

### The frames in the Mac window, through Metal (2026-11-14)
`display.rs` shows each flipped frame in the window (decided: Metal from the start, PROJECT.md decision log).
- **Path of a frame:** `Flip` (ddraw.rs) copies the front buffer (640×480 RGB 565) and asks the main thread to show it (`Request::Present`, at most one queued; frames in between are skipped). The main thread uploads it into a Metal texture of the same format (**`B5G6R5Unorm`**: the GPU reads the game's pixels as they are, no conversion on the CPU) and draws one window-covering triangle that samples it into the window's **`CAMetalLayer`** (set as the NSView's layer). Sampling is "nearest": on a Retina screen each game pixel is a sharp 2×2 block. The drawable follows the window's pixel size.
- **The shader** is compiled from source when the window opens (macOS's Metal compiler), so building needs no Xcode tools.
- **Crates:** `objc2` 0.5, `objc2-foundation`, `objc2-metal`, `objc2-quartz-core` 0.2, `raw-window-handle` 0.6: the versions winit 0.30 already uses, all in Cargo's cache (built offline, nothing downloaded).
- **Proof without a screen:** the GPU part (`Gpu`) is apart from the window, so the unit test `metal_draws_the_test_picture` draws the **test picture** (8 color bars, a gray ramp, a red corner square) with the same shader and texture into an off-screen picture, reads it back and checks 9 points: colors, which way is up, which way is left. The first run found a slip in the test picture itself (the ramp's green stopped at 62 of 63), fixed. `TestRuntime.sh` (48): unit tests 30, and Metal sets up in the real window without complaint.
- **Looking at it:** `Build/gorky17 --test-picture` shows the test picture for 15 s when the window opens, then the game goes on (12 black frames, then the stop at the first video). Screenshots from here failed: the terminal has no Screen Recording permission, and the computer-use tools only see `.app` programs.

### The video player's DirectShow calls (2026-11-14)
What the runtime must answer for a video (decompiled `Tools/Analysis/Output/Decompiled/VideoStream.c` and `Video.c`; GUIDs read from the exe with `Tools/Analysis/Scripts/ShowGuids.py`, since Ghidra's GUID lists lack three of them; 6 checks in `RunReports.sh`, "the video player's DirectShow calls").
- **`create_video_stream` (`f_00436940`)**: `CoCreateInstance(CLSID_AMMultiMediaStream, IID_IAMMultiMediaStream)`, then on that object `Initialize` (for reading), `AddMediaStream` of the **video** on the renderer's DirectDraw object (`MSPID_PrimaryVideo`), `AddMediaStream` of the **audio** with DirectShow's default sound renderer (`MSPID_PrimaryAudio`, `AMMSF_ADDDEFAULTRENDERER`), and `OpenFile` with the path (converted to UTF-16). A failure throws a C++ exception the caller catches.
- **`play_video` (`f_00436ae0`)**: `GetMediaStream(MSPID_PrimaryVideo)`, its `IDirectDrawMediaStream`, **`CreateSample`** with no surface (DirectShow makes one), the sample's **`GetSurface`**, `SetState(run)`, `GetDuration`. Then a loop on the game's timer: the sample's **`Update`** (continuous), the stream's **`GetTime`**; the video ends when the time reaches the duration, or on a key (`f_00404250`). Each time it still owns the screen it **`Lock`s the sample's surface** (an `IDirectDrawSurface`, the first DirectDraw version: a 0x6c-byte DDSURFACEDESC, read-only), reads its pixel format and builds a row converter for it (`f_0043fae0`), copies the picture's rows centred into its own back buffer (with an extra picture for `introkon.asf`), `Unlock`s, and shows the frame.
- **So the runtime needs:** 5 COM interfaces of DirectShow's multimedia streams (`IAMMultiMediaStream`, `IMediaStream`/`IDirectDrawMediaStream`, `IDirectDrawStreamSample`), the first-version `IDirectDrawSurface` for the sample's surface, and behind them FFmpeg decoding into that surface at the stream's time. The **audio** stream can be accepted and stay silent until R4 (decided: no sound until then).

### The game's videos (2026-11-14)
The main menu plays a video in the background (user), so the videos can't be skipped. What they are (`Tools/Analysis/Scripts/AsfInfo.py`, reading only the ASF headers; 5 checks in `RunReports.sh`, log `Logs/Videos.txt`):
- **15 files** in `Game/avi/`. **14: MS-MPEG-4 v3 video (`MP43`) with WMA v1 sound; 1 (`incubus.asf`): MS-MPEG-4 v1 video (`MPG4`) with MP3 sound.** All sound is 44.1 kHz stereo.
- Frame sizes: **640×180 (13)**, 640×320 (`topware.asf`), 480×256 (`logo.asf`). Lengths from 6.7 s (`logo.asf`) to 114 s (`introkon.asf`).
- **One player:** `f_00436ae0`, called only from `f_0045d620` (which picks the file and stops Miles around the video), which is called from the start-up sequence (`f_0040fa10`: `logo1`, `monolith`, `topware`, `logo`, `presents`, `intro`), `f_00413380` (`introkon`) and two places with names from data (`f_004763f0`, `f_004c2120`). The player runs its own loop until the video's end or a key, and copies each frame out of a DirectDraw surface that DirectShow's multimedia stream fills.
- macOS can't decode these codecs (AVFoundation has no ASF or WMV). FFmpeg's libraries decode them (decided, PROJECT.md; built as below).

The Mac window stays a window for now (user): the game's full-screen request happens inside it.

### FFmpeg, built from the official release (2026-11-14)
`BuildFFmpeg.sh` (top level; `BuildGame.sh` calls it before linking the runtime) builds the FFmpeg the videos need. FFmpeg's source never enters the repository (decision log, 2026-11-14): the script records the release, its checksum and the settings.
- **Release:** FFmpeg 9.0.2 (2026-09-18), `https://ffmpeg.org/releases/ffmpeg-9.0.2.tar.xz`, downloaded once into `Build/Downloads/` (user's approval, 2026-11-14), which every build folder shares, so test builds don't download it again. **SHA-256** `8c3850283eb25fa026482078a04051e0be17347b09ef81a0849bec15a96e002e`, recorded at that first download; a different file is refused. ffmpeg.org publishes GPG signatures, not checksums, and GPG isn't installed, so the signature wasn't checked: the checksum guarantees later builds use the same file, not that the first download was genuine. The download is HTTPS-only.
- **Settings:** `--disable-everything --disable-autodetect`, no programs, documentation, network, devices or filters; shared libraries only; enabled: demuxer `asf`, decoders `msmpeg4v3`, `msmpeg4v1`, `wmav1`, `mp3float`, parser `mpegaudio`, protocol `file`, libswscale (pictures to the game's 16-bit pixels) and libswresample (sound, for R4). No `--enable-gpl`, `--enable-version3` or `--enable-nonfree`. Install names are `@rpath/…`, so the program can carry the libraries as separate, replaceable files. Building takes about 20 s.
- **What came out (12 checks in the script itself, `ok`/`DIFF`, any difference stops it):**
  - license **"LGPL version 2.1 or later"** (FFmpeg's own `FFMPEG_LICENSE`);
  - demuxers `asf`; decoders `h263,msmpeg4v1,msmpeg4v3,mp3float,wmav1`; parsers `mpegaudio`; protocols `file`. **h263** wasn't asked for: FFmpeg's MS-MPEG-4 decoders are built on its H.263 decoder (`configure`: `msmpeg4dec_select="h263_decoder"`);
  - **5 libraries:** `libavcodec.63`, `libavformat.63`, `libavutil.61`, `libswresample.7`, `libswscale.10`, together under 4 MB (2,989 KB);
  - each needs, besides the others, only parts of macOS: `libSystem`, CoreFoundation, CoreVideo, CoreMedia. `configure` links these three frameworks on every Mac even with `--disable-autodetect`; the features that would use them (VideoToolbox, AudioToolbox, AVFoundation) are off.
- Re-tested in a separate folder (`Tools/Analysis/Backup/RebuildTest`, the tarball copied, not downloaded again): 12 `ok`; a second run builds nothing ("already built").
- Linked into the runtime: next section.

### FFmpeg in the runtime: generated bindings and the version check (2026-11-14)
The runtime calls FFmpeg from its own Rust code (decided, PROJECT.md), through declarations bindgen generates. The generator is a tool of ours, so building the game needs neither bindgen nor libclang.
- **`Tools/Bindings`** (Rust, its only dependency `bindgen` =0.73.2 with the `runtime` feature, which loads the command line tools' libclang when the tool runs; built offline from crates already in Cargo's cache). `bindings ffmpeg [BuildDir [Output]]` reads `Build/FFmpeg/include` and writes **`Source/Runtime/src/ffmpeg_bindings.rs`** (committed). Its lists: 38 functions (versions and license, logging, opening an ASF file and reading packets, decoding, libswscale, libswresample), 12 types, the version constants and a few flags; 19 types bindgen hides behind opaque blobs because the runtime only passes pointers to them (they also had to be allowlisted: marking a type opaque doesn't make bindgen write it). No comments are copied from FFmpeg's headers. Enums become newtypes with constants, so an unlisted value can't be undefined behaviour. The file states the FFmpeg version it was made from (`FFMPEG_VERSION`). Run again only when FFmpeg's version changes; other binding sets can be added to the same tool.
- **Size:** 2,944 lines, with 34 compile-time layout checks (bindgen's: size, alignment and field offsets as bindgen computed them from the headers).
- **Linking** (`build.rs`): the five libraries, dynamically, from `<Build>/FFmpeg/lib`; the program looks for them in `@executable_path/FFmpeg/lib` (for `Build/gorky17`) and in that folder's full path (for the unit tests run from Cargo's target folder). The release will carry them in the app bundle (Phase 6).
- **The version check** (`ffmpeg.rs`, before the exe is loaded) follows **FFmpeg's ABI rule**: within a major version each library stays backward compatible (later minor and micro releases only add functions, and fields at the end of structs), and macOS's loader applies the same rule (FFmpeg's libraries declare their major version as their compatibility version: `-compatibility_version,$(LIBMAJOR)` in its build). So each loaded library must have **the bindings' major version and at least their minor.micro**; anything else stops the run with what differs (a new major version may move struct fields). That keeps the libraries replaceable, as the LGPL wants (user, 2026-11-14; the first version demanded the exact version, which was stricter than needed). The license is reported, not enforced: BuildFFmpeg.sh guarantees what we ship; what a user swaps in is theirs. A normal run prints `gorky17: video: FFmpeg (LGPL version 2.1 or later): libavformat 63.1.102, libavcodec 63.1.102, libavutil 61.1.102, libswscale 10.1.102, libswresample 7.1.102; bindings from FFmpeg 9.0.2` (a newer library would show the bindings' version beside it).
- **What keeps that compatibility:** FFmpeg's ABI covers struct fields, not struct sizes. So the structs FFmpeg allocates (AVFrame, AVPacket, AVCodecContext, AVFormatContext, AVStream, AVCodecParameters) are only made and freed by FFmpeg's functions and used through pointers; the bindings give them no `Default`, so Rust code can't create one by mistake. By-value structs such as AVChannelLayout and AVRational keep it.
- **Checks** (`TestRuntime.sh`, now 41): that line; the program's search path `@executable_path/FFmpeg/lib`; the unit tests `loaded_ffmpeg_matches_the_bindings` and `same_major_and_at_least_as_new_is_compatible` (28 unit tests); and the committed bindings are byte for byte what `Tools/Bindings` makes from the test's own FFmpeg build ("up to date"). The test's FFmpeg is built from the shared tarball, without downloading.
- FFmpeg isn't used for decoding yet: the video player comes with R5.
