//! wide_menu.rs: the main menu (and the in-game Escape menu, the same screen) in widescreen.
//!
//! **The original** (`draw_main_menu`, `f_00416330`) draws a 640×480 frame: the background is a
//! 3D mesh (the "breathing" picture) seen through a view set up by
//! `set_view_frustum` (`f_004416e0`) as x −320…320, y −240…240 from an eye at z 800; the logo
//! (a 400×132 sprite) at x 10, y 10; the items centred on x 320; the lens flare at the mouse.
//! In widescreen the window showed that frame centred, with black bars.
//!
//! **Here:** screen 3 gets the wide frame too (`width`, read by widescreen.rs `before_draw`), so
//! the 3D picture's centre and x scale grow with it (`set_view_x`). The background's view keeps
//! its x range, so the mesh now spans the whole width, and its y range shrinks by 640 / width,
//! so the mesh is enlarged evenly (1.33 at 854) and covers the frame; the rows that don't fit
//! (160 at 854) are shown by a slow pan up and down (`view_y`).
//!
//! **The rest** keeps its 640 layout, centred (half the extra width to the right), except the
//! logo (centred on top) and what follows the mouse, which may go
//! anywhere on the frame:
//! - the items, their shadows, the submenus' titles and the load and save slots: four wrappers
//!   of `draw_main_menu` draw them (`menu_draw_items` `f_00416200`, `menu_draw_shadows`
//!   `f_004162e0`, `menu_draw_title` `f_00416220`, `menu_draw_software` `f_00416110`); while they run, `draw_sprite` gets x moved (the menu font's
//!   text too: `draw_menu_text` draws each letter with it, so moving the text as well moved it
//!   twice), the 2D drawing target is moved (widescreen.rs `with_target_shifted`) and the mouse
//!   is moved back, so what they test against it (the item under it) matches;
//! - the menu's tick (`main_menu_update`, `f_00415ad0`) sees the mouse moved back too (clicks);
//! - the logo, its glow and its shadow (three `draw_sprite` calls at x 10): centred on the frame;
//!   in the load and save menus, whose slot picture is right of the logo's 4:3 place, the logo
//!   slides left to that place (the 4:3 layout, centred) and back again (`logo_shift`). There
//!   the logo (x 10-410) and the picture's frame (x 407-630, `slot_draw_picture` `f_004152d0`:
//!   the frame by `draw_sprite_frame`, the picture by `blit_surface_rect` `f_00434f70` at 412)
//!   touch, in the original too; the wide frame's room parts them: the logo `PART` pixels
//!   further left and the picture as far right (`part`: at most half the extra width, so both
//!   keep their 10-pixel margins);
//!   the shadow is cast away from the flare (`menu_shadow_offset`, `f_00416270`: the point moved
//!   by (point − mouse) × a strength / 256, clamped), so for the logo's it gets the mouse
//!   relative to the moved logo;
//! - the lens flare's two lenses, mirrored through the screen's centre (x = 640 − mouse):
//!   mirrored through the wide frame's centre;
//! - the white glow and the flare at the mouse: unchanged (the mouse is the frame's).
//!
//! `--no-wide-menu` keeps the 640 frame with bars.

use bridge::canvas::{Surface, blit_surface_rect};
use bridge::input::MOUSE_X;
use bridge::menu::{BACKGROUND_VIEW, CURRENT_MENU, LENS_SPRITES, LOAD_MENU, LOGO_SHADOW, LOGO_SPRITES, SAVE_MENU, SLOT_PICTURE_CALLS, main_menu_update, menu_shadow_offset};
use bridge::models::set_view_frustum as game_set_view_frustum;
use bridge::program::{CURRENT_SCREEN, SCREEN_MENU};
use bridge::sprites::draw_sprite as game_draw_sprite;
use bridge::world::Point;
use bridge::{Flow, Var, caller};
use std::sync::atomic::{AtomicBool, Ordering};

/// `--no-wide-menu`: the menu stays a 640 frame (bars in widescreen), as in the original.
pub static ORIGINAL_MENU: AtomicBool = AtomicBool::new(false);

