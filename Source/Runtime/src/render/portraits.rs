//! The character portraits drawn again at the window's resolution, upscaled by MetalFX (Direct3D
//! on Metal; `--no-upscale-portraits` for the game's own). The game draws a portrait as a sprite
//! frame (`draw_sprite_frame`) into the 640 picture: the dialogue's speaker, the battle panel's
//! heroes, the inventory, the popups, the battle summary, an enemy's card. The window could only
//! magnify its pixels.
//!
//! **Which sprites:** the portrait sets in `icons\` (`is_portrait`): a hero's four frames
//! (86×90 for dialogues, 51×70, 39×47 normal and greyed) or a speaker's or monster's one (86×90
//! or 92×85). The items' pictures there have two frames.
//!
//! **Recording:** the hook draws the frame and notes it (`Drawn`): where it went, the frame
//! decoded, and each pixel of its cell within the clip as it was before and after.
//!
//! **Out of the picture:** at the Unlock of the twin it went into (or at the end of the scaled
//! panel's drawing, `panel_end`), each pixel of the cell still showing what the portrait left
//! there is the window's to draw (`Picture::shown`); the portrait's own pixels among them get
//! back what was under them, so neither the twin nor the interface layer has the pixel
//! portrait. Pixels something drew over since (the bars over a hero who has acted, a tooltip)
//! stay as the game drew them, and the window leaves them out. Portraits are taken out last
//! drawn first, so one drawn over another gives back the other's pixels. A twin keeps its
//! portraits (`fonts::Shown`) as it keeps its letters; a later Lock that writes into a kept
//! portrait's cell takes those pixels from it, and one with none of its own pixels left goes.
//!
//! **Drawn again:** the window draws each portrait over the interface, under the letters
//! (display.rs, `draw_pictures`): the frame upscaled by MetalFX once for each size drawn,
//! straight to the whole window pixels it covers, and drawn onto them one to one (its colours
//! spread into the transparent pixels first, so the edges take no dark fringe), its shape
//! upscaled as well into its alpha, where the cell's shown pixels lie.

use bridge::Flow;
use bridge::sprites::{Rect, SPRITE_CLIP, SPRITE_TARGET, SpriteSet, draw_sprite_frame};
use std::sync::{Arc, Mutex};

use crate::platform::mac::cursor::{Frame, guest_frame};

/// The frames of a portrait set, as (width, height): a hero's, then a speaker's or monster's.
const HERO_FRAMES: [(usize, usize); 4] = [(86, 90), (51, 70), (39, 47), (39, 47)];
const ONE_FRAME: [(usize, usize); 2] = [(86, 90), (92, 85)];

/// On: Direct3D on Metal draws the port's look, not `--no-upscale-portraits`.
fn enabled() -> bool {
    crate::state().upscale_portraits && crate::state().direct3d && !crate::render::original_look::live()
}

/// Whether `set` is a portrait set: its frames have a portrait's sizes.
fn is_portrait(set: SpriteSet) -> bool {
    let size = |i: u32| set.frame(i).map(|(dims, _)| ((dims & 0x7fff) as usize, (dims >> 16) as usize));
    match set.frame_count().get() {
        1 => size(0).is_some_and(|s| ONE_FRAME.contains(&s)),
        4 => (0..4).all(|i| size(i) == Some(HERO_FRAMES[i as usize])),
        _ => false,
    }
}

/// A portrait where the game drew it: its cell's corner in the pixels of the picture it went into,
/// the clip (inclusive), the frame decoded and a key for its pixels, and which of the cell's
/// pixels the window draws.
#[derive(Clone)]
pub struct Picture {
    pub x: i32,
    pub y: i32,
    pub clip: [i32; 4],
    pub frame: Arc<Frame>,
    pub key: u64,
    /// Per pixel of the cell (rows of the frame's width): the window draws it.
    pub shown: Vec<bool>,
}

impl Picture {
    /// Whether the window still draws any of the portrait's own pixels.
    fn any_shown(&self) -> bool {
        self.shown.iter().zip(&self.frame.pixels).any(|(&s, p)| s && p.is_some())
    }
}

