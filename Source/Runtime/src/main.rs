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
//! Usage: gorky17 [switches] [path/to/gorky17.exe]
//! Every setting (defined in Source/Settings, which also says which file is read) is a switch
//! too, and the command line wins over the settings file: --name turns it on, --no-name off (an
//! improvement's way back to the original game), --name VALUE gives a value. The other switches,
//! for running, tests, studies and comparing with the original (their defaults are the code's):
//!   --metal-scale <n>  Direct3D drawn at a fixed 640×480 times n (1-8), not at the window's size
//!   --on-battery       the picture drawn as on battery (battery-msaa), whatever the power source
//!   --smooth-steps <n>  Loop subdivision's steps for smooth models, 1-3 (default 2)
//!   --no-smooth-shading  smooth models keep the game's colours on each face
//!   --smooth-method loop|pn  how models are rounded (default loop; pn: PN triangles, tuned by
//!                      --smooth-level, --smooth-crease, --smooth-round, --smooth-corner,
//!                      --smooth-band-step, --smooth-detail and --smooth-fill), --smooth-keep F
//!                      (rounds of making up Loop's shrinking, default 3); render/models
//!   --whole-pixel-camera  the blended camera rounded to whole pixels (camera.rs)
//!   --fraction-at-draw  motion blended at the time the drawing starts, not at the display's
//!                      refresh the frame waits for (game/motion/frame_time.rs)
//!   --video-lookahead <n>  video pictures denoised together before and after each (0-6, default 3)
//!   --no-span-patch    the Software Renderer's span fault as the original has it (span_patch.rs)
//!   --no-skip-empty-locks, --no-skip-menu-border, --no-paint-changes-only, --no-skip-depth-lock
//!                      the original's extra work for the picture, for comparing (empty_locks.rs)
//!   --check-interface-lock  reports any pixel written into the interface pass or the scaled panel
//!                      left unread: a drawing the window doesn't draw (render/renderer.rs)
//!   --no-repeat-paint  an unchanged background painted anew each frame, for comparing (render/renderer.rs)
//!   --no-plan-cache    the enemies' planner measures every distance anew, for comparing;
//!   --check-plan-cache  measures each kept one again and reports a difference (enemy_ai.rs)
//!   --trace            print every Windows call with its caller and result, and what --trace-game does
//!   --trace-game       print only the port's own messages (what a feature did) and each frame's
//!                      picture hash: a fraction of --trace's lines and time
//!   --stop-at-winmain  exit (code 0) as soon as WinMain starts
//!   --deterministic    a virtual clock (clock.rs): two runs see exactly the same times
//!   --saves <folder>   where the game's own files go (default: Saves next to the game folder)
//!   --settings <file>  read this settings file (a battle replay's) instead of the player's
//!                      Settings.ini in the saves folder; it is only read, and a feature is on
//!                      only where it says so
//!   --no-settings      read no settings file: the original game, every feature off (value
//!                      settings at their defaults); switches on the command line still apply
//!   --fullscreen       start in full screen (Ctrl+Cmd+F or the green button toggle it);
//!                      without it the game starts as the last run ended (Saves/Registry.ini)
//!   --windowed         start in a window even if the last run ended in full screen
//!   --widescreen-surfaces <w>  surfaces that wide but frames 640, as in a window (tests)
//!   --log-slivers      Metal (a study): every Direct3D draw reaching the picture's edges
//!   --log-meshes       a study: every mesh part the game draws, whole, once per shape (testing/studies.rs)
//!   --study-draw-twice  a study: every frame drawn twice (ui_mouse.rs): drawing must decide nothing
//!   --log-animations   a study: a line when a character's body changes to another animation
//!                      (testing/studies.rs)
//!   --log-smooth       a study: what the smoothing of models does (render/models)
//!   --smooth-on-cpu    the smooth models worked out on the CPU, as before the GPU did it (render/models)
//!   --study-skeleton   a study: the smooth models posed by the game's own bones, compared with
//!                      what is drawn (render/models/loop_subdivision/skeleton_study.rs)
//!   --wireframe-characters  Metal (a study): the characters drawn as lines, their triangles' edges
//!                      (the smoothed triangles; with --no-smooth-models, the game's own)
//!   --dump-textures <folder>  Metal (a study): every Direct3D texture as drawn, saved with
//!                      nearest, bilinear and MetalFX 2x and 4x side by side (texture_study.rs)
//!   --dump-scenery-depths <folder>  Metal (a study): where the scenery's upscaled depths have their edges, over the
//!                      colours they follow and beside the game's own edges (testing/depth_study.rs)
//!   --scenery-pictures <folder>  Metal (a study): the locations' scenery, animated too, from
//!                      pictures upscaled outside the game, where the folder has one; where not, the scenery's own
//!                      colours are written there to make it from (render/scenery_pictures.rs)
//!   --log-neural-upscaler  (with the setting neural-upscaler on: render/upscale_model/) a line for each picture made, each loading
//!                      screen's wait, where the pictures are kept, and one a second: the game's frames, what they leave free and what was made of it
//!   --own-upscaler-cache  a run in the window with --saves keeps its upscaled pictures there, starting from none, instead of
//!                      using the player's (`upscaler_cache_folder`)
//!   --log-upscaler-cache  writes what the neural upscaler kept, and what was on the screen before it was ready and why, to
//!                      Logs/UpscalerCache.txt in the saves folder, as the player's own runs from a checkout or worktree do by
//!                      themselves (render/upscale_model/history.rs)
//!   --neural-upscaler-cache <fill|list|plan>  a hidden run that ends without starting the game. fill: makes every picture that is
//!                      missing, as the settings say, and keeps it in Saves/Cache (the launcher's "Upscale everything now";
//!                      render/upscale_model/every_picture.rs). list: prints every picture there is, for
//!                      Tools/Analysis/Scripts/UpscalerAssets.py. plan: prints what would be made ahead in each location (soon.rs)
//!   --quit-with-input  ends the program when its standard input ends (the launcher's runs: with the launcher)
//!   --headless         a --background run that leaves the 3D models out of the picture, by far the
//!                      most of its work (the Software Renderer draws the rest): for what the log
//!                      answers. The game plays the same, frame for frame (testing/light_picture.rs). The neural upscaler
//!                      is off, as in a light picture, unless one of its switches is given
//!   --background       never take focus or show the window, no sound, the Mac's input ignored;
//!                      the game runs as if active (repros and tests while the user works on).
//!                      Draws a light picture: 640×480, without the effects over the whole picture,
//!                      30 frames a second in real time, at a low priority; a feature named on the
//!                      command line is drawn all the same (testing/light_picture.rs)
//!   --full-picture     with --background: the picture, frame rate and priority of the player's game
//!   --refresh-rate <n>  the screen's refreshes a second in real time where no display paces the
//!                      game, 1-120 (default 60, a light background run's 30)
//!   --save-screens <folder>  save every 500th picture drawn onto the screen (the videos
//!                      draw there) and every 500th flipped frame as PNG, for looking
//!                      without a screen (a wide frame with the scaled panel also as
//!                      shown: shown_NNNNNN.png, the window's panel layer over it)
//!   --screens-every <n>  with --save-screens: every n-th instead of every 500th
//!   --screens-from <n>  with --save-screens: none before the n-th (a close look at one moment)
//!   --quit-after <seconds>  end the program (exit code 4) if it still runs then: for
//!                      unattended runs, e.g. a game paused because its window has no focus; 600 by
//!                      default for --headless and --background (without --full-picture)
//!   --quit-after-frames <n>  end the program (exit code 4) at the n-th flipped frame: an
//!                      exact end for deterministic runs
//!   --quit-after-script <n>  end the program (exit code 4) n flipped frames after the input
//!                      script's last action or wait; give --quit-after-frames too, for a wait
//!                      that never ends
//!   --input <file>     scripted mouse and keyboard, by frame (input.rs, parse_script); with
//!                      --deterministic the only input (the Mac's is ignored)
//!   --crash-test <panic|fault|fatal|native|abort>  stop at the 30th flipped frame with a panic,
//!                      a guest null pointer read, a fatal stop, a host null pointer read or an
//!                      abort: tests the crash report (Crashes/ in the saves folder)
//!   --save-sound <file.wav>  record the game's sound (the mix, 44.1 kHz stereo, following the
//!                      clock) and save it when --quit-after-frames ends the run: for listening
//!                      to a deterministic run
//!   --level <name>     start in a location or battle (a folder of dat/, e.g. 03_museum or
//!                      04__city_hotelentrance) instead of the main menu: a new game, then
//!                      that place, as the developer console's `level` (console.rs); a wrong
//!                      name ends the program at the start (exit code 1, the cause logged)
//!   --skip-videos      no video at all: the start-up videos are hidden as with
//!                      --skip-intro-videos and every other one ends at once, as with
//!                      --skip-videos-after 0 (a setting, skip-videos)
//!   --skip-videos-after <seconds>  every video ends after that long, as if it ended there
//!                      (its duration is reported shorter): the game plays every video and goes
//!                      on as after its end; for quicker test runs (amstream.rs). (Escape would
//!                      skip the rest of a chain: the start-up videos stop at the first.)
//!   --skip-dialogues   every dialogue moves on by itself, each part of a line shown half a
//!                      second, as if clicked: for repros and tests that would wait for the
//!                      speech or clicks (testing/dialogue_skip.rs)
//!   --hardware-cursor  the Mac's cursor even with --deterministic or --background, which
//!                      otherwise have the game draw it into the picture (tests; cursor.rs)
//!   --trace-cursor     print each new way the game draws its cursor once, and when it shows (cursor.rs)
//!   --check-cursor     with the software cursor: check cursor.rs' decoding of the cursor
//!                      against the game's own drawing (a summary at --quit-after-frames)
//!   --log-exceptions   when a game exception continues after its catch, print the hooks and
//!                      game calls of ours it jumps over (Recompiler Design section 15); off by
//!                      default, as keeping track costs a little on every hook and game call
//!   --replay <folder>  play a battle replay back (testing/battle_replay; Source/Verify/Repro/
//!                      ReplayBattle.sh): its start save loaded, the battle entered, its actions
//!                      carried out by the game's own functions, each turn compared with its snapshot
//!   --replay-from <point>  start at that point's snapshot instead: `N heroes` (`Nh`),
//!                      `N enemies` (`Ne`), `last heroes`, `last enemies` or `last`
//!   --replay-to <point>  stop there (by default after the last action)
//!   --replay-then play|quit  when playback stops, hand the battle over or quit (default quit;
//!                      code 0, 3 when an action failed)
//!   --replay-resync    restore each recorded snapshot as its point is reached
//!   --replays <folder>  where battle replays are written (default Replays next to the game
//!                      folder, or in the --saves folder when given)
//!   --test-picture     show a test picture (color bars, gray ramp) when the window opens and
//!                      keep it for 15 s, to check the display (display.rs)
//! Default exe: gorky17.exe in the setting game-folder. Its folder is the game folder (read-only, files.rs).
//!
//! Rules for this code (Recompiler Design section 15): a hook or Windows function that calls
//! game code holds nothing that needs cleanup across the call (no String/Vec/locks alive), as
//! an exception in the game may longjmp over it. The bridge owns every function the C calls,
//! the guest CPU and guest memory, so the runtime has no unsafe code of its own: only the
//! modules that talk to macOS frameworks and C libraries (marked in their folder's mod.rs) may
//! use it.

#![deny(unsafe_code)]

use std::sync::atomic::Ordering::Relaxed;

/// The game's fixes and improvements, by area.
mod game;
/// Which runtime code runs when a hooked game function starts.
mod hooks;
/// The Windows functions the game imports, answered on the Mac, and the Mac side under them.
mod platform;
/// Rendering: the game's 3D drawn by Metal, and what improves it.
mod render;
/// The settings (Source/Settings) as switches, and the checks that main.rs and the documents agree with them.
mod settings;
/// Studies of the running game, and test tools.
mod testing;