/// One pan, down and back up, in seconds.
const PAN_PERIOD: f64 = 40.0;

/// Whether the menu screen is being drawn wide.
fn on() -> bool {
    !ORIGINAL_MENU.load(Ordering::Relaxed) && CURRENT_SCREEN.get() == SCREEN_MENU
}

/// The menu frame's width: the wanted (full screen's) width, 640 with `--no-wide-menu`.
pub fn width(wanted: u32) -> u32 {
    if ORIGINAL_MENU.load(Ordering::Relaxed) { crate::game::widescreen::NARROW } else { wanted }
}

/// The background's vertical half range and centre for a frame `w` wide at `seconds`: the half
/// range 240 × 640 / w (the same scale as x), the centre swinging over the rows left out.
pub fn view_y(w: u32, seconds: f64) -> (f32, f32) {
    let half = 240.0 * crate::game::widescreen::NARROW as f64 / w as f64;
    let slack = 240.0 - half;
    let centre = slack * (std::f64::consts::TAU * seconds / PAN_PERIOD).sin();
    (half as f32, centre as f32)
}

/// Hook on `set_view_frustum` (left, right, bottom, top, near, far, eye): on the menu's
/// background call in a wide frame, its bottom and top are narrowed and moved.
pub fn set_view_frustum(left: f32, right: f32, _bottom: f32, _top: f32, near: f32, far: f32, eye: Option<Point>) -> Flow {
    let w = crate::game::widescreen::active();
    if caller() != BACKGROUND_VIEW || w <= crate::game::widescreen::NARROW || !on() {
        return Flow::RunOriginal;
    }
    let seconds = crate::state().clock.now().as_secs_f64();
    let (half, centre) = view_y(w, seconds);
    game_set_view_frustum::original(left, right, centre - half, centre + half, near, far, eye);
    Flow::Done(())
}

/// The logo's width (400) and its x in the original.
const LOGO_WIDTH: i32 = 400;
const LOGO_X: i32 = 10;

/// How quickly the logo slides: the gap left shrinks by e every this many seconds.
const SLIDE_TIME: f64 = 0.12;

/// The logo's slide: its shift now (f64 bits) and the time it was worked out at (ns + 1; 0 none).
static LOGO_NOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LOGO_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Whether the menu shown has the slot picture (load or save).
fn slot_menu() -> bool {
    let menu = CURRENT_MENU.get();
    menu.is_some() && (menu == LOAD_MENU.get() || menu == SAVE_MENU.get())
}

/// How far the logo and the slot picture move apart, each, in a frame wide enough.
const PART: u32 = 20;

/// How far each moves aside in a frame `extra` pixels wider than 640.
fn part(extra: u32) -> u32 {
    PART.min(extra / 2)
}

/// For `draw_sprite_frame` and `blit_surface_rect`: the slot picture's x, moved right (inside
/// the software pass, whose target is already centred).
pub fn slot_picture_x(x: i32) -> i32 {
    if INSIDE.load(Ordering::Relaxed) && SLOT_PICTURE_CALLS.contains(&caller()) { x + part(extra()) as i32 } else { x }
}

/// Hook on `blit_surface_rect`: the slot picture moved right, and drawn by the window where it
/// draws the interface (render/pictures.rs, `copy`).
pub fn slot_picture(this: Surface, x: i32, y: i32, surface: Option<Surface>, source_x: i32, source_y: i32, width: i32, height: i32) -> Flow {
    let moved = slot_picture_x(x);
    if surface.is_some_and(|s| crate::render::pictures::copy(this.canvas(), (moved, y), s.canvas(), [source_x, source_y, width, height])) {
        return Flow::Done(());
    }
    if moved == x {
        return Flow::RunOriginal;
    }
    blit_surface_rect::original(this, moved, y, surface, source_x, source_y, width, height);
    Flow::Done(())
}

/// The logo's shift wanted in a frame `extra` pixels wider than 640: centred on the frame, or,
/// beside the slot picture, at its 4:3 place in the centred layout.
fn logo_target(extra: u32, slots: bool) -> f64 {
    if slots {
        (extra / 2 - part(extra)) as f64
    } else {
        ((crate::game::widescreen::NARROW + extra) as i32 / 2 - LOGO_WIDTH / 2 - LOGO_X) as f64
    }
}

