//! The location screen (screen 1): changing location, the loading screen, drawing a frame, the caption.

use bridge_macros::{game_function, game_struct};
use crate::{Caller, GameStr, Var};
use crate::characters::WalkRegion;
use crate::sprites::SpriteSet;
use crate::value::fixed;
use crate::world::WorldObject;

/// The object the location is drawing: location_frame sets it in its main pass (only with shadows on); the late pass (statuses, a dying enemy's fade-out) leaves the main pass's last.
pub const DRAWING_OBJECT: Var<Option<WorldObject>> = Var::at(0x0059_2868);

/// A level: the object a location's or battle's .lev file makes (object_load), with its script.
#[game_struct]
pub struct Level {
    /// Points at its script variable bossmonsterLevel: 1 in the battles the game counts as boss
    /// fights (their .lev's init sets it; change_location then plays boss music), else 0.
    #[at(0x394)]
    boss_battle: Option<Var<i32>>,
}

impl Level {
    /// The level as a world object (its script).
    pub fn object(self) -> WorldObject {
        WorldObject(self.0)
    }
}

/// A background sprite (.ba, .aba: classes 0x50b6f8, 0x50b7bc, world objects): animated scenery
/// the location draws on the CPU into its background's colours and depths
/// (`background_sprite_draw`, `background_sprite_draw_depths`).
#[game_struct]
pub struct BackgroundSprite {
    /// Counts up to BACKGROUND_SPRITE_PERIOD: then its next frame shows.
    #[at(0x2d8)]
    counted: u32,
    /// Not 0 while it is not drawn, neither its colours nor its depths.
    #[at(0x2dc)]
    hidden: u8,
    /// Its colours' sprite set (.spr); drawn only while it has frames.
    #[at(0x2e0)]
    sprites: Option<SpriteSet>,
    /// Its depths' sprite set (.spz), the same frames' depths.
    #[at(0x2e4)]
    depth_sprites: Option<SpriteSet>,
    /// Points at its map point's x (`draw_sprite_frame_at`'s x).
    #[at(0x2e8)]
    x: Option<Var<i32>>,
    /// Points at its map point's y.
    #[at(0x2ec)]
    y: Option<Var<i32>>,
    /// Points at the frame it shows.
    #[at(0x2f0)]
    frame: Option<Var<u32>>,
    /// Points at what each tick adds to `counted`.
    #[at(0x2f4)]
    rate: Option<Var<u32>>,
}

/// How far a background sprite's `counted` goes until its next frame shows.
pub const BACKGROUND_SPRITE_PERIOD: Var<u32> = Var::at(0x0051_c7bc);

/// Not 0 while the cutscene letterbox is on (PANORAMA_ON; location_mode_draw draws its bars).
pub const PANORAMA_ON: Var<u32> = Var::at(0x0064_eb14);
/// The letterbox bars' height in rows (the setting gui_panorama_height, read at start).
pub const PANORAMA_HEIGHT: Var<u32> = Var::at(0x0064_eafc);

/// The loading animation's frame counter: loading_animation_thread adds one every 20 ms and shows frame counter % LOADING_FRAMES.
pub const LOADING_COUNTER: Var<u32> = Var::at(0x0054_c794);
/// The loaded loading animation's frame count (0 if none).
pub const LOADING_FRAMES: Var<u32> = Var::at(0x0054_c530);
/// The loaded loading animation (0 if none).
pub const LOADING_ANIMATION: Var<u32> = Var::at(0x0054_c528);
/// The loading animation's sprite set, held in place here (loading_animation_thread draws from it): LOADING_ANIMATION is its first field, LOADING_FRAMES its frame count, LOADING_FRAME_TABLE its frame table.
pub const LOADING_SPRITES: SpriteSet = SpriteSet(fixed(0x0054_c528));
/// The loading animation's frames' table: its first frame's size.
pub const LOADING_FRAME_TABLE: Var<Option<SpriteFrameSize>> = Var::at(0x0054_c534);