/// Everything the runtime keeps, used by the game thread only.
pub struct State {
    pub trace: bool,
    /// --trace-game, or --trace: the port's own messages and each frame's picture hash.
    pub trace_game: bool,
    /// --test-picture: show display.rs's test picture when the window opens.
    pub test_picture: bool,
    /// The game draws through Direct3D, on Metal (render/renderer.rs): the default (`--metal`, accepted
    /// for clarity). `--no-metal`: the dialog picks the game's own Software Renderer instead.
    pub direct3d: bool,
    /// --no-perspective-textures: Direct3D's textures interpolated straight, as the original asked
    /// (render/renderer.rs); by default perspective-correct.
    pub affine_textures: bool,
    /// --no-smooth-mouse: the UI drawn at the mouse position of the last tick, as the original
    /// (ui_mouse.rs; by default at the mouse as it is now).
    pub tick_mouse: bool,
    /// --no-smooth-camera: the location's camera drawn where the last tick left it, as the original
    /// (camera.rs; by default blended between the last two ticks).
    pub tick_camera: bool,
    /// --no-eased-zoom: the zoom and the camera's move with it at an even speed, as the original
    /// (camera.rs; by default they start and stop gently).
    pub even_zoom: bool,
    /// --no-smooth-camera-return: after a cutscene the camera jumps to the hero, as the original
    /// (camera_return.rs; by default it glides there).
    pub camera_return_jumps: bool,
    /// --whole-pixel-camera: the blended camera rounded to whole pixels (camera.rs; by default
    /// smooth between them on the Direct3D path, the world drawn moved by the fraction).
    pub whole_pixel_camera: bool,
    /// --fraction-at-draw: everything blended between ticks at the time the drawing starts, as
    /// the original (by default at the time of the display's refresh the frame waited for,
    /// `frame_at`: game/motion/frame_time.rs).
    pub fraction_at_draw: bool,
    /// --no-smooth-characters: the characters drawn where the last tick left them, as the original
    /// (characters.rs; by default blended between the last two ticks).
    pub tick_characters: bool,
    /// --no-smooth-walking: walking characters start and stop at once and jerk forward at each
    /// square of a battle, as the original (walk_ease.rs; by default drawn easing in and out).
    pub smooth_walking: bool,
    /// --no-planted-feet: a walking or turning character's feet slide over the ground, as in the original
    /// (feet.rs; by default each stays where it stands; part of the smooth walking).
    pub planted_feet: bool,
    /// --no-guard-transitions: a hero on guard is crouched at once, as in the original
    /// (guard_stance.rs).
    pub guard_transitions: bool,
    /// `--object-motion-blur`: what moves in 3D is blurred along its motion (the default; off with
    /// --no-object-motion-blur; render/motion_blur.rs), `--object-motion-blur-strength` times a
    /// film camera's.
    pub object_motion_blur: bool,
    pub object_motion_blur_strength: f32,
    /// `--object-motion-blur-debug N` (a study): 1 shows the motions as colours instead, 2 logs each
    /// moving part, 3 both.
    pub object_motion_blur_debug: u32,
    /// `--depth-of-field`: what lies nearer or further than the characters, or in an attack than those in
    /// it, a little out of focus (the default; off with --no-depth-of-field; render/depth_of_field.rs),
    /// `--depth-of-field-strength` times.
    pub depth_of_field: bool,
    pub depth_of_field_strength: f32,
    /// `--depth-of-field-debug N` (a study): 1 tints what is out of focus, blue behind and red before
    /// what is sharp, 2 logs the sharp distances and each character's blur each frame, 3 both.
    pub depth_of_field_debug: u32,
    /// `--bloom`: a soft glow around lamps, screens and fires (the default; off with --no-bloom;
    /// render/bloom.rs), `--bloom-strength` times.
    pub bloom: bool,
    pub bloom_strength: f32,
    /// `--colour-grade`: more contrast by how bright each place is, and dull colours richer (the default;
    /// off with --no-colour-grade; render/colour_grade.rs), `--colour-grade-strength` times.
    pub colour_grade: bool,
    pub colour_grade_strength: f32,
    /// `--vignette`: the scene's edges a little darker than its middle (the default; off with
    /// --no-vignette; render/colour_grade.rs), `--vignette-strength` times.
    pub vignette: bool,
    pub vignette_strength: f32,
    /// `--effect-lights`: shots, blasts, beams, fire, the Medusa's plasma and a stun gun's current light the scenery and the bodies, which throw shadows
    /// (the default; off with --no-effect-lights; render/effect_lights.rs), `--effect-light-strength` times.
    pub effect_lights: bool,
    pub effect_light_strength: f32,
    /// `--film-grain`: a fine moving grain in the scene's dark parts (the default; off with
    /// --no-film-grain; render/colour_grade.rs), `--film-grain-strength` times.
    pub film_grain: bool,
    pub film_grain_strength: f32,
    /// --no-smooth-brackets: the brackets around the active hero drawn at the rectangle of the last
    /// tick, as the original (screen_rects.rs; by default where the hero is drawn).
    pub tick_brackets: bool,
    /// --no-smooth-status: the flame over a burning character and its state label drawn at the
    /// rectangle of the last tick, as the original (screen_rects.rs; by default where it is drawn).
    pub tick_status: bool,
    /// --no-smooth-projectiles: flying projectiles drawn where the last tick left them, as the original
    /// (effects.rs; by default blended between the last two ticks).
    pub tick_effects: bool,
    /// --no-smooth-popups: the battle panel's side popups and the level-up screen slide as
    /// the original, a sixth of the way each tick and a snap at the end (popup_slide.rs; by
    /// default a timed curve with a gentle start and no snap, drawn between ticks).
    pub original_popup_slide: bool,
    /// `--enemy-pauses PERCENT`: the pauses in the enemies' turn (at its start, before an
    /// attack, after a turn effect, the Invisible's after its hit) cut to that share of their
    /// length (default 33; enemy_turn.rs); 100 is the original.
    pub enemy_pauses: u32,
    /// `--turn-speed PERCENT`: characters turn round at that share of their speed in a battle
    /// (default 125; turn_speed.rs); 100 is the original.
    pub turn_speed: u32,
    /// `--walk-speed PERCENT`: characters walk at that share of their speed in a battle
    /// (default 100, the original; walk_speed.rs).
    pub walk_speed: u32,
    /// --no-smooth-turning: characters turn at one speed from start to end in a battle, as the
    /// original (turn_speed.rs; by default they gather speed and slow down).
    pub smooth_turning: bool,
    /// `--enemy-gap PERCENT`: the pause after an attacking enemy, before the next one starts,
    /// cut to that share of its 80 ticks, and the Invisible's wait once it has faded out
    /// (default 0: none; enemy_turn.rs); 100 is the original.
    pub enemy_gap: u32,
    /// --no-aggressive-enemies: enemies plan as the original, often keeping out of the heroes' reach
    /// when they cannot attack (enemy_ai.rs; by default they close in and attack when they can).
    pub aggressive_enemies: bool,
    /// --no-simultaneous-enemies: the enemies act one after the other, each waiting for the last
    /// one's animations, as the original (enemy_moves.rs; by default their walks play together
    /// when their ways do not cross, the next enemy is planned while the last one moves, an
    /// enemy whose gun attack waits for an earlier one aims meanwhile: aim_ahead.rs).
    pub simultaneous_enemies: bool,
    /// --no-group-camera: while enemies move at the same time the camera follows the first of
    /// them, or shows the attack under way (enemy_moves.rs; by default it shows the middle of
    /// them and moves gently: group_camera.rs).
    pub group_camera: bool,
    /// --no-walk-camera: the camera stays where it is when the player sends a hero somewhere in a
    /// battle, as the original (walk_camera.rs; by default it glides to the walk's end).
    pub walk_camera: bool,
    /// --no-select-camera: the camera centres on a hero selected in a battle, also one in plain
    /// view, as the original (walk_camera.rs; by default it goes only as far as shows the hero well).
    pub select_camera: bool,
    /// --no-immunity-messages: an enemy kind's immunity is named ("Osłona przed …") only
    /// the first time it holds, as the original (immunity_messages.rs; by default every time).
    pub immunity_messages: bool,
    /// --no-skip-death-wait: the enemies' turn waits for a unit that died there to fade out
    /// completely, as the original (death_wait.rs; by default until its death animation ends).
    pub original_death_wait: bool,
    /// --short-stuns: the player's freezing and tranquilizing weapons stun an enemy for one
    /// turn (stun_turns.rs; by default two, as the original).
    pub short_stuns: bool,
    /// --no-short-boss-stuns: the player's freezing and tranquilizing weapons stun a boss for two
    /// turns, as the original (stun_turns.rs; by default one; --short-stuns covers every enemy).
    pub short_boss_stuns: bool,
    /// `--stun-gun-recharge TURNS`: the turns until a fired Stun Gun can fire again (default 8;
    /// stun_gun_recharge.rs); 4 is the original.
    pub stun_gun_recharge: i32,
    /// `--medusa-stun-recharge TURNS`: the turns until Medusa can use her stun attack again
    /// (default 8; stun_gun_recharge.rs); 4 is the original.
    pub medusa_stun_recharge: i32,
    /// --no-balanced-melee-damage: the Axe, the Baseball Bat and the Crowbar keep the original's
    /// damage (hero_weapon_damage.rs; by default a little less).
    pub balanced_melee_damage: bool,
    /// --no-stronger-petrol-bottle: the Petrol Bottle keeps the original's damage, 5
    /// (hero_weapon_damage.rs; by default 10).
    pub stronger_petrol_bottle: bool,
    /// --no-stun-resistance: an enemy can be frozen and tranquilized again and again, as the
    /// original (stun_resistance.rs; by default once each a battle).
    pub stun_resistance: bool,
    /// --no-working-gas-antidote: the combat gas antidote does nothing, as the original
    /// (gas_antidote.rs; by default it cures poison).
    pub gas_antidote: bool,
    /// --no-fix-corner-walking: a walk round a blocked corner can get stuck, as in the original
    /// (walk_corners.rs).
    pub fix_corner_walking: bool,
    /// --no-fix-marker-positions: in locations that come back from a save the markers on places to
    /// examine or use are mostly missing, as in the original (marker_positions.rs).
    pub fix_marker_positions: bool,
    /// --no-swap-stinger-sides: in the Stinger's battle the heroes start at the far end and the
    /// Stinger near the camera, as in the original (stinger_sides.rs).
    pub swap_stinger_sides: bool,
    /// --no-party-follows-levels: companions left on another level of a location stay there, below
    /// or above the leader, as in the original (party_level.rs).
    pub party_follows_levels: bool,
    /// --no-stun-gun-darts: the museum observatory's chest holds its Stun Gun whatever the
    /// party has, as the original (stun_guns.rs; by default darts for a party with one).
    pub stun_guns: bool,
    /// How generous the chests are, --loot-difficulty easy|normal|hard; None with
    /// --no-dynamic-loot: they hold what the original's do (dynamic_loot.rs).
    pub loot: Option<&'static game::items::dynamic_loot::Difficulty>,
    /// Chests may add a few rounds for a gun that ran dry (spare_ammo.rs; with `loot`);
    /// --no-spare-ammo turns it off.
    pub spare_ammo: bool,
    /// --no-split-double-hits: Garcia's Short Attack and the Squeaker's attack deal their damage
    /// at the first of their animation's two strikes, as the original (double_hit.rs; by default
    /// half at each).
    pub double_hits: bool,
    /// --no-fix-missing-idles: a character whose script names an idle animation its model lacks
    /// goes on with the animation before, and the steps of a turn after a walk or an attack go on
    /// to their end, as the original (missing_idles.rs; Jet Elmer and the Guard walk on the spot
    /// where they have arrived).
    pub missing_idles: bool,
    /// --no-fix-claw-lift: a character held up by the Cutter Pill or the Hornet rises and falls
    /// on a fixed ramp of ticks, as the original, not with the claw (claw_lift.rs).
    pub claw_lift: bool,
    /// --no-fix-weapon-effects: the heroes' flamethrower and Ion Rifle shots start at a fixed
    /// height above the shooter's feet, as the original, not at the gun (gun_height.rs).
    pub shots_from_the_gun: bool,
    /// --no-fix-boss-attack-camera: the Mutated Dobrovsky's and the Puppet's attacks are framed
    /// with whatever square an earlier attack left, as the original (attack_camera.rs; by
    /// default with the square they attack).
    pub boss_attack_camera: bool,
    /// --no-fix-critical-hit-camera: a critical hit's camera stops where the map's edge allowed at
    /// half the zoom, as the original (critical_hit_camera.rs; by default it goes on with the zoom).
    pub critical_hit_camera: bool,
    /// --no-fix-grandma-turn: a Grandma Child dying during the enemies' turn or while Grandma's
    /// body still fades calls End Turn again, as the original (grandma_turn.rs).
    pub grandma_turn: bool,
    /// --no-flammable-combo: enemies plan as the original, a flammable hero counting as any
    /// other (fire_combo.rs; by default an attack that sets a flammable target on fire goes for
    /// the flammable heroes first).
    pub fire_combo: bool,
    /// --no-flammable-beats-immunity: a flammable fighter immune to fire stays immune, as the
    /// original (flammable_fire.rs; by default being flammable takes the immunity away).
    pub flammable_fire: bool,
    /// --no-uzi-hits-each-tile: the Uzi's burst hits a unit once however many of its three tiles
    /// the unit stands on, as the original (uzi_burst.rs; by default once a tile, a little weaker).
    pub uzi_hits_each_tile: bool,
    /// --no-soldier-gun-falloff: the soldiers' rifles and pistols hit at full strength up to 6
    /// squares, as the original (gun_falloff.rs; by default they drop after 3 as the heroes' do).
    pub soldier_gun_falloff: bool,
    /// --no-soldier-best-shots: a soldier (Specnaz, Nato, Kozov, Lamare) plans as the original,
    /// often taking a weak shot from a safe square 6 or more squares away (enemy_ai.rs; by default it
    /// steps into its best range, shoots and backs off to at most soldier_max_distance).
    pub soldier_best_shots: bool,
    /// `--soldier-max-distance SQUARES`: the farthest a soldier keeps from the nearest hero with
    /// soldier-best-shots (default 4, 1-10; enemy_ai.rs).
    pub soldier_max_distance: i32,
    /// --no-higher-weapon-levels: a hero's weapon levels stop at 10, as the original
    /// (weapon_levels.rs; by default they go on to 20, each past 10 adding 1 damage).
    pub weapon_levels: bool,
    /// `--enemy-health SCALE`: every enemy but a boss, and the Singing Mutant the party saves
    /// from two of them, starts its battle with its health and maximum times SCALE (0.1-10, default 1.0, the original's; enemy_health.rs); `--boss-health SCALE` the
    /// same for the bosses (default 1.0). `--no-tougher-enemies` keeps both at 1.0.
    pub enemy_health: f32,
    pub boss_health: f32,
    /// The museum terminal the party protects starts its battle with 115 health times
    /// `--enemy-health` instead of 75 (enemy_health.rs);
    /// `--no-tougher-enemies` keeps its 75.
    pub terminal_health: bool,
    /// `--enemy-damage FILE`: enemy attacks deal the damage of that balance table instead of the
    /// built-in one (enemy_damage.rs, `enemy_damage.txt`); `--no-stronger-weak-enemies` keeps every
    /// attack template's own damage.
    pub enemy_damage: game::battle::enemy_damage::Table,
    /// --no-sharp-zoom: the location's zoom stretched on the CPU at 640×480, as the original
    /// does without stretching blits (zoom.rs; by default on the GPU, Direct3D path only).
    pub software_zoom: bool,
    /// --no-paint-changes-only: every pixel the game writes is painted into the twin again, even when the
    /// twin already shows its colour (render/renderer.rs, `Target::painted`).
    pub paint_all: bool,
    /// --no-repeat-paint: a whole paint of the same picture as the last fills its values anew
    /// instead of reusing the last one's (render/renderer.rs, `repeat_paint`).
    pub original_paint_repeat: bool,
    /// --no-vsync: `Flip` waits for a 60 Hz timer instead of the
    /// display's own refreshes (vsync.rs).
    pub timer_flip: bool,
    /// --no-steady-arrow-pulse: the arrows around a hero being turned pulse once per drawn frame, as the
    /// original (facing_arrows.rs; by default once per tick, blended between ticks).
    pub frame_arrows: bool,
    /// --no-smooth-markers: the pulsing markers on places to examine or use drawn in whole
    /// pixels, as the original (area_markers.rs; by default at the pulse's exact size).
    pub whole_pixel_markers: bool,
    /// --no-smooth-square-outline: the light around the active hero's square drawn as the
    /// original's dots (square_marks.rs; by default one continuous line).
    pub dotted_square_outline: bool,
    /// --no-smooth-arrows: the facing arrows drawn with the game's own texture (facing_arrows.rs;
    /// by default our smooth, symmetrical one, render/textures/arrow.rs).
    pub original_arrows: bool,
    /// --no-smooth-mcfadden-shirt: the marks painted on the bust of McFadden's shirt left as in the
    /// game's texture (by default smoothed away, render/textures/shirt.rs).
    pub original_shirt: bool,
    /// --no-steady-shakes: the screen shake counts down and jitters once per drawn frame, as the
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
    /// --log-animations: a study, a line per change of a character's animation (testing/studies.rs).
    pub log_animations: bool,
    /// --log-smooth: counts of the smooth models' parts and triangles (render/models/mod.rs).
    pub log_smooth: bool,
    /// --smooth-on-cpu: the smooth models' points worked out here, not on the GPU, to compare the two
    /// (render/models/loop_subdivision/gpu.rs).
    pub smooth_on_cpu: bool,
    /// --study-skeleton: the smooth models prepared once and posed by the game's bones, compared
    /// with the points drawn (render/models/loop_subdivision/skeleton_study.rs).
    pub study_skeleton: bool,
    /// The characters' 3D models drawn as curved surfaces, sharp edges rounded off (render/models/mod.rs;
    /// the default; off with --no-smooth-models or --no-smooth-models).
    pub smooth_models: bool,
    /// The videos' sound at the game's effects volume (`mvolume`; amstream.rs); off with
    /// --no-videos-follow-volume (the original played it at full level).
    pub video_master_volume: bool,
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
    /// (1-3, default 2: one leaves corners in the outline, which the rim light draws).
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
    /// (render/renderer.rs; `Runtime/FramePacing.md`, "The window's own command queue").
    pub log_bridge: bool,
    /// --log-frame-timing: `--log-bridge`'s timing line at each Flip alone, without the per-Lock
    /// lines and the counting they do (about a millisecond a frame in a battle), for profiling.
    pub log_frame_timing: bool,
    /// --log-slivers: a study (render/renderer.rs): every Direct3D draw less than 2 pixels wide or tall.
    pub log_slivers: bool,
    /// --dump-textures FOLDER: a study (texture_study.rs): the Direct3D textures as drawn, and
    /// upscaled by MetalFX next to nearest and bilinear.
    pub dump_textures: Option<std::path::PathBuf>,
    /// --dump-scenery-depths FOLDER: a study (testing/depth_study.rs): the edges of the scenery's upscaled depths.
    pub dump_scenery_depths: Option<std::path::PathBuf>,
    /// --scenery-pictures FOLDER: a study (render/scenery_pictures.rs): scenery upscaled outside the game.
    pub scenery_pictures: Option<std::path::PathBuf>,
    /// --log-objects FIRST-LAST: a study, the objects' changed fields per drawing (testing/studies.rs).
    pub log_objects: Option<(u64, u64)>,
    /// --no-keep-chest-ammo: ammo taken from a chest is lost when the hero has no stack of it, as in
    /// the original (chest_take.rs).
    pub original_chests: bool,
    /// --no-hide-speaker-ring: the pulsing green ring under the character who speaks in a
    /// dialogue is drawn, as in the original (speaker_ring.rs).
    pub speaker_ring: bool,
    /// --no-speaker-name-beside-portrait: the speaker's name in a dialogue starts over the
    /// portrait, as in the original (speaker_name.rs).
    pub original_speaker_name: bool,
    /// --no-idle-lines-in-turn: only the active hero ever says an idle line, as in the original
    /// (idle_lines.rs).
    pub original_idle_lines: bool,
    /// The recorded lines left out of three cutscenes are heard (restored_lines.rs;
    /// --no-restored-dialogue-lines: left out, as in the original).
    pub restored_dialogue_lines: bool,
    /// --no-steady-empty-chests: a chest open and empty pulses while a hero is near, as in the
    /// original (empty_chests.rs).
    pub pulsing_empty_chests: bool,
    /// The Shotgun on the port's walkway lies on its side (lying_weapons.rs;
    /// --no-lying-weapons: on its edge, as in the original).
    pub lying_weapons: bool,
    /// --no-whole-fades: a model drawn see-through (an item pulsing near a hero, a dying body)
    /// shows its faces through each other, as in the original (render/whole_fade.rs).
    pub layered_fades: bool,
    /// --no-items-to-leader: a hero who leaves the party, or is deleted in it, keeps the items, out
    /// of reach, as in the original (party.rs).
    pub original_party_items: bool,
    /// A click on the battle panel while aiming cancels the aim (aim.rs; `--no-click-cancels-aim`:
    /// the panel acts on it, as in the original).
    pub click_cancels_aim: bool,
    /// The loading spinner shows at least two full turns (loading.rs).
    pub full_loading_spinner: bool,
    /// The location fades in smoothly after every loading screen (loading_fade.rs;
    /// `--no-loading-fade`: only after loading a save, in ten steps, as in the original).
    pub loading_fade: bool,
    /// The location a battle leads back to moves during the cross-fade (battle_return.rs;
    /// `--no-live-battle-return`: a still picture of it until the fade ends, as in the original).
    pub live_battle_return: bool,
    /// Item tooltips show the damage, the armour's let-through and the healing (item_tooltip.rs;
    /// `--no-item-stats`: the original's one line).
    pub item_stats: bool,
    /// --no-real-bomb-damage: the Time Bomb's item shows the original's 80 damage, though its
    /// blast deals 40 (bomb_damage.rs; by default it shows the blast's).
    pub real_bomb_damage: bool,
    /// The battle panel's portraits marked as the inventory marks them (portrait.rs).
    pub turn_marks: bool,
    /// The main menu's Continue entry (continue_game.rs).
    pub continue_entry: bool,
    /// Two fingers on the trackpad scroll lists (scroll_pan.rs).
    pub trackpad_scrolling: bool,
    /// The inventory's bag laid out and scrolled by rows (bag_rows.rs).
    pub bag_rows: bool,
    /// Giving items: the dialog asking how many with a slider and both heroes (count_dialog.rs), and
    /// how many of a held or given item each hero has on the portraits (give_counts.rs).
    pub new_item_transfer: bool,
    /// --no-span-patch: the Software Renderer's call (`software::SPAN_PATCH_SLIP`) applies
    /// the wrong patcher to a copied span routine, as in the original; the copy check then stops
    /// the program (span_patch.rs).
    pub original_span_patch: bool,
    /// --no-return-held-item: an item held on the mouse vanishes when the inventory screen is
    /// closed with Escape, as in the original (inventory_close.rs).
    pub original_inventory: bool,
    /// --no-easy-console: the developer console (F11 or ` ~) opens only with the developer
    /// switch, as in the original (console.rs).
    pub original_console: bool,
    /// --level NAME: the game starts in NAME (a folder of dat/) instead of the main menu, as the
    /// console's `level NAME` (console.rs, `start_level`).
    pub level: Option<String>,
    /// --load NAME: the game loads the save `NAME.sav` from the saves folder (a slot's number,
    /// `battle` for the autosave) instead of showing the main menu, as the load menu's slot does
    /// (console.rs, `start_level`).
    pub load: Option<String>,
    /// --no-keep-item-list: the battle panel's item list closes when the active hero
    /// changes, as in the original (panel_hero.rs).
    pub original_item_list_switch: bool,
    /// --no-usable-items-only: the item list shows ammo and armour also outside a give, as
    /// in the original (item_list.rs).
    pub original_item_list_entries: bool,
    /// --no-sorted-items: the item list and the inventory screen's bag keep the game's order
    /// (item_order.rs).
    pub original_item_order: bool,
    /// --no-panel-returns: the panel hidden with Space stays hidden through battles, cutscenes and
    /// location changes, as in the original (hud_restore.rs).
    pub original_hud: bool,
    /// --no-space-hides-interface: Space hides only the panel, as the original (bare_screen.rs;
    /// by default the brackets, squares, labels and messages go with it).
    pub space_hides_panel_only: bool,
    /// --no-keep-item-picked: out of battle the use mode (a bandage on a hero) ends after one
    /// use, as in the original, instead of picking the next item of the same kind (item_reuse.rs).
    pub original_item_use: bool,
    /// --no-auto-heal-button: out of battle the panel's push button stays shut, as in the
    /// original, instead of healing the party (walk_heal.rs).
    pub original_push_button: bool,
    /// --no-fluid-blood: a hit's blood as the original's few large drops, not the liquid of render/blood.rs.
    pub original_blood: bool,
    /// --no-skip-depth-lock: a Z-buffer Lock after the GPU drew depths reads them back (a
    /// shrink, the CPU waits for the GPU), not painting every depth at
    /// the Unlock instead (the game writes all of them, render/renderer.rs `lock`).
    pub original_depth_lock: bool,
    /// --no-crisp-text: the 3D fonts' letters with the game's own alpha, magnified as it is,
    /// not with sharp edges (text_edges.rs).
    pub original_text_edges: bool,
    /// --no-battle-text-font: the sharp 3D text keeps the game's letter shapes, not Oswald's
    /// (text_edges.rs).
    pub original_battle_font: bool,
    /// --no-smooth-fonts: the pixel fonts' letters magnified as the game drew them, not drawn
    /// again in matching fonts at the window's resolution (render/fonts.rs).
    pub original_fonts: bool,
    /// --no-upscale-interface: the interface drawn as crisp blocks, the game's pixels, not
    /// upscaled by MetalFX (render/pictures.rs).
    pub upscale_interface: bool,
    /// --no-upscale-cursor: the Mac's cursor shows the game's cursor pixels enlarged sharply, not
    /// drawn anew (render/cursors.rs).
    pub upscale_cursor: bool,
    /// --no-upscale-portraits: the portraits magnified as the game drew them, not drawn again
    /// upscaled by MetalFX at the window's resolution (render/portraits.rs).
    pub upscale_portraits: bool,
    /// --no-detailed-item-icons: the items' icons from the game's small frames, not their large
    /// pictures (render/item_icons.rs).
    pub detailed_item_icons: bool,
    /// --no-detailed-status-icons: the armour classes' and immunities' icons as the game's small
    /// frames, not drawn anew (render/status_icons.rs).
    pub detailed_status_icons: bool,
    /// --no-detailed-enemy-pictures: the battle summary's defeated enemies as the game's small
    /// pictures, not drawn from their models (render/enemy_pictures.rs).
    pub detailed_enemy_pictures: bool,
    /// --dump-enemy-pictures FOLDER: each such picture saved there as it is made.
    pub dump_enemy_pictures: Option<std::path::PathBuf>,
    /// --check-interface-lock: the interface pass and the scaled panel left unread are read all
    /// the same, and each pixel written into them (a drawing not noted, which the window doesn't
    /// draw) is reported with the pixels' count and rectangle (render/renderer.rs, widescreen.rs).
    pub check_interface_lock: bool,
    /// --no-upscale-whole-map: the location's background blitted by the game into each frame
    /// and upscaled with the frame, not drawn from its whole map upscaled once
    /// (render/background_plane.rs).
    pub upscale_whole_map: bool,
    /// Backgrounds and textures in their files' 8-bit colours, the 16-bit maps smoothed
    /// (render/full_colour.rs), and the transitions drawn from such copies of the frame
    /// (render/screen_copies.rs).
    pub full_colour: bool,
    /// The JPEG scenery's block edges smoothed within what its file allows (with full colour;
    /// render/renderer.rs, `make_background_map`).
    pub deblock_scenery: bool,
    /// `--scenery-detail-strength F`: how strong the fine detail added to the upscaled scenery is,
    /// 0-2 (default 1; 0 with --no-scenery-detail; render/scenery_detail.rs).
    pub scenery_detail: f32,
    /// --no-smooth-scenery-animation: the location's animated scenery (background sprites, the
    /// water) steps from frame to frame as the game does, not crossfaded
    /// (render/background_plane.rs).
    pub smooth_scenery_animation: bool,
    /// --no-scenery-animation-depths: the depths of moving scenery (the observatory's bridge, the
    /// laboratory's train) jump between its first and last picture's as the game draws them, and the
    /// port's boards that break have the water's (render/sprite_depths.rs).
    pub scenery_animation_depths: bool,
    /// --no-frozen-label: no "frozen" in the label over a frozen character, as in the
    /// original (status_label.rs).
    pub original_status_label: bool,
    /// --no-unit-cards: a unit's info beside the mouse as in the original, no cards beside
    /// the units and no attack preview while aiming (unit_cards.rs, attack_preview.rs).
    pub original_unit_info: bool,
    /// --no-refuse-empty-attacks: a click while aiming attacks the tile even when the hit would
    /// reach no enemy or obstacle, as in the original (empty_attack.rs).
    pub original_empty_attacks: bool,
    /// The heroes' Time Bombs go off when damaged and shots pass over them (time_bombs.rs;
    /// `--no-shoot-time-bombs`: they shrug off hits and end a line of fire, as in the original).
    pub shoot_time_bombs: bool,
    /// --no-weaker-decoy: the Decoy as the original: a click on a tile it cannot be placed on uses
    /// it up for nothing (empty_attack.rs); it stands to the battle's end, luring each enemy until
    /// it walks beside it, an enemy with no free way to it counts every square alike (the pull is
    /// lost), a lured Garcia scores attacks, and a lured plan ends facing its last step, not the
    /// Decoy (enemy_ai.rs).
    pub original_decoy: bool,
    /// --no-incubus-self-immunity: Incubus blasts hurt the Incubi, as in the original
    /// (incubus_blast.rs).
    pub incubus_self_immunity: bool,
    /// --no-fading-shock: the electrified look stops at once when the state ends, as in the
    /// original, instead of fading out (shock_fade.rs).
    pub original_shock_end: bool,
    /// The shadow texture's side: 256 (the game's, with --no-soft-shadows), else the setting
    /// shadow-texture, 512 or 1024 (render/shadows/resolution.rs).
    pub shadow_texture: u32,
    /// The shadows' soft edge: of the game's own, the blur radius at a shadow's tip as a share of its length
    /// (render/shadows/penumbra.rs; 0 = off, as with --no-soft-shadows); of the shadow maps, the size of the light
    /// (render/shadows/map.rs, `LIGHT_SIZE`), whatever soft-shadows says.
    pub shadow_penumbra: f32,
    /// Shadows from shadow maps instead of the game's (render/shadows/map.rs; the default, Direct3D path
    /// only): `--no-real-shadows` keeps the game's, with their soft edge unless
    /// `--no-soft-shadows`.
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
    /// `--study-draw-twice`: every frame drawn twice, the same moment (game/motion/ui_mouse.rs):
    /// does drawing change anything the game decides or draws next?
    pub study_draw_twice: bool,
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
    /// `--shadow-strength F`: the shadows' darkness times F (default 1: 0.67, at most 0.9; render/shadows/map.rs).
    pub shadow_strength: f32,
    /// `--shadow-body F`: the share of that darkness on the characters, their own lighting and
    /// shadows cast on them (default 0.5; 1 as dark as on the ground, where a body turned from
    /// the light goes nearly black).
    pub shadow_body: f32,
    /// `--shadow-debug N`: the shadow pass shows what it decided (1: character red, scenery green;
    /// 2: shadowed red, in front of the map's caster green, no caster (on the scenery: lit) blue; 3: no shadows at all;
    /// 4: characters' own depth against the map's: within a texel green, behind red, in front blue;
    /// 5: shaded by something near yellow, far red, lit green; 6: 2 with the old skip of a
    /// character's side turned from the light, skipped pixels yellow; 7: the characters' own
    /// lighting as grey, red where the facing buffer has no surface for the pixel; 8: the soft
    /// edge's radius on the scenery, black 0 to white the widest, characters grey; 10: green on
    /// the scenery where a caster stands before the light, red where none does;
    /// 11: the scenery's height against the nearest caster's ground: within 1.5 green, below red, above
    /// blue, characters grey).
    pub shadow_debug: u32,
    /// `--scenery-light`: the characters and objects lit by the scenery around them (the default;
    /// off with --no-scenery-light; render/scenery_light.rs).
    pub scenery_light: bool,
    /// `--scenery-light-strength F`: the exponent on the ratio of the scenery's light where a drawn
    /// object stands to the picture's running mean, 0-1 (default 0.5; 0 changes nothing).
    pub scenery_light_strength: f32,
    /// `--scenery-light-depth F`: the depth gate, in Z: scenery this much nearer or farther than
    /// the ground under the drawn object's feet counts 1/e as much (default 0.05).
    pub scenery_light_depth: f32,
    /// `--flame-behind-characters`: the flame over a burning character doesn't burn on those in
    /// front of it (the default; off with --no-flame-behind-characters; render/flame.rs).
    pub flame_behind_characters: bool,
    /// `--volumetric-fire`: a simulated fire on what is uppermost of a burning character instead of
    /// the game's flame over it, low over burning ground, from a flame thrower, where a Molotov breaks and where something explodes (the default; off with
    /// --no-volumetric-fire; render/fire.rs, render/ground_fire.rs, render/flame_jet.rs,
    /// render/fire_burst.rs, render/rocket_trail.rs), and the Medusa's plasma (render/plasma_jet.rs).
    pub volumetric_fire: bool,
    /// `--explosion-embers`: explosions throw embers about, which burn on where they land for up to ten seconds (the
    /// default; off with --no-explosion-embers; render/embers.rs).
    pub explosion_embers: bool,
    /// `--fire-embers`: a flame thrower's flame and napalm as it hits spew specks of fire (the default; off with
    /// --no-fire-embers; render/embers.rs).
    pub fire_embers: bool,
    /// `--explosion-fires`: explosions leave small fires on the squares they hit, which burn down within ten seconds (the
    /// default; off with --no-explosion-fires, and with --no-volumetric-fire; render/blast_fire.rs).
    pub explosion_fires: bool,
    /// `--flamethrower-fires`: a flame thrower leaves small fires on the squares it hit, as an explosion does (the
    /// default; off with --no-flamethrower-fires, and with --no-volumetric-fire; render/blast_fire.rs).
    pub flamethrower_fires: bool,
    /// `--fire-quality low|medium|high`: how finely it is worked out and drawn.
    pub fire_quality: render::fire::Quality,
    /// `--log-fire`: a line per fire and frame: what feeds it, its box and where it is on screen.
    pub log_fire: bool,
    /// `--rim-light`: a stylised back-light along the characters' outlines (the default; off with
    /// --no-rim-light; render/scenery_light.rs).
    pub rim_light: bool,
    /// `--rim-light-strength F`: how much of that light, 0-2 (default 1).
    pub rim_light_strength: f32,
    /// `--model-light`: the models lit at each pixel by the light their shadows come from, their limbs darkening each
    /// other (the default; off with --no-model-light; render/model_light.rs).
    pub model_light: bool,
    /// `--model-light-strength F`: how much of that light, 0-2.
    pub model_light_strength: f32,
    /// `--model-light-debug N`: the models show 1: which way their surface faces, with the relief, 2: how much of the sky limbs and gear
    /// leave open, 3: the light alone on grey, shine included, 4: their material (red: shine, green: soft, blue: painted light).
    pub model_light_debug: u32,
    /// `--model-materials`: the models' skins as cloth, bare skin, leather, metal and wet flesh, with relief from what is
    /// painted on them (the default; off with --no-model-materials; render/materials.rs).
    pub model_materials: bool,
    /// `--model-materials-strength F`: how much of that, 0-2.
    pub model_materials_strength: f32,
    /// `--place-colour`: the colour of the scenery around falls on the whole body (the default; off with
    /// --no-place-colour; render/scenery_light.rs, `place_colour`).
    pub place_colour: bool,
    /// `--place-colour-strength F`: how much of it, 0-1.5.
    pub place_colour_strength: f32,
    /// `--scenery-light-debug N`: lit draws show 1: their light alone as grey (mid grey 1), 2: the
    /// share of the gathered weight the depth gate let through, black none to white all, 3: the rim light alone.
    pub scenery_light_debug: u32,
    /// `--cloud-shadows`: drifting clouds' shadows outdoors (the default; off with
    /// --no-cloud-shadows; render/clouds.rs).
    pub cloud_shadows: bool,
    /// `--cloud-shadow-strength F`: how dark they are, 0-2 (default 1).
    pub cloud_shadow_strength: f32,
    /// `--god-rays`: faint shafts of moonlight between the clouds' shadows (the default; off with
    /// --no-god-rays; they need cloud-shadows).
    pub god_rays: bool,
    /// `--god-ray-strength F`: how bright they are, 0-2 (default 1.4).
    pub god_ray_strength: f32,
    /// `--cloud-shadow-debug N`: the picture dimmed by 1: the sky's share of the light, 2: the
    /// clouds as if the sky were the only light; 3: the rays alone on black, at full
    /// strength; 4: as 2, with the rays bright on it.
    pub cloud_shadow_debug: u32,
    /// `--ground-mist`: low mist drifting over the damp locations' ground (the default; off with
    /// --no-ground-mist; render/mist.rs).
    pub ground_mist: bool,
    /// `--ground-mist-strength F`: how dense it is, 0-2 (default 1).
    pub ground_mist_strength: f32,
    /// `--ground-mist-debug N`: 1: heights over the ground (under it blue, in the mist's reach green
    /// to yellow, above red), 2: how much mist each pixel has, as grey, 3: the light it is in, 4: the fluid
    /// (carried to the right redder, down the picture greener, less mist darker, churned up paler), 5: the casters'
    /// shadows in it, 6: the drift around the scenery (held up bluer, sped on redder), 9: a line per glowing draw
    /// gathered into a light and per attack.
    pub ground_mist_debug: u32,
    /// `--scorch-marks`: explosions leave a mark on the ground that fades (the default; off with
    /// --no-scorch-marks; render/scorch.rs).
    pub scorch_marks: bool,
    /// `--floating-dust`: specks of dust afloat in the small rooms (the default; off with
    /// --no-floating-dust; render/dust.rs).
    pub floating_dust: bool,
    /// `--floating-dust-strength F`: how bright they are, 0-2 (default 1).
    pub floating_dust_strength: f32,
    /// --shadow-light-scale N: the shadow pass's light at 1/N of the twin's size, scaled up by depth
    /// (render/renderer.rs, `shadow_pass`): 2 by default, 1 the full size (for comparing).
    pub shadow_light_scale: u32,
    /// `--dump-shadow-map DIR`: every 100th shadow map saved as a picture (render/shadows/map.rs).
    pub dump_shadow_map: Option<std::path::PathBuf>,
    /// --texture-scale <1|2|4>: the Direct3D textures upscaled by MetalFX that many times
    /// (default 4; 1, also --no-upscale-textures: as the game's; render/textures/upscale.rs).
    pub texture_scale: u32,
    /// --metal-scale <1-8>: a fixed resolution for Direct3D's drawing on Metal, 640×480 times it
    /// (fractions allowed), instead of the window's (render/renderer.rs).
    pub direct3d_scale: Option<f32>,
    /// `--original-look`: the look F1 switches to from the port's (render/original_look.rs).
    pub original_look: render::original_look::Look,
    /// `--hardware-look-resolution`: the lines the original hardware look is drawn with
    /// (render/original_look.rs).
    pub hardware_look_height: u32,
    /// `--smaa` (`--no-smaa`: multisampling instead): the 3D models' edges smoothed on the finished
    /// picture (render/renderer/smaa.rs).
    pub smaa: bool,
    /// --msaa <1|2|4|8>: without SMAA, multisampling of Direct3D's drawing (default 4; 1 = off).
    pub msaa: u32,
    /// --battery-msaa <1|2|4|8>: at most this multisampling on battery outside Low Power Mode
    /// (default 2; render/renderer.rs, `follow_power`).
    pub battery_msaa: u32,
    /// --filter metalfx|sharp|smooth: how the game's own 2D picture is scaled on the Direct3D
    /// path (render/renderer.rs); default MetalFX (sharp bilinear where MetalFX can't).
    pub filter: render::renderer::Filter,
    /// --find-pixels X,Y,LENGTH@FRAME: a study (testing/studies.rs).
    pub find_pixels: Option<(u32, u32, u32, u32)>,
    /// --save-globals FIRST-LAST:FOLDER: a study (testing/studies.rs).
    pub save_globals: Option<(u32, u32, std::path::PathBuf)>,
    /// --dump-items FRAME[,FRAME...]: the game's item objects listed at those frames (testing/studies.rs).
    pub dump_items: Vec<u32>,
    /// --dump-reach FRAME[,FRAME...]: every weapon's reach pattern by range distance at those frames
    /// (testing/studies.rs).
    pub dump_reach: Vec<u32>,
    /// --level-up FRAME[,FRAME...]: the active hero gains a level at those frames (testing/studies.rs).
    pub level_up: Vec<u32>,
    /// --panorama FRAME[,FRAME...]: the cutscene letterbox turned on at those frames (testing/studies.rs).
    pub panorama: Vec<u32>,
    /// --game-over FRAME[,FRAME...]: the game over screen started at those frames (testing/studies.rs).
    pub game_over: Vec<u32>,
    /// --victory FRAME[,FRAME...]: a battle won (the victory, then the summary) at those frames (testing/studies.rs).
    pub victory: Vec<u32>,
    /// --repair-items "FRAME|turn;ACTION;...": the items repaired at that frame, or as the first
    /// heroes' turn starts (save_repair.rs).
    pub repair_items: Option<(testing::save_repair::When, Vec<testing::save_repair::Action>)>,
    /// --save-screens <folder>: every 500th picture drawn onto the screen and every 500th
    /// flipped frame saved as BMP.
    pub save_screens: Option<std::path::PathBuf>,
    /// --screens-every <n>: save every n-th instead (default 500).
    pub screens_every: u32,
    /// --screens-from <n>: save none before the n-th screen update or flipped frame.
    pub screens_from: u32,
    /// --quit-after-frames <n>: exit (code 4) at the n-th flipped frame (ddraw.rs, Flip).
    pub quit_after_frames: Option<u32>,
    /// --quit-after-script <n>: exit (code 4) n frames after the input script's last action or wait.
    pub quit_after_script: Option<u32>,
    /// --crash-test <panic|fault|fatal|native|abort>: stops the program that way at the 30th flipped frame
    /// (ddraw.rs, Flip), to test the crash report (crash_report.rs).
    pub crash_test: Option<String>,
    /// --save-sound <file>: the game's sound, mixed, saved as WAV at the end (miles.rs).
    pub save_sound: Option<std::path::PathBuf>,
    /// --skip-videos-after <seconds>: every video ends after that long (amstream.rs); 0 with
    /// --skip-videos.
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
    /// GOG's soundtrack instead of the game's music (soundtrack.rs; --high-quality-soundtrack, --no-high-quality-soundtrack).
    pub soundtrack: game::menus::soundtrack::Soundtrack,
    /// Exploration and battle music goes on where it stopped (resume_music.rs; --no-resume-music).
    pub resume_music: game::menus::resume_music::ResumeMusic,
    /// The port's own texts in the release's language, and its corrections of the game's
    /// (texts.rs; --no-fixed-texts: the game's texts as they are, typos included).
    pub texts: game::texts::Texts,
}

