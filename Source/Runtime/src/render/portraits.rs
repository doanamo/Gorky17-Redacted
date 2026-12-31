//! The character portraits drawn again at the window's resolution, upscaled by MetalFX (Direct3D
//! on Metal; `--no-upscale-portraits` for the game's own). The game draws a portrait as a sprite
//! frame (`draw_sprite_frame`) into the 640 picture: the dialogue's speaker, the battle panel's
//! heroes, the inventory, the popups, the battle summary, an enemy's card. It is noted for the window
//! as every sprite of the interface is (pictures.rs), with its look (`look`).
//!
//! **Which sprites:** the portrait sets in `icons\` (`is_portrait`): a hero's four frames
//! (86×90 for dialogues, 51×70, 39×47 normal and greyed) or a speaker's or monster's one (86×90
//! or 92×85). The items' pictures there have two frames.
//!
//! **One picture for all of a hero's frames** (`upscale-portraits`): the smaller ones are drawings of the large one's head, the
//! 39×47 ones (the battle panel, normal and greyed) coarser, with colours of their own. The window draws, in their place, the
//! large frame's part that frames the head as they do (`Cut`; `DETAIL_CROP`, the same for every hero), where it gives the cell at
//! least that part's pixels; below that, the frame itself. The greyed frame is always the normal one's picture, greyed by the
//! shader as the game greys it (`grey_line`).
//!
//! **Larger in the popups** (`upscale-portraits`): where the game draws the 51×70 frame (the stats popup, which is also the
//! inventory's hero panel and the level-up screen, and the weapon skills popup), a larger part of the large frame is drawn at its
//! own scale, with the shoulders (`larger`, `draw_larger`).
//!
//! **The fade:** the large and 51×70 frames (dialogues, the victory summary, the popups) are cut off by their sides and bottom at the shoulders; their
//! alpha fades out over the last tenth or so of the frame's width to each side, so the body melts into
//! what is behind instead of ending in straight edges. The 39×47 heads fill the battle panel's
//! slots and keep theirs.

use bridge::Flow;
use bridge::sprites::{Rect, SpriteSet};
use std::sync::Arc;

use crate::platform::mac::cursor::{Frame, guest_frame};
use crate::render::pictures::{Cut, Look, rgb};
use crate::render::upscale_model::Kind;

/// The frames of a portrait set, as (width, height): a hero's, then a speaker's or monster's.
pub const HERO_FRAMES: [(usize, usize); 4] = [(86, 90), (51, 70), (39, 47), (39, 47)];
const ONE_FRAME: [(usize, usize); 2] = [(86, 90), (92, 85)];

/// The part of a hero's large frame (x, y, width, height) the window draws for the 39×47
/// frames: their framing of the head, at 39×47's proportions (fitted to every hero's frames).
const DETAIL_CROP: [f32; 4] = [8.0, 4.0, 63.0, 76.0];
/// The columns (first, count) of a hero's large frame drawn in the popups: without the first few, so that the head stays
/// clear of the longest name (BT's, Wasilij Dobrovsky) in the stats popup.
const LARGER_COLUMNS: (usize, usize) = (9, 77);
/// The rows from the top of the head to the lower edge there: what the popups' name plates have room for.
const LARGER_ROWS: usize = 70;
/// Where they go from the 51×70 frame's corner: a little left, where the fade begins on the plate's edge, and the top of
/// the head a little down.
const LARGER_FROM: (i32, i32) = (-2, 1);
/// A hero's 51×70 frame.
const MEDIUM_FRAME: u32 = 1;
/// A hero's 39×47 frames: normal and greyed.
pub const SMALL_FRAME: u32 = 2;
const GREYED_FRAME: u32 = 3;

/// Whether a frame `width` × `height` fades out at its sides: the large and 51×70 frames, cut
/// off at the shoulders.
fn fades(width: usize, height: usize) -> bool {
    ONE_FRAME.contains(&(width, height)) || (width, height) == HERO_FRAMES[1]
}

