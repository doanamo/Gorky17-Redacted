//! widescreen.rs: a wider picture of the location in full screen, never past the scenery's edges.
//!
//! **The original** draws a 640×480 screen. The location's camera (`CAMERA`) keeps the view's
//! top-left corner inside the map: `camera_update_view` sets the visible size from the size the
//! last lock of the render target reported (`LOCKED_WIDTH`/`LOCKED_HEIGHT`,
//! `lock_render_target`), **capped at 640×480**, and clamps
//! the position to `[0, map − visible]` (more room while zoomed). Walking maps are much larger
//! than the screen (2000×1892 in the battle repro); battles are exactly 640×480.
//!
//! **Here:** the screen's surfaces are `width()` pixels wide, set once at start: the widest
//! display's shape (854 for 16:9, 768 for 16:10; main.rs, window.rs `widest_display`), 640 with
//! `--no-widescreen` and in background runs. Each frame has an **active width**, at most that:
//! what the game is told the screen is (Lock's reported width, so `LOCKED_WIDTH`), what the 3D
//! projection is built for (`PROJECTION_WIDTH`) and what the window shows (display.rs: the frame's first
//! columns). It is 640 everywhere but the location (screen 1), where it is the **wanted** width:
//! the full screen's shape in full screen, 640 in a window (`set_wanted`, on every resize), so
//! a window shows exactly the original. `camera_update_view` is replaced by the same
//! work with that width instead of 640 (`update_view`), so the camera's own clamp keeps the view
//! inside the scenery on any map at least that wide.
//!
//! **Maps narrower than the screen** (10 of the 44 battles are 640 wide, step 1's notes) are
//! **zoomed to fit**: the game's own zoom (the critical hits' zoom, zoom.rs:
//! the scenery and the characters, not the interface) gets a base factor, `fit_scale(width, map)`
//! (854 / 640 = 1.334), so the visible part is exactly the map's width and 480 / 1.334 = 360 of
//! its rows, which the camera follows up and down within the map. The base lives inside the
//! game's zoom value (`ZOOM`) and its target (`ZOOM_TARGET`), since a dozen functions read them
//! (picking, the projection, battle code): `sync_zoom` puts it in (and takes a changed one out)
//! before every tick and drawing, `zoom_to` scales a new target, and a value below the base is
//! one the game reset (to 1.0), which gets the base again. The zoom draws into the camera's own
//! buffer, made `width()` pixels wide here (`wide_zoom_buffer`).
//! **The interface** stays as in 4:3, in the middle (`panel_draw`, `with_panel_mouse`): the battle panel's functions
//! run with the drawing target and the mouse shifted by half the extra width. Other screens
//! (inventory, map, menus) are 640 frames, which the window shows centred.
//! `--widescreen-width WIDTH` (for tests): that width in a window too (even, 640 to 960);
//! `--widescreen-surfaces WIDTH`: surfaces that wide, frames 640 (a window on a wide display).

pub mod wide_menu;

use bridge::battle::{
    BattleMode, BattleSummary, CURRENT_MODE, GAME_OVER_MODE, GAME_OVER_PICTURE_DRAW, GAME_OVER_SCREEN, GAME_OVER_STILL, SUMMARY_CLOSE_RECT, SUMMARY_CLOSE_RECT_UNMOVED,
    ScreenMessage, VICTORY_MODE,
};
use crate::game::motion::camera_return;
use crate::render::screen_copies::Tint;
use bridge::camera::{
    CAMERA, CAMERA_BELOW_MAP, CAMERA_BELOW_MAP_ON, CAMERA_CENTRE_X, CENTRE_PARTY_CAMERA_MOVE, CENTRE_UNIT_CAMERA_MOVE, FOLLOW_CAMERA_MOVE, CAMERA_UNCLAMPED, Camera, CameraGlide, SCRIPTLET_CAMERA_JUMP, ZOOM, ZOOM_TARGET,
};
use bridge::canvas::{ScreenPicture, TextCanvas};
use bridge::dialogue::DialogueMode;
use bridge::heroes::Hero;
use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::interface::MOUSE_SPRITES;
use bridge::location::{LOADING_ANIMATION, LOADING_COUNTER, LOADING_FRAMES, LOADING_FRAME_TABLE, LOADING_SPRITES, LOCATION_FRAME_FROM_DRAW_SCREEN, PANORAMA_HEIGHT, PANORAMA_ON};
use bridge::panel::{PANEL_SPRITES, PANEL_X, PANEL_Y, STATS_OPEN, STATS_PLACES, STATS_POPUP, StatsPopup, WEAPON_SKILLS, WEAPON_SKILLS_OPEN};
use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION, SCREEN_MENU};
use bridge::renderer::{
    CANVAS_PIXELS, HARDWARE_ZOOM, LOCKED_HEIGHT, LOCKED_PITCH, LOCKED_PIXELS, LOCKED_WIDTH, PROJECTION_HEIGHT, PROJECTION_WIDTH, Pixels, RENDER_DEVICE,
    VIEW_CENTRE_FACTOR, VIEW_CENTRE_X, VIEW_SCALE_FACTOR, VIEW_SCALE_FACTOR_FLAGGED, VIEW_SCALE_FLAG, VIEW_SCALE_X,
};
use bridge::shadows::SHADOW_CELLS;
use bridge::sound::SOUND_CENTRE_X;
use bridge::sprites::draw_sprite_frame;
use bridge::world::Point;
use bridge::{Flow, Var, caller, place};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

/// The game's screen height: always 480.
pub const HEIGHT: u32 = 480;
/// The original width.
pub const NARROW: u32 = 640;
/// The widest screen we allow (2:1).
pub const WIDEST: u32 = 960;

/// The surfaces' width (640, or the widescreen width): set once before the game makes them.
static WIDTH: AtomicU32 = AtomicU32::new(NARROW);
/// The width the window wants now (`set_wanted`): 640 in a window, the display's shape in full
/// screen; at most WIDTH.
static WANTED: AtomicU32 = AtomicU32::new(NARROW);
/// `--widescreen-width WIDTH`: that width in a window too (tests and repros).
static FORCED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The width of the frame being drawn (the active width), at most WIDTH.
static ACTIVE: AtomicU32 = AtomicU32::new(NARROW);

/// Sets the surfaces' width, before the game makes them: the widest frame this run can show.
/// `forced` (`--widescreen`): every frame on the location is that wide, in a window too.
pub fn set_width(width: u32, forced: bool) {
    let w = width.clamp(NARROW, WIDEST) & !1;
    WIDTH.store(w, Ordering::Relaxed);
    FORCED.store(forced, Ordering::Relaxed);
    if forced {
        WANTED.store(w, Ordering::Relaxed);
    }
}

/// The width for a picture area of `width` × `height` pixels at the game's 480 rows: its shape
/// (16:9 gives 854, 16:10 768), even, 640 to 960.
pub fn width_for(width: u32, height: u32) -> u32 {
    if height == 0 {
        return NARROW;
    }
    let w = (HEIGHT as f64 * width as f64 / height as f64).round() as u32;
    w.clamp(NARROW, WIDEST) & !1
}

/// The window's state (window.rs, on every resize): full screen of `width` × `height` pixels
/// gets frames of that shape (at most the surfaces' width); a window gets 640 (4:3).
pub fn set_wanted(fullscreen: bool, width: u32, height: u32) {
    if FORCED.load(Ordering::Relaxed) {
        return;
    }
    let w = if fullscreen { width_for(width, height).min(self::width()) } else { NARROW };
    WANTED.store(w, Ordering::Relaxed);
}

/// A scripted change of width (input.rs, `width W`): as `set_wanted` for a full screen of that
/// shape (or a window at 640), also under `--widescreen`; at most the surfaces' width.
pub fn set_wanted_width(w: u32) {
    WANTED.store(w.clamp(NARROW, width()) & !1, Ordering::Relaxed);
}

/// The width frames on the location get now.
pub fn wanted() -> u32 {
    WANTED.load(Ordering::Relaxed)
}

/// The screen surfaces' width.
pub fn width() -> u32 {
    WIDTH.load(Ordering::Relaxed)
}

/// Whether widescreen is on at all (not while the window shows the original's look,
/// render/original_look.rs).
pub fn enabled() -> bool {
    width() > NARROW && !crate::render::original_look::live()
}

/// The width of the frame being drawn.
pub fn active() -> u32 {
    ACTIVE.load(Ordering::Relaxed)
}

/// The near edge of the visible part at `scale`, as `camera_update_view` works it out:
/// `trunc(half − half / scale)`, at least 0.
fn near(half: i32, scale: f64) -> i32 {
    ftol(half as f64 - half as f64 / scale).max(0)
}

/// The zoom that fits a map `map` pixels wide into a view `width` wide: `width / map` as a float
/// (the game's zoom is one), raised by the smallest steps until the visible part (`width − 2 ×
/// near`, in whole pixels as the game rounds it) is no wider than the map. 1.0 for a map at least
/// as wide as the view, or none yet.
pub fn fit_scale(width: u32, map: i32) -> f32 {
    if map <= 0 || map as u32 >= width {
        return 1.0;
    }
    let mut s = width as f32 / map as f32;
    while width as i32 - 2 * near(width as i32 / 2, s as f64) > map {
        s = f32::from_bits(s.to_bits() + 1);
    }
    s
}

/// The frame's width on the location: the wanted one, once a map is loaded (a narrower map is
/// zoomed to fit); 640 before.
fn location_width() -> u32 {
    if CAMERA.map_width().get() > 0 { wanted() } else { NARROW }
}

/// The base zoom wanted now: the fit for the location's map, 1.0 elsewhere and while the window
/// shows the original's look.
fn wanted_base() -> f32 {
    if !enabled() || CURRENT_SCREEN.get() != SCREEN_LOCATION {
        return 1.0;
    }
    fit_scale(location_width(), CAMERA.map_width().get())
}

/// The game's zoom value and its target (floats, 1.0 to 2.0 in the original).
/// The base zoom put into ZOOM and ZOOM_TARGET (f32 bits).
static BASE: AtomicU32 = AtomicU32::new(0x3f80_0000);

fn base() -> f32 {
    f32::from_bits(BASE.load(Ordering::Relaxed))
}

/// Widescreen is on but the window shows the original's look (render/original_look.rs): its
/// frames are drawn without `before_draw` (ui_mouse.rs), but the location's tick still syncs the
/// zoom, which takes the fit's zoom out: left in, a narrow map was drawn zoomed to fit the wide
/// frame and cut to 640.
fn original_look_shown() -> bool {
    width() > NARROW && crate::render::original_look::live()
}

/// Puts the wanted base zoom into the game's zoom value and target: a value below the base is
/// the game's own (it reset it), so it gets the base; a changed base replaces the old one.
pub fn sync_zoom() {
    if !enabled() && !original_look_shown() {
        return;
    }
    let (applied, wanted) = (base(), wanted_base());
    for zoom in [ZOOM, ZOOM_TARGET] {
        let mut v = zoom.get();
        if !v.is_finite() {
            continue;
        }
        if v < applied * 0.9999 {
            v *= applied;
        }
        if wanted != applied {
            v = v / applied * wanted;
        }
        zoom.set(v);
    }
    BASE.store(wanted.to_bits(), Ordering::Relaxed);
}

/// How far `look_switched` moved the camera right when the window went to the original's look
/// (or, while `SHIFT_PENDING`, the move the location's camera stands for).
static LOOK_SHIFT: AtomicU32 = AtomicU32::new(0);
/// The window went to the original's look with no location (F1 in the main menu, or the setting
/// `start-look`): a location loaded meanwhile has its camera where the game puts it
/// for the 640 frame, which `look_switched` never moved, so the way back moves it by the half
/// extra width of the frame it returns to. Left unmoved, the wide frame kept the 640 one's left
/// edge, the first frames showed the view off by half the extra width (past the map's edge at
/// its right side), and the camera then jumped or eased to its place.
static SHIFT_PENDING: AtomicBool = AtomicBool::new(false);

/// The window shows the original's look from the game's first frame (`start-look`):
/// no location yet, as after F1 in the main menu.
pub fn look_started() {
    SHIFT_PENDING.store(true, Ordering::Relaxed);
}

/// The window switched to the original's look (`original`, render/original_look.rs: widescreen
/// off) or back: on the location the camera moves by half the extra width, so the 640 frame shows
/// the middle of the wide one (unless `--no-centred-camera`), and back by as much. The follow
/// code's centre changes with it (`camera_centre_sync`, which the original's drawing never runs):
/// left at the wide frame's middle, the camera following the party eased back by the half width
/// after the switch. In the original's look the projection is the 640 frame's (`set_projection`;
/// `before_draw`, which sets the wide one, does not run): a DOLLY also puts its point at the
/// middle of `PROJECTION_WIDTH` (`dolly_start`), and left wide its camera stopped half the extra
/// width left of the 640 frame's middle (the new game's arrival cutscene). Back in the port's
/// look the next `before_draw`, in the same `draw_screen`, sets the wide one again.
/// The fit's zoom (a map narrower than the wide frame, as most battles') comes out or back here
/// too, the camera's scale with it: left to the location's tick (`sync_zoom`), the frames drawn
/// before it showed the other look's zoom, a two-frame flash zoomed in where the original's look
/// took over.
pub fn look_switched(original: bool) {
    if original && width() > NARROW {
        set_projection(NARROW);
        set_below_map(NARROW);
    }
    camera_centre_sync();
    if width() > NARROW && CURRENT_SCREEN.get() == SCREEN_LOCATION {
        sync_zoom();
        if !original {
            set_below_map(location_width());
        }
        bridge::camera::camera_set_scale(CAMERA, ZOOM.get(), 0);
    }
    look_shift(original);
}

fn look_shift(original: bool) {
    use bridge::camera::{CAMERA_DOLLY, CAMERA_DOLLY_ON, camera_move_to, camera_update_view};
    let centred = width() > NARROW && !ORIGINAL_CAMERA_CENTRE.load(Ordering::Relaxed);
    let shift = if original {
        if !centred {
            return;
        }
        if CURRENT_SCREEN.get() != SCREEN_LOCATION {
            // A glide made before the location's camera moves back also moves (`glide_tick`).
            LOOK_SHIFT.store(wanted().saturating_sub(NARROW) / 2, Ordering::Relaxed);
            SHIFT_PENDING.store(true, Ordering::Relaxed);
            return;
        }
        let shift = location_width().saturating_sub(NARROW) / 2;
        LOOK_SHIFT.store(shift, Ordering::Relaxed);
        shift as i32
    } else {
        let shifted = LOOK_SHIFT.swap(0, Ordering::Relaxed);
        if SHIFT_PENDING.swap(false, Ordering::Relaxed) {
            if centred { -((location_width().saturating_sub(NARROW) / 2) as i32) } else { 0 }
        } else {
            -(shifted as i32)
        }
    };
    if (shift != 0 || original) && CURRENT_SCREEN.get() == SCREEN_LOCATION {
        // The view first gets the new look's width: `camera_move_to` clamps the position to the
        // map by the view the camera last worked out, the other look's until the next tick. With
        // the wide one, a camera at the map's right edge (the new game's arrival cutscene) could
        // not move right, and the 640 frame showed the wide one's left part.
        camera_update_view(CAMERA, 0);
        camera_move_to(CAMERA, CAMERA.x().get() + shift, CAMERA.y().get());
        // A DOLLY under way puts the camera on its line again at the next tick: its line moves
        // with the camera (a glide under way: `glide_tick`).
        if shift != 0 && CAMERA_DOLLY_ON.get() != 0 {
            CAMERA_DOLLY.start_x().set(CAMERA_DOLLY.start_x().get() + shift);
            CAMERA_DOLLY.goal_x().set(CAMERA_DOLLY.goal_x().get() + shift);
        }
    }
}