/// A sprite frame's entry: its size (+4: the width in the low 15 bits, the height in the high 16).
#[game_struct]
pub struct SpriteFrameSize {
    #[at(0x4)]
    size: u32,
}

/// draw_screen's call of location_frame_thunk (the fades between locations call it too).
pub const LOCATION_FRAME_FROM_DRAW_SCREEN: Caller = Caller(0x0040_5e46);
/// True while loading_animation_thread is alive.
pub const LOADING_THREAD_ALIVE: Var<bool> = Var::at(0x0054_c790);
/// True while loading_animation_thread may draw (the loading functions switch it off and on).
pub const LOADING_DRAWING: Var<bool> = Var::at(0x0054_c78b);

/// Stops a running loading animation, then starts loading_animation_thread (CreateThread, 64 KB stack).
#[game_function(0x0041_0ef0, cdecl, sure, hook = replace)]
pub fn start_loading_animation();

/// The loading screen's thread: every 20 ms draws the next picture onto the screen (lock_screen) until stopped.
#[game_function(0x0041_0f50, untyped, sure)]
pub fn loading_animation_thread();

/// Tells loading_animation_thread to stop (0x54c78d) and waits with Sleep(0) until it has.
#[game_function(0x0041_10a0, cdecl, sure, hook = replace)]
pub fn stop_loading_animation();

/// Loads a location's data (change_location, f_00411940): maps its sprite pack `sprite_path` (`C:\GORKY17\dat\<folder>\sprite.dat`) into `pack` through the hard-disk cache of r-files (`dat\r1.dat` to `r7.dat`, each ending in 300 bytes naming the pack it holds, `cache_name`: `dat\<folder>\sprite.kdt`; a pack none holds is copied into the least recently used one big enough, whose order the registry's `rlist` keeps), converts it when its pixel format (its entry `1.bin`) is not the screen's, then sets up the location; hooked (files.rs: the r-files show the pack itself).
#[game_function(0x0041_dca0, cdecl, sure, hook = replace)]
pub fn location_data_load(pack: u32, cache_name: Option<GameStr>, sprite_path: Option<GameStr>, a: u32, b: u32, c: u32) -> u32;

/// (name, unused, 0 or 1): leaves the location for the folder `name` of dat/ (none: the start of a new game, new_game_start) (a squeeze transition with a spinning sprite, a fade), shows the loading screen while the next one loads, then shows it at once. From a battle to a location outside battle there is no loading screen: it cross-fades from one to the other (chosen by the names; the second argument is overwritten). Entering a battle (a name of more than 5 characters with "__" at its third, `NN__name`) from a loaded location outside battle first saves the game as `SaveGame\battle.sav`, titled with the battle's name; hooked (battle_replay).
#[game_function(0x0041_f090, cdecl, sure, hook = replace)]
pub fn change_location(name: Option<GameStr>, a: u32, b: u32);

/// Every tick (from camera_keys): with the debug flag 0x54c466 (command-line switch anch760722), key 0x73 (S) and key 0x6c (L) with key 0x84 held save and load game1.sav, keys 0x68/0x6a zoom to 1x/2x; then the location's tick (zoom_step, camera_build_projection, actors); hooked (quick_save.rs) to carry out F5/F9 requests first.
#[game_function(0x0042_01d0, cdecl, sure, hook = replace)]
pub fn debug_keys_update();

/// Draws a location frame (draw_screen's screen 1, battles too): screen shake (while the counter 0x59286c is not 0: saves the camera, sets the no-clamp flag 0x59283d, adds rand()%6, or %4 from 10 down, to x and y; afterwards puts them back and takes one from the counter), camera set-up, actors, drawing.
#[game_function(0x0042_05b0, untyped, sure)]
pub fn location_frame();

/// Thiscall, a level's drawing (vtable +0x54): with the camera's no-clamp flag (CAMERA_UNCLAMPED) set, white lines between the level's three reference points on the floor (pointers at +0x2d0 to +0x2f0 to their x, y, z), a developers' aid; hooked never to draw.
#[game_function(0x0042_1af0, thiscall, sure, hook = replace)]
pub fn reference_triangle_draw(this: u32);

