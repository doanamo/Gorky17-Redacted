# Decisions in force, by area

Read the area a task touches before designing a change there. The decisions that apply to all work are in `Project.md`. Each is one line, with its reason when that isn't obvious. Features are listed in `Features.md`, not here; the reasons behind gameplay changes are in their sections in `Docs/Runtime/`.

**Product and licensing**
- One language, no switching: the launcher's "Extract from GOG installer" extracts one GOG release of any language (through innoextract, which the player installs).
- Release prebuilt binaries that run on the user's own copy of the game, taken as it is: no checksum check (releases differ by store and language). The launcher (`Source/Launcher`) is egui drawn by wgpu (eframe; Metal on the Mac, as the game: OpenGL's uneven frame pacing there made scrolling stutter): one Rust UI for every system, its frames, logo and menu sounds (through `cpal`, as the game's sound) the game's own, read from the player's game folder at each start and never built in, its fonts egui's. It reads and writes `Settings.ini` and starts the built game from the project's folders; where a release keeps the settings, saves and replays is decided with the packaging.
- The launcher shows the game's own logo, from the game's files. The project's logo, for the players' page only, is our own lettering (a redesign, not a copy) with its "REDACTED" subtitle, drawn only by the launcher's code: the page's `assets/logo/title.png` (which the README shows) is `Build/Launcher --export-title`, so a change to it is made in that code and exported again. The launcher's player-facing texts, such as the Start tab's introduction (`Source/Launcher/src/intro.txt`), are written by the user.
- Fonts the port draws with are free for redistribution (SIL OFL or Apache 2.0), committed in `Data/Fonts/` with their licence files and built into the program; they replace the game's pixel fonts (and the text of its caption pictures, and the 3D battle font's letter shapes) only in the port's look (rasterized by `ab_glyph`, no system fonts, for other platforms later).

**Code and tools**
- Our tools are Rust (`iced-x86`).
- The bridge's declarations are attributes from its own proc-macro crate (`Source/Bridge/macros`, `syn` and `quote`, already in the runtime's dependency tree), not `macro_rules!`: plain Rust syntax, precise errors, checks while building.
- Generated code is plain C: one 4 GB guest memory at the original addresses, `void f(Cpu*)`, lazy flags, a dispatch table, x87 as `double`. Exceptions resume through `setjmp`/`longjmp` in the 25 functions with try blocks (`Design.md`).
- The MSVC C runtime and libjpeg are translated like game code.
- Exception handling exists only for the game's own code: its throws and catches run as the original does, through its recompiled C runtime and our C machinery (`Source/Native/`, for good). Our own code never throws or catches; Rust is for the platform. The game's exceptions are supported only as far as normal play uses them: an unexpected error (broken or missing data) may stop the port.
- Code the game copies (20 routines) or generates at run time (pixel converters) runs as hand-written C that reads the patched values.
- Builds are incremental, by contents: an object is recompiled only when its key (MD5 of compiler options, headers and C file) changes, and links rerun only when their inputs changed.

**Balance**
- What chests give and how strong the enemies are are separate settings: neither reads the other (the loot's targets use the original enemies' health), so players can combine them freely.

**Battle replays**
- Every battle is recorded to `Replays/` by default (`record-battles`), to gather reports from players. A replay holds actions as the game carried them out (the functions they end in), never mouse or key input, and a snapshot of the whole combat state at each turn boundary.
- Replay files are plain text that people and agents read directly (no compression): the battle's start in `base/`, one file per kind of object so a reader takes only what it needs, and each turn as only the properties that changed since then.

**Runtime**
- The runtime reports Windows 98. The Windows layer stays; parts of it are replaced by Mac-native code when a task needs it.
- Threads: winit owns the main thread and the game runs on its own thread; window events queue for `PeekMessageA`. The window's frames are drawn on a presenter thread of their own, so waiting for a drawable never holds up the main thread's events and display link. Game threads run one at a time, switching at `Sleep` or after a 20 ms slice.
- The picture is in layers: the game's 640×480 drawing is the base, and Direct3D draws on Metal at the window's size. Lock reads back; Unlock paints the changes in. The window has its own Metal queue, kept in step with the game's through two shared events, and the game never waits for it. `--no-metal` gives the game's Software Renderer (the tests' pictures) as a B5G6R5 texture.
- Deterministic runs: a virtual clock (1 ms per reading), input as Windows messages from a frame-based script (`--input`). The golden run checks the pictures.
- Sound: Miles' quick API on our own mixer through `cpal`. Video: FFmpeg's libraries, unmodified and dynamic, in a minimal LGPL-only build; FFmpeg's source never enters the repo, and our own Rust calls it.
- Upscaling models: downloaded by the build from their author's page, one fixed revision each, checked by SHA-256, never committed. Only safetensors files (names and numbers, no code; `.pth` files can run code when loaded), only under licences that allow passing them on, and run by our own engines, as Burn and ONNX Runtime are heavy and nothing Apple-only may be needed.
- The list of the pictures to upscale is committed and ships with the port: names, hashes and sizes hold no part of the game, and the pictures are read from the player's own copy. The game itself starts no second process for the upscaler; only the launcher does, when the player asks, and starting the game ends it.
- Texts the port adds come from `Data/text_localization.txt` in all six GOG languages (English fallback), not from code (`Runtime/Interface.md`, "The port's own texts").
- The driver dialog is answered automatically: "Direct3D HAL", or "Software Renderer" with `--no-metal`.
