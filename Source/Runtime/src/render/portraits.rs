//! The character portraits drawn again at the window's resolution, upscaled by MetalFX (Direct3D
//! on Metal; `--no-upscale-portraits` for the game's own). The game draws a portrait as a sprite
//! frame (`draw_sprite_frame`) into the 640 picture: the dialogue's speaker, the battle panel's
//! heroes, the inventory, the popups, the battle summary, an enemy's card. The window could only
//! magnify its pixels. In a picture left unread (the location's interface pass, the scaled
//! panel: pictures.rs) a portrait is noted whole with its look (`look`), as every sprite there;
//! this module takes the portraits drawn into any other picture back out of it.
//!
//! **Which sprites:** the portrait sets in `icons\` (`is_portrait`): a hero's four frames
//! (86×90 for dialogues, 51×70, 39×47 normal and greyed) or a speaker's or monster's one (86×90
//! or 92×85). The items' pictures there have two frames.
//!
//! **Items' icons** (item_icons.rs) and their shadows (`draw_shadow`) take the same way, and the
//! interface's other whole sprites where the neural upscaler makes them finer (`draw_interface`).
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
//! **Recording:** the hook draws the frame and notes it (`Drawn`): where it went, the frame
//! decoded, and each pixel of its cell within the clip as it was before and after.
//!
//! **Out of the picture:** at the Unlock of the twin it went into (or at the end of the scaled
//! panel's drawing, `panel_end`), each pixel of the cell still showing what the portrait left
//! there is the window's to draw (`Picture::shown`); the portrait's own pixels among them get
//! back what was under them, so neither the twin nor the interface layer has the pixel
//! portrait. A picture that hides all under it (`Portrait::hides_all`: the inventory's background)
//! stays instead: what was under it is the frame before, whose tooltip and location would show
//! beside whatever is drawn over it. Pixels something drew over since (the bars over a hero who has acted, a tooltip)
//! stay as the game drew them, and the window leaves them out. Portraits are taken out last
//! drawn first, the letters among them (fonts.rs `strip_all`), so one drawn over another gives
//! back the other's pixels. A twin keeps its
//! portraits (`fonts::Shown`) as it keeps its letters; a later Lock that writes into a kept
//! portrait's cell takes those pixels from it, and one with none of its own pixels left goes, as
//! does one a whole screen's picture is drawn over (`covered`).
//!
//! **Drawn again:** the window draws each portrait over the interface in its place among the
//! letters and pictures (display.rs, `draw_pictures`), as a rectangle of its shown pixels each
//! (`pieces`): the frame upscaled by MetalFX once for each size drawn, straight to the whole
//! window pixels it covers, and drawn onto them one to one (its colours spread into the
//! transparent pixels first, so the edges take no dark fringe), its shape upscaled as well into
//! its alpha (pictures.rs, `upscaler_input`).
//!
//! **The fade:** the large and 51×70 frames (dialogues, the victory summary, the popups) are cut off by their sides and bottom at the shoulders; their
//! alpha fades out over the last tenth or so of the frame's width to each side, so the body melts into
//! what is behind instead of ending in straight edges. The 39×47 heads fill the battle panel's
//! slots and keep theirs.

use bridge::Flow;
use bridge::sprites::{Rect, SPRITE_CLIP, SPRITE_TARGET, SpriteSet, draw_sprite_frame, sprite_shadow_draw};
use std::sync::{Arc, Mutex};

use crate::platform::mac::cursor::{Frame, guest_frame};
use crate::render::pictures::{Cut, Look, Picture, rgb};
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

/// A portrait where the game drew it, its cell's corner in the pixels of the picture it went
/// into: as a picture of the whole frame (`look`, `whole`), and which of the cell's pixels the
/// window draws.
#[derive(Clone)]
pub struct Portrait {
    pub whole: Picture,
    /// Per pixel of the cell (rows of the frame's width): the window draws it.
    pub shown: Vec<bool>,
}

