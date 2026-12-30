//! cursor.rs: the game's mouse cursor, shown as the Mac's own (hardware) cursor.
//!
//! The game draws its cursor itself, into its 640x480 picture: a frame of the sprite set
//! mouse.spr (17 frames, in Game/dat/common/sprite.dat), which load_interface_sprites
//! (f_0045a190) keeps (`MOUSE_SPRITES`). Some 20 places draw one with draw_sprite_frame
//! (f_0041b920) at the mouse position the game keeps (`MOUSE_X`, `MOUSE_Y`): the pointer with its
//! corner there, the battle cursors centred on it, the frame picked by what's under the mouse
//! (in attack mode by the hit chance, it seems). Drawn into the picture, the cursor reaches the
//! screen a frame or two after the mouse moved, and feels laggy.
//!
//! **Hardware cursor** (the default in the window): draw_sprite_frame is a replacement hook
//! (hooks.rs). A call that draws from mouse.spr over the mouse point is not drawn;
//! the frame and where it sits relative to the mouse are kept. At each flip the frames kept
//! since the last one become one picture with its hotspot (the mouse point), sent to the window
//! (window.rs) when it changed; macOS then moves it with the mouse at once. A flip with no
//! cursor drawn, or a picture put straight on the screen (videos, the loading screen), hides it.
//! F2's and F3's pictures of the port's frame get it drawn over them (`draw_over_bgra`), unless
//! Space hid the interface (bare_screen.rs): the cursor stays on the screen then, not in them.
//! Whatever frame the game picks, it's shown: nothing here knows the cursor kinds.
//!
//! **Software cursor**, the game's own, in deterministic and background runs (so the tests'
//! pictures stay as they were) and with --no-mac-cursor. --hardware-cursor forces the Mac's
//! even there, for tests.
//!
//! --trace-cursor prints each new way the cursor is drawn once (caller, frame, size, position
//! relative to the mouse), each frame from which on it is drawn or no longer drawn (`visible`), and
//! each change of the Mac's cursor (size, hotspot, or hidden). --check-cursor (with the software
//! cursor) checks this file's decoding against the game's own drawing: before each cursor draw it
//! works out what the game will draw, and at the flip compares that with the picture.

use bridge::input::{MOUSE_X, MOUSE_Y};
use bridge::interface::MOUSE_SPRITES;
use bridge::sprites::{Rect, SPRITE_CLIP, SPRITE_TARGET, SpriteSet, draw_sprite_frame};
use bridge::{Caller, Flow, Var};
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};

/// The Mac's cursor shows the game's (main.rs sets it: not with --deterministic, --background
/// or --no-mac-cursor).
pub static HARDWARE: AtomicBool = AtomicBool::new(false);
/// --trace-cursor, --check-cursor (main.rs).
pub static TRACE: AtomicBool = AtomicBool::new(false);
pub static CHECK: AtomicBool = AtomicBool::new(false);

/// The cursor was drawn since the last flip, and before that one: the game's as well as the Mac's.
static DRAWN: AtomicBool = AtomicBool::new(false);
static VISIBLE: AtomicBool = AtomicBool::new(false);

/// The player saw the cursor in the last frame. The game draws none in its cutscenes and videos, on the loading screen
/// and in some of its modes, where the mouse lies wherever it was left.
pub fn visible() -> bool {
    VISIBLE.load(Ordering::Relaxed)
}

pub fn hardware() -> bool {
    HARDWARE.load(Ordering::Relaxed)
}

/// A cursor picture in the game's pixels (RGB 565, None where transparent), with the point
/// that is the mouse position.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub hot_x: usize,
    pub hot_y: usize,
    pub pixels: Vec<Option<u16>>,
}

/// A decoded sprite frame.
#[derive(Debug, PartialEq)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Option<u16>>,
}

