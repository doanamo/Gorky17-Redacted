//! The camera: position, zoom, projection, scrolling, glides and eases, the screen shake.

use bridge_macros::{game_function, game_struct};
use crate::Var;
use crate::value::fixed;
use crate::{Caller, GameStr};
use crate::renderer::Pixels;
use crate::world::Point;

/// The x the camera's follow code subtracts from a point to put it in the screen's middle
/// (320.0; read only by the follow, centre and ease functions).
pub const CAMERA_CENTRE_X: Var<f32> = Var::at(0x0050_8e34);
/// How far the camera may scroll below the map's bottom (50 rows: the map ends under the
/// panel's lowest part), while CAMERA_BELOW_MAP_ON is set (the panel shown).
pub const CAMERA_BELOW_MAP: Var<i32> = Var::at(0x0051_f668);
pub const CAMERA_BELOW_MAP_ON: Var<bool> = Var::at(0x0063_bc6c);
/// The scriptlet runner's camera jump (camera_move_to to an object's middle - 320).
pub const SCRIPTLET_CAMERA_JUMP: Caller = Caller(0x0047_8cfb);
/// `camera_follow`'s move (camera_move_to to its eased point: a sixth of the way a tick to the
/// unit's point minus 320 and 230, the y capped at the map's height plus the rows under the panel
/// minus 480).
pub const FOLLOW_CAMERA_MOVE: Caller = Caller(0x0045_c155);
/// `camera_centre_unit`'s and `camera_centre_party`'s moves (camera_move_to to the point minus the
/// screen's centre).
pub const CENTRE_UNIT_CAMERA_MOVE: Caller = Caller(0x0045_bb3f);
pub const CENTRE_PARTY_CAMERA_MOVE: Caller = Caller(0x0045_bcdd);
/// The scriptlet command GUI_NORMAL's `return_control`: a cutscene gives the player control again.
pub const CUTSCENE_RETURN_CONTROL: Caller = Caller(0x0047_6c23);

/// A camera glide (a script's camera move), moved by `camera_glide_update` once per tick.
#[game_struct]
pub struct CameraGlide {
    /// Where the camera goes, and where it was when the glide started.
    #[at(0x2d0)]
    goal_x: i32,
    #[at(0x2d4)]
    goal_y: i32,
    #[at(0x2d8)]
    start_x: f32,
    #[at(0x2dc)]
    start_y: f32,
    /// The glide's time (1/15 at the start) and what each tick adds (1/15).
    #[at(0x2e0)]
    progress: f32,
    #[at(0x2e4)]
    step: f32,
}

/// A DOLLY's camera move (`dolly_start`), moved by `zoom_step` once per tick while
/// CAMERA_DOLLY_ON is set: `progress` goes up by `step` and the camera goes to
/// start × (1 − progress) + goal × progress, each axis truncated (camera_move_to); past 1 it
/// stops at 1, on the goal. The fields stay after the move.
#[game_struct]
pub struct CameraDolly {
    /// The progress added per tick: 1 / (0.3 × the script's time in hundredths of a second).
    #[at(0x0)]
    step: f32,
    #[at(0x4)]
    progress: f32,
    /// Where the camera was when the move started, and where it goes (the point minus half the screen).
    #[at(0x8)]
    start_x: i32,
    #[at(0xc)]
    start_y: i32,
    #[at(0x10)]
    goal_x: i32,
    #[at(0x14)]
    goal_y: i32,
}
pub const CAMERA_DOLLY: CameraDolly = CameraDolly(fixed(0x0059_2768));
/// Set by `dolly_start`, cleared by `zoom_step` at the goal: a DOLLY's move that is not finished.
/// One dropped on the way (SCRIPT_CAMERA cleared) leaves it set; see `dolly_moves`.
pub const CAMERA_DOLLY_ON: Var<i32> = Var::at(0x0059_284c);
/// Not 0 while a script or an attack has the camera: the scriptlet commands AUTOCAMERA_OFF and
/// AUTOCAMERA_ON set and clear it, as does `unit_action_start`; the end of the last scriptlet
/// clears it. `zoom_step` moves a DOLLY only while it is set, and the walk's follow waits for it.
pub const SCRIPT_CAMERA: Var<u8> = Var::at(0x0065_1cac);

/// Whether `zoom_step` moves the camera along a DOLLY.
pub fn dolly_moves() -> bool {
    CAMERA_DOLLY_ON.get() != 0 && SCRIPT_CAMERA.get() != 0
}

