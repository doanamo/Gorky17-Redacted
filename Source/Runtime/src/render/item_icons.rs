//! The items' icons drawn from their large pictures (Direct3D on Metal; `--no-detailed-item-icons`
//! for the game's own, which the model still makes finer: `neural-upscaled-item-icons`). An item's sprite set in `icons\` has two frames: the large picture the
//! inventory's item box shows, and the small icon drawn everywhere else (the inventory's bag and
//! hand slots, the battle panel's weapon slot, the item list, an item carried on the mouse). The
//! window draws every sprite again at its own resolution (portraits.rs, pictures.rs); for an
//! icon it takes the large picture, which has two to four times the icon's pixels a side.
//!
//! **The fit** (`fit`): the two frames are separate renders of the item, with margins of their
//! own and a few at another angle or proportion (the axe, the sabre, the yellow card), so neither
//! frame's corner nor size tells where the large one goes. It is placed by the two shapes'
//! bounds: as large as fits the icon's, their middles together, so it covers nothing beside the
//! icon. The proportions stay the large picture's.
//!
//! **The shadow:** the game draws an icon's soft shadow (`sprite_shadow_draw`) after it, from the
//! icon's shape. The window draws it from the large picture's shape instead (`shadow`), in the
//! game's strengths and offsets, so it follows what is shown.

use bridge::sprites::SpriteSet;
use std::sync::Arc;

use crate::platform::mac::cursor::{Frame, guest_frame};
use crate::render::pictures::{Cut, Detail, Look};
use crate::render::upscale_model::Kind;

/// The frames of an item's set.
const LARGE: u32 = 0;
const ICON: u32 = 1;

/// The game's soft shadow: how far right and down its copies of the shape lie, in the icon's
/// pixels, and the alpha of black each gives (to 1/2, 5/8 and 3/4 of the brightness). A pixel
/// takes the first that covers it.
const SHADOW: [(f32, u8); 3] = [(1.0, 128), (2.0, 96), (3.0, 64)];
/// The rows the shadow's frame lies below the icon's (`pictures::shadow`).
pub const SHADOW_DOWN: i32 = 3;

/// On: Direct3D on Metal draws the port's look, with `detailed-item-icons` or the model's icons.
fn enabled() -> bool {
    (crate::state().detailed_item_icons || crate::render::upscale_model::draws(Kind::ItemIcons)) && crate::state().direct3d && !crate::render::original_look::live()
}

/// Whether frames of these sizes (width, height) are an item's: no other two-frame set the game
/// has comes near (`ItemPictures.py` lists them).
fn item_sizes(large: (usize, usize), icon: (usize, usize)) -> bool {
    (30..=80).contains(&icon.0) && (16..=48).contains(&icon.1) && 2 * large.0 >= 3 * icon.0 && large.1 >= icon.1
}

/// Whether `set` is an item's.
pub fn is_item(set: SpriteSet) -> bool {
    let size = |i: u32| set.frame(i).map(|(dims, _)| ((dims & 0x7fff) as usize, (dims >> 16) as usize));
    set.frame_count().get() == 2 && size(LARGE).zip(size(ICON)).is_some_and(|(large, icon)| item_sizes(large, icon))
}

/// Whether `set`'s `frame` is an item's icon the window draws.
pub fn is_icon(set: SpriteSet, frame: u32) -> bool {
    enabled() && frame == ICON && is_item(set)
}

/// Whether `set`'s `frame` is an item's large picture.
pub fn is_large(set: SpriteSet, frame: u32) -> bool {
    frame == LARGE && is_item(set)
}

/// `set`'s `frame` (decoded `f`) as an item icon's look, made once. None for any other sprite.
pub fn look(set: SpriteSet, frame: u32, f: &Arc<Frame>) -> Option<Arc<Look>> {
    if !is_icon(set, frame) {
        return None;
    }
    Some(crate::render::pictures::look(f, || icon_look(f, large(set))))
}