/// Decodes one frame of a sprite set, as draw_sprite_frame draws it. `dims`: width (low 15
/// bits), a "plain" flag (0x8000) and height (high 16 bits); `rd`: reads the 16-bit word at a
/// byte offset from the frame's data.
/// - Plain frames: a key color, a word that is 0 when the key color is transparent, then every
///   pixel, row by row.
/// - The others are compressed, row by row: a row's length in words (counting itself), then
///   codes up to a 0: below 0x8000 skip that many pixels (transparent); 0x8000-0xbfff the next
///   word's color, (code & 0x3fff) times; from 0xc000 (code & 0x3fff) pixels as they are.
pub fn decode_frame(dims: u32, rd: impl Fn(u32) -> u16) -> Frame {
    let (width, height) = ((dims & 0x7fff) as usize, (dims >> 16) as usize);
    let mut pixels = vec![None; width * height];
    if dims & 0x8000 != 0 {
        let (key, keyed) = (rd(0), rd(2) == 0);
        for (i, p) in pixels.iter_mut().enumerate() {
            let v = rd(4 + 2 * i as u32);
            *p = if keyed && v == key { None } else { Some(v) };
        }
        return Frame { width, height, pixels };
    }
    let mut row_start = 0u32;
    for y in 0..height {
        let row = &mut pixels[y * width..(y + 1) * width];
        let (mut at, mut x) = (row_start + 2, 0usize);
        loop {
            let code = rd(at);
            at += 2;
            let n = (code & 0x3fff) as usize;
            match code {
                0 => break,
                0x0001..=0x7fff => x += code as usize,
                0x8000..=0xbfff => {
                    let color = rd(at);
                    at += 2;
                    for p in row.iter_mut().skip(x).take(n) {
                        *p = Some(color);
                    }
                    x += n;
                }
                _ => {
                    for (i, p) in row.iter_mut().skip(x).take(n).enumerate() {
                        *p = Some(rd(at + 2 * i as u32));
                    }
                    at += 2 * n as u32;
                    x += n;
                }
            }
        }
        row_start += 2 * rd(row_start) as u32;
    }
    Frame { width, height, pixels }
}