/// The glide made last (a script's camera move, `camera_glide`) and `LOOK_SHIFT` when it was made
/// or last moved.
static GLIDE: std::sync::Mutex<Option<(CameraGlide, u32)>> = std::sync::Mutex::new(None);

/// Before a glide's tick (motion/camera.rs, `glide_update`): a glide under way when the looks
/// switched moves with the camera, start and goal, as a DOLLY does (`look_shift`); left, it put
/// the camera back on its line for the other look's frame.
pub fn glide_tick(this: CameraGlide) {
    let mut glide = GLIDE.lock().unwrap();
    let Some((made, shift)) = glide.as_mut() else { return };
    let now = LOOK_SHIFT.load(Ordering::Relaxed);
    if *made != this || *shift == now {
        return;
    }
    let by = now as i32 - *shift as i32;
    *shift = now;
    this.goal_x().set(this.goal_x().get() + by);
    this.start_x().set(this.start_x().get() + by as f32);
}

/// For a drawing in the original's look (render/original_look.rs): the location as the original
/// shows the moment just drawn wide, a 640 frame around the same middle (the camera moved right by
/// half the extra width, unless `--no-centred-camera` already kept the character at 320) and
/// without the fit's zoom; camera and zoom are put back afterwards. Meanwhile the camera's view
/// is the original's (`camera_update_view` as is, 640 wide, `DRAWN_AS_ORIGINAL`): with the
/// wide one, a picture taken while the game's own zoom was above 1 (an attack's zoom) stretched
/// the wide frame's visible rectangle into the 640 one, squeezed sideways with black at the right.
/// The menu is drawn with the 640 frame's projection, as `look_switched` sets it for the window.
pub fn as_original(draw: impl FnOnce()) {
    use bridge::camera::{camera_build_projection, camera_move_to, camera_set_scale};
    // The width the port draws the location at, not the width of the frame the window shows:
    // the window still shows the original's 640 picture when the first frames after the switch
    // back are drawn, and their original pictures showed the wide frame's left 640 instead of
    // its middle, half the extra width off, until the first wide frame was on screen.
    let extra = location_width().saturating_sub(NARROW);
    let shift = if ORIGINAL_CAMERA_CENTRE.load(Ordering::Relaxed) { 0 } else { extra / 2 };
    if enabled() && CURRENT_SCREEN.get() == SCREEN_MENU && PROJECTION_WIDTH.get() > NARROW as i32 {
        // The menu: its background mesh is drawn through the projection, which the wide frame
        // left wide; it showed zoomed and off centre in F1's fade, until the switch set the 640
        // projection at its end and the background jumped.
        let projection = PROJECTION_WIDTH.get();
        set_projection(NARROW);
        draw();
        set_projection(projection as u32);
        return;
    }
    if !enabled() || CURRENT_SCREEN.get() != SCREEN_LOCATION || (shift == 0 && base() == 1.0 && CAMERA_BELOW_MAP.get() == BELOW_MAP_ROWS as i32) {
        draw();
        return;
    }
    let (x, y, zoom, projection, below) = (CAMERA.x().get(), CAMERA.y().get(), ZOOM.get(), PROJECTION_WIDTH.get(), CAMERA_BELOW_MAP.get());
    let unzoomed = zoom / base();
    DRAWN_AS_ORIGINAL.store(true, Ordering::Relaxed);
    set_projection(NARROW);
    CAMERA_BELOW_MAP.set(BELOW_MAP_ROWS as i32);
    ZOOM.set(unzoomed);
    camera_set_scale(CAMERA, unzoomed, 0);
    camera_move_to(CAMERA, x + shift as i32, y);
    draw();
    DRAWN_AS_ORIGINAL.store(false, Ordering::Relaxed);
    set_projection(projection as u32);
    CAMERA_BELOW_MAP.set(below);
    ZOOM.set(zoom);
    camera_set_scale(CAMERA, zoom, 0);
    CAMERA.x().set(x);
    CAMERA.y().set(y);
    camera_build_projection();
}

/// For the walk's path and steps (`character_walk_path`, `character_walk_step`, hooked): while a
/// narrow map is zoomed to fit, they run in the original's 640 view around the same middle, as
/// `as_original` draws, and the zoomed view is put back afterwards. They take each map point
/// through the screen and back to the world (`floor_pick`): zoomed, the screen point is
/// truncated after the zoom, so the waypoints and snapped steps land up to a few tenths of a
/// unit off the squares' points; beside a blocked square that turns a step into it, which the
/// step refuses every tick until the walk gives up (a room 640 wide in 764: no click on the floor
/// or the exit moved the hero). In the 640 view the points are whole pixels, as in the original.
pub fn in_original_view<R>(f: impl FnOnce() -> R) -> R {
    use bridge::camera::{camera_build_projection, camera_set_scale};
    let projection = PROJECTION_WIDTH.get();
    if !enabled() || CURRENT_SCREEN.get() != SCREEN_LOCATION || base() == 1.0 || projection <= NARROW as i32 || DRAWN_AS_ORIGINAL.load(Ordering::Relaxed) {
        return f();
    }
    let shift = (projection - NARROW as i32) / 2;
    let (x, y, zoom) = (CAMERA.x().get(), CAMERA.y().get(), ZOOM.get());
    let unzoomed = zoom / base();
    DRAWN_AS_ORIGINAL.store(true, Ordering::Relaxed);
    set_projection(NARROW);
    ZOOM.set(unzoomed);
    // Without clamping (0): the 640 view's position is the same middle, not one inside the map.
    camera_set_scale(CAMERA, unzoomed, 0);
    CAMERA.x().set(x + shift);
    camera_build_projection();
    let result = f();
    DRAWN_AS_ORIGINAL.store(false, Ordering::Relaxed);
    set_projection(projection as u32);
    ZOOM.set(zoom);
    camera_set_scale(CAMERA, zoom, 0);
    CAMERA.x().set(x);
    CAMERA.y().set(y);
    camera_build_projection();
    result
}

