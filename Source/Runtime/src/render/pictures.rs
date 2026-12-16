//! The interface drawn again on the GPU (Direct3D on Metal, `upscale-interface`;
//! `--no-gpu-interface` for the interface painted and upscaled whole): what the game draws into
//! the location's interface pass (the overlay over the 3D picture, renderer.rs `interface_blind`)
//! or into a wide frame's scaled panel (fonts.rs `panel_unread`) is noted, not written, and
//! neither picture is read. The window draws the notes over the frame in the game's order, each
//! frame upscaled by MetalFX once for each size drawn, where the game could only magnify its
//! pixels every frame again.
//!
//! **What is noted** (each a `Picture`: a part of a frame, where its corner lies, its clip, a
//! tint and its place in the drawing order):
//! - every sprite (`draw_interface`; a portrait with its look, portraits.rs), drawn with a part
//!   rectangle (x, y, width and height within the frame: a digit of the segment digits' sheet, a
//!   bar partly filled) as that part, its corner where the game puts the frame's;
//! - a sprite's soft shadow (`shadow`): black, with the darkening as alpha;
//! - a fill (`fill_rect`, `fill`): a rectangle of one colour, no frame;
//! - the port's own pictures (`draw_own`: the unit cards' bars, the item list's background, the
//!   heal button's face) and the letters of a font without a replacement (fonts.rs);
//! - the letters of fonts with one (fonts.rs), in the same order.
//!
//! **Looks** (`Look`): a frame with how its shape is made (a portrait's fade and finer frame, a
//! shadow's alpha), made once per decoded frame and keyed by its pixels; the window upscales a
//! look once for each size it is drawn at, whatever part of it is drawn.
//!
//! **The base** (`with_base`): the panel's own art (whole frames of its sprite set: the
//! background, its buttons and frames, the weapon) is put together into one picture, upscaled
//! as a whole, and made again only when what it holds changes (the layout, a button's state, the
//! weapon in hand); what changes more often (portraits, bars, digits, letters, tooltips, the
//! cursor) is drawn over it.

use bridge::sprites::{Rect, SPRITE_CLIP, SPRITE_TARGET, SpriteSet, sprite_shadow_draw};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use crate::platform::mac::cursor::{Frame, guest_frame};

/// On: the upscaled interface, Direct3D on Metal drawing the port's look, not `--no-gpu-interface`.
pub(crate) fn interface_enabled() -> bool {
    let s = crate::state();
    s.upscale_interface && s.gpu_interface && s.direct3d && !crate::render::original_look::live()
}

/// Whether the picture drawn into now, the scaled panel's own (`panel`) or the location's
/// interface pass, is left unread: what is drawn into it is only noted.
pub fn unread(panel: bool) -> bool {
    if panel { crate::render::fonts::panel_unread() } else { crate::state().ddraw.metal.as_ref().is_some_and(|r| r.interface_blind()) }
}

/// Where drawing into `start`'s picture (`pitch` bytes a row) is noted: whether it is the scaled
/// panel's, and `start`'s row and column in it. None when that picture is read.
fn noted_at(start: bridge::renderer::Pixels, pitch: u32) -> Option<(bool, i32, i32)> {
    crate::render::fonts::in_picture(start, pitch).filter(|&(panel, _, _)| unread(panel))
}

/// Whether runtime code drawing into the sprites' target now hands its pictures to `draw_own`
/// instead of writing them.
pub fn own_pictures() -> bool {
    SPRITE_TARGET.start().is_some_and(|start| noted_at(start, SPRITE_TARGET.pitch().get()).is_some())
}

/// A frame as the window upscales it: its pixels, how its shape is made, and a key for both.
pub struct Look {
    pub frame: Arc<Frame>,
    /// Its pixels, `fade` and `alpha` (`frame_key`): the window's upscales are kept by it.
    pub key: u64,
    /// Its shape fades out at its sides (a large portrait, portraits.rs).
    pub fade: bool,
    /// A soft shadow's alpha per pixel (its pixels black); None: opaque where it has a pixel.
    pub alpha: Option<Vec<u8>>,
    /// A finer picture of the whole frame (a hero's small frame cut from the dialogue frame),
    /// drawn instead where the window gives the frame at least its pixels.
    pub detail: Option<Arc<Frame>>,
    /// A frame of the panel's sprite set drawn whole: art of the base (`with_base`).
    pub art: bool,
}