/// The frames of a sprite set's file (.spr): "spr1", 0, their count, then each one's data's offset in the file and its
/// dims. None if it is cut short.
pub fn file_frames(spr: &[u8]) -> Option<Vec<Arc<Frame>>> {
    let word = |a: usize| Some(u32::from_le_bytes(spr.get(a..a + 4)?.try_into().ok()?));
    if !spr.starts_with(b"spr1") {
        return None;
    }
    let frame = |i: usize| {
        let data = spr.get(word(0xc + 8 * i)? as usize..)?;
        let rd = |a: u32| data.get(a as usize..a as usize + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        Some(Arc::new(decode_frame(word(0x10 + 8 * i)?, rd)))
    };
    (0..word(8)? as usize).map(frame).collect()
}

/// A frame's data in 16-bit words: plain, its key, flag and pixels; compressed, its rows, each
/// starting with its length in words (`decode_frame`). `rd` as for `decode_frame`.
fn encoded_words(dims: u32, rd: impl Fn(u32) -> u16) -> usize {
    let (width, height) = ((dims & 0x7fff) as usize, (dims >> 16) as usize);
    if dims & 0x8000 != 0 {
        return 2 + width * height;
    }
    (0..height).fold(0usize, |words, _| words + rd(2 * words as u32) as usize)
}

/// The frames decoded so far, by where their data lies in guest memory and their dims: a copy
/// of that data and the frame. The game keeps a sprite set's data unchanged while it is loaded;
/// a set loaded later in the same place is told apart by its data.
static DECODED: LazyLock<Mutex<HashMap<(u32, u32), (Vec<u16>, Arc<Frame>)>>> = LazyLock::new(Default::default);
/// At most this many frames are kept decoded (the interface, cursor and portraits draw some
/// dozens a frame); past it they are all dropped and decoded again as they are drawn.
const MAX_DECODED: usize = 2048;

/// A frame of a sprite set in guest memory, decoded once and kept while its data stays the same.
/// None for a frame it doesn't have.
pub fn guest_frame(set: SpriteSet, frame: u32) -> Option<Arc<Frame>> {
    let (dims, words) = set.frame(frame)?;
    let len = encoded_words(dims, |offset| words.word(offset / 2).get());
    words.as_pixels().with_slice(len, |data| {
        let mut decoded = DECODED.lock().unwrap();
        let place = (words.address(), dims);
        if let Some((kept, f)) = decoded.get(&place)
            && kept.as_slice() == &data[..]
        {
            return Some(f.clone());
        }
        let f = Arc::new(decode_frame(dims, |offset| data.get(offset as usize / 2).copied().unwrap_or(0)));
        if decoded.len() >= MAX_DECODED {
            decoded.clear();
        }
        decoded.insert(place, (data.to_vec(), f.clone()));
        Some(f)
    })
}

/// The frames drawn as the cursor since the last flip: (frame, x and y relative to the mouse).
struct Drawn {
    frames: Vec<(Arc<Frame>, i32, i32)>,
}

struct State {
    /// The (caller, frame, x - mouse x, y - mouse y) already printed (--trace-cursor).
    seen: BTreeSet<(Caller, u32, i32, i32)>,
    drawn: Drawn,
    /// What the window shows now (None: no cursor).
    shown: Option<Picture>,
    /// The last cursor kept was drawn while Space hid the interface: not for F2's and F3's pictures.
    bare: bool,
    /// --check-cursor: the pixels the game is expected to draw (x, y, the pixel, its value) for
    /// the draws since the last flip, and the counts so far (draws, pixels, pixels that differed).
    expected: Vec<(i32, i32, Var<u16>, u16)>,
    checked: (u64, u64, u64),
    /// Flips so far (the frame numbers of the trace lines), and frames with differences
    /// reported (--check-cursor; the first 10 are printed).
    flips: u64,
    reported: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    seen: BTreeSet::new(),
    drawn: Drawn { frames: Vec::new() },
    shown: None,
    bare: false,
    expected: Vec::new(),
    checked: (0, 0, 0),
    flips: 0,
    reported: 0,
});

/// Part of the hook on `draw_sprite_frame` (f_0041b920): takes the call for the hardware
/// cursor's frames, and draws the software cursor over the panel's layer.
pub fn draw(set: SpriteSet, x: i32, y: i32, frame: u32, part: Option<Rect>) -> Flow {
    if MOUSE_SPRITES.get() != Some(set) {
        return Flow::RunOriginal;
    }
    let (dx, dy) = (x - MOUSE_X.get(), y - MOUSE_Y.get());
    let mut s = STATE.lock().unwrap();
    if TRACE.load(Ordering::Relaxed) {
        let caller = bridge::caller();
        if s.seen.insert((caller, frame, dx, dy)) {
            let size = guest_frame(set, frame).map(|f| (f.width, f.height)).unwrap_or((0, 0));
            eprintln!("gorky17: cursor: frame {frame} ({}x{}) at mouse {dx:+},{dy:+} from {caller:#x}", size.0, size.1);
        }
    }
    // Only whole frames over the mouse point are the cursor (a part of a frame, with a clip
    // pointer, or one drawn elsewhere is left to the game).
    let Some(f) = (if part.is_none() { guest_frame(set, frame) } else { None }) else {
        return Flow::RunOriginal;
    };
    if dx > 0 || dy > 0 || -dx >= f.width as i32 || -dy >= f.height as i32 {
        return Flow::RunOriginal;
    }
    DRAWN.store(true, Ordering::Relaxed);
    // Space hid the interface (game/battle/bare_screen.rs): the cursor stays, but F2's and F3's
    // pictures have none. The game's own is left out of the frame they save, the Mac's is not
    // drawn over it (`shown_at`).
    let bare = crate::game::battle::bare_screen::mode_hidden();
    let software = !hardware() || crate::render::original_look::drawing();
    if bare && software && crate::game::menus::comparison_shots::pending() {
        return Flow::Done(());
    }
    if CHECK.load(Ordering::Relaxed) {
        expect_drawing(&mut s, &f, x, y);
    }
    if software {
        // The game draws it (also into a picture in the original's look, render/original_look.rs);
        // in the location's interface pass with its sprites on the GPU the window draws it, as
        // the interface's other sprites (over a wide frame's panel layer too); elsewhere over a
        // wide frame's scaled panel, the panel's layer gets a hole.
        drop(s);
        if crate::render::pictures::draw_interface(set, x, y, frame, part) {
            return Flow::Done(());
        }
        return match crate::game::widescreen::over_panel_with(|| draw_sprite_frame::original(set, x, y, frame, part)) {
            Some(()) => Flow::Done(()),
            None => Flow::RunOriginal,
        };
    }
    s.drawn.frames.push((f, dx, dy));
    s.bare = bare;
    Flow::Done(())
}

