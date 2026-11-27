//! Gorky 17 for macOS: the runtime around the recompiled game.
//!
//! Starts the native program the way Windows starts gorky17.exe (loader.rs), then runs it: the
//! recompiled C (game.o) calls back here for every Windows function (rt_dispatch_external),
//! for hooks (rt_entered, rt_replaced) and for fatal errors (rt_fatal). Exceptions are handled by our
//! C in native.o (RaiseException, RtlUnwind), and so is code the game copies into .data and
//! patches (copied_code.c).
//!
//! Windows functions are stand-ins (kernel32.rs, files.rs, registry.rs, clock.rs, user32.rs,
//! dialog.rs, ddraw.rs, miles.rs, ole32.rs; DirectDraw's COM objects too);
//! FFmpeg (ffmpeg.rs, linked dynamically) decodes the game's videos and MP3 sounds; audio.rs
//! plays the sounds through cpal (Core Audio).
//! a Windows function without a stand-in stops the program with its name.
//!
//! Two threads (window.rs): the main thread runs winit's event loop and the Mac window; the
//! game runs on the "game" thread, from loading the exe to the end. Threads the game starts
//! (CreateThread) get host threads of their own, but run one at a time (threads.rs).
//!
//! Usage: gorky17 [--trace] [--stop-at-winmain] [--deterministic] [--saves <folder>] [path/to/gorky17.exe]
//!   --trace            print every Windows call with its caller and result
//!   --stop-at-winmain  exit (code 0) as soon as WinMain starts
//!   --deterministic    a virtual clock (clock.rs): two runs see exactly the same times
//!   --saves <folder>   where the game's own files go (default: Saves next to the game folder)
//!   --fullscreen       start in full screen (Ctrl+Cmd+F or the green button toggle it);
//!                      without it the game starts as the last run ended (Saves/Registry.reg)
//!   --windowed         start in a window even if the last run ended in full screen
//!   --no-widescreen    full screen shows 640×480 with black bars, as the original
//!   --widescreen <w>   the screen's width in game pixels (640-960, widescreen.rs), in a
//!                      window too (tests); without it full screen takes the display's shape
//!   --widescreen-surfaces <w>  surfaces that wide but frames 640, as in a window (tests)
//!   --original-mouse-bounds  widescreen: the game's fixed 640 edges for the mouse stay (edge
//!                      scrolling at x > 620, no ground clicks right of 640)
//!   --original-tooltip-edge  a tooltip past the right edge moves back to it, over the cursor
//!                      (without it: left of the cursor)
//!   --original-loading-spinner  widescreen: the squeeze's sprite (centred in the wide frame)
//!                      stays under the loading screen, its right part beside the spinner
//!   --original-sound-centre  widescreen: positional sounds keep the 640 screen's centre and
//!                      half width (sounds right of x 640 play quieter and panned)
//!   --original-menu    widescreen: the main and Escape menus stay a 640 frame with bars
//!   --fps              the frame rate and timing overlay from the start (fps_overlay.rs; the
//!                      console command fps turns it on and off)
//!   --original-locks   Metal: the main menu's and the console's locks of the picture even when
//!                      they write nothing (each shrinks the twin into memory: empty_locks.rs)
//!   --original-border  the main menu's 1-pixel black frame around the 640×480 picture, as the
//!                      game draws it (empty_locks.rs)
//!   --original-camera-centre  widescreen: the camera puts the character at x 320 of a wide
//!                      frame (left of the middle), also in moves the scripts start
//!   --original-battle-summary  widescreen: the battle summary box at x 10 of a wide frame
//!   --original-victory-text    widescreen: the victory text centred on x 320 of a wide frame
//!   --original-tile-picking  widescreen: in a battle zoomed to fit, tiles picked under the
//!                      unzoomed mouse point (the hovered and clicked tile off the cursor)
//!                      (left of the middle), as on a 640 screen
//!   --original-dialogue-box  widescreen: the dialogue box (portrait and lines) centred on the
//!                      640 screen (left of the middle of a wide frame)
//!   --original-level-up  widescreen: the level-up screen placed as on a 640 screen (seen at
//!                      x 700 before it slides in, stopping left of the middle)
//!   --original-picture-edges  Metal: Direct3D geometry ending inside the picture's first or last
//!                      pixel drawn as given (with multisampling or above 2x a light line along
//!                      the main menu's left and top edges; the fades leave the top row and
//!                      the left column bright)
//!   --log-slivers      Metal (a study): every Direct3D draw reaching the picture's edges
//!   --log-meshes       a study: every mesh part the game draws, whole, once per shape (studies.rs)
//!   --no-smooth-models  Metal: the characters' 3D models as the game made them (also
//!                      --original-models). By default they are drawn as curved surfaces (PN
//!                      triangles), sharp edges rounded off; --smooth-level N (pieces per edge, default 3),
//!                      --smooth-crease DEGREES (sharper edges are rounded only near the edge,
//!                      default 150), --smooth-round F (that rounding's width as a share of the
//!                      faces, default 0.33; 0 keeps them sharp), --smooth-corner F (corners
//!                      pushed in F times the edges' rule, default 2), --smooth-objects (every
//!                      object, not only the characters), --smooth-band-step DEGREES (a
//!                      rounded edge cut across into steps turning by at most this, default 30;
//!                      0: always the level's count), --smooth-detail PIXELS (each edge cut into
//!                      steps about this long on screen, at most the level; default 3; 0: always
//!                      the level's count), --smooth-fill F (how close a band passes to its
//!                      edge: 0 cuts in and thins the shape, 1 through the edge; default 1),
//!                      --no-smooth-shading (the game's own vertex colours on each face, not
//!                      averaged over smooth faces and blended across rounded edges),
//!                      --smooth-method loop|pn (default loop: Loop subdivision, nothing
//!                      swells; pn: PN triangles with the rounded bands above),
//!                      --smooth-steps N (Loop's steps, 1-3, default 1), --smooth-keep F
//!                      (rounds of making up Loop's shrinking, default 3),
//!                      --log-smooth
//!   --wireframe-characters  Metal (a study): the characters drawn as lines, their triangles' edges
//!                      (the smoothed triangles; with --no-smooth-models, the game's own)
//!   --dump-textures <folder>  Metal (a study): every Direct3D texture as drawn, saved with
//!                      nearest, bilinear and MetalFX 2x and 4x side by side (texture_study.rs)
//!   --original-turn-text  widescreen: the "Enemy Turn" and "Player Turn" texts centred on x 320
//!                      of a wide frame (left of the middle), as on a 640 screen
//!   --original-video-skip  the game's own video keys: Escape, Space or key 0x80 skip any video,
//!                      and one start-up video skipped skips all the rest (without it: any key
//!                      or mouse button skips all the start-up videos; in-game cinematics Escape
//!                      only)
//!   --texture-scale <1|2|4>  Metal: the 3D textures upscaled by MetalFX that many times, with
//!                      mipmaps, once they stay the same for 2 frames (default 4)
//!   --original-textures  Metal: the 3D textures as the game made them (--texture-scale 1)
//!   --original-arrows  Metal: the facing arrows (turning a hero) with the game's own texture,
//!                      not our smooth, symmetrical one (arrow_texture.rs)
//!   --original-text-edges  Metal: the 3D fonts' letters (turn texts, floating texts, menus)
//!                      magnified as the game's texture is, not with sharp edges (text_edges.rs)
//!   --soundtrack <folder>  where GOG's soundtrack release is looked for (default: Soundtrack
//!                      next to the game folder); its tracks play instead of the game's music,
//!                      at the game's loudness (soundtrack.rs)
//!   --soundtrack-levels  the soundtrack at its own (mastered, louder) levels
//!   --original-music   the game's own music even when a soundtrack is there
//!   --original-video-volume  the videos' sound at full level, not at the effects volume (`mvolume`)
//!   --centred-hud      widescreen: the location's panel stays 640 wide in the middle, with
//!                      strips of closed buttons beside it (else it is scaled to the width)
//!   --keep-background-rate  do not slow the drawing to 10 frames a second while the
//!                      window is visible but not the active one (the sound still fades)
//!   --background       never take focus or show the window, no sound, the Mac's input ignored;
//!                      the game runs as if active (repros and tests while the user works on)
//!   --save-screens <folder>  save every 500th picture drawn onto the screen (the videos
//!                      draw there) and every 500th flipped frame as BMP, for looking
//!                      without a screen (a wide frame with the scaled panel also as
//!                      shown: shown_NNNNNN.bmp, the window's panel layer over it)
//!   --screens-every <n>  with --save-screens: every n-th instead of every 500th
//!   --screens-from <n>  with --save-screens: none before the n-th (a close look at one moment)
//!   --quit-after <seconds>  end the program (exit code 4) if it still runs then: for
//!                      unattended runs, e.g. a game paused because its window has no focus
//!   --quit-after-frames <n>  end the program (exit code 4) at the n-th flipped frame: an
//!                      exact end for deterministic runs
//!   --input <file>     scripted mouse and keyboard, by frame (input.rs, parse_script); with
//!                      --deterministic the only input (the Mac's is ignored)
//!   --save-sound <file.wav>  record the game's sound (the mix, 44.1 kHz stereo, following the
//!                      clock) and save it when --quit-after-frames ends the run: for listening
//!                      to a deterministic run
//!   --level <name>     start in a location or battle (a folder of dat/, e.g. 03_museum or
//!                      04__city_hotelentrance) instead of the main menu: a new game, then
//!                      that place, as the developer console's `level` (console.rs)
//!   --skip-intro-videos  skip the start-up videos (topware, logo, intro): they look missing
//!                      to the game, which goes straight on to the main menu; for quicker runs
//!   --skip-videos-after <seconds>  every video ends after that long, as if it ended there
//!                      (its duration is reported shorter): the game plays every video and goes
//!                      on as after its end; for quicker test runs (amstream.rs). (Escape would
//!                      skip the rest of a chain: the start-up videos stop at the first.)
//!   --software-cursor  the game draws its cursor into the picture, as on Windows (always so
//!                      with --deterministic or --background); otherwise the Mac's own
//!                      cursor shows the game's picture, without lag (cursor.rs)
//!   --hardware-cursor  the Mac's cursor even with --deterministic or --background (tests)
//!   --trace-cursor     print each new way the game draws its cursor once (cursor.rs)
//!   --check-cursor     with the software cursor: check cursor.rs' decoding of the cursor
//!                      against the game's own drawing (a summary at --quit-after-frames)
//!   --test-picture     show a test picture (color bars, gray ramp) when the window opens and
//!                      keep it for 15 s, to check the display (display.rs)
//! Default exe: Game/gorky17.exe. Its folder is the game folder (read-only, files.rs).
//!
//! Rules for this code (Recompiler Design section 15): functions called from C are
//! `extern "C-unwind"`, and while they call into C that may longjmp (game code, exceptions)
//! they hold nothing that needs cleanup (no String/Vec/locks alive across the call).

