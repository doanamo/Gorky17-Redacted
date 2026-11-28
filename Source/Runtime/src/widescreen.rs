//! widescreen.rs: a wider picture of the location in full screen, never past the scenery's edges.
//!
//! **The original** draws a 640×480 screen. The location's camera (object 0x54c100) keeps the
//! view's top-left corner (+0x58/+0x5c) inside the map (+0x68/+0x6c): `camera_update_view`
//! (`f_00430070`) sets the visible size (+0x60/+0x64) from the size the last lock of the render
//! target reported (0x53d52c/0x53d530, `lock_render_target`), **capped at 640×480**, and clamps
//! the position to `[0, map − visible]` (more room while zoomed). Walking maps are much larger
//! than the screen (2000×1892 in the battle repro); battles are exactly 640×480.
//!
//! **Here:** the screen's surfaces are `width()` pixels wide, set once at start: the widest
//! display's shape (854 for 16:9, 768 for 16:10; main.rs, window.rs `widest_display`), 640 with
//! `--no-widescreen` and in background runs. Each frame has an **active width**, at most that:
//! what the game is told the screen is (Lock's reported width, so 0x53d52c), what the 3D
//! projection is built for (0x51cbc0) and what the window shows (display.rs: the frame's first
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
//! game's zoom value (0x51eccc) and its target (0x51dff0), since a dozen functions read them
//! (picking, the projection, battle code): `sync_zoom` puts it in (and takes a changed one out)
//! before every tick and drawing, `zoom_to` scales a new target, and a value below the base is
//! one the game reset (to 1.0), which gets the base again. The zoom draws into the camera's own
//! buffer (+0x44), made `width()` pixels wide here (`wide_zoom_buffer`).
//! **The interface** stays as in 4:3, in the middle (`interface`): the battle panel's functions
//! run with the drawing target and the mouse shifted by half the extra width. Other screens
//! (inventory, map, menus) are 640 frames, which the window shows centred.
//! `--widescreen WIDTH` (for tests): that width in a window too (even, 640 to 960);
//! `--widescreen-surfaces WIDTH`: surfaces that wide, frames 640 (a window on a wide display).

use bridge::raw::{rd32, rd8, wr16, wr32, wr8, Cpu};
use std::sync::atomic::{AtomicU32, Ordering};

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
/// `--widescreen WIDTH`: that width in a window too (tests and repros).
static FORCED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The width of the frame being drawn (the active width), at most WIDTH.
static ACTIVE: AtomicU32 = AtomicU32::new(NARROW);

const SCREEN: u32 = 0x0053_d0c8; // the current screen: 1 = the location
const CAMERA: u32 = 0x0054_c100;
/// The size the last lock of the render target reported (lock_render_target).
const LOCKED_WIDTH: u32 = 0x0053_d52c;
const LOCKED_HEIGHT: u32 = 0x0053_d530;
/// The 3D projection's screen size (camera_build_projection), set by apply_device from the
/// renderer's 640×480.
const PROJECTION_WIDTH: u32 = 0x0051_cbc0;
/// The renderer object (a pointer): +8/+0xc its width and height, from the display mode.
const RENDERER: u32 = 0x0054_b138;
/// Floats: the 3D picture's centre x (320.0 in the original) and its x scale.
const VIEW_CENTRE_X: u32 = 0x0054_5688;
const VIEW_SCALE_X: u32 = 0x0054_5690;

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

/// Whether widescreen is on at all.
pub fn enabled() -> bool {
    width() > NARROW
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
    if rd32(CAMERA + 0x68) as i32 > 0 { wanted() } else { NARROW }
}

/// The base zoom wanted now: the fit for the location's map, 1.0 elsewhere.
fn wanted_base() -> f32 {
    if !enabled() || rd32(SCREEN) != 1 {
        return 1.0;
    }
    fit_scale(location_width(), rd32(CAMERA + 0x68) as i32)
}

/// The game's zoom value and its target (floats, 1.0 to 2.0 in the original).
const ZOOM_TARGET: u32 = 0x0051_dff0;
/// The base zoom put into ZOOM and ZOOM_TARGET (f32 bits).
static BASE: AtomicU32 = AtomicU32::new(0x3f80_0000);

fn base() -> f32 {
    f32::from_bits(BASE.load(Ordering::Relaxed))
}

/// Puts the wanted base zoom into the game's zoom value and target: a value below the base is
/// the game's own (it reset it), so it gets the base; a changed base replaces the old one.
pub fn sync_zoom() {
    if !enabled() {
        return;
    }
    let (applied, wanted) = (base(), wanted_base());
    for at in [crate::zoom::ZOOM, ZOOM_TARGET] {
        let mut v = f32::from_bits(rd32(at));
        if !v.is_finite() {
            continue;
        }
        if v < applied * 0.9999 {
            v *= applied;
        }
        if wanted != applied {
            v = v / applied * wanted;
        }
        wr32(at, v.to_bits());
    }
    BASE.store(wanted.to_bits(), Ordering::Relaxed);
}

/// Inside our call of `zoom_to`'s original.
static IN_ZOOM_TO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const ZOOM_TO: u32 = 0x0042_0030;

/// `zoom_to` (`f_00420030`, cdecl, a target and a step) replaced: the original (it clamps the
/// target to 1.0–2.0), then the target times the base zoom.
pub fn zoom_to(c: &mut Cpu) -> bool {
    if !enabled() || IN_ZOOM_TO.load(Ordering::Relaxed) || base() == 1.0 {
        return false;
    }
    let args = [rd32(c.esp + 4), rd32(c.esp + 8)];
    IN_ZOOM_TO.store(true, Ordering::Relaxed);
    let result = bridge::raw::call_guest(c, ZOOM_TO, &args);
    IN_ZOOM_TO.store(false, Ordering::Relaxed);
    let t = f32::from_bits(rd32(ZOOM_TARGET));
    if t.is_finite() {
        wr32(ZOOM_TARGET, (t * base()).to_bits());
    }
    c.eax = result;
    c.esp += 4; // cdecl: only the return address
    true
}

// `screen_to_ground` (`f_00497b90`, cdecl: pointers to a screen x and y, overwritten with the
// ground point under it): the battle's tile picking, called by the movement, step, aim and
// target modes (hover and click; in the battle repro from 0x454ee7, 0x45574a, 0x4561c9). It adds
// the camera's view and unprojects through `f_00496790` (the battles take its perspective
// path, 0x5a5b80 set). Seen in the battle repro: the tile it picks is the one under the point
// of the *unzoomed* picture, so with the zoom (1.36) it was further from the frame's middle
// than the mouse (the zoom only stretches the finished picture around the middle;
// `f_00496a00`, the unit picking, undoes that stretch on the mouse itself). The original zooms
// only for critical hits, when nothing is picked; a map zoomed to fit a wide frame stays
// zoomed, so every hover and click on the battle grid was off.

/// `--original-tile-picking`: the battle's tiles picked as if the picture were not zoomed.
pub static ORIGINAL_TILE_PICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A point of the zoomed picture `size` wide (or high) back in the unzoomed one, as
/// `f_00496a00` works it out (without the camera): (p − size / 2) / zoom + size / 2, truncated
/// toward zero as `_ftol` does.
fn unzoom(p: i32, size: i32, zoom: f32) -> i32 {
    let half = size / 2;
    ((p - half) as f32 / zoom) as i32 + half
}

/// Replacement hook for `screen_to_ground`: while a map is zoomed to fit (the base zoom isn't
/// 1), the screen point is moved back through the zoom first, then the original runs (false).
pub fn screen_to_ground(c: &mut Cpu) -> bool {
    let zoom = f32::from_bits(rd32(crate::zoom::ZOOM));
    if base() == 1.0 || !zoom.is_finite() || zoom <= 0.0 || ORIGINAL_TILE_PICKING.load(Ordering::Relaxed) {
        return false;
    }
    let (px, py) = (rd32(c.esp + 4), rd32(c.esp + 8));
    // The projection's size the game picks with (the last frame's: `active()` is 640 between frames).
    let (w, h) = (rd32(PROJECTION_WIDTH) as i32, rd32(PROJECTION_WIDTH + 4) as i32);
    wr32(px, unzoom(rd32(px) as i32, w, zoom) as u32);
    wr32(py, unzoom(rd32(py) as i32, h, zoom) as u32);
    false
}

/// The camera's own zoom buffer (+0x44), made `width()` × 480 pixels (the original's holds
/// 640 × 480): allocated once with the game's allocator (`operator new`, 0x402950) and aligned
/// to 32 bytes as the camera's constructor (`f_0042fec0`) does, the old one left alone.
fn wide_zoom_buffer(this: u32, c: &mut Cpu) {
    static DONE: AtomicU32 = AtomicU32::new(0);
    if DONE.load(Ordering::Relaxed) == this {
        return;
    }
    let size = width() * HEIGHT * 2 + 0x40;
    let saved = (c.eax, c.ecx, c.edx);
    let block = bridge::raw::call_guest(c, 0x0040_2950, &[size]);
    (c.eax, c.ecx, c.edx) = saved;
    if block == 0 {
        return;
    }
    let aligned = (block + 0x23) & !0x1f;
    wr32(aligned - 4, block);
    wr32(this + 0x44, aligned);
    DONE.store(this, Ordering::Relaxed);
}

/// Before `draw_screen`: the frame's active width, and the projection built for it.
pub fn before_draw() {
    if !enabled() {
        return;
    }
    sync_zoom();
    let w = match rd32(SCREEN) {
        1 => location_width(),
        3 => crate::wide_menu::width(wanted()),
        _ => NARROW,
    };
    ACTIVE.store(w, Ordering::Relaxed);
    wr32(PROJECTION_WIDTH, w);
    camera_centre_sync();
    // The renderer object's width (+8, the display mode's 640): the render APIs' view set-ups
    // (four copies: `f_0040a4c0`, `f_0040b300`, `f_0040d610`, `f_0040e0b0`, run while drawing)
    // work the 3D picture's centre and scale out from it, and a clip (`f_0040be60`) and a row
    // clear (`f_00408680`) use it. Kept at the frame's width; the set-up at start saw 640.
    let renderer = rd32(RENDERER);
    if renderer != 0 {
        wr32(renderer + 8, w);
        // The rectangle `clear_target` (`f_00408650`) gives Direct3D's Clear2 (+0x20: left, top,
        // right, bottom; set up for 640 × 480): the fades clear the whole frame.
        if rd32(renderer + 0x20) == 0 && (NARROW..=WIDEST).contains(&rd32(renderer + 0x28)) {
            wr32(renderer + 0x28, w);
        }
    }
    set_view_x(w);
    set_shadow_grid(w);
    set_below_map(w);
}