impl Look {
    pub fn new(frame: Arc<Frame>, fade: bool, alpha: Option<Vec<u8>>, detail: Option<Arc<Frame>>) -> Look {
        let key = frame_key(&frame, fade) ^ alpha.as_ref().map_or(0, |a| a.iter().fold(0u64, |h, &v| (h ^ v as u64).wrapping_mul(0x100_0000_01b3)));
        Look { frame, key, fade, alpha, detail, art: false }
    }
}

/// The looks made so far, by the frame they show (kept alive here, so its address names it).
static LOOKS: LazyLock<Mutex<HashMap<usize, (Arc<Frame>, Arc<Look>)>>> = LazyLock::new(Default::default);

/// At most this many looks are kept; past it they are all made again as they are drawn.
const MAX_LOOKS: usize = 2048;

/// `frame`'s look, made by `make` the first time.
pub fn look(frame: &Arc<Frame>, make: impl FnOnce() -> Look) -> Arc<Look> {
    let mut made = LOOKS.lock().unwrap();
    if let Some((_, l)) = made.get(&(Arc::as_ptr(frame) as usize)) {
        return l.clone();
    }
    if made.len() >= MAX_LOOKS {
        made.clear();
    }
    let l = Arc::new(make());
    made.insert(Arc::as_ptr(frame) as usize, (frame.clone(), l.clone()));
    l
}

/// A frame's plain look: opaque where it has a pixel.
fn plain(frame: &Arc<Frame>) -> Arc<Look> {
    look(frame, || Look::new(frame.clone(), false, None, None))
}

/// Something the game or the port drew, as the window draws it again.
#[derive(Clone)]
pub struct Picture {
    /// What it shows; None: a fill of `tint`'s colour.
    pub look: Option<Arc<Look>>,
    /// The part of the look's frame drawn: x, y, width, height.
    pub part: [i32; 4],
    /// Where the part's corner lies, in the pixels of the picture it was drawn into.
    pub x: i32,
    pub y: i32,
    /// Its clip rectangle there (left, top, right, bottom, inclusive).
    pub clip: [i32; 4],
    /// Its colours times red, green and blue, its alpha times the last.
    pub tint: [f32; 4],
    /// Its place in the game's drawing order (`next_order`).
    pub order: u64,
}

impl Picture {
    /// The next one drawn: `look`'s `part` at `x`, `y` within `clip`, its colours times `tint`.
    pub fn new(look: Option<Arc<Look>>, part: [i32; 4], (x, y): (i32, i32), clip: [i32; 4], tint: [f32; 4]) -> Picture {
        Picture { look, part, x, y, clip, tint, order: next_order() }
    }

    /// The pixels it covers within its clip: x0, y0, x1, y1 (the last two past it); None when
    /// it covers none.
    pub fn rect(&self) -> Option<[i32; 4]> {
        let c = self.clip;
        let r = [self.x.max(c[0]), self.y.max(c[1]), (self.x + self.part[2]).min(c[2] + 1), (self.y + self.part[3]).min(c[3] + 1)];
        (r[0] < r[2] && r[1] < r[3]).then_some(r)
    }
}

