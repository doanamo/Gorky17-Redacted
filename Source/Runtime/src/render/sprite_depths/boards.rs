//! boards.rs: the depths of the port's boards that break under Ovitz (`deski1`), whole and as they fall
//! (`scenery-animation-depths`).
//!
//! **The original** has no depths for them: the map's picture shows them whole, but its depth picture has them
//! broken already, with the water's depth in their place. The game only cuts the characters by it; the
//! port's mist lay over the boards as over the water, and a post behind them stood out as a bright strip.
//!
//! **Here** (Runtime/Light.md, "Animated scenery"): what the first picture shows and the last doesn't is
//! the boards. Whole, they lie as high as the walkway around them, in the map's depths themselves
//! (`mend`), as the sprite isn't drawn until they break. As they fall, a picture's depths (`Boards::at_picture`) are the
//! map's own again where they are gone, and a piece below the walkway's edge is as deep as something hanging from it. The depth
//! eases from the pieces to what is around them: the pictures fade into each other, and with hard edges the next one's pieces
//! would stand in the mist as dark shapes before they are seen.

use std::sync::{Arc, Mutex};

use bridge::sprites::SpriteSet;

use super::{closed, different, mostly};
use crate::platform::mac::cursor::{Frame, guest_frame};

/// The map and the object.
const MAP: &str = "01_port";
const NAME: &[u8] = b"deski1";
/// How much deeper the map's depths are a pixel farther down something upright: its posts'.
const FALL: f32 = 55.0;
/// How far around the boards their level is looked for (pixels).
const AROUND: i32 = 3;
/// Boards that look like the wood behind them leave holes up to this wide between the others, and what is dark between
/// them up to that (pixels).
const HOLE: usize = 24;
const CRACK: usize = 8;
/// How much more red than blue the boards' wood is, unlike concrete and water (8-bit channels): the boards' shadow on the
/// concrete goes and moves with them.
const WOOD: i32 = 12;
/// How far around the pieces the depth eases (pixels).
const EASE: i32 = 4;
/// The share of the pixels around that are pieces from which the depth eases towards theirs, and from which it is theirs.
const SOME: f32 = 0.15;
const HALF: f32 = 0.5;
/// How far a piece has fallen at least, with each picture (pixels): as fast as Ovitz, whom it would hide else.
const SINK: u32 = 8;

/// The boards' sprite and where on the map it lies.
struct Found {
    set: SpriteSet,
    at: [i32; 2],
    boards: Boards,
}

struct Boards {
    size: (usize, usize),
    /// The map's own depths under the sprite.
    game: Vec<u16>,
    /// Those with the boards whole.
    whole: Vec<u16>,
    /// The first picture and where it shows them; the last, without them.
    first: Arc<Frame>,
    there: Vec<bool>,
    gone: Arc<Frame>,
    /// The depth of the walkway, and the row where the boards end in each column.
    level: u16,
    ends: Vec<i32>,
}

static FOUND: Mutex<Option<Arc<Found>>> = Mutex::new(None);