/// On: Direct3D on Metal draws the port's look, with `upscale-portraits` or the model's portraits.
fn enabled() -> bool {
    (crate::state().upscale_portraits || crate::render::upscale_model::draws(Kind::Portraits)) && crate::state().direct3d && !crate::render::original_look::live()
}

/// Whether `set` is a portrait set.
pub fn is_portrait(set: SpriteSet) -> bool {
    has_portrait_sizes(set.frame_count().get(), |i| set.frame(i).map(|(dims, _)| ((dims & 0x7fff) as usize, (dims >> 16) as usize)))
}

/// Whether the `count` frames of a set have a portrait's sizes.
fn has_portrait_sizes(count: u32, size: impl Fn(u32) -> Option<(usize, usize)>) -> bool {
    match count {
        1 => size(0).is_some_and(|s| ONE_FRAME.contains(&s)),
        4 => (0..4).all(|i| size(i) == Some(HERO_FRAMES[i as usize])),
        _ => false,
    }
}

/// `set`'s `frame` (decoded `f`) as a portrait's look, made once: its shape fading at its sides
/// (`fades`), with the picture it is a part of (`cut`); for the 51×70 frame the larger picture drawn in its place (`larger`).
/// None for a sprite that isn't a portrait.
pub fn look(set: SpriteSet, frame: u32, f: &Arc<Frame>) -> Option<Arc<Look>> {
    if !enabled() || !is_portrait(set) {
        return None;
    }
    Some(crate::render::pictures::look(f, || {
        if frame == MEDIUM_FRAME && crate::state().upscale_portraits && let Some(large) = guest_frame(set, 0) {
            return larger(&large);
        }
        let cut = if set.frame_count().get() == 4 { cut(frame, crate::state().upscale_portraits, |i| guest_frame(set, i)) } else { None };
        Look { cut, ..portrait_look(f, fades(f.width, f.height)) }
    }))
}

fn portrait_look(f: &Arc<Frame>, fade: bool) -> Look {
    Look::new(f.clone(), fade, None, None).by_model(Kind::Portraits).first_pass(crate::state().upscale_portraits)
}

/// The larger picture drawn in the popups: a part of a hero's large frame (`larger_part`).
fn larger(large: &Arc<Frame>) -> Look {
    let f = larger_part(large);
    let part = [LARGER_COLUMNS.0 as f32, 0.0, f.width as f32, f.height as f32];
    let cut = Some(Cut { whole: Arc::new(portrait_look(large, false)), part, reduces: false, fade: true, grey: None });
    Look { cut, ..portrait_look(&Arc::new(f), true) }
}

/// The pixels of that part: from the first row, transparent above the head, so that the fade (`fades`) leaves the hair alone.
fn larger_part(large: &Frame) -> Frame {
    let (first, width) = LARGER_COLUMNS;
    let height = (head_top(large) + LARGER_ROWS).min(large.height);
    let pixels = large.pixels.chunks(large.width).take(height).flat_map(|row| &row[first..first + width]).copied().collect();
    Frame { width, height, pixels }
}

/// A frame's first row with a pixel.
fn head_top(f: &Frame) -> usize {
    f.pixels.iter().position(Option::is_some).map_or(0, |i| i / f.width)
}

/// What the model may be given of a portrait set's `frames`, each with the setting that has another drawn in its place
/// (`settings::upscaler::Picture::remade`): never the greyed frame. None for any other set's.
pub fn sources_of(frames: &[Arc<Frame>]) -> Option<Vec<(&Arc<Frame>, Option<&'static str>)>> {
    let is_portrait = has_portrait_sizes(frames.len() as u32, |i| frames.get(i as usize).map(|f| (f.width, f.height)));
    is_portrait.then(|| frames.iter().take(GREYED_FRAME as usize).enumerate().map(|(i, f)| (f, (i > 0).then_some("upscale-portraits"))).collect())
}

