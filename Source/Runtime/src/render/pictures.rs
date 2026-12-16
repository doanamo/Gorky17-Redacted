//! Sprite frames drawn again on the GPU at the window's resolution, each upscaled by MetalFX once
//! (Direct3D on Metal). The game draws them on the CPU (`draw_sprite_frame`) into the 640
//! picture, where the window could only magnify their pixels, every frame again.
//!
//! **Which sprites:**
//! - **Portraits**, wherever they are drawn (`draw`; `--no-upscale-portraits` for the game's
//!   own): the portrait sets in `icons\` (`is_portrait`): a hero's four frames (86×90 for
//!   dialogues, 51×70, 39×47 normal and greyed) or a speaker's or monster's one (86×90 or 92×85):
//!   the dialogue's speaker, the battle panel's heroes, the inventory, the popups, the battle
//!   summary, an enemy's card. The items' pictures there have two frames.
//! - **Every other sprite of the location's interface pass** (`draw_interface`; with
//!   `upscale-interface`, `--no-gpu-interface` for the interface painted and upscaled whole): the
//!   panel, its buttons and icons, the popups, the carried item, drawn into the overlay that
//!   lies over the 3D picture (render/renderer.rs, `lock`) or into the scaled panel's own picture.
//!   Only there: in another Lock the GPU may draw over the sprite later, and the window draws
//!   the pictures over the whole frame. A sprite drawn with a part rectangle (x, y, width and
//!   height within the frame: a digit of the segment digits' sheet, a bar partly filled) is
//!   that part, its corner where the game puts the frame's.
//!
//! **Finer small frames:** a hero's 39×47 frames (the battle panel, normal and greyed) are a
//! coarser, separately coloured drawing of the dialogue frame's head. The window draws, in their
//! place, the dialogue frame's part that frames the head as they do (`DETAIL_CROP`, the same
//! for every hero), greyed for the greyed frame as the game greys it (`greyed`), where the
//! window gives the cell at least that part's pixels; below that, the frame itself. The 51×70
//! frame is the dialogue frame cut at its own scale, so it has nothing finer.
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
//! **Drawn again:** the window draws each picture over the interface, under the letters
//! (display.rs, `draw_pictures`): the frame upscaled by MetalFX once for each size drawn,
//! straight to the whole window pixels it covers, and drawn onto them one to one (its colours
//! spread into the transparent pixels first, so the edges take no dark fringe), its shape
//! upscaled as well into its alpha, where the cell's shown pixels lie.
//!
//! **The fade:** the large and 51×70 frames (dialogues, the inventory, the stats and level-up
//! popup, the weapon skills popup) are cut off by their sides and bottom at the shoulders; their
//! alpha fades out over the last `FADE` of the frame's width to each side, so the body melts into
//! what is behind instead of ending in straight edges. The 39×47 heads fill the battle panel's
//! slots and keep theirs.

use bridge::Flow;
use bridge::sprites::{Rect, SPRITE_CLIP, SPRITE_TARGET, SpriteSet, draw_sprite_frame, sprite_shadow_draw};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use crate::platform::mac::cursor::{Frame, guest_frame};

/// The frames of a portrait set, as (width, height): a hero's, then a speaker's or monster's.
const HERO_FRAMES: [(usize, usize); 4] = [(86, 90), (51, 70), (39, 47), (39, 47)];
const ONE_FRAME: [(usize, usize); 2] = [(86, 90), (92, 85)];

/// The part of a hero's dialogue frame (x, y, width, height) the window draws for the 39×47
/// frames: their framing of the head, at 39×47's proportions (fitted to every hero's frames).
const DETAIL_CROP: (usize, usize, usize, usize) = (8, 4, 63, 76);
/// A hero's 39×47 frames: normal and greyed.
const SMALL_FRAME: u32 = 2;
const GREYED_FRAME: u32 = 3;

/// The share of a frame's width over which a faded frame's alpha fades out to each side.
const FADE: f32 = 0.09;

/// Whether a frame `width` × `height` fades out at its sides: the large and 51×70 frames, cut
/// off at the shoulders.
fn fades(width: usize, height: usize) -> bool {
    ONE_FRAME.contains(&(width, height)) || (width, height) == HERO_FRAMES[1]
}

/// On: Direct3D on Metal draws the port's look, not `--no-upscale-portraits`.
fn enabled() -> bool {
    crate::state().upscale_portraits && crate::state().direct3d && !crate::render::original_look::live()
}

/// The interface's other sprites: with the interface upscaled, not `--no-gpu-interface`.
pub(crate) fn interface_enabled() -> bool {
    let s = crate::state();
    s.upscale_interface && s.gpu_interface && s.direct3d && !crate::render::original_look::live()
}

/// Whether the picture drawn into now, the scaled panel's own (`panel`) or the location's
/// interface pass, is drawn without being read (`fonts::panel_unread`,
/// `Renderer::interface_blind`): what is drawn into it only counts as pictures and letters, and
/// the game's own drawing into memory is left out.
pub fn unread(panel: bool) -> bool {
    if panel { crate::render::fonts::panel_unread() } else { crate::state().ddraw.metal.as_ref().is_some_and(|r| r.interface_blind()) }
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
    /// Its pixels and look (`fade`), for the window's upscales.
    pub key: u64,
    /// Its shape fades out at its sides (a large portrait, `fades`).
    pub fade: bool,
    /// A soft shadow's alpha per pixel (`shadow`: its pixels black), else None (opaque where
    /// the frame has a pixel).
    pub alpha: Option<Arc<Vec<u8>>>,
    /// A finer picture of the whole cell (a hero's small frame cut from the dialogue frame),
    /// drawn instead where the window gives the cell at least its pixels.
    pub detail: Option<Arc<Frame>>,
    /// Per pixel of the cell (rows of the frame's width): the window draws it.
    pub shown: Vec<bool>,
    /// Its colours times these (red, green, blue): 1 but for the runtime's own (`draw_own`).
    pub tint: [f32; 3],
    /// When it was drawn among the letters and pictures (`next_order`).
    pub order: u64,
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
    /// Per pixel of the cell: within the clip, what was there before and after the drawing; None
    /// for an interface sprite, which `strip` works out from the picture alone.
    cell: Option<Vec<Option<(u16, u16)>>>,
}