/// Jumps to location_frame (draw_screen's screen 1; the fades call it too); hooked (widescreen.rs).
#[game_function(0x0042_da80, cdecl, sure, hook = replace)]
pub fn location_frame_thunk();

/// Stretches one row of 16-bit pixels, nearest neighbour, `width` pixels wide (16.16), moving `step` (16.16) through `from` a pixel (draw_background_scaled's rows, the squeeze's of change_location); hooked to know the squeeze's.
#[game_function(0x0042_fd10, fastcall, sure, hook = replace)]
pub fn stretch_row(to: u32, from: u32, width: u32, step: u32);

/// Draws the location's background into the locked target stretched by the camera's scale (+0x54), row by row with stretch_row: the zoom on the CPU at 640x480 (whenever the hardware zoom is not drawing).
#[game_function(0x0042_ff30, untyped, sure)]
pub fn draw_background_scaled();

/// The location caption's pictures (intro.spr, 640x40 opaque black strips with the text in them, a frame for each caption), loaded by signature_show.
pub const SIGNATURE_SPRITES: Var<Option<SpriteSet>> = Var::at(0x0065_1cd4);
/// The caption's frame (signature_show's n).
pub const SIGNATURE_FRAME: Var<i32> = Var::at(0x0065_1cdc);
/// When signature_show showed the caption (`seconds`).
pub const SIGNATURE_START: Var<f32> = Var::at(0x0064_ead8);

/// Shows the location caption (the Signature command): frame n of intro.spr (loaded once into 0x651cd4) at 0x651cdc, sets 0x651cd8 and the start time.
#[game_function(0x0045_a960, untyped, guess)]
pub fn signature_show();

/// Ends the location caption: clears 0x651cb4 and 0x651cd8 and releases intro.spr when its count reaches 0.
#[game_function(0x0045_a9b0, untyped, guess)]
pub fn signature_hide();

/// The caption's picture (f_0045aa70, at the end of location_frame): draws intro.spr's frame at x 0, y 440 while 2 to 8 seconds have passed since signature_show; signature_draw then lays its fading quad over it.
#[game_function(0x0045_aa70, cdecl, guess)]
pub fn signature_picture_draw();

/// The location caption's translucent black rectangle (draw_rect_quad) at x 0, y 440, the size of intro.spr's frame n, while 0x651cd8 is set: opacity 1 to 0 from 2 to 3 seconds after signature_show (the caption fades in), none until 7, then 0 to 1 until 8 (it fades out); from f_0045ac90 at the end of location_frame.
#[game_function(0x0045_aad0, untyped, guess)]
pub fn signature_draw();

/// location_frame's last step: the current mode's draw (CURRENT_MODE, vtable +8; the level-up popup draws here) and, while 0x64eb14 is set (PANORAMA_ON), the cutscene letterbox: black bars 640 wide at the top and bottom, 0x64eafc rows; widened by width patches; hooked (attack_cards.rs).
#[game_function(0x0045_ac10, cdecl, sure, hook = replace)]
pub fn location_mode_draw();

/// location_frame, as its 3D scene starts: the current mode's (CURRENT_MODE) vtable +0xc.
#[game_function(0x0045_ac70, cdecl, guess)]
pub fn location_mode_scene_start();

/// location_frame's 3D scene, after the objects: the current mode's vtable +0x10.
#[game_function(0x0045_ac80, cdecl, guess)]
pub fn location_mode_scene_draw();

/// location_frame's end, in a scene of its own while 0x651cb4 is set: f_0045aad0, then the current mode's vtable +0x14.
#[game_function(0x0045_ac90, cdecl, guess)]
pub fn location_mode_overlay_draw();

/// A looping background sprite's tick (vtable +0x24 of the .ba class 0x50b6f8; the .aba's, which can also stop and run backwards, is f_004b41f0): counts to its next frame, wrapping round, and runs its script's handlers for a frame and for the end of a round.
#[game_function(0x004b_3c50, untyped, sure)]
pub fn background_sprite_update();