/// --check-cursor: what the game's drawing of `f` at x, y will leave in its picture (clipped as
/// it clips), from the picture as it is now.
fn expect_drawing(s: &mut State, f: &Frame, x: i32, y: i32) {
    let clip = SPRITE_CLIP;
    let (left, top, right, bottom) = (clip.left().get(), clip.top().get(), clip.right().get(), clip.bottom().get());
    s.checked.0 += 1;
    for fy in 0..f.height as i32 {
        for fx in 0..f.width as i32 {
            let (px, py) = (x + fx, y + fy);
            if px < left || px > right || py < top || py > bottom {
                continue;
            }
            let Some(at) = SPRITE_TARGET.pixel(px, py) else { continue };
            let value = f.pixels[(fy * f.width as i32 + fx) as usize].unwrap_or_else(|| at.get());
            s.expected.push((px, py, at, value));
        }
    }
}

/// The frames kept since the last flip as one picture: as large as all of them together, the
/// later ones over the earlier ones, the mouse point at the hotspot.
fn compose(frames: &[(Arc<Frame>, i32, i32)]) -> Option<Picture> {
    let left = frames.iter().map(|f| f.1).min()?;
    let top = frames.iter().map(|f| f.2).min()?;
    let right = frames.iter().map(|f| f.1 + f.0.width as i32).max()?;
    let bottom = frames.iter().map(|f| f.2 + f.0.height as i32).max()?;
    let (width, height) = ((right - left) as usize, (bottom - top) as usize);
    let mut pixels = vec![None; width * height];
    for (f, dx, dy) in frames {
        let (ox, oy) = ((dx - left) as usize, (dy - top) as usize);
        for y in 0..f.height {
            for x in 0..f.width {
                if let Some(v) = f.pixels[y * f.width + x] {
                    pixels[(oy + y) * width + ox + x] = Some(v);
                }
            }
        }
    }
    Some(Picture { width, height, hot_x: (-left) as usize, hot_y: (-top) as usize, pixels })
}

