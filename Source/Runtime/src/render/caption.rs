//! The captions ("gdzieś w Rosji, 25 września 2008" under the opening cinematic, "gdzieś w Polsce,
//! 14 sierpnia 2009" on arrival in the port) drawn as text at the window's resolution in a
//! typewriter font (Direct3D on Metal; `--no-smooth-fonts` for the game's own). The game's
//! captions are pictures: frames of `intro.spr`, 640×40 opaque black strips with the text in
//! them (each release with its own), shown from 2 to 8 seconds after the Signature command or the
//! video's start, faded in and out by a black quad over them. The window could only magnify
//! their small letters.
//!
//! **The change:** the hook draws the strip without its text (the frame's background colour)
//! and draws the caption's letters in font `CAPTION` (render/fonts.rs, TT2020) in the picture's
//! colour, on its baseline, at its height and its typewriter's fixed step, the text from
//! `text_localization.txt` in the release's language. The window draws letters over everything, the quad
//! included, so each letter's colour is darkened as the quad darkens the strip. The port's
//! caption goes to the pixel fonts' renderer as if a pixel font had drawn it there; the
//! cinematic's to the video layer (display.rs, `draw_video`), under the video where the game
//! copies the strip. A picture of another shape is drawn as the game draws it.

use bridge::Flow;
use bridge::location::{SIGNATURE_SPRITES, SIGNATURE_START};
use bridge::program::seconds;
use bridge::video::VIDEO_CLOCK_START;
use bridge::sprites::{Rect, SPRITE_CLIP, SPRITE_TARGET, SpriteSet};

use crate::game::texts;
use crate::platform::mac::cursor::guest_frame;
use crate::platform::mac::display;
use crate::render::fonts::{self, CAPTION, Drawn, Letter, Shown};
use std::sync::{Arc, Mutex};

/// The caption pictures' size.
const WIDTH: usize = 640;
const HEIGHT: usize = 40;
/// Where the pictures' text lies, in their pixels: the first letter's left edge, the step from
/// one letter to the next (a typewriter's: every letter as wide), the baseline (the row under
/// the capitals' feet), the capitals' and the small letters' heights.
const LEFT: i32 = 17;
const STEP: i32 = 9;
const BASELINE: f32 = 16.0;
const CAP_HEIGHT: f32 = 11.0;
const X_HEIGHT: f32 = 8.0;

/// The text of each frame of `intro.spr`: frame 0 under the opening cinematic, frame 1 on
/// arrival in the port (`Signature(1)` in 01_port.lev).
const TEXTS: [&str; 2] = [texts::CAPTION_RUSSIA, texts::CAPTION_POLAND];

/// The frame row the cinematic's caption is copied to, under the video.
const VIDEO_ROW: i32 = 420;

/// When the video playing now started its loop (`seconds`, `clock_started`): its caption fades
/// by the time since.
static VIDEO_START: Mutex<Option<f64>> = Mutex::new(None);

/// The cinematic's caption as the window draws it now (display.rs, the video layer): its letters
/// in the frame's pixels, darkened by the fade.
static VIDEO_CAPTION: Mutex<Option<Arc<Shown>>> = Mutex::new(None);

/// How much of the caption shows `t` seconds after the Signature command or the video's start:
/// the opposite of the game's black quad over it (it fades in from 2 to 3 seconds and out from 7
/// to 8).
fn visible(t: f32) -> f32 {
    (t - 2.0).min(8.0 - t).clamp(0.0, 1.0)
}

/// RGB 565 `colour` darkened to `by` (0 black, 1 as it is).
fn darkened(colour: u16, by: f32) -> u16 {
    let scale = |v: u16, max: u16| ((v as f32 * by).round() as u16).min(max);
    scale(colour >> 11, 31) << 11 | scale(colour >> 5 & 63, 63) << 5 | scale(colour & 31, 31)
}

/// How many of a caption picture's pixels have its text's colour at least: a few stray ones are
/// brighter than the Polish release's text.
const INK_PIXELS: usize = 16;