fn icon_look(f: &Arc<Frame>, large: Option<Arc<Frame>>) -> Look {
    let whole = |large: Arc<Frame>| Arc::new(crate::render::pictures::whole_look(&large, Kind::ItemIcons).first_pass(true));
    let cut = large.and_then(|l| Some(Cut { part: fit(f, &l)?.map(|v| v as f32), whole: whole(l), reduces: true, fade: false, grey: None }));
    let first_pass = cut.is_some() || crate::state().upscale_interface;
    Look { cut, ..Look::new(f.clone(), false, None, None).by_model(Kind::ItemIcons).first_pass(first_pass) }
}

/// What the model may be given of an item's `frames`, each with the setting that has another drawn in its place
/// (`settings::upscaler::Picture::remade`). None for any other set's.
pub fn sources_of(frames: &[Arc<Frame>]) -> Option<[(&Arc<Frame>, Option<&'static str>); 2]> {
    let [large, icon] = frames else { return None };
    let size = |f: &Frame| (f.width, f.height);
    item_sizes(size(large), size(icon)).then_some([(large, None), (icon, Some("detailed-item-icons"))])
}

/// The shadow of `set`'s `frame` (decoded `f`) as the window draws it, for the look of the game's
/// own. None for a sprite that is not an item's icon.
pub fn shadow_detail(set: SpriteSet, frame: u32, f: &Frame) -> Option<Detail> {
    if !is_icon(set, frame) {
        return None;
    }
    let (frame, alpha) = shadow(&fitted(f, &*large(set)?)?, f.height);
    Some(Detail { frame: Arc::new(frame), alpha: Some(alpha), ready: None })
}

/// `set`'s large picture, which its icon is drawn from. None with `--no-detailed-item-icons`.
fn large(set: SpriteSet) -> Option<Arc<Frame>> {
    crate::state().detailed_item_icons.then(|| guest_frame(set, LARGE)).flatten()
}

/// The bounds of a frame's drawn pixels: x0, y0, x1, y1 (the last two past them).
fn bounds(frame: &Frame) -> Option<[usize; 4]> {
    let drawn = frame.pixels.iter().enumerate().filter(|(_, p)| p.is_some()).map(|(i, _)| (i % frame.width, i / frame.width));
    drawn.fold(None, |b, (x, y)| {
        let [x0, y0, x1, y1] = b.unwrap_or([x, y, x + 1, y + 1]);
        Some([x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)])
    })
}

/// The part of `large` that stands for `icon`'s frame (x, y, width, height), in `large`'s pixels: of `icon`'s proportions, `large`'s
/// shape in it where `icon` has its own (the module's header). It may go over `large`'s sides.
fn fit(icon: &Frame, large: &Frame) -> Option<[i32; 4]> {
    let (i, l) = (bounds(icon)?, bounds(large)?);
    let size = |b: [usize; 4]| ((b[2] - b[0]) as f32, (b[3] - b[1]) as f32);
    let ((iw, ih), (lw, lh)) = (size(i), size(l));
    let scale = (lw / iw).max(lh / ih);
    let (width, height) = ((icon.width as f32 * scale).round() as usize, (icon.height as f32 * scale).round() as usize);
    // The shape's corner there: its middle on the icon's shape's, moved inside the frame.
    let corner = |i0: usize, i1: usize, length: f32, room: usize| {
        let at = (i0 + i1) as f32 / 2.0 * scale - length / 2.0;
        (at.round().max(0.0) as usize).min(room.saturating_sub(length as usize))
    };
    let (left, top) = (corner(i[0], i[2], lw, width), corner(i[1], i[3], lh, height));
    Some([l[0] as i32 - left as i32, l[1] as i32 - top as i32, width as i32, height as i32])
}

/// The part of `large` that `fit` finds, as a frame.
fn fitted(icon: &Frame, large: &Frame) -> Option<Frame> {
    let [left, top, width, height] = fit(icon, large)?;
    let (w, h) = (large.width as i32, large.height as i32);
    let at = |x: i32, y: i32| if (0..w).contains(&x) && (0..h).contains(&y) { large.pixels[(y * w + x) as usize] } else { None };
    let pixels = (0..width * height).map(|i| at(left + i % width, top + i / width)).collect();
    Some(Frame { width: width as usize, height: height as usize, pixels })
}