/// Flip (ddraw.rs), before the buffers swap: the picture the game drew is finished.
pub fn frame_finished() {
    let mut s = STATE.lock().unwrap();
    s.flips += 1;
    let visible = DRAWN.swap(false, Ordering::Relaxed) && !crate::game::menus::loading::held();
    if VISIBLE.swap(visible, Ordering::Relaxed) != visible && TRACE.load(Ordering::Relaxed) {
        eprintln!("gorky17: cursor {} at frame {}", if visible { "drawn" } else { "no longer drawn" }, s.flips);
    }
    if CHECK.load(Ordering::Relaxed) {
        let expected = std::mem::take(&mut s.expected);
        let wrong: Vec<&(i32, i32, Var<u16>, u16)> = expected.iter().filter(|(_, _, at, v)| at.get() != *v).collect();
        if let Some((x, y, at, v)) = wrong.first() {
            // Where, for the first few.
            s.reported += 1;
            if s.reported <= 10 {
                eprintln!("gorky17: cursor check: frame {}: {} of {} pixels differ, first at {x},{y}: expected {v:#06x}, drawn {:#06x}", s.flips, wrong.len(), expected.len(), at.get());
            }
        }
        s.checked.1 += expected.len() as u64;
        s.checked.2 += wrong.len() as u64;
    }
    if !hardware() {
        return;
    }
    if crate::game::menus::loading::held() {
        // The window still shows the loading screen, which has no cursor.
        s.drawn.frames.clear();
        show(&mut s, None);
        return;
    }
    if crate::render::original_look::drawing() {
        // The original's look shown in the window draws the game's own cursor into its picture:
        // the Mac's is hidden meanwhile (else both showed, the game's a tick behind). A picture
        // drawn only for a screenshot or a fade leaves it as it is.
        if !crate::render::original_look::drawing_twin() {
            s.drawn.frames.clear();
            show(&mut s, None);
        }
        return;
    }
    let frames = std::mem::take(&mut s.drawn.frames);
    let picture = compose(&frames);
    show(&mut s, picture);
}

/// A picture went straight onto the screen (ddraw.rs: videos, the loading screen): the game
/// draws no cursor there.
pub fn screen_shown() {
    DRAWN.store(false, Ordering::Relaxed);
    VISIBLE.store(false, Ordering::Relaxed);
    if hardware() {
        let mut s = STATE.lock().unwrap();
        s.drawn.frames.clear();
        show(&mut s, None);
    }
}

fn show(s: &mut State, picture: Option<Picture>) {
    if s.shown != picture {
        if TRACE.load(Ordering::Relaxed) {
            match &picture {
                Some(p) => eprintln!("gorky17: cursor shown at frame {}: {}x{}, hotspot {},{}", s.flips, p.width, p.height, p.hot_x, p.hot_y),
                None => eprintln!("gorky17: cursor hidden at frame {}", s.flips),
            }
        }
        s.shown = picture.clone();
        crate::platform::mac::window::request(crate::platform::mac::window::Request::Cursor(picture));
    }
}

/// The Mac's cursor where the frame just drawn has it, for F2's and F3's pictures of the port's
/// frame (comparison_shots.rs: the window shows it over the frame, so the frame lacks it): its
/// picture and the game pixel of its top left corner, from the mouse point the frame was drawn
/// with. None with the software cursor (the frame has the game's), when none is shown, or when
/// Space hid the interface.
fn shown_at() -> Option<(Picture, i32, i32)> {
    if !hardware() {
        return None;
    }
    let s = STATE.lock().unwrap();
    let p = s.shown.clone().filter(|_| !s.bare)?;
    let (x, y) = (MOUSE_X.get() - p.hot_x as i32, MOUSE_Y.get() - p.hot_y as i32);
    Some((p, x, y))
}

/// Draws the Mac's cursor (`shown_at`) over `bgra`, a `width` × `height` BGRA 8 picture with the
/// frame at `origin` and `scale` picture pixels per game pixel, as the window draws it (`scale`,
/// or `upscaled` with `upscale-cursor`).
pub fn draw_over_bgra(bgra: &mut [u8], width: usize, height: usize, origin: (f64, f64), scale: f64) {
    let Some((p, x, y)) = shown_at() else { return };
    let upscaled = if crate::state().upscale_cursor { upscaled(&p, scale) } else { None };
    let (pw, ph, rgba) = upscaled.unwrap_or_else(|| self::scale(&p, scale));
    let (left, top) = ((origin.0 + x as f64 * scale).round() as isize, (origin.1 + y as f64 * scale).round() as isize);
    for cy in 0..ph {
        for cx in 0..pw {
            let (px, py) = (left + cx as isize, top + cy as isize);
            if px < 0 || py < 0 || px as usize >= width || py as usize >= height {
                continue;
            }
            // Premultiplied RGBA over the picture's B, G, R.
            let s = &rgba[(cy * pw + cx) * 4..][..4];
            let d = &mut bgra[(py as usize * width + px as usize) * 4..][..3];
            let keep = 255 - s[3] as u32;
            for (d, s) in d.iter_mut().zip([s[2], s[1], s[0]]) {
                *d = (s as u32 + (*d as u32 * keep + 127) / 255).min(255) as u8;
            }
        }
    }
}