/// `Camera::background_kind` when the background is one whole picture (a decoded .jpg): its
/// rows `map_width` pixels apart. Any other value is the .bkg file's own type word, and the
/// background is drawn as its pieces.
pub const WHOLE_BACKGROUND: u32 = 0x457;

/// One piece of a background drawn in pieces (a .bkg: mostly 256 × 256): where it lies in the
/// map, its size, and where its pixels start (rows `width` pixels apart) after the file's start.
#[game_struct]
pub struct BackgroundPiece {
    #[at(0x0)]
    x: i32,
    #[at(0x4)]
    y: i32,
    #[at(0x8)]
    width: i32,
    #[at(0xc)]
    height: i32,
    #[at(0x10)]
    offset: u32,
}

/// A background's pieces, one after another.
#[game_struct]
pub struct BackgroundPieces {
    #[at(0x0, stride = 0x14)]
    piece: [BackgroundPiece],
}

/// The camera (one object): the view's scale and place in the map, and the map's size.
#[game_struct]
pub struct Camera {
    /// The location's background (scenery colours, RGB 565, the map's size; `f_00430310` loads
    /// it from the location's `background\` .jpg or .bkg and nothing changes it until the next
    /// location): one whole picture when `background_kind` is WHOLE_BACKGROUND, else
    /// `background_piece_count` pieces in `background_pieces`, their pixels after
    /// `background_file`. The depth picture is laid out the same way (`depths`).
    #[at(0x18)]
    background: Option<Pixels>,
    #[at(0x1c)]
    background_kind: u32,
    #[at(0x20)]
    background_piece_count: i32,
    #[at(0x24)]
    background_pieces: Option<BackgroundPieces>,
    #[at(0x28)]
    background_file: Option<Pixels>,
    /// The background's depth picture, laid out as the colours (fields 0x18 to 0x28).
    #[at(0x2c)]
    depths: Option<Pixels>,
    #[at(0x30)]
    depths_kind: u32,
    #[at(0x34)]
    depth_piece_count: i32,
    #[at(0x38)]
    depth_pieces: Option<BackgroundPieces>,
    #[at(0x3c)]
    depths_file: Option<Pixels>,
    /// Not 0: the background's blit (`camera_blit`) also clips each row to a span of its own
    /// (8 bytes a row); location_frame clears it before each frame's colours.
    #[at(0x40)]
    row_spans: u32,
    /// Its own zoom buffer (640 x 480 in the original): the frame is drawn there while zoomed.
    #[at(0x44)]
    zoom_buffer: Option<Pixels>,
    /// Set while it draws into its zoom buffer.
    #[at(0x48)]
    drawing_zoomed: bool,
    /// The pitch of what it draws into.
    #[at(0x4c)]
    pitch: u32,
    /// What the 2D drawing writes into: the render target's pixels, or the zoom buffer.
    #[at(0x50)]
    target: Option<Pixels>,
    /// The scale the frame is drawn at: the zoom (1.0 to 2.0; more for a narrow battle zoomed to fit).
    #[at(0x54)]
    scale: f32,
    /// The view's top left in the map, in whole pixels (`camera_move_to` clamps it to the map).
    #[at(0x58)]
    x: i32,
    #[at(0x5c)]
    y: i32,
    /// The view's size in map pixels (the screen's divided by the scale).
    #[at(0x60)]
    view_width: i32,
    #[at(0x64)]
    view_height: i32,
    /// The map's size.
    #[at(0x68)]
    map_width: i32,
    #[at(0x6c)]
    map_height: i32,
    /// The clip rectangle the 2D drawing (sprites) obeys, inclusive.
    #[at(0x70)]
    clip_left: i32,
    #[at(0x74)]
    clip_top: i32,
    #[at(0x78)]
    clip_right: i32,
    #[at(0x7c)]
    clip_bottom: i32,
    /// The first byte of the background's name as last loaded (a string): `camera_load_background`
    /// loads nothing when given this name again, keeping its pictures' pointers.
    #[at(0x80)]
    background_name: u8,
}

pub const CAMERA: Camera = Camera(fixed(0x0054_c100));
/// The zoom (1.0 to 2.0), moved toward ZOOM_TARGET once per tick by `zoom_step`; `location_frame` gives it to the camera's scale every frame.
pub const ZOOM: Var<f32> = Var::at(0x0051_eccc);
/// The scale words camera_build_projection uses (the last is ZOOM).
#[game_struct]
pub struct ViewScales {
    #[at(0x0)]
    scale: [f32],
}
pub const VIEW_SCALES: ViewScales = ViewScales(fixed(0x0051_ecc0));

