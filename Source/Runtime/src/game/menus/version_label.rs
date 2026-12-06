//! version_label.rs: "unofficial remaster" under the logo and the version ("v1.0") in the bottom
//! right corner of the menu screen (the main menu, its submenus and the Escape menu), so the port
//! and its version show in full screen too, where the window's title bar does not.
//!
//! Drawn with the menu's own text routine and font (`draw_menu_text`, our copy of the menu's
//! font: quick_save.rs), additive as the menu blends its text, right after the logo (the hook on
//! `draw_sprite`, after the logo's last sprite, so the logo's shadow, drawn before, never covers
//! them), in the frame's own coordinates, which widescreen leaves alone there. The line under
//! the logo ends at the logo's right edge and follows it as it slides in a wide frame
//! (wide_menu.rs). The version is `settings::VERSION` (`Source/Version.txt`).
//!
//! The menu's font ("3d_menu") has lower-case letters and digits only (its items are all lower
//! case): a character it lacks is drawn as nothing, with no width. So the name is lower case, and
//! the version's dots are each a small "o".

use bridge::canvas::{MenuFont, draw_menu_text, menu_text_width};
use bridge::renderer::{BLEND_ADD, pop_blend_mode, push_blend_mode, set_blend_mode};
use bridge::with_game_str;

/// The line under the logo: its scale, its y (the logo ends at 142) and its grey (additive, so
/// darker is fainter).
const NAME: &str = "unofficial remaster";
const NAME_SCALE: f32 = 0.55;
const NAME_Y: f32 = 156.0;
const NAME_GREY: u32 = 0xe0;
/// The version in the corner: scale, its right end's margin, its y, grey.
const VERSION_SCALE: f32 = 0.45;
const VERSION_MARGIN: f32 = 10.0;
const VERSION_Y: f32 = 462.0;
const VERSION_GREY: u32 = 0xa0;
/// A dot: an "o" this much smaller than the text, this far down from the text's y (in the
/// text's size).
const DOT_SCALE: f32 = 0.3;
const DOT_DROP: f32 = 5.0;

/// The width of `text` at `scale`.
fn width(font: MenuFont, text: &str, scale: f32) -> f32 {
    with_game_str(text.as_bytes(), |text| menu_text_width(font, text) as f32 * scale)
}

/// Draws `text` with its right end at `right` (`draw_menu_text` centres it on x), each "." as a
/// dot.
fn draw_right(font: MenuFont, text: &str, right: f32, y: f32, scale: f32, grey: u32) {
    let colour = grey << 16 | grey << 8 | grey;
    let parts: Vec<&str> = text.split('.').collect();
    let dot = width(font, "o", scale * DOT_SCALE) * 1.5;
    let total: f32 = parts.iter().map(|p| width(font, p, scale)).sum::<f32>() + dot * (parts.len() - 1) as f32;
    let mut x = right - total;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            with_game_str(b"o", |o| draw_menu_text(font, x + dot / 2.0, y + DOT_DROP * scale, o, scale * DOT_SCALE, colour, 0));
            x += dot;
        }
        let w = width(font, part, scale);
        with_game_str(part.as_bytes(), |part| draw_menu_text(font, x + w / 2.0, y, part, scale, colour, 0));
        x += w;
    }
}

/// Draws the two labels (after the logo, each frame of the menu screen).
pub fn draw() {
    let Some(font) = super::quick_save::font() else { return };
    let (frame_width, _, logo_right) = crate::game::widescreen::wide_menu::frame_and_logo();
    push_blend_mode();
    set_blend_mode(BLEND_ADD);
    draw_right(font, NAME, logo_right as f32, NAME_Y, NAME_SCALE, NAME_GREY);
    draw_right(font, &format!("v{}", settings::VERSION), frame_width as f32 - VERSION_MARGIN, VERSION_Y, VERSION_SCALE, VERSION_GREY);
    pop_blend_mode();
}
