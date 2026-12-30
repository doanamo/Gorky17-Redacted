//! The status icons drawn anew (Direct3D on Metal; `--no-detailed-status-icons` for the game's own): the damage types a
//! unit is immune to and its armour class, on the units' cards in battle (unit_cards.rs), and the armour classes in a
//! weapon's tooltip (item_tooltip.rs). They are frames 2 to 11 of fighterinfo.spr, 16 pixels a side, too few for an upscaler to
//! find a shape in. The window draws every sprite again at its own resolution (pictures.rs, portraits.rs); for these it takes
//! our drawing of the same motif in the same colours and place (drawing.rs, with paint.rs).
//!
//! The drawings are made once, on a thread of their own from the launch on (`start`).

mod drawing;

use bridge::sprites::SpriteSet;
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use crate::platform::mac::cursor::Frame;
use crate::render::paint::SCALE;
use crate::render::pictures::{Detail, Look, Ready};

/// The icons among the set's frames: seven immunities in the bestiary's order, then the armour classes light, medium and heavy.
/// The frames before them are the health bar's.
const ICONS: Range<usize> = 2..2 + drawing::COUNT;
/// The health bar's frame, by which the set is told with the icons' size.
const BAR: (usize, usize) = (63, 4);

/// The drawings, and their side.
static DRAWN: LazyLock<Vec<Ready>> = LazyLock::new(|| (0..drawing::COUNT).map(drawing::draw).collect());
const DRAWN_SIDE: usize = drawing::SIDE * SCALE;

/// On: Direct3D on Metal draws the port's look, not `--no-detailed-status-icons`.
fn enabled() -> bool {
    let s = crate::state();
    s.detailed_status_icons && s.direct3d && !crate::render::original_look::live()
}

/// At the launch: the drawings are made while the menu loads, so that the first card shown doesn't wait for them.
pub fn start() {
    if enabled() {
        let made = std::thread::Builder::new().name("status icons".into()).spawn(|| {
            LazyLock::force(&DRAWN);
        });
        // Without the thread the first card makes them.
        drop(made);
    }
}

/// The icons among a set's frames of these `sizes`: none unless it is fighterinfo.spr.
fn icons(count: usize, size: impl Fn(usize) -> Option<(usize, usize)>) -> Range<usize> {
    let is_it = count == ICONS.end && size(0) == Some(BAR) && ICONS.into_iter().all(|i| size(i) == Some((drawing::SIDE, drawing::SIDE)));
    if is_it { ICONS } else { 0..0 }
}

/// The status icons among a sprite set's `frames`.
pub fn frames_of(frames: &[Arc<Frame>]) -> Range<usize> {
    icons(frames.len(), |i| frames.get(i).map(|f| (f.width, f.height)))
}

/// `set`'s `frame` (decoded `f`) as a status icon's look, made once. None for any other sprite.
pub fn look(set: SpriteSet, frame: u32, f: &Arc<Frame>) -> Option<Arc<Look>> {
    if !enabled() || (f.width, f.height) != (drawing::SIDE, drawing::SIDE) {
        return None;
    }
    let size = |i: usize| set.frame(i as u32).map(|(dims, _)| ((dims & 0x7fff) as usize, (dims >> 16) as usize));
    if !icons(set.frame_count().get() as usize, size).contains(&(frame as usize)) {
        return None;
    }
    Some(crate::render::pictures::look(f, || Look::new(f.clone(), false, None, Some(Detail::drawn(DRAWN[frame as usize - ICONS.start].clone(), (DRAWN_SIDE, DRAWN_SIDE))))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_fighters_info_has_status_icons() {
        let frame = |(width, height): (usize, usize)| Arc::new(Frame { width, height, pixels: vec![None; width * height] });
        let set = |bar, icon, icons: usize| [bar, (61, 4)].into_iter().chain(vec![icon; icons]).map(frame).collect::<Vec<_>>();
        assert_eq!(frames_of(&set(BAR, (16, 16), 10)), 2..12);
        for other in [set((62, 4), (16, 16), 10), set(BAR, (17, 17), 10), set(BAR, (16, 16), 9), Vec::new()] {
            assert!(frames_of(&other).is_empty());
        }
    }

    #[test]
    fn every_icon_is_drawn_within_its_place() {
        for icon in 0..drawing::COUNT {
            let (colour, shape) = drawing::draw(icon);
            let side = DRAWN_SIDE;
            assert_eq!((colour.len(), shape.len()), (side * side * 4, side * side * 4));
            let drawn = shape.as_chunks::<4>().0.iter().filter(|s| s[0] > 128).count() as f32 / (side * side) as f32;
            assert!((0.1..0.9).contains(&drawn), "icon {icon} covers {drawn}");
        }
    }
}
