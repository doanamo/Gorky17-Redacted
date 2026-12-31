//! The interface drawn again on the GPU (Direct3D on Metal, `upscale-interface`;
//! `--no-gpu-interface` for the interface painted and upscaled whole): what the game draws into
//! the interface's Locks (renderer.rs `interface_blind`: the location's pass over the 3D picture, the
//! inventory, the credits, the load and save menus' slot, the console) or into a wide frame's scaled panel (fonts.rs `panel_unread`) is noted, not written, and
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
//! - a copied picture (`copy`): the load and save menus' picture of the game;
//! - the port's own pictures (`draw_own`: the unit cards' bars, the item list's background, the
//!   heal button's face) and the letters of a font without a replacement (fonts.rs);
//! - the letters of fonts with one (fonts.rs), in the same order.
//!
//! **Looks** (`Look`): a frame with how its shape is made (a portrait's fade and finer frame, a
//! shadow's alpha), made once per decoded frame and keyed by its pixels; the window upscales a
//! look once for each size it is drawn at, whatever part of it is drawn. The neural upscaler's picture of
//! it, once made, takes that one's place (`Look::by_model`).

use bridge::interface::MOUSE_SPRITES;
use bridge::sprites::{Rect, SPRITE_CLIP, SPRITE_TARGET, SpriteSet, sprite_shadow_draw};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use crate::platform::mac::cursor::{Frame, guest_frame};
use crate::render::upscale_model::Kind;

/// On: the upscaled interface or the model's, Direct3D on Metal drawing the port's look, not `--no-gpu-interface`,
/// nor while the game over screen paints its still under its texts (`game_over_still`).
pub(crate) fn interface_enabled() -> bool {
    let s = crate::state();
    (s.upscale_interface || crate::render::upscale_model::draws(Kind::Interface)) && s.gpu_interface && s.direct3d && !crate::render::original_look::live() && !crate::game::widescreen::game_over_still()
}

/// Whether the picture drawn into now, the scaled panel's own (`panel`) or an interface Lock's,
/// is left unread: what is drawn into it is only noted.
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
    /// A finer picture of the whole frame, drawn instead wherever the look is enlarged, its pixels averaged where the window gives
    /// the frame fewer than it has.
    pub detail: Option<Detail>,
    /// A part of another picture drawn instead where the window has the pixels.
    pub cut: Option<Cut>,
    /// A portrait, an item's icon or a sprite of the interface: the model makes it finer still (upscale_model/finer.rs).
    pub by_model: Option<Kind>,
    /// Its first pass is off: enlarged as the game's pixels, crisp blocks. Where the model makes it finer only its colours are,
    /// until the model's are there: it gives no shape, and a stepped one would stay.
    pub sharp: bool,
}

/// The part of a picture that a look is drawn from: a hero's smaller portraits from the large one (portraits.rs), an item's icon from
/// its large picture (item_icons.rs). The picture is upscaled once, whole, for all of them, and the shader does the rest.
pub struct Cut {
    pub whole: Arc<Look>,
    /// The part, in the whole's pixels: x, y, width, height. Where it goes over the whole's sides nothing is drawn.
    pub part: [f32; 4],
    /// Drawn wherever the look is enlarged, its pixels averaged where the window gives the part fewer than it has; else only where it
    /// gives at least those.
    pub reduces: bool,
    /// The part's own sides fade out, as `Look::fade`.
    pub fade: bool,
    /// Drawn grey: its luminance times the first plus the second (0-1).
    pub grey: Option<[f32; 2]>,
}

impl Cut {
    /// The size the whole is upscaled to where the part covers `out` pixels, and the part's corner in it, on whole pixels.
    pub fn placed(&self, out: (usize, usize)) -> ((usize, usize), (i32, i32)) {
        let [x, y, w, h] = self.part;
        // Along one side: the whole's length, and the part's start. A part within the whole stays so, however it is rounded.
        let along = |start: f32, length: f32, whole: usize, out: usize| {
            let scale = out as f32 / length;
            let (all, at) = ((whole as f32 * scale).round().max(1.0) as i32, (start * scale).round() as i32);
            let within = start >= 0.0 && start + length <= whole as f32;
            if within { (all.max(out as i32) as usize, at.min(all.max(out as i32) - out as i32)) } else { (all as usize, at) }
        };
        let ((width, left), (height, top)) = (along(x, w, self.whole.frame.width, out.0), along(y, h, self.whole.frame.height, out.1));
        ((width, height), (left, top))
    }
}

/// Colours and shape as `upscaler_input` makes them: BGRA 8 each.
pub type Ready = (Vec<u8>, Vec<u8>);

