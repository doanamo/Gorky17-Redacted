//! version_label.rs: the look shown and its key in the bottom left corner ("redacted improved -
//! toggle with F1", or "redacted original - …" while the window shows the original's look,
//! comparison_shots.rs; in the game's language, text_localization.txt) and the version ("v0.1") in the bottom
//! right corner of the menu screen (the
//! main menu, its submenus and the Escape menu), so the port and its version show in full screen
//! too, where the window's title bar does not. A line above the look tells how much the AI upscaler has made
//! ("upscaling assets - 610 of 1495 - 40%", or "assets upscaled - …" while it rests), until all is made
//! (upscale_model/progress.rs).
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
//! the labels are lower case but for F, and each dot and dash is the dot of the font's "i": the
//! quad `draw_menu_text` gives `draw_sprite` for "i" is kept instead of drawn (`capture`, from the
//! hook), then only its top part, the dot, is drawn, moved down onto the letters' line (a dot) or
//! to the middle of the small letters and stretched wide (a dash). F is the font's "l" with two
//! such bars (the font's "f" reads as a long s). The percent sign is two small "o"s with a row of dots between them.

use bridge::canvas::{MenuFont, draw_menu_text, menu_text_width};
use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::menu::{MENU_SHADOW_LIMIT, MENU_SHADOW_STRENGTH};
use bridge::renderer::{BLEND_ADD, BLEND_SHADOW, pop_blend_mode, renderer_is_software, push_blend_mode, set_blend_mode};
use bridge::sprites::draw_sprite;
use bridge::with_game_str;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Both labels: scale, margin from the frame's sides and bottom, y (the text's line: at this
/// scale the letters end 2 pixels above it, as measured on screenshots), grey (additive, so
/// darker is fainter).
const SCALE: f32 = 0.45;
const MARGIN: f32 = 10.0;
const Y: f32 = crate::game::widescreen::HEIGHT as f32 - MARGIN + 2.0;
const GREY: u32 = 0xa0;
/// From one line up to the next.
const LINE: f32 = 18.0;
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
/// A capital F (the font's own "f" reads as a long s): the font's "l" with two bars, each the dot
/// stretched, reaching right from the stem's middle: the top one `F_TOP_STRETCH` times as wide
/// with its middle at `F_TOP` of the letter's height (from the top of its quad, where the "l"
/// starts at 0.11 and ends at 0.67), the middle one at `F_MID`. The dot's middle is at `DOT_MIDDLE`
/// of the letter's height. The letter takes the "l"'s width and `F_EXTRA` more, and a space before
/// it `F_SPACE` (the "l"'s width has room enough on its left).
const F_TOP: f32 = 0.15;
const F_MID: f32 = 0.37;
const DOT_MIDDLE: f32 = 0.17;
const F_TOP_STRETCH: f32 = 4.5;
const F_MID_STRETCH: f32 = 3.5;
const F_EXTRA: f32 = 6.0;
const F_SPACE: f32 = 2.0;
/// A percent sign: the font's "o", `RING` times as large, at the upper left and the lower right, `RINGS_APART` to each side of the middle, and
/// `SLASH` dots, `SLASH_DOT` times as wide, from the lower left to the upper right. The "o" lies between `RING_TOP` and `LINE_END` of its
/// quad's height; a digit starts at `HIGH`.
const RING: f32 = 0.68;
const RINGS_APART: f32 = 4.5;
const RING_TOP: f32 = 0.33;
const LINE_END: f32 = 0.67;
const HIGH: f32 = 0.13;
const SLASH: usize = 10;
const SLASH_DOT: f32 = 0.9;
const SLASH_WIDE: f32 = 6.0;
const PERCENT_WIDTH: f32 = 19.0;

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

/// The quad `draw_menu_text` would draw for the letter centred on x at y, in `level` (the font's
/// texture is current afterwards).
fn letter(font: MenuFont, letter: &[u8], x: f32, y: f32, level: u32) -> Option<Quad> {
    CAPTURE.store(true, Ordering::Relaxed);
    with_game_str(letter, |l| draw_menu_text(font, x, y, l, SCALE, grey(level), 0));
    CAPTURE.store(false, Ordering::Relaxed);
    QUAD.lock().unwrap().take()
}

/// `draw_menu_text`'s colour (0x00RRGGBB) for a grey level.
fn grey(level: u32) -> u32 {
    level << 16 | level << 8 | level
}