impl Portrait {
    fn frame(&self) -> &Frame {
        &self.whole.look.as_ref().expect("a portrait's look").frame
    }

    /// Whether the window still draws any of the portrait's own pixels.
    fn any_shown(&self) -> bool {
        self.shown.iter().zip(&self.frame().pixels).any(|(&s, p)| s && p.is_some())
    }

    /// Whether the window's picture of it hides all under it, to its edges: a plain look, opaque
    /// everywhere.
    fn hides_all(&self) -> bool {
        let look = self.whole.look.as_ref().expect("a portrait's look");
        !look.fade && look.alpha.is_none() && look.cut.is_none() && look.detail.is_none() && look.frame.pixels.iter().all(Option::is_some)
    }

    /// Whether all it covers lies in `rect` (x0, y0, x1, y1).
    fn inside(&self, rect: [i32; 4]) -> bool {
        self.whole.rect().is_none_or(|r| r[0] >= rect[0] && r[1] >= rect[1] && r[2] <= rect[2] && r[3] <= rect[3])
    }

    /// The window's pictures of it: a rectangle of its shown pixels each (`shown_rects`), the
    /// rectangle its clip.
    pub fn pieces(&self) -> impl Iterator<Item = Picture> + '_ {
        let (x, y) = (self.whole.x, self.whole.y);
        shown_rects(self).into_iter().map(move |[x0, y0, x1, y1]| Picture {
            clip: [x + x0 as i32, y + y0 as i32, x + x1 as i32 - 1, y + y1 as i32 - 1],
            ..self.whole.clone()
        })
    }
}

/// A portrait the game drew, not yet handed to the renderer.
pub struct Drawn {
    /// The bytes a row of the picture it went into.
    pitch: u32,
    picture: Portrait,
    /// Per pixel of the cell: within the clip, what was there before and after the drawing.
    cell: Vec<Option<(u16, u16)>>,
}

impl Drawn {
    /// Its place in the drawing order (`pictures::next_order`).
    pub fn order(&self) -> u64 {
        self.picture.whole.order
    }
}

/// The portraits drawn since the renderer last took them, and those drawn into the scaled
/// panel's own picture (`panel_begin`).
static DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());
static PANEL_DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

/// The rectangle (x0, y0, x1, y1) of a whole screen's picture drawn since the renderer last took
/// the portraits (`covered`).
static COVERED: Mutex<Option<[i32; 4]>> = Mutex::new(None);

/// At most this many wait for the renderer: portraits drawn into no twin are dropped past it.
const MAX_DRAWN: usize = 512;

/// Part of the hook on `draw_sprite_frame` (f_0041b920): a portrait's frame, or an item's icon
/// (item_icons.rs), is drawn by the game and noted.
pub fn draw(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) -> Flow {
    if part.is_some() || crate::render::pictures::own_pictures() {
        return Flow::RunOriginal;
    }
    let Some(f) = guest_frame(set, frame) else { return Flow::RunOriginal };
    let Some(look) = crate::render::pictures::special(set, frame, &f) else { return Flow::RunOriginal };
    note(look, x, y, || draw_sprite_frame::original(set, x, y, frame, part))
}

/// Part of the hook on `draw_sprite_frame` (f_0041b920), before `draw`: in place of a hero's 51×70 frame the larger picture
/// (`larger`) is drawn (`LARGER_FROM`).
pub fn draw_larger(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) -> Flow {
    if frame != MEDIUM_FRAME || part.is_some() || !crate::state().upscale_portraits {
        return Flow::RunOriginal;
    }
    let Some(look) = guest_frame(set, frame).and_then(|f| look(set, frame, &f)) else { return Flow::RunOriginal };
    let (x, y) = (x + LARGER_FROM.0, y + LARGER_FROM.1 - head_top(&look.frame) as i32);
    if crate::render::pictures::note_whole(&look, x, y) {
        return Flow::Done(());
    }
    note(look.clone(), x, y, || crate::render::pictures::draw_made(&look.frame, x, y))
}