/// Set while `as_original` moves the camera and draws: the camera's view is the original's.
static DRAWN_AS_ORIGINAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `zoom_to` (cdecl, a target and a step) replaced: the original (it clamps the target to
/// 1.0–2.0), then the target times the base zoom.
pub fn zoom_to(target: f32, step: f32) -> Flow {
    if !enabled() || base() == 1.0 {
        return Flow::RunOriginal;
    }
    bridge::camera::zoom_to::original(target, step);
    let t = ZOOM_TARGET.get();
    if t.is_finite() {
        ZOOM_TARGET.set(t * base());
    }
    Flow::Done(())
}

// `screen_to_ground` (cdecl: pointers to a screen x and y, overwritten with the ground point
// under it): the battle's tile picking, called by the movement, step, aim and target modes
// (hover and click). It adds the camera's view and unprojects through `f_00496790` (the battles
// take its perspective path, `PERSPECTIVE` set). Seen in the battle repro: the tile it picks is the one under the point
// of the *unzoomed* picture, so with the zoom (1.36) it was further from the frame's middle
// than the mouse (the zoom only stretches the finished picture around the middle;
// `f_00496a00`, the unit picking, undoes that stretch on the mouse itself). The original zooms
// only for critical hits, when nothing is picked; a map zoomed to fit a wide frame stays
// zoomed, so every hover and click on the battle grid was off.

/// `--no-exact-tile-picking`: the battle's tiles picked as if the picture were not zoomed.
pub static ORIGINAL_TILE_PICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A point of the zoomed picture `size` wide (or high) back in the unzoomed one, as
/// `f_00496a00` works it out (without the camera): (p − size / 2) / zoom + size / 2, truncated
/// toward zero as `_ftol` does.
fn unzoom(p: i32, size: i32, zoom: f32) -> i32 {
    let half = size / 2;
    ((p - half) as f32 / zoom) as i32 + half
}

/// A point of the unzoomed picture (as `screen_to_ground` takes it) on the screen: the zoom
/// `unzoom` undoes put back (the point as it is when the hook leaves the picking alone).
pub fn zoom_point(x: f32, y: f32) -> (f32, f32) {
    let zoom = ZOOM.get();
    if base() == 1.0 || !zoom.is_finite() || zoom <= 0.0 || ORIGINAL_TILE_PICKING.load(Ordering::Relaxed) {
        return (x, y);
    }
    let (hw, hh) = ((PROJECTION_WIDTH.get() / 2) as f32, (PROJECTION_HEIGHT.get() / 2) as f32);
    ((x - hw) * zoom + hw, (y - hh) * zoom + hh)
}

/// Replacement hook for `screen_to_ground`: while a map is zoomed to fit (the base zoom isn't
/// 1), the screen point is moved back through the zoom first, then the original runs.
pub fn screen_to_ground(x: Var<i32>, y: Var<i32>) -> Flow<u32> {
    let zoom = ZOOM.get();
    if base() == 1.0 || !zoom.is_finite() || zoom <= 0.0 || ORIGINAL_TILE_PICKING.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    // The projection's size the game picks with (the last frame's: `active()` is 640 between frames).
    let (w, h) = (PROJECTION_WIDTH.get(), PROJECTION_HEIGHT.get());
    x.set(unzoom(x.get(), w, zoom));
    y.set(unzoom(y.get(), h, zoom));
    Flow::RunOriginal
}

/// The camera's own zoom buffer, made `width()` × 480 pixels (the original's holds 640 × 480):
/// allocated once with the game's allocator and aligned to 32 bytes as the camera's constructor
/// does (`Pixels::allocate`), the old one left alone.
fn wide_zoom_buffer(camera: Camera) {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.load(Ordering::Relaxed) {
        return;
    }
    if let Some(buffer) = Pixels::allocate(width() * HEIGHT * 2) {
        camera.zoom_buffer().set(Some(buffer));
        DONE.store(true, Ordering::Relaxed);
    }
}

/// Before `draw_screen`: the frame's active width, and the projection built for it.
pub fn before_draw() {
    if !enabled() {
        return;
    }
    sync_zoom();
    let w = match CURRENT_SCREEN.get() {
        SCREEN_LOCATION => location_width(),
        SCREEN_MENU => crate::game::widescreen::wide_menu::width(wanted()),
        _ => NARROW,
    };
    ACTIVE.store(w, Ordering::Relaxed);
    set_projection(w);
    camera_centre_sync();
    set_below_map(w);
}

/// The 3D projection built for a frame `w` wide: its size (`PROJECTION_WIDTH`), the renderer
/// object's width, the 3D picture's centre and scale (`set_view_x`) and the game's shadow
/// tiles (`set_shadow_grid`). The port's drawing sets
/// them each frame (`before_draw`); the original's look sets them for its 640 frame
/// (`look_switched`, `as_original`), where they otherwise stayed the wide frame's: the 3D
/// characters stood half the extra width right of the scenery, or, zoomed in, apart from it.
fn set_projection(w: u32) {
    PROJECTION_WIDTH.set(w as i32);
    // The renderer object's width (+8, the display mode's 640): the render APIs' view set-ups
    // (four copies: `f_0040a4c0`, `f_0040b300`, `f_0040d610`, `f_0040e0b0`, run while drawing)
    // work the 3D picture's centre and scale out from it, and a clip (`f_0040be60`) and a row
    // clear (`f_00408680`) use it. Kept at the frame's width; the set-up at start saw 640.
    if let Some(device) = RENDER_DEVICE.get_checked() {
        device.mode_width().set(w);
        // The rectangle `clear_target` (`f_00408650`) gives Direct3D's Clear2 (set up for 640 ×
        // 480): the fades clear the whole frame.
        if device.clear_left().get() == 0 && (NARROW..=WIDEST).contains(&device.clear_right().get()) {
            device.clear_right().set(w);
        }
    }
    set_view_x(w);
    set_shadow_grid(w);
}

/// How far the location's camera may scroll below the map's bottom while the panel is shown
/// (`CAMERA_BELOW_MAP`, an int the camera code reads each time: `camera_update_view`,
/// `camera_move_to`, `camera_follow`). The original keeps 50 rows, 2 rows short of the 52-row
/// small-button bar (`y` 428..479, covering its 2-px bevel notches between sections). With the
/// panel scaled by `w` / `panel`, the limit matches the scaled 52-row bar and compensates for
/// `_ftol` truncation while zoomed so the map's bottom row stays visible above the low bar
/// without opening a gap.
const BELOW_MAP_ROWS: u32 = 50;
const LOW_BAR_ROWS: u32 = HEIGHT - (412 + BOX_TOP as u32);
/// The rows of the panel's tallest parts, the weapon's box and the portraits.
const PANEL_ROWS: u32 = HEIGHT - 412;

/// Height of the scaled panel's low small-button bar in game rows.
fn low_bar_height(w: u32, panel: u32) -> f64 {
    LOW_BAR_ROWS as f64 * w as f64 / panel as f64
}

/// The integer `CAMERA_BELOW_MAP` value for a frame `w` wide with panel picture `panel` and camera
/// zoom `scale`. When unscaled (4:3, windowed, `--no-wide-battle-panel` or F1's original look),
/// keeps the original 50 rows.
fn below_map_rows(w: u32, panel: u32, scale: f64, scaled: bool) -> u32 {
    if !scaled || w <= NARROW {
        return BELOW_MAP_ROWS;
    }
    let low_bar = low_bar_height(w, panel);
    let s = if scale.is_finite() && scale > 1.0 { scale } else { 1.0 };
    let half = (HEIGHT / 2) as i32;
    let y0 = near(half, s);
    let extra_y = ((half - y0) as f64 - (half as f64 - low_bar) / s).floor().max(0.0) as i32;
    let mut r = (extra_y as f64 * s).ceil().max(0.0) as u32;
    while ftol(r as f64 / s) < extra_y {
        r += 1;
    }
    r
}

/// The exact rows below the map for the smooth camera clamp (motion/camera.rs): the scaled
/// panel's low bar height when scaled, else the integer `CAMERA_BELOW_MAP`.
pub fn below_map_exact() -> f64 {
    if scaled_hud() {
        low_bar_height(NARROW + frame_extra(), panel_width())
    } else {
        CAMERA_BELOW_MAP.get() as f64
    }
}

/// The first row of the frame the shown panel covers anywhere: the top of its tallest parts.
pub fn panel_top() -> f64 {
    let scale = if scaled_hud() { (NARROW + frame_extra()) as f64 / panel_width() as f64 } else { 1.0 };
    HEIGHT as f64 - PANEL_ROWS as f64 * scale
}

fn set_below_map(w: u32) {
    let scaled = enabled() && w > NARROW && !ORIGINAL_MOUSE_BOUNDS.load(Ordering::Relaxed) && !CENTRED_HUD.load(Ordering::Relaxed);
    let scale = if CURRENT_SCREEN.get() == SCREEN_LOCATION { ZOOM.get() as f64 } else { 1.0 };
    CAMERA_BELOW_MAP.set(below_map_rows(w, panel_width(), scale, scaled) as i32);
}

/// The shadow tiles (Direct3D path): 64 cells, row by row, 8 to a row, each with its screen
/// rectangle. `f_0040cf70` makes them once, when the shadow texture is created, for a 640 × 480
/// screen (cells of 80 × 60 pixels); the casters are placed by the projection's width
/// (`shadow_project_caster`), so a wider frame needs wider cells: the 8 columns spread over `w`. Set with the projection, for
/// the original's 640 frame too: left at the wide frame's, the original hardware look's shadows
/// were stretched and lay ever further right of the characters.
fn set_shadow_grid(w: u32) {
    // Only once made (the software renderer never makes them): cell 0's right edge is 80.
    if SHADOW_CELLS.cell(0).right().get() <= 0.0 {
        return;
    }
    for k in 0..64u32 {
        let cell = SHADOW_CELLS.cell(k);
        let col = k % 8;
        cell.left().set((col * w) as f32 / 8.0);
        cell.right().set(((col + 1) * w) as f32 / 8.0);
    }
}

/// The 3D picture's centre and horizontal scale for a frame `w` wide, as the view set-ups work
/// them out (so the frame's first drawing has them before any set-up runs): the centre is
/// width × 0.5, the scale the centre × 0.996 with the view's flag, else × 0.998.
fn set_view_x(w: u32) {
    let centre = w as f32 * VIEW_CENTRE_FACTOR.get();
    let factor = if VIEW_SCALE_FLAG.get() { VIEW_SCALE_FACTOR_FLAGGED.get() } else { VIEW_SCALE_FACTOR.get() };
    VIEW_CENTRE_X.set(centre);
    VIEW_SCALE_X.set(factor * centre);
}

/// `location_frame_thunk` (the jump to `location_frame`) called: from anywhere but `draw_screen`
/// (the fades between locations, `f_0041ef60` and `f_0041f090`, draw the location once, copy it
/// and present darker copies of it), the frame gets the location's width as `before_draw`
/// gives it, and keeps it for the fade's frames until the loading screen starts (`after_draw`
/// from `start_loading_animation`'s hook) or the next `draw_screen`. The original always runs.
pub fn location_frame_outside() -> Flow {
    if enabled() && caller() != LOCATION_FRAME_FROM_DRAW_SCREEN {
        before_draw();
        if crate::state().log_camera {
            eprintln!("gorky17: widescreen: location drawn for a fade from {:?}, frame {} wide", caller(), active());
        }
    }
    Flow::RunOriginal
}

/// The sprite's box centred in a frame `frame` wide: (x, y, width, height), inside the screen.
fn centred_box(frame: u32, info: u32) -> (u32, u32, u32, u32) {
    let (w, h) = ((info & 0x7fff).min(frame), (info >> 16).min(HEIGHT));
    ((frame - w) / 2, (HEIGHT - h) / 2, w, h)
}

/// `start_loading_animation` called, before the frame goes back to 640 (`after_draw`). The
/// location change's squeeze (`change_location`, `f_0041f090`) last showed its spinning sprite
/// on black at the wide frame's centre; the loading thread draws the same animation straight
/// onto that screen at the 640 frame's centre, one sprite box at a time, so the old sprite's
/// right part stayed beside it (in the original both are at 320 and the new one covers the
/// old). Here that box is painted black first, as the squeeze had cleared around it.
///
/// The Unlock shows the screen at once, while the thread draws only once the location has
/// loaded far enough (the loading functions switch its drawing off): the cleared box alone
/// showed as a black screen without a spinner between the squeeze and the loading screen. So
/// the frame goes back to 640 here, under the Lock, and gets the animation's current frame
/// where the thread draws it (`loading_animation_thread`: frame counter % frame count at the
/// 640 frame's centre); the window shows it where the squeeze's sprite was.
pub fn before_loading() {
    let w = active();
    if !enabled() || w <= NARROW {
        return;
    }
    let frames = LOADING_FRAMES.get();
    let Some(first) = LOADING_FRAME_TABLE.get_checked() else { return };
    if LOADING_ANIMATION.get() == 0 || frames == 0 || frames > 10_000 {
        return;
    }
    let (x, y, bw, bh) = centred_box(w, first.size().get());
    let (nx, ny, _, _) = centred_box(NARROW, first.size().get());
    let frame = LOADING_COUNTER.get() % frames;
    let saved = (LOCKED_PIXELS.get(), LOCKED_PITCH.get());
    if bridge::renderer::lock_screen(LOCKED_PIXELS, LOCKED_PITCH, 1) {
        if let Some(pixels) = LOCKED_PIXELS.get() {
            let pitch = LOCKED_PITCH.get();
            for row in y..y + bh {
                pixels.bytes((row * pitch) as i32).offset(x as i32).with_slice(bw as usize, |run| run.fill(0));
            }
            after_draw();
            bridge::sprites::draw_sprite_frame(LOADING_SPRITES, nx as i32, ny as i32, frame, None);
        }
        bridge::renderer::unlock_screen();
        if crate::state().log_camera {
            eprintln!("gorky17: widescreen: loading starts after a {w} wide frame: cleared the squeeze's sprite at {x},{y} {bw}x{bh}, drew the loading animation's frame {frame} at {nx},{ny} in the 640 frame");
        }
    }
    LOCKED_PIXELS.set(saved.0);
    LOCKED_PITCH.set(saved.1);
}

/// After `draw_screen`: everything else (videos, loading screens) is 640 wide.
pub fn after_draw() {
    if enabled() {
        ACTIVE.store(NARROW, Ordering::Relaxed);
    }
}

/// `--no-centred-camera`: the camera puts the character at x 320 of a wide frame.
pub static ORIGINAL_CAMERA_CENTRE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Inside our call of an original with an `--no-…` switch (a camera ease, the battle
/// summary's start): `frame_extra` is 0, so its width patches keep the 640 values.
static IN_ORIGINAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The camera's x that puts a point in the middle of a frame `extra` pixels wider than 640.
fn camera_centre(extra: u32) -> f32 {
    320.0 + (extra / 2) as f32
}

/// Every frame (`before_draw`): the camera's follow code puts the character (or a point) at
/// x 320.0 of the screen: the camera follows the walking party, `f_0045bfc0` (per tick, a sixth of
/// the way), centres on a unit (`f_0045ba90`) or the party (`f_0045bb50`), eases to a point
/// (`f_0045c160`) or between two (`f_0045c270`). In a wide frame the middle is half its width
/// in: `CAMERA_CENTRE_X` gets that (the last two also take the centre as the camera + 140h: the width
/// patches `camera_ease_centre`, `camera_ease_between_centre`, the same half width).
fn camera_centre_sync() {
    let extra = if ORIGINAL_CAMERA_CENTRE.load(Ordering::Relaxed) { 0 } else { frame_extra() };
    CAMERA_CENTRE_X.set(camera_centre(extra));
}

/// Replacement hooks for `camera_ease_to_point` and `camera_ease_between` (`original`: the
/// function's own code): with `--no-centred-camera`, the original runs with `frame_extra` 0
/// (its patched 140h is 320, as the float). As is otherwise.
pub fn camera_ease(original: impl FnOnce() -> u32) -> Flow<u32> {
    if !ORIGINAL_CAMERA_CENTRE.load(Ordering::Relaxed) || IN_ORIGINAL.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    IN_ORIGINAL.store(true, Ordering::Relaxed);
    let r = original();
    IN_ORIGINAL.store(false, Ordering::Relaxed);
    Flow::Done(r)
}

// The script camera move's constructor (`camera_glide_init`, thiscall: x, y): its arguments are
// a screen point, and the move's goal is the camera at x - 320 (`add eax,-140h`), y - 240.
// `camera_move_to` (thiscall: x, y): the scriptlet runner (`f_00478980`) jumps the camera with it
// to an object's middle - 320 (`lea edx,[ecx+eax-140h]`; `SCRIPTLET_CAMERA_JUMP`).

/// The x (a map position) a script's camera move or jump is given, moved left by half the extra
/// width: the game puts the camera at x - 320, so the point would be at 320 of the frame; now the
/// camera goes to x - (320 + extra / 2) and the point is in the middle (427 at 854).
fn script_camera_x(x: u32, extra: u32) -> u32 {
    x.wrapping_sub(extra / 2)
}

/// The x a script's camera move or jump goes to in a wide frame (logged with the camera log).
fn script_move_x(x: i32, y: i32, what: &str) -> i32 {
    let extra = if ORIGINAL_CAMERA_CENTRE.load(Ordering::Relaxed) { 0 } else { frame_extra() };
    if crate::state().log_camera {
        eprintln!("camera: script {what} to {x} {y} (extra {extra})");
    }
    script_camera_x(x as u32, extra) as i32
}

/// Replacement hook for `camera_glide_init`: in a wide frame the x argument moves left by half the
/// extra width; the original then runs, its distance check included. Not with
/// `--no-centred-camera`. For a hero selected, walk_camera.rs says where it goes (`Glide`). A new
/// glide ends the one under way, so one that continues it takes over its line and its time; one not
/// needed gets the camera's own place, and the game drops it at once. A glide that goes is noted
/// for `glide_tick`, and takes the camera from walk_camera.rs.
pub fn camera_glide(this: CameraGlide, x: i32, y: i32) -> Flow<u32> {
    use crate::game::battle::walk_camera::{self, Glide};
    let glide_to = |(x, y): (i32, i32)| bridge::camera::camera_glide_init::original(this, x + 320, y + 240);
    let moved = script_move_x(x, y, "move");
    let to = match walk_camera::select((moved - 320, y - 240)) {
        Glide::To(to) => to,
        Glide::Stays => return Flow::Done(glide_to((CAMERA.x().get(), CAMERA.y().get()))),
        Glide::Continues(old) => {
            let goal = (old.goal_x().get(), old.goal_y().get());
            let made = glide_to(goal);
            this.start_x().set(old.start_x().get());
            this.start_y().set(old.start_y().get());
            this.progress().set(old.progress().get());
            if let Some((noted, _)) = GLIDE.lock().unwrap().as_mut() {
                *noted = this;
            }
            walk_camera::glide_starts(this, (goal.0 as f64, goal.1 as f64));
            return Flow::Done(made);
        }
    };
    *GLIDE.lock().unwrap() = Some((this, LOOK_SHIFT.load(Ordering::Relaxed)));
    walk_camera::glide_starts(this, (to.0 as f64, to.1 as f64));
    if to == (x - 320, y - 240) {
        return Flow::RunOriginal;
    }
    Flow::Done(glide_to(to))
}

/// Replacement hook for `camera_move_to`: as `camera_glide`, only for the scriptlet runner's jump;
/// in a room that keeps its floor in view (`floor_kept`), the follow's moves go down instead, and
/// after a cutscene the follow brings the camera back to the hero (camera_return.rs); the
/// Stinger's battle opens with the Stinger in the picture (stinger_sides.rs).
pub fn camera_jump(this: Camera, x: i32, y: i32) -> Flow {
    let from = caller();
    if from != SCRIPTLET_CAMERA_JUMP {
        let follow = from == FOLLOW_CAMERA_MOVE;
        if !follow && from != CENTRE_UNIT_CAMERA_MOVE && from != CENTRE_PARTY_CAMERA_MOVE {
            return Flow::RunOriginal;
        }
        let mut to = (x, y);
        if floor_kept(this.scale().get() as f64, this.map_height().get()) {
            to.1 = if follow { follow_down(this.y().get(), lowest_row(this)) } else { lowest_row(this) };
        }
        if from == CENTRE_PARTY_CAMERA_MOVE {
            to = crate::game::battle::stinger_sides::opening(to);
        }
        if follow {
            to = camera_return::follow(this, to);
        } else if camera_return::stays(this, to) {
            return Flow::Done(());
        }
        if to == (x, y) {
            return Flow::RunOriginal;
        }
        bridge::camera::camera_move_to::original(this, to.0, to.1);
        return Flow::Done(());
    }
    let moved = script_move_x(x, y, "jump");
    if moved == x {
        return Flow::RunOriginal;
    }
    bridge::camera::camera_move_to::original(this, moved, y);
    Flow::Done(())
}

/// The battle summary (a mode, after the victory mode): its start `battle_summary_start` puts the
/// box at x 10 (`mov eax,0Ah`, a width patch now: + half the extra width, `battle_summary_x`), y
/// 50, places the scroll bar from them, and the first time (`SUMMARY_CLOSE_RECT_UNMOVED` set)
/// moves the Close button's rectangle by the box's x and y.
///
/// `--no-centred-battle-summary`: the summary box at x 10 of a wide frame (left of the middle).
pub static ORIGINAL_BATTLE_SUMMARY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Replacement hook for `battle_summary_start`: the box's x now depends on the frame's width, so
/// a rectangle moved by an earlier summary (its x and y still in the object) is moved back and
/// the flag set again: the start then moves it by this summary's place. Then the original runs
/// as is, or with `--no-centred-battle-summary` with `frame_extra` 0 (x 10).
pub fn battle_summary_start(this: BattleSummary) -> Flow {
    if SUMMARY_CLOSE_RECT_UNMOVED.get() == 0 {
        let (x, y) = (this.x().get(), this.y().get());
        let r = SUMMARY_CLOSE_RECT;
        for (edge, d) in [(r.left(), x), (r.top(), y), (r.right(), x), (r.bottom(), y)] {
            edge.set(edge.get().wrapping_sub(d));
        }
        SUMMARY_CLOSE_RECT_UNMOVED.set(1);
    }
    if !ORIGINAL_BATTLE_SUMMARY.load(Ordering::Relaxed) {
        if crate::state().log_camera {
            eprintln!("gorky17: widescreen: battle summary at x {}", battle_summary_x(frame_extra()));
        }
        return Flow::RunOriginal;
    }
    IN_ORIGINAL.store(true, Ordering::Relaxed);
    bridge::battle::battle_summary_start::original(this);
    IN_ORIGINAL.store(false, Ordering::Relaxed);
    Flow::Done(())
}

// The summary's update and draw: `battle_summary_update` (the scroll bar, the Close button's
// rectangle under the mouse) and `battle_summary_draw` (the box from its x and y, the Close text
// from the rectangle, the scroll bar). All were placed once by the start, for that moment's
// width, so a summary started in a wide frame stayed at x 117 when full screen was left.

/// The summary box's x for a frame `extra` pixels wider than 640 (centred; 10 at 640).
fn battle_summary_x(extra: u32) -> u32 {
    10 + extra / 2
}

/// Called by the hooks of `battle_summary_update` and `battle_summary_draw`: if the frame's width
/// changed since the box was placed, moves the box, its scroll bar and the Close rectangle (once
/// the start has moved it) to the new width's place; the original then runs as is.
/// `--no-centred-battle-summary` keeps x 10.
pub fn battle_summary_place(this: BattleSummary) {
    let extra = if ORIGINAL_BATTLE_SUMMARY.load(Ordering::Relaxed) { 0 } else { frame_extra() };
    let x = this.x().get();
    let delta = (battle_summary_x(extra) as i32).wrapping_sub(x);
    if delta == 0 {
        return;
    }
    this.x().set(x.wrapping_add(delta));
    this.scroll_x().set(this.scroll_x().get().wrapping_add(delta));
    if SUMMARY_CLOSE_RECT_UNMOVED.get() == 0 {
        for edge in [SUMMARY_CLOSE_RECT.left(), SUMMARY_CLOSE_RECT.right()] {
            edge.set(edge.get().wrapping_add(delta));
        }
    }
    if crate::state().log_camera {
        eprintln!("gorky17: widescreen: battle summary moved to x {}", battle_summary_x(extra));
    }
}

// The turn texts ("Enemy Turn", "Player Turn") are screen messages: `screen_message_init`
// (`f_004c8ac0`, thiscall; x, y, text, a fourth argument; `ret 10h`) keeps x and y and the
// message's draw (`message_draw`) centres the text on them in the menu font. Its only two
// callers (`f_00454b10`, `f_0045b1b0`) pass x 320 (`push 140h`), the middle of a 640 screen, and
// pin the message to the screen; no other code pins one. The draw (reached only through the
// messages' vtable) reads x on every frame, so a pinned message is moved there, by the frame's
// width of that moment: a text that started in a wide frame stays centred when full screen is
// left (moving the constructor's x argument once would keep the old width's place).

/// `--no-centred-turn-text`: the turn texts centred on x 320 of a wide frame (left of the middle).
pub static ORIGINAL_TURN_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The x the last moved message was drawn at (for the camera log: once per change).
static MESSAGE_LOGGED_X: AtomicU32 = AtomicU32::new(0);

/// The x a screen message made for a 640 screen gets in a frame `extra` pixels wider.
fn screen_message_x(x: u32, extra: u32) -> u32 {
    x.wrapping_add(extra / 2)
}

/// Replacement hook for `message_draw`: a pinned message (a turn text, fixed on the screen) is
/// drawn without the world's shift between whole pixels of the camera (camera.rs), and in a
/// wide frame with its x moved right by half the extra width (`pinned_message_draw`). Other
/// messages (at a map point, minus the camera) run the original as is.
pub fn message_draw(this: ScreenMessage) -> Flow {
    if this.pinned().get() == 0 {
        return Flow::RunOriginal;
    }
    let pause = |paused| {
        if let Some(r) = crate::state().ddraw.metal.as_mut() {
            r.pause_world_shift(paused);
        }
    };
    pause(true);
    let flow = pinned_message_draw(this);
    if let Flow::RunOriginal = flow {
        bridge::battle::message_draw::original(this);
    }
    pause(false);
    Flow::Done(())
}

/// `message_draw` of a pinned message, moved into a wide frame (Done) or as is (RunOriginal).
fn pinned_message_draw(this: ScreenMessage) -> Flow {
    let extra = frame_extra();
    if extra == 0 || ORIGINAL_TURN_TEXT.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    let x = this.x().get();
    let moved = screen_message_x(x as u32, extra);
    if crate::state().log_camera && MESSAGE_LOGGED_X.swap(moved, Ordering::Relaxed) != moved {
        eprintln!("gorky17: widescreen: screen message at x {moved}");
    }
    this.x().set(moved as i32);
    bridge::battle::message_draw::original(this);
    this.x().set(x);
    Flow::Done(())
}

// The dialogue box (portrait and lines, e.g. before a battle): `dialogue_load` (`f_00458910`)
// centres it on the 640 screen once, when the dialogue loads: x = (280h - the box's width) / 2
// (`f_00458ff0` sets 100 instead). The dialogue mode's two draws read it: `dialogue_draw` (the
// panel, portrait, name and lines) and `dialogue_box_draw` (the box's rectangle). Both run with x moved by half the frame's extra width, worked out every frame,
// so the box stays centred when the width changes mid-dialogue (full screen entered or left).
// (A width patch at load would keep the old width's place.)

/// `--no-centred-dialogue-box`: the dialogue box centred on the 640 screen (left of the middle).
pub static ORIGINAL_DIALOGUE_BOX: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Replacement hook for `dialogue_draw` and `dialogue_box_draw` (`original`: its own code): the
/// original with the box's x moved by `interface_offset` for the call, then put back; as is
/// without a wide frame or with `--no-centred-dialogue-box`.
pub fn dialogue_draw(this: DialogueMode, original: impl FnOnce()) -> Flow {
    let shift = interface_offset();
    if shift == 0 || ORIGINAL_DIALOGUE_BOX.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    let x = this.x().get();
    this.x().set(x.wrapping_add(shift as i32));
    original();
    this.x().set(x);
    Flow::Done(())
}

/// `--no-wide-mouse`: the game's fixed 640s for the mouse stay (frame_extra is 0).
pub static ORIGINAL_MOUSE_BOUNDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The width of the frame the mouse is in, beyond 640: the projection's width (the last frame's:
/// `before_draw`), 0 without widescreen. The game's fixed 640s for the mouse (the hooks
/// file's `width` lines: the right edge of `edge_scroll_jump`, `ground_point_act`'s bound,
/// `cursor_text_draw`'s edge) get it added, as `edge_scroll_smooth` already reads `PROJECTION_WIDTH`.
pub fn frame_extra() -> u32 {
    if !enabled() || ORIGINAL_MOUSE_BOUNDS.load(Ordering::Relaxed) || IN_ORIGINAL.load(Ordering::Relaxed) {
        return 0;
    }
    (PROJECTION_WIDTH.get() as u32).clamp(NARROW, width()) - NARROW
}

/// `--no-wide-battle-panel`: the location's panel stays 640 wide in the middle of a wide frame, with
/// strips of closed buttons beside it (`panel_sides`), as before the panel was scaled.
pub static CENTRED_HUD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the location's panel is scaled to the frame's width (the default
/// in a wide frame): it then fills the width and is as much taller, from the bottom up.
fn scaled_hud() -> bool {
    frame_extra() > 0 && !CENTRED_HUD.load(Ordering::Relaxed)
}

/// The interface's place in a wide frame: centred, as if the frame were still 4:3: half the
/// extra width from the left.
pub fn interface_offset() -> u32 {
    frame_extra() / 2
}

/// The battle panel's drawing and its mouse: `battle_panel_draw` draws the panel and its popups
/// (the item list); `battle_panel_update`, `panel_portrait_at_mouse` and `item_list_update` test
/// the mouse against them. Which of them runs now with the interface moved (`Inside`), so nested
/// calls are left alone.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Inside {
    Nothing,
    PanelDraw,
    PanelUpdate,
    PortraitAtMouse,
    ItemListUpdate,
}
static INSIDE: AtomicU8 = AtomicU8::new(Inside::Nothing as u8);

fn inside() -> Inside {
    match INSIDE.load(Ordering::Relaxed) {
        1 => Inside::PanelDraw,
        2 => Inside::PanelUpdate,
        3 => Inside::PortraitAtMouse,
        4 => Inside::ItemListUpdate,
        _ => Inside::Nothing,
    }
}

fn set_inside(what: Inside) {
    INSIDE.store(what as u8, Ordering::Relaxed);
}

/// What the 2D drawing writes through, kept to be put back: the camera's target (which the 2D
/// drawing writes through, clipped to its clip rectangle; sprites: draw_sprite_frame), its view
/// width, the locked picture (as wide as LOCKED_WIDTH) and the text canvas's pixels (`text_canvas`
/// makes the canvas from them and LOCKED_WIDTH for every text, `f_0047b4e0`).
#[derive(Clone, Copy)]
struct Target {
    camera: Option<Pixels>,
    view_width: i32,
    clip_left: i32,
    clip_right: i32,
    locked: Option<Pixels>,
    locked_width: u32,
    canvas: Option<Pixels>,
    /// The locked picture's own start when this target is moved within it (`narrow`).
    picture: Option<Pixels>,
}

/// The locked picture's own start while the drawing target is moved within it (`Target::narrow`):
/// LOCKED_PIXELS then points into it.
static PICTURE_START: Mutex<Option<Pixels>> = Mutex::new(None);

/// The locked picture's own first pixel, also while 2D drawing is moved within it (a 640
/// interface centred in a wide frame): render/fonts.rs places letters by it.
pub fn picture_start() -> Option<Pixels> {
    (*PICTURE_START.lock().unwrap()).or(LOCKED_PIXELS.get())
}

impl Target {
    fn now() -> Target {
        Target {
            camera: CAMERA.target().get(),
            view_width: CAMERA.view_width().get(),
            clip_left: CAMERA.clip_left().get(),
            clip_right: CAMERA.clip_right().get(),
            locked: LOCKED_PIXELS.get(),
            locked_width: LOCKED_WIDTH.get(),
            canvas: CANVAS_PIXELS.get(),
            picture: *PICTURE_START.lock().unwrap(),
        }
    }
    fn apply(self) {
        CAMERA.target().set(self.camera);
        CAMERA.view_width().set(self.view_width);
        CAMERA.clip_left().set(self.clip_left);
        CAMERA.clip_right().set(self.clip_right);
        LOCKED_PIXELS.set(self.locked);
        LOCKED_WIDTH.set(self.locked_width);
        CANVAS_PIXELS.set(self.canvas);
        *PICTURE_START.lock().unwrap() = self.picture;
    }
    /// This target 640 wide, its pictures moved by `to`.
    fn narrow(self, to: impl Fn(Pixels) -> Pixels) -> Target {
        Target {
            camera: self.camera.map(&to),
            view_width: (NARROW as i32).min(self.view_width),
            clip_left: 0,
            clip_right: (NARROW as i32 - 1).min(self.clip_right),
            locked: self.locked.map(&to),
            locked_width: NARROW.min(self.locked_width),
            canvas: self.canvas.map(&to),
            picture: self.picture.or(self.locked),
        }
    }
}

/// Runs `f` (2D drawing made for a 640 screen) with the drawing target (`Target`) moved `offset`
/// pixels to the right and 640 wide; all is put back afterwards.
pub fn with_target_shifted<R>(offset: u32, f: impl FnOnce() -> R) -> R {
    let saved = Target::now();
    saved.narrow(|p| p.offset(offset as i32)).apply();
    let r = f();
    saved.apply();
    r
}

/// Replacement hook for `battle_panel_draw` (`original`: its own code): the panel centred in a
/// wide frame, or scaled to its width (`draw_scaled`). As is without widescreen, in a 640 frame,
/// or inside another of the interface's functions.
pub fn panel_draw(original: impl FnOnce()) -> Flow {
    let offset = interface_offset();
    if offset == 0 || inside() != Inside::Nothing {
        return Flow::RunOriginal;
    }
    set_inside(Inside::PanelDraw);
    if scaled_hud() {
        draw_scaled(original);
    } else {
        let shown = hide_popups();
        with_target_shifted(offset, original);
        draw_popups(shown, active());
        panel_sides(offset, active());
    }
    set_inside(Inside::Nothing);
    Flow::Done(())
}

/// The panel's mouse tests (`original`, as `function`) with the mouse in the panel's place: its x
/// `interface_offset()` less in a centred panel, the mouse in the scaled panel's own picture
/// otherwise. Also whether the mouse is over the strips of closed buttons beside the panel (for
/// `battle_panel_update`, which then reports the mouse on the panel). None without widescreen,
/// in a 640 frame, or inside another of the interface's functions.
fn with_panel_mouse<R>(function: Inside, original: impl FnOnce() -> R) -> Option<(R, bool)> {
    let offset = interface_offset();
    if offset == 0 || inside() != Inside::Nothing {
        return None;
    }
    set_inside(function);
    let (x, y) = (MOUSE_X.get(), MOUSE_Y.get());
    FRAME_MOUSE.store(((y as u32 as u64) << 32) | x as u32 as u64, Ordering::Relaxed);
    let result = if scaled_hud() {
        // The mouse in the panel's own picture (the inverse of `draw_scaled`), less the closed
        // button on the left: the panel's own 640 × 480. The width of the frame the mouse is in
        // is the last frame's (`active()` is 640 again between frames).
        let (px, py) = to_panel(x, y, NARROW + frame_extra(), panel_width());
        MOUSE_X.set(px);
        MOUSE_Y.set(py);
        // The closed buttons are panel too: the mouse over them is not on the ground.
        let on_sides = function == Inside::PanelUpdate && on_panel_sides(side());
        MOUSE_X.set(px - side() as i32);
        let r = original();
        MOUSE_X.set(x);
        MOUSE_Y.set(y);
        (r, on_sides)
    } else {
        MOUSE_X.set(x.wrapping_sub(offset as i32));
        let r = original();
        MOUSE_X.set(MOUSE_X.get().wrapping_add(offset as i32));
        // The panel's sides are panel too: the mouse over them is not on the ground.
        (r, function == Inside::PanelUpdate && on_panel_sides(offset))
    };
    set_inside(Inside::Nothing);
    Some(result)
}

/// Replacement hook for `battle_panel_update` (see `with_panel_mouse`).
pub fn panel_update(original: impl FnOnce() -> bool) -> Flow<bool> {
    match with_panel_mouse(Inside::PanelUpdate, original) {
        Some((on_panel, on_sides)) => Flow::Done(on_panel || on_sides),
        None => Flow::RunOriginal,
    }
}

/// Replacement hook for `panel_portrait_at_mouse` (see `with_panel_mouse`).
pub fn portrait_at_mouse(original: impl FnOnce() -> Option<Hero>) -> Flow<Option<Hero>> {
    match with_panel_mouse(Inside::PortraitAtMouse, original) {
        Some((hero, _)) => Flow::Done(hero),
        None => Flow::RunOriginal,
    }
}

/// For `item_list_update`'s hook: runs `update` (the item list's update, item_list.rs) with the
/// mouse in the panel's place (see `with_panel_mouse`), or as is.
pub fn item_list_update(update: impl Fn() -> u32) -> u32 {
    match with_panel_mouse(Inside::ItemListUpdate, &update) {
        Some((r, _)) => r,
        None => update(),
    }
}

/// The panel's side popups (`battle_panel_draw` draws them first, each when its flag is set; the
/// panel's buttons at the lower right open them): the weapon skills (`weapon_skills_draw`,
/// opened at x 5, the left edge) and the character stats (`stats_popup_draw`, at x 450, the right),
/// each sliding in from its edge of the 640 screen. In a wide frame they are drawn apart from
/// the panel, unscaled, against the frame's own edges: their 640 × 480 placed at the frame's
/// left (weapon skills) or right (stats), clipped to it, so each slides in from the screen's
/// edge. Their updates (`stats_popup_update`, `weapon_skills_update`, called by
/// `battle_panel_update`) get the mouse in the same place (`popup_update_with`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Popup {
    WeaponSkills,
    Stats,
}
const POPUPS: [Popup; 2] = [Popup::WeaponSkills, Popup::Stats];

impl Popup {
    /// Set while it is open (the panel's draw draws it then).
    fn open(self) -> Var<bool> {
        match self {
            Popup::WeaponSkills => WEAPON_SKILLS_OPEN,
            Popup::Stats => STATS_OPEN,
        }
    }
    fn draw(self) {
        match self {
            Popup::WeaponSkills => bridge::panel::weapon_skills_draw(WEAPON_SKILLS),
            Popup::Stats => bridge::panel::stats_popup_draw(STATS_POPUP),
        }
    }
    /// It slides in from the right edge (the stats), not the left.
    fn right(self) -> bool {
        self == Popup::Stats
    }
}

/// Where a popup's 640 × 480 starts in a frame `w` wide: the left edge, or 640 from the right.
fn popup_shift(popup: Popup, w: u32) -> u32 {
    if popup.right() { w.max(NARROW) - NARROW } else { 0 }
}

/// The mouse in the frame (x, y in the low and high halves), as `with_panel_mouse` found it before
/// moving it into the panel's picture.
static FRAME_MOUSE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Clears the popups' flags so the panel's draw leaves them out; which were set.
fn hide_popups() -> [bool; 2] {
    POPUPS.map(|p| {
        let shown = p.open().get();
        p.open().set(false);
        shown
    })
}

/// Sets the flags back and draws the shown popups into the frame (`w` wide), each at its edge:
/// the drawing target moved by `popup_shift`, 640 wide.
fn draw_popups(shown: [bool; 2], w: u32) {
    let saved = Target::now();
    for (popup, shown) in POPUPS.into_iter().zip(shown) {
        if !shown {
            continue;
        }
        popup.open().set(true);
        let shift = popup_shift(popup, w) as i32;
        saved.narrow(|p| p.offset(shift)).apply();
        popup.draw();
    }
    saved.apply();
}

/// Inside our call of a popup update's original.
static IN_POPUP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The popups' updates (called by popup_slide.rs's hooks on the panel's own popups): inside
/// `battle_panel_update` moved by `with_panel_mouse`, runs `original` (the update's own code) with
/// the frame's mouse less the popup's shift (the place `draw_popups` draws it) and gives its
/// result; the stats popup as the mode (the level-up) through `level_up_update`. None (the
/// original as is) anywhere else.
pub fn popup_update_with(popup: Popup, original: impl FnOnce() -> u32) -> Option<u32> {
    if IN_POPUP.load(Ordering::Relaxed) {
        return None;
    }
    if inside() == Inside::Nothing && popup == Popup::Stats {
        return level_up_update(original);
    }
    if inside() != Inside::PanelUpdate {
        return None;
    }
    IN_POPUP.store(true, Ordering::Relaxed);
    let mouse = FRAME_MOUSE.load(Ordering::Relaxed);
    let (x, y) = (mouse as u32 as i32, (mouse >> 32) as u32 as i32);
    let moved = (MOUSE_X.get(), MOUSE_Y.get());
    MOUSE_X.set(x.wrapping_sub(popup_shift(popup, NARROW + frame_extra()) as i32));
    MOUSE_Y.set(y);
    let r = original();
    IN_POPUP.store(false, Ordering::Relaxed);
    MOUSE_X.set(moved.0);
    MOUSE_Y.set(moved.1);
    Some(r)
}

// The level-up screen: `hero_add_experience` opens the stats popup with points to spend
// (`stats_popup_open` at x 250, y 40, the 640 screen's middle) and makes it the current mode, so
// the location's frame draws it (`f_0045ac10`: the mode's draw) and the mode's update runs it,
// not the panel. It slides from x 700 (its closing state's place: past the 640 screen's edge,
// hidden) to its target x (its open state's). In a wide frame the
// original drew it as on a 640 screen: visible at x 700 before it should show, then ending left of
// the middle. Here its x is moved while it draws (`level_up_draw`) and the mouse as much while it
// updates (`level_up_update`): by half the extra width at its target, so it ends centred, and the
// slide stretched so its start lies the whole extra width further right, past the frame's edge.

/// The level-up popup: its card is 180 wide from its x (the stats rows, with their - and + buttons
/// either side), its level number box 60 wide left of x.
const LEVEL_UP_CARD_HALF: f32 = 90.0;
const LEVEL_UP_NUMBER_BOX: f32 = 60.0;
/// The game eases the slide: its last steps toward the start (700) are tiny, and on a 640 screen
/// the number box lingers at the edge (x 580-640) until the end. The wide slide is off the frame
/// this many game pixels before the start: once the card reaches x 640, where it leaves a 640
/// screen, so that slow tail is never seen.
const LEVEL_UP_TAIL: f32 = 60.0;

/// How far right the level-up popup is drawn in a frame `w` wide, for its place `x` sliding from
/// `start` to `target`: at the target its card is centred (the level number box left of it is
/// left out), and from `LEVEL_UP_TAIL` before the start on all of it (the number box too) is past
/// the frame's right edge; linear between.
fn level_up_shift(x: f32, start: f32, target: f32, w: f32) -> f32 {
    let centred = w / 2.0 - LEVEL_UP_CARD_HALF;
    let gone = w + LEVEL_UP_NUMBER_BOX;
    let span = start - LEVEL_UP_TAIL - target;
    let drawn = if span > 0.0 { centred + (x - target).max(0.0) * (gone - centred) / span } else { centred };
    drawn - x
}

/// The location's last picture, without its interface, stays beside the inventory's 640 frame
/// (render/renderer.rs, `behind_inventory`); `--no-location-behind-inventory`: black bars.
pub static LOCATION_BEHIND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// `--no-centred-level-up`: the level-up screen as on a 640 screen (it shows at x 700 before it
/// slides in and stops left of the middle).
pub static ORIGINAL_LEVEL_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The level-up popup's shift now (0 unless it is the mode in a wide location frame `w` wide).
fn level_up_now(w: u32) -> f32 {
    if ORIGINAL_LEVEL_UP.load(Ordering::Relaxed) || CURRENT_MODE.get().map(place) != Some(place(STATS_POPUP)) || w <= NARROW || CURRENT_SCREEN.get() != SCREEN_LOCATION {
        return 0.0;
    }
    let (start, target) = (STATS_PLACES.state(9).x().get(), STATS_PLACES.state(10).x().get());
    level_up_shift(STATS_POPUP.x().get(), start as f32, target as f32, w as f32)
}

/// Replacement hook for `stats_popup_draw`: as the mode (the level-up), the original runs with the
/// popup's x moved by `level_up_shift`. As is otherwise (the panel's draw and `draw_popups` call
/// it as it is).
pub fn level_up_draw(this: StatsPopup) -> Flow {
    if IN_POPUP.load(Ordering::Relaxed) || inside() != Inside::Nothing || this != STATS_POPUP {
        return Flow::RunOriginal;
    }
    let shift = level_up_now(active());
    if shift == 0.0 {
        return Flow::RunOriginal;
    }
    let x = this.x().get();
    if crate::state().log_camera {
        eprintln!("gorky17: widescreen: level-up popup x {x:.1} drawn at {:.1}", x + shift);
    }
    this.x().set(x + shift);
    IN_POPUP.store(true, Ordering::Relaxed);
    bridge::panel::stats_popup_draw::original(this);
    IN_POPUP.store(false, Ordering::Relaxed);
    this.x().set(x);
    Flow::Done(())
}

/// `stats_popup_update` as the mode (the level-up): the original with the mouse moved back by the
/// popup's shift (the last frame's width), so its buttons are where `level_up_draw` drew them.
fn level_up_update(original: impl FnOnce() -> u32) -> Option<u32> {
    let shift = level_up_now(NARROW + frame_extra()).round() as i32;
    if shift == 0 {
        return None;
    }
    let x = MOUSE_X.get();
    MOUSE_X.set(x - shift);
    IN_POPUP.store(true, Ordering::Relaxed);
    let r = original();
    IN_POPUP.store(false, Ordering::Relaxed);
    MOUSE_X.set(x);
    Some(r)
}

/// The two source pixels a span [a, a + len) (len ≤ 1) overlaps, and the share of each (the
/// second 0 when the span lies inside one), clamped to 0..n.
fn cover(a: f32, len: f32, n: usize) -> ([usize; 2], [f32; 2]) {
    let first = a.floor();
    let in_first = ((first + 1.0).min(a + len) - a) / len;
    let at = |p: f32| (p as i32).clamp(0, n as i32 - 1) as usize;
    ([at(first), at(first + 1.0)], [in_first, 1.0 - in_first])
}

/// The closed button beside the scaled panel on each side (so the panel is
/// less tall): a cell of the small-button box (36 pixels) and its 3-pixel border, as
/// `panel_sides` draws them. Only if the scratch picture is wide enough (`width()`).
const SIDE: u32 = CELL as u32 + 3;
fn side() -> u32 {
    if width() >= NARROW + 2 * SIDE { SIDE } else { 0 }
}
/// The scaled panel's picture: the panel and a closed button each side (718 wide).
fn panel_width() -> u32 {
    NARROW + 2 * side()
}

/// A point of a frame `w` wide in the scaled panel's own picture, `panel` × 480 (`draw_scaled`
/// scales it by w / panel, bottom edges together).
fn to_panel(x: i32, y: i32, w: u32, panel: u32) -> (i32, i32) {
    let (w, n, h) = (w as i32, panel as i32, HEIGHT as i32);
    (x * n / w, h - (h - y) * n / w)
}

/// The colour the panel's scratch picture starts as: what the panel leaves undrawn (magenta,
/// the usual see-through colour, which the panel's art doesn't use).
const KEY: u16 = 0xf81f;
/// The scratch picture the panel draws into (`draw_scaled`): as big as the locked picture
/// (`width()` × 480, 2 bytes a pixel), allocated once with the game's allocator.
static SCRATCH: std::sync::Mutex<Option<Pixels>> = std::sync::Mutex::new(None);
fn scratch(bytes: u32) -> Option<Pixels> {
    let mut have = SCRATCH.lock().unwrap();
    if have.is_none() {
        *have = Pixels::allocate(bytes);
    }
    *have
}

/// The panel scaled to the frame's width: the original draws it as on a 640 × 480 screen, but
/// into a scratch picture (the drawing target moved there, 640 wide); then the scratch's drawn
/// pixels are scaled by width / 640 onto the frame, the picture's bottom edge on the frame's (the
/// panel and the item list, which rises from it, keep their places relative to it). Smoothed:
/// each frame pixel mixes the 4 nearest drawn pixels, by distance.
fn draw_scaled(original: impl FnOnce()) {
    let (locked, pitch) = (LOCKED_PIXELS.get(), LOCKED_PITCH.get());
    let w = active();
    let size = pitch * HEIGHT;
    let saved = Target::now();
    let room = scratch(width() * HEIGHT * 2);
    let fits = |p: Option<Pixels>| matches!((p, locked), (Some(p), Some(l)) if p.within(l, size));
    let (Some(locked), Some(room)) = (locked, room) else {
        if crate::state().log_camera {
            eprintln!("gorky17: widescreen: panel not scaled: locked {locked:?} scratch {room:?}");
        }
        return original();
    };
    if size > width() * HEIGHT * 2 || !fits(saved.camera) || !fits(saved.canvas) {
        // Not drawing into the locked picture as expected: as on a 640 screen, at the left.
        if crate::state().log_camera {
            eprintln!("gorky17: widescreen: panel not scaled: locked {locked:?} pitch {pitch} target {:?} canvas {:?}", saved.camera, saved.canvas);
        }
        return original();
    }
    // The panel's picture: the panel `side` pixels from the left, a closed button each side.
    let (side, pw) = (side(), panel_width());
    let row = |y: u32| room.bytes((y * pitch) as i32);
    // The rows that land in the frame: from 480 − 480 × pw / w down.
    let top = HEIGHT - HEIGHT * pw / w;
    // Its letters and portraits drawn again over the layer (render/fonts.rs, portraits.rs). With
    // the interface on the GPU that is all of it (render/pictures.rs): its picture is left unread,
    // and filled only for --check-interface-lock to find anything written all the same.
    let unread = crate::render::fonts::panel_begin(room, pitch);
    let check = crate::state().check_interface_lock;
    for y in (top..HEIGHT).filter(|_| !unread || check) {
        row(y).with_slice(pw as usize, |r| r.fill(KEY));
    }
    let to = |p: Pixels| p.moved(locked, room).offset(side as i32);
    saved.narrow(to).apply();
    let shown = hide_popups();
    original();
    if side > 0 {
        // The closed buttons, into the scratch's picture `pw` wide (its target from column 0).
        CAMERA.target().set(saved.camera.map(|p| to(p).offset(-(side as i32))));
        CAMERA.view_width().set(pw as i32);
        panel_sides(side, pw);
    }
    let letters = crate::render::fonts::panel_end();
    saved.apply();
    // Under the panel, as the original draws them first.
    draw_popups(shown, w);
    // The window draws the panel at this point of the game's drawing: over all drawn so far,
    // the popups too, and under what comes after (the cursor, tooltips; `Layer::order`).
    let order = crate::render::pictures::next_order();
    if unread {
        let written: usize = (top..HEIGHT).filter(|_| check).map(|y| row(y).with_slice(pw as usize, |r| r.iter().filter(|&&p| p != KEY).count())).sum();
        if written > 0 {
            eprintln!("gorky17: interface lock: the scaled panel left {written} pixels");
        }
        let letters = std::sync::Arc::new(letters);
        crate::platform::mac::display::set_layer(crate::platform::mac::display::Layer { pixels: Vec::new(), width: pw as usize, frame_width: w as usize, letters, order });
        *PANEL_PLACE.lock().unwrap() = None;
        return;
    }
    // The panel and its item list fill only the bottom rows, most frames the panel's 68: the
    // work below starts at the first drawn row, less one undrawn row, so a frame pixel across
    // the drawn picture's top edge still mixes in an undrawn one (and is left alone).
    let drawn = (top..HEIGHT)
        .find(|&y| row(y).with_slice(pw as usize, |r| r.chunks(64).any(|c| c.iter().fold(0, |a, &p| a | (p ^ KEY)) != 0)))
        .unwrap_or(HEIGHT);
    let top = drawn.saturating_sub(1).max(top);
    scale_onto(room, locked, pitch, w, top, pw);
    // The window draws the panel again from its own pixels, scaled once to the screen's
    // (`display::Layer`): sharp there, where the frame's copy would be scaled twice.
    let mut pixels = vec![0u32; (pw * HEIGHT) as usize];
    // The cutscene letterbox's bottom bar (`location_mode_draw`, after the panel) covers the panel
    // in the frame: its rows are left out of the layer, which the window draws over the frame.
    let bar_rows = panorama_bar_rows(w, pw);
    for y in top..HEIGHT - bar_rows {
        let out = &mut pixels[(y * pw) as usize..((y + 1) * pw) as usize];
        row(y).with_slice(pw as usize, |r| {
            for (o, &p) in out.iter_mut().zip(r.iter()) {
                if p != KEY {
                    *o = 0xff00_0000 | crate::render::renderer::widen565(p);
                }
            }
        });
    }
    // The first frame row the layer covers (the item list may rise above the panel).
    let first = (top..HEIGHT).find(|&y| (0..pw).any(|x| pixels[(y * pw + x) as usize] != 0)).unwrap_or(HEIGHT);
    let first = (HEIGHT as f32 - (HEIGHT - first) as f32 * w as f32 / pw as f32).floor().max(1.0) as u32 - 1;
    let letters = std::sync::Arc::new(letters);
    crate::platform::mac::display::set_layer(crate::platform::mac::display::Layer { pixels, width: pw as usize, frame_width: w as usize, letters, order });
    *PANEL_PLACE.lock().unwrap() = Some(PanelPlace { locked, pitch, w, pw, first });
}

/// Where this frame's panel layer lies over the frame (`draw_scaled`): the locked picture and its
/// pitch then, the frame's width, the panel picture's (`pw`), the first frame row it covers.
#[derive(Clone, Copy)]
struct PanelPlace {
    locked: Pixels,
    pitch: u32,
    w: u32,
    pw: u32,
    first: u32,
}
static PANEL_PLACE: std::sync::Mutex<Option<PanelPlace>> = std::sync::Mutex::new(None);

/// This frame's panel place, if the picture being drawn into is still the one the panel was
/// scaled onto (widescreen on, a panel layer this frame).
fn panel_place() -> Option<PanelPlace> {
    let place = *PANEL_PLACE.lock().unwrap();
    place.filter(|p| enabled() && LOCKED_PIXELS.get() == Some(p.locked) && LOCKED_PITCH.get() == p.pitch)
}

/// The layer pixels (`pw` wide, rows 0..480 of the panel picture) under frame pixel `fx`, `fy`
/// of a frame `w` wide, with one more around them for the window's smoothing.
fn layer_cover(fx: u32, fy: u32, w: u32, pw: u32) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
    let s = pw as f32 / w as f32;
    let h = HEIGHT as f32;
    let x0 = (fx as f32 * s).floor() as i64 - 1;
    let x1 = ((fx + 1) as f32 * s).ceil() as i64 + 1;
    let y0 = (h - (h - fy as f32) * s).floor() as i64 - 1;
    let y1 = (h - (h - (fy + 1) as f32) * s).ceil() as i64 + 1;
    let clamp = |v: i64, max: u32| v.clamp(0, max as i64) as u32;
    (clamp(x0, pw)..clamp(x1, pw), clamp(y0, HEIGHT)..clamp(y1, HEIGHT))
}