/// A background sprite's depths (vtable +0x3c of the .ba and .aba classes 0x50b6f8, 0x50b7bc: animated scenery drawn on the CPU, unless hidden, its frame modulo the count of the .spz set +0x2e4 at pos_x, pos_y +0x2e8 through draw_sprite_frame_at, overwriting the scenery's depths in its opaque pixels); location_frame's depth pass calls it for each enabled object. Every other class's slot is empty; hooked (sprite_depths.rs).
#[game_function(0x004b_3ff0, thiscall, sure, hook = replace)]
pub fn background_sprite_draw_depths(this: BackgroundSprite);

/// A background sprite's colours (vtable +0x40 of the same classes): unless hidden, its frame of the .spr set (if it has frames), the same way, over the scenery's colours; reads neither the picture nor the Z-buffer; not reached while background_plane.rs draws it on the GPU instead.
#[game_function(0x004b_4040, thiscall, sure)]
pub fn background_sprite_draw(this: BackgroundSprite);

/// Thiscall: the constructor of a level (class 0x50b888, for a .lev: object_load, f_00473cd0; not run by loading a save or entering the port): binds its script variables to the fields from +0x390, bossmonsterLevel at +0x394; the level's objects are made after it, and its first tick comes once they all are; hooked (enemy_health.rs).
#[game_function(0x004b_4620, untyped, sure, hook = entry)]
pub fn level_init();

/// Thiscall: an active area's setup (vtable +0x20), once, as its location is entered for the first time: runs its script's `init`, finds its region by the name in its script (or a default) and takes its point from it; loads the marker's picture. Never run for an area made from a save.
#[game_function(0x004b_d360, untyped, sure)]
pub fn active_area_init();

/// An active area's refresh (vtable +0x8c), each time its location is entered or loaded from a save: finds its region again by name, but leaves its point; hooked (marker_positions.rs).
#[game_function(0x004b_d4f0, thiscall, sure, hook = replace)]
pub fn active_area_refresh(this: ActiveArea);

/// Tick of an active area (class 0x50e118, a place in a location to examine or use, or an exit: its script's funcID, isLevelSwitch, noHint, noExamine): every 10 ticks shows its marker (+0x2e8) while a hero stands within 250 units of its point (+0x2e0, +0x2e4, map pixels); hidden when its script says so or while 0x45bf90 answers yes.
#[game_function(0x004b_d510, untyped, guess)]
pub fn active_area_update();

/// Late draw of an active area: sets AREA_MARKER_PULSE from the clock (QueryPerformanceCounter), then while its marker shows, strzalki.3df (four arrows pointing in) centred on its point less the camera, whole pixels wide and high (the pulse times AREA_MARKER_SIZE, truncated), dimmer as it grows, through draw_sprite (AREA_MARKER_SPRITE); area_markers.rs; hooked (bare_screen.rs).
#[game_function(0x004b_d640, thiscall, sure, hook = replace)]
pub fn active_area_draw(this: ActiveArea);

/// An active area (class 0x50e118): a place in a location to examine or use, or an exit.
#[game_struct]
pub struct ActiveArea {
    /// Its marker's point on the map, in pixels; set only by its setup, and not kept in saves.
    #[at(0x2e0)]
    x: i32,
    #[at(0x2e4)]
    y: i32,
    /// Its region, found by name.
    #[at(0x2f0)]
    region: Option<WalkRegion>,
}

/// The active areas' marker pulse: (sin(seconds × a rate set at start) + 1) / 2 lifted into 0.5..1, set by every active_area_draw.
pub const AREA_MARKER_PULSE: Var<f32> = Var::at(0x0052_b66c);
/// The markers' largest size in pixels (a constant, 35): the drawn size is AREA_MARKER_PULSE times it.
pub const AREA_MARKER_SIZE: Var<f32> = Var::at(0x0050_e1e0);
/// active_area_draw's call of draw_sprite for the marker.
pub const AREA_MARKER_SPRITE: Caller = Caller(0x004b_d738);