/// The next number in the order the game draws letters and pictures in (the window draws them
/// in it).
pub fn next_order() -> u64 {
    static ORDER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    ORDER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A 565 colour as a tint (red, green and blue on 0-1, opaque).
pub fn tint_of(c: u16) -> [f32; 4] {
    [((c >> 11) & 31) as f32 / 31.0, ((c >> 5) & 63) as f32 / 63.0, (c & 31) as f32 / 31.0, 1.0]
}

/// The pictures noted since the renderer last took them (the interface pass), and those of the
/// scaled panel's picture (`panel_begin`).
static NOTED: Mutex<Vec<Picture>> = Mutex::new(Vec::new());
static PANEL_NOTED: Mutex<Vec<Picture>> = Mutex::new(Vec::new());

/// At most this many wait for the renderer: past it (none taken) they are dropped.
const MAX_NOTED: usize = 4096;

/// Notes `look`'s `part` drawn at `x`, `y` of `start`'s picture (`pitch` bytes a row) within
/// `clip` there, times `tint`, if that picture is left unread. Whether it was noted.
pub fn note_in(start: bridge::renderer::Pixels, pitch: u32, clip: [i32; 4], look: Option<Arc<Look>>, part: [i32; 4], (x, y): (i32, i32), tint: [f32; 4]) -> bool {
    let Some((panel, row, column)) = noted_at(start, pitch) else { return false };
    let clip = [clip[0] + column, clip[1] + row, clip[2] + column, clip[3] + row];
    let picture = Picture::new(look, part, (x + column, y + row), clip, tint);
    let mut all = if panel { PANEL_NOTED.lock().unwrap() } else { NOTED.lock().unwrap() };
    if all.len() >= MAX_NOTED {
        all.clear();
    }
    all.push(picture);
    true
}

/// `note_in` the sprites' target, within its clip.
fn note(look: Option<Arc<Look>>, part: [i32; 4], at: (i32, i32), tint: [f32; 4]) -> bool {
    let Some(start) = SPRITE_TARGET.start() else { return false };
    let clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get()];
    note_in(start, SPRITE_TARGET.pitch().get(), clip, look, part, at, tint)
}

/// The sprites drawn while `capture` runs, handed back instead of noted: each frame and its part.
static CAPTURED: Mutex<Option<Vec<(Arc<Frame>, [i32; 4])>>> = Mutex::new(None);

/// Runs `draw` with the sprites it draws into an unread picture handed back, not noted: a sprite
/// font's letter, which fonts.rs notes as a letter.
pub fn capture<R>(draw: impl FnOnce() -> R) -> (R, Vec<(Arc<Frame>, [i32; 4])>) {
    *CAPTURED.lock().unwrap() = Some(Vec::new());
    let r = draw();
    (r, CAPTURED.lock().unwrap().take().unwrap_or_default())
}

/// Part of the hook on `draw_sprite_frame` (f_0041b920), after the portraits drawn elsewhere,
/// the captions and the cursor: a sprite drawn into an unread picture is noted, not drawn.
/// Whether it took the call.
pub fn draw_interface(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) -> bool {
    if !interface_enabled() || !own_pictures() {
        return false;
    }
    let Some(f) = guest_frame(set, frame) else { return false };
    let part_rect = part;
    let part = match part {
        Some(r) => {
            let (px, py) = (r.left().get().max(0), r.top().get().max(0));
            [px, py, r.right().get().max(0).min(f.width as i32 - px), r.bottom().get().max(0).min(f.height as i32 - py)]
        }
        None => [0, 0, f.width as i32, f.height as i32],
    };
    if let Some(captured) = CAPTURED.lock().unwrap().as_mut() {
        captured.push((f, part));
        return true;
    }
    // The panel's art is its sprite set's frames drawn whole (an HP bar is drawn with a part).
    let art = bridge::panel::PANEL_SPRITES.get() == Some(set) && part_rect.is_none();
    let look = crate::render::portraits::look(set, frame, &f).unwrap_or_else(|| look(&f, || Look { art, ..Look::new(f.clone(), false, None, None) }));
    note(Some(look), part, (x, y), [1.0; 4])
}

/// A picture of the port's own (a frame it made and keeps, its part `part`: x, y, width, height
/// of the frame, all if None) at `x`, `y` of the sprites' target, within their clip, its colours
/// times `tint`. Nothing is written. Only when `own_pictures`.
pub fn draw_own(frame: &Arc<Frame>, part: Option<(usize, usize, usize, usize)>, x: i32, y: i32, tint: [f32; 3]) {
    let part = part.map_or([0, 0, frame.width as i32, frame.height as i32], |(px, py, pw, ph)| {
        [px as i32, py as i32, pw.min(frame.width.saturating_sub(px)) as i32, ph.min(frame.height.saturating_sub(py)) as i32]
    });
    note(Some(plain(frame)), part, (x, y), [tint[0], tint[1], tint[2], 1.0]);
}