/// Runs a draw the game makes after the panel (`tooltip_draw`, `cursor_text_draw`, the cursor):
/// the window draws the scaled panel's layer over the frame (`draw_scaled`), which would hide it
/// there. The frame's rows under the layer are compared before and after, and the layer gets a
/// hole where the draw changed a pixel, so the frame's own (with the tooltip) shows. None
/// (nothing run) without a panel layer this frame.
pub fn over_panel_with<R>(draw: impl FnOnce() -> R) -> Option<R> {
    panel_place().map(|place| over_layer(place, draw))
}

/// The rows `over_layer` copied before its draw, innermost last, kept here while the game draws:
/// a game exception may jump over it, which holds nothing to drop meanwhile (Recompiler Design
/// section 15).
static ROWS_BEFORE: Mutex<Vec<Vec<u16>>> = Mutex::new(Vec::new());

/// `over_panel_with`'s work, with a panel layer at `place`.
fn over_layer<R>(place: PanelPlace, draw: impl FnOnce() -> R) -> R {
    let PanelPlace { locked, pitch, w, pw, first } = place;
    // The locked picture is `pitch` × 480 bytes (`draw_scaled` checked it), 2 bytes a pixel.
    let start = locked.bytes((first * pitch) as i32);
    let (stride, len) = ((pitch / 2) as usize, ((HEIGHT - first) * pitch / 2) as usize);
    let depth = {
        let mut kept = ROWS_BEFORE.lock().unwrap();
        kept.push(start.with_slice(len, |rows| rows.to_vec()));
        kept.len() - 1
    };
    let r = draw();
    let before = ROWS_BEFORE.lock().unwrap().drain(depth..).next().unwrap_or_default();
    let mut holes = 0;
    // The rows after the draw are compared where they are, without a second copy.
    let changed = start.with_slice(len, |after| {
        if before == after {
            return false;
        }
        crate::platform::mac::display::edit_layer(|layer| {
            if layer.width != pw as usize || layer.frame_width != w as usize {
                return;
            }
            for fy in first..HEIGHT {
                let row = (fy - first) as usize * stride;
                for fx in 0..w {
                    let i = row + fx as usize;
                    if before[i] != after[i] {
                        let (xs, ys) = layer_cover(fx, fy, w, pw);
                        for y in ys {
                            for x in xs.clone() {
                                layer.pixels[(y * pw + x) as usize] = 0;
                            }
                        }
                        holes += 1;
                    }
                }
            }
        });
        true
    });
    if changed && crate::state().log_camera {
        eprintln!("gorky17: widescreen: drawn over the panel: {holes} frame pixels");
    }
    r
}