mod aim;
mod amstream;
mod arrow_texture;
mod audio;
mod blood;
mod clock;
mod chest_take;
mod continue_game;
mod cpu;
mod cursor;
mod ddraw;
mod dialog;
mod empty_locks;
mod enemy_turn;
mod direct3d;
mod display;
mod ffmpeg;
#[allow(non_upper_case_globals, non_camel_case_types, non_snake_case, dead_code, clippy::all)]
mod ffmpeg_bindings;
mod files;
mod studies;
mod texture_study;
mod texture_upscale;
mod text_edges;
mod free_ranges;
mod hud_restore;
mod heap;
mod inventory_close;
mod console;
mod fps_overlay;
mod item_list;
mod item_reuse;
mod item_tooltip;
mod input;
mod keys;
mod kernel32;
mod loader;
mod loading;
mod miles;
mod ole32;
mod pacing;
mod panel_hero;
mod party;
mod popup_slide;
mod portrait;
mod quick_save;
mod render_scale;
mod save_repair;
mod shadow_map;
mod smooth_models;
mod shadow_penumbra;
mod shadow_resolution;
mod soundtrack;
mod span_patch;
mod registry;
mod threads;
mod trap;
mod depth_calibration;
mod camera;
mod characters;
mod effects;
mod facing_arrows;
mod selection_brackets;
mod screen_shake;
mod ui_mouse;
mod user32;
mod virtual_memory;
mod video_skip;
mod vsync;
mod widescreen;
mod weaken;
mod wide_menu;
mod window;
mod zoom;

use cpu::{Cpu, push32, rd32};
use std::ffi::{CStr, c_char};

unsafe extern "C-unwind" {
    /// Generated (dispatch.c): call whatever lives at a guest address.
    fn dispatch(c: *mut Cpu, addr: u32);
    /// native.o: Windows' exception functions, and the handler of Windows' own record.
    fn rt_RaiseException(c: *mut Cpu);
    fn rt_RtlUnwind(c: *mut Cpu);
    fn rt_nested_handler(c: *mut Cpu);
    /// native.o (copied_code.c): code the game copied into .data and patched; runs the
    /// hand-written C for it and returns 1 if `addr` is one of the buffers.
    fn rt_copied_code(c: *mut Cpu, addr: u32) -> i32;
    fn rt_generated_code(c: *mut Cpu, addr: u32) -> i32;
    fn rt_generated_code_describe(addr: u32, out: *mut u8, size: i32) -> i32;
}

/// guest.h RT_NESTED_HANDLER: the handler address of Windows' own exception record.
const RT_NESTED_HANDLER: u32 = 0xfffe_fff0;
/// Return address given to the entry point: reaching it means the program returned.
const PROGRAM_RETURNED: u32 = 0xfffe_0000;
/// Return address pushed when the runtime calls game code (a window procedure, a callback):
/// the game's `ret` only pops it.
const CALLBACK_RETURN: u32 = 0xfffe_0010;

/// Calls game code from inside a Windows function (a window procedure, an enumeration
/// callback): the arguments pushed right to left, then CALLBACK_RETURN; returns eax. The stack
/// pointer is put back afterwards, whether the callee removed its arguments (stdcall) or not.
/// Recompiler Design section 15: the caller holds nothing that needs cleanup meanwhile.
pub fn call_guest(c: &mut Cpu, addr: u32, args: &[u32]) -> u32 {
    let saved_esp = c.esp;
    for &a in args.iter().rev() {
        push32(c, a);
    }
    push32(c, CALLBACK_RETURN);
    unsafe { dispatch(c, addr) };
    c.esp = saved_esp;
    c.eax
}