/// `width` × `height` of `colour` at `x`, `y` of the sprites' target, within their clip: a fill
/// the window draws. Only when `own_pictures`.
pub fn fill(x: i32, y: i32, width: i32, height: i32, colour: u16) {
    note(None, [0, 0, width, height], (x, y), tint_of(colour));
}

/// Hook on `canvas_fill_rect` (f_004344f0): a rectangle filled into an unread picture (the
/// cutscene letterbox's bars) is a fill the window draws; elsewhere the game fills it.
pub fn fill_rect(canvas: bridge::canvas::TextCanvas, x: i32, y: i32, width: i32, height: i32, colour: u32) -> bridge::Flow {
    let Some(pixels) = canvas.pixels().get().filter(|_| canvas.pixel_bytes().get() == 2 && interface_enabled()) else { return bridge::Flow::RunOriginal };
    let clip = [canvas.left().get(), canvas.top().get(), canvas.right().get(), canvas.bottom().get()];
    let at = (x + canvas.origin_x().get(), y + canvas.origin_y().get());
    if note_in(pixels, canvas.pitch().get(), clip, None, [0, 0, width.max(0), height.max(0)], at, tint_of(colour as u16)) { bridge::Flow::Done(()) } else { bridge::Flow::RunOriginal }
}

/// Part of the hook on `sprite_shadow_draw` (f_0041bdb0): a sprite's soft shadow drawn into an
/// unread picture (the panel's weapon icon, a carried item) is noted as a picture of its own,
/// black with each pixel's darkening as alpha (`shadow_look`), 3 rows below the frame. It
/// darkens the sprites drawn before it, which the window draws, so the window draws it too, in
/// its place among them. Whether it took the call.
pub fn shadow(set: SpriteSet, x: i32, y: i32, frame: u32) -> bool {
    if !interface_enabled() || !own_pictures() {
        return false;
    }
    let Some(look) = shadow_look(set, frame) else { return false };
    let part = [0, 0, look.frame.width as i32, look.frame.height as i32];
    note(Some(look), part, (x, y + 3), [1.0; 4])
}

/// The soft shadows made so far, by the decoded frame casting them (kept alive here, so its
/// address names it).
static SHADOWS: LazyLock<Mutex<HashMap<usize, (Arc<Frame>, Arc<Look>)>>> = LazyLock::new(Default::default);

/// A scratch picture in guest memory for `shadow_look`, and its size in bytes.
static SHADOW_SCRATCH: Mutex<Option<(bridge::renderer::Pixels, u32)>> = Mutex::new(None);

/// `set`'s `frame`'s soft shadow as a look, made once: the game's shadow drawn into a white
/// scratch picture (`sprite_shadow_draw`, the frame at its corner, so its darkened rows lie 3
/// lower), each pixel's darkening read as alpha (`darkening`). It depends on the frame's shape
/// alone.
fn shadow_look(set: SpriteSet, frame: u32) -> Option<Arc<Look>> {
    let f = guest_frame(set, frame)?;
    let mut made = SHADOWS.lock().unwrap();
    if let Some((_, l)) = made.get(&(Arc::as_ptr(&f) as usize)) {
        return Some(l.clone());
    }
    let (width, height) = (f.width, f.height);
    let (pitch, rows) = (2 * width as u32, height + 3);
    let bytes = (pitch * rows as u32).max(256 * 256 * 2);
    let scratch = {
        let mut kept = SHADOW_SCRATCH.lock().unwrap();
        if kept.is_none_or(|(_, size)| size < bytes) {
            *kept = bridge::renderer::Pixels::allocate(bytes).map(|p| (p, bytes));
        }
        kept.as_ref()?.0
    };
    scratch.with_slice(width * rows, |p| p.fill(0xffff));
    bridge::sprites::with_sprite_target(scratch, pitch, [0, 0, width as i32 - 1, rows as i32 - 1], || sprite_shadow_draw::original(set, 0, 0, frame));
    let after = scratch.bytes(3 * pitch as i32).with_slice(width * height, |p| p.to_vec());
    let alpha: Vec<u8> = after.iter().map(|&a| if a == 0xffff { 0 } else { darkening(0xffff, a) }).collect();
    let black = Arc::new(Frame { width, height, pixels: alpha.iter().map(|&a| (a > 0).then_some(0u16)).collect() });
    let l = Arc::new(Look::new(black, false, Some(alpha), None));
    if made.len() >= MAX_LOOKS {
        made.clear();
    }
    made.insert(Arc::as_ptr(&f) as usize, (f, l.clone()));
    Some(l)
}