// The game over screen: a mode. `game_over_start` makes it the current mode and allocates a
// picture buffer of 0x96064 bytes: a 640 × 480 copy of the screen (2 bytes a pixel) and a header.
// After 90 ticks its update (`game_over_update`) fades the location out and copies the locked
// screen's 640 × 480 into it (`screen_rect_copy`, which keeps the size in the header); its draw
// (`game_over_draw`) puts the copy back at 0, 0 every frame (`screen_rect_draw`), and its texts
// (`f_00454620`, `f_00454700`) are centred on x 320.0 (`draw_menu_text`). In a wide frame the
// copy took only the left 640 columns. Here the copy's width is a width patch (hooks.txt: 640 +
// the frame's extra), the buffer is made big enough for the widest frame (the surfaces' width:
// the frame can widen during the wait, full screen), and the texts move right by half the extra
// width. The choices are picked by y alone.

/// `--no-centred-victory-text`: the victory text centred on x 320 of a wide frame.
pub static ORIGINAL_VICTORY_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Replacement hook for `game_over_start`: the original, then, with wide surfaces, its picture
/// buffer replaced by one for `width()` × 480 (the game's own allocator; the old block freed with
/// its `operator delete`, as the mode's exits free the buffer). The victory mode's draw
/// (`f_004549c0`) writes the "victory" text (string 0x1f5) with `draw_menu_text` centred on x
/// 320.0, like the game over's texts (`game_over_text_x`).
pub fn game_over_start(this: BattleMode) -> Flow {
    if width() <= NARROW || this != GAME_OVER_MODE {
        return Flow::RunOriginal;
    }
    bridge::battle::game_over_start::original(this);
    let old = GAME_OVER_SCREEN.picture().get();
    let bytes = 0x96064 + (width() - NARROW) * HEIGHT * 2;
    let block = bridge::crt::operator_new(bytes);
    if block.is_some() {
        bridge::crt::operator_delete(old);
        GAME_OVER_SCREEN.picture().set(block);
    }
    if crate::state().log_camera {
        eprintln!("gorky17: widescreen: game over buffer {bytes} bytes at {block:?}");
    }
    Flow::Done(())
}