/// The 3D camera of camera_build_projection's perspective branch.
#[game_struct]
pub struct View3d {
    /// What the picture's height is stretched by (1: square pixels).
    #[at(0x4)]
    aspect: f32,
    /// Across the whole map's width, in degrees.
    #[at(0x14)]
    field_of_view: f32,
    /// Both points in WORLD_TRANSFORM's space, stored z, y, x.
    #[at(0x18, inline)]
    target: Point,
    #[at(0x24, inline)]
    eye: Point,
    #[at(0x34)]
    roll: f32,
}
pub const VIEW_3D: View3d = View3d(fixed(0x005a_5b50));
/// Where the zoom is going (`zoom_to`).
pub const ZOOM_TARGET: Var<f32> = Var::at(0x0051_dff0);
/// How far the zoom goes toward ZOOM_TARGET each tick (`zoom_to`).
pub const ZOOM_STEP: Var<f32> = Var::at(0x0059_2848);
/// The screen shake's counter (`shake_start`): `location_frame` shakes while it is not 0 and takes one off per drawn frame.
pub const SHAKE_COUNTER: Var<u32> = Var::at(0x0059_286c);
/// Non-zero while the camera may go past the map's edges (`location_frame` sets it while it shakes); it also shows `reference_triangle_draw`'s lines, hooked away.
pub const CAMERA_UNCLAMPED: Var<u8> = Var::at(0x0059_283d);

/// Per tick: moves the zoom (0x51eccc) toward its target (0x51dff0) by the step (0x592848) and sets the camera's scale to it; also moves a DOLLY's camera (CAMERA_DOLLY, whole pixels) while SCRIPT_CAMERA is set; hooked (critical_hit_camera.rs, walk_camera.rs).
#[game_function(0x0041_fe80, cdecl, sure, hook = replace)]
pub fn zoom_step();

/// Starts a DOLLY's camera move (CAMERA_DOLLY) to a map point (x, y; the camera goes to it minus half the screen) with a progress step per tick (at least 0.001; 1 is a jump on the next tick); the scriptlet command DOLLY(point, time, zoom) calls it.
#[game_function(0x0041_ffb0, cdecl, sure)]
pub fn dolly_start(x: i32, y: i32, step: f32);

/// Starts a zoom: target clamped to 1.0-2.0 (0x51dff0) and step per tick (0x592848); the scriptlet command ZOOM (percent 100-200) and debug keys call it.
#[game_function(0x0042_0030, cdecl, sure, hook = replace)]
pub fn zoom_to(target: f32, step: f32);

/// Sets the screen shake's counter 0x59286c (its one argument, in drawn frames); called by the scriptlet command EARTHQUAKE (run_scriptlet_command) and attack kind 27 (attack_effect_start, attack_sq_life).
#[game_function(0x0042_05a0, untyped, sure)]
pub fn shake_start();

/// The 3D projection from the camera's whole-pixel position (0x54c158) and scale; called after every camera move.
#[game_function(0x0042_cf60, cdecl, guess)]
pub fn camera_build_projection();

/// Moves the camera with keys (key state f_00404220) through camera_move_to.
#[game_function(0x0042_d870, untyped, guess)]
pub fn camera_keys();

/// Camera object 0x54c100: visible rectangle from the screen size and scale (+0x54, float), clamps the position (+0x58/+0x5c).
#[game_function(0x0043_0070, thiscall, guess, hook = replace)]
pub fn camera_update_view(this: Camera, clamp: u32);

/// Camera object 0x54c100 (this): sets its position (+0x58 x, +0x5c y, whole pixels) clamped to the map, then camera_build_projection.
#[game_function(0x0043_0200, thiscall, sure, hook = replace)]
pub fn camera_move_to(this: Camera, x: i32, y: i32);

/// Sets the camera's scale (the zoom) and calls camera_update_view, which clamps the position when `clamp` is not 0.
#[game_function(0x0043_02b0, thiscall, guess)]
pub fn camera_set_scale(this: Camera, scale: f32, clamp: u32);

/// Camera object 0x54c100 (this): loads the location's background and depth pictures (`background\<name>` .jpg or .bkg, .zbf, .cfg) into its fields, unless `name` is the one loaded last (`background_name`), and moves the camera to 0, 0 when it loads; always answers 1; called after location_data_load by f_00411940 and change_location, and by f_00421660, an object's method that puts its own background up without loading a location (no direct call); `a`: 0 in every call; hooked (background_plane.rs: the map's key is worked out anew).
#[game_function(0x0043_0310, thiscall, guess, hook = replace)]
pub fn camera_load_background(this: Camera, name: Option<GameStr>, a: u32) -> u32;