/// A look's finer picture: an
/// item's shadow from the item's large picture (item_icons.rs), a status icon's and a
/// cursor's new drawing (status_icons.rs, cursors.rs).
pub struct Detail {
    pub frame: Arc<Frame>,
    /// A soft shadow's alpha per pixel, as `Look::alpha`.
    pub alpha: Option<Vec<u8>>,
    /// Its colours and shape as `upscaler_input` makes them, when it has finer ones than `frame`
    /// and `alpha` (enemy_pictures.rs, paint.rs).
    pub ready: Option<Ready>,
}

impl Detail {
    /// One of our own drawings, `width` × `height`.
    pub fn drawn(ready: Ready, (width, height): (usize, usize)) -> Detail {
        // For the look's key; the window draws `ready`.
        let pixel = |(c, s): (&[u8; 4], &[u8; 4])| (s[0] > 0).then_some((c[2] as u16 >> 3) << 11 | (c[1] as u16 >> 2) << 5 | c[0] as u16 >> 3);
        let pixels = ready.0.as_chunks::<4>().0.iter().zip(ready.1.as_chunks::<4>().0).map(pixel).collect();
        Detail { frame: Arc::new(Frame { width, height, pixels }), alpha: None, ready: Some(ready) }
    }
}

impl Look {
    pub fn new(frame: Arc<Frame>, fade: bool, alpha: Option<Vec<u8>>, detail: Option<Detail>) -> Look {
        let alpha_key = |alpha: &Option<Vec<u8>>| alpha.as_ref().map_or(0, |a| a.iter().fold(0u64, |h, &v| (h ^ v as u64).wrapping_mul(0x100_0000_01b3)));
        let detail_key = detail.as_ref().map_or(0, |d| (frame_key(&d.frame, false) ^ alpha_key(&d.alpha)).rotate_left(1));
        let key = frame_key(&frame, fade) ^ alpha_key(&alpha) ^ detail_key;
        Look { frame, key, fade, alpha, detail, cut: None, by_model: None, sharp: false }
    }

    /// The same look, made finer by the model as one of `kind`.
    pub fn by_model(self, kind: Kind) -> Look {
        Look { by_model: Some(kind), ..self }
    }

    /// The same look, its first pass on or off.
    pub fn first_pass(self, on: bool) -> Look {
        Look { sharp: !on, ..self }
    }

    /// The part of another picture drawn instead at `out` pixels.
    pub fn cut_at(&self, out: (usize, usize)) -> Option<&Cut> {
        let enlarged = out.0 > self.frame.width && out.1 > self.frame.height;
        self.cut.as_ref().filter(|c| c.reduces && enlarged || out.0 as f32 >= c.part[2] && out.1 as f32 >= c.part[3])
    }

    /// What the model is given of a look drawn at `out` pixels: its size and its colours.
    pub fn model_source(&self, out: (usize, usize)) -> ((usize, usize), Vec<u32>) {
        let (size, (colour, _)) = self.source(out);
        (size, colour.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect())
    }

    /// `model_source` of the finest picture the look is drawn from, to be made ahead. A hero's smaller frame itself, which only a
    /// small window draws (portraits.rs), is made once it is drawn.
    pub fn finest_source(&self) -> ((usize, usize), Vec<u32>) {
        self.cut.as_ref().map_or(self, |c| &c.whole).model_source((usize::MAX, usize::MAX))
    }

    /// What the window makes the look's textures of at `out` pixels, its finer picture or its
    /// own: the size, and the colours and shape (`upscaler_input`).
    pub fn source(&self, out: (usize, usize)) -> ((usize, usize), (Vec<u8>, Vec<u8>)) {
        let (frame, alpha, ready) = self.chosen(out);
        let input = ready.cloned().unwrap_or_else(|| upscaler_input(frame, self.fade, alpha.as_deref()));
        ((frame.width, frame.height), input)
    }

    /// The size `source` gives, without its pictures.
    pub fn source_size(&self, out: (usize, usize)) -> (usize, usize) {
        let frame = self.chosen(out).0;
        (frame.width, frame.height)
    }

    /// The frame `source` takes, its alpha, and its colours and shape if it has them ready.
    fn chosen(&self, out: (usize, usize)) -> (&Arc<Frame>, &Option<Vec<u8>>, Option<&(Vec<u8>, Vec<u8>)>) {
        let enlarged = out.0 > self.frame.width && out.1 > self.frame.height;
        match &self.detail {
            Some(d) if enlarged => (&d.frame, &d.alpha, d.ready.as_ref()),
            _ => (&self.frame, &self.alpha, None),
        }
    }
}