/// Everything the runtime keeps, used by the game thread only.
pub struct State {
    /// Windows function names by placeholder (index = address - IMPORT_BASE): the exe's imports,
    /// then any found at run time with GetProcAddress.
    pub names: Vec<String>,
    pub trace: bool,
    /// --test-picture: show display.rs's test picture when the window opens.
    pub test_picture: bool,
    /// The game draws through Direct3D, on Metal (direct3d.rs): the default (`--metal`, accepted
    /// for clarity). `--software`: the dialog picks the game's own Software Renderer instead.
    pub direct3d: bool,
    /// --affine-textures: Direct3D's textures interpolated straight, as the original asked
    /// (direct3d.rs); by default perspective-correct.
    pub affine_textures: bool,
    /// --tick-mouse: the UI drawn at the mouse position of the last tick, as the original
    /// (ui_mouse.rs; by default at the mouse as it is now).
    pub tick_mouse: bool,
    /// --tick-camera: the location's camera drawn where the last tick left it, as the original
    /// (camera.rs; by default blended between the last two ticks).
    pub tick_camera: bool,
    /// --tick-characters: the characters drawn where the last tick left them, as the original
    /// (characters.rs; by default blended between the last two ticks).
    pub tick_characters: bool,
    /// --tick-brackets: the brackets around the active hero drawn at the rectangle of the last
    /// tick, as the original (selection_brackets.rs; by default where the hero is drawn).
    pub tick_brackets: bool,
    /// --tick-effects: flying projectiles drawn where the last tick left them, as the original
    /// (effects.rs; by default blended between the last two ticks).
    pub tick_effects: bool,
    /// --original-popup-slide: the battle panel's side popups and the level-up screen slide as
    /// the original, a sixth of the way each tick and a snap at the end (popup_slide.rs; by
    /// default a timed curve with a gentle start and no snap, drawn between ticks).
    pub original_popup_slide: bool,
    /// `--enemy-pauses PERCENT`: the pauses in the enemies' turn (at its start, after an
    /// attacking enemy, before an attack, after a turn effect) cut to that share of their length
    /// (default 33; enemy_turn.rs). `--original-enemy-pauses` keeps them whole (100).
    pub enemy_pauses: u32,
    /// `--enemy-gap PERCENT`: the pause after an attacking enemy, before the next one starts,
    /// cut to that share of its 80 ticks (default 0: none; enemy_turn.rs). 100 with
    /// `--original-enemy-pauses`.
    pub enemy_gap: u32,
    /// --software-zoom: the location's zoom stretched on the CPU at 640×480, as the original
    /// does without stretching blits (zoom.rs; by default on the GPU, Direct3D path only).
    pub software_zoom: bool,
    /// --paint-all: every pixel the game writes is painted into the twin again, even when the
    /// twin already shows its colour (direct3d.rs, `Target::painted`).
    pub paint_all: bool,
    /// --timer-flip: `Flip` waits for a 60 Hz timer instead of the
    /// display's own refreshes (vsync.rs).
    pub timer_flip: bool,
    /// --frame-arrows: the arrows around a hero being turned pulse once per drawn frame, as the
    /// original (facing_arrows.rs; by default once per tick, blended between ticks).
    pub frame_arrows: bool,
    /// --original-arrows: the facing arrows drawn with the game's own texture (facing_arrows.rs;
    /// by default our smooth, symmetrical one, arrow_texture.rs).
    pub original_arrows: bool,
    /// --frame-shake: the screen shake counts down and jitters once per drawn frame, as the
    /// original (screen_shake.rs; by default once per tick, blended between ticks).
    pub frame_shake: bool,
    /// --log-camera: a study, a line per drawing with the camera and the tick (camera.rs).
    pub log_camera: bool,
    /// --trace-sprites: a study (studies.rs, `trace_sprite`).
    pub trace_sprites: bool,
    /// --log-shadow: a study, a line per Direct3D draw with its vertices' ranges, and the
    /// shadow object's light and the projection constants per frame (studies.rs).
    pub log_shadow: bool,
    /// --log-meshes: a study, every mesh part the game draws, whole, once per shape (studies.rs).
    pub log_meshes: bool,
    /// --log-smooth: counts of the smooth models' parts and triangles (smooth_models.rs).
    pub log_smooth: bool,
    /// The characters' 3D models drawn as curved surfaces, sharp edges rounded off (smooth_models.rs;
    /// the default; off with --no-smooth-models or --original-models).
    pub smooth_models: bool,
    /// The videos' sound at the game's effects volume (`mvolume`; amstream.rs); off with
    /// --original-video-volume (the original played it at full level).
    pub video_master_volume: bool,
    /// --smooth-objects: every object smoothed, not only the characters.
    pub smooth_objects: bool,
    /// --wireframe-characters: the characters drawn as lines (smooth_models.rs `wireframe_draw`).
    pub wireframe_characters: bool,
    /// --smooth-level N: each smoothed edge cut into N pieces (1-8, default 3).
    pub smooth_level: u32,
    /// --smooth-band-step DEGREES: each rounded edge's band cut across into steps turning by at
    /// most this much (default 30; 0: always the level's count).
    pub smooth_band_step: f32,
    /// --smooth-detail PIXELS: each rounded edge cut into steps about this long on screen (game
    /// pixels, measured when a part is first drawn; default 3; 0: always the level's count).
    pub smooth_detail: f32,
    /// --smooth-fill F: how close a rounded edge's band passes to the edge (0: cuts in, the shape
    /// thins; 1: through the edge; default 1).
    pub smooth_fill: f32,
    /// Smooth shading of the smoothed models: the game's vertex colours averaged over smooth
    /// faces and blended across rounded edges (smooth_models.rs `Shade`; the default; off with
    /// --no-smooth-shading).
    pub smooth_shading: bool,
    /// Loop subdivision (loop_subdivision.rs; the default);
    /// --smooth-method pn: PN triangles with rounded bands instead; --smooth-steps N Loop's steps
    /// (1-3, default 1: two look too smooth).
    pub smooth_loop: bool,
    pub smooth_steps: u32,
    /// --smooth-keep F: with Loop, rounds of making up its shrinking (0-8, default 3).
    pub smooth_keep: f32,
    /// --smooth-crease DEGREES: faces bending by more than this meet at a sharp edge (default 150:
    /// boxes such as boots curve whole; at 90 boxy heads round off).
    pub smooth_crease: f32,
    /// --smooth-round F: sharp edges rounded off over this share of their faces (0-0.33, default
    /// 0.33; 0 keeps them sharp).
    pub smooth_round: f32,
    /// --smooth-corner F: corners pushed in by F times the edges' rule (0-3, default 2).
    pub smooth_corner: f32,
    /// --log-bridge: a study, a line per Lock, Unlock and Flip of Direct3D's twins on Metal
    /// (direct3d.rs; `RUNTIME.md`, "The window's own command queue").
    pub log_bridge: bool,
    /// --log-slivers: a study (direct3d.rs): every Direct3D draw less than 2 pixels wide or tall.
    pub log_slivers: bool,
    /// --dump-textures FOLDER: a study (texture_study.rs): the Direct3D textures as drawn, and
    /// upscaled by MetalFX next to nearest and bilinear.
    pub dump_textures: Option<std::path::PathBuf>,
    /// --original-picture-edges: Direct3D geometry ending inside the picture's edge pixels is drawn
    /// as given (direct3d.rs, `snap_to_picture_edge`).
    pub original_picture_edges: bool,
    /// --log-objects FIRST-LAST: a study, the objects' changed fields per drawing (studies.rs).
    pub log_objects: Option<(u64, u64)>,
    /// --original-chests: ammo taken from a chest is lost when the hero has no stack of it, as in
    /// the original (chest_take.rs).
    pub original_chests: bool,
    /// --original-span-patch: the Software Renderer's call at 0x43d506 applies the wrong patcher
    /// to a copied span routine, as in the original; the copy check then stops the program
    /// (span_patch.rs).
    pub original_span_patch: bool,
    /// --original-inventory: an item held on the mouse vanishes when the inventory screen is
    /// closed with Escape, as in the original (inventory_close.rs).
    pub original_inventory: bool,
    /// --original-console: the developer console (F11 or ` ~) opens only with the developer
    /// switch, as in the original (console.rs).
    pub original_console: bool,
    /// --level NAME: the game starts in NAME (a folder of dat/) instead of the main menu, as the
    /// console's `level NAME` (console.rs, `start_level`).
    pub level: Option<String>,
    /// --original-item-list-switch: the battle panel's item list closes when the active hero
    /// changes, as in the original (panel_hero.rs).
    pub original_item_list_switch: bool,
    /// --original-hud: the panel hidden with Space stays hidden through battles, cutscenes and
    /// location changes, as in the original (hud_restore.rs).
    pub original_hud: bool,
    /// --original-item-use: out of battle the use mode (a bandage on a hero) ends after one
    /// use, as in the original, instead of picking the next item of the same kind (item_reuse.rs).
    pub original_item_use: bool,
    /// --original-blood: a hit's blood as the original's few large drops, not blood.rs's spray.
    pub original_blood: bool,
    /// --original-depth-lock: a Z-buffer Lock after the GPU drew depths reads them back (a
    /// shrink, the CPU waits for the GPU), as does a colour Lock; not painting every depth at
    /// the Unlock instead (the game writes all of them, direct3d.rs `lock`).
    pub original_depth_lock: bool,
    /// --original-interface-lock: the location's interface pass after the 3D reads the GPU's
    /// picture back (a shrink, the CPU waits) before the game draws over it, instead of the game
    /// writing into the background it drew before and the written pixels going over the twin
    /// (direct3d.rs `lock`, overlay).
    pub original_interface_lock: bool,
    /// --original-text-edges: the 3D fonts' letters with the game's own alpha, magnified as it is,
    /// not with sharp edges (text_edges.rs).
    pub original_text_edges: bool,
    /// --shadow-texture <side>: the shadow texture's side, 256 (the game's, also
    /// --original-shadows), 512 (the default; shadow_resolution.rs) or 1024.
    pub shadow_texture: u32,
    /// The shadows' soft edge: the blur radius at a shadow's tip as a share of its length (shadow_penumbra.rs; 0 = off).
    pub shadow_penumbra: f32,
    /// Shadows from shadow maps instead of the game's (shadow_map.rs; the default, Direct3D path
    /// only): `--no-shadow-maps` keeps the game's with their soft edge,
    /// `--original-shadows` the game's as they were.
    pub shadow_maps: bool,
    /// `--shadow-all-faces`: every caster face into the shadow map, not only those turned from
    /// the light (shadow_map.rs, `away_from_light_into`; for comparing).
    pub shadow_all_faces: bool,
    /// `--game-shadow-fill`: the game's shadow buffer is filled even with shadow maps, as the
    /// original (shadow_map.rs, `skip_game_fill`; nothing reads it then).
    pub game_shadow_fill: bool,
    /// `--study-lock-fill HEX`: at each Lock that reads the GPU's picture back, guest memory is
    /// then filled with this RGB 565 colour instead, and the Unlock logs what the game wrote
    /// (direct3d.rs, `study`; `StudyLockReads.sh`). For finding out whether the game reads the
    /// pixels it draws over; the picture is wrong meanwhile.
    pub study_lock_fill: Option<u16>,
    /// `--study-lock-dump DIR`: with `--study-lock-fill`, every 100th frame's studied Unlocks also
    /// save the picture the game left (raw 16-bit, little-endian, `cols` × 480) into DIR.
    pub study_lock_dump: Option<std::path::PathBuf>,
    /// `--study-depth-fill HEX`: at each Lock of the Z-buffer, guest memory is filled with this
    /// value, and the Unlock logs what the game wrote (direct3d.rs, `study`): does the game write
    /// every depth each frame? The 3D picture is wrong meanwhile.
    pub study_depth_fill: Option<u16>,
    /// `--profile-shadows`: the shadow maps' stages timed, averages per frame every 600 frames
    /// (shadow_map.rs, `Profile`); the GPU work of the map and facing passes waited for.
    pub profile_shadows: bool,
    /// `--shadow-strength F`: the shadows' darkness times F (default 1: 0.45; shadow_map.rs).
    pub shadow_strength: f32,
    /// `--shadow-body F`: the share of that darkness on the characters, their own lighting and
    /// shadows cast on them (default 0.75, about the battle's earlier 0.35; 1 as dark as on the
    /// ground).
    pub shadow_body: f32,
    /// `--shadow-debug N`: the shadow pass shows what it decided (1: character red, scenery green;
    /// 2: shadowed red, in front of the map's caster green, no caster blue; 3: no shadows at all;
    /// 4: characters' own depth against the map's: within a texel green, behind red, in front blue;
    /// 5: shaded by something near yellow, far red, lit green; 6: 2 with the old skip of a
    /// character's side turned from the light, skipped pixels yellow; 7: the characters' own
    /// lighting as grey, red where the facing buffer has no surface for the pixel; 8: the soft
    /// edge's radius on the scenery, black 0 to white the widest, characters grey; 10: green where
    /// the map named the caster whose feet the soft edge grows from, red where the nearest feet).
    pub shadow_debug: u32,
    /// `--dump-shadow-map DIR`: every 100th shadow map saved as a picture (shadow_map.rs).
    pub dump_shadow_map: Option<std::path::PathBuf>,
    /// --texture-scale <1|2|4>: the Direct3D textures upscaled by MetalFX that many times
    /// (default 4; 1, also --original-textures: as the game's; texture_upscale.rs).
    pub texture_scale: u32,
    /// --metal-scale <1-8>: a fixed resolution for Direct3D's drawing on Metal, 640×480 times it
    /// (fractions allowed), instead of the window's (direct3d.rs).
    pub direct3d_scale: Option<f32>,
    /// --msaa <1|2|4|8>: multisampling of Direct3D's drawing (default 4; 1 = off).
    pub msaa: u32,
    /// --filter metalfx|sharp|smooth: how the game's own 2D picture is scaled on the Direct3D
    /// path (direct3d.rs); default MetalFX (sharp bilinear where MetalFX can't).
    pub filter: direct3d::Filter,
    /// --find-pixels X,Y,LENGTH@FRAME: a study (studies.rs).
    pub find_pixels: Option<(u32, u32, u32, u32)>,
    /// --save-globals FIRST-LAST:FOLDER: a study (studies.rs).
    pub save_globals: Option<(u32, u32, std::path::PathBuf)>,
    /// --dump-items FRAME[,FRAME...]: the game's item objects listed at those frames (studies.rs).
    pub dump_items: Vec<u32>,
    /// --level-up FRAME[,FRAME...]: the active hero gains a level at those frames (studies.rs).
    pub level_up: Vec<u32>,
    /// --panorama FRAME[,FRAME...]: the cutscene letterbox turned on at those frames (studies.rs).
    pub panorama: Vec<u32>,
    /// --game-over FRAME[,FRAME...]: the game over screen started at those frames (studies.rs).
    pub game_over: Vec<u32>,
    /// --victory FRAME[,FRAME...]: a battle won (the victory, then the summary) at those frames (studies.rs).
    pub victory: Vec<u32>,
    /// --repair-items "FRAME;ACTION;...": the items repaired at that frame (save_repair.rs).
    pub repair_items: Option<(u32, Vec<save_repair::Action>)>,
    /// --save-screens <folder>: every 500th picture drawn onto the screen and every 500th
    /// flipped frame saved as BMP.
    pub save_screens: Option<std::path::PathBuf>,
    /// --screens-every <n>: save every n-th instead (default 500).
    pub screens_every: u32,
    /// --screens-from <n>: save none before the n-th screen update or flipped frame.
    pub screens_from: u32,
    /// --quit-after-frames <n>: exit (code 4) at the n-th flipped frame (ddraw.rs, Flip).
    pub quit_after_frames: Option<u32>,
    /// --save-sound <file>: the game's sound, mixed, saved as WAV at the end (miles.rs).
    pub save_sound: Option<std::path::PathBuf>,
    /// --skip-videos-after <seconds>: every video ends after that long (amstream.rs).
    pub skip_videos_after: Option<std::time::Duration>,
    stop_at_winmain: bool,
    hooks: Vec<(u32, String)>,
    pub k32: kernel32::Kernel32,
    pub files: files::Files,
    pub clock: clock::Clock,
    pub user32: user32::User32,
    pub ddraw: ddraw::DirectDraw,
    pub ole32: ole32::Ole32,
    pub amstream: amstream::AmStream,
    pub miles: miles::Miles,
    /// GOG's soundtrack instead of the game's music (soundtrack.rs; --soundtrack, --original-music).
    pub soundtrack: soundtrack::Soundtrack,
}

