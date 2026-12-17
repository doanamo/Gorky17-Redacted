//! version_label.rs: the look shown and its key in the bottom left corner ("redacted improved -
//! f1 to toggle", or "redacted original - f1 to toggle" while the window shows the original's look,
//! comparison_shots.rs) and the version ("v0.1") in the bottom right corner of the menu screen (the
//! main menu, its submenus and the Escape menu), so the port and its version show in full screen
//! too, where the window's title bar does not.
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
//! the labels are lower case, and each dot and dash is the dot of the font's "i": the quad
//! `draw_menu_text` gives `draw_sprite` for "i" is kept instead of drawn (`capture`, from the
//! hook), then only its top part, the dot, is drawn, moved down onto the letters' line (a dot) or
//! to the middle of the small letters and stretched wide (a dash).

use bridge::canvas::{MenuFont, draw_menu_text, menu_text_width};
use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::menu::{MENU_SHADOW_LIMIT, MENU_SHADOW_STRENGTH};
use bridge::renderer::{BLEND_ADD, BLEND_SHADOW, pop_blend_mode, renderer_is_software, push_blend_mode, set_blend_mode};
use bridge::sprites::draw_sprite;
use bridge::with_game_str;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// The left label in the port's look and in the original's.
const IMPROVED: &str = "redacted improved - f1 to toggle";
const ORIGINAL: &str = "redacted original - f1 to toggle";
/// Both labels: scale, margin from the frame's sides and bottom, y (the text's line: at this
/// scale the letters end 2 pixels above it, as measured on screenshots), grey (additive, so
/// darker is fainter).
const SCALE: f32 = 0.45;
const MARGIN: f32 = 10.0;
const Y: f32 = crate::game::widescreen::HEIGHT as f32 - MARGIN + 2.0;
const GREY: u32 = 0xa0;
/// A dot: the dot of the font's own "i" (the top `DOT_PART` of its letter), moved down by
/// `DOT_DROP` of the letter's height onto the letters' line, with this much room each side.
/// A dash: that dot `DASH_STRETCH` times as wide, moved down by `DASH_DROP`, with a word's space
/// and `DASH_ROOM` each side (the spaces around it in the text, laid out here: the font's measure
/// of a space at the end of a piece leaves a gap far wider than between words). The next letter
/// starts closer to its measured start than the last one ends to its measured end: the dash sits
/// `DASH_LEFT` left of its middle.
const DOT_PART: f32 = 0.28;
const DOT_DROP: f32 = 0.5;
const DOT_ROOM: f32 = 1.5;
const DASH_STRETCH: f32 = 6.0;
const DASH_DROP: f32 = 0.33;
const DASH_ROOM: f32 = 2.0;
const DASH_LEFT: f32 = 1.5;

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

/// A piece of a label: text centred on x, or a dot or a dash centred on x.
enum Piece {
    Text(f32, String),
    Dot(f32),
    Dash(f32),
}

/// The pieces of `text` from x 0, each "." a dot and each "-" a dash, and the whole width.
fn layout(font: MenuFont, text: &str) -> (Vec<Piece>, f32) {
    let mark = width(font, "i", SCALE) * 0.5;
    let space = width(font, "a a", SCALE) - width(font, "aa", SCALE);
    let (dot, dash) = (mark + 2.0 * DOT_ROOM, 2.0 * (space + DASH_ROOM));
    let mut pieces = Vec::new();
    let mut x = 0.0;
    let mut part = String::new();
    let flush = |part: &mut String, pieces: &mut Vec<Piece>, x: &mut f32| {
        if !part.is_empty() {
            let w = width(font, part, SCALE);
            pieces.push(Piece::Text(*x + w / 2.0, std::mem::take(part)));
            *x += w;
        }
    };
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '.' | '-' => {
                if c == '-' {
                    part.truncate(part.trim_end().len());
                    while chars.next_if_eq(&' ').is_some() {}
                }
                flush(&mut part, &mut pieces, &mut x);
                let w = if c == '.' { dot } else { dash };
                pieces.push(if c == '.' { Piece::Dot(x + w / 2.0) } else { Piece::Dash(x + w / 2.0 - DASH_LEFT) });
                x += w;
            }
            _ => part.push(c),
        }
    }
    flush(&mut part, &mut pieces, &mut x);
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
                Piece::Dot(x) | Piece::Dash(x) => {
                    let Some((qx, qy, w, h, colour, u0, v0, u1, v1, flag)) = letter_i(font, left + x + sx, Y + sy, level) else { continue };
                    let (stretch, drop) = match piece {
                        Piece::Dash(_) => (DASH_STRETCH, DASH_DROP),
                        _ => (1.0, DOT_DROP),
                    };
                    let part = (h as f32 * DOT_PART).round() as i32;
                    let drop = (h as f32 * drop).round() as i32;
                    let wide = (w as f32 * stretch).round() as i32;
                    draw_sprite(qx - (wide - w) / 2, qy + drop, wide, part, colour, u0, v0, u1, v0 + (v1 - v0) * DOT_PART, flag);
                }
            }
        }
    }
}

/// Draws the two labels (after the logo, each frame of the menu screen; in the window's original
/// look too, but not in a screenshot's picture of it, render/original_look.rs).
pub fn draw() {
    use crate::render::original_look;
    if original_look::drawing() && original_look::drawing_shot() {
        return;
    }
    let Some(font) = super::quick_save::font() else { return };
    let frame_width = crate::game::widescreen::wide_menu::frame_width();
    push_blend_mode();
    draw_label(font, if original_look::drawing() { ORIGINAL } else { IMPROVED }, MARGIN, false);
    draw_label(font, &format!("v{}", settings::VERSION), frame_width as f32 - MARGIN, true);
    pop_blend_mode();
}