/// Camera object 0x54c100 (this): writes the background's depths into the locked Z-buffer (location_frame's depth pass), whole or piece by piece through camera_blit; called a second time, into the colour picture, while the debug key U is held; hooked (background_plane.rs: drawn on the GPU instead).
#[game_function(0x0043_07b0, thiscall, sure, hook = replace)]
pub fn camera_draw_depths(this: Camera);

/// Camera object 0x54c100 (this): blits the background's colours into what it draws into (+0x50, the locked render target or the zoom buffer), whole or piece by piece through camera_blit (location_frame's colour pass, before the world objects' sprites); not reached while background_plane.rs draws on the GPU instead.
#[game_function(0x0043_0830, thiscall, sure)]
pub fn camera_draw_background(this: Camera);

/// Camera object 0x54c100 (this): (x, y, width, height, source, target, target pitch) copies a picture's rectangle at map x, y to the target, moved by the camera's position and clipped to its clip rectangle (and to row spans while +0x40 is set); opaque, MMX copies when allowed.
#[game_function(0x0043_08b0, untyped, sure)]
pub fn camera_blit();

/// Gives the player control (the walk's mode, or the battle's): the party rebuilt, the camera on the active hero at once (camera_centre_unit), the heroes' actions cleared; called on entering a location, by the scriptlet commands GUI_NORMAL and GUI_ENABLE and by a script command (0x4c18c0); hooked (camera_return.rs).
#[game_function(0x0045_a410, cdecl, sure, hook = replace)]
pub fn return_control();

/// Per tick: the camera on a unit (its point on the map minus CAMERA_CENTRE_X and 240, truncated), then the unit's vtable +0x5c.
#[game_function(0x0045_ba90, untyped, guess)]
pub fn camera_centre_unit();

/// Per tick: the camera on the middle of the party's points on the map (minus the screen's centre), truncated; also follows the party in cutscenes (the pontoon's arrival at the port).
#[game_function(0x0045_bb50, untyped, guess)]
pub fn camera_centre_party();

/// Eases the camera to follow a unit (cdecl, the unit; enemy_turn_camera's usual case).
#[game_function(0x0045_bfc0, cdecl, sure)]
pub fn camera_follow(unit: Option<crate::battle::Unit>);

/// Eases the camera to a point (cdecl, 2 arguments), putting it at x 320 of the screen (the float the camera's follow code subtracts, and a centre of camera + 140h); hooked (widescreen.rs).
#[game_function(0x0045_c160, cdecl, guess, hook = replace)]
pub fn camera_ease_to_point(first: u32, second: u32) -> u32;

/// Eases the camera between a unit and a battle square (cdecl: unit, square x, y; enemy_turn_camera's attack framing), putting their middle at x 320 of the screen as camera_ease_to_point does; hooked (widescreen.rs).
#[game_function(0x0045_c270, cdecl, sure, hook = replace)]
pub fn camera_ease_between(unit: Option<crate::battle::Unit>, x: i32, y: i32) -> u32;

/// Moves the camera 25 pixels when the mouse (0x5358b4/b8) is within 15-20 pixels of a screen edge; the right edge is a fixed x > 620 (widescreen: fires in the middle of a wide frame), the smooth one uses 0x51cbc0.
#[game_function(0x0045_c540, untyped, guess)]
pub fn edge_scroll_jump();

/// Scrolls the camera by the mouse's depth into the screen edge, in floating point, truncated to whole pixels (_ftol) for camera_move_to.
#[game_function(0x0045_c5f0, untyped, guess)]
pub fn edge_scroll_smooth();

/// Constructor of a camera glide (this, x, y: a map point): marks the glide under way as done, goal x - 320 (as -140h), y - 240, done at once if near (then deleted instead of listed); widescreen.rs moves x by half the extra width, walk_camera.rs brings the goal nearer for a hero selected.
#[game_function(0x004c_8f40, thiscall, guess, hook = replace)]
pub fn camera_glide_init(this: CameraGlide, x: i32, y: i32) -> u32;

/// A camera glide's tick (vtable +0x28): the camera to start + (goal - start) × sin(progress × π/2), truncated; then progress += step; past 1, the goal and done (+0x60); hooked (camera.rs).
#[game_function(0x004c_9050, thiscall, guess, hook = replace)]
pub fn camera_glide_update(this: CameraGlide);

/// Allocates a camera glide (0x2e8 bytes) and constructs it (camera_glide_init) for a map point (x, y).
#[game_function(0x004c_9100, untyped, guess)]
pub fn camera_glide_start();
