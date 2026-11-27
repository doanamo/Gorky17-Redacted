//! The camera: position, zoom, projection, scrolling, glides and eases, the screen shake.

use bridge_macros::game_function;

/// Per tick: moves the zoom (0x51eccc) toward its target (0x51dff0) by the step (0x592848) and sets the camera's scale to it; also a blended camera move between two points (0x59276c, whole pixels).
#[game_function(0x0041_fe80, untyped, sure)]
pub fn zoom_step();

/// Starts a zoom: target clamped to 1.0-2.0 (0x51dff0) and step per tick (0x592848); the scriptlet command ZOOM (percent 100-200) and debug keys call it.
#[game_function(0x0042_0030, untyped, sure)]
pub fn zoom_to();

/// Sets the screen shake's counter 0x59286c (its one argument, in drawn frames); called by the scriptlet command EARTHQUAKE (run_scriptlet_command) and attack kind 27 (attack_effect_start, attack_sq_life).
#[game_function(0x0042_05a0, untyped, sure)]
pub fn shake_start();

/// The 3D projection from the camera's whole-pixel position (0x54c158) and scale; called after every camera move.
#[game_function(0x0042_cf60, untyped, guess)]
pub fn camera_build_projection();

/// Moves the camera with keys (key state f_00404220) through camera_move_to.
#[game_function(0x0042_d870, untyped, guess)]
pub fn camera_keys();

/// Camera object 0x54c100: visible rectangle from the screen size and scale (+0x54, float), clamps the position (+0x58/+0x5c).
#[game_function(0x0043_0070, untyped, guess)]
pub fn camera_update_view();

/// Camera object 0x54c100 (this): sets its position (+0x58 x, +0x5c y, whole pixels) clamped to the map, then camera_build_projection.
#[game_function(0x0043_0200, untyped, sure)]
pub fn camera_move_to();

/// Sets the camera's scale (+0x54, float: the zoom) and calls camera_update_view.
#[game_function(0x0043_02b0, untyped, guess)]
pub fn camera_set_scale();

/// Eases the camera to a point (cdecl, 2 arguments), putting it at x 320 of the screen (the float the camera's follow code subtracts, and a centre of camera + 140h); hooked (widescreen.rs).
#[game_function(0x0045_c160, untyped, guess)]
pub fn camera_ease_to_point();

/// Eases the camera between two points (cdecl, 1 argument), putting their middle at x 320 of the screen as camera_ease_to_point does; hooked (widescreen.rs).
#[game_function(0x0045_c270, untyped, guess)]
pub fn camera_ease_between();

/// Moves the camera 25 pixels when the mouse (0x5358b4/b8) is within 15-20 pixels of a screen edge; the right edge is a fixed x > 620 (widescreen: fires in the middle of a wide frame), the smooth one uses 0x51cbc0.
#[game_function(0x0045_c540, untyped, guess)]
pub fn edge_scroll_jump();

/// Scrolls the camera by the mouse's depth into the screen edge, in floating point, truncated to whole pixels (_ftol) for camera_move_to.
#[game_function(0x0045_c5f0, untyped, guess)]
pub fn edge_scroll_smooth();

/// Constructor of a camera glide (this, x, y: a map point): goal x - 320 (as -140h), y - 240, done at once if near; widescreen.rs moves x by half the extra width.
#[game_function(0x004c_8f40, untyped, guess)]
pub fn camera_glide_init();

/// Allocates a camera glide (0x2e8 bytes) and constructs it (camera_glide_init) for a map point (x, y).
#[game_function(0x004c_9100, untyped, guess)]
pub fn camera_glide_start();