/// The portraits drawn since the renderer last took them, and those drawn into the scaled
/// panel's own picture (`panel_begin`).
static DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());
static PANEL_DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

/// At most this many wait for the renderer: pictures drawn into no twin are dropped past it (a
/// battle's interface pass draws a few dozen).
const MAX_DRAWN: usize = 512;

/// Part of the hook on `draw_sprite_frame` (f_0041b920): a portrait's frame is drawn by the
/// game and noted.
pub fn draw(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) -> Flow {
    if part.is_some() || !enabled() || !is_portrait(set) {
        return Flow::RunOriginal;
    }
    record(set, x, y, frame, part, true)
}

/// Part of the hook on `draw_sprite_frame`, after the portraits, captions and cursor: any other
/// sprite drawn into the location's interface pass or the scaled panel's picture is drawn by
/// the game and noted. Returns whether it took the call.
pub fn draw_interface(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) -> bool {
    if !interface_enabled() {
        return false;
    }
    let pitch = SPRITE_TARGET.pitch().get();
    let Some((panel, _, _)) = SPRITE_TARGET.start().and_then(|s| crate::render::fonts::in_picture(s, pitch)) else {
        return false;
    };
    if !panel && !crate::state().ddraw.metal.as_ref().is_some_and(|r| r.interface_locked()) {
        return false;
    }
    matches!(record(set, x, y, frame, part, false), Flow::Done(()))
}

/// Part of the hook on `sprite_shadow_draw` (f_0041bdb0): a sprite's soft shadow drawn into the
/// location's interface pass or the scaled panel's picture (the panel's weapon icon, a carried
/// item) is drawn by the game and noted as a picture of its own: black, each pixel it darkened
/// with the alpha of that darkening (to 1/2, 5/8 or 3/4), read from the pixels before and after.
/// It darkens the sprites drawn before it, which the window draws, so it must be drawn by the
/// window too, in its place among them. Returns whether it took the call.
pub fn shadow(set: SpriteSet, x: i32, y: i32, frame: u32) -> bool {
    if !interface_enabled() {
        return false;
    }
    let pitch = SPRITE_TARGET.pitch().get();
    let Some(start) = SPRITE_TARGET.start() else { return false };
    let Some((panel, row, column)) = crate::render::fonts::in_picture(start, pitch) else { return false };
    if !panel && !crate::state().ddraw.metal.as_ref().is_some_and(|r| r.interface_locked()) {
        return false;
    }
    if unread(panel) {
        let Some((black, alpha, key)) = shadow_made(set, frame) else { return false };
        let clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get()];
        let picture = Picture {
            x: x + column,
            y: y + 3 + row,
            clip: [clip[0] + column, clip[1] + row, clip[2] + column, clip[3] + row],
            shown: vec![false; black.pixels.len()],
            frame: black,
            key,
            fade: false,
            alpha: Some(alpha),
            detail: None,
            tint: [1.0; 3],
            order: next_order(),
        };
        let mut all = DRAWN.lock().unwrap();
        if all.len() >= MAX_DRAWN {
            all.clear();
        }
        all.push(Drawn { pitch, picture, cell: None });
        return true;
    }
    let Some((dims, _)) = set.frame(frame) else { return false };
    // The only pixels it writes: the frame's own, moved 3 rows down.
    let (width, height, y) = ((dims & 0x7fff) as usize, (dims >> 16) as usize, y + 3);
    let clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get()];
    let before = read_cell(start, pitch, (x, y), (width, height), clip);
    sprite_shadow_draw::original(set, x, y - 3, frame);
    let after = read_cell(start, pitch, (x, y), (width, height), clip);
    let cell: Vec<Option<(u16, u16)>> = before.iter().zip(&after).map(|(&b, &a)| Some((b?, a?))).collect();
    let alpha: Vec<u8> = cell.iter().map(|c| c.filter(|(b, a)| b != a).map_or(0, |(b, a)| darkening(b, a))).collect();
    let pixels = alpha.iter().map(|&a| (a > 0).then_some(0u16)).collect();
    let f = Frame { width, height, pixels };
    let key = frame_key(&f, false) ^ alpha.iter().fold(0u64, |h, &a| (h ^ a as u64).wrapping_mul(0x100_0000_01b3));
    let picture = Picture {
        x: x + column,
        y: y + row,
        clip: [clip[0] + column, clip[1] + row, clip[2] + column, clip[3] + row],
        shown: vec![false; width * height],
        frame: Arc::new(f),
        key,
        fade: false,
        alpha: Some(Arc::new(alpha)),
        detail: None,
        tint: [1.0; 3],
        order: next_order(),
    };
    let mut all = if panel { PANEL_DRAWN.lock().unwrap() } else { DRAWN.lock().unwrap() };
    if all.len() >= MAX_DRAWN {
        all.clear();
    }
    all.push(Drawn { pitch, picture, cell: Some(cell) });
    true
}