// `screen_rect_draw` (thiscall on the text canvas; x, y, the picture): draws a
// `screen_rect_copy` picture (header: width, height; pixels after it) at x, y plus the canvas's
// origin, clipped to its rectangle.

/// The game over picture's width when last logged.
static GAME_OVER_LOGGED: AtomicU32 = AtomicU32::new(0);

/// Where a picture `picture` wide goes in a frame `frame` wide: centred (negative when wider), and
/// the columns left uncovered on each side.
pub fn game_over_place(picture: i32, frame: i32) -> (i32, i32) {
    let x = (frame - picture) / 2;
    (x, x.max(0))
}

/// True while the game over screen shows its picture. The game copies it over the whole frame in
/// the interface pass and draws the texts over it in 3D, so the pass has to be read then
/// (render/pictures.rs, `interface_enabled`): a picture the window draws would cover the texts.
pub fn game_over_still() -> bool {
    CURRENT_MODE.get() == Some(GAME_OVER_MODE) && GAME_OVER_SCREEN.wait().get() == GAME_OVER_STILL && GAME_OVER_SCREEN.picture().get().is_some()
}

/// `--no-game-over-cursor`: no cursor on the game over screen, as the original.
pub static ORIGINAL_GAME_OVER_CURSOR: AtomicBool = AtomicBool::new(false);

/// Replacement hook for `screen_rect_draw`, only for `game_over_draw`'s call: the game over's
/// picture (`game_over_frame`), which the renderer then shows in full colour
/// (render/screen_copies.rs), and the pointer over it. The game draws no cursor in this mode,
/// though the mouse picks the choice; the pointer goes where the battle's modes draw theirs.
pub fn game_over_picture(this: TextCanvas, x: i32, y: i32, picture: ScreenPicture) -> Flow {
    if caller() != GAME_OVER_PICTURE_DRAW {
        return Flow::RunOriginal;
    }
    if let Flow::RunOriginal = game_over_frame(this, x, y, picture) {
        bridge::canvas::screen_rect_draw::original(this, x, y, picture);
    }
    crate::render::screen_copies::still_drawn(this, picture);
    if let (Some(sprites), false) = (MOUSE_SPRITES.get(), ORIGINAL_GAME_OVER_CURSOR.load(Ordering::Relaxed)) {
        draw_sprite_frame(sprites, MOUSE_X.get(), MOUSE_Y.get(), POINTER_FRAME, None);
    }
    Flow::Done(())
}

/// The pointer among the cursor's sprites (`MOUSE_SPRITES`), its tip at the frame's corner.
const POINTER_FRAME: u32 = 0;

/// The game over's picture in a frame of any width: it is taken once, at the frame's width of that
/// moment, and drawn at 0, 0 every frame. When the width has changed since (full screen entered or
/// left), it is drawn centred in the canvas's width, and when narrower the columns beside it are
/// made black (they held the location as it was before the fade). Same width: as is.
fn game_over_frame(this: TextCanvas, x: i32, y: i32, picture: ScreenPicture) -> Flow {
    if !enabled() {
        return Flow::RunOriginal;
    }
    let (left, top, right, bottom) = (this.left().get(), this.top().get(), this.right().get(), this.bottom().get());
    let (width, frame) = (picture.width().get(), right - left + 1);
    if width <= 0 || frame <= 0 || width == frame {
        return Flow::RunOriginal;
    }
    let (dx, side) = game_over_place(width, frame);
    let key = (width as u32) << 16 | frame as u32;
    if crate::state().log_camera && GAME_OVER_LOGGED.swap(key, Ordering::Relaxed) != key {
        eprintln!("gorky17: widescreen: game over picture {width} wide in a {frame} frame at x {dx}");
    }
    if let (true, Some(pixels)) = (side > 0, this.pixels().get()) {
        let (pitch, bytes) = (this.pitch().get() as i32, this.pixel_bytes().get() as i32);
        for row in top..=bottom {
            let row = pixels.bytes(pitch.wrapping_mul(row));
            row.bytes(left * bytes).clear_bytes((side * bytes) as u32);
            row.bytes((right + 1 - side) * bytes).clear_bytes((side * bytes) as u32);
        }
    }
    bridge::canvas::screen_rect_draw::original(this, x.wrapping_add(dx), y, picture);
    Flow::Done(())
}

/// `--no-fix-positional-audio`: sounds keep the 640 screen's centre and half width.
pub static ORIGINAL_SOUND_CENTRE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The sound centre's x, from the camera's, for a sound `from_middle` pixels right of the middle of
/// a frame `extra` pixels wider than 640: moved toward it by up to half the extra width.
fn sound_centre_x(from_middle: f64, extra: u32) -> f64 {
    let half = (extra / 2) as f64;
    320.0 + half + from_middle.clamp(-half, half)
}

/// Replacement hook for `sound_place_volume_pan` (the place, volume out, pan out): a positional
/// sound's volume and pan come from its distance to the screen's centre, the camera's x + 320.0
/// and y + 240.0, with full volume within 320 pixels of it all round and no pan within 320 across
/// (half the 640 screen; past them the volume falls by 0.004 a pixel and the pan rises by 0.0008).
/// A wide frame (the last one's width, `frame_extra`: sounds are updated between frames) shows
/// half its extra width more on each side and nothing more above or below, so the centre moves
/// that far toward the sound, sideways only, while the original runs: a sound at the frame's side
/// is heard as one at the 640 screen's side, and one above or below as in 4:3. As is at 640.
pub fn sound_centre(place: Point, volume: Var<f32>, pan: Var<f32>) -> Flow {
    let extra = frame_extra();
    if extra == 0 || ORIGINAL_SOUND_CENTRE.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    // The outputs take the sound's point in the map for a moment. They get back what was in them:
    // for a sound without a place (0, 0, 0) the original leaves the volume it was given.
    let given = (volume.get(), pan.get());
    bridge::characters::world_to_map(volume, pan, place);
    let middle = 320.0 + (extra / 2) as f64;
    let from_middle = volume.get() as f64 - CAMERA.x().get() as f64 - middle;
    let heard = |centre: f64| {
        volume.set(given.0);
        pan.set(given.1);
        SOUND_CENTRE_X.set(centre);
        bridge::sound::sound_place_volume_pan::original(place, volume, pan);
        SOUND_CENTRE_X.set(320.0);
        (volume.get(), pan.get())
    };
    // With the camera log: as heard on a 640 screen with the same middle.
    let narrow = crate::state().log_camera.then(|| heard(middle));
    let centre = sound_centre_x(from_middle, extra);
    let wide = heard(centre);
    if let Some(narrow) = narrow {
        eprintln!(
            "gorky17: widescreen: sound at {:.0},{:.0}, {from_middle:.0} from the middle: volume {:.3} pan {:.3} (640: {:.3} {:.3}; centre x {centre:.0})",
            place.x().get(), place.y().get(), wide.0, wide.1, narrow.0, narrow.1
        );
    }
    Flow::Done(())
}

/// Inside the victory or game over mode's own text draw (`mode_text_draw`).
static IN_MODE_TEXT: AtomicBool = AtomicBool::new(false);