/// The looks made so far, by the frame they show (kept alive here, so its address names it).
static LOOKS: LazyLock<Mutex<HashMap<usize, (Arc<Frame>, Arc<Look>)>>> = LazyLock::new(Default::default);

/// At most this many looks are kept; past it they are all made again as they are drawn.
const MAX_LOOKS: usize = 2048;

/// The look of `set`'s `frame` (decoded `f`) when it is one drawn again in any picture, read or
/// not: a defeated enemy's picture, a portrait, an item's icon or a status icon.
pub fn special(set: SpriteSet, frame: u32, f: &Arc<Frame>) -> Option<Arc<Look>> {
    let enemy = crate::render::enemy_pictures::look(set, frame, f);
    enemy.or_else(|| crate::render::portraits::look(set, frame, f))
        .or_else(|| crate::render::item_icons::look(set, frame, f))
        .or_else(|| crate::render::status_icons::look(set, frame, f))
}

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
pub fn plain(frame: &Arc<Frame>) -> Arc<Look> {
    look(frame, || Look::new(frame.clone(), false, None, None).first_pass(crate::state().upscale_interface))
}

/// The look of `set`'s `frame` (decoded `f`) if it is one of the interface's, or an item's large picture, and the model makes
/// it finer; or the cursor's, where the game draws it itself. None for a portrait or an icon that isn't to be drawn again (`special`).
pub fn interface(set: SpriteSet, frame: u32, f: &Arc<Frame>) -> Option<Arc<Look>> {
    if MOUSE_SPRITES.get() == Some(set) {
        return crate::render::cursors::look(frame, f);
    }
    let kind = match crate::render::item_icons::is_large(set, frame) {
        true => Kind::ItemIcons,
        false if crate::render::portraits::is_portrait(set) || crate::render::item_icons::is_item(set) => return None,
        false => Kind::Interface,
    };
    crate::render::upscale_model::on(kind).then(|| look(f, || whole_look(f, kind)))
}