impl State {
    /// The frame's time since the start, for all that moves by itself in the picture: the refresh
    /// the last `Flip` waited for. A frame is drawn a varying time after that, the more so the
    /// slower the frames, so what moves by the clock as it is drawn goes by uneven steps
    /// (game/motion/frame_time.rs). Deterministic runs: the clock.
    pub fn frame_time(&self) -> std::time::Duration {
        self.frame_at.unwrap_or_else(|| self.clock.now())
    }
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
fn health_scale(v: &str) -> Option<f32> {
    v.parse().ok().filter(|v: &f32| (0.1..=10.0).contains(v))
}

/// The neural upscaler, if the settings have one (render/upscale_model/).
fn set_up_upscaler() {
    use render::upscale_model::{Kind, Model, Settings, set_up};
    // The original look and the Software Renderer draw the game's pictures as they are.
    if !on("--neural-upscaler") {
        return;
    }
    let kinds = [
        (Kind::Backgrounds, on("--neural-upscaled-backgrounds")),
        (Kind::AnimatedScenery, on("--neural-upscaled-animated-scenery")),
        (Kind::Textures, on("--neural-upscaled-textures")),
        (Kind::Portraits, on("--neural-upscaled-portraits")),
        (Kind::ItemIcons, on("--neural-upscaled-item-icons")),
        (Kind::Interface, on("--neural-upscaled-interface")),
    ];
    set_up(Settings {
        model: setting("--neural-upscaler-model", Model::by_name),
        models: port_folder().join("Data/Upscalers"),
        full: setting("--neural-upscaler-precision", |v| Some(v == "full")),
        kinds: Kind::ALL.into_iter().filter(|k| k.wanted(|s| kinds.iter().any(|(k, on)| k.setting() == s && *on))).collect(),
        while_playing: on("--neural-upscaler-while-playing"),
        frame_rate: setting("--neural-upscaler-frame-rate", |v| if v == "game" { Some(None) } else { v.parse().ok().map(Some) }),
        loading_wait: std::time::Duration::from_secs(setting("--neural-upscaler-loading-wait", |v| v.parse().ok())),
        reuse: on("--neural-upscaler-reuse"),
        cache: upscaler_cache(),
        log: flag("--log-neural-upscaler"),
    });
    if logs_upscaler_cache() {
        let saves = &STARTUP.get().expect("started in main").saves;
        render::upscale_model::history::start(saves.join("Logs/UpscalerCache.txt"));
    }
}

/// Whether this run writes the neural upscaler's history. In a worktree .git is a file.
fn logs_upscaler_cache() -> bool {
    let startup = STARTUP.get().expect("started in main");
    render::upscale_model::history::is_written_by(&startup.args, startup.root.join(".git").exists())
}

/// Sets the runtime's state, once, before the game's first thread starts.
#[allow(unsafe_code)] // see STATE
fn set_state(state: State) {
    unsafe { STATE = Some(state) };
}

/// The exe given on the command line (if any), the port's root folder, the saves folder and the
/// settings file, from the command line `args`. The root holds the given exe's folder, else it
/// is the current folder (RunGame.sh and the launcher run from the project's root). The settings
/// file is `--settings FILE` (read as a replay's), else the player's Settings.ini in the saves
/// folder. The game folder comes once the settings are read (`game_folder`).
fn paths(args: &[String]) -> (Option<String>, std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    // The exe is the first argument that is neither an option nor an option's value.
    let option_values: Vec<usize> =
        ["--saves", "--vignette-strength", "--film-grain-strength", "--effect-light-strength", "--bloom-strength", "--colour-grade-strength", "--settings", "--game-folder", "--level", "--load", "--replays", "--keep-replays", "--replay", "--replay-from", "--replay-to", "--replay-then", "--soundtrack-folder", "--enemy-pauses", "--enemy-gap", "--turn-speed", "--walk-speed", "--stun-gun-recharge", "--medusa-stun-recharge", "--soldier-max-distance", "--enemy-damage", "--enemy-health", "--boss-health", "--loot-difficulty", "--video-filter", "--video-deblock", "--video-grain", "--video-lookahead", "--video-nlmeans", "--video-detail", "--video-prescale", "--widescreen-width", "--widescreen-surfaces", "--metal-scale", "--refresh-rate", "--msaa", "--battery-msaa", "--filter", "--render-scale", "--upscale-filter", "--upscale-sharpness", "--find-pixels", "--model-light-strength", "--model-light-debug", "--model-materials-strength", "--place-colour-strength", "--dump-textures", "--dump-scenery-depths", "--scenery-pictures", "--neural-upscaler-model", "--neural-upscaler-precision", "--neural-upscaler-frame-rate", "--neural-upscaler-loading-wait", "--neural-upscaler-cache", "--save-globals", "--log-objects", "--dump-items", "--dump-reach", "--dump-enemy-pictures", "--level-up", "--panorama", "--game-over", "--victory", "--repair-items", "--save-screens", "--screens-every", "--screens-from", "--save-sound", "--crash-test", "--quit-after", "--quit-after-frames", "--quit-after-script", "--input", "--skip-videos-after", "--shadow-texture", "--shadow-penumbra", "--dump-shadow-map", "--shadow-debug", "--shadow-light-scale", "--scenery-detail-strength", "--scenery-light-strength", "--scenery-light-depth", "--scenery-light-debug", "--cloud-shadow-debug", "--ground-mist-debug", "--rim-light-strength", "--cloud-shadow-strength", "--god-ray-strength", "--ground-mist-strength", "--fire-quality", "--floating-dust-strength", "--object-motion-blur-strength", "--object-motion-blur-debug", "--depth-of-field-strength", "--depth-of-field-debug", "--shadow-strength", "--shadow-body", "--smooth-level", "--smooth-band-step", "--smooth-detail", "--smooth-fill", "--smooth-crease", "--smooth-method", "--smooth-steps", "--smooth-keep", "--smooth-round", "--smooth-corner", "--texture-scale", "--start-look", "--original-look", "--hardware-look-resolution", "--study-lock-fill", "--study-lock-dump", "--study-depth-fill"].iter().filter_map(|f| args.iter().position(|a| a == f).map(|i| i + 1)).collect();
    let exe = args.iter().enumerate().find(|(i, a)| !a.starts_with("--") && !option_values.contains(i)).map(|(_, a)| a.clone());
    let root = match &exe {
        Some(exe) => {
            let game = exe_folder(exe);
            game.parent().unwrap_or(&game).to_path_buf()
        }
        None => std::env::current_dir().and_then(std::fs::canonicalize).unwrap_or_default(),
    };
    let saves = value("--saves").map(std::path::PathBuf::from).unwrap_or_else(|| root.join("Saves"));
    let settings = value("--settings").map(std::path::PathBuf::from).unwrap_or_else(|| saves.join("Settings.ini"));
    (exe, root, saves, settings)
}

/// Where the neural upscaler's pictures are kept. A run in the window has the player's, whatever saves it was given: someone plays it,
/// and would wait while all is made again. Runs in the background keep to their own saves folder: they never write to the player's.
fn upscaler_cache_folder(args: &[String], root: &std::path::Path, saves: &std::path::Path) -> std::path::PathBuf {
    let has = |switch: &str| args.iter().any(|a| a == switch);
    let players = root.join("Saves");
    let own = has("--background") || has("--headless") || has("--neural-upscaler-cache") || has("--own-upscaler-cache") || !players.is_dir();
    ::settings::upscaler::folder(if own { saves } else { &players })
}

/// The folder of the exe at `exe`: its own folder, not the one a link to the exe leads to (a
/// worktree's Game/ holds links to the main checkout's files, and its settings and saves are its
/// own).
fn exe_folder(exe: &str) -> std::path::PathBuf {
    let folder = std::path::Path::new(exe).parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    std::fs::canonicalize(folder).unwrap_or_default()
}

/// The exe and the game folder: the exe given on the command line, else gorky17.exe in the
/// setting `game-folder` (from the port's root, or a full path). Stops the port with a message
/// when there is no exe there.
fn game_folder() -> (String, std::path::PathBuf) {
    let startup = STARTUP.get().expect("started in main");
    let (exe, game) = match &startup.exe {
        Some(exe) => (exe.clone(), exe_folder(exe)),
        None => {
            let folder: String = setting("--game-folder", |v| Some(v.to_string()));
            if folder.is_empty() {
                eprintln!("gorky17: fatal: no game folder chosen: choose the folder that holds gorky17.exe in the launcher (the setting game-folder)");
                std::process::exit(1);
            }
            let folder = startup.root.join(folder);
            let game = std::fs::canonicalize(&folder).unwrap_or(folder);
            (game.join("gorky17.exe").to_string_lossy().into_owned(), game)
        }
    };
    if !std::path::Path::new(&exe).is_file() {
        eprintln!("gorky17: fatal: no game at {exe} (the setting game-folder names the folder that holds gorky17.exe)");
        std::process::exit(1);
    }
    (exe, game)
}

/// What main() works out before anything else (`args`, `paths`).
struct Startup {
    args: Vec<String>,
    /// Which of `args` are the light picture's (testing/light_picture.rs; empty without it).
    light: std::ops::Range<usize>,
    /// The exe given on the command line, if any (`game_folder`).
    exe: Option<String>,
    root: std::path::PathBuf,
    saves: std::path::PathBuf,
    /// The neural upscaler's pictures (settings::upscaler).
    upscaler_cache: std::path::PathBuf,
}

static STARTUP: std::sync::OnceLock<Startup> = std::sync::OnceLock::new();

/// The exe and the game folder (`game_folder`), found before the window opens.
static GAME: std::sync::OnceLock<(String, std::path::PathBuf)> = std::sync::OnceLock::new();

/// The switches in force, without the program's name: the command line's, then the settings
/// file's (settings.rs). Every switch is read from its first place, so the command line wins.
fn args() -> impl Iterator<Item = String> {
    STARTUP.get().expect("started in main").args.iter().cloned()
}

fn startup_args() -> &'static [String] {
    &STARTUP.get().expect("started in main").args
}