/// Replacement hook for `victory_draw`, `game_over_text_draw` and `game_over_choices_draw`
/// (`original`: its own code): marks the mode's own texts for `game_over_text_x`. Every other
/// text of the menu font drawn while one of these modes is current is placed by its own code and
/// stays: a turn text still showing when the last enemy or hero dies in the enemies' turn (already
/// centred by `message_draw`), damage numbers, the state labels over the characters.
pub fn mode_text_draw(original: impl FnOnce()) -> Flow {
    IN_MODE_TEXT.store(true, Ordering::Relaxed);
    original();
    IN_MODE_TEXT.store(false, Ordering::Relaxed);
    Flow::Done(())
}

/// For `draw_menu_text`'s hook (x, the text's centre): the game over's and the victory's own texts
/// (`mode_text_draw`), centred on 320.0, move right by half the extra width of a wide location
/// frame. The same x otherwise.
pub fn game_over_text_x(x: f32) -> f32 {
    let w = active();
    let original = CURRENT_MODE.get() == Some(VICTORY_MODE) && ORIGINAL_VICTORY_TEXT.load(Ordering::Relaxed);
    if IN_MODE_TEXT.load(Ordering::Relaxed) && !original && w > NARROW && CURRENT_SCREEN.get() == SCREEN_LOCATION {
        x + (w - NARROW) as f32 / 2.0
    } else {
        x
    }
}

// The screen copies (`screen_copy`, `screen_copy_for_fade`, `screen_copy_for_red_fade`) and the
// fade (`fade_draw`, its rows through copied MMX code: `width >> 2` steps of 4 pixels) have an
// MMX path, taken when the game may use MMX (`MMX_ON`), and a plain one (`fade_row`:
// `width >> 1` steps of 2 pixels). A width not a multiple of 4 (854)
// left the last 2 pixels of each row to the MMX path undone (the game over screen's last 2
// columns not red, the fades' not darkened); the plain path does them all.

/// What the game does with its copies of the screen (render/screen_copies.rs).
pub enum CopyUse {
    /// `screen_copy`.
    Copy,
    /// `screen_copy_for_fade` or `screen_copy_for_red_fade`, with its argument and what it tints
    /// the picture faded to.
    CopyForFade(u32, Tint),
    /// `fade_draw`, with its arguments.
    Fade { first: u32, share: u32 },
}

/// Replacement hook for the screen copies and the fade (`what` for the camera log; `original`:
/// its own code): when the width they work with (640 + the frame's extra, as their width patches)
/// isn't a multiple of 4, the original runs with the MMX flag cleared, then it is set back. As is
/// otherwise: in 4:3 and at 768 nothing changes.
///
/// **The fade's frames get no panel layer:** a fade (`fade_draw`) draws a copy of an earlier
/// picture, the scaled panel already in it and darkened with it. The battle's end draws the
/// location once for that copy (`change_location`, before `screen_copy_for_fade`), which leaves
/// that drawing's panel layer waiting for the next Flip: the first fade frame showed the panel at
/// full brightness over the darkened picture, a flash.
/// Nor the letters and pictures the window draws over a twin (`next_lock_is_fade`): the summary's
/// stayed on one of the two flipped twins, at full brightness over every other fade frame.
pub fn without_mmx(what: &str, screen: CopyUse, original: impl FnOnce() -> u32) -> Flow<u32> {
    if let CopyUse::Fade { first, share } = screen {
        crate::platform::mac::display::clear_layer();
        if let Some(r) = crate::state().ddraw.metal.as_mut() {
            r.next_lock_is_fade(first as usize, share as f32 / 256.0);
        }
    } else if let Some(r) = crate::state().ddraw.metal.as_mut() {
        // The copy is of the frame as shown, the interface the window draws included.
        r.next_lock_is_copy(match screen {
            CopyUse::CopyForFade(0, tint) => vec![(0, Tint::None), (1, tint)],
            CopyUse::CopyForFade(1, tint) => vec![(2, tint), (3, Tint::None)],
            CopyUse::CopyForFade(2, _) => vec![(2, Tint::None)],
            _ => vec![(0, Tint::None)],
        });
    }
    if crate::state().log_camera {
        eprintln!(
            "gorky17: widescreen: {what}: extra {} active {} locked {:?} pitch {}",
            frame_extra(), active(), LOCKED_PIXELS.get(), LOCKED_PITCH.get()
        );
    }
    if (NARROW + frame_extra()) % 4 == 0 || !bridge::fades::MMX_ON.get() {
        return Flow::RunOriginal;
    }
    bridge::fades::MMX_ON.set(false);
    let r = original();
    bridge::fades::MMX_ON.set(true);
    Flow::Done(r)
}

/// The cutscene letterbox (PANORAMA_ON; its bars `PANORAMA_HEIGHT` high: the bottom bar covers
/// frame rows 479 − height to 479; `location_mode_draw` draws both bars last). How many of the scaled panel picture's bottom rows (`pw` wide, scaled onto a frame `w` wide,
/// bottom edges together) lie wholly under the letterbox's bottom bar: 0 when it is off.
fn panorama_bar_rows(w: u32, pw: u32) -> u32 {
    if PANORAMA_ON.get() == 0 {
        return 0;
    }
    bar_rows(PANORAMA_HEIGHT.get(), w, pw)
}

/// The picture rows (scale w / pw) wholly inside the bottom `height + 1` frame rows.
fn bar_rows(height: u32, w: u32, pw: u32) -> u32 {
    (((height.min(HEIGHT - 1) + 1) * pw) / w).min(HEIGHT)
}

/// Scales the scratch picture's drawn pixels (rows `top`..480, columns 0..640) onto the frame
/// (`w` wide), bottom edges together. Sharp, for pixel art (area sampling, as "sharp bilinear"):
/// a frame pixel covers 640 / w of a scratch pixel each way (0.75 at 854), so most lie inside
/// one scratch pixel and copy it exactly; only those across an edge between two mix them, by
/// the share each covers. A frame pixel not wholly over drawn pixels (KEY: undrawn) keeps the
/// frame's own: the window's panel layer draws the panel's edges there, sharper.
fn scale_onto(room: Pixels, frame: Pixels, pitch: u32, w: u32, top: u32, pw: u32) {
    let rows = (HEIGHT - top) as usize;
    let stride = (pitch / 2) as usize;
    // Both pictures are `pitch` × 480 bytes (checked by the caller); only rows top..480 are read
    // and written.
    let src = room.bytes((top * pitch) as i32).with_slice(rows * stride, |s| s.to_vec());
    frame.with_slice(HEIGHT as usize * stride, |dst| scale_rows(&src, dst, stride, w, rows, pw));
}

/// `scale_onto`'s work: `src` holds the scratch's rows top..480, `dst` the frame (`stride`
/// pixels a row).
fn scale_rows(src: &[u16], dst: &mut [u16], stride: usize, w: u32, rows: usize, pw: u32) {
    let scale = w as f32 / pw as f32;
    let unpack = |p: u16| [((p >> 11) & 31) as f32, ((p >> 5) & 63) as f32, (p & 31) as f32];
    let first = (HEIGHT as f32 - rows as f32 * scale).floor().max(0.0) as u32;
    // The scratch columns each frame column covers: the same on every row, so worked out once.
    let columns: Vec<([usize; 2], [f32; 2])> = (0..w).map(|fx| cover(fx as f32 / scale, 1.0 / scale, pw as usize)).collect();
    for fy in first..HEIGHT {
        // The scratch rows (relative to `top`) this frame row covers: from `a`, 1 / scale tall.
        let a = rows as f32 - (HEIGHT - fy) as f32 / scale;
        let (ys, wys) = cover(a, 1.0 / scale, rows);
        for (fx, &(xs, wxs)) in columns.iter().enumerate() {
            let mut sum = [0.0f32; 3];
            let mut weight = 0.0;
            for (j, wy) in wys.into_iter().enumerate() {
                for (i, wx) in wxs.into_iter().enumerate() {
                    let p = src[ys[j] * stride + xs[i]];
                    let k = wx * wy;
                    if p != KEY && k > 0.0 {
                        let v = unpack(p);
                        for n in 0..3 {
                            sum[n] += v[n] * k;
                        }
                        weight += k;
                    }
                }
            }
            // Only frame pixels the panel covers whole: the window's layer draws the panel's
            // edges sharply over the frame, so a soft edge here would show beside it.
            if weight >= 0.999 {
                let v = sum.map(|s| s / weight + 0.5);
                dst[fy as usize * stride + fx as usize] = ((v[0] as u16).min(31) << 11) | ((v[1] as u16).min(63) << 5) | (v[2] as u16).min(31);
            }
        }
    }
}

/// In the panel image (game_box.spr, PANEL_SPRITES frame 0) the small buttons' box (the 2 at x 188 and 224, y 433) spans x 185-259
/// from row 16 (y 428) down: a 3-pixel border, then cells of 36 pixels (a 33-pixel button, a
/// 3-pixel separator), and frame 9 is a small button's shutter closed. The camera scrolls at most
/// 50 rows (`CAMERA_BELOW_MAP`, fewer when zoomed) below the map, so
/// the frame shows nothing below the map above y 430: the box from y 428 always covers it.
const BOX_LEFT: i32 = 185;
const BOX_FIRST_BUTTON: i32 = 188;
const BOX_SECOND_BUTTON: i32 = 224;
const BOX_RIGHT: i32 = 259;
const BOX_TOP: i32 = 16;
const BUTTON_TOP: i32 = 21;
const CELL: i32 = 36;
const BUTTON_CLOSED: u32 = 9;

/// The strips beside the centred panel: rows of the panel's small buttons with
/// their shutters closed, as the panel shows a button that can't be used, so the panel spans the
/// frame. Without them the strips showed the rows below the map's bottom, which the camera
/// scrolls into so the map's last rows clear the panel and which nothing draws (in 4:3 the
/// panel always hid them). Each piece of the panel image is drawn clipped to its place with the
/// camera's clip rectangle (which the sprites obey): the box's border against the centred panel,
/// then cells out to the frame's edge.
fn panel_sides(offset: u32, frame_width: u32) {
    let Some(set) = PANEL_SPRITES.get() else { return };
    let (px, py) = (PANEL_X.get(), PANEL_Y.get());
    let (off, w) = (offset as i32, frame_width as i32);
    let clip = (CAMERA.clip_left().get(), CAMERA.clip_right().get());
    let draw = |x: i32, y: i32, frame: u32| bridge::sprites::draw_sprite_frame(set, x, y, frame, None);
    let piece = |x0: i32, x1: i32, source: i32| {
        // Columns x0..=x1 of the frame show the panel image from its column `source` on.
        let (a, b) = (x0.max(0), x1.min(w - 1));
        if b < a {
            return;
        }
        CAMERA.clip_left().set(a);
        CAMERA.clip_right().set(b);
        draw(x0 - source + px, py, 0);
    };
    let mut buttons = Vec::new();
    // Left: the box's right border ends at the panel; cells (separator, button) leftwards.
    let border = off - (BOX_RIGHT - BOX_SECOND_BUTTON - 32);
    piece(border, off - 1, BOX_SECOND_BUTTON + 33);
    let mut x = border - CELL;
    while x + CELL > 0 {
        piece(x, x + CELL - 1, BOX_SECOND_BUTTON - 3);
        buttons.push(x + 3);
        x -= CELL;
    }
    // Right: the box's left border starts at the panel; cells (button, separator) rightwards.
    let start = off + NARROW as i32;
    piece(start, start + 2, BOX_LEFT);
    let mut x = start + 3;
    while x < w {
        piece(x, x + CELL - 1, BOX_FIRST_BUTTON);
        buttons.push(x);
        x += CELL;
    }
    // The shutters, over the whole strip (clipped to the strips only by being placed there).
    CAMERA.clip_left().set(0);
    CAMERA.clip_right().set(w - 1);
    for bx in buttons {
        if bx + 33 > 0 && bx < w && (bx + 33 <= off || bx >= start) {
            draw(bx, py + BUTTON_TOP, BUTTON_CLOSED);
        } else if bx < off {
            // A button cut by the frame's left edge: drawn with the strip's clip.
            CAMERA.clip_right().set(off - 1);
            draw(bx, py + BUTTON_TOP, BUTTON_CLOSED);
            CAMERA.clip_right().set(w - 1);
        }
    }
    CAMERA.clip_left().set(clip.0);
    CAMERA.clip_right().set(clip.1);
}

/// Whether the mouse is over the strips beside the centred panel (`panel_sides`): their boxes,
/// from the box's top edge down.
fn on_panel_sides(offset: u32) -> bool {
    let (x, y) = (MOUSE_X.get(), MOUSE_Y.get());
    let off = offset as i32;
    y >= PANEL_Y.get() + BOX_TOP && y < HEIGHT as i32 && (x < off || x >= off + NARROW as i32)
}

/// `_ftol`: truncation toward zero, as the game's conversions.
fn ftol(v: f64) -> i32 {
    v as i32
}

/// `camera_update_view` (thiscall: the camera, a byte: clamp the position) replaced: the same
/// work, with the visible width capped at `location_width()` instead of 640, and the zoom drawn
/// into a buffer that wide. Only while widescreen is on and not drawing in the original's look
/// (`as_original`); otherwise the original runs.
pub fn update_view(this: Camera, clamp: bool) -> Flow {
    if !enabled() || DRAWN_AS_ORIGINAL.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    let locked_w = LOCKED_WIDTH.get() as i32;
    let locked_h = LOCKED_HEIGHT.get() as i32;
    // The original: min(locked width, 640). Here the cap is the location's view width, the same
    // one `before_draw` gives the frame, so the tick's view and the drawing's agree even while
    // the last lock was of a narrower frame.
    let w = if locked_w < NARROW as i32 { locked_w } else { location_width() as i32 };
    let h = locked_h.min(HEIGHT as i32);
    this.view_width().set(w);
    this.view_height().set(h);
    let scale = this.scale().get() as f64;
    let mut extra_y = 0;
    if CAMERA_BELOW_MAP_ON.get() {
        extra_y = ftol(CAMERA_BELOW_MAP.get() as f64 / scale);
    }
    // Zoomed (scale above the game's constant 1.0) without the hardware zoom: draw into the
    // camera's own buffer (the original: 640 pixels a row; here `width()`); otherwise into the
    // target.
    if scale <= 1.0 || HARDWARE_ZOOM.get() != 0 {
        this.drawing_zoomed().set(false);
        this.pitch().set(LOCKED_PITCH.get());
        this.target().set(LOCKED_PIXELS.get());
    } else {
        wide_zoom_buffer(this);
        this.drawing_zoomed().set(true);
        this.pitch().set(width() * 2);
        this.target().set(this.zoom_buffer().get());
    }
    let x0 = near(w / 2, scale);
    let y0 = near(h / 2, scale);
    this.clip_left().set(x0);
    this.clip_top().set(y0);
    this.clip_right().set((w - x0).min(w - 1));
    this.clip_bottom().set((h - y0).min(h - 1));
    if clamp && CAMERA_UNCLAMPED.get() == 0 {
        let map_w = this.map_width().get();
        let map_h = this.map_height().get();
        let clamp_axis = |pos: i32, high: i32, low: i32| -> i32 {
            // As the original: min(pos, high), then at least low.
            let v = pos.min(high);
            if low > v { low } else { v }
        };
        this.x().set(clamp_axis(this.x().get(), map_w - w + x0, -x0));
        this.y().set(clamp_axis(this.y().get(), extra_y + map_h - h + y0, -y0));
    }
    Flow::Done(())
}