/// Part of the hook on `draw_sprite_frame` (f_0041b920), after all else that takes one: on a screen the window otherwise upscales
/// whole (the inventory; the menu, with the saves' window), a sprite the model makes finer (upscale_model/) is noted as a
/// portrait is. Not one that fills the menu: the menu's 3D lies over it.
pub fn draw_interface(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) -> Flow {
    use bridge::program::{CURRENT_SCREEN, SCREEN_LOCATION, SCREEN_MENU};
    let whole = match CURRENT_SCREEN.get() {
        SCREEN_LOCATION => false,
        SCREEN_MENU => set.frame(frame).is_some_and(|(dims, _)| (dims & 0x7fff, dims >> 16) != SCREEN),
        _ => true,
    };
    if part.is_some() || !whole || !crate::render::pictures::interface_enabled() || crate::render::pictures::own_pictures() {
        return Flow::RunOriginal;
    }
    let Some(look) = guest_frame(set, frame).and_then(|f| crate::render::pictures::interface(set, frame, &f)) else { return Flow::RunOriginal };
    note(look, x, y, || draw_sprite_frame::original(set, x, y, frame, part))
}

/// Part of the hook on `sprite_shadow_draw` (f_0041bdb0), after the interface pass's
/// (pictures.rs `shadow`): an item's icon's shadow is drawn by the game and noted as the icon is,
/// so the window draws it from the shape it shows.
pub fn draw_shadow(set: SpriteSet, x: i32, y: i32, frame: u32) -> Flow {
    if !crate::render::item_icons::is_icon(set, frame) || crate::render::pictures::own_pictures() {
        return Flow::RunOriginal;
    }
    let Some(look) = crate::render::pictures::shadow_look(set, frame) else { return Flow::RunOriginal };
    note(look, x, y + crate::render::item_icons::SHADOW_DOWN, || sprite_shadow_draw::original(set, x, y, frame))
}

/// The size of a whole screen's picture (the inventory's).
const SCREEN: (u32, u32) = (640, 480);

/// Part of the hook on `draw_sprite_frame` (f_0041b920), before the sprite is drawn: one that fills
/// the screen (the inventory draws its background first, each time it draws) covers every portrait
/// drawn before it. Told apart by their pixels alone, those of an item's icon moved with the mouse
/// that happen to equal what is there now would stay shown behind it.
pub fn covered(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) {
    let screen = set.frame(frame).is_some_and(|(dims, _)| (dims & 0x7fff, dims >> 16) == SCREEN);
    if !screen || part.is_some() || crate::render::pictures::own_pictures() {
        return;
    }
    let Some((false, row, column)) = SPRITE_TARGET.start().and_then(|s| crate::render::fonts::in_picture(s, SPRITE_TARGET.pitch().get())) else { return };
    if !guest_frame(set, frame).is_some_and(|f| f.pixels.iter().all(Option::is_some)) {
        return;
    }
    let clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get() + 1, SPRITE_CLIP.bottom().get() + 1];
    let rect = [x.max(clip[0]) + column, y.max(clip[1]) + row, (x + SCREEN.0 as i32).min(clip[2]) + column, (y + SCREEN.1 as i32).min(clip[3]) + row];
    DRAWN.lock().unwrap().retain(|d| !d.picture.inside(rect));
    *COVERED.lock().unwrap() = Some(rect);
}