/// A frame as it is, made finer as one of `kind`.
pub fn whole_look(frame: &Arc<Frame>, kind: Kind) -> Look {
    Look::new(frame.clone(), false, None, None).by_model(kind).first_pass(crate::state().upscale_interface)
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

/// `look`'s whole frame at `x`, `y` of the sprites' target is noted, if that picture is left unread. Whether it was.
pub fn note_whole(look: &Arc<Look>, x: i32, y: i32) -> bool {
    note(Some(look.clone()), [0, 0, look.frame.width as i32, look.frame.height as i32], (x, y), [1.0; 4])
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
    let look = special(set, frame, &f).or_else(|| interface(set, frame, &f)).unwrap_or_else(|| plain(&f));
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

/// A whole picture of the port's own (a frame it made and keeps) at `x`, `y` of the sprites'
/// target, within their clip: the window draws it when `own_pictures`, else its pixels are written.
pub fn draw_made(frame: &Arc<Frame>, x: i32, y: i32) {
    if own_pictures() {
        draw_own(frame, None, x, y, [1.0; 3]);
        return;
    }
    let (columns, rows) = (SPRITE_CLIP.left().get()..=SPRITE_CLIP.right().get(), SPRITE_CLIP.top().get()..=SPRITE_CLIP.bottom().get());
    for (i, &colour) in frame.pixels.iter().enumerate() {
        let (px, py) = (x + (i % frame.width) as i32, y + (i / frame.width) as i32);
        if let Some(colour) = colour
            && columns.contains(&px)
            && rows.contains(&py)
            && let Some(pixel) = SPRITE_TARGET.pixel(px, py)
        {
            pixel.set(colour);
        }
    }
}

/// `width` × `height` of `colour` at `x`, `y` of the sprites' target, within their clip: a fill
/// the window draws. Only when `own_pictures`.
pub fn fill(x: i32, y: i32, width: i32, height: i32, colour: u16) {
    note(None, [0, 0, width, height], (x, y), tint_of(colour));
}

/// `width` × `height` at `x`, `y` of the sprites' target, within their clip, darkened to 3/8 of
/// its brightness: a black fill at 5/8 alpha the window draws when `own_pictures`, else each 565
/// pixel darkened by shifts and masks as the carried item's soft shadow is: over the 3D picture
/// the interface's layer takes such pixels as black with that alpha (renderer.rs `shadow_rect`,
/// `shadow_alpha`), not as colours.
pub fn darken(x: i32, y: i32, width: i32, height: i32) {
    if own_pictures() {
        note(None, [0, 0, width.max(0), height.max(0)], (x, y), [0.0, 0.0, 0.0, 0.625]);
        return;
    }
    crate::render::renderer::shadow_rect(x, y, width, height);
    let (left, top) = (x.max(SPRITE_CLIP.left().get()), y.max(SPRITE_CLIP.top().get()));
    let (right, bottom) = ((x + width - 1).min(SPRITE_CLIP.right().get()), (y + height - 1).min(SPRITE_CLIP.bottom().get()));
    for py in top..=bottom {
        for px in left..=right {
            if let Some(pixel) = SPRITE_TARGET.pixel(px, py) {
                pixel.set(darkened(pixel.get()));
            }
        }
    }
}

/// A 565 colour at 3/8 of its brightness in each channel (renderer.rs `shadow_alpha`'s darkest).
fn darkened(c: u16) -> u16 {
    ((c >> 2) & 0x39e7) + ((c >> 3) & 0x18e3)
}

/// Hook on `canvas_fill_rect` (f_004344f0): a rectangle filled into an unread picture (the
/// cutscene letterbox's bars) is a fill the window draws; elsewhere the game fills it.
pub fn fill_rect(canvas: bridge::canvas::TextCanvas, x: i32, y: i32, width: i32, height: i32, colour: u32) -> bridge::Flow {
    let Some(pixels) = canvas.pixels().get().filter(|_| canvas.pixel_bytes().get() == 2 && interface_enabled()) else { return bridge::Flow::RunOriginal };
    let clip = [canvas.left().get(), canvas.top().get(), canvas.right().get(), canvas.bottom().get()];
    let at = (x + canvas.origin_x().get(), y + canvas.origin_y().get());
    if note_in(pixels, canvas.pitch().get(), clip, None, [0, 0, width.max(0), height.max(0)], at, tint_of(colour as u16)) { bridge::Flow::Done(()) } else { bridge::Flow::RunOriginal }
}

/// The pictures `copy` noted last, by where their pixels lie.
static COPIED: LazyLock<Mutex<HashMap<u32, Arc<Frame>>>> = LazyLock::new(Default::default);

/// Hook on `blit_surface_rect` (f_00434f70; wide_menu.rs): a rectangle of a picture (the load and
/// save menus' picture of the game) copied into an unread one is a picture the window draws, opaque.
/// Whether it was noted.
pub fn copy(canvas: bridge::canvas::TextCanvas, (x, y): (i32, i32), from: bridge::canvas::TextCanvas, part: [i32; 4]) -> bool {
    let two_bytes = |c: bridge::canvas::TextCanvas| c.pixels().get().filter(|_| c.pixel_bytes().get() == 2);
    let (Some(to), Some(pixels)) = (two_bytes(canvas), two_bytes(from)) else { return false };
    if !interface_enabled() || noted_at(to, canvas.pitch().get()).is_none() {
        return false;
    }
    let (width, height, pitch) = (from.width().get() as usize, from.height().get() as usize, from.pitch().get());
    let mut now = Vec::new();
    crate::platform::mac::display::read_picture_rows_into(pixels.address(), pitch, width, height, &mut now);
    let mut copied = COPIED.lock().unwrap();
    let kept = copied.get(&pixels.address()).filter(|f| (f.width, f.height) == (width, height) && f.pixels.iter().zip(&now).all(|(a, b)| *a == Some(*b)));
    let frame = kept.cloned().unwrap_or_else(|| Arc::new(Frame { width, height, pixels: now.into_iter().map(Some).collect() }));
    copied.insert(pixels.address(), frame.clone());
    let clip = [canvas.left().get(), canvas.top().get(), canvas.right().get(), canvas.bottom().get()];
    let [px, py, w, h] = part;
    let part = [px, py, w.min(width as i32 - px), h.min(height as i32 - py)];
    note_in(to, canvas.pitch().get(), clip, Some(plain(&frame)), part, (x + canvas.origin_x().get(), y + canvas.origin_y().get()), [1.0; 4])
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
/// alone. An item's icon has a finer one, its large picture's (item_icons.rs).
pub fn shadow_look(set: SpriteSet, frame: u32) -> Option<Arc<Look>> {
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
    let l = Arc::new(Look::new(black, false, Some(alpha), crate::render::item_icons::shadow_detail(set, frame, &f)));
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
/// `columns` × `rows` (the clip cut to it).
pub fn take(panel: bool, columns: usize, rows: usize) -> Vec<Picture> {
    let mut all = std::mem::take(&mut *if panel { PANEL_NOTED.lock().unwrap() } else { NOTED.lock().unwrap() });
    for p in &mut all {
        let c = &mut p.clip;
        *c = [c[0].max(0), c[1].max(0), c[2].min(columns as i32 - 1), c[3].min(rows as i32 - 1)];
    }
    all.retain(|p| p.rect().is_some());
    all
}

/// Drops the pictures noted into the interface pass and not taken (a frame shown without them).
pub fn drop_drawn() {
    NOTED.lock().unwrap().clear();
}

/// The scaled panel's own picture is about to be drawn: nothing noted for it yet.
pub fn panel_begin() {
    PANEL_NOTED.lock().unwrap().clear();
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
pub const FADE: f32 = 0.09;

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
    upscaler_input_coloured(frame, fade, alpha, None)
}

/// `upscaler_input` with the opaque pixels' colours from `wide` (0xAARRGGBB, one a pixel) instead
/// of their 565 values (full_colour.rs: the animated scenery's frames).
pub fn upscaler_input_coloured(frame: &Frame, fade: bool, alpha: Option<&[u8]>, wide: Option<&[u32]>) -> (Vec<u8>, Vec<u8>) {
    let (w, h) = (frame.width, frame.height);
    let wide = wide.filter(|v| v.len() == w * h);
    let eight = |v: u32| [(v >> 16 & 0xff) as f32, (v >> 8 & 0xff) as f32, (v & 0xff) as f32];
    let mut colours: Vec<Option<[f32; 3]>> = frame.pixels.iter().enumerate().map(|(i, p)| p.map(|c| wide.map_or_else(|| rgb(c), |v| eight(v[i])))).collect();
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

/// `upscaler_input`'s colours and shape (`width` × `height`) at `out` pixels, each the mean of
/// what it covers, the colours weighted by the shape: a finer picture where the window has fewer
/// pixels than it, or one enlarged as crisp blocks (`Look::sharp`).
pub fn resized(colour: &[u8], shape: &[u8], (width, height): (usize, usize), out: (usize, usize)) -> (Vec<u8>, Vec<u8>) {
    // The pixels an output pixel covers along a side, each with its share.
    let spans = |from: usize, to: usize| -> Vec<Vec<(usize, f32)>> {
        let step = from as f32 / to as f32;
        (0..to)
            .map(|o| {
                let (a, b) = (o as f32 * step, (o + 1) as f32 * step);
                (a as usize..(b.ceil() as usize).min(from)).map(|i| (i, (b.min(i as f32 + 1.0) - a.max(i as f32)).max(0.0))).collect()
            })
            .collect()
    };
    let (columns, rows) = (spans(width, out.0), spans(height, out.1));
    let (mut colours, mut shapes) = (Vec::with_capacity(out.0 * out.1 * 4), Vec::with_capacity(out.0 * out.1 * 4));
    for row in &rows {
        for column in &columns {
            let (mut sum, mut plain, mut alpha, mut area) = ([0.0f32; 3], [0.0f32; 3], 0.0, 0.0);
            for &(y, sy) in row {
                for &(x, sx) in column {
                    let (i, share) = ((y * width + x) * 4, sx * sy);
                    let a = shape[i] as f32 * share;
                    (0..3).for_each(|k| {
                        sum[k] += colour[i + k] as f32 * a;
                        plain[k] += colour[i + k] as f32 * share;
                    });
                    alpha += a;
                    area += share;
                }
            }
            let c = if alpha > 0.0 { sum.map(|s| s / alpha) } else { plain.map(|s| s / area) };
            colours.extend_from_slice(&[c[0].round() as u8, c[1].round() as u8, c[2].round() as u8, 255]);
            let a = (alpha / area).round() as u8;
            shapes.extend_from_slice(&[a, a, a, 255]);
        }
    }
    (colours, shapes)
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
    fn darkening_keeps_each_channel_apart() {
        assert_eq!(darkened(0xffff), (10 << 11) | (22 << 5) | 10);
        assert_eq!(darkened(0x0821), 0);
        assert_eq!(crate::render::renderer::shadow_alpha(0xffff, darkened(0xffff)), 160);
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
    fn a_reduced_picture_averages_what_it_covers() {
        // Red and transparent (its colour not counted), over two blues.
        let colour = [[0, 0, 255, 255], [0, 200, 0, 255], [100, 0, 0, 255], [200, 0, 0, 255]].concat();
        let shape = [[255; 4], [0, 0, 0, 255], [255; 4], [255; 4]].concat();
        let (c, s) = resized(&colour, &shape, (2, 2), (1, 2));
        assert_eq!(c, [0, 0, 255, 255, 150, 0, 0, 255]);
        assert_eq!(s, [128, 128, 128, 255, 255, 255, 255, 255]);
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