/// The width of `text` (in the game's code page) at `scale`.
fn width(font: MenuFont, text: &[u8], scale: f32) -> f32 {
    with_game_str(text, |text| menu_text_width(font, text) as f32 * scale)
}

/// A piece of a label: text, a dot, a dash, a capital F or a percent sign, centred on x.
enum Piece {
    Text(f32, Vec<u8>),
    Dot(f32),
    Dash(f32),
    CapitalF(f32),
    Percent(f32),
}

/// The pieces of `text` (in the game's code page) from x 0, each "." a dot, each "-" a dash,
/// each "F" a capital F and each "%" a percent sign, and the whole width.
fn layout(font: MenuFont, text: &[u8]) -> (Vec<Piece>, f32) {
    let mark = width(font, b"i", SCALE) * 0.5;
    let space = width(font, b"a a", SCALE) - width(font, b"aa", SCALE);
    let (dot, dash, capital_f) = (mark + 2.0 * DOT_ROOM, 2.0 * (space + DASH_ROOM), width(font, b"l", SCALE) + F_EXTRA);
    let mut pieces = Vec::new();
    let mut x = 0.0;
    let mut part = Vec::new();
    let flush = |part: &mut Vec<u8>, pieces: &mut Vec<Piece>, x: &mut f32| {
        if !part.is_empty() {
            let w = width(font, part, SCALE);
            pieces.push(Piece::Text(*x + w / 2.0, std::mem::take(part)));
            *x += w;
        }
    };
    let mut bytes = text.iter().copied().peekable();
    while let Some(c) = bytes.next() {
        match c {
            b'.' | b'-' | b'F' | b'%' => {
                // The spaces before a dash or an F, and after a dash, are laid out here (`DASH_ROOM`,
                // `F_SPACE`).
                let mut spaces = 0;
                while c != b'.' && part.last() == Some(&b' ') {
                    part.pop();
                    spaces += 1;
                }
                if c == b'-' {
                    spaces = 0;
                    while bytes.next_if_eq(&b' ').is_some() {}
                }
                flush(&mut part, &mut pieces, &mut x);
                x += spaces as f32 * F_SPACE;
                let (w, piece): (f32, fn(f32) -> Piece) = match c {
                    b'.' => (dot, Piece::Dot),
                    b'-' => (dash, |x| Piece::Dash(x - DASH_LEFT)),
                    b'%' => (PERCENT_WIDTH, Piece::Percent),
                    _ => (capital_f, Piece::CapitalF),
                };
                pieces.push(piece(x + w / 2.0));
                x += w;
            }
            _ => part.push(c),
        }
    }
    flush(&mut part, &mut pieces, &mut x);
    (pieces, x)
}

/// Draws the dot of the font's "i" centred on x at y (the letters' line), `stretch` times as
/// wide and moved down by `drop` of the letter's height.
fn draw_dot(font: MenuFont, x: f32, y: f32, level: u32, stretch: f32, drop: f32) {
    let Some((qx, qy, w, h, colour, u0, v0, u1, v1, flag)) = letter(font, b"i", x, y, level) else { return };
    let part = (h as f32 * DOT_PART).round() as i32;
    let drop = (h as f32 * drop).round() as i32;
    let wide = (w as f32 * stretch).round() as i32;
    draw_sprite(qx - (wide - w) / 2, qy + drop, wide, part, colour, u0, v0, u1, v0 + (v1 - v0) * DOT_PART, flag);
}

/// Draws a capital F centred on x at y: the font's "l" as its stem, then the two bars.
fn draw_capital_f(font: MenuFont, x: f32, y: f32, level: u32) {
    let stem = x - F_EXTRA / 2.0;
    let Some((qx, qy, w, h, colour, u0, v0, u1, v1, flag)) = letter(font, b"l", stem, y, level) else { return };
    draw_sprite(qx, qy, w, h, colour, u0, v0, u1, v1, flag);
    // The dot's visible width is about a sixth of the "i"'s quad, which is the "l"'s height too.
    let bar = |stretch: f32| w as f32 * stretch / 6.0;
    for (at, stretch) in [(F_TOP, F_TOP_STRETCH), (F_MID, F_MID_STRETCH)] {
        draw_dot(font, stem + bar(stretch) / 2.0, y, level, stretch, at - DOT_MIDDLE);
    }
}