/// How far the location's camera may scroll below the map's bottom while the panel is shown
/// (0x51f668, an int the camera code reads each time: `f_00430080`, `camera_move_to`
/// (`f_00430200`), `f_0045c060`; 50 rows, so the map ends at y 430, under the top of the
/// panel's lowest part, the small-button box at y 428). With the panel scaled by `w` / 640 the
/// box's top is 52 × scale rows from the bottom, so the limit scales too.
const BELOW_MAP: u32 = 0x0051_f668;
const BELOW_MAP_ROWS: u32 = 50;
fn set_below_map(w: u32) {
    let p = panel_width();
    let rows = if scaled_hud() { (BELOW_MAP_ROWS * w + p / 2) / p } else { BELOW_MAP_ROWS };
    wr32(BELOW_MAP, rows);
}

/// The shadow tiles (Direct3D path): 64 cells of 0x34 bytes at 0x54b200, row by row, 8 to a
/// row; a cell's screen rectangle is floats at +0x14 (x0), +0x18 (y0), +0x1c (x1), +0x20 (y1).
/// `f_0040cf70` makes them once, when the shadow texture is created, for a 640 × 480 screen
/// (cells of 80 × 60 pixels); the casters are placed by the projection's width (0x51cbc0,
/// `shadow_project_caster`), so a wider frame needs wider cells: the 8 columns spread over `w`.
const SHADOW_CELLS: u32 = 0x0054_b200;
fn set_shadow_grid(w: u32) {
    // Only once made (the software renderer never makes them): cell 0's right edge is 80.
    if f32::from_bits(rd32(SHADOW_CELLS + 0x1c)) <= 0.0 {
        return;
    }
    for k in 0..64u32 {
        let cell = SHADOW_CELLS + k * 0x34;
        let col = k % 8;
        wr32(cell + 0x14, ((col * w) as f32 / 8.0).to_bits());
        wr32(cell + 0x1c, (((col + 1) * w) as f32 / 8.0).to_bits());
    }
}

/// The 3D picture's centre and horizontal scale for a frame `w` wide, as the view set-ups work
/// them out (so the frame's first drawing has them before any set-up runs): the centre is
/// width × 0.5 (0x508368), the scale the centre × 0.996 (0x508340) with the flag 0x545694, else
/// × 0.998 (0x508338).
fn set_view_x(w: u32) {
    let centre = w as f32 * f32::from_bits(rd32(0x0050_8368));
    let factor = if rd8(0x0054_5694) != 0 { 0x0050_8340 } else { 0x0050_8338 };
    wr32(VIEW_CENTRE_X, centre.to_bits());
    wr32(VIEW_SCALE_X, (f32::from_bits(rd32(factor)) * centre).to_bits());
}

/// Where `draw_screen` calls the location's drawing (`f_0042da80`, a jump to `location_frame`):
/// the return address of that call.
const FROM_DRAW_SCREEN: u32 = 0x0040_5e46;

/// `f_0042da80` (the jump to `location_frame`) called: from anywhere but `draw_screen` (the
/// fades between locations, `f_0041ef60` and `f_0041f090`, draw the location once, copy it
/// and present darker copies of it), the frame gets the location's width as `before_draw`
/// gives it, and keeps it for the fade's frames until the loading screen starts (`after_draw`
/// from `start_loading_animation`'s hook) or the next `draw_screen`. Always false: the
/// original runs.
pub fn location_frame_outside(c: &mut Cpu) -> bool {
    if enabled() && rd32(c.esp) != FROM_DRAW_SCREEN {
        before_draw();
        if crate::state().log_camera {
            eprintln!("gorky17: widescreen: location drawn for a fade from {:#x}, frame {} wide", rd32(c.esp), active());
        }
    }
    false
}