/// Whether runtime code drawing into the picture the game draws into now (`SPRITE_TARGET`) hands
/// its pictures to `draw_own` instead of writing them: the location's interface pass or the
/// scaled panel's picture, with the interface's sprites on the GPU.
pub fn own_pictures() -> bool {
    SPRITE_TARGET.start().is_some_and(|start| own_pictures_in(start, SPRITE_TARGET.pitch().get()))
}

/// `own_pictures` for drawing into `start`'s picture (`pitch` bytes a row).
pub fn own_pictures_in(start: bridge::renderer::Pixels, pitch: u32) -> bool {
    if !interface_enabled() {
        return false;
    }
    let Some((panel, _, _)) = crate::render::fonts::in_picture(start, pitch) else { return false };
    panel || crate::state().ddraw.metal.as_ref().is_some_and(|r| r.interface_locked())
}

/// A picture of the runtime's own (a frame it made, kept and named by `frame`'s address; its
/// part `part`: x, y, width, height of the frame, all if None) at `x`, `y` of the picture the
/// game draws sprites into now, within their clip, its colours times `tint`. Nothing is written:
/// the window draws it in its place among the sprites, where nothing drawn later covers it (the
/// cell's pixels noted now, as for a portrait, with nothing drawn between). Only when
/// `own_pictures`.
pub fn draw_own(frame: &Arc<Frame>, part: Option<(usize, usize, usize, usize)>, x: i32, y: i32, tint: [f32; 3]) {
    let Some(start) = SPRITE_TARGET.start() else { return };
    let clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get()];
    draw_own_in(start, SPRITE_TARGET.pitch().get(), clip, frame, part, x, y, tint);
}

/// `draw_own` into `start`'s picture (`pitch` bytes a row), within `clip` (inclusive).
pub fn draw_own_in(start: bridge::renderer::Pixels, pitch: u32, clip: [i32; 4], frame: &Arc<Frame>, part: Option<(usize, usize, usize, usize)>, x: i32, y: i32, tint: [f32; 3]) {
    let Some((panel, row, column)) = crate::render::fonts::in_picture(start, pitch) else { return };
    let part = part.map(|(px, py, pw, ph)| (px, py, pw.min(frame.width.saturating_sub(px)), ph.min(frame.height.saturating_sub(py))));
    let (f, key, _) = prepared(frame.clone(), part, false);
    let cell = (!unread(panel)).then(|| read_cell(start, pitch, (x, y), (f.width, f.height), clip).into_iter().map(|c| c.map(|v| (v, v))).collect());
    let picture = Picture {
        x: x + column,
        y: y + row,
        clip: [clip[0] + column, clip[1] + row, clip[2] + column, clip[3] + row],
        shown: vec![false; f.pixels.len()],
        frame: f,
        key,
        fade: false,
        alpha: None,
        detail: None,
        tint,
        order: next_order(),
    };
    let mut all = if panel { PANEL_DRAWN.lock().unwrap() } else { DRAWN.lock().unwrap() };
    if all.len() >= MAX_DRAWN {
        all.clear();
    }
    all.push(Drawn { pitch, picture, cell });
}

/// The solid rectangles made so far (`fill_rect`), by size and colour.
static FILLS: LazyLock<Mutex<HashMap<(usize, usize, u16), Arc<Frame>>>> = LazyLock::new(Default::default);

/// A picture `width` × `height` of `colour` (`FILLS`), made once.
pub fn solid(width: usize, height: usize, colour: u16) -> Arc<Frame> {
    let mut made = FILLS.lock().unwrap();
    if made.len() >= MAX_PREPARED {
        made.clear();
    }
    made.entry((width, height, colour)).or_insert_with(|| Arc::new(Frame { width, height, pixels: vec![Some(colour); width * height] })).clone()
}

/// Hook on `canvas_fill_rect` (f_004344f0): a rectangle filled into the location's interface pass
/// or the scaled panel's picture with the interface's sprites on the GPU (the cutscene
/// letterbox's bars) is a picture of one colour the window draws (`draw_own_in`), made once
/// for its size; elsewhere the game fills it.
pub fn fill_rect(canvas: bridge::canvas::TextCanvas, x: i32, y: i32, width: i32, height: i32, colour: u32) -> Flow {
    let Some(pixels) = canvas.pixels().get() else { return Flow::RunOriginal };
    let pitch = canvas.pitch().get();
    if canvas.pixel_bytes().get() != 2 || !own_pictures_in(pixels, pitch) {
        return Flow::RunOriginal;
    }
    if width <= 0 || height <= 0 {
        return Flow::Done(());
    }
    let frame = solid(width as usize, height as usize, colour as u16);
    let clip = [canvas.left().get(), canvas.top().get(), canvas.right().get(), canvas.bottom().get()];
    draw_own_in(pixels, pitch, clip, &frame, None, x + canvas.origin_x().get(), y + canvas.origin_y().get(), [1.0; 3]);
    Flow::Done(())
}

/// The soft shadows worked out so far (`shadow_made`), by their decoded frame (kept alive here
/// so its address names it): the black picture, its alpha and key.
static SHADOWS_MADE: LazyLock<Mutex<HashMap<usize, (Arc<Frame>, Arc<Frame>, Arc<Vec<u8>>, u64)>>> = LazyLock::new(Default::default);

/// A scratch picture in guest memory for `shadow_made`, and its size in bytes.
static SHADOW_SCRATCH: Mutex<Option<(bridge::renderer::Pixels, u32)>> = Mutex::new(None);