/// The colour of a caption picture's text: the brightest that isn't a stray pixel's
/// (`INK_PIXELS`). Not the most frequent: the English release's letters have a dark glow around
/// them, whose nearly black colours cover far more than theirs.
fn ink(pixels: &[Option<u16>], background: u16) -> Option<u16> {
    let mut counts = std::collections::HashMap::new();
    for &p in pixels.iter().flatten().filter(|&&p| p != background) {
        *counts.entry(p).or_insert(0usize) += 1;
    }
    // Of 5, 6 and 5 bits a channel.
    let brightness = |c: u16| 2 * (c >> 11) + (c >> 5 & 63) + 2 * (c & 31);
    counts.into_iter().filter(|&(_, n)| n >= INK_PIXELS).map(|(colour, _)| colour).max_by_key(|&c| (brightness(c), c))
}

/// A video starts (`play_video_file`); its time counts from `clock_started`.
pub fn video_started() {
    *VIDEO_START.lock().unwrap() = Some(seconds());
    *VIDEO_CAPTION.lock().unwrap() = None;
}

/// Hook on `start_ticks`' entry: `play_video` takes the time its loop counts from right after it.
pub fn clock_started() {
    let mut start = VIDEO_START.lock().unwrap();
    if start.is_some() && bridge::caller() == VIDEO_CLOCK_START {
        *start = Some(seconds());
    }
}

/// The video has ended.
pub fn video_ended() {
    *VIDEO_START.lock().unwrap() = None;
    *VIDEO_CAPTION.lock().unwrap() = None;
}

/// The cinematic's caption letters the window draws with the video picture handed over now.
pub fn video_letters() -> Option<Arc<Shown>> {
    VIDEO_CAPTION.lock().unwrap().clone()
}