/// Draws a percent sign centred on x at y.
fn draw_percent(font: MenuFont, x: f32, y: f32, level: u32) {
    for (side, glyph, end) in [(-1.0, RING_TOP, HIGH), (1.0, LINE_END, LINE_END)] {
        let Some((qx, qy, w, h, colour, u0, v0, u1, v1, flag)) = letter(font, b"o", x + side * RINGS_APART, y, level) else { return };
        let (wide, high) = ((w as f32 * RING).round() as i32, (h as f32 * RING).round() as i32);
        let top = qy as f32 + h as f32 * (end - glyph * RING);
        draw_sprite(qx + (w - wide) / 2, top.round() as i32, wide, high, colour, u0, v0, u1, v1, flag);
    }
    for i in 0..SLASH {
        let up = i as f32 / (SLASH - 1) as f32;
        draw_dot(font, x + (up - 0.5) * SLASH_WIDE, y, level, SLASH_DOT, LINE_END - DOT_MIDDLE + (HIGH - LINE_END) * up);
    }
}

/// The shadow's move for a text centred at (x, y): as `menu_shadow_offset`, away from the mouse.
fn shadow_offset(x: f32, y: f32) -> (f32, f32) {
    let (strength, limit) = (MENU_SHADOW_STRENGTH.get(), MENU_SHADOW_LIMIT.get());
    let away = |point: f32, mouse: i32| ((-(mouse - point as i32)).wrapping_mul(strength) >> 8).clamp(-limit, limit) as f32;
    (away(x, MOUSE_X.get()), away(y, MOUSE_Y.get()))
}

/// Draws `text` (in the game's code page) on the line `y` from `left` (or, with `right`, ending at `left`): its
/// shadow, then the text.
fn draw_label(font: MenuFont, text: &[u8], left: f32, y: f32, right: bool) {
    let (pieces, total) = layout(font, text);
    let left = if right { left - total } else { left };
    let (dx, dy) = shadow_offset(left + total / 2.0, y);
    // The Software Renderer's menu has no shadows (draw_main_menu skips them), nor do we.
    let shadow = renderer_is_software() == 0;
    for (mode, level, (sx, sy)) in [(BLEND_SHADOW, 0xff, (dx, dy)), (BLEND_ADD, GREY, (0.0, 0.0))] {
        if mode == BLEND_SHADOW && !shadow {
            continue;
        }
        set_blend_mode(mode);
        let (x0, y) = (left + sx, y + sy);
        for piece in &pieces {
            match piece {
                Piece::Text(x, part) => {
                    with_game_str(part, |part| draw_menu_text(font, x0 + x, y, part, SCALE, grey(level), 0));
                }
                Piece::Dot(x) => draw_dot(font, x0 + x, y, level, 1.0, DOT_DROP),
                Piece::Dash(x) => draw_dot(font, x0 + x, y, level, DASH_STRETCH, DASH_DROP),
                Piece::CapitalF(x) => draw_capital_f(font, x0 + x, y, level),
                Piece::Percent(x) => draw_percent(font, x0 + x, y, level),
            }
        }
    }
}

/// Draws the labels (after the logo, each frame of the menu screen; in the window's original
/// look too, but not in a screenshot's picture of it, render/original_look.rs).
pub fn draw() {
    use crate::game::texts;
    use crate::render::{original_look, upscale_model};
    if original_look::drawing() && original_look::drawing_shot() {
        return;
    }
    let Some(font) = super::quick_save::font() else { return };
    let frame_width = crate::game::widescreen::wide_menu::frame_width();
    push_blend_mode();
    let words = &crate::state().texts;
    let look = words.get(original_look::drawn().text());
    draw_label(font, &[look, b" - ", words.get("look_key")].concat(), MARGIN, Y, false);
    if let Some((made, all, works)) = upscale_model::progress::left() {
        let what = words.get(if works { texts::UPSCALING_ASSETS } else { texts::ASSETS_UPSCALED });
        let count = [made.to_string().as_bytes(), b" ", words.get(texts::OF), b" ", all.to_string().as_bytes(), b" - ", format!("{}%", made * 100 / all).as_bytes()].concat();
        draw_label(font, &[what, b" - ", &count].concat(), MARGIN, Y - LINE, false);
    }
    draw_label(font, format!("v{}", settings::VERSION).as_bytes(), frame_width as f32 - MARGIN, Y, true);
    pop_blend_mode();
}