/// The lowest row the camera's view (as `update_view` last worked it out) lets it go to: the
/// map's bottom, plus the rows under the panel while it is shown.
fn lowest_row(camera: Camera) -> i32 {
    let extra_y = if CAMERA_BELOW_MAP_ON.get() { ftol(CAMERA_BELOW_MAP.get() as f64 / camera.scale().get() as f64) } else { 0 };
    extra_y + camera.map_height().get() - camera.view_height().get() + camera.clip_top().get()
}

/// The follow's step toward `lowest` from `y`: a sixth of the way, as its own ease, but at least
/// a row (truncated, the ease stopped 5 rows short: 82 / 6 below 1).
fn follow_down(y: i32, lowest: i32) -> i32 {
    if y >= lowest {
        return lowest;
    }
    (y + (lowest - y) / 6).max(y + 1)
}

/// `--no-floor-in-zoomed-rooms`: the camera follows the party up and down in a room zoomed to fit.
pub static FOLLOWED_IN_ZOOMED_ROOMS: AtomicBool = AtomicBool::new(false);

/// Whether the follow takes the camera to its lowest row (`camera_jump`): a walking location
/// (no battle, no DOLLY under way) zoomed to fit (`scale` above 1 by the fit's base) whose map is
/// no taller than the 640 screen. The original shows such a room whole, but for the 50 rows under
/// the panel (its camera goes at most 50 below the map); zoomed, only 480 / zoom rows fit, and the
/// follow, centring the character, put the floor under the panel (a room 640 × 480 at 764: the
/// camera at y 44 of 82), so the floor's exit was hard to see and reach. Its own aim can't help:
/// the follow caps its y at the 640 screen's lowest (the map's height plus the rows under the
/// panel, minus 480), 39 rows above the zoomed view's. So its moves ease to the lowest row
/// instead: the top is cut (its windows there), and edge scrolling, other code, still moves the
/// camera up, the follow easing it back down afterwards.
fn floor_kept(scale: f64, map_h: i32) -> bool {
    !FOLLOWED_IN_ZOOMED_ROOMS.load(Ordering::Relaxed)
        && base() != 1.0
        && scale > 1.0
        && map_h <= HEIGHT as i32
        && CURRENT_SCREEN.get() == SCREEN_LOCATION
        && bridge::battle::BATTLE_RUNNING.get() == 0
        && !bridge::camera::dolly_moves()
}

#[cfg(test)]
mod tests {
    use super::{below_map_rows, follow_down, bar_rows, battle_summary_x, camera_centre, centred_box, game_over_place, layer_cover, low_bar_height, script_camera_x, screen_message_x, sound_centre_x, cover, fit_scale, level_up_shift, near, to_panel, unzoom};

    #[test]
    fn below_map_matches_the_scaled_low_bar() {
        // 4:3, windowed, or centred HUD keeps the original 50 rows.
        assert_eq!(below_map_rows(640, 718, 1.0, false), 50);
        assert_eq!(below_map_rows(640, 718, 1.0, true), 50);
        assert_eq!(below_map_rows(854, 718, 1.0, false), 50);
        assert_eq!(below_map_rows(854, 718, 1.334375, false), 50);

        // Unzoomed scaled panel: exact floor(52 * w / panel), no gap and bottom row visible.
        for (w, expected) in [(764, 55), (768, 55), (800, 57), (854, 61), (960, 69)] {
            let r = below_map_rows(w, 718, 1.0, true);
            let low_bar = low_bar_height(w, 718);
            assert_eq!(r, expected, "width {w}");
            assert!(480.0 - r as f64 >= 480.0 - low_bar, "no gap at width {w}");
            assert!(480.0 - r as f64 - 1.0 < 480.0 - low_bar, "bottom row visible at width {w}");
        }
        // Fallback panel width 640 (no side buttons).
        let r = below_map_rows(680, 640, 1.0, true);
        let low_bar = low_bar_height(680, 640);
        assert!(480.0 - r as f64 >= 480.0 - low_bar);
        assert!(480.0 - r as f64 - 1.0 < 480.0 - low_bar);

        // Zoomed narrow maps: compensates for _ftol truncation, no gap, bottom row visible,
        // and smooth camera clamp does not clip the integer tick position.
        for w in [764u32, 768, 800, 854, 960] {
            for map_w in [640, 700, 800] {
                if map_w as u32 >= w {
                    continue;
                }
                let s = fit_scale(w, map_w) as f64;
                let r = below_map_rows(w, 718, s, true);
                let low_bar = low_bar_height(w, 718);
                let y0 = near(240, s);
                let extra_y = (r as f64 / s) as i32;
                let map_bottom_y = 240.0 + (240 - extra_y - y0) as f64 * s;
                let last_row_y = 240.0 + (239 - extra_y - y0) as f64 * s;
                assert!(map_bottom_y >= 480.0 - low_bar, "gap at {w}x{map_w}: {map_bottom_y} < {}", 480.0 - low_bar);
                assert!(last_row_y < 480.0 - low_bar, "hidden bottom row at {w}x{map_w}: {last_row_y} >= {}", 480.0 - low_bar);
                assert!((y0 + extra_y) as f64 <= (240.0 - 240.0 / s) + low_bar / s + 1e-9, "smooth clamp clips at {w}x{map_w}");
            }
        }
        assert_eq!(below_map_rows(764, 718, fit_scale(764, 640) as f64, true), 57);
        assert_eq!(below_map_rows(768, 718, fit_scale(768, 640) as f64, true), 56);
        assert_eq!(below_map_rows(854, 718, fit_scale(854, 640) as f64, true), 62);
        assert_eq!(below_map_rows(960, 718, fit_scale(960, 640) as f64, true), 69);
    }

    #[test]
    fn the_follow_reaches_the_lowest_row() {
        // A sixth of the way, then a row at a time; from above or below, never past it.
        assert_eq!(follow_down(44, 82), 50);
        assert_eq!(follow_down(78, 82), 79);
        assert_eq!(follow_down(81, 82), 82);
        assert_eq!(follow_down(82, 82), 82);
        assert_eq!(follow_down(-38, 82), -18);
    }

    #[test]
    fn sharp_scaling_mixes_only_across_pixel_edges() {
        // 854: frame pixel 0 covers source 0..0.75 (all pixel 0); pixel 1 covers 0.75..1.5
        // (a third in pixel 0, two thirds in pixel 1).
        let s = 640.0 / 854.0;
        assert_eq!(cover(0.0, s, 640), ([0, 1], [1.0, 0.0]));
        let (at, share) = cover(s, s, 640);
        assert_eq!(at, [0, 1]);
        assert!((share[0] - 0.333).abs() < 0.01);
        assert_eq!(cover(639.5, 0.4, 640).0, [639, 639]);
    }

    #[test]
    fn tile_picking_undoes_the_zoom() {
        // The middle stays; a point 177 left of it at zoom 1.36 is 130 left in the unzoomed picture.
        assert_eq!(unzoom(427, 854, 1.3611), 427);
        assert_eq!(unzoom(250, 854, 1.3611), 297);
        assert_eq!(unzoom(330, 480, 1.3611), 306);
        // Zoom 1: unchanged.
        assert_eq!(unzoom(600, 854, 1.0), 600);
    }

    #[test]
    fn the_scaled_panel_maps_the_mouse_back() {
        // 854: the inventory button (25,445 in the panel) is at 33,433 (WideScaledPanel.txt).
        // 854, the panel alone: the inventory button (25,445 in the panel) is at 33,433.
        assert_eq!(to_panel(33, 433, 854, 640), (24, 445));
        assert_eq!(to_panel(853, 479, 854, 640), (639, 480 - 1 * 640 / 854));
        assert_eq!(to_panel(0, 0, 640, 640), (0, 0));
        assert_eq!(to_panel(959, 480 - 102, 960, 640), (639, 480 - 68));
        // With a closed button each side (718): the inventory button at 76,438
        // (WideScaledPanel.txt): 64,445 in the picture, 25,445 in the panel (less 39).
        assert_eq!(to_panel(76, 438, 854, 718), (63, 445));
    }

    #[test]
    fn a_narrow_map_is_zoomed_to_fit_never_past_its_edges() {
        // Maps at least as wide as the view, or none: no zoom.
        assert_eq!(fit_scale(854, 2000), 1.0);
        assert_eq!(fit_scale(854, 854), 1.0);
        assert_eq!(fit_scale(854, 0), 1.0);
        // Narrower maps (battles 640, 800, 900; views 768 to 960): the visible part, in whole
        // pixels as the game rounds it, is never wider than the map, and at most 2 pixels less.
        for width in [768u32, 800, 854, 960] {
            for map in [640, 700, 800, 801, 900] {
                if map as u32 >= width {
                    continue;
                }
                let s = fit_scale(width, map);
                let visible = width as i32 - 2 * near(width as i32 / 2, s as f64);
                assert!(visible <= map && visible >= map - 2, "{width} {map}: {s} shows {visible}");
            }
        }
        // 854 for a 640 battle: about 1.334, the view's 107 pixels on each side outside the map.
        let s = fit_scale(854, 640);
        assert!((s - 1.334375).abs() < 1e-5);
        assert_eq!(near(427, s as f64), 107);
    }

    #[test]
    fn the_level_up_popup_ends_centred_and_starts_past_the_edge() {
        // 854: at the target (250) the card (180 wide) is centred: drawn at 337, 427 - 90.
        assert_eq!(level_up_shift(250.0, 700.0, 250.0, 854.0), 87.0);
        // 60 before the start (640, where the card leaves a 640 screen) the number box (60 left
        // of x) is just past the right edge.
        assert_eq!(640.0 + level_up_shift(640.0, 700.0, 250.0, 854.0), 914.0);
        // The slow tail and the start are further out still.
        assert!(700.0 + level_up_shift(700.0, 700.0, 250.0, 854.0) > 914.0);
        // Halfway between the target and that point.
        assert_eq!(445.0 + level_up_shift(445.0, 700.0, 250.0, 854.0), 625.5);
    }

    #[test]
    fn the_camera_puts_the_character_in_the_middle_of_a_wide_frame() {
        assert_eq!(camera_centre(0), 320.0);
        assert_eq!(camera_centre(214), 427.0);
        assert_eq!(camera_centre(128), 384.0);
    }

    #[test]
    fn a_hole_in_the_panel_layer_covers_what_the_window_draws_there() {
        // For every frame pixel the window samples the layer around (x + 0.5) × s, from the
        // bottom; the hole holds that pixel and one more each way.
        for (w, pw) in [(854u32, 718u32), (1024, 718), (854, 640)] {
            let s = pw as f32 / w as f32;
            for fy in [0u32, 200, 399, 400, 479] {
                for fx in [0u32, 1, 426, w - 1] {
                    let (xs, ys) = layer_cover(fx, fy, w, pw);
                    let lx = ((fx as f32 + 0.5) * s) as u32;
                    let ly = (480.0 - (480.0 - (fy as f32 + 0.5)) * s) as u32;
                    for (x, y) in [(lx, ly), (lx.saturating_sub(1), ly.saturating_sub(1)), ((lx + 1).min(pw - 1), (ly + 1).min(479))] {
                        assert!(xs.contains(&x) && ys.contains(&y), "{w} {pw}: frame {fx},{fy} -> layer {x},{y} not in {xs:?} {ys:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_turn_text_is_centred_in_a_wide_frame() {
        assert_eq!(screen_message_x(320, 0), 320);
        assert_eq!(screen_message_x(320, 214), 427); // 854: the middle
        assert_eq!(screen_message_x(320, 640), 640); // 1280
    }

    #[test]
    fn the_battle_summary_box_is_centred_in_each_frames_width() {
        assert_eq!(battle_summary_x(0), 10); // 640: the original's place
        assert_eq!(battle_summary_x(214), 117); // 854
        assert_eq!(battle_summary_x(128), 74); // 768
    }

    #[test]
    fn a_game_over_picture_from_another_width_is_centred() {
        assert_eq!(game_over_place(640, 854), (107, 107)); // taken in a window, shown in full screen
        assert_eq!(game_over_place(854, 640), (-107, 0)); // the other way: its middle shown
        assert_eq!(game_over_place(768, 854), (43, 43));
    }

    #[test]
    fn a_scripts_camera_move_ends_in_the_middle_of_a_wide_frame() {
        // The game takes 320 off the point (as -140h) for the camera's x; the point is then at
        // its map x minus the camera's x in the frame.
        let goal = |x: u32, extra: u32| script_camera_x(x, extra).wrapping_add(0xffff_fec0) as i32;
        assert_eq!(371 - goal(371, 0), 320);
        assert_eq!(371 - goal(371, 214), 427);
        assert_eq!(goal(371, 214), -56);
    }

    #[test]
    fn sounds_on_a_wide_screen_are_heard_as_on_screen() {
        // 640: the original's centre, wherever the sound is.
        assert_eq!(sound_centre_x(500.0, 0), 320.0);
        // 854, its middle at 427: at the frame's sides 320 from the centre, as at the 640 screen's.
        assert_eq!(427.0 + 427.0 - sound_centre_x(427.0, 214), 320.0);
        assert_eq!(sound_centre_x(-427.0, 214), 320.0);
        // Above, below or near the middle: no distance across, so only the height counts.
        assert_eq!(sound_centre_x(0.0, 214), 427.0);
        assert_eq!(sound_centre_x(-60.0, 214), 367.0);
    }

    #[test]
    fn the_squeeze_sprite_box_is_centred_in_the_wide_frame() {
        // The loading animation's first frame, 172 x 177 (width in the low 15 bits, height in
        // the high 16), as the squeeze drew it in an 854 frame: x 341-512, y 151-327.
        assert_eq!(centred_box(854, 177 << 16 | 172), (341, 151, 172, 177));
        assert_eq!(centred_box(640, 177 << 16 | 172), (234, 151, 172, 177));
        // Never past the screen.
        assert_eq!(centred_box(640, 600 << 16 | 0x7fff), (0, 0, 640, 480));
    }

    #[test]
    fn the_letterbox_hides_only_panel_rows_wholly_under_its_bar() {
        // 42-row bars (the game's setting) at 854, the panel picture 718 wide: frame rows 437-479.
        assert_eq!(bar_rows(42, 854, 718), 36);
        // Picture row 444 (480 - 36) starts at frame row 480 - 36 x 854/718 = 437.2: under the bar.
        assert!(480.0 - 36.0 * 854.0 / 718.0 >= 437.0);
        // Row 443 starts above it: kept.
        assert!(480.0 - 37.0 * 854.0 / 718.0 < 437.0);
    }
}