/// `set`'s `frame`'s soft shadow as a picture, worked out once: the game's shadow drawn into a
/// white scratch picture (`sprite_shadow_draw`, the frame at its corner, so its darkened rows lie
/// 3 lower), each pixel's darkening read as alpha (`darkening`). It depends on the frame's shape
/// alone. The black picture `width` × `height`, its alpha, its key.
fn shadow_made(set: SpriteSet, frame: u32) -> Option<(Arc<Frame>, Arc<Vec<u8>>, u64)> {
    let f = guest_frame(set, frame)?;
    let mut made = SHADOWS_MADE.lock().unwrap();
    if let Some((_, black, alpha, key)) = made.get(&(Arc::as_ptr(&f) as usize)) {
        return Some((black.clone(), alpha.clone(), *key));
    }
    let (width, height) = (f.width, f.height);
    let (pitch, rows) = (2 * width as u32, height + 3);
    let bytes = pitch * rows as u32;
    let scratch = {
        let mut kept = SHADOW_SCRATCH.lock().unwrap();
        if kept.is_none_or(|(_, size)| size < bytes) {
            *kept = bridge::renderer::Pixels::allocate(bytes.max(256 * 256 * 2)).map(|p| (p, bytes.max(256 * 256 * 2)));
        }
        kept.as_ref()?.0
    };
    scratch.with_slice(width * rows, |p| p.fill(0xffff));
    bridge::sprites::with_sprite_target(scratch, pitch, [0, 0, width as i32 - 1, rows as i32 - 1], || sprite_shadow_draw::original(set, 0, 0, frame));
    let after = scratch.bytes(3 * pitch as i32).with_slice(width * height, |p| p.to_vec());
    let alpha: Vec<u8> = after.iter().map(|&a| if a == 0xffff { 0 } else { darkening(0xffff, a) }).collect();
    let black = Arc::new(Frame { width, height, pixels: alpha.iter().map(|&a| (a > 0).then_some(0u16)).collect() });
    let key = frame_key(&black, false) ^ alpha.iter().fold(0u64, |h, &a| (h ^ a as u64).wrapping_mul(0x100_0000_01b3));
    let alpha = Arc::new(alpha);
    if made.len() >= MAX_PREPARED {
        made.clear();
    }
    made.insert(Arc::as_ptr(&f) as usize, (f, black.clone(), alpha.clone(), key));
    Some((black, alpha, key))
}