/// Part of the hook on `draw_sprite_frame` (f_0041b920), before the interface's other sprites: in place of a hero's 51×70 frame the larger picture
/// (`larger`) is drawn (`LARGER_FROM`).
pub fn draw_larger(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) -> Flow {
    if frame != MEDIUM_FRAME || part.is_some() || !crate::state().upscale_portraits {
        return Flow::RunOriginal;
    }
    let Some(look) = guest_frame(set, frame).and_then(|f| look(set, frame, &f)) else { return Flow::RunOriginal };
    let (x, y) = (x + LARGER_FROM.0, y + LARGER_FROM.1 - head_top(&look.frame) as i32);
    if !crate::render::pictures::note_whole(&look, x, y) {
        crate::render::pictures::draw_made(&look.frame, x, y);
    }
    Flow::Done(())
}

/// The picture a hero's `frame` is drawn from as a part: the large one if they all are (`from_large`), else only the greyed frame's, the
/// normal one.
fn cut(frame: u32, from_large: bool, get: impl Fn(u32) -> Option<Arc<Frame>>) -> Option<Cut> {
    let grey = if frame == GREYED_FRAME { Some(grey_line(&*get(SMALL_FRAME)?, &*get(GREYED_FRAME)?)) } else { None };
    let (whole, part) = match frame {
        SMALL_FRAME | GREYED_FRAME if from_large => (get(0)?, DETAIL_CROP),
        GREYED_FRAME => {
            let normal = get(SMALL_FRAME)?;
            let part = [0.0, 0.0, normal.width as f32, normal.height as f32];
            (normal, part)
        }
        _ => return None,
    };
    let fade = fades(get(frame)?.width, get(frame)?.height);
    Some(Cut { whole: Arc::new(portrait_look(&whole, false)), part, reduces: false, fade, grey })
}

fn luminance(c: u16) -> f32 {
    let [r, g, b] = rgb(c);
    0.299 * r + 0.587 * g + 0.114 * b
}

/// How the game greyed `normal` into `grey` (`Cut::grey`): each hero's greyed frame is its normal one's
/// luminance, brightened and its contrast changed by the hero's own amounts, which
/// a line fitted through their pixels gives back (within a few of 255).
fn grey_line(normal: &Frame, grey: &Frame) -> [f32; 2] {
    let pairs: Vec<(f32, f32)> = normal.pixels.iter().zip(&grey.pixels).filter_map(|(n, g)| Some((luminance((*n)?), rgb((*g)?)[1]))).collect();
    let count = pairs.len().max(1) as f32;
    let (mean_x, mean_y) = pairs.iter().fold((0.0, 0.0), |(x, y), (a, b)| (x + a / count, y + b / count));
    let (sxx, sxy) = pairs.iter().fold((0.0, 0.0), |(xx, xy), (a, b)| (xx + (a - mean_x) * (a - mean_x), xy + (a - mean_x) * (b - mean_y)));
    let slope = if sxx > 0.0 { sxy / sxx } else { 1.0 };
    [slope, (mean_y - slope * mean_x) / 255.0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_larger_picture_ends_below_the_head() {
        let (w, h) = (86, 90);
        for (top, height) in [(5, 75), (11, 81), (25, 90)] {
            let pixels = (0..w * h).map(|i| (i / w >= top).then_some((i % w) as u16)).collect();
            let part = larger_part(&Frame { width: w, height: h, pixels });
            assert_eq!((part.width, part.height, head_top(&part)), (77, height, top));
            assert_eq!(part.pixels[top * 77], Some(9));
        }
    }

    #[test]
    fn greying_follows_the_games_own() {
        // The game's greyed frame: half the luminance, plus 64.
        let grey = |v: f32| {
            let (five, six) = ((v * 31.0 / 255.0).round() as u16, (v * 63.0 / 255.0).round() as u16);
            five << 11 | six << 5 | five
        };
        let normal = Frame { width: 3, height: 1, pixels: vec![Some(0), Some(0xffff), None] };
        let greyed_by_game = Frame { width: 3, height: 1, pixels: vec![Some(grey(64.0)), Some(grey(191.5)), None] };
        let [slope, offset] = grey_line(&normal, &greyed_by_game);
        assert!((slope - 0.5).abs() < 0.01 && (offset * 255.0 - 64.0).abs() < 2.0, "{slope} {offset}");
    }
}