/// A portrait the game drew, not yet handed to the renderer.
pub struct Drawn {
    /// The bytes a row of the picture it went into.
    pitch: u32,
    picture: Picture,
    /// Per pixel of the cell: within the clip, what was there before and after the drawing.
    cell: Vec<Option<(u16, u16)>>,
}

/// The portraits drawn since the renderer last took them, and those drawn into the scaled
/// panel's own picture (`panel_begin`).
static DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());
static PANEL_DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

/// At most this many wait for the renderer: portraits drawn into no twin are dropped past it.
const MAX_DRAWN: usize = 64;

/// Part of the hook on `draw_sprite_frame` (f_0041b920): a portrait's frame is drawn by the
/// game and noted.
pub fn draw(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) -> Flow {
    if part.is_some() || !enabled() || !is_portrait(set) {
        return Flow::RunOriginal;
    }
    let Some(f) = guest_frame(set, frame) else { return Flow::RunOriginal };
    let pitch = SPRITE_TARGET.pitch().get();
    let Some((panel, row, column)) = SPRITE_TARGET.start().and_then(|s| crate::render::fonts::in_picture(s, pitch)) else {
        return Flow::RunOriginal;
    };
    let clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get()];
    let (w, h) = (f.width as i32, f.height as i32);
    let read = |px: i32, py: i32| SPRITE_TARGET.pixel(px, py).map(|v| v.get());
    let inside = |dx: i32, dy: i32| (clip[0]..=clip[2]).contains(&(x + dx)) && (clip[1]..=clip[3]).contains(&(y + dy));
    let mut before = Vec::with_capacity((w * h) as usize);
    for dy in 0..h {
        for dx in 0..w {
            before.push(if inside(dx, dy) { read(x + dx, y + dy) } else { None });
        }
    }
    draw_sprite_frame::original(set, x, y, frame, part);
    let cell = before
        .iter()
        .enumerate()
        .map(|(i, &b)| Some((b?, read(x + i as i32 % w, y + i as i32 / w)?)))
        .collect();
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (f.width, f.height, &f.pixels).hash(&mut hasher);
        hasher.finish()
    };
    let picture = Picture {
        x: x + column,
        y: y + row,
        clip: [clip[0] + column, clip[1] + row, clip[2] + column, clip[3] + row],
        shown: vec![false; f.pixels.len()],
        frame: Arc::new(f),
        key,
    };
    let mut all = if panel { PANEL_DRAWN.lock().unwrap() } else { DRAWN.lock().unwrap() };
    if all.len() >= MAX_DRAWN {
        all.clear();
    }
    all.push(Drawn { pitch, picture, cell });
    Flow::Done(())
}

/// Takes the portraits drawn into the locked picture, `pitch`-byte rows of `columns` × `rows`
/// pixels (the clip cut to it).
pub fn take_drawn(pitch: u32, columns: usize, rows: usize) -> Vec<Drawn> {
    let all = std::mem::take(&mut *DRAWN.lock().unwrap());
    all.into_iter()
        .filter(|d| d.pitch == pitch)
        .map(|mut d| {
            let c = &mut d.picture.clip;
            *c = [c[0].max(0), c[1].max(0), c[2].min(columns as i32 - 1), c[3].min(rows as i32 - 1)];
            d
        })
        .collect()
}

/// Takes the portraits drawn into the scaled panel's own picture.
pub fn take_panel_drawn() -> Vec<Drawn> {
    std::mem::take(&mut *PANEL_DRAWN.lock().unwrap())
}

/// Drops the portraits waiting for the renderer (a frame shown without them).
pub fn drop_drawn() {
    DRAWN.lock().unwrap().clear();
}

/// The panel's own picture is about to be drawn: nothing noted for it yet.
pub fn panel_begin() {
    PANEL_DRAWN.lock().unwrap().clear();
}

