//! Gorky 17 for macOS: the runtime around the recompiled game.
//!
//! Starts the native program the way Windows starts gorky17.exe (bridge::windows::memory), then runs it: the
//! recompiled C (game.o) calls the bridge for every Windows function (bridge::windows), which
//! hands it to the stand-ins (`platform::call`), and for hooks (hooks.rs). Exceptions are handled by our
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
//!   --original-item-badges  weapon pictures without their damage and level (item_badges.rs)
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
//!   --log-meshes       a study: every mesh part the game draws, whole, once per shape (testing/studies.rs)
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
//!                      not our smooth, symmetrical one (render/textures/arrow.rs)
//!   --original-text-edges  Metal: the 3D fonts' letters (turn texts, floating texts, menus)
//!                      magnified as the game's texture is, not with sharp edges (text_edges.rs)
//!   --soundtrack <folder>  where GOG's soundtrack release is looked for (default: Soundtrack
//!                      next to the game folder); its tracks play instead of the game's music,
//!                      at the game's loudness (soundtrack.rs)
//!   --soundtrack-levels  the soundtrack at its own (mastered, louder) levels
//!   --original-music   the game's own music even when a soundtrack is there
//!   --original-texts   the game's own texts with their typos, not texts.txt's corrections
//!                      (texts.rs)
//!   --original-status-label  no "frozen" in the label over a frozen character (the original
//!                      has no text for it; status_label.rs)
//!   --original-unit-info  a unit's info beside the mouse, as the original, not cards beside the
//!                      units, no attack preview while aiming and no targets' cards
//!                      during an attack (unit_cards.rs, attack_preview.rs, attack_cards.rs)
//!   --original-empty-attacks  a click while aiming attacks the tile even when the hit would
//!                      reach no enemy or obstacle (empty ground, only heroes; empty_attack.rs)
//!   --original-decoy   the Decoy as the original: a click on a tile it cannot be placed on
//!                      (a unit there, no floor) uses it up for nothing (empty_attack.rs); it
//!                      stands to the battle's end, an enemy with no free way to it loses the
//!                      pull, a lured Garcia attacks, no turn to face it (enemy_ai.rs)
//!   --original-shock-end  Metal: the electrified look stops at once when the state ends,
//!                      not fading out (shock_fade.rs)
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
//!   --log-exceptions   when a game exception continues after its catch, print the hooks and
//!                      game calls of ours it jumps over (Recompiler Design section 15); off by
//!                      default, as keeping track costs a little on every hook and game call
//!   --test-picture     show a test picture (color bars, gray ramp) when the window opens and
//!                      keep it for 15 s, to check the display (display.rs)
//! Default exe: Game/gorky17.exe. Its folder is the game folder (read-only, files.rs).
//!
//! Rules for this code (Recompiler Design section 15): a hook or Windows function that calls
//! game code holds nothing that needs cleanup across the call (no String/Vec/locks alive), as
//! an exception in the game may longjmp over it. The bridge owns every function the C calls,
//! the guest CPU and guest memory, so the runtime has no unsafe code of its own: only the
//! modules that talk to macOS frameworks and C libraries (marked in their folder's mod.rs) may
//! use it.

#![deny(unsafe_code)]

/// The game's fixes and improvements, by area.
mod game;
/// Which runtime code runs when a hooked game function starts.
mod hooks;
/// The Windows functions the game imports, answered on the Mac, and the Mac side under them.
mod platform;
/// Rendering: the game's 3D drawn by Metal, and what improves it.
mod render;
/// Studies of the running game, and test tools.
mod testing;