/// The soft shadow of `picture`, which stands for an icon `icon_height` high: a frame of its size
/// that lies `SHADOW_DOWN` of the icon's rows lower, black where the shadow falls beside the
/// picture, and each pixel's alpha.
fn shadow(picture: &Frame, icon_height: usize) -> (Frame, Vec<u8>) {
    let (w, h) = (picture.width as i32, picture.height as i32);
    let scale = picture.height as f32 / icon_height as f32;
    let drawn = |x: i32, y: i32| (0..w).contains(&x) && (0..h).contains(&y) && picture.pixels[(y * w + x) as usize].is_some();
    let down = (SHADOW_DOWN as f32 * scale).round() as i32;
    let alpha: Vec<u8> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w + down);
            if drawn(x, y) {
                return 0;
            }
            let covers = |&&(by, _): &&(f32, u8)| {
                let by = (by * scale).round() as i32;
                drawn(x - by, y - by)
            };
            SHADOW.iter().find(covers).map_or(0, |&(_, alpha)| alpha)
        })
        .collect();
    let pixels = alpha.iter().map(|&a| (a > 0).then_some(0)).collect();
    (Frame { width: picture.width, height: picture.height, pixels }, alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame whose pixels in `shape` (x0, y0, x1, y1) are drawn.
    fn frame(width: usize, height: usize, shape: [usize; 4]) -> Frame {
        let inside = |i: usize| (shape[0]..shape[2]).contains(&(i % width)) && (shape[1]..shape[3]).contains(&(i / width));
        Frame { width, height, pixels: (0..width * height).map(|i| inside(i).then_some(7)).collect() }
    }

    #[test]
    fn a_large_picture_lies_over_its_icons_shape() {
        // Margins of their own: the icon's shape at 10, 5, the large one's at its frame's corner.
        let part = fitted(&frame(40, 30, [10, 5, 30, 15]), &frame(60, 30, [0, 0, 60, 30])).unwrap();
        assert_eq!((part.width, part.height), (120, 90));
        assert_eq!(bounds(&part), Some([30, 15, 90, 45]));
    }

    #[test]
    fn a_picture_of_other_proportions_stays_whole_in_the_frame() {
        let part = fitted(&frame(40, 40, [0, 0, 40, 40]), &frame(160, 40, [0, 0, 160, 40])).unwrap();
        assert_eq!((part.width, part.height), (160, 160));
        assert_eq!(bounds(&part), Some([0, 60, 160, 100]));
        // Within the icon's shape, not only its frame.
        let part = fitted(&frame(40, 40, [0, 0, 10, 40]), &frame(80, 40, [0, 0, 80, 40])).unwrap();
        assert_eq!((part.width, bounds(&part)), (320, Some([0, 140, 80, 180])));
    }

    #[test]
    fn a_shadow_falls_beside_the_picture() {
        // One pixel of the icon a pixel: the shadow of a 2×2 square at 1, 1, three rows lower.
        let (f, alpha) = shadow(&frame(7, 7, [1, 1, 3, 3]), 7);
        assert_eq!((f.width, f.height), (7, 7));
        let at = |x: usize, y: usize| alpha[(y - 3) * 7 + x];
        assert_eq!([at(2, 3), at(3, 3), at(4, 4), at(5, 5), at(6, 6)], [128, 128, 96, 64, 0]);
        assert_eq!(f.pixels.iter().flatten().count(), alpha.iter().filter(|&&a| a > 0).count());
    }

    #[test]
    fn only_items_sets_are_icons() {
        assert!(item_sizes((142, 76), (52, 26)) && item_sizes((69, 77), (36, 40)) && item_sizes((218, 34), (58, 33)));
        // The dialog box, the item list, the save screen, the port's lamps, the medusas.
        assert!(!item_sizes((385, 107), (16, 16)) && !item_sizes((101, 227), (15, 29)) && !item_sizes((223, 170), (213, 160)));
        assert!(!item_sizes((51, 48), (51, 48)) && !item_sizes((60, 40), (60, 40)));
    }
}