/// The alpha of black over `before` that gives `after` (a 565 colour darkened per channel to
/// 1/2, 5/8 or 3/4): from the brightest channel, the nearest of the three.
fn darkening(before: u16, after: u16) -> u8 {
    let channels = |c: u16| [((c >> 11) & 31) as f32 / 31.0, ((c >> 5) & 63) as f32 / 63.0, (c & 31) as f32 / 31.0];
    let (b, a) = (channels(before), channels(after));
    let i = (0..3).max_by(|&i, &j| b[i].total_cmp(&b[j])).unwrap_or(1);
    let kept = if b[i] > 0.0 { a[i] / b[i] } else { 1.0 };
    let factor = [0.5f32, 0.625, 0.75].into_iter().min_by(|x, y| (x - kept).abs().total_cmp(&(y - kept).abs())).unwrap_or(0.5);
    (255.0 * (1.0 - factor)).round() as u8
}

/// Takes the pictures noted into the interface pass (not `panel`) or the scaled panel's picture,
/// `columns` × `rows` (the clip cut to it), with the base put together (`with_base`).
pub fn take(panel: bool, columns: usize, rows: usize) -> Vec<Picture> {
    let mut all = std::mem::take(&mut *if panel { PANEL_NOTED.lock().unwrap() } else { NOTED.lock().unwrap() });
    for p in &mut all {
        let c = &mut p.clip;
        *c = [c[0].max(0), c[1].max(0), c[2].min(columns as i32 - 1), c[3].min(rows as i32 - 1)];
    }
    all.retain(|p| p.rect().is_some());
    with_base(all, &mut BASES.lock().unwrap()[panel as usize])
}

/// A picture's look, part, place and clip: what makes it the same in the next frame.
type Placed = (usize, [i32; 4], i32, i32, [i32; 4]);

/// The base made last for the interface pass and for the scaled panel (`with_base`): what it
/// holds, and its picture.
static BASES: Mutex<[Option<(Vec<Placed>, Picture)>; 2]> = Mutex::new([None, None]);

/// `pictures` (one picture's, in the drawing order) with the panel's art put together: from its
/// first piece on, each piece (a whole frame of the panel's sprite set, `Look::art`, untinted)
/// that no other picture drawn since overlaps goes into one picture, drawn in the first piece's
/// place; so nothing lies between them, and the order of what is drawn stays the game's. The
/// base made last (`base`) is kept while it holds the same pieces in the same places, so its
/// look, and the window's upscale of it, are made once.
fn with_base(pictures: Vec<Picture>, base: &mut Option<(Vec<Placed>, Picture)>) -> Vec<Picture> {
    let art = |p: &Picture| p.look.as_ref().is_some_and(|l| l.art && p.part == [0, 0, l.frame.width as i32, l.frame.height as i32]) && p.tint == [1.0; 4];
    let Some(first) = pictures.iter().position(art) else { return pictures };
    let overlap = |a: [i32; 4], b: [i32; 4]| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
    let mut members = Vec::new();
    let mut others: Vec<[i32; 4]> = Vec::new();
    for (i, p) in pictures.iter().enumerate().skip(first) {
        let r = p.rect().expect("taken pictures cover pixels");
        if art(p) && !others.iter().any(|&o| overlap(o, r)) {
            members.push(i);
        } else {
            others.push(r);
        }
    }
    let placed: Vec<Placed> = members.iter().map(|&i| &pictures[i]).map(|p| (p.look.as_ref().map_or(0, |l| Arc::as_ptr(l) as usize), p.part, p.x, p.y, p.clip)).collect();
    if base.as_ref().is_none_or(|(held, _)| *held != placed) {
        *base = Some((placed, compose(members.iter().map(|&i| &pictures[i]))));
    }
    let mut whole = base.as_ref().expect("made").1.clone();
    whole.order = pictures[first].order;
    let mut rest = members.into_iter().peekable();
    let mut out = Vec::with_capacity(pictures.len());
    for (i, p) in pictures.into_iter().enumerate() {
        if rest.next_if_eq(&i).is_none() {
            out.push(p);
        } else if i == first {
            out.push(whole.clone());
        }
    }
    out
}