/// Runs `draw`, which draws `look`'s whole frame at `x`, `y` of the sprites' target, and notes it.
/// Left to the game (`draw` not run) in a picture the window doesn't draw over.
fn note(look: Arc<Look>, x: i32, y: i32, draw: impl FnOnce()) -> Flow {
    let f = look.frame.clone();
    let pitch = SPRITE_TARGET.pitch().get();
    let Some((panel, row, column)) = SPRITE_TARGET.start().and_then(|s| crate::render::fonts::in_picture(s, pitch)) else {
        return Flow::RunOriginal;
    };
    let clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get()];
    let (w, h) = (f.width as i32, f.height as i32);
    // The cell's columns and rows within the clip, and what is there now.
    let (left, right) = ((clip[0] - x).clamp(0, w), (clip[2] + 1 - x).clamp(0, w));
    let rows = (clip[1] - y).clamp(0, h)..(clip[3] + 1 - y).clamp(0, h);
    let width = (right - left).max(0) as usize;
    let read = || {
        let mut all = Vec::with_capacity(width * rows.len());
        for dy in rows.clone() {
            if let Some(start) = SPRITE_TARGET.start() {
                start.bytes((y + dy) * pitch as i32 + 2 * (x + left)).with_slice(width, |row| all.extend_from_slice(row));
            }
        }
        all
    };
    let before = read();
    draw();
    let after = read();
    let mut cell = vec![None; f.pixels.len()];
    for (i, both) in before.into_iter().zip(after).enumerate() {
        let (dx, dy) = (left as usize + i % width, rows.start as usize + i / width);
        cell[dy * w as usize + dx] = Some(both);
    }
    let clip = [clip[0] + column, clip[1] + row, clip[2] + column, clip[3] + row];
    let whole = Picture::new(Some(look), [0, 0, w, h], (x + column, y + row), clip, [1.0; 4]);
    let picture = Portrait { whole, shown: vec![false; f.pixels.len()] };
    let mut all = if panel { PANEL_DRAWN.lock().unwrap() } else { DRAWN.lock().unwrap() };
    if all.len() >= MAX_DRAWN {
        all.clear();
    }
    all.push(Drawn { pitch, picture, cell });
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