/// One step of the slide: from `now` toward `target` over `dt` seconds (snapped when close,
/// and when the menu wasn't drawn for a while: it appears in place).
fn slide(now: f64, target: f64, dt: f64) -> f64 {
    if !(0.0..0.5).contains(&dt) {
        return target;
    }
    let next = target + (now - target) * (-dt / SLIDE_TIME).exp();
    if (next - target).abs() < 0.5 { target } else { next }
}

/// The logo's shift for this frame (the first call of a frame moves it on; the clock's time
/// tells frames apart).
fn logo_shift(extra: u32) -> i32 {
    let target = logo_target(extra, slot_menu());
    let at = crate::state().clock.now().as_nanos() as u64 + 1;
    let last = LOGO_AT.load(Ordering::Relaxed);
    let mut now = f64::from_bits(LOGO_NOW.load(Ordering::Relaxed));
    if at != last {
        let dt = if last == 0 { -1.0 } else { at.saturating_sub(last) as f64 / 1e9 };
        now = slide(now, target, dt);
        LOGO_NOW.store(now.to_bits(), Ordering::Relaxed);
        LOGO_AT.store(at, Ordering::Relaxed);
    }
    now.round() as i32
}

/// The width of the menu frame being drawn (version_label.rs).
pub fn frame_width() -> i32 {
    (crate::game::widescreen::NARROW + extra()) as i32
}

/// Inside one of the draw wrappers (or the tick): the items' coordinates are moved.
static INSIDE: AtomicBool = AtomicBool::new(false);

/// The extra width of the frame being drawn (0 when the menu isn't wide).
fn extra() -> u32 {
    let w = crate::game::widescreen::active();
    if w > crate::game::widescreen::NARROW && on() { w - crate::game::widescreen::NARROW } else { 0 }
}

/// The extra width of the frame the mouse is in, for the tick (between frames `active` is 640
/// again: the last frame's projection width, as widescreen.rs `frame_extra`).
fn tick_extra() -> u32 {
    if on() && crate::game::widescreen::enabled() { crate::game::widescreen::frame_extra() } else { 0 }
}

/// Runs `original` (one of the draw wrappers or the tick) with the mouse `offset` pixels to the
/// left (and, for drawing, the coordinates moved by the hooks below).
fn run_moved(original: fn(), offset: u32, shift_target: bool) -> Flow {
    if offset == 0 || INSIDE.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    let mouse = MOUSE_X.get();
    let moved = mouse.wrapping_sub(offset as i32);
    MOUSE_X.set(moved);
    INSIDE.store(true, Ordering::Relaxed);
    if shift_target {
        crate::game::widescreen::with_target_shifted(offset, || {
            original();
            0
        });
    } else {
        original();
    }
    INSIDE.store(false, Ordering::Relaxed);
    // The tick may set the mouse itself (a new screen): only a moved value is put back.
    if MOUSE_X.get() == moved {
        MOUSE_X.set(mouse);
    }
    Flow::Done(())
}

/// Hook on the four draw wrappers (`original` the wrapper's own code; `software` for
/// `menu_draw_software`, which draws into the locked picture): the items centred in the wide
/// frame.
pub fn draw_wrapper(original: fn(), software: bool) -> Flow {
    run_moved(original, extra() / 2, software)
}

/// Hook on `menu_shadow_offset`: for the logo's shadow, the mouse moved back by the logo's own
/// move while it runs.
pub fn shadow_offset(x: Var<i32>, y: Var<i32>) -> Flow {
    let shift = sprite_shift(Sprite::Logo, extra(), false);
    if caller() != LOGO_SHADOW || shift == 0 || INSIDE.load(Ordering::Relaxed) {
        return Flow::RunOriginal;
    }
    let mouse = MOUSE_X.get();
    MOUSE_X.set(mouse - shift);
    INSIDE.store(true, Ordering::Relaxed);
    menu_shadow_offset::original(x, y);
    INSIDE.store(false, Ordering::Relaxed);
    MOUSE_X.set(mouse);
    Flow::Done(())
}