/// The pictures drawn since the location's interface pass was locked without being read
/// (`blind`), all taken whole: each pixel within its clip and the picture (`columns` ×
/// `rows`) is the window's, which draws them in their order among the letters.
pub fn take_all(drawn: Vec<Drawn>, columns: usize, rows: usize) -> Vec<Picture> {
    drawn
        .into_iter()
        .filter_map(|d| {
            let mut p = d.picture;
            // The cell's part inside the clip and the picture, a row at a time.
            let (w, c) = (p.frame.width as i32, p.clip);
            let (x0, x1) = ((c[0].max(0) - p.x).max(0), ((c[2] + 1).min(columns as i32) - p.x).min(w));
            let (y0, y1) = ((c[1].max(0) - p.y).max(0), ((c[3] + 1).min(rows as i32) - p.y).min(p.frame.height as i32));
            if x0 >= x1 || y0 >= y1 {
                return None;
            }
            for dy in y0..y1 {
                let row = dy as usize * w as usize;
                p.shown[row + x0 as usize..row + x1 as usize].fill(true);
            }
            Some(p)
        })
        .collect()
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

/// Draws `set`'s `frame` at `x`, `y` (`part`: the game's clip, or None) as the game does and
/// notes it, a portrait's look with `portrait`.
///
/// A portrait notes its cell's pixels before and after the drawing: it may be drawn into any
/// picture, over pixels the twin must get back exactly. An interface sprite notes none: under it
/// lies the 3D picture or another sprite the window draws too, so `strip` takes it out by its
/// own colours and gives its pixels back what the Lock left there.
fn record(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>, portrait: bool) -> Flow {
    let Some(f) = guest_frame(set, frame) else { return Flow::RunOriginal };
    let pitch = SPRITE_TARGET.pitch().get();
    let Some((panel, row, column)) = SPRITE_TARGET.start().and_then(|s| crate::render::fonts::in_picture(s, pitch)) else {
        return Flow::RunOriginal;
    };
    let clip = [SPRITE_CLIP.left().get(), SPRITE_CLIP.top().get(), SPRITE_CLIP.right().get(), SPRITE_CLIP.bottom().get()];
    let Some(start) = SPRITE_TARGET.start() else { return Flow::RunOriginal };
    // A part rectangle (x, y, width, height of the frame; a digit of a sheet, a bar partly
    // filled) is drawn with its corner at x, y: the picture is that part.
    let part_rect = part.map(|r| {
        let (px, py) = (r.left().get().max(0) as usize, r.top().get().max(0) as usize);
        let (pw, ph) = (r.right().get().max(0) as usize, r.bottom().get().max(0) as usize);
        (px, py, pw.min(f.width.saturating_sub(px)), ph.min(f.height.saturating_sub(py)))
    });
    let (f, key, fade) = prepared(f, part_rect, portrait);
    let cell = if unread(panel) {
        None
    } else if portrait {
        let before = read_cell(start, pitch, (x, y), (f.width, f.height), clip);
        draw_sprite_frame::original(set, x, y, frame, part);
        let after = read_cell(start, pitch, (x, y), (f.width, f.height), clip);
        Some(before.iter().zip(&after).map(|(&b, &a)| Some((b?, a?))).collect())
    } else {
        draw_sprite_frame::original(set, x, y, frame, part);
        None
    };
    let picture = Picture {
        x: x + column,
        y: y + row,
        clip: [clip[0] + column, clip[1] + row, clip[2] + column, clip[3] + row],
        shown: vec![false; f.pixels.len()],
        frame: f,
        key,
        fade,
        alpha: None,
        detail: if portrait { detail(set, frame, key) } else { None },
        tint: [1.0; 3],
        order: next_order(),
    };
    let mut all = if panel { PANEL_DRAWN.lock().unwrap() } else { DRAWN.lock().unwrap() };
    if all.len() >= MAX_DRAWN {
        all.clear();
    }
    all.push(Drawn { pitch, picture, cell });
    Flow::Done(())
}

/// The pixels of the `width` × `height` cell at `x`, `y` of the picture from `start` (`pitch`
/// bytes a row), None outside `clip` (inclusive), read a row at a time.
fn read_cell(start: bridge::renderer::Pixels, pitch: u32, (x, y): (i32, i32), (width, height): (usize, usize), clip: [i32; 4]) -> Vec<Option<u16>> {
    let mut cell = vec![None; width * height];
    let (x0, x1) = ((clip[0] - x).max(0), (clip[2] + 1 - x).min(width as i32));
    if x0 >= x1 {
        return cell;
    }
    for dy in 0..height as i32 {
        let py = y + dy;
        if py < clip[1] || py > clip[3] {
            continue;
        }
        let row = &mut cell[dy as usize * width..][x0 as usize..x1 as usize];
        start.bytes(py * pitch as i32).offset(x + x0).with_slice(row.len(), |pixels| {
            for (c, &p) in row.iter_mut().zip(pixels.iter()) {
                *c = Some(p);
            }
        });
    }
    cell
}

/// The pictures made so far from decoded frames (`guest_frame`'s, kept alive here so their
/// address names them): by frame, part rectangle and whether it is a portrait, the picture (the
/// part), its key and whether it fades.
static PREPARED: LazyLock<Mutex<HashMap<(usize, Option<(usize, usize, usize, usize)>, bool), (Arc<Frame>, Arc<Frame>, u64, bool)>>> =
    LazyLock::new(Default::default);

/// The picture of decoded `frame`'s part `part` (all of it if None), its key and whether it
/// fades (a `portrait`'s), worked out once.
fn prepared(frame: Arc<Frame>, part: Option<(usize, usize, usize, usize)>, portrait: bool) -> (Arc<Frame>, u64, bool) {
    let mut made = PREPARED.lock().unwrap();
    let name = (Arc::as_ptr(&frame) as usize, part, portrait);
    if let Some((_, f, key, fade)) = made.get(&name) {
        return (f.clone(), *key, *fade);
    }
    let f = match part {
        Some(r) => Arc::new(crop(&frame, r)),
        None => frame.clone(),
    };
    let fade = portrait && fades(f.width, f.height);
    let key = frame_key(&f, fade);
    if made.len() >= MAX_PREPARED {
        made.clear();
    }
    made.insert(name, (frame, f.clone(), key, fade));
    (f, key, fade)
}

/// At most this many pictures are kept made (`PREPARED`); past it they are made again.
const MAX_PREPARED: usize = 2048;

/// A key for `frame`'s size and pixels and its `fade`: a multiply-xorshift hash over three
/// pixels a word (a pixel as its colour with bit 16 set, none as 0). Every sprite drawn is keyed
/// each frame, too often for the standard hasher fed a pixel at a time.
fn frame_key(frame: &Frame, fade: bool) -> u64 {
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

/// The finer pictures made so far, by their frame's key (None: the frame has none).
static DETAILS: Mutex<Vec<(u64, Option<Arc<Frame>>)>> = Mutex::new(Vec::new());

/// The finer picture of `set`'s `frame` (its pixels' `key`), if it is a hero's small one.
fn detail(set: SpriteSet, frame: u32, key: u64) -> Option<Arc<Frame>> {
    if set.frame_count().get() != 4 || !matches!(frame, SMALL_FRAME | GREYED_FRAME) {
        return None;
    }
    let mut made = DETAILS.lock().unwrap();
    if let Some((_, d)) = made.iter().find(|(k, _)| *k == key) {
        return d.clone();
    }
    let d = guest_frame(set, 0).and_then(|large| {
        let cut = crop(&large, DETAIL_CROP);
        if frame == SMALL_FRAME {
            return Some(cut);
        }
        Some(greyed(&cut, &*guest_frame(set, SMALL_FRAME)?, &*guest_frame(set, GREYED_FRAME)?))
    });
    let d = d.map(Arc::new);
    if made.len() >= MAX_DRAWN {
        made.clear();
    }
    made.push((key, d.clone()));
    d
}

/// The part of `frame` at `x`, `y`, `width` × `height` (transparent beyond the frame).
fn crop(frame: &Frame, (x, y, width, height): (usize, usize, usize, usize)) -> Frame {
    let at = |cx: usize, cy: usize| if cx < frame.width && cy < frame.height { frame.pixels[cy * frame.width + cx] } else { None };
    Frame { width, height, pixels: (0..width * height).map(|i| at(x + i % width, y + i / width)).collect() }
}

/// A 565 colour's red, green and blue on 0-255.
fn rgb(c: u16) -> [f32; 3] {
    [((c >> 11) & 31) as f32 * 255.0 / 31.0, ((c >> 5) & 63) as f32 * 255.0 / 63.0, (c & 31) as f32 * 255.0 / 31.0]
}

fn luminance(c: u16) -> f32 {
    let [r, g, b] = rgb(c);
    0.299 * r + 0.587 * g + 0.114 * b
}

/// `picture` greyed as the game greyed `normal` into `grey`: each hero's greyed frame is its
/// normal one's luminance, brightened and its contrast changed by the hero's own amounts, which
/// a line fitted through their pixels gives back (within a few of 255).
fn greyed(picture: &Frame, normal: &Frame, grey: &Frame) -> Frame {
    let pairs: Vec<(f32, f32)> = normal.pixels.iter().zip(&grey.pixels).filter_map(|(n, g)| Some((luminance((*n)?), rgb((*g)?)[1]))).collect();
    let count = pairs.len().max(1) as f32;
    let (mean_x, mean_y) = pairs.iter().fold((0.0, 0.0), |(x, y), (a, b)| (x + a / count, y + b / count));
    let (sxx, sxy) = pairs.iter().fold((0.0, 0.0), |(xx, xy), (a, b)| (xx + (a - mean_x) * (a - mean_x), xy + (a - mean_x) * (b - mean_y)));
    let slope = if sxx > 0.0 { sxy / sxx } else { 1.0 };
    let offset = mean_y - slope * mean_x;
    let shade = |c: u16| {
        let v = (slope * luminance(c) + offset).clamp(0.0, 255.0);
        let (five, six) = ((v * 31.0 / 255.0).round() as u16, (v * 63.0 / 255.0).round() as u16);
        five << 11 | six << 5 | five
    };
    Frame { width: picture.width, height: picture.height, pixels: picture.pixels.iter().map(|p| p.map(shade)).collect() }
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

/// `strip`'s pixels under a later picture's own pixel, as many as the picture has.
static COVERED: Mutex<Vec<bool>> = Mutex::new(Vec::new());

/// A letter taken out of the picture with the pictures (`strip`), in their drawing order: when
/// it was drawn (`next_order`) and the pixels it wrote, each with its place in the picture, what
/// was under it and what it wrote.
pub struct LetterInk {
    pub order: u64,
    pub ink: Vec<(usize, u16, u16)>,
}

/// The next number in the order the game draws letters and pictures in (the window draws them
/// in it).
pub fn next_order() -> u64 {
    static ORDER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    ORDER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Takes the pictures `drawn` and the `letters` out of `picture` (`columns` wide), last drawn
/// first (by `order`); `before` gives a pixel's value at the Lock. Returns the pictures with any
/// of their own pixels shown and, per letter, whether it was taken out. Under a later picture's
/// or letter's own pixel (`covered`) a pixel counts as showing its own: the window draws both,
/// the later one over it.
/// - A portrait or the port's own picture (its cell noted): the cell's pixels that still show
///   what the drawing left are the window's (`shown`), and its own among them get back what
///   was under them.
/// - An interface sprite: its own pixels that show its colour are the window's and get back
///   their value at the Lock. Its transparent pixels are the window's (for its smoothed
///   outline) where, once all are taken out, the picture holds its value at the Lock again:
///   nothing but pictures and letters was drawn there.
/// - A letter, kept or left whole: taken out when each of its pixels shows what it wrote,
///   each getting back what was under it; else it stays in the picture (something else drew
///   over it).
pub fn strip(drawn: Vec<Drawn>, letters: &[LetterInk], picture: &mut [u16], columns: usize, before: impl Fn(usize) -> u16) -> (Vec<Picture>, Vec<bool>) {
    let rows = picture.len() / columns.max(1);
    // Kept between calls, all false outside a call: only the rows reached are cleared.
    let mut covered = COVERED.lock().unwrap();
    covered.resize(picture.len(), false);
    let mut reached = usize::MAX..0;
    // The cell's part inside the clip and the picture (`index`'s bounds): columns and rows.
    let bounds = |p: &Picture| {
        let (w, c) = (p.frame.width as i32, p.clip);
        let (x0, x1) = ((c[0].max(0) - p.x).max(0), ((c[2] + 1).min(columns as i32) - p.x).min(w));
        let (y0, y1) = ((c[1].max(0) - p.y).max(0), ((c[3] + 1).min(rows as i32) - p.y).min(p.frame.height as i32));
        (x0..x1.max(x0), y0..y1.max(y0))
    };
    let mut out = Vec::new();
    let mut intact = vec![false; letters.len()];
    let mut drawn = drawn;
    let mut next_letter = letters.len();
    while !drawn.is_empty() || next_letter > 0 {
        // The later of the last picture and the last letter not taken yet.
        let letter_next = next_letter > 0 && drawn.last().is_none_or(|d| letters[next_letter - 1].order > d.picture.order);
        if letter_next {
            next_letter -= 1;
            let l = &letters[next_letter];
            let shows = |&(i, _, written): &(usize, u16, u16)| i < picture.len() && (picture[i] == written || covered[i]);
            if !l.ink.iter().all(shows) {
                continue;
            }
            intact[next_letter] = true;
            for &(i, under, _) in &l.ink {
                picture[i] = under;
                covered[i] = true;
                let row = i / columns.max(1);
                reached = reached.start.min(row)..reached.end.max(row + 1);
            }
            continue;
        }
        let Some(d) = drawn.pop() else { break };
        let mut p = d.picture;
        let w = p.frame.width;
        let (xs, ys) = bounds(&p);
        let mut any = false;
        // Wholly outside the clip: the range is empty but may start past the frame.
        if xs.is_empty() {
            continue;
        }
        if !ys.is_empty() {
            reached = reached.start.min((p.y + ys.start) as usize)..reached.end.max((p.y + ys.end) as usize);
        }
        for dy in ys {
            let (cells, base) = (dy as usize * w, (p.y + dy) as usize * columns);
            // The row's cells and picture pixels, as slices of one length.
            let (c0, c1) = (cells + xs.start as usize, cells + xs.end as usize);
            let (a0, a1) = (base + (p.x + xs.start) as usize, base + (p.x + xs.end) as usize);
            let (own, shown) = (&p.frame.pixels[c0..c1], &mut p.shown[c0..c1]);
            let (pixels, covers) = (&mut picture[a0..a1], &mut covered[a0..a1]);
            match &d.cell {
                Some(cell) => {
                    for (k, &noted) in cell[c0..c1].iter().enumerate() {
                        let Some((under, after)) = noted else { continue };
                        if pixels[k] == after || (own[k].is_some() && covers[k]) {
                            shown[k] = true;
                            if own[k].is_some() {
                                pixels[k] = under;
                                covers[k] = true;
                                any = true;
                            }
                        }
                    }
                }
                None => {
                    for (k, &o) in own.iter().enumerate() {
                        let Some(colour) = o else { continue };
                        if pixels[k] == colour || covers[k] {
                            shown[k] = true;
                            pixels[k] = before(a0 + k);
                            covers[k] = true;
                            any = true;
                        }
                    }
                }
            }
        }
        if any {
            out.push((p, d.cell.is_none()));
        }
    }
    if !reached.is_empty() {
        covered[reached.start * columns..reached.end * columns].fill(false);
    }
    drop(covered);
    // The interface sprites' transparent pixels.
    for (p, _) in out.iter_mut().filter(|(_, sprite)| *sprite) {
        let w = p.frame.width;
        let (xs, ys) = bounds(p);
        for dy in ys {
            let (cells, base) = (dy as usize * w, (p.y + dy) as usize * columns);
            for dx in xs.clone() {
                let (i, at) = (cells + dx as usize, base + (p.x + dx) as usize);
                if p.frame.pixels[i].is_none() && picture[at] == before(at) {
                    p.shown[i] = true;
                }
            }
        }
    }
    out.reverse();
    (out.into_iter().map(|(p, _)| p).collect(), intact)
}

/// The pictures drawn since a twin's Lock that its Unlock can take out: without the Lock's
/// picture (`before` not read: a length other than `after`'s) the interface sprites stay in it,
/// painted.
pub fn takeable(drawn: Vec<Drawn>, before: &[u16], after: &[u16]) -> Vec<Drawn> {
    if before.len() == after.len() { drawn } else { drawn.into_iter().filter(|d| d.cell.is_some()).collect() }
}

/// After a twin's Unlock took out the pictures drawn since (`new`, `strip`; `before`: guest
/// memory at the Lock, `after`: now, `columns` wide): the pixels written since go from the
/// `kept` ones, a kept one with none of its own pixels left goes, then each new one is kept,
/// replacing one of the same picture in the same place.
pub fn keep(kept: &mut Vec<Picture>, new: Vec<Picture>, before: &[u16], after: &[u16], columns: usize) {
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
    for p in new {
        kept.retain(|k| (k.x, k.y, k.key) != (p.x, p.y, p.key));
        kept.push(p);
    }
}

/// A frame's pixels as the upscaler takes them (BGRA 8, `width` × `height`): the colours, the
/// transparent pixels given the mean of their drawn neighbours (spread a few pixels out, black
/// beyond), and the shape (white where drawn, black elsewhere; with `fade` fading to black over
/// the last `FADE` of its width to each side; a shadow's own `alpha` where drawn).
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

/// The window no longer draws `pictures`' pixels at `x`, `y` of their picture (a hole in the
/// scaled panel's layer, widescreen.rs).
pub fn hide(pictures: &mut [Picture], x: i32, y: i32) {
    for p in pictures {
        let (dx, dy) = (x - p.x, y - p.y);
        if dx >= 0 && dy >= 0 && (dx as usize) < p.frame.width && (dy as usize) < p.frame.height {
            p.shown[dy as usize * p.frame.width + dx as usize] = false;
        }
    }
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
        Picture { x: 1, y: 1, clip: [0, 0, 9, 9], shown: vec![false; width * height], frame, key: 7, fade: false, alpha: None, detail: None, tint: [1.0; 3], order: 0 }
    }

    /// A 2×2 portrait at 1, 1 of a 4×4 picture of 9s, its top right pixel transparent.
    fn drawn() -> (Drawn, Vec<u16>) {
        let p = picture(2, 2, vec![Some(5), None, Some(5), Some(5)]);
        let cell = vec![Some((9, 5)), Some((9, 9)), Some((9, 5)), Some((9, 5))];
        let mut screen = vec![9u16; 16];
        for at in [5, 9, 10] {
            screen[at] = 5;
        }
        (Drawn { pitch: 8, picture: p, cell: Some(cell) }, screen)
    }

    #[test]
    fn a_portrait_is_taken_out_where_nothing_covers_it() {
        let (d, mut screen) = drawn();
        // Something drew over its bottom right pixel.
        screen[10] = 3;
        let kept = strip(vec![d], &[], &mut screen, 4, |_| 9).0;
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

    /// A twin's Unlock of the pictures alone, as `Shown::unlock` (fonts.rs) makes it.
    fn unlock(kept: &mut Vec<Picture>, drawn: Vec<Drawn>, before: &[u16], after: &mut [u16], columns: usize) {
        let drawn = takeable(drawn, before, after);
        let (new, _) = strip(drawn, &[], after, columns, |at| before[at]);
        keep(kept, new, before, after, columns);
    }

    #[test]
    fn a_letter_under_a_later_sprite_is_taken_out_and_one_over_it_too() {
        // A 2×2 sprite of 5s drawn at 1, 1 over a letter's pixels at 5 and 6 (ink 4), then a
        // letter whose pixel 10 (ink 8) lies over the sprite; a third letter at 0 that something
        // drew over (3) stays.
        let mut screen = vec![9u16; 16];
        for at in [5, 6, 9] {
            screen[at] = 5;
        }
        screen[10] = 8;
        screen[0] = 3;
        let under = LetterInk { order: 0, ink: vec![(5, 9, 4), (6, 9, 4)] };
        let mut s = sprite(2, 2, vec![Some(5); 4]);
        s.picture.order = 1;
        let over = LetterInk { order: 2, ink: vec![(10, 5, 8)] };
        let lost = LetterInk { order: 3, ink: vec![(0, 9, 4)] };
        let (kept, intact) = strip(vec![s], &[under, over, lost], &mut screen, 4, |_| 9);
        assert_eq!(intact, vec![true, true, false]);
        assert_eq!(kept[0].shown, vec![true; 4]);
        assert_eq!(screen[0], 3);
        assert!(screen[1..].iter().all(|&p| p == 9));
    }

    /// An interface sprite (no cell noted) of `pixels` at 1, 1 of a 4×4 picture.
    fn sprite(width: usize, height: usize, pixels: Vec<Option<u16>>) -> Drawn {
        Drawn { pitch: 8, picture: picture(width, height, pixels), cell: None }
    }

    #[test]
    fn an_interface_sprite_gives_its_pixels_back_to_the_lock() {
        // The Lock left 9s; the sprite (5s, top right transparent) drawn, then something drew 3
        // over its bottom right pixel.
        let mut screen = vec![9u16; 16];
        for at in [5, 9] {
            screen[at] = 5;
        }
        screen[10] = 3;
        let kept = strip(vec![sprite(2, 2, vec![Some(5), None, Some(5), Some(5)])], &[], &mut screen, 4, |_| 9).0;
        assert_eq!(kept[0].shown, vec![true, true, true, false]);
        assert_eq!(&screen[4..12], &[9, 9, 9, 9, 9, 9, 3, 9]);
    }

    #[test]
    fn a_sprite_under_a_later_one_is_shown_under_it() {
        // A 2×2 of 5s, then a 1×1 of 7 over its top left pixel.
        let mut screen = vec![9u16; 16];
        for at in [6, 9, 10] {
            screen[at] = 5;
        }
        screen[5] = 7;
        let mut top = sprite(1, 1, vec![Some(7)]);
        top.picture.x = 1;
        top.picture.order = 1;
        let kept = strip(vec![sprite(2, 2, vec![Some(5); 4]), top], &[], &mut screen, 4, |_| 9).0;
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].shown, vec![true; 4]);
        assert!(screen.iter().all(|&p| p == 9));
    }

    #[test]
    fn an_unread_pass_takes_each_picture_whole_within_its_clip() {
        // A 2×2 sprite at 1, 1 of a 4×4 picture, its clip the picture's column 2 only; another
        // wholly outside.
        let mut d = sprite(2, 2, vec![Some(5), None, Some(5), Some(5)]);
        d.picture.clip = [2, 0, 2, 3];
        let mut out = sprite(2, 2, vec![Some(5); 4]);
        out.picture.x = 4;
        let taken = take_all(vec![d, out], 4, 4);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].shown, vec![false, true, false, true]);
    }

    #[test]
    fn a_sprite_outside_its_clip_is_left_alone() {
        // A 2×2 sprite at 1, 1 of a 4×4 picture, its clip the picture's last column only.
        let mut screen = vec![9u16; 16];
        let mut d = sprite(2, 2, vec![Some(5); 4]);
        d.picture.clip = [3, 0, 3, 3];
        assert!(strip(vec![d], &[], &mut screen, 4, |_| 9).0.is_empty());
        let mut d = sprite(2, 2, vec![Some(5); 4]);
        d.picture.x = -5;
        assert!(strip(vec![d], &[], &mut screen, 4, |_| 9).0.is_empty());
    }

    #[test]
    fn shown_pixels_make_few_rectangles() {
        let mut p = picture(3, 3, vec![Some(1); 9]);
        p.shown = vec![true, true, true, true, true, true, true, false, true];
        assert_eq!(shown_rects(&p), vec![[0, 0, 3, 2], [0, 2, 1, 3], [2, 2, 3, 3]]);
    }

    #[test]
    fn a_crop_is_transparent_beyond_the_frame() {
        let frame = Frame { width: 2, height: 2, pixels: vec![Some(1), Some(2), Some(3), None] };
        let cut = crop(&frame, (1, 0, 2, 2));
        assert_eq!(cut.pixels, vec![Some(2), None, None, None]);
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
        let picture = Frame { width: 2, height: 1, pixels: vec![Some(0xffff), None] };
        let out = greyed(&picture, &normal, &greyed_by_game);
        assert_eq!(out.pixels, vec![Some(grey(191.5)), None]);
    }

    #[test]
    fn transparent_pixels_take_their_neighbours_colour() {
        let frame = Frame { width: 2, height: 1, pixels: vec![Some(0xf800), None] };
        let (colour, shape) = upscaler_input(&frame, false, None);
        assert_eq!(&colour[4..8], &[0, 0, 255, 255]);
        assert_eq!(&shape, &[255, 255, 255, 255, 0, 0, 0, 255]);
    }

    #[test]
    fn large_portraits_fade_out_at_their_sides() {
        let opaque = |(w, h): (usize, usize)| Frame { width: w, height: h, pixels: vec![Some(0xffff); w * h] };
        let (w, h) = (86, 90);
        let (_, shape) = upscaler_input(&opaque((w, h)), fades(w, h), None);
        let alpha = |x: usize, y: usize| shape[(y * w + x) * 4];
        assert_eq!(alpha(43, 45), 255);
        assert!(alpha(0, 45) < 10 && alpha(43, h - 1) < 10);
        assert!((0..7).all(|x| alpha(x, 45) < alpha(x + 1, 45)));
        assert_eq!(alpha(8, 45), 255);
        let (_, kept) = upscaler_input(&opaque((39, 47)), fades(39, 47), None);
        assert!(kept.chunks(4).all(|p| p[0] == 255));
    }
}
