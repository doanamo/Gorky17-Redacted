//! version_label.rs: "redacted unofficial" in the bottom left corner and the version ("v0.1") in
//! the bottom right corner of the menu screen (the main menu, its submenus and the Escape menu),
//! so the port and its version show in full screen too, where the window's title bar does not.
//!
//! Drawn as the menu draws its items: first the shadow (the text in white with blend mode 3,
//! which darkens, at the point moved away from the mouse as `menu_shadow_offset`, `f_00416270`,
//! moves it), then the text with the menu's own routine and font (`draw_menu_text`, our copy of
//! the menu's font: quick_save.rs), additive. Both right after the logo (the hook on
//! `draw_sprite`, after the logo's last sprite, so nothing of the menu's covers them), in the
//! frame's own coordinates, which widescreen leaves alone there; the version keeps to the right
//! edge of a wide frame. The version is `settings::VERSION` (`Source/Version.txt`).
//!
//! The menu's font ("3d_menu") has lower-case letters and digits only (its items are all lower
//! case, plus the Polish letters): a character it lacks is drawn as nothing, with no width. So
//! the name is lower case, and each of the version's dots is the dot of the font's "i": the
//! quad `draw_menu_text` gives `draw_sprite` for "i" is kept instead of drawn (`capture`, from
//! the hook), then only its top part, the dot, is drawn, moved down onto the letters' line.

use bridge::canvas::{MenuFont, draw_menu_text, menu_text_width};
use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::menu::{MENU_SHADOW_LIMIT, MENU_SHADOW_STRENGTH};
use bridge::renderer::{BLEND_ADD, BLEND_SHADOW, pop_blend_mode, renderer_is_software, push_blend_mode, set_blend_mode};
use bridge::sprites::draw_sprite;
use bridge::with_game_str;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const NAME: &str = "redacted unofficial";
/// Both labels: scale, margin from the frame's sides and bottom, y (the text's line: at this
/// scale the letters end 2 pixels above it, as measured on screenshots), grey (additive, so
/// darker is fainter).
const SCALE: f32 = 0.45;
const MARGIN: f32 = 10.0;
const Y: f32 = crate::game::widescreen::HEIGHT as f32 - MARGIN + 2.0;
const GREY: u32 = 0xa0;
/// A dot: the dot of the font's own "i" (the top `DOT_PART` of its letter), moved down by
/// `DOT_DROP` of the letter's height onto the letters' line, with this much room each side.
const DOT_PART: f32 = 0.28;
const DOT_DROP: f32 = 0.5;
const DOT_ROOM: f32 = 1.5;

/// While set, `draw_sprite` (hooks.rs) keeps its quad in `QUAD` instead of drawing it.
static CAPTURE: AtomicBool = AtomicBool::new(false);
/// The quad kept: x, y, width, height, colour, u0, v0, u1, v1, flag.
type Quad = (i32, i32, i32, i32, u32, f32, f32, f32, f32, u32);
static QUAD: Mutex<Option<Quad>> = Mutex::new(None);

/// From the `draw_sprite` hook: true when the quad was kept rather than drawn.
pub fn capture(quad: Quad) -> bool {
    if !CAPTURE.load(Ordering::Relaxed) {
        return false;
    }
    *QUAD.lock().unwrap() = Some(quad);
    true
}

/// The quad `draw_menu_text` would draw for "i" centred on x at y, in `level` (the font's
/// texture is current afterwards).
fn letter_i(font: MenuFont, x: f32, y: f32, level: u32) -> Option<Quad> {
    CAPTURE.store(true, Ordering::Relaxed);
    with_game_str(b"i", |i| draw_menu_text(font, x, y, i, SCALE, grey(level), 0));
    CAPTURE.store(false, Ordering::Relaxed);
    QUAD.lock().unwrap().take()
}

/// `draw_menu_text`'s colour (0x00RRGGBB) for a grey level.
fn grey(level: u32) -> u32 {
    level << 16 | level << 8 | level
}

/// The width of `text` at `scale`.
fn width(font: MenuFont, text: &str, scale: f32) -> f32 {
    with_game_str(text.as_bytes(), |text| menu_text_width(font, text) as f32 * scale)
}

/// A piece of a label: text centred on x, or a dot centred on x.
enum Piece {
    Text(f32, String),
    Dot(f32),
}

/// The pieces of `text` from x 0, each "." a dot, and the whole width.
fn layout(font: MenuFont, text: &str) -> (Vec<Piece>, f32) {
    let dot = width(font, "i", SCALE) * 0.5 + 2.0 * DOT_ROOM;
    let mut pieces = Vec::new();
    let mut x = 0.0;
    for (i, part) in text.split('.').enumerate() {
        if i > 0 {
            pieces.push(Piece::Dot(x + dot / 2.0));
            x += dot;
        }
        let w = width(font, part, SCALE);
        pieces.push(Piece::Text(x + w / 2.0, part.to_string()));
        x += w;
    }
    (pieces, x)
}

/// The shadow's move for a text centred at (x, y): as `menu_shadow_offset`, away from the mouse.
fn shadow_offset(x: f32, y: f32) -> (f32, f32) {
    let (strength, limit) = (MENU_SHADOW_STRENGTH.get(), MENU_SHADOW_LIMIT.get());
    let away = |point: f32, mouse: i32| ((-(mouse - point as i32)).wrapping_mul(strength) >> 8).clamp(-limit, limit) as f32;
    (away(x, MOUSE_X.get()), away(y, MOUSE_Y.get()))
}

/// Draws `text` from `left` (or, with `right`, ending at `left`): its shadow, then the text.
fn draw_label(font: MenuFont, text: &str, left: f32, right: bool) {
    let (pieces, total) = layout(font, text);
    let left = if right { left - total } else { left };
    let (dx, dy) = shadow_offset(left + total / 2.0, Y);
    // The Software Renderer's menu has no shadows (draw_main_menu skips them), nor do we.
    let shadow = renderer_is_software() == 0;
    for (mode, level, (sx, sy)) in [(BLEND_SHADOW, 0xff, (dx, dy)), (BLEND_ADD, GREY, (0.0, 0.0))] {
        if mode == BLEND_SHADOW && !shadow {
            continue;
        }
        set_blend_mode(mode);
        for piece in &pieces {
            match piece {
                Piece::Text(x, part) => {
                    with_game_str(part.as_bytes(), |part| draw_menu_text(font, left + x + sx, Y + sy, part, SCALE, grey(level), 0));
                }
                Piece::Dot(x) => {
                    let Some((qx, qy, w, h, colour, u0, v0, u1, v1, flag)) = letter_i(font, left + x + sx, Y + sy, level) else { continue };
                    let part = (h as f32 * DOT_PART).round() as i32;
                    let drop = (h as f32 * DOT_DROP).round() as i32;
                    draw_sprite(qx, qy + drop, w, part, colour, u0, v0, u1, v0 + (v1 - v0) * DOT_PART, flag);
                }
            }
        }
    }
}

/// Draws the two labels (after the logo, each frame of the menu screen; not in a picture in the
/// original's look, render/original_look.rs).
pub fn draw() {
    if crate::render::original_look::drawing() {
        return;
    }
    let Some(font) = super::quick_save::font() else { return };
    let frame_width = crate::game::widescreen::wide_menu::frame_width();
    push_blend_mode();
    draw_label(font, NAME, MARGIN, false);
    draw_label(font, &format!("v{}", settings::VERSION), frame_width as f32 - MARGIN, true);
    pop_blend_mode();
}