/// The port's root folder (`paths`): the checkout, with `Saves/` and the port's scripts.
pub fn port_folder() -> std::path::PathBuf {
    STARTUP.get().expect("started in main").root.clone()
}

/// Where the neural upscaler's pictures are kept.
pub fn upscaler_cache() -> std::path::PathBuf {
    STARTUP.get().expect("started in main").upscaler_cache.clone()
}

/// The game folder: read-only.
pub fn game_files() -> std::path::PathBuf {
    GAME.get().expect("found in main").1.clone()
}

/// Every setting with the value in force (the command line, the settings file, the defaults),
/// as a settings file: a battle replay's `Settings.ini` (testing/battle_replay). Without the light
/// picture's, so that a replay recorded in the background looks as it should in a window.
pub fn effective_settings() -> String {
    let Startup { args, light, .. } = STARTUP.get().expect("started in main");
    settings::effective(&[&args[..light.start], &args[light.end..]].concat())
}

/// Whether the switch `name` is given (a test or study switch; settings are read with `on`).
fn flag(name: &str) -> bool {
    startup_args().iter().any(|a| a == name)
}

/// The value after the switch `name`, if given (a test or study switch; settings: `setting`).
fn value(name: &str) -> Option<String> {
    let a = startup_args();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1)).cloned()
}