/// One picture of `pieces` (whole frames, untinted), each over the last within its clip.
fn compose<'a>(pieces: impl Iterator<Item = &'a Picture> + Clone) -> Picture {
    let rects: Vec<[i32; 4]> = pieces.clone().filter_map(Picture::rect).collect();
    let r = rects.iter().fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |b, r| [b[0].min(r[0]), b[1].min(r[1]), b[2].max(r[2]), b[3].max(r[3])]);
    let (width, height) = ((r[2] - r[0]) as usize, (r[3] - r[1]) as usize);
    let mut pixels = vec![None; width * height];
    for (p, c) in pieces.zip(&rects) {
        let Some(look) = &p.look else { continue };
        for y in c[1]..c[3] {
            for x in c[0]..c[2] {
                if let Some(v) = look.frame.pixels[(y - p.y) as usize * look.frame.width + (x - p.x) as usize] {
                    pixels[(y - r[1]) as usize * width + (x - r[0]) as usize] = Some(v);
                }
            }
        }
    }
    let look = Arc::new(Look::new(Arc::new(Frame { width, height, pixels }), false, None, None));
    Picture { look: Some(look), part: [0, 0, width as i32, height as i32], x: r[0], y: r[1], clip: [r[0], r[1], r[2] - 1, r[3] - 1], tint: [1.0; 4], order: 0 }
}

/// Drops the pictures noted into the interface pass and not taken (a frame shown without them).
pub fn drop_drawn() {
    NOTED.lock().unwrap().clear();
}

/// The scaled panel's own picture is about to be drawn: nothing noted for it yet.
pub fn panel_begin() {
    PANEL_NOTED.lock().unwrap().clear();
}

/// Paints `pictures` into `out` (`columns` wide, RGB 565) at the game's size, nearest: their
/// picture's corner at `x`, `y` and `scale` of `out`'s pixels a pixel of it. For pictures read
/// from the screen (save thumbnails, a replay's picture), which the window would draw over it.
pub fn paint(pictures: &[Picture], out: &mut [u16], columns: usize, (x, y, scale): (f32, f32, f32)) {
    let rows = out.len() / columns.max(1);
    let channel = |c: u16, shift: u16, bits: u16, t: f32, a: f32| ((((c >> shift) & bits) as f32 * t * (1.0 - a)).round() as u16).min(bits) << shift;
    for p in pictures {
        let Some(r) = p.rect() else { continue };
        let at = |g: i32, origin: f32| (origin + g as f32 * scale).round() as i32;
        for oy in at(r[1], y).max(0)..at(r[3], y).min(rows as i32) {
            let gy = (((oy as f32 + 0.5 - y) / scale) as i32).clamp(r[1], r[3] - 1);
            for ox in at(r[0], x).max(0)..at(r[2], x).min(columns as i32) {
                let gx = (((ox as f32 + 0.5 - x) / scale) as i32).clamp(r[0], r[2] - 1);
                let (colour, alpha) = match &p.look {
                    None => (0xffff, 0.0),
                    Some(l) => {
                        let i = (gy - p.y + p.part[1]) as usize * l.frame.width + (gx - p.x + p.part[0]) as usize;
                        let Some(c) = l.frame.pixels[i] else { continue };
                        (c, l.alpha.as_ref().map_or(0.0, |a| a[i] as f32 / 255.0))
                    }
                };
                let o = &mut out[oy as usize * columns + ox as usize];
                // A shadow is black over what is there; the rest replaces it, tinted.
                let (c, t, a) = if p.look.as_ref().is_some_and(|l| l.alpha.is_some()) { (*o, [1.0; 3], alpha) } else { (colour, [p.tint[0], p.tint[1], p.tint[2]], 0.0) };
                *o = channel(c, 11, 31, t[0], a) | channel(c, 5, 63, t[1], a) | channel(c, 0, 31, t[2], a);
            }
        }
    }
}