/// Everything the runtime keeps, used by the game thread only.
pub struct State {
    pub trace: bool,
    /// --test-picture: show display.rs's test picture when the window opens.
    pub test_picture: bool,
    /// The game draws through Direct3D, on Metal (render/renderer.rs): the default (`--metal`, accepted
    /// for clarity). `--software`: the dialog picks the game's own Software Renderer instead.
    pub direct3d: bool,
    /// --affine-textures: Direct3D's textures interpolated straight, as the original asked
    /// (render/renderer.rs); by default perspective-correct.
    pub affine_textures: bool,
    /// --tick-mouse: the UI drawn at the mouse position of the last tick, as the original
    /// (ui_mouse.rs; by default at the mouse as it is now).
    pub tick_mouse: bool,
    /// --tick-camera: the location's camera drawn where the last tick left it, as the original
    /// (camera.rs; by default blended between the last two ticks).
    pub tick_camera: bool,
    /// --whole-pixel-camera: the blended camera rounded to whole pixels (camera.rs; by default
    /// smooth between them on the Direct3D path, the world drawn moved by the fraction).
    pub whole_pixel_camera: bool,
    /// --fraction-at-draw: everything blended between ticks at the time the drawing starts, as
    /// the original (by default at the time of the display's refresh the frame waited for,
    /// `frame_at`: game/motion/frame_time.rs).
    pub fraction_at_draw: bool,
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
    /// `--turn-speed PERCENT`: characters turn round at that share of their speed in a battle
    /// (default 150; turn_speed.rs). 100 with `--original-enemy-pauses`.
    pub turn_speed: u32,
    /// `--enemy-gap PERCENT`: the pause after an attacking enemy, before the next one starts,
    /// cut to that share of its 80 ticks (default 0: none; enemy_turn.rs). 100 with
    /// `--original-enemy-pauses`.
    pub enemy_gap: u32,
    /// --original-enemy-ai: enemies plan as the original, often keeping out of the heroes' reach
    /// when they cannot attack (enemy_ai.rs; by default they close in and attack when they can).
    pub aggressive_enemies: bool,
    /// --original-enemy-moves: the enemies act one after the other, each waiting for the last
    /// one's animations, as the original (enemy_moves.rs; by default their walks play together
    /// when their ways do not cross, and the next enemy is planned while the last one moves).
    pub simultaneous_enemies: bool,
    /// --original-immunity-messages: an enemy kind's immunity is named ("Osłona przed …") only
    /// the first time it holds, as the original (immunity_messages.rs; by default every time).
    pub immunity_messages: bool,
    /// --original-death-wait: the enemies' turn waits for a unit that died there to fade out
    /// completely, as the original (death_wait.rs; by default until its death animation ends).
    pub original_death_wait: bool,
    /// --original-stun-turns: the player's freezing and tranquilizing weapons stun an enemy for
    /// two turns, as the original (stun_turns.rs; by default one).
    pub short_stuns: bool,
    /// --original-gas-antidote: the combat gas antidote does nothing, as the original
    /// (gas_antidote.rs; by default it cures poison).
    pub gas_antidote: bool,
    /// --original-stun-guns: the museum observatory's chest holds its Stun Gun whatever the
    /// party has, as the original (stun_guns.rs; by default darts for a party with one).
    pub stun_guns: bool,
    /// --original-double-hits: Garcia's Short Attack and the Squeaker's attack deal their damage
    /// at the first of their animation's two strikes, as the original (double_hit.rs; by default
    /// half at each).
    pub double_hits: bool,
    /// --original-fire-combo: enemies plan as the original, a flammable hero counting as any
    /// other (fire_combo.rs; by default an attack that sets a flammable target on fire goes for
    /// the flammable heroes first).
    pub fire_combo: bool,
    /// --original-weapon-levels: a hero's weapon levels stop at 10, as the original
    /// (weapon_levels.rs; by default they go on to 20, each past 10 adding 1 damage).
    pub weapon_levels: bool,
    /// `--enemy-health SCALE`: every enemy but a boss starts its battle with its health and
    /// maximum times SCALE (0.1-10, default 1.3; enemy_health.rs); `--boss-health SCALE` the
    /// same for the bosses (default 1.0). `--original-enemy-health` keeps both at 1.0.
    pub enemy_health: f32,
    pub boss_health: f32,
    /// The museum terminal the party protects starts its battle with 150 health instead of 75
    /// (enemy_health.rs); `--original-enemy-health` keeps its 75.
    pub terminal_health: bool,
    /// `--enemy-damage FILE`: enemy attacks deal the damage of that balance table instead of the
    /// built-in one (enemy_damage.rs, `enemy_damage.txt`); `--original-enemy-damage` keeps every
    /// attack template's own damage.
    pub enemy_damage: game::battle::enemy_damage::Table,
    /// --software-zoom: the location's zoom stretched on the CPU at 640×480, as the original
    /// does without stretching blits (zoom.rs; by default on the GPU, Direct3D path only).
    pub software_zoom: bool,
    /// --paint-all: every pixel the game writes is painted into the twin again, even when the
    /// twin already shows its colour (render/renderer.rs, `Target::painted`).
    pub paint_all: bool,
    /// --timer-flip: `Flip` waits for a 60 Hz timer instead of the
    /// display's own refreshes (vsync.rs).
    pub timer_flip: bool,
    /// --frame-arrows: the arrows around a hero being turned pulse once per drawn frame, as the
    /// original (facing_arrows.rs; by default once per tick, blended between ticks).
    pub frame_arrows: bool,
    /// --original-arrows: the facing arrows drawn with the game's own texture (facing_arrows.rs;
    /// by default our smooth, symmetrical one, render/textures/arrow.rs).
    pub original_arrows: bool,
    /// --frame-shake: the screen shake counts down and jitters once per drawn frame, as the
    /// original (screen_shake.rs; by default once per tick, blended between ticks).
    pub frame_shake: bool,
    /// --log-camera: a study, a line per drawing with the camera and the tick (camera.rs).
    pub log_camera: bool,
    /// --trace-sprites: a study (testing/studies.rs, `trace_sprite`).
    pub trace_sprites: bool,
    /// --log-shadow: a study, a line per Direct3D draw with its vertices' ranges, and the
    /// shadow object's light and the projection constants per frame (testing/studies.rs).
    pub log_shadow: bool,
    /// --log-meshes: a study, every mesh part the game draws, whole, once per shape (testing/studies.rs).
    pub log_meshes: bool,
    /// --log-smooth: counts of the smooth models' parts and triangles (render/models/mod.rs).
    pub log_smooth: bool,
    /// The characters' 3D models drawn as curved surfaces, sharp edges rounded off (render/models/mod.rs;
    /// the default; off with --no-smooth-models or --original-models).
    pub smooth_models: bool,
    /// The videos' sound at the game's effects volume (`mvolume`; amstream.rs); off with
    /// --original-video-volume (the original played it at full level).
    pub video_master_volume: bool,
    /// --smooth-objects: every object smoothed, not only the characters.
    pub smooth_objects: bool,
    /// --wireframe-characters: the characters drawn as lines (render/models/mod.rs `wireframe_draw`).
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
    /// faces and blended across rounded edges (render/models/mod.rs `Shade`; the default; off with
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
    /// (render/renderer.rs; `RUNTIME.md`, "The window's own command queue").
    pub log_bridge: bool,
    /// --log-slivers: a study (render/renderer.rs): every Direct3D draw less than 2 pixels wide or tall.
    pub log_slivers: bool,
    /// --dump-textures FOLDER: a study (texture_study.rs): the Direct3D textures as drawn, and
    /// upscaled by MetalFX next to nearest and bilinear.
    pub dump_textures: Option<std::path::PathBuf>,
    /// --original-picture-edges: Direct3D geometry ending inside the picture's edge pixels is drawn
    /// as given (render/renderer.rs, `snap_to_picture_edge`).
    pub original_picture_edges: bool,
    /// --log-objects FIRST-LAST: a study, the objects' changed fields per drawing (testing/studies.rs).
    pub log_objects: Option<(u64, u64)>,
    /// --original-chests: ammo taken from a chest is lost when the hero has no stack of it, as in
    /// the original (chest_take.rs).
    pub original_chests: bool,
    /// --original-span-patch: the Software Renderer's call (`software::SPAN_PATCH_SLIP`) applies
    /// the wrong patcher to a copied span routine, as in the original; the copy check then stops
    /// the program (span_patch.rs).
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
    /// --original-item-list-entries: the item list shows ammo and armour also outside a give, as
    /// in the original (item_list.rs).
    pub original_item_list_entries: bool,
    /// --original-item-order: the item list and the inventory screen's bag keep the game's order
    /// (item_order.rs).
    pub original_item_order: bool,
    /// --original-hud: the panel hidden with Space stays hidden through battles, cutscenes and
    /// location changes, as in the original (hud_restore.rs).
    pub original_hud: bool,
    /// --original-item-use: out of battle the use mode (a bandage on a hero) ends after one
    /// use, as in the original, instead of picking the next item of the same kind (item_reuse.rs).
    pub original_item_use: bool,
    /// --original-push-button: out of battle the panel's push button stays shut, as in the
    /// original, instead of healing the party (walk_heal.rs).
    pub original_push_button: bool,
    /// --original-blood: a hit's blood as the original's few large drops, not blood.rs's spray.
    pub original_blood: bool,
    /// --original-depth-lock: a Z-buffer Lock after the GPU drew depths reads them back (a
    /// shrink, the CPU waits for the GPU), as does a colour Lock; not painting every depth at
    /// the Unlock instead (the game writes all of them, render/renderer.rs `lock`).
    pub original_depth_lock: bool,
    /// --original-interface-lock: the location's interface pass after the 3D reads the GPU's
    /// picture back (a shrink, the CPU waits) before the game draws over it, instead of the game
    /// writing into the background it drew before and the written pixels going over the twin
    /// (render/renderer.rs `lock`, overlay).
    pub original_interface_lock: bool,
    /// --original-text-edges: the 3D fonts' letters with the game's own alpha, magnified as it is,
    /// not with sharp edges (text_edges.rs).
    pub original_text_edges: bool,
    /// --original-status-label: no "frozen" in the label over a frozen character, as in the
    /// original (status_label.rs).
    pub original_status_label: bool,
    /// --original-unit-info: a unit's info beside the mouse as in the original, no cards beside
    /// the units and no attack preview while aiming (unit_cards.rs, attack_preview.rs).
    pub original_unit_info: bool,
    /// --original-empty-attacks: a click while aiming attacks the tile even when the hit would
    /// reach no enemy or obstacle, as in the original (empty_attack.rs).
    pub original_empty_attacks: bool,
    /// --original-decoy: the Decoy as the original: a click on a tile it cannot be placed on uses
    /// it up for nothing (empty_attack.rs); it stands to the battle's end, luring each enemy until
    /// it walks beside it, an enemy with no free way to it counts every square alike (the pull is
    /// lost), a lured Garcia scores attacks, and a lured plan ends facing its last step, not the
    /// Decoy (enemy_ai.rs).
    pub original_decoy: bool,
    /// --original-shock-end: the electrified look stops at once when the state ends, as in the
    /// original, instead of fading out (shock_fade.rs).
    pub original_shock_end: bool,
    /// --shadow-texture <side>: the shadow texture's side, 256 (the game's, also
    /// --original-shadows), 512 (the default; render/shadows/resolution.rs) or 1024.
    pub shadow_texture: u32,
    /// The shadows' soft edge: the blur radius at a shadow's tip as a share of its length (render/shadows/penumbra.rs; 0 = off).
    pub shadow_penumbra: f32,
    /// Shadows from shadow maps instead of the game's (render/shadows/map.rs; the default, Direct3D path
    /// only): `--no-shadow-maps` keeps the game's with their soft edge,
    /// `--original-shadows` the game's as they were.
    pub shadow_maps: bool,
    /// `--shadow-all-faces`: every caster face into the shadow map, not only those turned from
    /// the light (render/shadows/map.rs, `away_from_light_into`; for comparing).
    pub shadow_all_faces: bool,
    /// `--game-shadow-fill`: the game's shadow buffer is filled even with shadow maps, as the
    /// original (render/shadows/map.rs, `skip_game_fill`; nothing reads it then).
    pub game_shadow_fill: bool,
    /// `--study-lock-fill HEX`: at each Lock that reads the GPU's picture back, guest memory is
    /// then filled with this RGB 565 colour instead, and the Unlock logs what the game wrote
    /// (render/renderer.rs, `study`; `StudyLockReads.sh`). For finding out whether the game reads the
    /// pixels it draws over; the picture is wrong meanwhile.
    pub study_lock_fill: Option<u16>,
    /// `--study-lock-dump DIR`: with `--study-lock-fill`, every 100th frame's studied Unlocks also
    /// save the picture the game left (raw 16-bit, little-endian, `cols` × 480) into DIR.
    pub study_lock_dump: Option<std::path::PathBuf>,
    /// `--study-depth-fill HEX`: at each Lock of the Z-buffer, guest memory is filled with this
    /// value, and the Unlock logs what the game wrote (render/renderer.rs, `study`): does the game write
    /// every depth each frame? The 3D picture is wrong meanwhile.
    pub study_depth_fill: Option<u16>,
    /// `--profile-shadows`: the shadow maps' stages timed, averages per frame every 600 frames
    /// (render/shadows/map.rs, `Profile`); the GPU work of the map and facing passes waited for.
    pub profile_shadows: bool,
    /// `--shadow-strength F`: the shadows' darkness times F (default 1: 0.45; render/shadows/map.rs).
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
    /// `--dump-shadow-map DIR`: every 100th shadow map saved as a picture (render/shadows/map.rs).
    pub dump_shadow_map: Option<std::path::PathBuf>,
    /// --texture-scale <1|2|4>: the Direct3D textures upscaled by MetalFX that many times
    /// (default 4; 1, also --original-textures: as the game's; render/textures/upscale.rs).
    pub texture_scale: u32,
    /// --metal-scale <1-8>: a fixed resolution for Direct3D's drawing on Metal, 640×480 times it
    /// (fractions allowed), instead of the window's (render/renderer.rs).
    pub direct3d_scale: Option<f32>,
    /// --msaa <1|2|4|8>: multisampling of Direct3D's drawing (default 4; 1 = off).
    pub msaa: u32,
    /// --filter metalfx|sharp|smooth: how the game's own 2D picture is scaled on the Direct3D
    /// path (render/renderer.rs); default MetalFX (sharp bilinear where MetalFX can't).
    pub filter: render::renderer::Filter,
    /// --find-pixels X,Y,LENGTH@FRAME: a study (testing/studies.rs).
    pub find_pixels: Option<(u32, u32, u32, u32)>,
    /// --save-globals FIRST-LAST:FOLDER: a study (testing/studies.rs).
    pub save_globals: Option<(u32, u32, std::path::PathBuf)>,
    /// --dump-items FRAME[,FRAME...]: the game's item objects listed at those frames (testing/studies.rs).
    pub dump_items: Vec<u32>,
    /// --level-up FRAME[,FRAME...]: the active hero gains a level at those frames (testing/studies.rs).
    pub level_up: Vec<u32>,
    /// --panorama FRAME[,FRAME...]: the cutscene letterbox turned on at those frames (testing/studies.rs).
    pub panorama: Vec<u32>,
    /// --game-over FRAME[,FRAME...]: the game over screen started at those frames (testing/studies.rs).
    pub game_over: Vec<u32>,
    /// --victory FRAME[,FRAME...]: a battle won (the victory, then the summary) at those frames (testing/studies.rs).
    pub victory: Vec<u32>,
    /// --repair-items "FRAME;ACTION;...": the items repaired at that frame (save_repair.rs).
    pub repair_items: Option<(u32, Vec<testing::save_repair::Action>)>,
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
    pub k32: platform::kernel32::Kernel32,
    pub files: platform::files::Files,
    pub clock: platform::clock::Clock,
    /// The display's refresh the last `Flip` waited for, as time since the start (the clock's
    /// zero); None in deterministic runs (ddraw.rs; game/motion/frame_time.rs).
    pub frame_at: Option<std::time::Duration>,
    pub user32: platform::user32::User32,
    pub ddraw: platform::ddraw::DirectDraw,
    pub ole32: platform::ole32::Ole32,
    pub amstream: platform::amstream::AmStream,
    pub miles: platform::miles::Miles,
    /// GOG's soundtrack instead of the game's music (soundtrack.rs; --soundtrack, --original-music).
    pub soundtrack: game::menus::soundtrack::Soundtrack,
    /// The port's own texts in the release's language, and its corrections of the game's
    /// (texts.rs; --original-texts: the game's texts as they are, typos included).
    pub texts: game::texts::Texts,
}