/// Hook on `main_menu_update`: the mouse as the 640 menu knows it.
pub fn update() -> Flow {
    run_moved(main_menu_update::original, tick_extra() / 2, false)
}

/// Which of `draw_main_menu`'s sprites a `draw_sprite` call draws.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sprite {
    Logo,
    Lens,
    Other,
}

/// Where `draw_sprite`'s x goes for `sprite` in a frame `extra` pixels wider than 640.
fn sprite_shift(sprite: Sprite, extra: u32, inside: bool) -> i32 {
    match sprite {
        _ if extra == 0 => 0,
        _ if inside => (extra / 2) as i32,
        Sprite::Logo => logo_shift(extra),
        Sprite::Lens => extra as i32,
        Sprite::Other => 0,
    }
}

/// Hook on `draw_sprite`: x moved for the menu's sprites (see above).
pub fn draw_sprite(x: i32, y: i32, width: i32, height: i32, colour: u32, u0: f32, v0: f32, u1: f32, v1: f32, flag: u32) -> Flow {
    let from = caller();
    let sprite = if LOGO_SPRITES.contains(&from) {
        Sprite::Logo
    } else if LENS_SPRITES.contains(&from) {
        Sprite::Lens
    } else {
        Sprite::Other
    };
    let shift = sprite_shift(sprite, extra(), INSIDE.load(Ordering::Relaxed));
    if shift == 0 {
        return Flow::RunOriginal;
    }
    game_draw_sprite::original(x + shift, y, width, height, colour, u0, v0, u1, v1, flag);
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_scale_is_even_and_stays_inside() {
        let (half, centre) = view_y(854, 0.0);
        assert!((half - 179.86).abs() < 0.01);
        assert_eq!(centre, 0.0);
        // At a quarter period the view reaches the top: its edge at the mesh's 240.
        let (half, centre) = view_y(854, PAN_PERIOD / 4.0);
        assert!((centre + half - 240.0).abs() < 0.01);
        // 640 wide: the original's range, no pan room.
        assert_eq!(view_y(640, 7.0), (240.0, 0.0));
    }

    #[test]
    fn logo_centred_lenses_mirrored_items_centred() {
        // 854: the logo from x 227 (10 + 217), 400 wide, centred on 427; beside the slot
        // picture at its 4:3 place less 20, x 97 (the frame 20 right of its own: 534-757).
        assert_eq!(LOGO_X as f64 + logo_target(214, false) + (LOGO_WIDTH / 2) as f64, 427.0);
        assert_eq!(LOGO_X as f64 + logo_target(214, true), 97.0);
        // 660: only 10 each, so the logo stays at x 10 and the frame ends at 650 − 10.
        assert_eq!(LOGO_X as f64 + logo_target(20, true), 10.0);
        assert_eq!(630 + 20 / 2 + part(20), 650);
        assert_eq!(sprite_shift(Sprite::Lens, 214, false), 214);
        assert_eq!(sprite_shift(Sprite::Other, 214, false), 0); // the flare at the mouse
        assert_eq!(sprite_shift(Sprite::Logo, 214, true), 107); // inside a wrapper: items
        assert_eq!(sprite_shift(Sprite::Logo, 0, false), 0); // a 640 frame: the original
    }

    #[test]
    fn logo_slides_and_settles() {
        // A frame at 60 Hz moves it 1 − e^(−1/7.2) ≈ 13 % of the way; it arrives within a second.
        let step = slide(217.0, 107.0, 1.0 / 60.0);
        assert!(step < 217.0 && step > 200.0);
        let mut x = 217.0;
        for _ in 0..60 {
            x = slide(x, 107.0, 1.0 / 60.0);
        }
        assert_eq!(x, 107.0);
        // Not drawn for a while (or the first frame): in place at once.
        assert_eq!(slide(217.0, 107.0, 2.0), 107.0);
        assert_eq!(slide(217.0, 107.0, -1.0), 107.0);
    }
}