/// `--original-loading-spinner`: the squeeze's sprite stays on the screen under the loading
/// screen (its right part shows beside the loading spinner in a wide frame).
pub static ORIGINAL_LOADING_SPINNER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The loading animation (a sprite set: `draw_sprite_frame`'s this), its frame count and its
/// frames' table (+4 of each: width in the low 15 bits, height in the high 16).
const LOADING_ANIMATION: u32 = 0x0054_c528;
const LOADING_FRAMES: u32 = 0x0054_c530;
const LOADING_FRAME_TABLE: u32 = 0x0054_c534;
/// `lock_screen` (`f_004080c0`: pointer out, pitch out, wait) and `unlock_screen`
/// (`f_004081c0`); where the game keeps the locked screen's pointer and pitch.
const LOCK_SCREEN: u32 = 0x0040_80c0;
const UNLOCK_SCREEN: u32 = 0x0040_81c0;
const SCREEN_POINTER: u32 = 0x0053_d668;
const SCREEN_PITCH: u32 = 0x0053_d664;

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
pub fn before_loading(c: &mut Cpu) {
    let w = active();
    if !enabled() || w <= NARROW || ORIGINAL_LOADING_SPINNER.load(Ordering::Relaxed) {
        return;
    }
    let (frames, table) = (rd32(LOADING_FRAMES), rd32(LOADING_FRAME_TABLE));
    if rd32(LOADING_ANIMATION) == 0 || frames == 0 || frames > 10_000 || table == 0 {
        return;
    }
    let (x, y, bw, bh) = centred_box(w, rd32(table + 4));
    let saved = (c.eax, c.ecx, c.edx, rd32(SCREEN_POINTER), rd32(SCREEN_PITCH));
    if bridge::raw::call_guest(c, LOCK_SCREEN, &[SCREEN_POINTER, SCREEN_PITCH, 1]) & 0xff != 0 {
        let (pixels, pitch) = (rd32(SCREEN_POINTER), rd32(SCREEN_PITCH));
        for row in y..y + bh {
            for col in x..x + bw {
                wr16(pixels + row * pitch + col * 2, 0);
            }
        }
        bridge::raw::call_guest(c, UNLOCK_SCREEN, &[]);
        if crate::state().log_camera {
            eprintln!("gorky17: widescreen: loading starts after a {w} wide frame: cleared the squeeze's sprite at {x},{y} {bw}x{bh}");
        }
    }
    (c.eax, c.ecx, c.edx) = (saved.0, saved.1, saved.2);
    wr32(SCREEN_POINTER, saved.3);
    wr32(SCREEN_PITCH, saved.4);
}

/// After `draw_screen`: everything else (videos, loading screens) is 640 wide.
pub fn after_draw() {
    if enabled() {
        ACTIVE.store(NARROW, Ordering::Relaxed);
    }
}

/// The float the camera's follow code subtracts from a point to put it in the screen's middle
/// (320.0; read only by the five places below).
const CAMERA_CENTRE_X: u32 = 0x0050_8e34;
pub const CAMERA_EASE_TO_POINT: u32 = 0x0045_c160;
/// `--original-camera-centre`: the camera puts the character at x 320 of a wide frame.
pub static ORIGINAL_CAMERA_CENTRE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Inside our call of an original with an `--original-…` switch (a camera ease, the battle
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
/// in: 0x508e34 gets that (the last two also take the centre as the camera + 140h: the width
/// patches `camera_ease_centre`, `camera_ease_between_centre`, the same half width).
fn camera_centre_sync() {
    let extra = if ORIGINAL_CAMERA_CENTRE.load(Ordering::Relaxed) { 0 } else { frame_extra() };
    wr32(CAMERA_CENTRE_X, camera_centre(extra).to_bits());
}

/// Replacement hooks for `f_0045c160` and `f_0045c270` (cdecl, plain `ret`; 2 and 1 arguments):
/// with `--original-camera-centre`, the original runs with `frame_extra` 0 (its patched 140h is
/// 320, as the float). False (the original as is) otherwise.
pub fn camera_ease(c: &mut Cpu, function: u32) -> bool {
    if !ORIGINAL_CAMERA_CENTRE.load(Ordering::Relaxed) || IN_ORIGINAL.load(Ordering::Relaxed) {
        return false;
    }
    let args: Vec<u32> = (1..=if function == CAMERA_EASE_TO_POINT { 2 } else { 1 }).map(|i| rd32(c.esp + 4 * i)).collect();
    IN_ORIGINAL.store(true, Ordering::Relaxed);
    let r = bridge::raw::call_guest(c, function, &args);
    IN_ORIGINAL.store(false, Ordering::Relaxed);
    c.eax = r;
    c.esp += 4; // only the return address
    true
}

// The script camera move's constructor (`f_004c8f40`, thiscall, `ret 8`): its arguments are a
// screen point (x, y), and the move's goal is the camera at x - 320 (`add eax,-140h`), y - 240.

/// `camera_move_to` (`f_00430200`, thiscall: x, y). The scriptlet runner (`f_00478980`) jumps the
/// camera with it to an object's middle - 320 (`lea edx,[ecx+eax-140h]`), returning to 0x478cfb.
pub const CAMERA_MOVE_TO: u32 = 0x0043_0200;
const SCRIPTLET_CAMERA_JUMP_RETURN: u32 = 0x0047_8cfb;

/// The x (a map position) a script's camera move or jump is given, moved left by half the extra
/// width: the game puts the camera at x - 320, so the point would be at 320 of the frame; now the
/// camera goes to x - (320 + extra / 2) and the point is in the middle (427 at 854).
fn script_camera_x(x: u32, extra: u32) -> u32 {
    x.wrapping_sub(extra / 2)
}

/// Replacement hook for `f_004c8f40` and `camera_move_to` (from the scriptlet runner only): in a
/// wide frame, moves the x argument left by half the extra width; the original then runs as is
/// (false), its distance check included. Not with `--original-camera-centre`.
pub fn camera_move(c: &mut Cpu, function: u32) -> bool {
    if function == CAMERA_MOVE_TO && rd32(c.esp) != SCRIPTLET_CAMERA_JUMP_RETURN {
        return false;
    }
    let extra = if ORIGINAL_CAMERA_CENTRE.load(Ordering::Relaxed) { 0 } else { frame_extra() };
    let x = rd32(c.esp + 4);
    if crate::state().log_camera {
        let what = if function == CAMERA_MOVE_TO { "jump" } else { "move" };
        eprintln!("camera: script {what} to {} {} (extra {extra})", x as i32, rd32(c.esp + 8) as i32);
    }
    wr32(c.esp + 4, script_camera_x(x, extra));
    false
}

/// The battle summary (the mode 0x650460, vtable 0x508c40; after the victory mode 0x64fd68): its
/// start `battle_summary_start` (`f_00451d70`, thiscall, plain `ret`) puts the box at x 10
/// (`mov eax,0Ah`, a width patch now: + half the extra width, `battle_summary_x`), y 50 (+0x260,
/// +0x264), places the scroll bar from them, and the first time (the flag 0x52479c set) moves the
/// Close button's rectangle (0x524788: left, top, right, bottom) by the box's x and y.
pub const BATTLE_SUMMARY_START: u32 = 0x0045_1d70;
const SUMMARY_RECT_UNMOVED: u32 = 0x0052_479c;
const SUMMARY_RECT: u32 = 0x0052_4788;
/// `--original-battle-summary`: the summary box at x 10 of a wide frame (left of the middle).
pub static ORIGINAL_BATTLE_SUMMARY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Replacement hook for `battle_summary_start`: the box's x now depends on the frame's width, so
/// a rectangle moved by an earlier summary (its x and y still in the object) is moved back and
/// the flag set again: the start then moves it by this summary's place. Then the original runs
/// as is (false), or with `--original-battle-summary` with `frame_extra` 0 (x 10).
pub fn battle_summary_start(c: &mut Cpu) -> bool {
    if IN_ORIGINAL.load(Ordering::Relaxed) {
        return false;
    }
    let this = c.ecx;
    if rd32(SUMMARY_RECT_UNMOVED) == 0 {
        let (x, y) = (rd32(this + 0x260), rd32(this + 0x264));
        for (i, d) in [x, y, x, y].into_iter().enumerate() {
            let at = SUMMARY_RECT + 4 * i as u32;
            wr32(at, rd32(at).wrapping_sub(d));
        }
        wr32(SUMMARY_RECT_UNMOVED, 1);
    }
    if !ORIGINAL_BATTLE_SUMMARY.load(Ordering::Relaxed) {
        if crate::state().log_camera {
            eprintln!("gorky17: widescreen: battle summary at x {}", battle_summary_x(frame_extra()));
        }
        return false;
    }
    IN_ORIGINAL.store(true, Ordering::Relaxed);
    let r = bridge::raw::call_guest(c, BATTLE_SUMMARY_START, &[]);
    IN_ORIGINAL.store(false, Ordering::Relaxed);
    c.eax = r;
    c.esp += 4; // only the return address
    true
}

// The summary's update and draw (vtable 0x508c40, `this` in ecx, plain `ret`):
// `battle_summary_update` (`f_00451f60`: the scroll bar, the Close button's rectangle under the
// mouse) and `battle_summary_draw` (`f_00452120`: the box from +0x260, +0x264, the Close text
// from the rectangle, the scroll bar). All were placed once by the start, for that moment's
// width, so a summary started in a wide frame stayed at x 117 when full screen was left.

/// The box's x in the summary, and the scroll bar's x (the scroll bar object at +0x268 keeps its
/// place at +8: `f_004ae8d0`, given the box's x + 24Fh by the start).
const SUMMARY_X: u32 = 0x260;
const SUMMARY_SCROLL_X: u32 = 0x268 + 8;

/// The summary box's x for a frame `extra` pixels wider than 640 (centred; 10 at 640).
fn battle_summary_x(extra: u32) -> u32 {
    10 + extra / 2
}

/// Replacement hook for `battle_summary_update` and `battle_summary_draw`: if the frame's width
/// changed since the box was placed, moves the box, its scroll bar and the Close rectangle (once
/// the start has moved it: the flag 0x52479c clear) to the new width's place, then the original
/// runs as is (false). `--original-battle-summary` keeps x 10.
pub fn battle_summary_place(c: &mut Cpu) -> bool {
    let extra = if ORIGINAL_BATTLE_SUMMARY.load(Ordering::Relaxed) { 0 } else { frame_extra() };
    let this = c.ecx;
    let x = rd32(this + SUMMARY_X);
    let delta = battle_summary_x(extra).wrapping_sub(x);
    if delta == 0 {
        return false;
    }
    wr32(this + SUMMARY_X, x.wrapping_add(delta));
    let scroll = this + SUMMARY_SCROLL_X;
    wr32(scroll, rd32(scroll).wrapping_add(delta));
    if rd32(SUMMARY_RECT_UNMOVED) == 0 {
        for at in [SUMMARY_RECT, SUMMARY_RECT + 8] {
            wr32(at, rd32(at).wrapping_add(delta));
        }
    }
    if crate::state().log_camera {
        eprintln!("gorky17: widescreen: battle summary moved to x {}", battle_summary_x(extra));
    }
    false
}

/// The turn texts ("Enemy Turn", "Player Turn") are screen messages: `screen_message_init`
/// (`f_004c8ac0`, thiscall; x, y, text, a fourth argument; `ret 10h`) keeps x and y (+0x2fc,
/// +0x300) and the message's draw (`f_004c8d50`) centres the text on them in the menu font. Its
/// only two callers (`f_00454b10`, `f_0045b1b0`) pass x 320 (`push 140h`), the middle of a 640
/// screen, and pin the message to the screen (+0x304 = 1); no other code sets +0x304. The draw
/// (`message_draw`, thiscall, plain `ret`; reached only through the messages' vtable) reads x on
/// every frame, so a pinned message is moved there, by the frame's width of that moment: a text
/// that started in a wide frame stays centred when full screen is left (moving the
/// constructor's x argument once would keep the old width's place).
pub const MESSAGE_DRAW: u32 = 0x004c_8d50;
const MESSAGE_X: u32 = 0x2fc;
const MESSAGE_PINNED: u32 = 0x304;

/// `--original-turn-text`: the turn texts centred on x 320 of a wide frame (left of the middle).
pub static ORIGINAL_TURN_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static IN_MESSAGE_DRAW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The x the last moved message was drawn at (for the camera log: once per change).
static MESSAGE_LOGGED_X: AtomicU32 = AtomicU32::new(0);

/// The x a screen message made for a 640 screen gets in a frame `extra` pixels wider.
fn screen_message_x(x: u32, extra: u32) -> u32 {
    x.wrapping_add(extra / 2)
}

/// Replacement hook for `message_draw`: a pinned message (a turn text) is drawn with its x moved
/// right by half the frame's extra width, then put back; other messages (at a map point, minus
/// the camera), 640 frames and `--original-turn-text` run the original as is (false).
pub fn message_draw(c: &mut Cpu) -> bool {
    let extra = frame_extra();
    if extra == 0 || IN_MESSAGE_DRAW.load(Ordering::Relaxed) || ORIGINAL_TURN_TEXT.load(Ordering::Relaxed) || rd32(c.ecx + MESSAGE_PINNED) == 0 {
        return false;
    }
    let at = c.ecx + MESSAGE_X;
    let x = rd32(at);
    let moved = screen_message_x(x, extra);
    if crate::state().log_camera && MESSAGE_LOGGED_X.swap(moved, Ordering::Relaxed) != moved {
        eprintln!("gorky17: widescreen: screen message at x {moved}");
    }
    wr32(at, moved);
    IN_MESSAGE_DRAW.store(true, Ordering::Relaxed);
    let r = bridge::raw::call_guest(c, MESSAGE_DRAW, &[]);
    IN_MESSAGE_DRAW.store(false, Ordering::Relaxed);
    wr32(at, x);
    c.eax = r;
    c.esp += 4; // the return address (plain ret)
    true
}

// The dialogue box (portrait and lines, e.g. before a battle): `dialogue_load` (`f_00458910`)
// centres it on the 640 screen once, when the dialogue loads: x = (280h - the box's width) / 2
// (0x458dfa; `f_00458ff0` sets 100 instead), y from 0x64f27c, at +0x2b0, +0x2b4. The dialogue
// mode's two draws read them (vtable 0x508df8, `this` in ecx, plain `ret`): `dialogue_draw`
// (`f_00459b40`: the panel, portrait, name and lines) and `dialogue_box_draw` (`f_00459e60`: the
// box's rectangle). Both run with x moved by half the frame's extra width, worked out every frame,
// so the box stays centred when the width changes mid-dialogue (full screen entered or left).
// (A width patch at load would keep the old width's place.)

/// The box's x in the dialogue mode.
const DIALOGUE_X: u32 = 0x2b0;

/// `--original-dialogue-box`: the dialogue box centred on the 640 screen (left of the middle).
pub static ORIGINAL_DIALOGUE_BOX: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static IN_DIALOGUE_DRAW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Replacement hook for `dialogue_draw` and `dialogue_box_draw` (`function`): the original with
/// the box's x moved by `interface_offset` for the call, then put back; as is (false) without a
/// wide frame or with `--original-dialogue-box`.
pub fn dialogue_draw(c: &mut Cpu, function: u32) -> bool {
    let shift = interface_offset();
    if shift == 0 || IN_DIALOGUE_DRAW.load(Ordering::Relaxed) || ORIGINAL_DIALOGUE_BOX.load(Ordering::Relaxed) {
        return false;
    }
    let at = c.ecx + DIALOGUE_X;
    let x = rd32(at);
    wr32(at, x.wrapping_add(shift));
    IN_DIALOGUE_DRAW.store(true, Ordering::Relaxed);
    let r = bridge::raw::call_guest(c, function, &[]);
    IN_DIALOGUE_DRAW.store(false, Ordering::Relaxed);
    wr32(at, x);
    c.eax = r;
    c.esp += 4; // the return address (plain ret)
    true
}

/// `--original-mouse-bounds`: the game's fixed 640s for the mouse stay (frame_extra is 0).
pub static ORIGINAL_MOUSE_BOUNDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The width of the frame the mouse is in, beyond 640: the projection's width (0x51cbc0, the last
/// frame's: `before_draw`), 0 without widescreen. The game's fixed 640s for the mouse (the hooks
/// file's `width` lines: the right edge of `edge_scroll_jump`, `ground_point_act`'s bound,
/// `cursor_text_draw`'s edge) get it added, as `edge_scroll_smooth` already reads 0x51cbc0.
pub fn frame_extra() -> u32 {
    if !enabled() || ORIGINAL_MOUSE_BOUNDS.load(Ordering::Relaxed) || IN_ORIGINAL.load(Ordering::Relaxed) {
        return 0;
    }
    rd32(PROJECTION_WIDTH).clamp(NARROW, width()) - NARROW
}

/// `--centred-hud`: the location's panel stays 640 wide in the middle of a wide frame, with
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

/// The battle panel's drawing and its mouse (the bridge's `panel` and `battle`):
/// `battle_panel_draw` draws the panel and its popups (the item list); `battle_panel_update`,
/// `panel_portrait_at_mouse` and `item_list_update` test the mouse against them. All end with a plain `ret` (no stack
/// arguments popped); two take `this` in ecx.
pub const PANEL_DRAW: u32 = 0x004b_1d50;
pub const PANEL_UPDATE: u32 = 0x004b_2440;
pub const ITEM_LIST_UPDATE: u32 = 0x004b_0f90;
/// The pixels the text canvas is made from (f_004084c0, with the width 0x53d52c).
const CANVAS_PIXELS: u32 = 0x0054_b1e4;
/// The locked render target's pixels (lock_render_target; its pitch at 0x53d664).
const LOCKED_PIXELS: u32 = 0x0053_d668;
/// The mouse's x in the game's picture (input.rs gives it; y at +4).
const MOUSE_X: u32 = 0x0053_58b4;
/// The function whose original runs now with the interface moved (0: none), so nested calls
/// and the original's own hook call are left alone.
static INSIDE: AtomicU32 = AtomicU32::new(0);

/// Runs `f` (2D drawing made for a 640 screen) with the drawing target moved `offset` pixels
/// to the right and 640 wide: the camera's target (+0x50, which the 2D drawing writes through,
/// clipped to +0x70..+0x7c; sprites: draw_sprite_frame), the locked picture (0x53d668, as wide
/// as 0x53d52c) and the text canvas's pixels (0x54b1e4: f_004084c0 makes the canvas from it and
/// 0x53d52c for every text, f_0047b4e0). All are put back afterwards.
pub fn with_target_shifted(offset: u32, f: impl FnOnce() -> u32) -> u32 {
    let at = [CAMERA + 0x50, CAMERA + 0x60, CAMERA + 0x70, CAMERA + 0x78, LOCKED_PIXELS, LOCKED_WIDTH, CANVAS_PIXELS];
    let saved = at.map(rd32);
    wr32(CAMERA + 0x50, saved[0] + 2 * offset);
    wr32(CAMERA + 0x60, NARROW.min(saved[1]));
    wr32(CAMERA + 0x70, 0);
    wr32(CAMERA + 0x78, (NARROW - 1).min(saved[3]));
    wr32(LOCKED_PIXELS, saved[4] + 2 * offset);
    wr32(LOCKED_WIDTH, NARROW.min(saved[5]));
    wr32(CANVAS_PIXELS, saved[6] + 2 * offset);
    let r = f();
    for (a, v) in at.into_iter().zip(saved) {
        wr32(a, v);
    }
    r
}

/// Replacement hook for the interface's functions above: the original runs with the
/// interface centred in a wide frame. Drawing: the camera's target (+0x50, which the 2D drawing
/// writes through, clipped to +0x70..+0x7c) starts `interface_offset()` pixels to the right and
/// is 640 wide while it draws. The mouse: its x is `interface_offset()` less while the
/// functions test it against the panel. False (the original as is) without widescreen, in a
/// 640 frame, or inside another one.
pub fn interface(c: &mut Cpu, function: u32) -> bool {
    let offset = interface_offset();
    if offset == 0 || INSIDE.load(Ordering::Relaxed) != 0 {
        return false;
    }
    // Stack arguments passed through as they are (the callee doesn't pop them).
    let args = [rd32(c.esp + 4), rd32(c.esp + 8), rd32(c.esp + 12), rd32(c.esp + 16)];
    INSIDE.store(function, Ordering::Relaxed);
    let result = if function == PANEL_DRAW && scaled_hud() {
        draw_scaled(c, function, &args)
    } else if function == PANEL_DRAW {
        let shown = hide_popups();
        let r = with_target_shifted(offset, || bridge::raw::call_guest(c, function, &args));
        draw_popups(c, shown, active());
        panel_sides(c, offset, active());
        r
    } else if scaled_hud() {
        // The mouse in the panel's own picture (the inverse of `draw_scaled`), less the closed
        // button on the left: the panel's own 640 × 480.
        let (x, y) = (rd32(MOUSE_X), rd32(MOUSE_X + 4));
        FRAME_MOUSE.store(((y as u64) << 32) | x as u64, Ordering::Relaxed);
        // The width of the frame the mouse is in (the last frame's; `active()` is 640 again
        // between frames).
        let (px, py) = to_panel(x as i32, y as i32, NARROW + frame_extra(), panel_width());
        wr32(MOUSE_X, px as u32);
        wr32(MOUSE_X + 4, py as u32);
        // The closed buttons are panel too: the mouse over them is not on the ground.
        let on_sides = function == PANEL_UPDATE && on_panel_sides(side());
        wr32(MOUSE_X, (px - side() as i32) as u32);
        let mut r = bridge::raw::call_guest(c, function, &args);
        wr32(MOUSE_X, x);
        wr32(MOUSE_X + 4, y);
        if on_sides && r & 0xff == 0 {
            r = (r & !0xff) | 1;
        }
        r
    } else {
        FRAME_MOUSE.store(((rd32(MOUSE_X + 4) as u64) << 32) | rd32(MOUSE_X) as u64, Ordering::Relaxed);
        wr32(MOUSE_X, rd32(MOUSE_X).wrapping_sub(offset));
        let mut r = bridge::raw::call_guest(c, function, &args);
        wr32(MOUSE_X, rd32(MOUSE_X).wrapping_add(offset));
        // The panel's sides are panel too: the mouse over them is not on the ground.
        if function == PANEL_UPDATE && r & 0xff == 0 && on_panel_sides(offset) {
            r = (r & !0xff) | 1;
        }
        r
    };
    INSIDE.store(0, Ordering::Relaxed);
    c.eax = result;
    c.esp += 4; // only the return address
    true
}

/// The panel's side popups (`battle_panel_draw` draws them first, each when its flag is set; the
/// panel's buttons at the lower right open them): the weapon skills (`weapon_skills_draw`,
/// opened at x 5, the left edge) and the character stats (`stats_popup_draw`, at x 450, the right),
/// each sliding in from its edge of the 640 screen. In a wide frame they are drawn apart from
/// the panel, unscaled, against the frame's own edges: their 640 × 480 placed at the frame's
/// left (weapon skills) or right (stats), clipped to it, so each slides in from the screen's
/// edge. Their updates (`stats_popup_update`, `weapon_skills_update`, called by
/// `battle_panel_update`) get the mouse in the same place (`popup_update_with`).
struct Popup {
    draw: u32,
    update: u32,
    this: u32,
    flag: u32,
    right: bool,
}
const POPUPS: [Popup; 2] = [
    Popup { draw: 0x004a_f450, update: 0x004a_f110, this: 0x006c_5b58, flag: 0x006c_6249, right: false },
    Popup { draw: 0x004a_fe00, update: 0x004a_f890, this: 0x006c_5fd0, flag: 0x006c_624a, right: true },
];
const STATS_POPUP_UPDATE: u32 = 0x004a_f890;

/// Where a popup's 640 × 480 starts in a frame `w` wide: the left edge, or 640 from the right.
fn popup_shift(popup: &Popup, w: u32) -> u32 {
    if popup.right { w.max(NARROW) - NARROW } else { 0 }
}

/// The mouse in the frame (x, y in the low and high halves), as `interface` found it before
/// moving it into the panel's picture.
static FRAME_MOUSE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Clears the popups' flags so the panel's draw leaves them out; which were set.
fn hide_popups() -> [bool; 2] {
    POPUPS.map(|p| {
        let shown = rd8(p.flag) != 0;
        wr8(p.flag, 0);
        shown
    })
}

/// Sets the flags back and draws the shown popups into the frame (`w` wide), each at its edge:
/// the camera's target, the locked picture and the text canvas moved by `popup_shift`, 640 wide.
fn draw_popups(c: &mut Cpu, shown: [bool; 2], w: u32) {
    let at = [CAMERA + 0x50, CAMERA + 0x60, CAMERA + 0x70, CAMERA + 0x78, LOCKED_PIXELS, LOCKED_WIDTH, CANVAS_PIXELS];
    let saved = at.map(rd32);
    let ecx = c.ecx;
    for (popup, shown) in POPUPS.iter().zip(shown) {
        if !shown {
            continue;
        }
        wr8(popup.flag, 1);
        let shift = 2 * popup_shift(popup, w);
        wr32(CAMERA + 0x50, saved[0] + shift);
        wr32(CAMERA + 0x60, NARROW.min(saved[1]));
        wr32(CAMERA + 0x70, 0);
        wr32(CAMERA + 0x78, (NARROW - 1).min(saved[3]));
        wr32(LOCKED_PIXELS, saved[4] + shift);
        wr32(LOCKED_WIDTH, NARROW.min(saved[5]));
        wr32(CANVAS_PIXELS, saved[6] + shift);
        c.ecx = popup.this;
        bridge::raw::call_guest(c, popup.draw, &[]);
    }
    c.ecx = ecx;
    for (a, v) in at.into_iter().zip(saved) {
        wr32(a, v);
    }
}

/// Inside our call of a popup update's original.
static IN_POPUP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The popups' updates (called by popup_slide.rs's hooks, `this` the popup): inside
/// `battle_panel_update` moved by `interface`, runs `original` (the update's own code) with the
/// frame's mouse less the popup's shift (the place `draw_popups` draws it) and gives its result.
/// None (the original as is) anywhere else.
pub fn popup_update_with<H: bridge::Handle>(function: bridge::Function, this: H, original: impl FnOnce() -> u32) -> Option<u32> {
    let function = bridge::raw::address(function);
    // A call of the original by our own code coming back: left alone.
    if IN_POPUP.load(Ordering::Relaxed) {
        return None;
    }
    if INSIDE.load(Ordering::Relaxed) == 0 && function == STATS_POPUP_UPDATE {
        return level_up_update(bridge::raw::address_of(this), original);
    }
    if INSIDE.load(Ordering::Relaxed) != PANEL_UPDATE {
        return None;
    }
    let popup = POPUPS.iter().find(|p| p.update == function)?;
    IN_POPUP.store(true, Ordering::Relaxed);
    let mouse = FRAME_MOUSE.load(Ordering::Relaxed);
    let (x, y) = (mouse as u32, (mouse >> 32) as u32);
    let moved = (rd32(MOUSE_X), rd32(MOUSE_X + 4));
    wr32(MOUSE_X, x.wrapping_sub(popup_shift(popup, NARROW + frame_extra())));
    wr32(MOUSE_X + 4, y);
    let r = original();
    IN_POPUP.store(false, Ordering::Relaxed);
    wr32(MOUSE_X, moved.0);
    wr32(MOUSE_X + 4, moved.1);
    Some(r)
}

/// The level-up screen: `hero_add_experience` (`f_0048fa30`) opens the stats popup with points to
/// spend (`stats_popup_open` at x 250, y 40, the 640 screen's middle) and makes it the current
/// mode (0x651cbc), so the location's frame draws it (`f_0045ac10`: the mode's draw, the popup's
/// vtable 0x50b650 +8) and the mode's update runs it, not the panel. It slides from x 700
/// (0x52ab88: past the 640 screen's edge, hidden) to its target x (0x52ab90). In a wide frame the
/// original drew it as on a 640 screen: visible at x 700 before it should show, then ending left of
/// the middle. Here its x is moved while it draws (`level_up_draw`) and the mouse as much while it
/// updates (`level_up_update`): by half the extra width at its target, so it ends centred, and the
/// slide stretched so its start lies the whole extra width further right, past the frame's edge.
const MODE: u32 = 0x0065_1cbc;
const STATS_POPUP: u32 = 0x006c_5fd0;
const STATS_POPUP_START_X: u32 = 0x0052_ab88;
const STATS_POPUP_TARGET_X: u32 = 0x0052_ab90;
pub const STATS_POPUP_DRAW: u32 = 0x004a_fe00;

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

/// `--original-level-up`: the level-up screen as on a 640 screen (it shows at x 700 before it
/// slides in and stops left of the middle).
pub static ORIGINAL_LEVEL_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The level-up popup's shift now (0 unless it is the mode in a wide location frame `w` wide).
fn level_up_now(w: u32) -> f32 {
    if ORIGINAL_LEVEL_UP.load(Ordering::Relaxed) || rd32(MODE) != STATS_POPUP || w <= NARROW || rd32(SCREEN) != 1 {
        return 0.0;
    }
    let x = f32::from_bits(rd32(STATS_POPUP + 4));
    level_up_shift(x, rd32(STATS_POPUP_START_X) as i32 as f32, rd32(STATS_POPUP_TARGET_X) as i32 as f32, w as f32)
}

/// Replacement hook for `stats_popup_draw` (thiscall, plain `ret`): as the mode (the level-up), the
/// original runs with the popup's x (+4, a float) moved by `level_up_shift`. False otherwise (the
/// panel's draw and `draw_popups` call it as it is).
pub fn level_up_draw(c: &mut Cpu) -> bool {
    if IN_POPUP.load(Ordering::Relaxed) || INSIDE.load(Ordering::Relaxed) != 0 || c.ecx != STATS_POPUP {
        return false;
    }
    let shift = level_up_now(active());
    if shift == 0.0 {
        return false;
    }
    let x = rd32(STATS_POPUP + 4);
    if crate::state().log_camera {
        eprintln!("gorky17: widescreen: level-up popup x {:.1} drawn at {:.1}", f32::from_bits(x), f32::from_bits(x) + shift);
    }
    wr32(STATS_POPUP + 4, (f32::from_bits(x) + shift).to_bits());
    IN_POPUP.store(true, Ordering::Relaxed);
    let r = bridge::raw::call_guest(c, STATS_POPUP_DRAW, &[]);
    IN_POPUP.store(false, Ordering::Relaxed);
    wr32(STATS_POPUP + 4, x);
    c.eax = r;
    c.esp += 4;
    true
}

/// `stats_popup_update` as the mode (the level-up): the original with the mouse moved back by the
/// popup's shift (the last frame's width), so its buttons are where `level_up_draw` drew them.
fn level_up_update(this: u32, original: impl FnOnce() -> u32) -> Option<u32> {
    if this != STATS_POPUP {
        return None;
    }
    let shift = level_up_now(NARROW + frame_extra()).round() as i32;
    if shift == 0 {
        return None;
    }
    let x = rd32(MOUSE_X);
    wr32(MOUSE_X, (x as i32 - shift) as u32);
    IN_POPUP.store(true, Ordering::Relaxed);
    let r = original();
    IN_POPUP.store(false, Ordering::Relaxed);
    wr32(MOUSE_X, x);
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

/// The locked picture's pitch in bytes (lock_render_target).
const LOCKED_PITCH: u32 = 0x0053_d664;
/// The colour the panel's scratch picture starts as: what the panel leaves undrawn (magenta,
/// the usual see-through colour, which the panel's art doesn't use).
const KEY: u16 = 0xf81f;
/// The scratch picture the panel draws into (`draw_scaled`): as big as the locked picture
/// (`width()` × 480, 2 bytes a pixel), allocated once with the game's allocator.
static SCRATCH: AtomicU32 = AtomicU32::new(0);
fn scratch(c: &mut Cpu, bytes: u32) -> u32 {
    let have = SCRATCH.load(Ordering::Relaxed);
    if have != 0 {
        return have;
    }
    let saved = (c.eax, c.ecx, c.edx);
    let block = bridge::raw::call_guest(c, 0x0040_2950, &[bytes + 0x20]);
    (c.eax, c.ecx, c.edx) = saved;
    let aligned = if block == 0 { 0 } else { (block + 0x1f) & !0x1f };
    SCRATCH.store(aligned, Ordering::Relaxed);
    aligned
}

/// The panel scaled to the frame's width: the original draws it as on a
/// 640 × 480 screen, but into a scratch picture (the camera's target +0x50, the locked
/// picture 0x53d668 and the text canvas 0x54b1e4 moved there, as wide as 640); then the
/// scratch's drawn pixels are scaled by width / 640 onto the frame, the picture's bottom edge
/// on the frame's (the panel and the item list, which rises from it, keep their places relative to
/// it). Smoothed: each frame pixel mixes the 4 nearest drawn pixels, by distance.
fn draw_scaled(c: &mut Cpu, function: u32, args: &[u32; 4]) -> u32 {
    let (locked, pitch) = (rd32(LOCKED_PIXELS), rd32(LOCKED_PITCH));
    let w = active();
    let size = pitch * HEIGHT;
    let inside = |p: u32| p >= locked && p < locked + size;
    let at = [CAMERA + 0x50, CAMERA + 0x60, CAMERA + 0x70, CAMERA + 0x78, LOCKED_PIXELS, LOCKED_WIDTH, CANVAS_PIXELS];
    let saved = at.map(rd32);
    let room = scratch(c, width() * HEIGHT * 2);
    if locked == 0 || room == 0 || size > width() * HEIGHT * 2 || !inside(saved[0]) || !inside(saved[6]) {
        // Not drawing into the locked picture as expected: as on a 640 screen, at the left.
        if crate::state().log_camera {
            eprintln!("gorky17: widescreen: panel not scaled: locked {locked:#x} pitch {pitch} target {:#x} canvas {:#x} scratch {room:#x}", saved[0], saved[6]);
        }
        return bridge::raw::call_guest(c, function, args);
    }
    // The panel's picture: the panel `side` pixels from the left, a closed button each side.
    let (side, pw) = (side(), panel_width());
    // The rows that land in the frame: from 480 − 480 × pw / w down.
    let top = HEIGHT - HEIGHT * pw / w;
    for y in top..HEIGHT {
        // SAFETY: the row lies in the scratch picture (`size` fits it, checked above).
        unsafe { scratch_row(room + y * pitch, pw) }.fill(KEY);
    }
    let to = |p: u32| p - locked + room + 2 * side;
    wr32(CAMERA + 0x50, to(saved[0]));
    wr32(CAMERA + 0x60, NARROW.min(saved[1]));
    wr32(CAMERA + 0x70, 0);
    wr32(CAMERA + 0x78, (NARROW - 1).min(saved[3]));
    wr32(LOCKED_PIXELS, room + 2 * side);
    wr32(LOCKED_WIDTH, NARROW.min(saved[5]));
    wr32(CANVAS_PIXELS, to(saved[6]));
    let shown = hide_popups();
    let r = bridge::raw::call_guest(c, function, args);
    if side > 0 {
        // The closed buttons, into the scratch's picture `pw` wide (its target from column 0).
        wr32(CAMERA + 0x50, to(saved[0]) - 2 * side);
        wr32(CAMERA + 0x60, pw);
        panel_sides(c, side, pw);
    }
    for (a, v) in at.into_iter().zip(saved) {
        wr32(a, v);
    }
    // Under the panel, as the original draws them first.
    draw_popups(c, shown, w);
    // The panel and its item list fill only the bottom rows, most frames the panel's 68: the
    // work below starts at the first drawn row, less one undrawn row, so a frame pixel across
    // the drawn picture's top edge still mixes in an undrawn one (and is left alone).
    // SAFETY: as above; no guest code runs while the rows are read.
    let drawn = (top..HEIGHT).find(|&y| unsafe { scratch_row(room + y * pitch, pw) }.chunks(64).any(|c| c.iter().fold(0, |a, &p| a | (p ^ KEY)) != 0)).unwrap_or(HEIGHT);
    let top = drawn.saturating_sub(1).max(top);
    scale_onto(room, locked, pitch, w, top, pw);
    // The window draws the panel again from its own pixels, scaled once to the screen's
    // (`display::Layer`): sharp there, where the frame's copy would be scaled twice.
    let mut pixels = vec![0u32; (pw * HEIGHT) as usize];
    // The cutscene letterbox's bottom bar (`location_mode_draw`, after the panel) covers the panel
    // in the frame: its rows are left out of the layer, which the window draws over the frame.
    let bar_rows = panorama_bar_rows(w, pw);
    for y in top..HEIGHT - bar_rows {
        // SAFETY: as above.
        let row = unsafe { scratch_row(room + y * pitch, pw) };
        let out = &mut pixels[(y * pw) as usize..((y + 1) * pw) as usize];
        for (o, &p) in out.iter_mut().zip(row.iter()) {
            if p != KEY {
                *o = 0xff00_0000 | crate::direct3d::widen565(p);
            }
        }
    }
    // The first frame row the layer covers (the item list may rise above the panel).
    let first = (top..HEIGHT).find(|&y| (0..pw).any(|x| pixels[(y * pw + x) as usize] != 0)).unwrap_or(HEIGHT);
    let first = (HEIGHT as f32 - (HEIGHT - first) as f32 * w as f32 / pw as f32).floor().max(1.0) as u32 - 1;
    crate::display::set_layer(crate::display::Layer { pixels, width: pw as usize, frame_width: w as usize });
    *PANEL_PLACE.lock().unwrap() = Some(PanelPlace { locked, pitch, w, pw, first });
    r
}

/// The `len` pixels (2 bytes each) of a scratch picture row from guest address `at`.
/// SAFETY: they lie in guest memory, and no guest code writes them while the slice lives.
unsafe fn scratch_row<'a>(at: u32, len: u32) -> &'a mut [u16] {
    unsafe { std::slice::from_raw_parts_mut(bridge::raw::base().add(at as usize) as *mut u16, len as usize) }
}

/// Where this frame's panel layer lies over the frame (`draw_scaled`): the locked picture and its
/// pitch then, the frame's width, the panel picture's (`pw`), the first frame row it covers.
#[derive(Clone, Copy)]
struct PanelPlace {
    locked: u32,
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
    place.filter(|p| enabled() && p.locked != 0 && rd32(LOCKED_PIXELS) == p.locked && rd32(LOCKED_PITCH) == p.pitch)
}

/// True while `draw_over_panel` calls `function`'s original (its hook should let it run).
fn calling_original(function: u32) -> bool {
    OVER_PANEL_CALL.load(Ordering::Relaxed) == function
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

/// Runs a draw the game makes after the panel (`tooltip_draw`, `cursor_text_draw`): the window
/// draws the scaled panel's layer over the frame (`draw_scaled`), which would hide it there. The
/// frame's rows under the layer are compared before and after, and the layer gets a hole where
/// the draw changed a pixel, so the frame's own (with the tooltip) shows. As is without a layer.
pub fn over_panel(c: &mut Cpu, draw: impl FnOnce(&mut Cpu) -> bool) -> bool {
    match panel_place() {
        Some(place) => over_layer(place, || draw(c)),
        None => draw(c),
    }
}

/// `over_panel` for typed hooks: runs `draw` with the layer's hole made where it draws, when
/// there is a panel layer this frame; None (nothing run) without one.
pub fn over_panel_with<R>(draw: impl FnOnce() -> R) -> Option<R> {
    panel_place().map(|place| over_layer(place, draw))
}

/// `over_panel`'s work, with a panel layer at `place`.
fn over_layer<R>(place: PanelPlace, draw: impl FnOnce() -> R) -> R {
    let PanelPlace { locked, pitch, w, pw, first } = place;
    let start = (locked + first * pitch) as usize;
    let len = ((HEIGHT - first) * pitch) as usize;
    // SAFETY: the locked picture is `pitch` × 480 bytes in guest memory (`draw_scaled` checked it).
    let before = unsafe { std::slice::from_raw_parts(bridge::raw::base().add(start), len).to_vec() };
    let r = draw();
    // SAFETY: as above.
    let after = unsafe { std::slice::from_raw_parts(bridge::raw::base().add(start), len) };
    if before == after {
        return r;
    }
    let mut holes = 0;
    crate::display::edit_layer(|layer| {
        if layer.width != pw as usize || layer.frame_width != w as usize {
            return;
        }
        for fy in first..HEIGHT {
            let row = ((fy - first) * pitch) as usize;
            for fx in 0..w {
                let i = row + 2 * fx as usize;
                if before[i..i + 2] != after[i..i + 2] {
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
    if crate::state().log_camera {
        eprintln!("gorky17: widescreen: drawn over the panel: {holes} frame pixels");
    }
    r
}

// `cursor_text_draw` (`f_00455d90`, stdcall, one argument): the text beside the mouse, drawn
// after the panel.

/// The function `draw_over_panel` is calling the original of (0: none).
static OVER_PANEL_CALL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// For a replacement hook (`cursor_text_draw`): runs the original (callee pops `args` arguments: stdcall or thiscall) through
/// `over_panel`. False (the original as is) when it is that call coming back to the hook, or
/// without a panel layer this frame.
pub fn draw_over_panel(c: &mut Cpu, function: u32, args: u32) -> bool {
    if calling_original(function) || panel_place().is_none() {
        return false;
    }
    let values: Vec<u32> = (1..=args).map(|i| rd32(c.esp + 4 * i)).collect();
    over_panel(c, |c| {
        OVER_PANEL_CALL.store(function, Ordering::Relaxed);
        let r = bridge::raw::call_guest(c, function, &values);
        OVER_PANEL_CALL.store(0, Ordering::Relaxed);
        c.eax = r;
        c.esp += 4 + 4 * args; // the return address and the arguments
        true
    })
}

/// The game over screen: a mode (0x64fdc0, vtable 0x508d10). `game_over_start` (`f_00454350`)
/// makes it the current mode and allocates a picture buffer (+0x10) of 0x96064 bytes: a 640 × 480
/// copy of the screen (2 bytes a pixel) and a header. After 90 ticks its update
/// (`game_over_update`, `f_00454380`) fades the location out and copies the locked screen's
/// 640 × 480 into it (`screen_rect_copy`, `f_00434740`, which keeps the size in the header); its
/// draw (`game_over_draw`, `f_004546d0`) puts the copy back at 0, 0 every frame (`screen_rect_draw`,
/// `f_00434930`), and its texts (`f_00454620`, `f_00454700`) are centred on x 320.0
/// (`draw_menu_text`). In a wide frame the copy took only the left 640 columns. Here the copy's
/// width is a width patch (hooks.txt: 640 + the frame's extra), the buffer is made big enough for
/// the widest frame (the surfaces' width: the frame can widen during the wait, full screen), and
/// the texts move right by half the extra width. The choices are picked by y alone.
pub const GAME_OVER_START: u32 = 0x0045_4350;
const GAME_OVER: u32 = 0x0064_fdc0;
/// The victory mode (vtable 0x508d34): its draw (`f_004549c0`) writes the "victory" text (string
/// 0x1f5) with `draw_menu_text` centred on x 320.0, like the game over's texts.
const VICTORY: u32 = 0x0064_fd68;
/// `--original-victory-text`: the victory text centred on x 320 of a wide frame.
pub static ORIGINAL_VICTORY_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const OPERATOR_NEW: u32 = 0x0040_2950;
const OPERATOR_DELETE: u32 = 0x0040_28c0;
/// Inside our call of `game_over_start`'s original.
static IN_GAME_OVER_START: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Replacement hook for `game_over_start` (thiscall, plain `ret`): the original, then, with wide
/// surfaces, its picture buffer replaced by one for `width()` × 480 (the game's own allocator;
/// the old block freed with its `operator delete`, as the mode's exits free the buffer).
pub fn game_over_start(c: &mut Cpu) -> bool {
    if width() <= NARROW || IN_GAME_OVER_START.load(Ordering::Relaxed) || c.ecx != GAME_OVER {
        return false;
    }
    IN_GAME_OVER_START.store(true, Ordering::Relaxed);
    let r = bridge::raw::call_guest(c, GAME_OVER_START, &[]);
    IN_GAME_OVER_START.store(false, Ordering::Relaxed);
    let old = rd32(GAME_OVER + 0x10);
    let bytes = 0x96064 + (width() - NARROW) * HEIGHT * 2;
    let saved = (c.eax, c.ecx, c.edx);
    let block = bridge::raw::call_guest(c, OPERATOR_NEW, &[bytes]);
    if block != 0 {
        bridge::raw::call_guest(c, OPERATOR_DELETE, &[old]);
        wr32(GAME_OVER + 0x10, block);
    }
    (c.eax, c.ecx, c.edx) = saved;
    if crate::state().log_camera {
        eprintln!("gorky17: widescreen: game over buffer {bytes} bytes at {block:#x}");
    }
    c.eax = r;
    c.esp += 4;
    true
}

// `screen_rect_draw` (`f_00434930`, thiscall on the text canvas; x, y, the picture; `ret 0Ch`):
// draws a `screen_rect_copy` picture (header: width, height; pixels from +0x10) at x, y plus the
// canvas's origin (+0xc, +0x10), clipped to its rectangle (+0x14 left, +0x18 top, +0x1c right,
// +0x20 bottom, inclusive); rows at +0x24, +8 bytes apart, +0x28 bytes a pixel.

/// Where `game_over_draw` comes back to from its `screen_rect_draw`.
const GAME_OVER_DRAW_RETURN: u32 = 0x0045_46f4;
/// The game over picture's width when last logged.
static GAME_OVER_LOGGED: AtomicU32 = AtomicU32::new(0);

/// Where a picture `picture` wide goes in a frame `frame` wide: centred (negative when wider), and
/// the columns left uncovered on each side.
fn game_over_place(picture: i32, frame: i32) -> (i32, i32) {
    let x = (frame - picture) / 2;
    (x, x.max(0))
}

/// Replacement hook for `screen_rect_draw`, only for `game_over_draw`'s call: the game over's
/// picture is taken once, at the frame's width of that moment, and drawn at 0, 0 every frame. When
/// the width has changed since (full screen entered or left), it is drawn centred in the canvas's
/// width, and when narrower the columns beside it are made black (they held the location as it was
/// before the fade); then the original runs (false). Same width: as is.
pub fn game_over_picture(c: &mut Cpu) -> bool {
    if rd32(c.esp) != GAME_OVER_DRAW_RETURN || !enabled() {
        return false;
    }
    let canvas = c.ecx;
    let picture = rd32(c.esp + 12);
    let (left, top, right, bottom) = (rd32(canvas + 0x14) as i32, rd32(canvas + 0x18) as i32, rd32(canvas + 0x1c) as i32, rd32(canvas + 0x20) as i32);
    let (width, frame) = (rd32(picture) as i32, right - left + 1);
    if width <= 0 || frame <= 0 || width == frame {
        return false;
    }
    let (x, side) = game_over_place(width, frame);
    if crate::state().log_camera && GAME_OVER_LOGGED.swap((width as u32) << 16 | frame as u32, Ordering::Relaxed) != ((width as u32) << 16 | frame as u32) {
        eprintln!("gorky17: widescreen: game over picture {width} wide in a {frame} frame at x {x}");
    }
    wr32(c.esp + 4, rd32(c.esp + 4).wrapping_add(x as u32));
    if side > 0 {
        let (pitch, pixels, bytes) = (rd32(canvas + 8), rd32(canvas + 0x24), rd32(canvas + 0x28));
        let black = vec![0u8; (side as u32 * bytes) as usize];
        for y in top..=bottom {
            let row = pixels.wrapping_add(pitch.wrapping_mul(y as u32));
            bridge::raw::write_bytes(row.wrapping_add(left as u32 * bytes), &black);
            bridge::raw::write_bytes(row.wrapping_add((right + 1 - side) as u32 * bytes), &black);
        }
    }
    false
}

pub const SOUND_PLACE_VOLUME_PAN: u32 = 0x0043_2a70;
/// The double `sound_place_volume_pan` adds to the camera's x for the screen's centre (320.0;
/// read by that function only).
const SOUND_CENTRE_X: u32 = 0x0050_8a30;
/// Sound settings it reads (floats, read there only): the distance from the centre heard at full
/// volume (320) and the pan's dead zone around the centre (320): half the 640 screen, so a sound
/// on screen plays at full volume and unpanned. (Its others: the volume's fall per pixel past the
/// first, 0.004, and the pan's rise per pixel past the second, 0.0008.)
const SOUND_NEAR: u32 = 0x0063_bd0c;
const SOUND_DEAD_ZONE: u32 = 0x0063_bcdc;
/// `--original-sound-centre`: sounds keep the 640 screen's centre and half width.
pub static ORIGINAL_SOUND_CENTRE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Inside our call of `sound_place_volume_pan`'s original.
static IN_SOUND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The sound centre's x and the near distance and dead zone for a frame `extra` pixels wider than
/// 640, from the settings' values: all move out by half the extra width.
fn sound_widths(extra: u32, near: f32, dead: f32) -> (f64, f32, f32) {
    let half = (extra / 2) as f32;
    (320.0 + half as f64, near + half, dead + half)
}

/// Replacement hook for `sound_place_volume_pan` (`f_00432a70`; cdecl: the place, volume out, pan
/// out; plain `ret`): a positional sound's volume and pan come from its distance to the screen's
/// centre, the camera's x + 320.0, with full volume and no pan within half the screen's width.
/// In a wide frame (the last one's width, `frame_extra`: sounds are updated between frames) the
/// centre, the near distance and the dead zone move out by half the extra width while the
/// original runs, so what is on screen still sounds as in 4:3. False (the original as is) at 640.
pub fn sound_centre(c: &mut Cpu) -> bool {
    let extra = frame_extra();
    if IN_SOUND.load(Ordering::Relaxed) || extra == 0 || ORIGINAL_SOUND_CENTRE.load(Ordering::Relaxed) {
        return false;
    }
    let args = [rd32(c.esp + 4), rd32(c.esp + 8), rd32(c.esp + 12)];
    let (near, dead) = (rd32(SOUND_NEAR), rd32(SOUND_DEAD_ZONE));
    let log = crate::state().log_camera;
    // With the camera log: what the original gives (the function only writes the two outputs).
    let original = if log {
        IN_SOUND.store(true, Ordering::Relaxed);
        bridge::raw::call_guest(c, SOUND_PLACE_VOLUME_PAN, &args);
        IN_SOUND.store(false, Ordering::Relaxed);
        Some((f32::from_bits(rd32(args[1])), f32::from_bits(rd32(args[2]))))
    } else {
        None
    };
    let (centre, wide_near, wide_dead) = sound_widths(extra, f32::from_bits(near), f32::from_bits(dead));
    bridge::raw::write_bytes(SOUND_CENTRE_X, &centre.to_le_bytes());
    wr32(SOUND_NEAR, wide_near.to_bits());
    wr32(SOUND_DEAD_ZONE, wide_dead.to_bits());
    IN_SOUND.store(true, Ordering::Relaxed);
    let r = bridge::raw::call_guest(c, SOUND_PLACE_VOLUME_PAN, &args);
    IN_SOUND.store(false, Ordering::Relaxed);
    bridge::raw::write_bytes(SOUND_CENTRE_X, &320.0f64.to_le_bytes());
    wr32(SOUND_NEAR, near);
    wr32(SOUND_DEAD_ZONE, dead);
    if let Some((volume, pan)) = original {
        eprintln!(
            "gorky17: widescreen: sound at {:.0},{:.0}: volume {:.3} pan {:.3} (original: {volume:.3} {pan:.3}; centre x {centre}, near {wide_near}, dead zone {wide_dead})",
            f32::from_bits(rd32(args[0])), f32::from_bits(rd32(args[0] + 4)), f32::from_bits(rd32(args[1])), f32::from_bits(rd32(args[2]))
        );
    }
    c.eax = r;
    c.esp += 4; // only the return address
    true
}

/// Replacement hook for `draw_menu_text` (thiscall; x, y floats first): while the game over (or
/// the victory) is the mode in a wide location frame, its x moves right by half the extra width (the texts are
/// centred on 320.0), then the original runs. Always false.
pub fn game_over_text(c: &mut Cpu) -> bool {
    let w = active();
    let mode = rd32(MODE);
    let victory = mode == VICTORY && !ORIGINAL_VICTORY_TEXT.load(Ordering::Relaxed);
    if (mode == GAME_OVER || victory) && w > NARROW && rd32(SCREEN) == 1 {
        let x = f32::from_bits(rd32(c.esp + 4));
        wr32(c.esp + 4, (x + (w - NARROW) as f32 / 2.0).to_bits());
    }
    false
}

/// Whether the game may use MMX (a byte set at start from the CPU's features). The screen copies
/// (`screen_copy` `f_00481280`, `screen_copy_for_fade` `f_00481360`, `screen_copy_for_fade_2`
/// `f_004815a0`) and the fade (`fade_draw` `f_00481810`, its rows through the copied MMX code at
/// 0x6b4b20, from 0x480f90: `width >> 2` steps of 4 pixels) have an MMX path and a plain one
/// (`fade_row` `f_00480e40`: `width >> 1` steps of 2 pixels). A width not a multiple of 4 (854)
/// left the last 2 pixels of each row to the MMX path undone (the game over screen's last 2
/// columns not red, the fades' not darkened); the plain path does them all.
const MMX: u32 = 0x0065_9114;
/// `fade_draw` (`f_00481810`).
const FADE_DRAW: u32 = 0x0048_1810;
/// Inside our call of one of those functions.
static WITHOUT_MMX: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Replacement hook for the screen copies and the fade (cdecl, plain `ret`): when the width they
/// work with (640 + the frame's extra, as their width patches) isn't a multiple of 4, the original
/// runs with the MMX flag cleared, then it is set back. False (the original as is) otherwise: in
/// 4:3 and at 768 nothing changes.
///
/// **The fade's frames get no panel layer:** a fade (`fade_draw`) draws a copy of an earlier
/// picture, the scaled panel already in it and darkened with it. The battle's end draws the
/// location once for that copy (`change_location`, before `screen_copy_for_fade`), which leaves
/// that drawing's panel layer waiting for the next Flip: the first fade frame showed the panel at
/// full brightness over the darkened picture, a flash.
pub fn without_mmx(c: &mut Cpu, function: u32) -> bool {
    if function == FADE_DRAW && !WITHOUT_MMX.load(Ordering::Relaxed) {
        crate::display::clear_layer();
    }
    if crate::state().log_camera && !WITHOUT_MMX.load(Ordering::Relaxed) {
        eprintln!(
            "gorky17: widescreen: screen copy/fade {function:#x}: extra {} active {} locked {:#x} pitch {} args {:#x} {:#x}",
            frame_extra(), active(), rd32(LOCKED_PIXELS), rd32(LOCKED_PITCH), rd32(c.esp + 4), rd32(c.esp + 8)
        );
    }
    if (NARROW + frame_extra()) % 4 == 0 || rd8(MMX) == 0 || WITHOUT_MMX.load(Ordering::Relaxed) {
        return false;
    }
    // Stack arguments passed through as they are (the callee doesn't pop them).
    let args = [rd32(c.esp + 4), rd32(c.esp + 8), rd32(c.esp + 12), rd32(c.esp + 16)];
    let mmx = rd8(MMX);
    wr8(MMX, 0);
    WITHOUT_MMX.store(true, Ordering::Relaxed);
    let r = bridge::raw::call_guest(c, function, &args);
    WITHOUT_MMX.store(false, Ordering::Relaxed);
    wr8(MMX, mmx);
    c.eax = r;
    c.esp += 4;
    true
}

/// The cutscene letterbox (PANORAMA_ON): its flag and its bars' height (the bottom bar covers
/// frame rows 479 − height to 479; `location_mode_draw` draws both bars last).
const PANORAMA: u32 = 0x0064_eb14;
const PANORAMA_HEIGHT: u32 = 0x0064_eafc;

/// How many of the scaled panel picture's bottom rows (`pw` wide, scaled onto a frame `w` wide,
/// bottom edges together) lie wholly under the letterbox's bottom bar: 0 when it is off.
fn panorama_bar_rows(w: u32, pw: u32) -> u32 {
    if rd32(PANORAMA) == 0 {
        return 0;
    }
    bar_rows(rd32(PANORAMA_HEIGHT), w, pw)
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
fn scale_onto(room: u32, frame: u32, pitch: u32, w: u32, top: u32, pw: u32) {
    let scale = w as f32 / pw as f32;
    let rows = (HEIGHT - top) as usize;
    let stride = (pitch / 2) as usize;
    // SAFETY: both pictures are `pitch` × 480 bytes in guest memory (checked by the caller);
    // only rows top..480 are read and written.
    let (src, dst) = unsafe {
        let base = bridge::raw::base();
        (
            std::slice::from_raw_parts(base.add((room + top * pitch) as usize) as *const u16, rows * stride),
            std::slice::from_raw_parts_mut(base.add(frame as usize) as *mut u16, HEIGHT as usize * stride),
        )
    };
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

/// The battle panel's sprite set (game_box.spr) and its place (the panel image, frame 0, 640 x 68
/// at x, y: 0, 412; lower while it slides away, Space).
const PANEL_SET: u32 = 0x006c_61dc;
const PANEL_X: u32 = 0x006c_6030;
const PANEL_Y: u32 = 0x006c_6034;
/// `draw_sprite_frame` (thiscall: the set; x, y, frame, source rectangle or 0).
const DRAW_SPRITE_FRAME: u32 = 0x0041_b920;
/// In the panel image the small buttons' box (the 2 at x 188 and 224, y 433) spans x 185-259
/// from row 16 (y 428) down: a 3-pixel border, then cells of 36 pixels (a 33-pixel button, a
/// 3-pixel separator), and frame 9 is a small button's shutter closed (the shutter list at
/// 0x6c6038). The camera scrolls at most 50 rows (0x51f668, fewer when zoomed) below the map, so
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
/// camera's clip rectangle (+0x70..+0x7c, which the sprites obey): the box's border against
/// the centred panel, then cells out to the frame's edge.
fn panel_sides(c: &mut Cpu, offset: u32, frame_width: u32) {
    let set = rd32(PANEL_SET);
    if set == 0 {
        return;
    }
    let (px, py) = (rd32(PANEL_X) as i32, rd32(PANEL_Y) as i32);
    let (off, w) = (offset as i32, frame_width as i32);
    let clip = [0x70, 0x78].map(|o| rd32(CAMERA + o));
    let saved = (c.eax, c.ecx, c.edx);
    let piece = |c: &mut Cpu, x0: i32, x1: i32, source: i32| {
        // Columns x0..=x1 of the frame show the panel image from its column `source` on.
        let (a, b) = (x0.max(0), x1.min(w - 1));
        if b < a {
            return;
        }
        wr32(CAMERA + 0x70, a as u32);
        wr32(CAMERA + 0x78, b as u32);
        c.ecx = set;
        bridge::raw::call_guest(c, DRAW_SPRITE_FRAME, &[(x0 - source + px) as u32, py as u32, 0, 0]);
    };
    let mut buttons = Vec::new();
    // Left: the box's right border ends at the panel; cells (separator, button) leftwards.
    let border = off - (BOX_RIGHT - BOX_SECOND_BUTTON - 32);
    piece(c, border, off - 1, BOX_SECOND_BUTTON + 33);
    let mut x = border - CELL;
    while x + CELL > 0 {
        piece(c, x, x + CELL - 1, BOX_SECOND_BUTTON - 3);
        buttons.push(x + 3);
        x -= CELL;
    }
    // Right: the box's left border starts at the panel; cells (button, separator) rightwards.
    let start = off + NARROW as i32;
    piece(c, start, start + 2, BOX_LEFT);
    let mut x = start + 3;
    while x < w {
        piece(c, x, x + CELL - 1, BOX_FIRST_BUTTON);
        buttons.push(x);
        x += CELL;
    }
    // The shutters, over the whole strip (clipped to the strips only by being placed there).
    wr32(CAMERA + 0x70, 0);
    wr32(CAMERA + 0x78, (w - 1) as u32);
    for bx in buttons {
        if bx + 33 > 0 && bx < w && (bx + 33 <= off || bx >= start) {
            c.ecx = set;
            bridge::raw::call_guest(c, DRAW_SPRITE_FRAME, &[bx as u32, (py + BUTTON_TOP) as u32, BUTTON_CLOSED, 0]);
        } else if bx < off {
            // A button cut by the frame's left edge: drawn with the strip's clip.
            wr32(CAMERA + 0x78, (off - 1) as u32);
            c.ecx = set;
            bridge::raw::call_guest(c, DRAW_SPRITE_FRAME, &[bx as u32, (py + BUTTON_TOP) as u32, BUTTON_CLOSED, 0]);
            wr32(CAMERA + 0x78, (w - 1) as u32);
        }
    }
    wr32(CAMERA + 0x70, clip[0]);
    wr32(CAMERA + 0x78, clip[1]);
    (c.eax, c.ecx, c.edx) = saved;
}

/// Whether the mouse is over the strips beside the centred panel (`panel_sides`): their boxes,
/// from the box's top edge down.
fn on_panel_sides(offset: u32) -> bool {
    let (x, y) = (rd32(MOUSE_X) as i32, rd32(MOUSE_X + 4) as i32);
    let off = offset as i32;
    y >= rd32(PANEL_Y) as i32 + BOX_TOP && y < HEIGHT as i32 && (x < off || x >= off + NARROW as i32)
}

/// `_ftol`: truncation toward zero, as the game's conversions.
fn ftol(v: f64) -> i32 {
    v as i32
}

/// `camera_update_view` (`f_00430070`, thiscall: this = the camera, one byte: clamp the position)
/// replaced: the same work, with the visible width capped at `location_width()` instead of 640,
/// and the zoom drawn into a buffer that wide. Only while widescreen is on; otherwise the
/// original runs.
pub fn update_view(c: &mut Cpu) -> bool {
    if !enabled() {
        return false;
    }
    let this = c.ecx;
    let clamp = rd8(c.esp + 4) != 0;
    let locked_w = rd32(LOCKED_WIDTH) as i32;
    let locked_h = rd32(LOCKED_HEIGHT) as i32;
    // The original: min(locked width, 640). Here the cap is the location's view width, the same
    // one `before_draw` gives the frame, so the tick's view and the drawing's agree even while
    // the last lock was of a narrower frame.
    let w = if locked_w < NARROW as i32 { locked_w } else { location_width() as i32 };
    let h = locked_h.min(HEIGHT as i32);
    wr32(this + 0x60, w as u32);
    wr32(this + 0x64, h as u32);
    let scale = f32::from_bits(rd32(this + 0x54)) as f64;
    let mut extra_y = 0;
    if rd8(0x0063_bc6c) != 0 {
        extra_y = ftol(rd32(0x0051_f668) as i32 as f64 / scale);
    }
    // Zoomed (scale > 1.0, 0x508360) without the hardware zoom (0x54b1e8): draw into the camera's
    // own buffer (the original: 640 pixels a row; here `width()`); otherwise into the target.
    if scale <= f32::from_bits(rd32(0x0050_8360)) as f64 || rd32(0x0054_b1e8) != 0 {
        wr8(this + 0x48, 0);
        wr32(this + 0x4c, rd32(0x0053_d664));
        wr32(this + 0x50, rd32(0x0053_d668));
    } else {
        wide_zoom_buffer(this, c);
        wr8(this + 0x48, 1);
        wr32(this + 0x4c, width() * 2);
        wr32(this + 0x50, rd32(this + 0x44));
    }
    let x0 = near(w / 2, scale);
    let y0 = near(h / 2, scale);
    wr32(this + 0x70, x0 as u32);
    wr32(this + 0x74, y0 as u32);
    wr32(this + 0x78, (w - x0).min(w - 1) as u32);
    wr32(this + 0x7c, (h - y0).min(h - 1) as u32);
    if clamp && rd8(0x0059_283d) == 0 {
        let map_w = rd32(this + 0x68) as i32;
        let map_h = rd32(this + 0x6c) as i32;
        let clamp_axis = |pos: i32, high: i32, low: i32| -> i32 {
            // As the original: min(pos, high), then at least low.
            let v = pos.min(high);
            if low > v { low } else { v }
        };
        let x = clamp_axis(rd32(this + 0x58) as i32, map_w - w + x0, -x0);
        wr32(this + 0x58, x as u32);
        let y = clamp_axis(rd32(this + 0x5c) as i32, extra_y + map_h - h + y0, -y0);
        wr32(this + 0x5c, y as u32);
    }
    c.esp += 8; // thiscall: the return address and one argument
    true
}

#[cfg(test)]
mod tests {
    use super::{bar_rows, battle_summary_x, camera_centre, centred_box, game_over_place, layer_cover, script_camera_x, screen_message_x, sound_widths, cover, fit_scale, level_up_shift, near, to_panel, unzoom};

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
        // 640: the original's centre and half width.
        assert_eq!(sound_widths(0, 320.0, 320.0), (320.0, 320.0, 320.0));
        // 854: the centre and both half widths 107 further out.
        assert_eq!(sound_widths(214, 320.0, 320.0), (427.0, 427.0, 427.0));
        assert_eq!(sound_widths(128, 320.0, 300.0), (384.0, 384.0, 364.0));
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