/// The index of a cell pixel's place in a picture `columns` wide, if inside the clip.
fn index(p: &Picture, i: usize, columns: usize) -> Option<usize> {
    let w = p.frame.width;
    let (px, py) = (p.x + (i % w) as i32, p.y + (i / w) as i32);
    let c = p.clip;
    ((c[0]..=c[2]).contains(&px) && (c[1]..=c[3]).contains(&py) && px >= 0 && py >= 0 && (px as usize) < columns).then(|| py as usize * columns + px as usize)
}

/// Takes the portraits `drawn` out of `picture` (`columns` wide), last drawn first: the cell's
/// pixels that still show what the drawing left are the window's (`shown`), and the
/// portrait's own among them get back what was under them. The portraits with any of their own
/// pixels shown.
pub fn strip(drawn: Vec<Drawn>, picture: &mut [u16], columns: usize) -> Vec<Picture> {
    let mut out = Vec::new();
    for d in drawn.into_iter().rev() {
        let mut p = d.picture;
        for (i, cell) in d.cell.iter().enumerate() {
            let Some((under, after)) = *cell else { continue };
            let Some(at) = index(&p, i, columns).filter(|&at| at < picture.len()) else { continue };
            if picture[at] == after {
                p.shown[i] = true;
                if p.frame.pixels[i].is_some() {
                    picture[at] = under;
                }
            }
        }
        if p.any_shown() {
            out.push(p);
        }
    }
    out.reverse();
    out
}

/// An Unlock of a twin that keeps `kept` (`before`: guest memory at the Lock, `after`: now,
/// `columns` wide; `after` not yet stripped of `drawn`): the pixels written since go from the
/// kept portraits, a kept one with none of its own pixels left goes, then the portraits drawn
/// since are taken out of `after` and kept, each replacing one of the same picture in the same
/// place.
pub fn unlock(kept: &mut Vec<Picture>, drawn: Vec<Drawn>, before: &[u16], after: &mut [u16], columns: usize) {
    if before.len() != after.len() {
        kept.clear();
    }
    for p in kept.iter_mut() {
        for i in 0..p.shown.len() {
            if p.shown[i] && index(p, i, columns).is_some_and(|at| before.get(at) != after.get(at)) {
                p.shown[i] = false;
            }
        }
    }
    kept.retain(Picture::any_shown);
    for p in strip(drawn, after, columns) {
        kept.retain(|k| (k.x, k.y, k.key) != (p.x, p.y, p.key));
        kept.push(p);
    }
}

/// A frame's pixels as the upscaler takes them (BGRA 8, `width` × `height`): the colours, the
/// transparent pixels given the mean of their drawn neighbours (spread a few pixels out, black
/// beyond), and the shape (white where drawn, black elsewhere).
pub fn upscaler_input(frame: &Frame) -> (Vec<u8>, Vec<u8>) {
    let (w, h) = (frame.width, frame.height);
    let rgb = |c: u16| [((c >> 11) & 31) as f32 * 255.0 / 31.0, ((c >> 5) & 63) as f32 * 255.0 / 63.0, (c & 31) as f32 * 255.0 / 31.0];
    let mut colours: Vec<Option<[f32; 3]>> = frame.pixels.iter().map(|p| p.map(rgb)).collect();
    for _ in 0..4 {
        let last = colours.clone();
        for y in 0..h {
            for x in 0..w {
                if last[y * w + x].is_some() {
                    continue;
                }
                let (mut sum, mut n) = ([0.0f32; 3], 0.0);
                for (dx, dy) in [(-1i32, -1i32), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    if let Some(c) = last[ny as usize * w + nx as usize] {
                        (0..3).for_each(|k| sum[k] += c[k]);
                        n += 1.0;
                    }
                }
                if n > 0.0 {
                    colours[y * w + x] = Some(sum.map(|s| s / n));
                }
            }
        }
    }
    let mut colour = Vec::with_capacity(w * h * 4);
    let mut shape = Vec::with_capacity(w * h * 4);
    for (c, p) in colours.iter().zip(&frame.pixels) {
        let [r, g, b] = c.unwrap_or([0.0; 3]);
        colour.extend_from_slice(&[b.round() as u8, g.round() as u8, r.round() as u8, 255]);
        let a = if p.is_some() { 255 } else { 0 };
        shape.extend_from_slice(&[a, a, a, 255]);
    }
    (colour, shape)
}