/// Whether --save-screens saves the n-th picture (`State::screens_every`, `screens_from`).
pub fn save_now(every: u32, from: u32, n: u32) -> bool {
    n >= from && n % every == 0
}

// Unsafe: the runtime's state is one global, set once at startup before the game runs; game
// threads and Windows calls reach it from the threads the game started (the original game kept
// the same data in its own globals without locks).
#[allow(unsafe_code)]
static mut STATE: Option<State> = None;

#[allow(unsafe_code)] // see STATE
pub fn state() -> &'static mut State {
    unsafe { (*(&raw mut STATE)).as_mut().expect("runtime not started") }
}

/// A health scale from the command line (`--enemy-health`, `--boss-health`): 0.1-10, else the default.
fn health_scale(given: Option<String>, default: f32) -> f32 {
    given.and_then(|v| v.parse().ok()).filter(|v: &f32| (0.1..=10.0).contains(v)).unwrap_or(default)
}

/// Sets the runtime's state, once, before the game's first thread starts.
#[allow(unsafe_code)] // see STATE
fn set_state(state: State) {
    unsafe { STATE = Some(state) };
}

fn main() {
    // The main thread belongs to the window system; the game gets its own (window.rs).
    if std::env::args().any(|a| a == "--fullscreen") {
        platform::mac::window::START_FULLSCREEN.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--windowed") {
        platform::mac::window::START_WINDOWED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--background") {
        platform::mac::window::BACKGROUND.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // The surfaces' width (widescreen.rs), before the game makes them: --widescreen WIDTH forces
    // one (in a window too); otherwise the widest display's shape, for full screen
    // (--no-widescreen, and runs in the background: 640, the original).
    let number_after = |flag: &str| std::env::args().skip_while(|a| a != flag).nth(1).and_then(|v| v.parse::<u32>().ok());
    if let Some(w) = number_after("--widescreen") {
        game::widescreen::set_width(w, true);
    } else if let Some(w) = number_after("--widescreen-surfaces") {
        // As in a window on a wide display: wide surfaces, 640 frames (tests).
        game::widescreen::set_width(w, false);
    } else if !platform::mac::window::background() && !std::env::args().any(|a| a == "--no-widescreen") {
        game::widescreen::set_width(platform::mac::window::widest_display(), false);
    }
    if std::env::args().any(|a| a == "--original-mouse-bounds") {
        game::widescreen::ORIGINAL_MOUSE_BOUNDS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-tooltip-edge") {
        game::items::item_tooltip::ORIGINAL_TOOLTIP_EDGE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-item-badges") {
        game::items::item_badges::ORIGINAL_ITEM_BADGES.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-loading-spinner") {
        game::widescreen::ORIGINAL_LOADING_SPINNER.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-sound-centre") {
        game::widescreen::ORIGINAL_SOUND_CENTRE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-locks") {
        render::empty_locks::ORIGINAL_LOCKS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-border") {
        render::empty_locks::ORIGINAL_BORDER.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-menu") {
        game::widescreen::wide_menu::ORIGINAL_MENU.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-camera-centre") {
        game::widescreen::ORIGINAL_CAMERA_CENTRE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-battle-summary") {
        game::widescreen::ORIGINAL_BATTLE_SUMMARY.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-tile-picking") {
        game::widescreen::ORIGINAL_TILE_PICKING.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-victory-text") {
        game::widescreen::ORIGINAL_VICTORY_TEXT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-dialogue-box") {
        game::widescreen::ORIGINAL_DIALOGUE_BOX.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-level-up") {
        game::widescreen::ORIGINAL_LEVEL_UP.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(name) = std::env::args().skip_while(|a| a != "--video-filter").nth(1) {
        if !platform::mac::display::set_video_filter(&name) {
            eprintln!("gorky17: --video-filter: metalfx, metalfx-direct or bilinear, not {name:?}");
            std::process::exit(2);
        }
    }
    if let Some(k) = number_after("--video-prescale") {
        platform::mac::display::VIDEO_PRESCALE.store(k.clamp(1, 4), std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(f) = std::env::args().skip_while(|a| a != "--video-nlmeans").nth(1) {
        let Some(f) = f.parse::<f32>().ok().filter(|f| *f >= 0.0) else {
            eprintln!("gorky17: --video-nlmeans: a strength (0 = off), not {f:?}");
            std::process::exit(2);
        };
        platform::mac::display::VIDEO_NLMEANS.store(f.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--log-video-waits") {
        crate::platform::mac::ffmpeg::LOG_WAITS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(r) = number_after("--video-lookahead") {
        platform::mac::display::VIDEO_LOOKAHEAD.store(r.min(6), std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(d) = number_after("--video-deblock") {
        platform::mac::display::VIDEO_DEBLOCK.store(d.min(32), std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(g) = number_after("--video-grain") {
        platform::mac::display::VIDEO_GRAIN.store(g.min(32), std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-video-lines") {
        platform::mac::display::ORIGINAL_VIDEO_LINES.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // A study that needs no game: --dump-video FILE OUT [--processed | --chroma] (testing/studies.rs), after the
    // video layer's options above.
    if let Some(i) = std::env::args().position(|a| a == "--dump-video") {
        let a: Vec<String> = std::env::args().skip(i + 1).take(2).collect();
        let [file, out] = a.as_slice() else {
            eprintln!("gorky17: --dump-video FILE OUT");
            std::process::exit(2);
        };
        let flag = |f: &str| std::env::args().any(|a| a == f);
        match testing::studies::dump_video(file, out, flag("--processed"), flag("--chroma")) {
            Ok(text) => eprintln!("gorky17: dump-video: {file}: {text}"),
            Err(e) => {
                eprintln!("gorky17: dump-video: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if std::env::args().any(|a| a == "--original-video-skip") {
        game::menus::video_skip::ORIGINAL_VIDEO_SKIP.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--original-turn-text") {
        game::widescreen::ORIGINAL_TURN_TEXT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--centred-hud") {
        game::widescreen::CENTRED_HUD.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--keep-background-rate") {
        platform::mac::vsync::NO_BACKGROUND_SLOWDOWN.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--fps") {
        testing::fps_overlay::set_enabled(true);
    }
    if std::env::args().any(|a| a == "--log-pacing") {
        testing::pacing::set_enabled(true);
    }
    if std::env::args().any(|a| a == "--low-power") {
        platform::mac::vsync::FORCE_LOW_POWER.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::args().any(|a| a == "--free-cursor") {
        platform::mac::trap::DISABLED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let software_cursor = std::env::args().any(|a| ["--deterministic", "--background", "--software-cursor"].contains(&a.as_str()));
    let hardware_cursor = std::env::args().any(|a| a == "--hardware-cursor") || !software_cursor;
    platform::mac::cursor::HARDWARE.store(hardware_cursor, std::sync::atomic::Ordering::Relaxed);
    platform::mac::window::run(game)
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
        ["--saves", "--level", "--enemy-pauses", "--enemy-gap", "--turn-speed", "--enemy-damage", "--enemy-health", "--boss-health", "--video-filter", "--video-deblock", "--video-grain", "--video-lookahead", "--video-nlmeans", "--video-prescale", "--widescreen", "--widescreen-surfaces", "--metal-scale", "--msaa", "--filter", "--render-scale", "--upscale-filter", "--upscale-sharpness", "--find-pixels", "--dump-textures", "--save-globals", "--log-objects", "--dump-items", "--level-up", "--panorama", "--game-over", "--victory", "--repair-items", "--save-screens", "--screens-every", "--screens-from", "--save-sound", "--quit-after", "--quit-after-frames", "--input", "--skip-videos-after", "--shadow-texture", "--shadow-penumbra", "--dump-shadow-map", "--shadow-debug", "--shadow-strength", "--shadow-body", "--smooth-level", "--smooth-band-step", "--smooth-detail", "--smooth-fill", "--smooth-crease", "--smooth-method", "--smooth-steps", "--smooth-keep", "--smooth-round", "--smooth-corner", "--texture-scale", "--study-lock-fill", "--study-lock-dump", "--study-depth-fill"].iter().filter_map(|f| args.iter().position(|a| a == f).map(|i| i + 1)).collect();
    let exe = args
        .iter()
        .enumerate()
        .find(|(i, a)| !a.starts_with("--") && !option_values.contains(i))
        .map(|(_, a)| a)
        .cloned()
        .unwrap_or_else(|| "Game/gorky17.exe".to_string());
    let game = std::fs::canonicalize(&exe).ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default();
    let saves = saves_arg.map(std::path::PathBuf::from).unwrap_or_else(|| game.join("../Saves"));
    let soundtrack = game::menus::soundtrack::Soundtrack::new(flag("--original-music"), value("--soundtrack"), flag("--soundtrack-levels"), &game);
    let texts = game::texts::Texts::new(&game, flag("--original-texts"));
    platform::registry::start(saves.join("Registry.reg"), platform::files::INSTALL_FOLDER);
    let script = match value("--input").map(|f| std::fs::read_to_string(&f).map_err(|e| format!("{f}: {e}")).and_then(|t| platform::input::parse_script(&t).map_err(|e| format!("{f}: {e}")))) {
        None => Vec::new(),
        Some(Ok(actions)) => actions,
        Some(Err(e)) => {
            eprintln!("gorky17: input script: {e}");
            std::process::exit(1);
        }
    };

    // --render-scale auto|off|RATIO|HEIGHTp, --upscale-filter bilinear|bicubic, --upscale-sharpness 0-1
    // (render/scale.rs): Direct3D's internal resolution and how the window upscales it.
    let render_policy = match value("--render-scale") {
        None => render::scale::Policy::Auto,
        Some(v) => render::scale::Policy::parse(&v).unwrap_or_else(|| {
            eprintln!("gorky17: --render-scale {v}: expected auto, off, a ratio below 1 or a height such as 1080p; using auto");
            render::scale::Policy::Auto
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
    render::scale::set(render_policy, bicubic, sharpness);

    match platform::mac::ffmpeg::check() {
        Ok(versions) => eprintln!("gorky17: video: {versions}"),
        Err(e) => {
            eprintln!("gorky17: fatal: {e}");
            std::process::exit(1);
        }
    }
    bridge::windows::install(bridge::windows::Handlers {
        call: platform::call,
        before: platform::threads::switch_point,
        frame_extra: game::widescreen::frame_extra,
        trace: || state().trace,
    });
    bridge::windows::memory::reserve();
    let image = bridge::windows::memory::load(&exe);
    hooks::install();
    bridge::log_continuations(flag("--log-exceptions"));
    platform::mac::cursor::TRACE.store(flag("--trace-cursor"), std::sync::atomic::Ordering::Relaxed);
    platform::mac::cursor::CHECK.store(flag("--check-cursor"), std::sync::atomic::Ordering::Relaxed);
    eprintln!("gorky17: loaded {exe} at {:#x}: entry {:#x}, {} Windows functions imported", image.base, image.entry, image.imports.len());
    let entry = image.entry;
    if flag("--metal") && flag("--software") {
        eprintln!("gorky17: warning: --metal and --software both given: the Software Renderer draws");
    }
    set_state(State {
        trace: flag("--trace"),
        test_picture: flag("--test-picture"),
        direct3d: !flag("--software"),
        affine_textures: flag("--affine-textures"),
        tick_mouse: flag("--tick-mouse"),
        tick_camera: flag("--tick-camera"),
        whole_pixel_camera: flag("--whole-pixel-camera"),
        fraction_at_draw: flag("--fraction-at-draw"),
        tick_characters: flag("--tick-characters"),
        tick_brackets: flag("--tick-brackets"),
        tick_effects: flag("--tick-effects"),
        original_popup_slide: flag("--original-popup-slide"),
        enemy_pauses: if flag("--original-enemy-pauses") { 100 } else { value("--enemy-pauses").and_then(|v| v.parse().ok()).filter(|v: &u32| (1..=100).contains(v)).unwrap_or(33) },
        turn_speed: if flag("--original-enemy-pauses") { 100 } else { value("--turn-speed").and_then(|v| v.parse().ok()).filter(|v: &u32| (100..=400).contains(v)).unwrap_or(150) },
        enemy_gap: if flag("--original-enemy-pauses") { 100 } else { value("--enemy-gap").and_then(|v| v.parse().ok()).filter(|v: &u32| *v <= 100).unwrap_or(0) },
        aggressive_enemies: !flag("--original-enemy-ai"),
        short_stuns: !flag("--original-stun-turns"),
        gas_antidote: !flag("--original-gas-antidote"),
        stun_guns: !flag("--original-stun-guns"),
        double_hits: !flag("--original-double-hits"),
        fire_combo: !flag("--original-fire-combo"),
        weapon_levels: !flag("--original-weapon-levels"),
        original_death_wait: flag("--original-death-wait"),
        simultaneous_enemies: !flag("--original-enemy-moves"),
        immunity_messages: !flag("--original-immunity-messages"),
        enemy_health: if flag("--original-enemy-health") { 1.0 } else { health_scale(value("--enemy-health"), 1.3) },
        boss_health: if flag("--original-enemy-health") { 1.0 } else { health_scale(value("--boss-health"), 1.0) },
        terminal_health: !flag("--original-enemy-health"),
        enemy_damage: game::battle::enemy_damage::Table::new(flag("--original-enemy-damage"), value("--enemy-damage")),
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
        log_objects: value("--log-objects").and_then(|v| testing::studies::parse_range(&v)),
        original_chests: flag("--original-chests"),
        original_span_patch: flag("--original-span-patch"),
        original_inventory: flag("--original-inventory"),
        original_console: flag("--original-console"),
        level: value("--level"),
        original_item_list_switch: flag("--original-item-list-switch"),
        original_item_list_entries: flag("--original-item-list-entries"),
        original_item_order: flag("--original-item-order"),
        original_hud: flag("--original-hud"),
        original_item_use: flag("--original-item-use"),
        original_push_button: flag("--original-push-button"),
        original_blood: flag("--original-blood"),
        original_text_edges: flag("--original-text-edges"),
        original_status_label: flag("--original-status-label"),
        original_unit_info: flag("--original-unit-info"),
        original_empty_attacks: flag("--original-empty-attacks"),
        original_decoy: flag("--original-decoy"),
        original_shock_end: flag("--original-shock-end"),
        original_depth_lock: flag("--original-depth-lock"),
        original_interface_lock: flag("--original-interface-lock"),
        shadow_texture: render::shadows::resolution::side(flag("--original-shadows"), value("--shadow-texture")),
        shadow_penumbra: render::shadows::penumbra::factor(flag("--original-shadows"), value("--shadow-penumbra")),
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
        texture_scale: render::textures::upscale::scale(flag("--original-textures"), value("--texture-scale")),
        direct3d_scale: value("--metal-scale").and_then(|v| v.parse().ok()),
        msaa: value("--msaa").and_then(|v| v.parse().ok()).unwrap_or(4),
        filter: match value("--filter").as_deref() {
            Some("smooth") => render::renderer::Filter::Smooth,
            Some("sharp") => render::renderer::Filter::Sharp,
            _ => render::renderer::Filter::MetalFx,
        },
        find_pixels: value("--find-pixels").and_then(|v| testing::studies::parse(&v)),
        save_globals: value("--save-globals").and_then(|v| testing::studies::parse_globals(&v)),
        dump_items: value("--dump-items").map(|v| testing::studies::parse_frames(&v)).unwrap_or_default(),
        level_up: value("--level-up").map(|v| testing::studies::parse_frames(&v)).unwrap_or_default(),
        panorama: value("--panorama").map(|v| testing::studies::parse_frames(&v)).unwrap_or_default(),
        game_over: value("--game-over").map(|v| testing::studies::parse_frames(&v)).unwrap_or_default(),
        victory: value("--victory").map(|v| testing::studies::parse_frames(&v)).unwrap_or_default(),
        repair_items: value("--repair-items").map(|v| testing::save_repair::parse(&v).unwrap_or_else(|| panic!("--repair-items: cannot read {v:?}"))),
        save_screens: value("--save-screens").map(std::path::PathBuf::from),
        screens_every: value("--screens-every").and_then(|v| v.parse().ok()).filter(|&n| n > 0).unwrap_or(500),
        screens_from: value("--screens-from").and_then(|v| v.parse().ok()).unwrap_or(0),
        quit_after_frames: value("--quit-after-frames").and_then(|v| v.parse().ok()),
        save_sound: value("--save-sound").map(std::path::PathBuf::from),
        skip_videos_after: value("--skip-videos-after").and_then(|v| v.parse::<f64>().ok()).filter(|s| *s >= 0.0).map(std::time::Duration::from_secs_f64),
        stop_at_winmain: flag("--stop-at-winmain"),
        k32: platform::kernel32::Kernel32::new(),
        files: {
            let mut files = platform::files::Files::new(game, saves);
            if flag("--skip-intro-videos") {
                files.hidden = platform::files::INTRO_VIDEOS.to_vec();
            }
            files
        },
        clock: platform::clock::Clock::new(flag("--deterministic")),
        frame_at: None,
        user32: platform::user32::User32::with_script(script),
        ddraw: platform::ddraw::DirectDraw::default(),
        ole32: platform::ole32::Ole32::default(),
        amstream: platform::amstream::AmStream::default(),
        miles: platform::miles::Miles::default(),
        soundtrack,
        texts,
    });

    // The first thread: data block and stack; then the entry point, as if called.
    let result = bridge::windows::run_program(entry, bridge::windows::memory::MAIN_THREAD);
    eprintln!("gorky17: the entry point returned (eax = {result:#x})");
}