/// `draw_over_bgra` for a `width` × 480 RGB 565 picture of the frame at the game's size.
pub fn draw_over_565(picture: &mut [u16], width: usize) {
    let Some((p, x, y)) = shown_at() else { return };
    for cy in 0..p.height {
        for cx in 0..p.width {
            let (px, py) = (x + cx as i32, y + cy as i32);
            if let (Some(v), true) = (p.pixels[cy * p.width + cx], px >= 0 && py >= 0 && (px as usize) < width && (py as usize) < crate::platform::mac::display::HEIGHT) {
                picture[py as usize * width + px as usize] = v;
            }
        }
    }
}

/// --check-cursor's result, printed when the run ends (ddraw.rs, --quit-after-frames).
pub fn print_check() {
    if CHECK.load(Ordering::Relaxed) {
        let (draws, pixels, differ) = STATE.lock().unwrap().checked;
        eprintln!("gorky17: cursor check: {draws} draws, {pixels} pixels, {differ} differ from the game's drawing");
    }
}

/// The picture at `scale` screen pixels per game pixel, as premultiplied RGBA bytes, with its
/// size: each screen pixel the average of the game pixels it covers, by area. At a whole-number
/// scale that is plain enlarging; in between only pixel edges are blended, like the picture's
/// own scaling (display.rs, sharp bilinear).
pub fn scale(p: &Picture, scale: f64) -> (usize, usize, Vec<u8>) {
    let (w, h) = (((p.width as f64 * scale).ceil() as usize).max(1), ((p.height as f64 * scale).ceil() as usize).max(1));
    let rgba: Vec<[f64; 4]> = p
        .pixels
        .iter()
        .map(|v| match v {
            None => [0.0; 4],
            Some(v) => {
                let (r, g, b) = ((v >> 11) & 31, (v >> 5) & 63, v & 31);
                [r as f64 / 31.0, g as f64 / 63.0, b as f64 / 31.0, 1.0]
            }
        })
        .collect();
    // The game pixels a screen pixel's span [i, i+1) / scale covers, with how much of each.
    let spans = |n: usize, size: usize| -> Vec<Vec<(usize, f64)>> {
        (0..n)
            .map(|i| {
                let (a, b) = (i as f64 / scale, (i + 1) as f64 / scale);
                (a.floor() as usize..(b.ceil() as usize).min(size)).map(|k| (k, (b.min(k as f64 + 1.0) - a.max(k as f64)) * scale)).collect()
            })
            .collect()
    };
    let (xs, ys) = (spans(w, p.width), spans(h, p.height));
    let mut out = vec![0u8; w * h * 4];
    for (j, ywt) in ys.iter().enumerate() {
        for (i, xwt) in xs.iter().enumerate() {
            let mut acc = [0.0f64; 4];
            for &(sy, wy) in ywt {
                for &(sx, wx) in xwt {
                    let c = rgba[sy * p.width + sx];
                    for k in 0..4 {
                        acc[k] += c[k] * wx * wy;
                    }
                }
            }
            for k in 0..4 {
                out[(j * w + i) * 4 + k] = (acc[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
    (w, h, out)
}

/// The picture at `scale` screen pixels per game pixel upscaled by MetalFX (`upscale-cursor`),
/// in the same form and size as `scale` gives: its colours spread into the transparent pixels and
/// its shape upscaled into the alpha (`pictures::upscaler_input`), so the outline is smooth with no dark
/// rim. Made once for each picture and scale (the last few kept). None at a scale of 1 or less
/// (nothing to upscale) or if MetalFX can't.
pub fn upscaled(p: &Picture, scale: f64) -> Option<(usize, usize, Vec<u8>)> {
    type Made = (Picture, u64, Option<(usize, usize, Vec<u8>)>);
    static MADE: Mutex<Vec<Made>> = Mutex::new(Vec::new());
    if scale <= 1.0 {
        return None;
    }
    let key = scale.to_bits();
    if let Some((_, _, made)) = MADE.lock().unwrap().iter().find(|(q, k, _)| *k == key && q == p) {
        return made.clone();
    }
    let out = (((p.width as f64 * scale).ceil() as usize).max(1), ((p.height as f64 * scale).ceil() as usize).max(1));
    let frame = Frame { width: p.width, height: p.height, pixels: p.pixels.clone() };
    let words = |bgra: Vec<u8>| bgra.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect::<Vec<u32>>();
    let (colour, shape) = crate::render::pictures::upscaler_input(&frame, false, None);
    let (colour, shape) = (words(colour), words(shape));
    let made = crate::platform::mac::display::upscale_now(&colour, &shape, (p.width, p.height), out).map(|(colour, shape)| {
        // Premultiplied RGBA, the colours (0xAARRGGBB words) by the shape's grey.
        let mut rgba = Vec::with_capacity(out.0 * out.1 * 4);
        for (c, s) in colour.iter().zip(&shape) {
            let a = s & 0xff;
            let k = |v: u32| ((v & 0xff) * a / 255) as u8;
            rgba.extend_from_slice(&[k(c >> 16), k(c >> 8), k(*c), a as u8]);
        }
        (out.0, out.1, rgba)
    });
    let mut kept = MADE.lock().unwrap();
    if kept.len() >= 32 {
        kept.remove(0);
    }
    kept.push((p.clone(), key, made.clone()));
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words as a reader over a byte address, from address 0.
    fn reader(words: &[u16]) -> impl Fn(u32) -> u16 + '_ {
        move |a| words[(a / 2) as usize]
    }

    #[test]
    fn decodes_compressed_and_plain_frames() {
        // 4x2: row 1 skip 1, two of 0x1234, one 0xabcd as is; row 2 one copied, skip 3.
        let rows = [7, 1, 0x8002, 0x1234, 0xc001, 0xabcd, 0, 4, 0xc001, 0x0f0f, 3, 0];
        let f = decode_frame(4 | 2 << 16, reader(&rows));
        assert_eq!(f.pixels, [None, Some(0x1234), Some(0x1234), Some(0xabcd), Some(0x0f0f), None, None, None]);
        // Plain 2x2 with key color 7 transparent; with the second word not 0, nothing is.
        let keyed = [7, 0, 7, 1, 2, 7];
        assert_eq!(decode_frame(2 | 0x8000 | 2 << 16, reader(&keyed)).pixels, [None, Some(1), Some(2), None]);
        let opaque = [7, 1, 7, 1, 2, 7];
        assert_eq!(decode_frame(2 | 0x8000 | 2 << 16, reader(&opaque)).pixels, [Some(7), Some(1), Some(2), Some(7)]);
    }

    #[test]
    fn mouse_sprites_decode_from_the_game_files() {
        // mouse.spr in the game's dat/common/sprite.dat: a directory (16 bytes, then 160 per file:
        // offset, size, file time, name), the file: "spr1", 0, frame count, then the frame
        // table (offset from the file's start, dims), as load_sprite_set keeps it in memory.
        let path = crate::testing::game_folder().join("dat/common/sprite.dat");
        let Ok(dat) = std::fs::read(&path) else {
            eprintln!("skipped: no {}", path.display());
            return;
        };
        let name = dat.windows(10).position(|w| w == b"mouse.spr\0").expect("mouse.spr in the archive");
        let word = |a: usize| u32::from_le_bytes(dat[a..a + 4].try_into().unwrap());
        let (start, size) = (word(name - 16) as usize, word(name - 12) as usize);
        let spr = &dat[start..start + size];
        let frames = file_frames(spr).expect("a sprite set");
        assert_eq!(frames.len(), 17);
        let sizes: Vec<(usize, usize)> = frames.iter().map(|f| (f.width, f.height)).collect();
        assert_eq!(sizes[..8], [(32, 26), (45, 45), (34, 29), (36, 23), (39, 44), (32, 36), (24, 24), (45, 45)]);
        assert!(sizes[8..].iter().all(|&s| s == (45, 45)));
        // The pointer: a wedge from its tip at (1, 1) to the bottom right; the corners beside it
        // transparent; 482 of its 832 pixels drawn.
        let at = |x: usize, y: usize| frames[0].pixels[y * 32 + x];
        assert_eq!((at(0, 0).is_some(), at(1, 1).is_some(), at(31, 0).is_some(), at(0, 25).is_some(), at(31, 25).is_some()), (false, true, false, false, true));
        assert_eq!(frames[0].pixels.iter().filter(|p| p.is_some()).count(), 482);
        // Upscaled by MetalFX at 3.5: the size `scale` gives, transparent beside the wedge,
        // opaque inside it, with soft edges between (some alpha neither 0 nor 255).
        let f = &frames[0];
        let picture = Picture { width: f.width, height: f.height, hot_x: 1, hot_y: 1, pixels: f.pixels.clone() };
        let Some((w, h, rgba)) = upscaled(&picture, 3.5) else {
            eprintln!("skipped: no MetalFX");
            return;
        };
        assert_eq!((w, h), (scale(&picture, 3.5).0, scale(&picture, 3.5).1));
        let alpha = |x: f64, y: f64| rgba[((y * 3.5) as usize * w + (x * 3.5) as usize) * 4 + 3];
        assert_eq!(alpha(31.5, 0.5), 0);
        assert!(alpha(30.5, 24.5) > 240);
        assert!(rgba.chunks(4).any(|p| p[3] > 40 && p[3] < 215));
    }

    #[test]
    fn composes_frames_around_the_mouse() {
        let f = |w, h, v| Frame { width: w, height: h, pixels: vec![Some(v); w * h] };
        // A 2x2 at the mouse and a 4x4 centred on it: 4x4, hotspot (2, 2).
        let p = compose(&[(f(4, 4, 1).into(), -2, -2), (f(2, 2, 9).into(), 0, 0)]).unwrap();
        assert_eq!((p.width, p.height, p.hot_x, p.hot_y), (4, 4, 2, 2));
        assert_eq!((p.pixels[0], p.pixels[2 * 4 + 2], p.pixels[3 * 4 + 3]), (Some(1), Some(9), Some(9)));
        assert_eq!(compose(&[]), None);
    }

    #[test]
    fn scales_like_the_picture() {
        // White and transparent, 2x1.
        let p = Picture { width: 2, height: 1, hot_x: 0, hot_y: 0, pixels: vec![Some(0xffff), None] };
        // Whole numbers: plain enlarging.
        let (w, h, px) = scale(&p, 2.0);
        assert_eq!((w, h), (4, 2));
        assert_eq!(&px[0..16], &[255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
        // 1.5: the middle screen pixel is half white, half transparent (premultiplied).
        let (w, _, px) = scale(&p, 1.5);
        assert_eq!(w, 3);
        assert_eq!(&px[4..8], &[128, 128, 128, 128]);
        assert_eq!(&px[0..4], &[255, 255, 255, 255]);
    }
}