/// The rectangles of a portrait's cell the window draws (in cell pixels, x0, y0, x1, y1
/// exclusive): rows of shown pixels, a row's runs merged with the same runs of the row above.
pub fn shown_rects(p: &Picture) -> Vec<[usize; 4]> {
    let w = p.frame.width;
    let mut rects: Vec<[usize; 4]> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for (y, row) in p.shown.chunks(w).enumerate() {
        let mut runs = Vec::new();
        let mut x = 0;
        while x < w {
            if row[x] {
                let start = x;
                while x < w && row[x] {
                    x += 1;
                }
                runs.push((start, x));
            } else {
                x += 1;
            }
        }
        let mut next_open = Vec::new();
        for (x0, x1) in runs {
            match open.iter().find(|&&r| rects[r][0] == x0 && rects[r][2] == x1 && rects[r][3] == y) {
                Some(&r) => {
                    rects[r][3] = y + 1;
                    next_open.push(r);
                }
                None => {
                    rects.push([x0, y, x1, y + 1]);
                    next_open.push(rects.len() - 1);
                }
            }
        }
        open = next_open;
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: usize, height: usize, pixels: Vec<Option<u16>>) -> Picture {
        let frame = Arc::new(Frame { width, height, pixels });
        Picture { x: 1, y: 1, clip: [0, 0, 9, 9], shown: vec![false; width * height], frame, key: 7 }
    }

    /// A 2×2 portrait at 1, 1 of a 4×4 picture of 9s, its top right pixel transparent.
    fn drawn() -> (Drawn, Vec<u16>) {
        let p = picture(2, 2, vec![Some(5), None, Some(5), Some(5)]);
        let cell = vec![Some((9, 5)), Some((9, 9)), Some((9, 5)), Some((9, 5))];
        let mut screen = vec![9u16; 16];
        for at in [5, 9, 10] {
            screen[at] = 5;
        }
        (Drawn { pitch: 8, picture: p, cell }, screen)
    }

    #[test]
    fn a_portrait_is_taken_out_where_nothing_covers_it() {
        let (d, mut screen) = drawn();
        // Something drew over its bottom right pixel.
        screen[10] = 3;
        let kept = strip(vec![d], &mut screen, 4);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].shown, vec![true, true, true, false]);
        assert_eq!(&screen[4..12], &[9, 9, 9, 9, 9, 9, 3, 9]);
    }

    #[test]
    fn a_portrait_written_over_later_loses_those_pixels() {
        let (d, mut screen) = drawn();
        let mut kept = Vec::new();
        let before = screen.clone();
        unlock(&mut kept, vec![d], &before, &mut screen, 4);
        let before = screen.clone();
        screen[5] = 1;
        unlock(&mut kept, Vec::new(), &before, &mut screen, 4);
        assert_eq!(kept[0].shown, vec![false, true, true, true]);
        screen[9] = 1;
        screen[10] = 1;
        let before = screen.clone();
        let mut after = before.clone();
        after[9] = 2;
        after[10] = 2;
        unlock(&mut kept, Vec::new(), &before, &mut after, 4);
        assert!(kept.is_empty());
    }

    #[test]
    fn shown_pixels_make_few_rectangles() {
        let mut p = picture(3, 3, vec![Some(1); 9]);
        p.shown = vec![true, true, true, true, true, true, true, false, true];
        assert_eq!(shown_rects(&p), vec![[0, 0, 3, 2], [0, 2, 1, 3], [2, 2, 3, 3]]);
    }

    #[test]
    fn transparent_pixels_take_their_neighbours_colour() {
        let frame = Frame { width: 2, height: 1, pixels: vec![Some(0xf800), None] };
        let (colour, shape) = upscaler_input(&frame);
        assert_eq!(&colour[4..8], &[0, 0, 255, 255]);
        assert_eq!(&shape, &[255, 255, 255, 255, 0, 0, 0, 255]);
    }
}