/// Paints into `picture` (a frame `width` wide, the game's size) the pictures the window draws
/// over it: `over` its twin and the panel `layer`'s at the panel's scale, bottom edges together,
/// in its place in the drawing order. The letters are left out.
pub fn paint_shown(picture: &mut [u16], width: usize, over: Option<&crate::render::fonts::Shown>, layer: Option<&crate::platform::mac::display::Layer>) {
    let panel = layer.filter(|l| l.frame_width == width);
    let order = panel.map_or(u64::MAX, |l| l.order);
    let (below, above): (Vec<_>, Vec<_>) = over.map(|s| s.drawn()).unwrap_or_default().into_iter().partition(|p| p.order < order);
    paint(&below, picture, width, (0.0, 0.0, 1.0));
    if let Some(l) = panel {
        let (s, h) = (width as f32 / l.width as f32, crate::platform::mac::display::HEIGHT as f32);
        paint(&l.letters.drawn(), picture, width, (0.0, h - h * s, s));
    }
    paint(&above, picture, width, (0.0, 0.0, 1.0));
}

/// A key for `frame`'s size and pixels and its `fade`: a multiply-xorshift hash over three
/// pixels a word (a pixel as its colour with bit 16 set, none as 0).
pub fn frame_key(frame: &Frame, fade: bool) -> u64 {
    const K: u64 = 0x9e37_79b9_7f4a_7c15;
    let mix = |h: u64, v: u64| {
        let h = (h ^ v).wrapping_mul(K);
        h ^ h >> 29
    };
    let start = (frame.width as u64) << 32 | (frame.height as u64) << 1 | fade as u64;
    frame.pixels.chunks(3).fold(mix(0, start), |h, three| {
        let word = three.iter().fold(0u64, |w, p| w << 17 | p.map_or(0, |c| c as u64 | 0x1_0000));
        mix(h, word)
    })
}

/// The share of a frame's width over which a fading look's shape fades out to each side.
const FADE: f32 = 0.09;

/// A 565 colour's red, green and blue on 0-255.
pub fn rgb(c: u16) -> [f32; 3] {
    [((c >> 11) & 31) as f32 * 255.0 / 31.0, ((c >> 5) & 63) as f32 * 255.0 / 63.0, (c & 31) as f32 * 255.0 / 31.0]
}