fn known() -> Option<Arc<Found>> {
    FOUND.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// A location was loaded: its sprites and map are others.
pub fn background_loaded() {
    *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The boards, if the location loaded now has them and their object is made. `game`: the map's own depths in a rectangle.
fn find(game: impl FnOnce([i32; 4]) -> Vec<u16>) -> Option<Arc<Found>> {
    if !crate::state().scenery_animation_depths || !crate::render::scenery_pictures::map_name().eq_ignore_ascii_case(MAP) {
        return None;
    }
    if let Some(found) = known() {
        return Some(found);
    }
    let object = bridge::world::objects(4096).find(|o| o.has_class() && o.is_named(NAME))?;
    let sprite = object.as_background_sprite()?;
    let (set, at) = (sprite.sprites().get()?, [sprite.x().get()?.get(), sprite.y().get()?.get()]);
    let (first, last) = (guest_frame(set, 0)?, guest_frame(set, set.frame_count().get().checked_sub(1)?)?);
    // Broken before the location was loaded: the map's own depths are right.
    let broken = object.enabled().get() != 0 && sprite.hidden().get() == 0 && sprite.frame().get()?.get() + 1 == set.frame_count().get();
    let depths = game([at[0], at[1], at[0] + first.width as i32, at[1] + first.height as i32]);
    let mut boards = Boards::new(first, last, depths)?;
    if broken {
        boards.whole.clone_from(&boards.game);
    }
    if crate::state().log_shadow {
        let raised = boards.game.iter().zip(&boards.whole).filter(|(a, b)| a != b).count();
        eprintln!("gorky17: sprite depths: the boards at {at:?}{} lie at depth {}, {raised} pixels of the map raised to it", if broken { " (broken)" } else { "" }, boards.level);
    }
    let found = Arc::new(Found { set, at, boards });
    *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some(found.clone());
    Some(found)
}

/// The map's depths `depths` in the rectangle `rect` (left, top, right, bottom, the ends exclusive) with the boards whole.
/// `game`: the map's own in any rectangle.
pub fn mend(depths: &mut [u16], rect: [i32; 4], game: impl FnOnce([i32; 4]) -> Vec<u16>) {
    let Some(found) = find(game) else { return };
    let ([left, top, right, bottom], b) = (rect, &found.boards);
    for (i, z) in b.whole.iter().enumerate() {
        let (x, y) = (found.at[0] + (i % b.size.0) as i32, found.at[1] + (i / b.size.0) as i32);
        if (left..right).contains(&x) && (top..bottom).contains(&y) {
            depths[((y - top) * (right - left) + x - left) as usize] = *z;
        }
    }
}

/// Whether the sprite `set` at map point `at` is the boards.
pub fn are(set: SpriteSet, at: [i32; 2]) -> bool {
    known().is_some_and(|f| f.set == set && f.at == at)
}

/// The depths of the boards' picture `index`, where they aren't the map's with the boards whole.
pub fn depths(index: u32) -> Option<Frame> {
    let found = known()?;
    let shown = guest_frame(found.set, index).filter(|f| (f.width, f.height) == found.boards.size)?;
    Some(found.boards.at_picture(&shown, index))
}

impl Boards {
    /// `game`: the map's own depths under them.
    fn new(first: Arc<Frame>, gone: Arc<Frame>, game: Vec<u16>) -> Option<Boards> {
        let (w, h) = (first.width, first.height);
        if (gone.width, gone.height) != (w, h) || game.len() != w * h {
            return None;
        }
        let mut there = closed(&voted(w, h, |i| board(first.pixels[i], gone.pixels[i])), w as i32, h as i32);
        let level = level(&there, &game, w as i32, h as i32)?;
        fill(&mut there, &first, &game, level);
        let whole = game.iter().zip(&there).map(|(&z, &there)| if there { z.min(level) } else { z }).collect();
        let end = |x: usize| (0..h).rev().find(|y| there[y * w + x]).map(|y| y as i32);
        // Beside the boards: as the nearest column with some.
        let ends = (0..w).map(|x| (0..w).filter_map(|c| Some((c.abs_diff(x), end(c)?))).min().map_or(0, |(_, y)| y)).collect();
        Some(Boards { size: (w, h), game, whole, first, there, gone, level, ends })
    }

    /// The depths with `picture`, the sprite's `index`th, where they aren't those with the boards whole.
    fn at_picture(&self, picture: &Frame, index: u32) -> Frame {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let still = voted(self.size.0, self.size.1, |i| self.there[i] && !different(picture.pixels[i], self.first.pixels[i]));
        let moving = voted(self.size.0, self.size.1, |i| board(picture.pixels[i], self.gone.pixels[i]));
        // Each piece's depth: hanging from the walkway's edge or fallen since the first picture, whichever is lower.
        let pieces: Vec<Option<f32>> = (0..self.game.len())
            .map(|i| {
                let below = (i as i32 / w - self.ends[i % w as usize]).max(0);
                let fallen = if still[i] { below } else { below.max((SINK * index) as i32) };
                (still[i] || moving[i]).then_some(self.level as f32 + FALL * fallen as f32)
            })
            .collect();
        let depths: Vec<u16> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| {
                let i = (y * w + x) as usize;
                let (mut sum, mut some, mut all) = (0.0, 0.0, 0.0);
                for v in (y - EASE).max(0)..=(y + EASE).min(h - 1) {
                    for u in (x - EASE).max(0)..=(x + EASE).min(w - 1) {
                        all += 1.0;
                        if let Some(z) = pieces[(v * w + u) as usize] {
                            (sum, some) = (sum + z, some + 1.0);
                        }
                    }
                }
                let game = self.game[i] as f32;
                let ease = ((some / all - SOME) / (HALF - SOME)).clamp(0.0, 1.0);
                if ease > 0.0 { (game + (game.min(sum / some) - game) * ease) as u16 } else { self.game[i] }
            })
            .collect();
        let pixels = depths.iter().zip(&self.whole).map(|(z, whole)| (z != whole).then_some(*z)).collect();
        Frame { width: self.size.0, height: self.size.1, pixels }
    }
}

/// Whether the pixel `p` shows wood.
fn wood(p: Option<u16>) -> bool {
    p.is_some_and(|p| (p >> 11 & 31) as i32 * 8 - (p & 31) as i32 * 8 >= WOOD)
}

/// Whether the pixel `p` shows a board, where the picture without them has `gone`.
fn board(p: Option<u16>, gone: Option<u16>) -> bool {
    wood(p) && different(p, gone)
}

/// `is` for each pixel of a sprite, without specks and pinholes.
fn voted(w: usize, h: usize, is: impl Fn(usize) -> bool) -> Vec<bool> {
    let votes: Vec<Option<bool>> = (0..w * h).map(|i| Some(is(i))).collect();
    (0..w * h).map(|i| mostly(&votes, (i % w) as i32, (i / w) as i32, w as i32, h as i32)).collect()
}

/// Fills the holes in the boards `there` of the picture `first`: short rows deeper than `level` between them, or between them
/// and something nearer.
fn fill(there: &mut [bool], first: &Frame, game: &[u16], level: u16) {
    let w = first.width;
    for ((there, game), picture) in there.chunks_exact_mut(w).zip(game.chunks_exact(w)).zip(first.pixels.chunks_exact(w)) {
        let deep: Vec<bool> = there.iter().zip(game).map(|(t, z)| !t && *z > level).collect();
        let mut x = 0;
        while x < w {
            let to = (x..w).find(|&u| !deep[u]).unwrap_or(w);
            let brown = || 2 * picture[x..to].iter().filter(|p| wood(**p)).count() >= to - x;
            let hole = (1..=CRACK).contains(&(to - x)) || (1..=HOLE).contains(&(to - x)) && brown();
            if hole && x > 0 && to < w && (there[x - 1] || there[to]) {
                there[x..to].fill(true);
            }
            x = to + 1;
        }
    }
}

/// The commonest depth beside the boards that is nearer than what the map has in their place: the walkway's.
fn level(there: &[bool], game: &[u16], w: i32, h: i32) -> Option<u16> {
    let mut under: Vec<u16> = game.iter().zip(there).filter(|(_, t)| **t).map(|(z, _)| *z).collect();
    under.sort_unstable();
    let deep = *under.get(under.len() / 2)?;
    let mut counts = std::collections::BTreeMap::new();
    for (i, _) in there.iter().enumerate().filter(|(_, t)| **t) {
        let (x, y) = (i as i32 % w, i as i32 / w);
        for (u, v) in [(x - AROUND, y), (x + AROUND, y), (x, y - AROUND), (x, y + AROUND)] {
            if !(0..w).contains(&u) || !(0..h).contains(&v) {
                continue;
            }
            let beside = (v * w + u) as usize;
            if !there[beside] && game[beside] < deep {
                *counts.entry(game[beside]).or_insert(0) += 1;
            }
        }
    }
    counts.into_iter().max_by_key(|&(_, n)| n).map(|(z, _)| z)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 40;
    const H: usize = 60;
    const WALKWAY: u16 = 52000;
    const WATER: u16 = 62000;
    const BOARD: u16 = 0xa3c6;

    fn frame(f: impl Fn(usize, usize) -> bool) -> Frame {
        Frame { width: W, height: H, pixels: (0..W * H).map(|i| Some(if f(i % W, i / W) { BOARD } else { 0 })).collect() }
    }

    fn whole() -> Frame {
        frame(|x, y| (10..30).contains(&x) && (10..20).contains(&y))
    }

    /// Boards in the columns 10 to 29 of a walkway in the rows 10 to 19, over water.
    fn boards() -> Boards {
        let game = (0..W * H).map(|i| if (10..20).contains(&(i / W)) && !(10..30).contains(&(i % W)) { WALKWAY } else { WATER }).collect();
        Boards::new(Arc::new(whole()), Arc::new(frame(|_, _| false)), game).unwrap()
    }

    #[test]
    fn whole_boards_lie_as_high_as_the_walkway() {
        let b = boards();
        assert_eq!(b.level, WALKWAY);
        assert!((0..W).all(|x| b.whole[15 * W + x] == WALKWAY && b.whole[40 * W + x] == WATER));
        // As they start to break they still do.
        assert_eq!(b.at_picture(&whole(), 1).pixels[15 * W + 20], None);
    }

    #[test]
    fn boards_like_the_wood_behind_them_leave_no_holes() {
        let behind = frame(|x, y| (15..21).contains(&x) && (10..20).contains(&y));
        let game = (0..W * H).map(|i| if i / W < 10 { WALKWAY } else { WATER }).collect();
        let b = Boards::new(Arc::new(whole()), Arc::new(behind), game).unwrap();
        assert!((10..30).all(|x| b.whole[15 * W + x] == WALKWAY));
        assert_eq!(b.whole[15 * W + 5], WATER);
    }

    #[test]
    fn a_shadow_that_goes_with_the_boards_is_none_of_them() {
        // Grey concrete under them, dark in their shadow.
        let picture = |grey: fn(usize) -> u16, boards: bool| {
            let whole = whole();
            Frame { width: W, height: H, pixels: (0..W * H).map(|i| if boards && whole.pixels[i] == Some(BOARD) { Some(BOARD) } else { Some(grey(i / W)) }).collect() }
        };
        let first = picture(|y| if (20..30).contains(&y) { 0x4208 } else { 0x8410 }, true);
        let game = (0..W * H).map(|i| if i / W < 10 { WALKWAY } else { WATER }).collect();
        let b = Boards::new(Arc::new(first), Arc::new(picture(|_| 0x8410, false)), game).unwrap();
        assert_eq!((b.whole[15 * W + 20], b.whole[25 * W + 20]), (WALKWAY, WATER));
    }

    #[test]
    fn falling_pieces_are_deeper_the_lower_they_are() {
        let b = boards();
        let falling = b.at_picture(&frame(|x, y| (10..30).contains(&x) && (30..40).contains(&y)), 1);
        // The gap they left is the map's again.
        assert_eq!(falling.pixels[15 * W + 20], Some(WATER));
        let (upper, lower) = (falling.pixels[31 * W + 20].unwrap(), falling.pixels[38 * W + 20].unwrap());
        assert!(WALKWAY < upper && upper < lower && lower <= WATER, "{upper} {lower}");
        // It eases into what is around them.
        let beside = falling.pixels[35 * W + 32].unwrap();
        assert!(falling.pixels[35 * W + 20].unwrap() < beside && beside < WATER, "{beside}");
    }
}