/// Whether --save-screens saves the n-th picture (`State::screens_every`, `screens_from`).
pub fn save_now(every: u32, from: u32, n: u32) -> bool {
    n >= from && n % every == 0
}

static mut STATE: Option<State> = None;

thread_local! {
    /// Copied-code addresses already traced (rt_dispatch_external).
    static COPIED_CODE_TRACED: std::cell::RefCell<std::collections::BTreeSet<u32>> = Default::default();
    /// Generated-code trace lines already printed (rt_dispatch_external).
    static GENERATED_CODE_TRACED: std::cell::RefCell<std::collections::BTreeSet<String>> = Default::default();
}

pub fn state() -> &'static mut State {
    unsafe { (*(&raw mut STATE)).as_mut().expect("runtime not started") }
}

fn main() {
    // The main thread belongs to the window system; the game gets its own (window.rs).
    if std::env::args().any(|a| a == "--fullscreen") {
        window::START_FULLSCREEN.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--windowed") {
        window::START_WINDOWED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--background") {
        window::BACKGROUND.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // The surfaces' width (widescreen.rs), before the game makes them: --widescreen WIDTH forces
    // one (in a window too); otherwise the widest display's shape, for full screen
    // (--no-widescreen, and runs in the background: 640, the original).
    let number_after = |flag: &str| std::env::args().skip_while(|a| a != flag).nth(1).and_then(|v| v.parse::<u32>().ok());
    if let Some(w) = number_after("--widescreen") {
        widescreen::set_width(w, true);
    } else if let Some(w) = number_after("--widescreen-surfaces") {
        // As in a window on a wide display: wide surfaces, 640 frames (tests).
        widescreen::set_width(w, false);
    } else if !window::background() && !std::env::args().any(|a| a == "--no-widescreen") {
        widescreen::set_width(window::widest_display(), false);
    }
    if std::env::args().any(|a| a == "--original-mouse-bounds") {
        widescreen::ORIGINAL_MOUSE_BOUNDS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-tooltip-edge") {
        item_tooltip::ORIGINAL_TOOLTIP_EDGE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-loading-spinner") {
        widescreen::ORIGINAL_LOADING_SPINNER.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-sound-centre") {
        widescreen::ORIGINAL_SOUND_CENTRE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-locks") {
        empty_locks::ORIGINAL_LOCKS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-border") {
        empty_locks::ORIGINAL_BORDER.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-menu") {
        wide_menu::ORIGINAL_MENU.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-camera-centre") {
        widescreen::ORIGINAL_CAMERA_CENTRE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-battle-summary") {
        widescreen::ORIGINAL_BATTLE_SUMMARY.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-tile-picking") {
        widescreen::ORIGINAL_TILE_PICKING.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-victory-text") {
        widescreen::ORIGINAL_VICTORY_TEXT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-dialogue-box") {
        widescreen::ORIGINAL_DIALOGUE_BOX.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-level-up") {
        widescreen::ORIGINAL_LEVEL_UP.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(name) = std::env::args().skip_while(|a| a != "--video-filter").nth(1) {
        if !display::set_video_filter(&name) {
            eprintln!("gorky17: --video-filter: metalfx, metalfx-direct or bilinear, not {name:?}");
            std::process::exit(2);
        }
    }
    if let Some(k) = number_after("--video-prescale") {
        display::VIDEO_PRESCALE.store(k.clamp(1, 4), std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(f) = std::env::args().skip_while(|a| a != "--video-nlmeans").nth(1) {
        let Some(f) = f.parse::<f32>().ok().filter(|f| *f >= 0.0) else {
            eprintln!("gorky17: --video-nlmeans: a strength (0 = off), not {f:?}");
            std::process::exit(2);
        };
        display::VIDEO_NLMEANS.store(f.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--log-video-waits") {
        crate::ffmpeg::LOG_WAITS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(r) = number_after("--video-lookahead") {
        display::VIDEO_LOOKAHEAD.store(r.min(6), std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(d) = number_after("--video-deblock") {
        display::VIDEO_DEBLOCK.store(d.min(32), std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(g) = number_after("--video-grain") {
        display::VIDEO_GRAIN.store(g.min(32), std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-video-lines") {
        display::ORIGINAL_VIDEO_LINES.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // A study that needs no game: --dump-video FILE OUT [--processed | --chroma] (studies.rs), after the
    // video layer's options above.
    if let Some(i) = std::env::args().position(|a| a == "--dump-video") {
        let a: Vec<String> = std::env::args().skip(i + 1).take(2).collect();
        let [file, out] = a.as_slice() else {
            eprintln!("gorky17: --dump-video FILE OUT");
            std::process::exit(2);
        };
        let flag = |f: &str| std::env::args().any(|a| a == f);
        match studies::dump_video(file, out, flag("--processed"), flag("--chroma")) {
            Ok(text) => eprintln!("gorky17: dump-video: {file}: {text}"),
            Err(e) => {
                eprintln!("gorky17: dump-video: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if std::env::args().any(|a| a == "--original-video-skip") {
        video_skip::ORIGINAL_VIDEO_SKIP.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-turn-text") {
        widescreen::ORIGINAL_TURN_TEXT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--centred-hud") {
        widescreen::CENTRED_HUD.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--keep-background-rate") {
        vsync::NO_BACKGROUND_SLOWDOWN.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--fps") {
        fps_overlay::set_enabled(true);
    }
    if std::env::args().any(|a| a == "--log-pacing") {
        pacing::set_enabled(true);
    }
    if std::env::args().any(|a| a == "--low-power") {
        vsync::FORCE_LOW_POWER.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--free-cursor") {
        trap::DISABLED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let software_cursor = std::env::args().any(|a| ["--deterministic", "--background", "--software-cursor"].contains(&a.as_str()));
    let hardware_cursor = std::env::args().any(|a| a == "--hardware-cursor") || !software_cursor;
    cursor::HARDWARE.store(hardware_cursor, std::sync::atomic::Ordering::Relaxed);
    window::run(game)
}

/// The game thread: loads the exe and runs it, as Windows would start it.
fn game() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    let saves_arg = value("--saves");
    if let Some(seconds) = value("--quit-after").and_then(|v| v.parse::<u64>().ok()) {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(seconds));
            eprintln!("gorky17: quitting after {seconds} s (--quit-after)");
            std::process::exit(4);
        });
    }
    // The exe is the first argument that is neither an option nor an option's value.
    let option_values: Vec<usize> =
        ["--saves", "--level", "--video-filter", "--video-deblock", "--video-grain", "--video-lookahead", "--video-nlmeans", "--video-prescale", "--widescreen", "--widescreen-surfaces", "--metal-scale", "--msaa", "--filter", "--render-scale", "--upscale-filter", "--upscale-sharpness", "--find-pixels", "--dump-textures", "--save-globals", "--log-objects", "--dump-items", "--level-up", "--panorama", "--game-over", "--victory", "--repair-items", "--save-screens", "--screens-every", "--screens-from", "--save-sound", "--quit-after", "--quit-after-frames", "--input", "--skip-videos-after", "--shadow-texture", "--shadow-penumbra", "--dump-shadow-map", "--shadow-debug", "--shadow-strength", "--shadow-body", "--smooth-level", "--smooth-band-step", "--smooth-detail", "--smooth-fill", "--smooth-crease", "--smooth-method", "--smooth-steps", "--smooth-keep", "--smooth-round", "--smooth-corner", "--texture-scale", "--study-lock-fill", "--study-lock-dump", "--study-depth-fill"].iter().filter_map(|f| args.iter().position(|a| a == f).map(|i| i + 1)).collect();
    let exe = args
        .iter()
        .enumerate()
        .find(|(i, a)| !a.starts_with("--") && !option_values.contains(i))
        .map(|(_, a)| a)
        .cloned()
        .unwrap_or_else(|| "Game/gorky17.exe".to_string());
    let game = std::fs::canonicalize(&exe).ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default();
    let saves = saves_arg.map(std::path::PathBuf::from).unwrap_or_else(|| game.join("../Saves"));
    let soundtrack = soundtrack::Soundtrack::new(flag("--original-music"), value("--soundtrack"), flag("--soundtrack-levels"), &game);
    registry::start(saves.join("Registry.reg"), files::INSTALL_FOLDER);
    let script = match value("--input").map(|f| std::fs::read_to_string(&f).map_err(|e| format!("{f}: {e}")).and_then(|t| input::parse_script(&t).map_err(|e| format!("{f}: {e}")))) {
        None => Vec::new(),
        Some(Ok(actions)) => actions,
        Some(Err(e)) => {
            eprintln!("gorky17: input script: {e}");
            std::process::exit(1);
        }
    };

    // --render-scale auto|off|RATIO|HEIGHTp, --upscale-filter bilinear|bicubic, --upscale-sharpness 0-1
    // (render_scale.rs): Direct3D's internal resolution and how the window upscales it.
    let render_policy = match value("--render-scale") {
        None => render_scale::Policy::Auto,
        Some(v) => render_scale::Policy::parse(&v).unwrap_or_else(|| {
            eprintln!("gorky17: --render-scale {v}: expected auto, off, a ratio below 1 or a height such as 1080p; using auto");
            render_scale::Policy::Auto
        }),
    };
    let bicubic = match value("--upscale-filter").as_deref() {
        None | Some("bicubic") => true,
        Some("bilinear") => false,
        Some(other) => {
            eprintln!("gorky17: --upscale-filter {other}: expected bilinear or bicubic; using bicubic");
            true
        }
    };
    let sharpness = value("--upscale-sharpness").and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(0.5);
    render_scale::set(render_policy, bicubic, sharpness);

    cpu::check_layout();
    match ffmpeg::check() {
        Ok(versions) => eprintln!("gorky17: video: {versions}"),
        Err(e) => {
            eprintln!("gorky17: fatal: {e}");
            std::process::exit(1);
        }
    }
    loader::reserve_memory();
    let image = loader::load(&exe);
    // Hooks: the same list the recompiler used (Source/Native/hooks.txt): address, kind, name.
    let hooks = include_str!("../../Native/hooks.txt")
        .lines()
        .map(|l| l.split('#').next().unwrap().trim())
        .filter(|l| !l.is_empty())
        .filter(|l| !l.contains(" width ")) // instruction patches, not functions
        .map(|l| {
            let mut parts = l.split_whitespace();
            let addr = u32::from_str_radix(parts.next().unwrap().trim_start_matches("0x"), 16).unwrap();
            (addr, parts.nth(1).unwrap_or("?").to_string())
        })
        .collect();
    cursor::TRACE.store(flag("--trace-cursor"), std::sync::atomic::Ordering::Relaxed);
    cursor::CHECK.store(flag("--check-cursor"), std::sync::atomic::Ordering::Relaxed);
    eprintln!("gorky17: loaded {exe} at {:#x}: entry {:#x}, {} Windows functions imported", image.base, image.entry, image.imports.len());
    let entry = image.entry;
    if flag("--metal") && flag("--software") {
        eprintln!("gorky17: warning: --metal and --software both given: the Software Renderer draws");
    }
    unsafe {
        STATE = Some(State {
            names: image.imports,
            trace: flag("--trace"),
            test_picture: flag("--test-picture"),
            direct3d: !flag("--software"),
            affine_textures: flag("--affine-textures"),
            tick_mouse: flag("--tick-mouse"),
            tick_camera: flag("--tick-camera"),
            tick_characters: flag("--tick-characters"),
            tick_brackets: flag("--tick-brackets"),
            tick_effects: flag("--tick-effects"),
            original_popup_slide: flag("--original-popup-slide"),
            enemy_pauses: if flag("--original-enemy-pauses") { 100 } else { value("--enemy-pauses").and_then(|v| v.parse().ok()).filter(|v: &u32| (1..=100).contains(v)).unwrap_or(33) },
            enemy_gap: if flag("--original-enemy-pauses") { 100 } else { value("--enemy-gap").and_then(|v| v.parse().ok()).filter(|v: &u32| *v <= 100).unwrap_or(0) },
            software_zoom: flag("--software-zoom"),
            frame_arrows: flag("--frame-arrows"),
            original_arrows: flag("--original-arrows"),
            frame_shake: flag("--frame-shake"),
            timer_flip: flag("--timer-flip"),
            paint_all: flag("--paint-all"),
            log_camera: flag("--log-camera"),
            trace_sprites: flag("--trace-sprites"),
            log_shadow: flag("--log-shadow"),
            log_meshes: flag("--log-meshes"),
            log_smooth: flag("--log-smooth"),
            video_master_volume: !flag("--original-video-volume"),
            smooth_models: !flag("--no-smooth-models") && !flag("--original-models"),
            smooth_objects: flag("--smooth-objects"),
            wireframe_characters: flag("--wireframe-characters"),
            smooth_shading: !flag("--no-smooth-shading"),
            smooth_loop: value("--smooth-method").as_deref() != Some("pn"),
            smooth_keep: value("--smooth-keep").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=8.0).contains(v)).unwrap_or(3.0),
            smooth_steps: value("--smooth-steps").and_then(|v| v.parse().ok()).filter(|v: &u32| (1..=3).contains(v)).unwrap_or(1),
            smooth_fill: value("--smooth-fill").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=1.0).contains(v)).unwrap_or(1.0),
            smooth_detail: value("--smooth-detail").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=100.0).contains(v)).unwrap_or(3.0),
            smooth_band_step: value("--smooth-band-step").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=90.0).contains(v)).unwrap_or(30.0),
            smooth_level: value("--smooth-level").and_then(|v| v.parse().ok()).filter(|v: &u32| (1..=8).contains(v)).unwrap_or(3),
            smooth_round: value("--smooth-round").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=0.33).contains(v)).unwrap_or(0.33),
            smooth_corner: value("--smooth-corner").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=3.0).contains(v)).unwrap_or(2.0),
            smooth_crease: value("--smooth-crease").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=180.0).contains(v)).unwrap_or(150.0),
            log_bridge: flag("--log-bridge"),
            log_slivers: flag("--log-slivers"),
            dump_textures: value("--dump-textures").map(std::path::PathBuf::from),
            original_picture_edges: flag("--original-picture-edges"),
            log_objects: value("--log-objects").and_then(|v| studies::parse_range(&v)),
            original_chests: flag("--original-chests"),
            original_span_patch: flag("--original-span-patch"),
            original_inventory: flag("--original-inventory"),
            original_console: flag("--original-console"),
            level: value("--level"),
            original_item_list_switch: flag("--original-item-list-switch"),
            original_hud: flag("--original-hud"),
            original_item_use: flag("--original-item-use"),
            original_blood: flag("--original-blood"),
            original_text_edges: flag("--original-text-edges"),
            original_depth_lock: flag("--original-depth-lock"),
            original_interface_lock: flag("--original-interface-lock"),
            shadow_texture: shadow_resolution::side(flag("--original-shadows"), value("--shadow-texture")),
            shadow_penumbra: shadow_penumbra::factor(flag("--original-shadows"), value("--shadow-penumbra")),
            dump_shadow_map: value("--dump-shadow-map").map(std::path::PathBuf::from),
            shadow_maps: !flag("--no-shadow-maps") && !flag("--original-shadows"),
            shadow_all_faces: flag("--shadow-all-faces"),
            game_shadow_fill: flag("--game-shadow-fill"),
            study_lock_fill: value("--study-lock-fill").and_then(|v| u16::from_str_radix(v.trim_start_matches("0x"), 16).ok()),
            study_lock_dump: value("--study-lock-dump").map(std::path::PathBuf::from),
            study_depth_fill: value("--study-depth-fill").and_then(|v| u16::from_str_radix(v.trim_start_matches("0x"), 16).ok()),
            profile_shadows: flag("--profile-shadows"),
            shadow_strength: value("--shadow-strength").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=2.0).contains(v)).unwrap_or(1.0),
            shadow_body: value("--shadow-body").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=1.0).contains(v)).unwrap_or(0.75),
            shadow_debug: value("--shadow-debug").and_then(|v| v.parse().ok()).unwrap_or(0),
            texture_scale: texture_upscale::scale(flag("--original-textures"), value("--texture-scale")),
            direct3d_scale: value("--metal-scale").and_then(|v| v.parse().ok()),
            msaa: value("--msaa").and_then(|v| v.parse().ok()).unwrap_or(4),
            filter: match value("--filter").as_deref() {
                Some("smooth") => direct3d::Filter::Smooth,
                Some("sharp") => direct3d::Filter::Sharp,
                _ => direct3d::Filter::MetalFx,
            },
            find_pixels: value("--find-pixels").and_then(|v| studies::parse(&v)),
            save_globals: value("--save-globals").and_then(|v| studies::parse_globals(&v)),
            dump_items: value("--dump-items").map(|v| studies::parse_frames(&v)).unwrap_or_default(),
            level_up: value("--level-up").map(|v| studies::parse_frames(&v)).unwrap_or_default(),
            panorama: value("--panorama").map(|v| studies::parse_frames(&v)).unwrap_or_default(),
            game_over: value("--game-over").map(|v| studies::parse_frames(&v)).unwrap_or_default(),
            victory: value("--victory").map(|v| studies::parse_frames(&v)).unwrap_or_default(),
            repair_items: value("--repair-items").map(|v| save_repair::parse(&v).unwrap_or_else(|| panic!("--repair-items: cannot read {v:?}"))),
            save_screens: value("--save-screens").map(std::path::PathBuf::from),
            screens_every: value("--screens-every").and_then(|v| v.parse().ok()).filter(|&n| n > 0).unwrap_or(500),
            screens_from: value("--screens-from").and_then(|v| v.parse().ok()).unwrap_or(0),
            quit_after_frames: value("--quit-after-frames").and_then(|v| v.parse().ok()),
            save_sound: value("--save-sound").map(std::path::PathBuf::from),
            skip_videos_after: value("--skip-videos-after").and_then(|v| v.parse::<f64>().ok()).filter(|s| *s >= 0.0).map(std::time::Duration::from_secs_f64),
            stop_at_winmain: flag("--stop-at-winmain"),
            hooks,
            k32: kernel32::Kernel32::new(),
            files: {
                let mut files = files::Files::new(game, saves);
                if flag("--skip-intro-videos") {
                    files.hidden = files::INTRO_VIDEOS.to_vec();
                }
                files
            },
            clock: clock::Clock::new(flag("--deterministic")),
            user32: user32::User32::with_script(script),
            ddraw: ddraw::DirectDraw::default(),
            ole32: ole32::Ole32::default(),
            amstream: amstream::AmStream::default(),
            miles: miles::Miles::default(),
            soundtrack,
        });
    }

    // The first thread: registers, data block, stack; then the entry point, as if called.
    let mut c: Cpu = unsafe { std::mem::zeroed() };
    loader::setup_thread(&mut c);
    push32(&mut c, PROGRAM_RETURNED);
    unsafe { dispatch(&mut c, entry) };
    eprintln!("gorky17: the entry point returned (eax = {:#x})", c.eax);
}