/// A frame's pixels as the upscaler takes them (BGRA 8, `width` × `height`): the colours, the
/// transparent pixels given the mean of their drawn neighbours (spread a few pixels out, black
/// beyond: without, MetalFX pulls the black into a dark rim), and the shape (white where drawn,
/// black elsewhere; with `fade` fading to black over the last `FADE` of its width to each side;
/// a shadow's own `alpha` where drawn).
pub fn upscaler_input(frame: &Frame, fade: bool, alpha: Option<&[u8]>) -> (Vec<u8>, Vec<u8>) {
    let (w, h) = (frame.width, frame.height);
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
    // A pixel's share of the shape at `d` pixels from the frame's nearest side: a smoothstep from
    // its outer edge to `FADE` of the width in.
    let length = FADE * w as f32;
    let ramp = |d: usize| {
        let t = ((d as f32 + 0.5) / length).min(1.0);
        t * t * (3.0 - 2.0 * t)
    };
    for (i, (c, p)) in colours.iter().zip(&frame.pixels).enumerate() {
        let [r, g, b] = c.unwrap_or([0.0; 3]);
        colour.extend_from_slice(&[b.round() as u8, g.round() as u8, r.round() as u8, 255]);
        let (x, y) = (i % w, i / w);
        let share = if fade { ramp(x.min(w - 1 - x).min(y).min(h - 1 - y)) } else { 1.0 };
        let a = match (p, alpha) {
            (Some(_), Some(alpha)) => alpha[i],
            (Some(_), None) => (255.0 * share).round() as u8,
            (None, _) => 0,
        };
        shape.extend_from_slice(&[a, a, a, 255]);
    }
    (colour, shape)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_covers_its_part_within_its_clip() {
        let p = Picture { look: None, part: [3, 0, 4, 2], x: 1, y: 1, clip: [2, 0, 9, 1], tint: [1.0; 4], order: 0 };
        assert_eq!(p.rect(), Some([2, 1, 5, 2]));
        let outside = Picture { clip: [6, 0, 9, 9], ..p };
        assert_eq!(outside.rect(), None);
    }

    #[test]
    fn the_panels_art_is_one_picture_under_what_changes() {
        let art = |w: usize, v: u16| {
            let frame = Arc::new(Frame { width: w, height: 1, pixels: vec![Some(v); w] });
            Some(Arc::new(Look { art: true, ..Look::new(frame, false, None, None) }))
        };
        let at = |look: Option<Arc<Look>>, x: i32, order: u64| {
            let w = look.as_ref().map_or(1, |l| l.frame.width as i32);
            Picture { look, part: [0, 0, w, 1], x, y: 0, clip: [0, 0, 99, 99], tint: [1.0; 4], order }
        };
        // The background (4 wide), a portrait over its middle, a button beside it and a frame
        // over the portrait: the button joins the background, the frame stays over the portrait.
        let (background, button, frame) = (art(4, 1), art(1, 2), art(1, 3));
        let pictures = vec![at(background.clone(), 0, 0), at(None, 1, 1), at(button.clone(), 4, 2), at(frame.clone(), 1, 3)];
        let mut base = None;
        let out = with_base(pictures.clone(), &mut base);
        assert_eq!(out.iter().map(|p| p.order).collect::<Vec<_>>(), vec![0, 1, 3]);
        let joined = out[0].look.clone().unwrap();
        assert_eq!(joined.frame.pixels, vec![Some(1), Some(1), Some(1), Some(1), Some(2)]);
        // The same next frame: the same look; another button: another.
        assert!(Arc::ptr_eq(&with_base(pictures.clone(), &mut base)[0].look.clone().unwrap(), &joined));
        let pressed = vec![at(background, 0, 0), at(None, 1, 1), at(art(1, 5), 4, 2), at(frame, 1, 3)];
        assert!(!Arc::ptr_eq(&with_base(pressed, &mut base)[0].look.clone().unwrap(), &joined));
    }

    #[test]
    fn a_shadow_darkening_reads_as_alpha() {
        let scaled = |c: u16, f: f32| {
            let ch = |shift: u16, bits: u16| ((((c >> shift) & bits) as f32 * f) as u16) << shift;
            ch(11, 31) | ch(5, 63) | ch(0, 31)
        };
        assert_eq!(darkening(0xffff, scaled(0xffff, 0.5)), 128);
        assert_eq!(darkening(0xffff, scaled(0xffff, 0.75)), 64);
    }

    #[test]
    fn transparent_pixels_take_their_neighbours_colour() {
        let frame = Frame { width: 2, height: 1, pixels: vec![Some(0xf800), None] };
        let (colour, shape) = upscaler_input(&frame, false, None);
        assert_eq!(&colour[4..8], &[0, 0, 255, 255]);
        assert_eq!(&shape, &[255, 255, 255, 255, 0, 0, 0, 255]);
    }

    #[test]
    fn a_fading_look_fades_out_at_its_sides() {
        let opaque = |(w, h): (usize, usize)| Frame { width: w, height: h, pixels: vec![Some(0xffff); w * h] };
        let (w, h) = (86, 90);
        let (_, shape) = upscaler_input(&opaque((w, h)), true, None);
        let alpha = |x: usize, y: usize| shape[(y * w + x) * 4];
        assert_eq!(alpha(43, 45), 255);
        assert!(alpha(0, 45) < 10 && alpha(43, h - 1) < 10);
        assert!((0..7).all(|x| alpha(x, 45) < alpha(x + 1, 45)));
        assert_eq!(alpha(8, 45), 255);
        let (_, kept) = upscaler_input(&opaque((39, 47)), false, None);
        assert!(kept.chunks(4).all(|p| p[0] == 255));
    }
}