/// The number after the switch `name`, if given and a number.
fn number_after(name: &str) -> Option<u32> {
    value(name).and_then(|v| v.parse().ok())
}

/// Whether the on-or-off setting `name` (`--name`) is on: the command line, then the settings
/// file, then the default (settings.rs).
fn on(name: &str) -> bool {
    settings::on(startup_args(), name)
}

/// The value setting `name` (`--name VALUE`), read by `parse`, with its default (settings.rs).
fn setting<T>(name: &str, parse: impl Fn(&str) -> Option<T>) -> T {
    settings::value(startup_args(), name, parse)
}

fn main() {
    // The settings file (settings.rs) before any switch is read: its settings are switches too.
    // A video dump (a study without the game) reads only the command line.
    let mut given = settings::with_new_names(&std::env::args().skip(1).collect::<Vec<_>>());
    let (exe, root, saves, settings) = paths(&given);
    let (mut light, mut light_args) = (Vec::new(), 0..0);
    // The upscaler's runs: as a check's, on the clock that waits for nothing, and what the game itself writes goes into the cache, not among the player's saves.
    let upscaler_cache = upscaler_cache_folder(&given, &root, &saves);
    if given.iter().any(|a| a == "--log-neural-upscaler") {
        eprintln!("gorky17: upscaler: pictures kept in {}", upscaler_cache.display());
    }
    let mut saves = saves;
    if let Some(i) = given.iter().position(|a| a == "--neural-upscaler-cache") {
        if !given.get(i + 1).is_some_and(|task| render::upscale_model::every_picture::set_task(task)) {
            eprintln!("gorky17: fatal: --neural-upscaler-cache fill, list or plan");
            std::process::exit(1);
        }
        saves = upscaler_cache.join("Run");
        given.extend(["--headless", "--deterministic", "--skip-videos", "--no-record-battles", "--no-full-loading-spinner"].map(String::from));
    }
    // --headless is a background run without the models (testing/light_picture.rs).
    if given.iter().any(|a| a == "--headless") {
        if let Some(a) = given.iter().find(|a| ["--metal", "--full-picture", "--save-screens"].contains(&a.as_str())) {
            eprintln!("gorky17: fatal: {a} needs the whole picture, which --headless doesn't draw: use --background instead");
            std::process::exit(1);
        }
        testing::light_picture::HEADLESS.store(true, Relaxed);
        given.push("--background".into());
    }
    // First: whatever goes wrong from here on is reported (its output kept from here).
    platform::mac::crash_report::start(&saves);
    platform::registry::start(saves.join("Registry.ini"), platform::files::INSTALL_FOLDER);
    if !given.iter().any(|a| a == "--dump-video") {
        // The player's file (written from the settings' definitions, with the player's values, by
        // a run in a window: background runs, the tests', never write it); a file given with
        // --settings, read as a replay's; or with --no-settings none: the original game.
        let has = |switch: &str| given.iter().any(|a| a == switch);
        let (from_file, problems) = if has("--no-settings") {
            settings::original()
        } else if has("--settings") {
            settings::read(&settings)
        } else {
            settings::player(&settings, &root.join("Settings.ini"), !has("--background"))
        };
        for problem in problems {
            eprintln!("gorky17: warning: {}: {problem}", settings.display());
        }
        if !from_file.is_empty() {
            let source = if has("--no-settings") { "--no-settings".to_string() } else { settings.display().to_string() };
            eprintln!("gorky17: from {source}: {}", from_file.join(" "));
        }
        // A background run's light picture: the command line wins over it, and it over the file.
        if has("--background") && !has("--full-picture") {
            testing::light_picture::ON.store(true, Relaxed);
            light = testing::light_picture::switches(&given);
            if testing::light_picture::headless() {
                eprintln!("gorky17: headless: no models drawn (--background draws a light picture)");
            } else {
                eprintln!("gorky17: light picture (--background; --full-picture for the player's): {}", light.join(" "));
            }
        }
        let end = given.len();
        given.extend(light.iter().cloned());
        light_args = end..given.len();
        given.extend(from_file);
    }
    STARTUP.set(Startup { args: given, light: light_args, exe, root, saves, upscaler_cache }).ok();
    // The main thread belongs to the window system; the game gets its own (window.rs).
    if flag("--fullscreen") {
        platform::mac::window::START_FULLSCREEN.store(true, Relaxed);
    }
    if flag("--windowed") {
        platform::mac::window::START_WINDOWED.store(true, Relaxed);
    }
    if flag("--background") {
        platform::mac::window::BACKGROUND.store(true, Relaxed);
    }
    // The surfaces' width (widescreen.rs), before the game makes them: a width forces one (in a
    // window too); auto takes the widest display's shape, for full screen (runs in the
    // background: 640, the original's, as with widescreen off).
    if on("--widescreen") {
        let width = setting("--widescreen-width", |v| if v == "auto" { Some(None) } else { v.parse::<u32>().ok().map(Some) });
        if let Some(w) = width {
            game::widescreen::set_width(w, true);
        } else if let Some(w) = number_after("--widescreen-surfaces") {
            // As in a window on a wide display: wide surfaces, 640 frames (tests).
            game::widescreen::set_width(w, false);
        } else if !platform::mac::window::background() {
            game::widescreen::set_width(platform::mac::window::widest_display(), false);
        }
    }
    game::widescreen::ORIGINAL_MOUSE_BOUNDS.store(!on("--wide-mouse"), Relaxed);
    game::items::item_tooltip::ORIGINAL_TOOLTIP_EDGE.store(!on("--tooltip-left-at-edge"), Relaxed);
    game::items::item_tooltip::ORIGINAL_TOOLTIP_BACK.store(!on("--tooltip-shadow"), Relaxed);
    game::items::item_badges::ORIGINAL_ITEM_BADGES.store(!on("--item-badges"), Relaxed);
    game::widescreen::ORIGINAL_SOUND_CENTRE.store(!on("--fix-positional-audio"), Relaxed);
    render::empty_locks::ORIGINAL_LOCKS.store(flag("--no-skip-empty-locks"), Relaxed);
    render::empty_locks::ORIGINAL_BORDER.store(flag("--no-skip-menu-border"), Relaxed);
    game::battle::enemy_ai::set_cache_mode(match (flag("--no-plan-cache"), flag("--check-plan-cache")) {
        (true, _) => game::battle::enemy_ai::CacheMode::Off,
        (false, true) => game::battle::enemy_ai::CacheMode::Check,
        (false, false) => game::battle::enemy_ai::CacheMode::On,
    });
    game::widescreen::wide_menu::ORIGINAL_MENU.store(!on("--wide-menu"), Relaxed);
    game::widescreen::ORIGINAL_CAMERA_CENTRE.store(!on("--centred-camera"), Relaxed);
    game::widescreen::FOLLOWED_IN_ZOOMED_ROOMS.store(!on("--floor-in-zoomed-rooms"), Relaxed);
    game::widescreen::ORIGINAL_BATTLE_SUMMARY.store(!on("--centred-battle-summary"), Relaxed);
    game::widescreen::ORIGINAL_TILE_PICKING.store(!on("--exact-tile-picking"), Relaxed);
    game::widescreen::ORIGINAL_VICTORY_TEXT.store(!on("--centred-victory-text"), Relaxed);
    game::widescreen::ORIGINAL_GAME_OVER_CURSOR.store(!on("--game-over-cursor"), Relaxed);
    game::widescreen::ORIGINAL_DIALOGUE_BOX.store(!on("--centred-dialogue-box"), Relaxed);
    game::widescreen::ORIGINAL_LEVEL_UP.store(!on("--centred-level-up"), Relaxed);
    game::widescreen::behind_inventory::ON.store(on("--location-behind-inventory"), Relaxed);
    let video_filter = setting("--video-filter", |v| ["metalfx", "metalfx-direct", "bilinear"].contains(&v).then(|| v.to_string()));
    platform::mac::display::set_video_filter(&video_filter);
    if let Some(k) = number_after("--video-prescale") {
        platform::mac::display::VIDEO_PRESCALE.store(k.clamp(1, 4), Relaxed);
    }
    let nlmeans = setting("--video-nlmeans", |v| v.parse::<f32>().ok().filter(|f| *f >= 0.0));
    platform::mac::display::VIDEO_NLMEANS.store(nlmeans.to_bits(), Relaxed);
    let detail = setting("--video-detail", |v| v.parse::<f32>().ok().filter(|f| (0.0..=1.0).contains(f)));
    platform::mac::display::VIDEO_DETAIL.store(detail.to_bits(), Relaxed);
    if flag("--log-video-waits") {
        crate::platform::mac::ffmpeg::LOG_WAITS.store(true, Relaxed);
    }
    if let Some(r) = number_after("--video-lookahead") {
        platform::mac::display::VIDEO_LOOKAHEAD.store(r.min(6), Relaxed);
    }
    platform::mac::display::VIDEO_DEBLOCK.store(setting("--video-deblock", |v| v.parse::<u32>().ok().filter(|v| *v <= 32)), Relaxed);
    platform::mac::display::VIDEO_GRAIN.store(setting("--video-grain", |v| v.parse::<u32>().ok().filter(|v| *v <= 32)), Relaxed);
    platform::mac::display::VIDEO_REMOVE_DITHER.store(on("--video-remove-dither"), Relaxed);
    platform::mac::display::ORIGINAL_VIDEO_LINES.store(!on("--enhanced-videos"), Relaxed);
    // A study that needs no game: --dump-video FILE OUT [--processed | --chroma] (testing/studies.rs), after the
    // video layer's options above.
    if let Some(i) = args().position(|a| a == "--dump-video") {
        let a: Vec<String> = args().skip(i + 1).take(2).collect();
        let [file, out] = a.as_slice() else {
            eprintln!("gorky17: --dump-video FILE OUT");
            std::process::exit(2);
        };
        match testing::studies::dump_video(file, out, flag("--processed"), flag("--chroma")) {
            Ok(text) => eprintln!("gorky17: dump-video: {file}: {text}"),
            Err(e) => {
                eprintln!("gorky17: dump-video: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    game::menus::video_skip::ORIGINAL_VIDEO_SKIP.store(!on("--easy-video-skip"), Relaxed);
    game::widescreen::ORIGINAL_TURN_TEXT.store(!on("--centred-turn-text"), Relaxed);
    game::widescreen::CENTRED_HUD.store(!on("--wide-battle-panel"), Relaxed);
    platform::mac::vsync::NO_BACKGROUND_SLOWDOWN.store(!on("--background-limit"), Relaxed);
    if on("--fps") {
        testing::fps_overlay::set_enabled(true);
    }
    if flag("--log-pacing") {
        testing::pacing::set_enabled(true);
    }
    testing::dialogue_skip::SKIP_DIALOGUES.store(flag("--skip-dialogues"), Relaxed);
    platform::mac::vsync::FORCE_LOW_POWER.store(on("--low-power"), Relaxed);
    platform::mac::vsync::FORCE_BATTERY.store(flag("--on-battery"), Relaxed);
    platform::mac::trap::DISABLED.store(!on("--confine-cursor"), Relaxed);
    platform::mac::audio::MUSIC_TOGGLE.store(on("--music-toggle"), Relaxed);
    platform::mac::window::BACKGROUND_SOUND.store(on("--background-sound"), Relaxed);
    platform::mac::audio::PAUSE_SOUND.store(on("--pause-sound"), Relaxed);
    platform::miles::FIX_MISSING.store(on("--fix-missing-sounds"), Relaxed);
    game::battle::pain_god_shrieks::ENABLED.store(on("--quieter-pain-gods"), Relaxed);
    platform::mac::audio::SOFT_MUSIC_STOP.store(on("--resume-music"), Relaxed);
    game::menus::quick_save::ENABLED.store(on("--quick-save"), Relaxed);
    if setting("--start-look", |v| Some(v == "original")) {
        render::original_look::start_live(setting("--original-look", render::original_look::Look::parse_original));
    }
    // The game draws the cursor into the picture with --deterministic or --background, so their
    // pictures hold it; --hardware-cursor forces the Mac's even then (tests).
    let hardware_cursor = flag("--hardware-cursor") || (on("--mac-cursor") && !flag("--deterministic") && !flag("--background"));
    platform::mac::cursor::HARDWARE.store(hardware_cursor, Relaxed);
    GAME.set(game_folder()).ok();
    platform::mac::window::run(game)
}

/// The game thread: loads the exe and runs it, as Windows would start it.
fn game() {
    // A light background run nobody ends would go on using a core unseen: it gets a limit of its own.
    let unlimited = render::upscale_model::every_picture::runs();
    let limit = (testing::light_picture::on() && !unlimited).then_some(testing::light_picture::LONGEST_RUN);
    if flag("--quit-with-input") {
        std::thread::spawn(|| {
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
            eprintln!("gorky17: quitting with the input's end (--quit-with-input)");
            std::process::exit(5);
        });
    }
    if let Some(seconds) = value("--quit-after").and_then(|v| v.parse::<u64>().ok()).or(limit) {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(seconds));
            eprintln!("gorky17: quitting after {seconds} s (--quit-after)");
            std::process::exit(4);
        });
    }
    let Startup { root, saves, .. } = STARTUP.get().expect("started in main");
    let (exe, game) = GAME.get().expect("found in main").clone();
    let (root, saves) = (root.clone(), saves.clone());
    // No soundtrack folder chosen: the game's own music.
    let soundtrack_folder: String = setting("--soundtrack-folder", |v| Some(v.to_string()));
    let soundtrack = game::menus::soundtrack::Soundtrack::new(
        !on("--high-quality-soundtrack") || soundtrack_folder.is_empty(),
        &root.join(soundtrack_folder),
        !on("--match-soundtrack-volume"),
    );
    let texts = game::texts::Texts::new(&game, !on("--fixed-texts"));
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
    let render_policy = setting("--render-scale", render::scale::Policy::parse);
    let bicubic = setting("--upscale-filter", |v| match v {
        "bicubic" => Some(true),
        "bilinear" => Some(false),
        _ => None,
    });
    let sharpness = setting("--upscale-sharpness", |v| v.parse::<f32>().ok().filter(|v| (0.0..=1.0).contains(v)));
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
        wide_row: render::full_colour::wide_row,
    });
    bridge::windows::memory::reserve();
    let image = bridge::windows::memory::load(&exe);
    hooks::install();
    bridge::log_continuations(flag("--log-exceptions"));
    platform::mac::cursor::TRACE.store(flag("--trace-cursor"), std::sync::atomic::Ordering::Relaxed);
    platform::mac::cursor::CHECK.store(flag("--check-cursor"), std::sync::atomic::Ordering::Relaxed);
    eprintln!("gorky17: loaded {exe} at {:#x}: entry {:#x}, {} Windows functions imported", image.base, image.entry, image.imports.len());
    let entry = image.entry;
    let tougher = on("--tougher-enemies");
    // Battle replays (testing/battle_replay): where they go, and a replay to play back.
    testing::battle_replay::configure(testing::battle_replay::Config {
        record: on("--record-battles"),
        folder: value("--replays").map(std::path::PathBuf::from).unwrap_or_else(|| match value("--saves") {
            Some(folder) => std::path::Path::new(&folder).join("Replays"),
            None => root.join("Replays"),
        }),
        keep: setting("--keep-replays", |v| v.parse().ok()),
        replay: value("--replay").map(std::path::PathBuf::from),
        from: value("--replay-from"),
        to: value("--replay-to"),
        then_play: value("--replay-then").is_some_and(|v| v == "play"),
        resync: flag("--replay-resync"),
    });
    set_state(State {
        trace: flag("--trace"),
        trace_game: flag("--trace") || flag("--trace-game"),
        test_picture: flag("--test-picture"),
        direct3d: on("--metal"),
        affine_textures: !on("--perspective-textures"),
        tick_mouse: !on("--smooth-mouse"),
        tick_camera: !on("--smooth-camera"),
        even_zoom: !on("--eased-zoom"),
        camera_return_jumps: !on("--smooth-camera-return"),
        whole_pixel_camera: flag("--whole-pixel-camera"),
        fraction_at_draw: flag("--fraction-at-draw"),
        tick_characters: !on("--smooth-characters"),
        smooth_walking: on("--smooth-walking"),
        planted_feet: on("--planted-feet"),
        guard_transitions: on("--guard-transitions"),
        object_motion_blur: on("--object-motion-blur"),
        object_motion_blur_strength: setting("--object-motion-blur-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        object_motion_blur_debug: value("--object-motion-blur-debug").and_then(|v| v.parse().ok()).unwrap_or(0),
        bloom: on("--bloom"),
        bloom_strength: setting("--bloom-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        colour_grade: on("--colour-grade"),
        colour_grade_strength: setting("--colour-grade-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        vignette: on("--vignette"),
        vignette_strength: setting("--vignette-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        effect_lights: on("--effect-lights"),
        effect_light_strength: setting("--effect-light-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        film_grain: on("--film-grain"),
        film_grain_strength: setting("--film-grain-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        depth_of_field: on("--depth-of-field"),
        depth_of_field_strength: setting("--depth-of-field-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        depth_of_field_debug: value("--depth-of-field-debug").and_then(|v| v.parse().ok()).unwrap_or(0),
        tick_brackets: !on("--smooth-brackets"),
        tick_status: !on("--smooth-status"),
        tick_effects: !on("--smooth-projectiles"),
        original_popup_slide: !on("--smooth-popups"),
        enemy_pauses: setting("--enemy-pauses", |v| v.parse().ok().filter(|v: &u32| (1..=100).contains(v))),
        turn_speed: setting("--turn-speed", |v| v.parse().ok().filter(|v: &u32| (100..=400).contains(v))),
        walk_speed: setting("--walk-speed", |v| v.parse().ok().filter(|v: &u32| (100..=200).contains(v))),
        smooth_turning: on("--smooth-turning"),
        enemy_gap: setting("--enemy-gap", |v| v.parse().ok().filter(|v: &u32| *v <= 100)),
        aggressive_enemies: on("--aggressive-enemies"),
        short_stuns: on("--short-stuns"),
        short_boss_stuns: on("--short-boss-stuns"),
        stun_gun_recharge: setting("--stun-gun-recharge", |v| v.parse().ok().filter(|v: &i32| (1..=99).contains(v))),
        medusa_stun_recharge: setting("--medusa-stun-recharge", |v| v.parse().ok().filter(|v: &i32| (1..=99).contains(v))),
        balanced_melee_damage: on("--balanced-melee-damage"),
        stronger_petrol_bottle: on("--stronger-petrol-bottle"),
        stun_resistance: on("--stun-resistance"),
        gas_antidote: on("--working-gas-antidote"),
        fix_corner_walking: on("--fix-corner-walking"),
        fix_marker_positions: on("--fix-marker-positions"),
        swap_stinger_sides: on("--swap-stinger-sides"),
        party_follows_levels: on("--party-follows-levels"),
        stun_guns: on("--stun-gun-darts"),
        loot: on("--dynamic-loot").then(|| setting("--loot-difficulty", game::items::dynamic_loot::difficulty)),
        spare_ammo: on("--spare-ammo"),
        double_hits: on("--split-double-hits"),
        missing_idles: on("--fix-missing-idles"),
        claw_lift: on("--fix-claw-lift"),
        shots_from_the_gun: on("--fix-weapon-effects"),
        boss_attack_camera: on("--fix-boss-attack-camera"),
        critical_hit_camera: on("--fix-critical-hit-camera"),
        grandma_turn: on("--fix-grandma-turn"),
        fire_combo: on("--flammable-combo"),
        flammable_fire: on("--flammable-beats-immunity"),
        soldier_gun_falloff: on("--soldier-gun-falloff"),
        uzi_hits_each_tile: on("--uzi-hits-each-tile"),
        soldier_best_shots: on("--soldier-best-shots"),
        soldier_max_distance: setting("--soldier-max-distance", |v| v.parse().ok().filter(|v: &i32| (1..=10).contains(v))),
        weapon_levels: on("--higher-weapon-levels"),
        original_death_wait: !on("--skip-death-wait"),
        simultaneous_enemies: on("--simultaneous-enemies"),
        group_camera: on("--group-camera"),
        walk_camera: on("--walk-camera"),
        select_camera: on("--select-camera"),
        immunity_messages: on("--immunity-messages"),
        enemy_health: if tougher { setting("--enemy-health", health_scale) } else { 1.0 },
        boss_health: if tougher { setting("--boss-health", health_scale) } else { 1.0 },
        terminal_health: tougher,
        enemy_damage: game::battle::enemy_damage::Table::new(
            !on("--stronger-weak-enemies"),
            setting("--enemy-damage", |v| Some((v != "built-in").then(|| v.to_string()))),
        ),
        software_zoom: !on("--sharp-zoom"),
        frame_arrows: !on("--steady-arrow-pulse"),
        whole_pixel_markers: !on("--smooth-markers"),
        dotted_square_outline: !on("--smooth-square-outline"),
        original_arrows: !on("--smooth-arrows"),
        original_shirt: !on("--smooth-mcfadden-shirt"),
        frame_shake: !on("--steady-shakes"),
        timer_flip: !on("--vsync"),
        paint_all: flag("--no-paint-changes-only"),
        original_paint_repeat: flag("--no-repeat-paint"),
        log_camera: flag("--log-camera"),
        trace_sprites: flag("--trace-sprites"),
        log_shadow: flag("--log-shadow"),
        log_meshes: flag("--log-meshes"),
        log_animations: flag("--log-animations"),
        log_smooth: flag("--log-smooth"),
        smooth_on_cpu: flag("--smooth-on-cpu"),
        study_skeleton: flag("--study-skeleton"),
        video_master_volume: on("--videos-follow-volume"),
        smooth_models: on("--smooth-models"),
        wireframe_characters: flag("--wireframe-characters"),
        smooth_shading: !flag("--no-smooth-shading"),
        smooth_loop: value("--smooth-method").as_deref() != Some("pn"),
        smooth_keep: value("--smooth-keep").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=8.0).contains(v)).unwrap_or(3.0),
        smooth_steps: value("--smooth-steps").and_then(|v| v.parse().ok()).filter(|v: &u32| (1..=3).contains(v)).unwrap_or(2),
        smooth_fill: value("--smooth-fill").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=1.0).contains(v)).unwrap_or(1.0),
        smooth_detail: value("--smooth-detail").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=100.0).contains(v)).unwrap_or(3.0),
        smooth_band_step: value("--smooth-band-step").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=90.0).contains(v)).unwrap_or(30.0),
        smooth_level: value("--smooth-level").and_then(|v| v.parse().ok()).filter(|v: &u32| (1..=8).contains(v)).unwrap_or(3),
        smooth_round: value("--smooth-round").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=0.33).contains(v)).unwrap_or(0.33),
        smooth_corner: value("--smooth-corner").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=3.0).contains(v)).unwrap_or(2.0),
        smooth_crease: value("--smooth-crease").and_then(|v| v.parse().ok()).filter(|v: &f32| (0.0..=180.0).contains(v)).unwrap_or(150.0),
        log_bridge: flag("--log-bridge"),
        log_frame_timing: flag("--log-frame-timing"),
        log_slivers: flag("--log-slivers"),
        dump_textures: value("--dump-textures").map(std::path::PathBuf::from),
        dump_scenery_depths: value("--dump-scenery-depths").map(std::path::PathBuf::from),
        scenery_pictures: value("--scenery-pictures").map(std::path::PathBuf::from),
        log_objects: value("--log-objects").and_then(|v| testing::studies::parse_range(&v)),
        original_chests: !on("--keep-chest-ammo"),
        pulsing_empty_chests: !on("--steady-empty-chests"),
        lying_weapons: on("--lying-weapons"),
        speaker_ring: !on("--hide-speaker-ring"),
        original_speaker_name: !on("--speaker-name-beside-portrait"),
        original_idle_lines: !on("--idle-lines-in-turn"),
        restored_dialogue_lines: on("--restored-dialogue-lines"),
        layered_fades: !on("--whole-fades"),
        original_party_items: !on("--items-to-leader"),
        click_cancels_aim: on("--click-cancels-aim"),
        full_loading_spinner: on("--full-loading-spinner"),
        loading_fade: on("--loading-fade"),
        live_battle_return: on("--live-battle-return"),
        item_stats: on("--item-stats"),
        real_bomb_damage: on("--real-bomb-damage"),
        turn_marks: on("--turn-marks"),
        continue_entry: on("--continue-entry"),
        trackpad_scrolling: on("--trackpad-scrolling"),
        bag_rows: on("--bag-rows"),
        new_item_transfer: on("--new-item-transfer"),
        original_span_patch: flag("--no-span-patch"),
        original_inventory: !on("--return-held-item"),
        original_console: !on("--easy-console"),
        level: value("--level"),
        load: value("--load"),
        original_item_list_switch: !on("--keep-item-list"),
        original_item_list_entries: !on("--usable-items-only"),
        original_item_order: !on("--sorted-items"),
        original_hud: !on("--panel-returns"),
        space_hides_panel_only: !on("--space-hides-interface"),
        original_item_use: !on("--keep-item-picked"),
        original_push_button: !on("--auto-heal-button"),
        original_blood: !on("--fluid-blood"),
        original_text_edges: !on("--crisp-text"),
        original_battle_font: !on("--battle-text-font"),
        original_fonts: !on("--smooth-fonts"),
        upscale_interface: on("--upscale-interface"),
        upscale_cursor: on("--upscale-cursor"),
        upscale_portraits: on("--upscale-portraits"),
        detailed_item_icons: on("--detailed-item-icons"),
        detailed_status_icons: on("--detailed-status-icons"),
        detailed_enemy_pictures: on("--detailed-enemy-pictures"),
        dump_enemy_pictures: value("--dump-enemy-pictures").map(std::path::PathBuf::from),
        upscale_whole_map: on("--upscale-whole-map"),
        full_colour: on("--full-colour"),
        deblock_scenery: on("--deblock-scenery"),
        scenery_detail: if on("--scenery-detail") { setting("--scenery-detail-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))) } else { 0.0 },
        smooth_scenery_animation: on("--smooth-scenery-animation"),
        scenery_animation_depths: on("--scenery-animation-depths"),
        original_status_label: !on("--frozen-label"),
        original_unit_info: !on("--unit-cards"),
        original_empty_attacks: !on("--refuse-empty-attacks"),
        shoot_time_bombs: on("--shoot-time-bombs"),
        original_decoy: !on("--weaker-decoy"),
        incubus_self_immunity: on("--incubus-self-immunity"),
        original_shock_end: !on("--fading-shock"),
        original_depth_lock: flag("--no-skip-depth-lock"),
        check_interface_lock: flag("--check-interface-lock"),
        shadow_texture: if on("--soft-shadows") { setting("--shadow-texture", render::shadows::resolution::parse) } else { render::shadows::resolution::ORIGINAL },
        shadow_penumbra: if on("--real-shadows") || on("--soft-shadows") { setting("--shadow-penumbra", render::shadows::penumbra::parse) } else { 0.0 },
        dump_shadow_map: value("--dump-shadow-map").map(std::path::PathBuf::from),
        shadow_maps: on("--real-shadows"),
        shadow_all_faces: flag("--shadow-all-faces"),
        game_shadow_fill: flag("--game-shadow-fill"),
        study_lock_fill: value("--study-lock-fill").and_then(|v| u16::from_str_radix(v.trim_start_matches("0x"), 16).ok()),
        study_draw_twice: flag("--study-draw-twice"),
        study_lock_dump: value("--study-lock-dump").map(std::path::PathBuf::from),
        study_depth_fill: value("--study-depth-fill").and_then(|v| u16::from_str_radix(v.trim_start_matches("0x"), 16).ok()),
        profile_shadows: flag("--profile-shadows"),
        shadow_strength: setting("--shadow-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        shadow_body: setting("--shadow-body", |v| v.parse().ok().filter(|v: &f32| (0.0..=1.0).contains(v))),
        shadow_debug: value("--shadow-debug").and_then(|v| v.parse().ok()).unwrap_or(0),
        scenery_light: on("--scenery-light"),
        scenery_light_strength: setting("--scenery-light-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=1.0).contains(v))),
        scenery_light_depth: value("--scenery-light-depth").and_then(|v| v.parse().ok()).filter(|v: &f32| *v > 0.0).unwrap_or(0.05),
        flame_behind_characters: on("--flame-behind-characters"),
        volumetric_fire: on("--volumetric-fire"),
        explosion_embers: on("--explosion-embers"),
        fire_embers: on("--fire-embers"),
        explosion_fires: on("--explosion-fires"),
        flamethrower_fires: on("--flamethrower-fires"),
        fire_quality: setting("--fire-quality", render::fire::Quality::parse),
        log_fire: flag("--log-fire"),
        model_light: on("--model-light"),
        model_light_strength: setting("--model-light-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        model_light_debug: value("--model-light-debug").and_then(|v| v.parse().ok()).unwrap_or(0),
        model_materials: on("--model-materials"),
        model_materials_strength: setting("--model-materials-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        place_colour: on("--place-colour"),
        place_colour_strength: setting("--place-colour-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=1.5).contains(v))),
        rim_light: on("--rim-light"),
        rim_light_strength: setting("--rim-light-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        cloud_shadows: on("--cloud-shadows"),
        cloud_shadow_strength: setting("--cloud-shadow-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        god_rays: on("--god-rays"),
        god_ray_strength: setting("--god-ray-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        cloud_shadow_debug: value("--cloud-shadow-debug").and_then(|v| v.parse().ok()).unwrap_or(0),
        ground_mist: on("--ground-mist"),
        ground_mist_strength: setting("--ground-mist-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        ground_mist_debug: value("--ground-mist-debug").and_then(|v| v.parse().ok()).unwrap_or(0),
        scorch_marks: on("--scorch-marks"),
        floating_dust: on("--floating-dust"),
        floating_dust_strength: setting("--floating-dust-strength", |v| v.parse().ok().filter(|v: &f32| (0.0..=2.0).contains(v))),
        scenery_light_debug: value("--scenery-light-debug").and_then(|v| v.parse().ok()).unwrap_or(0),
        shadow_light_scale: value("--shadow-light-scale").and_then(|v| v.parse().ok()).filter(|v: &u32| (1..=4).contains(v)).unwrap_or(2),
        texture_scale: if on("--upscale-textures") { setting("--texture-scale", |v| v.parse().ok().filter(|v: &u32| [1, 2, 4].contains(v))) } else { 1 },
        original_look: setting("--original-look", render::original_look::Look::parse_original),
        hardware_look_height: setting("--hardware-look-resolution", |v| v.split_once('x')?.1.parse().ok()),
        direct3d_scale: value("--metal-scale").and_then(|v| v.parse().ok()).filter(|v: &f32| (1.0..=8.0).contains(v)),
        smaa: on("--smaa"),
        msaa: setting("--msaa", |v| v.parse().ok().filter(|v: &u32| [1, 2, 4, 8].contains(v))),
        battery_msaa: setting("--battery-msaa", |v| v.parse().ok().filter(|v: &u32| [1, 2, 4, 8].contains(v))),
        filter: setting("--filter", |v| match v {
            "metalfx" => Some(render::renderer::Filter::MetalFx),
            "smooth" => Some(render::renderer::Filter::Smooth),
            "sharp" => Some(render::renderer::Filter::Sharp),
            _ => None,
        }),
        find_pixels: value("--find-pixels").and_then(|v| testing::studies::parse(&v)),
        save_globals: value("--save-globals").and_then(|v| testing::studies::parse_globals(&v)),
        dump_items: value("--dump-items").map(|v| testing::studies::parse_frames(&v)).unwrap_or_default(),
        dump_reach: value("--dump-reach").map(|v| testing::studies::parse_frames(&v)).unwrap_or_default(),
        level_up: value("--level-up").map(|v| testing::studies::parse_frames(&v)).unwrap_or_default(),
        panorama: value("--panorama").map(|v| testing::studies::parse_frames(&v)).unwrap_or_default(),
        game_over: value("--game-over").map(|v| testing::studies::parse_frames(&v)).unwrap_or_default(),
        victory: value("--victory").map(|v| testing::studies::parse_frames(&v)).unwrap_or_default(),
        repair_items: value("--repair-items").map(|v| testing::save_repair::parse(&v).unwrap_or_else(|| panic!("--repair-items: cannot read {v:?}"))),
        save_screens: value("--save-screens").map(std::path::PathBuf::from),
        screens_every: value("--screens-every").and_then(|v| v.parse().ok()).filter(|&n| n > 0).unwrap_or(500),
        screens_from: value("--screens-from").and_then(|v| v.parse().ok()).unwrap_or(0),
        quit_after_frames: value("--quit-after-frames").and_then(|v| v.parse().ok()),
        quit_after_script: value("--quit-after-script").and_then(|v| v.parse().ok()),
        crash_test: value("--crash-test").filter(|k| ["panic", "fault", "fatal", "native", "abort"].contains(&k.as_str())),
        save_sound: value("--save-sound").map(std::path::PathBuf::from),
        skip_videos_after: if on("--skip-videos") { Some(std::time::Duration::ZERO) } else { value("--skip-videos-after").and_then(|v| v.parse::<f64>().ok()).filter(|s| *s >= 0.0).map(std::time::Duration::from_secs_f64) },
        stop_at_winmain: flag("--stop-at-winmain"),
        k32: platform::kernel32::Kernel32::new(),
        files: {
            platform::files::move_old_saves(&saves);
            for line in save_file::convert_loose(&saves) {
                eprintln!("gorky17: {line}");
            }
            let mut files = platform::files::Files::new(game, saves);
            if on("--skip-intro-videos") || on("--skip-videos") {
                files.hidden = platform::files::INTRO_VIDEOS.to_vec();
            }
            files
        },
        clock: platform::clock::Clock::new(
            flag("--deterministic"),
            number_after("--refresh-rate").map(u64::from).filter(|n| (1..=platform::clock::MOST_REFRESH_HZ).contains(n)).unwrap_or(if testing::light_picture::on() {
                testing::light_picture::REFRESH_HZ
            } else {
                platform::clock::REFRESH_HZ
            }),
        ),
        frame_at: None,
        user32: platform::user32::User32::with_script(script),
        ddraw: platform::ddraw::DirectDraw::default(),
        ole32: platform::ole32::Ole32::default(),
        amstream: platform::amstream::AmStream::default(),
        miles: platform::miles::Miles::default(),
        soundtrack,
        resume_music: game::menus::resume_music::ResumeMusic::new(on("--resume-music")),
        texts,
    });
    if state().bag_rows {
        game::items::bag_rows::arrange();
    }

    game::menus::console::check_level(flag("--level"));

    set_up_upscaler();
    render::status_icons::start();
    render::cursors::start();
    render::upscale_model::from_launch::start();

    // The first thread: data block and stack; then the entry point, as if called.
    let result = bridge::windows::run_program(entry, bridge::windows::memory::MAIN_THREAD);
    eprintln!("gorky17: the entry point returned (eax = {result:#x})");
}