/// Every call to an address that isn't a recompiled function: Windows functions (placeholders),
/// Windows' own exception record, code the game copied into .data, or something unknown (fatal).
#[unsafe(no_mangle)]
pub extern "C-unwind" fn rt_dispatch_external(c: *mut Cpu, addr: u32) {
    let c = unsafe { &mut *c };
    if addr == RT_NESTED_HANDLER {
        unsafe { rt_nested_handler(c) };
        return;
    }
    if addr == PROGRAM_RETURNED {
        eprintln!("gorky17: the program returned from its entry point (eax = {:#x})", c.eax);
        std::process::exit(c.eax as i32);
    }
    // Copied code: the C may stop the program (rt_fatal) if the copy changed unexpectedly.
    // The Software Renderer calls its copied span code for every line it draws, so only the
    // first call of each address is traced.
    if unsafe { rt_copied_code(c, addr) } != 0 {
        if state().trace && COPIED_CODE_TRACED.with(|t| t.borrow_mut().insert(addr)) {
            eprintln!("call copied code {addr:#x} (hand-written C; first call, later ones not traced)");
        }
        return;
    }
    let index = addr.wrapping_sub(loader::IMPORT_BASE) as usize;
    let s = state();
    if addr < loader::IMPORT_BASE || index >= s.names.len() {
        // Code generated at run time (pixel converters): the C reads its parameters from the bytes.
        // Traced once per address and kind (a stack buffer may hold different converters).
        if state().trace {
            let mut text = [0u8; 400];
            let n = unsafe { rt_generated_code_describe(addr, text.as_mut_ptr(), text.len() as i32) };
            if n > 0 {
                let text = String::from_utf8_lossy(&text[..(n as usize).min(text.len() - 1)]).to_string();
                let line = format!("call generated code {addr:#x} ({text}; hand-written C; first call, later ones not traced)");
                if GENERATED_CODE_TRACED.with(|t| t.borrow_mut().insert(line.clone())) {
                    eprintln!("{line}");
                }
            }
        }
        if unsafe { rt_generated_code(c, addr) } != 0 {
            return;
        }
        fatal(c, addr, "call to an address that is neither game code nor a Windows function");
    }
    let name: &'static str = unsafe { &*(s.names[index].as_str() as *const str) };
    let from = rd32(c.esp);
    // Another game thread may run first, if its sleep is over (threads.rs).
    threads::switch_point();
    // Exceptions: our C may longjmp from here, over this function (nothing here needs cleanup).
    match name {
        "KERNEL32.DLL!RaiseException" => {
            trace_call(name, from, None);
            unsafe { rt_RaiseException(c) };
            return;
        }
        // ExitThread jumps back to the thread's start (threads.c), over this function.
        "KERNEL32.DLL!ExitThread" => {
            trace_call(name, from, None);
            threads::call(c, name);
            unreachable!();
        }
        "KERNEL32.DLL!RtlUnwind" => {
            trace_call(name, from, None);
            unsafe { rt_RtlUnwind(c) };
            return;
        }
        _ => {}
    }
    if !clock::call(c, name) && !fps_overlay::call(c, name) && !weaken::call(c, name) && !continue_game::call(c, name) && !threads::call(c, name) && !kernel32::call(c, name) && !registry::call(c, name) && !user32::call(c, name) && !ddraw::call(c, name) && !miles::call(c, name) && !ole32::call(c, name) && !amstream::call(c, name) {
        fatal(c, from, &format!("Windows function not implemented yet: {name}"));
    }
    trace_call(name, from, Some(c.eax));
}