/// Hook on `draw_sprite_frame`, for the captions' pictures: the location's (`SIGNATURE_SPRITES`)
/// and the cinematic's (`play_video` loads its own `intro.spr` and draws frame 0 at 0, 0 for each
/// new video picture from 2 to 8 seconds in, then copies it under the video at row 420).
pub fn draw(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) -> Flow {
    let video = *VIDEO_START.lock().unwrap();
    let location = SIGNATURE_SPRITES.get() == Some(set);
    if part.is_some() || !fonts::enabled() || !(location || (video.is_some() && (x, y) == (0, 0) && set.frame_count().get() == 2)) {
        return Flow::RunOriginal;
    }
    let state = crate::state();
    let Some(&key) = TEXTS.get(frame as usize) else { return Flow::RunOriginal };
    let text: Vec<char> = state.texts.get(key).iter().map_while(|&b| state.texts.character(b)).collect();
    let Some(f) = guest_frame(set, frame) else { return Flow::RunOriginal };
    let (Some(Some(background)), true) = (f.pixels.first().copied(), (f.width, f.height) == (WIDTH, HEIGHT)) else {
        return Flow::RunOriginal;
    };
    let Some(colour) = ink(&f.pixels, background) else { return Flow::RunOriginal };
    if fonts::measure_caption(BASELINE, CAP_HEIGHT, X_HEIGHT, STEP as f32).is_none() {
        return Flow::RunOriginal;
    }
    // Where the strip goes in the locked picture (the location's; the cinematic's letters are the
    // window's own, in the frame's pixels).
    let pitch = SPRITE_TARGET.pitch().get();
    let placed = SPRITE_TARGET.start().and_then(|s| fonts::in_picture(s, pitch));
    let (panel, row, column) = match placed {
        Some(p) => p,
        None if !location => (false, 0, 0),
        None => return Flow::RunOriginal,
    };
    // The strip without its text: with the interface on the GPU a fill the window draws
    // (render/pictures.rs), under the letters.
    let clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get()];
    let inside = |px: i32, py: i32| (clip[0]..=clip[2]).contains(&px) && (clip[1]..=clip[3]).contains(&py);
    let own = location && crate::render::pictures::own_pictures();
    if own {
        crate::render::pictures::fill(x, y, WIDTH as i32, HEIGHT as i32, background);
    } else {
        for py in y..y + HEIGHT as i32 {
            for px in x..x + WIDTH as i32 {
                if let (true, Some(p)) = (inside(px, py), SPRITE_TARGET.pixel(px, py)) {
                    p.set(background);
                }
            }
        }
    }
    let start = if location { SIGNATURE_START.get() as f64 } else { video.unwrap_or_default() };
    let colour = darkened(colour, visible((seconds() - start) as f32));
    let letter = |i: usize, char: char, code: u8, top: i32, clip: [i32; 4]| Letter {
        x: x + column + LEFT + STEP * i as i32,
        y: top,
        width: STEP,
        height: HEIGHT as i32,
        clip,
        font: CAPTION,
        code,
        char,
        colour,
        limit: i32::MAX,
    };
    let letters = text.iter().zip(state.texts.get(key)).enumerate();
    if !location {
        // The cinematic: the window draws the letters where the game copies the strip, the whole
        // frame their clip (the frame isn't the Direct3D path's, which draws the others).
        let clip = [0, 0, crate::game::widescreen::width() as i32 - 1, display::HEIGHT as i32 - 1];
        let shown = Shown::of(letters.map(|(i, (&char, &code))| letter(i, char, code, VIDEO_ROW, clip)).collect());
        *VIDEO_CAPTION.lock().unwrap() = Some(Arc::new(shown));
        return Flow::Done(());
    }
    // The location: each letter in a cell of the strip one step wide whose pixels are its ink
    // (all of them the background, which the renderer gives back as it takes the letter out);
    // over the window's strip, none (nothing was written).
    for (i, (&char, &code)) in letters {
        let left = x + LEFT + STEP * i as i32;
        let cell: Vec<(i16, i16, u16, u16)> = (0..HEIGHT as i32)
            .flat_map(|dy| (0..STEP).map(move |dx| (dx, dy)))
            .filter(|&(dx, dy)| inside(left + dx, y + dy))
            .map(|(dx, dy)| (dx as i16, dy as i16, background, background))
            .collect();
        if cell.is_empty() {
            continue;
        }
        let cell = if own { Vec::new() } else { cell };
        let clip = [clip[0] + column, clip[1] + row, clip[2] + column, clip[3] + row];
        fonts::add_drawn(Drawn { pitch, panel, letter: letter(i, char, code, y + row, clip), ink: cell, order: crate::render::pictures::next_order() });
    }
    Flow::Done(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::Font;

    #[test]
    fn the_ink_is_the_text_s_colour_not_its_glow_s_or_a_stray_pixel_s() {
        let picture = |colours: &[(u16, usize)]| colours.iter().flat_map(|&(c, n)| std::iter::repeat_n(Some(c), n)).collect::<Vec<_>>();
        // The commonest colours of the English and the Polish release's pictures.
        assert_eq!(ink(&picture(&[(0, 18619), (0x0020, 1437), (0x0041, 1045), (0x1c71, 80), (0x1bcf, 74)]), 0), Some(0x1c71));
        assert_eq!(ink(&picture(&[(0, 23964), (0x03ae, 499), (0x0020, 131), (0x1c71, 1), (0x1c30, 3)]), 0), Some(0x03ae));
        assert_eq!(ink(&picture(&[(0, 25600)]), 0), None);
    }

    #[test]
    fn the_caption_fades_as_the_game_s_quad() {
        assert_eq!(visible(1.9), 0.0);
        assert_eq!(visible(2.5), 0.5);
        assert_eq!(visible(5.0), 1.0);
        assert_eq!(visible(7.75), 0.25);
        assert_eq!(visible(8.1), 0.0);
    }

    #[test]
    fn the_font_has_every_letter_of_the_caption_in_every_language() {
        let face = fonts::face(CAPTION).expect("the captions' font");
        for language in ["de", "en", "es", "fr", "pl", "ru"] {
            let texts = texts::Texts::for_language(language);
            for key in TEXTS {
                for &byte in texts.get(key) {
                    let c = texts.character(byte).unwrap_or_else(|| panic!("{key} {language}: a byte its code page lacks"));
                    assert_ne!(face.glyph_id(c).0, 0, "{key} {language}: no {c}");
                }
            }
        }
    }

    #[test]
    fn darkened_colours_keep_their_hue() {
        assert_eq!(darkened(0x03ae, 1.0), 0x03ae);
        assert_eq!(darkened(0x03ae, 0.0), 0);
        assert_eq!(darkened(0xffff, 0.5), (16 << 11) | (32 << 5) | 16);
    }
}