/// Takes the portraits drawn into the locked picture, `pitch`-byte rows of `columns` × `rows`
/// pixels (the clip cut to it).
pub fn take_drawn(pitch: u32, columns: usize, rows: usize) -> Vec<Drawn> {
    let all = std::mem::take(&mut *DRAWN.lock().unwrap());
    all.into_iter()
        .filter(|d| d.pitch == pitch)
        .map(|mut d| {
            let c = &mut d.picture.whole.clip;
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
    *COVERED.lock().unwrap() = None;
}

/// The panel's own picture is about to be drawn: nothing noted for it yet.
pub fn panel_begin() {
    PANEL_DRAWN.lock().unwrap().clear();
}

/// The index of a cell pixel's place in a picture `columns` wide, if inside the clip.
fn index(p: &Portrait, i: usize, columns: usize) -> Option<usize> {
    let w = p.frame().width;
    let (px, py) = (p.whole.x + (i % w) as i32, p.whole.y + (i / w) as i32);
    let c = p.whole.clip;
    ((c[0]..=c[2]).contains(&px) && (c[1]..=c[3]).contains(&py) && px >= 0 && py >= 0 && (px as usize) < columns).then(|| py as usize * columns + px as usize)
}

/// Takes the portraits `drawn` out of `picture` (`columns` wide), last drawn first: the cell's
/// pixels that still show what the drawing left are the window's (`shown`), and the
/// portrait's own among them get back what was under them, unless it hides that (`hides_all`).
/// The portraits with any of their own pixels shown.
pub fn strip(drawn: Vec<Drawn>, picture: &mut [u16], columns: usize) -> Vec<Portrait> {
    let mut out = Vec::new();
    for d in drawn.into_iter().rev() {
        let mut p = d.picture;
        let stays = p.hides_all();
        for (i, cell) in d.cell.iter().enumerate() {
            let Some((under, after)) = *cell else { continue };
            let Some(at) = index(&p, i, columns).filter(|&at| at < picture.len()) else { continue };
            if picture[at] == after {
                p.shown[i] = true;
                if !stays && p.frame().pixels[i].is_some() {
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
/// `columns` wide, the first `width` the frame's, nothing taken out of it yet): the pixels written
/// since or right of the frame go from the kept portraits, and a kept one with none of its own pixels left, or `covered` since, goes.
pub fn written(kept: &mut Vec<Portrait>, before: &[u16], after: &[u16], columns: usize, width: usize) {
    if before.len() != after.len() {
        kept.clear();
    }
    if let Some(rect) = COVERED.lock().unwrap().take() {
        kept.retain(|p| !p.inside(rect));
    }
    for p in kept.iter_mut() {
        for i in 0..p.shown.len() {
            if p.shown[i] && index(p, i, columns).is_some_and(|at| at % columns >= width || before.get(at) != after.get(at)) {
                p.shown[i] = false;
            }
        }
    }
    kept.retain(Portrait::any_shown);
}

/// Keeps the portraits `new`, each replacing one of the same picture in the same place.
pub fn keep(kept: &mut Vec<Portrait>, new: Vec<Portrait>) {
    let key = |p: &Portrait| (p.whole.x, p.whole.y, p.whole.look.as_ref().map(|l| l.key));
    for p in new {
        kept.retain(|k| key(k) != key(&p));
        kept.push(p);
    }
}

/// The rectangles of a portrait's cell the window draws (in cell pixels, x0, y0, x1, y1
/// exclusive): rows of shown pixels, a row's runs merged with the same runs of the row above.
fn shown_rects(p: &Portrait) -> Vec<[usize; 4]> {
    let w = p.frame().width;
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
pub mod tests {
    use super::*;

    fn picture(width: usize, height: usize, pixels: Vec<Option<u16>>) -> Portrait {
        let look = Some(Arc::new(Look::new(Arc::new(Frame { width, height, pixels }), false, None, None)));
        let whole = Picture { look, part: [0, 0, width as i32, height as i32], x: 1, y: 1, clip: [0, 0, 9, 9], tint: [1.0; 4], order: 0 };
        Portrait { whole, shown: vec![false; width * height] }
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

    /// A portrait's one pixel drawn at `at` of a 4 wide picture, `after` over `under`; its frame has a transparent one beside it.
    pub fn a_drawn_pixel([x, y]: [i32; 2], under: u16, after: u16) -> Drawn {
        let mut p = picture(2, 1, vec![Some(after), None]);
        (p.whole.x, p.whole.y) = (x, y);
        Drawn { pitch: 8, picture: p, cell: vec![Some((under, after)), None] }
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

    /// The inventory's background, opaque everywhere: not what the frame before left under it.
    #[test]
    fn a_picture_that_hides_all_under_it_stays() {
        let d = Drawn { pitch: 8, picture: picture(2, 2, vec![Some(5); 4]), cell: vec![Some((9, 5)); 4] };
        let mut screen = vec![9u16; 16];
        for at in [5, 6, 9] {
            screen[at] = 5;
        }
        screen[10] = 3;
        let kept = strip(vec![d], &mut screen, 4);
        assert_eq!(kept[0].shown, vec![true, true, true, false]);
        assert_eq!(&screen[4..12], &[9, 5, 5, 9, 9, 5, 3, 9]);
    }

    #[test]
    fn a_portrait_written_over_later_loses_those_pixels() {
        let (d, mut screen) = drawn();
        let mut kept = Vec::new();
        let before = screen.clone();
        written(&mut kept, &before, &screen, 4, 4);
        keep(&mut kept, strip(vec![d], &mut screen, 4));
        let before = screen.clone();
        screen[5] = 1;
        written(&mut kept, &before, &screen, 4, 4);
        assert_eq!(kept[0].shown, vec![false, true, true, true]);
        screen[9] = 1;
        screen[10] = 1;
        let before = screen.clone();
        let mut after = before.clone();
        after[9] = 2;
        after[10] = 2;
        written(&mut kept, &before, &after, 4, 4);
        assert!(kept.is_empty());
    }

    #[test]
    fn shown_pixels_make_few_rectangles() {
        let mut p = picture(3, 3, vec![Some(1); 9]);
        p.shown = vec![true, true, true, true, true, true, true, false, true];
        assert_eq!(shown_rects(&p), vec![[0, 0, 3, 2], [0, 2, 1, 3], [2, 2, 3, 3]]);
    }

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