fn trace_call(name: &str, from: u32, result: Option<u32>) {
    if state().trace {
        match result {
            Some(r) => eprintln!("call {name} from {from:#x} -> {r:#x}"),
            None => eprintln!("call {name} from {from:#x}"),
        }
    }
}

/// The frame's width beyond 640, for the instructions the hooks file's `width` lines name
/// (widescreen.rs).
#[unsafe(no_mangle)]
pub extern "C" fn rt_frame_extra() -> u32 {
    widescreen::frame_extra()
}

/// A function in Source/Native/hooks.txt (`entry`) has started.
#[unsafe(no_mangle)]
pub extern "C-unwind" fn rt_entered(_c: *mut Cpu, function: u32) {
    let s = state();
    let name = s.hooks.iter().find(|h| h.0 == function).map(|h| h.1.as_str()).unwrap_or("?");
    eprintln!("gorky17: entered {name} ({function:#010x})");
    if s.stop_at_winmain && name == "WinMain" {
        let (blocks, bytes) = s.k32.heap.in_use();
        eprintln!("gorky17: heap at WinMain: {blocks} blocks in use, {bytes} bytes, {} warnings", s.k32.heap.warnings);
        eprintln!("gorky17: stopping at WinMain (--stop-at-winmain)");
        std::process::exit(0);
    }
}

/// A function in Source/Native/hooks.txt (`replace`) has been called: 1 if our code did its
/// work instead, 0 to run the original.
#[unsafe(no_mangle)]
pub extern "C-unwind" fn rt_replaced(c: *mut Cpu, function: u32) -> i32 {
    let c = unsafe { &mut *c };
    let done = match function {
        // The game's own cursor drawn by our call (widescreen.rs, draw_over_panel): as is.
        0x0041_b920 if widescreen::calling_original(function) => false,
        0x0041_b920 => {
            if state().trace_sprites {
                studies::trace_sprite(c);
            }
            wide_menu::slot_picture(c) || portrait::bars(c) || cursor::draw_sprite_frame(c)
        }
        0x0041_0ef0 => {
            // The loading screen is 640 wide (widescreen.rs: the fade before it was wide).
            widescreen::before_loading(c);
            widescreen::after_draw();
            // The 3D fonts' fields, if not made yet, while the screen shows (text_edges.rs).
            text_edges::precache_fonts(c);
            loading::start()
        }
        0x0042_da80 => widescreen::location_frame_outside(c),
        0x0041_10a0 => {
            // A location has loaded: the panel hidden with Space comes back (hud_restore.rs).
            hud_restore::restore("location loaded");
            loading::stop()
        }
        // The use mode's original, called by item_reuse.rs itself (aim.rs has already looked).
        item_reuse::USE_ITEM_MODE_UPDATE if item_reuse::calling_original() => false,
        item_reuse::USE_ITEM_MODE_UPDATE => aim::update(c, function) || item_reuse::update(c),
        0x0045_2520 | 0x0045_2ac0 | 0x0045_2ec0 | 0x0045_0770 | 0x0045_36e0 | 0x0045_3ce0 => aim::update(c, function),
        0x004b_0f90 => widescreen::interface(c, widescreen::ITEM_LIST_UPDATE) || item_list::update(c),
        widescreen::PANEL_DRAW | widescreen::PANEL_UPDATE | widescreen::PANEL_PORTRAIT_AT_MOUSE => widescreen::interface(c, function),
        widescreen::STATS_POPUP_UPDATE | widescreen::WEAPON_SKILLS_UPDATE => popup_slide::update(c, function),
        widescreen::STATS_POPUP_DRAW => widescreen::level_up_draw(c),
        widescreen::GAME_OVER_START => widescreen::game_over_start(c),
        widescreen::DRAW_MENU_TEXT => widescreen::game_over_text(c),
        wide_menu::MENU_DRAW_ITEMS | wide_menu::MENU_DRAW_SHADOWS | wide_menu::MENU_DRAW_TITLE | wide_menu::MENU_DRAW_SOFTWARE => wide_menu::draw_wrapper(c, function),
        wide_menu::MAIN_MENU_UPDATE => console::start_level(c) || wide_menu::update(c),
        wide_menu::MENU_SHADOW_OFFSET => wide_menu::shadow_offset(c),
        wide_menu::BLIT_SURFACE_RECT => wide_menu::slot_picture(c),
        wide_menu::DRAW_SPRITE => wide_menu::draw_sprite(c),
        widescreen::SOUND_PLACE_VOLUME_PAN => widescreen::sound_centre(c),
        widescreen::CAMERA_EASE_TO_POINT | widescreen::CAMERA_EASE_BETWEEN => widescreen::camera_ease(c, function),
        widescreen::CAMERA_MOVE_TO_POINT | widescreen::CAMERA_MOVE_TO => widescreen::camera_move(c, function),
        0x0048_1280 | 0x0048_1360 | 0x0048_15a0 | 0x0048_1810 => widescreen::without_mmx(c, function),
        0x004b_12f0 => item_list::draw(c),
        0x0047_d6e0 => portrait::draw(c),
        direct3d::SPRITE_SHADOW_DRAW => direct3d::shadow_drawn(c),
        blood::PARTICLE_HIT_INIT => blood::init(c),
        blood::PARTICLES_UPDATE | blood::PARTICLES_DRAW => blood::tick_or_draw(c, function),
        facing_arrows::FACING_ARROWS_DRAW => facing_arrows::draw(c),
        selection_brackets::SELECTION_BRACKETS_DRAW => selection_brackets::draw(c),
        effects::SPRITE_DRAW_WORLD | effects::MODEL_TRANSFORM_MATRIX | effects::SET_MODEL_TRANSFORM => effects::draw_call(c, function),
        0x0045_c6b0 => item_tooltip::show(c),
        text_edges::DRAW_MENU_CHAR => text_edges::draw_char(c),
        text_edges::MENU_FONT_NEW => text_edges::font_new(c),
        0x0045_bef0 => widescreen::over_panel(c, |c| {
            quick_save::draw_toast(c);
            item_tooltip::draw(c)
        }),
        widescreen::BATTLE_SUMMARY_START => widescreen::battle_summary_start(c),
        widescreen::BATTLE_SUMMARY_UPDATE | widescreen::BATTLE_SUMMARY_DRAW => widescreen::battle_summary_place(c),
        widescreen::MESSAGE_DRAW => widescreen::message_draw(c),
        widescreen::SCREEN_RECT_DRAW => widescreen::game_over_picture(c),
        widescreen::DIALOGUE_DRAW | widescreen::DIALOGUE_BOX_DRAW => widescreen::dialogue_draw(c, function),
        widescreen::CURSOR_TEXT_DRAW => widescreen::draw_over_panel(c, function, 1),
        enemy_turn::ENEMY_TURN_MODE_UPDATE => enemy_turn::update(c),
        0x0048_1ce0 => party::refresh(c),
        0x0043_1ce0 => party::removed(c),
        0x0041_34e0 => continue_game::build_menu(c),
        0x0041_2f70 => quick_save::refresh_menu(c),
        0x0042_01d0 => {
            // The location's tick (zoom_step, the projection, actors): the base zoom first.
            widescreen::sync_zoom();
            quick_save::frame(c)
        }
        0x0040_5e10 => {
            // A battle or cutscene starting or ending shows the hidden panel (hud_restore.rs).
            hud_restore::frame();
            ui_mouse::draw_screen(c)
        }
        0x0043_0070 => widescreen::update_view(c),
        0x0042_0030 => widescreen::zoom_to(c),
        widescreen::SCREEN_TO_GROUND => widescreen::screen_to_ground(c),
        wide_menu::SET_VIEW_FRUSTUM => wide_menu::set_view_frustum(c),
        empty_locks::LOCK_RENDER_TARGET => empty_locks::lock(c),
        0x0040_bba0 => depth_calibration::measure(c),
        0x0041_9970 => shadow_penumbra::caster(c),
        0x0040_d150 => shadow_penumbra::upload(c),
        0x0044_d310 => {
            smooth_models::note_model(c);
            false
        }
        0x0044_6f20 | 0x0044_7460 => {
            studies::log_mesh(c, function);
            smooth_models::note_part(c);
            shadow_map::mesh_faces(c)
        }
        0x0041_a8c0 => shadow_map::skip_game_fill(c),
        0x0045_70c0 => chest_take::take(c),
        span_patch::PATCH_LIT_ZTEST_STIPPLE => span_patch::patch(c),
        0x0042_dd70 => inventory_close::close(c),
        console::CONSOLE_KEYS_UPDATE => console::keys_update(c),
        0x004b_2c30 => panel_hero::hero_changed(c),
        video_skip::PLAY_VIDEO_FILE => video_skip::play_video_file(c),
        video_skip::KEY_PRESSED => video_skip::key_pressed(c),
        0x0040_cc30 => shadow_resolution::create(c),
        0x0040_eed0 => soundtrack::load_music(c),
        _ => false,
    };
    done as i32
}

/// guest.h rt_fatal: something the original program would crash on, or a gap of ours.
#[unsafe(no_mangle)]
pub extern "C-unwind" fn rt_fatal(c: *mut Cpu, addr: u32, what: *const c_char) -> ! {
    let what = unsafe { CStr::from_ptr(what) }.to_string_lossy();
    fatal(unsafe { &*c }, addr, &what)
}

fn fatal(c: &Cpu, addr: u32, what: &str) -> ! {
    eprintln!("gorky17: fatal at {addr:#x}: {what}");
    eprintln!(
        "  eax={:08x} ecx={:08x} edx={:08x} ebx={:08x} esp={:08x} ebp={:08x} esi={:08x} edi={:08x}",
        c.eax, c.ecx, c.edx, c.ebx, c.esp, c.ebp, c.esi, c.edi
    );
    // The top of the stack: for a bad call, the first word is the caller's return address.
    let words: Vec<String> = (0..8).map(|i| format!("{:08x}", rd32(c.esp.wrapping_add(4 * i)))).collect();
    eprintln!("  stack: {}", words.join(" "));
    std::process::exit(2);
}
