//! cursor.rs: the game's mouse cursor, shown as the Mac's own (hardware) cursor.
//!
//! The game draws its cursor itself, into its 640x480 picture: a frame of the sprite set
//! mouse.spr (17 frames, in Game/dat/common/sprite.dat), which load_interface_sprites
//! (f_0045a190) keeps at MOUSE_SPRITES. Some 20 places draw one with draw_sprite_frame
//! (f_0041b920) at the mouse position the game keeps at MOUSE_X/MOUSE_Y: the pointer with its
//! corner there, the battle cursors centred on it, the frame picked by what's under the mouse
//! (in attack mode by the hit chance, it seems). Drawn into the picture, the cursor reaches the
//! screen a frame or two after the mouse moved, and feels laggy.
//!
//! **Hardware cursor** (the default in the window): draw_sprite_frame is a replacement hook
//! (Source/Native/hooks.txt). A call that draws from mouse.spr over the mouse point is not drawn;
//! the frame and where it sits relative to the mouse are kept. At each flip the frames kept
//! since the last one become one picture with its hotspot (the mouse point), sent to the window
//! (window.rs) when it changed; macOS then moves it with the mouse at once. A flip with no
//! cursor drawn, or a picture put straight on the screen (videos, the loading screen), hides it.
//! Whatever frame the game picks, it's shown: nothing here knows the cursor kinds.
//!
//! **Software cursor**, the game's own, in deterministic and background runs (so the tests'
//! pictures stay as they were) and with --software-cursor. --hardware-cursor forces the Mac's
//! even there, for tests.
//!
//! --trace-cursor prints each new way the cursor is drawn once (caller, frame, size, position
//! relative to the mouse) and each change of the Mac's cursor (size, hotspot, or hidden). --check-cursor (with the software cursor) checks this file's decoding
//! against the game's own drawing: before each cursor draw it works out what the game will
//! draw, and at the flip compares that with the picture.

use bridge::raw::{Cpu, rd16, rd32};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// `draw_sprite_frame` (thiscall: the set; x, y, frame, source rectangle or 0).
const DRAW_SPRITE_FRAME: u32 = 0x0041_b920;
/// Where load_interface_sprites keeps the mouse.spr sprite set (0 before it's loaded).
const MOUSE_SPRITES: u32 = 0x0065_1b4c;
/// The mouse position the game draws its cursor at (picture pixels).
const MOUSE_X: u32 = 0x0053_58b4;
const MOUSE_Y: u32 = 0x0053_58b8;
/// Where draw_sprite_frame draws: the picture's address and bytes per row, and the clip
/// rectangle (left, top, right, bottom; right and bottom included).
const TARGET_PIXELS: u32 = 0x0054_c150;
const TARGET_PITCH: u32 = 0x0054_c14c;
const CLIP: u32 = 0x0054_c170;

/// The Mac's cursor shows the game's (main.rs sets it: not with --deterministic, --background
/// or --software-cursor).
pub static HARDWARE: AtomicBool = AtomicBool::new(false);
/// --trace-cursor, --check-cursor (main.rs).
pub static TRACE: AtomicBool = AtomicBool::new(false);
pub static CHECK: AtomicBool = AtomicBool::new(false);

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
/// bits), a "plain" flag (0x8000) and height (high 16 bits); `data`: where its pixels start;
/// `rd`: reads a 16-bit word.
/// - Plain frames: a key color, a word that is 0 when the key color is transparent, then every
///   pixel, row by row.
/// - The others are compressed, row by row: a row's length in words (counting itself), then
///   codes up to a 0: below 0x8000 skip that many pixels (transparent); 0x8000-0xbfff the next
///   word's color, (code & 0x3fff) times; from 0xc000 (code & 0x3fff) pixels as they are.
pub fn decode_frame(dims: u32, data: u32, rd: impl Fn(u32) -> u16) -> Frame {
    let (width, height) = ((dims & 0x7fff) as usize, (dims >> 16) as usize);
    let mut pixels = vec![None; width * height];
    if dims & 0x8000 != 0 {
        let (key, keyed) = (rd(data), rd(data + 2) == 0);
        for (i, p) in pixels.iter_mut().enumerate() {
            let v = rd(data + 4 + 2 * i as u32);
            *p = if keyed && v == key { None } else { Some(v) };
        }
        return Frame { width, height, pixels };
    }
    let mut row_start = data;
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

/// A frame of a sprite set in guest memory: its table (set + 0xc) has 8 bytes per frame, where
/// its pixels start (from set + 0x10) and its dims. None for a frame it doesn't have.
pub fn guest_frame(set: u32, frame: u32) -> Option<Frame> {
    if frame >= rd32(set + 8) {
        return None;
    }
    let entry = rd32(set + 0xc) + 8 * frame;
    Some(decode_frame(rd32(entry + 4), rd32(set + 0x10) + rd32(entry), rd16))
}

/// The frames drawn as the cursor since the last flip: (frame, x and y relative to the mouse).
struct Drawn {
    set: u32,
    frames: Vec<(Frame, i32, i32)>,
}

struct State {
    /// The (caller, frame, x - mouse x, y - mouse y) already printed (--trace-cursor).
    seen: BTreeSet<(u32, u32, i32, i32)>,
    drawn: Drawn,
    /// What the window shows now (None: no cursor).
    shown: Option<Picture>,
    /// --check-cursor: the pixels the game is expected to draw (address, value) for the draws
    /// since the last flip, and the counts so far (draws, pixels, pixels that differed).
    expected: Vec<(u32, u16)>,
    checked: (u64, u64, u64),
    /// Flips so far (the frame numbers of the trace lines), and frames with differences
    /// reported (--check-cursor; the first 10 are printed).
    flips: u64,
    reported: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    seen: BTreeSet::new(),
    drawn: Drawn { set: 0, frames: Vec::new() },
    shown: None,
    expected: Vec::new(),
    checked: (0, 0, 0),
    flips: 0,
    reported: 0,
});

/// draw_sprite_frame (f_0041b920), thiscall: ecx = the sprite set; x, y, frame, then a clip
/// pointer or 0; ret 0x10. Returns true if it took the call (the hardware cursor's frames).
pub fn draw_sprite_frame(c: &mut Cpu) -> bool {
    let set = c.ecx;
    if set == 0 || set != rd32(MOUSE_SPRITES) {
        return false;
    }
    let (x, y, frame, clip) = (rd32(c.esp + 4) as i32, rd32(c.esp + 8) as i32, rd32(c.esp + 12), rd32(c.esp + 16));
    let (dx, dy) = (x - rd32(MOUSE_X) as i32, y - rd32(MOUSE_Y) as i32);
    let mut s = STATE.lock().unwrap();
    if TRACE.load(Ordering::Relaxed) {
        let caller = rd32(c.esp);
        if s.seen.insert((caller, frame, dx, dy)) {
            let size = guest_frame(set, frame).map(|f| (f.width, f.height)).unwrap_or((0, 0));
            eprintln!("gorky17: cursor: frame {frame} ({}x{}) at mouse {dx:+},{dy:+} from {caller:#x}", size.0, size.1);
        }
    }
    // Only whole frames over the mouse point are the cursor (a part of a frame, with a clip
    // pointer, or one drawn elsewhere is left to the game).
    let Some(f) = (if clip == 0 { guest_frame(set, frame) } else { None }) else {
        return false;
    };
    if dx > 0 || dy > 0 || -dx >= f.width as i32 || -dy >= f.height as i32 {
        return false;
    }
    if CHECK.load(Ordering::Relaxed) {
        expect_drawing(&mut s, &f, x, y);
    }
    if !hardware() {
        // The game draws it; over a wide frame's scaled panel, the panel's layer gets a hole.
        drop(s);
        return crate::widescreen::draw_over_panel(c, DRAW_SPRITE_FRAME, 4);
    }
    s.drawn.set = set;
    s.drawn.frames.push((f, dx, dy));
    c.esp += 4 + 0x10;
    true
}

/// --check-cursor: what the game's drawing of `f` at x, y will leave in its picture (clipped as
/// it clips), from the picture as it is now.
fn expect_drawing(s: &mut State, f: &Frame, x: i32, y: i32) {
    let (pixels, pitch) = (rd32(TARGET_PIXELS), rd32(TARGET_PITCH));
    let (left, top, right, bottom) = (rd32(CLIP) as i32, rd32(CLIP + 4) as i32, rd32(CLIP + 8) as i32, rd32(CLIP + 12) as i32);
    s.checked.0 += 1;
    for fy in 0..f.height as i32 {
        for fx in 0..f.width as i32 {
            let (px, py) = (x + fx, y + fy);
            if px < left || px > right || py < top || py > bottom {
                continue;
            }
            let at = pixels.wrapping_add(py as u32 * pitch + 2 * px as u32);
            let value = f.pixels[(fy * f.width as i32 + fx) as usize].unwrap_or_else(|| rd16(at));
            s.expected.push((at, value));
        }
    }
}

/// The frames kept since the last flip as one picture: as large as all of them together, the
/// later ones over the earlier ones, the mouse point at the hotspot.
fn compose(frames: &[(Frame, i32, i32)]) -> Option<Picture> {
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
    if CHECK.load(Ordering::Relaxed) {
        let expected = std::mem::take(&mut s.expected);
        let wrong: Vec<&(u32, u16)> = expected.iter().filter(|(at, v)| rd16(*at) != *v).collect();
        if let Some((at, v)) = wrong.first() {
            // Where (picture x, y, from the target's address and pitch), for the first few.
            s.reported += 1;
            if s.reported <= 10 {
                let (base, pitch) = (rd32(TARGET_PIXELS), rd32(TARGET_PITCH));
                let off = at.wrapping_sub(base);
                eprintln!("gorky17: cursor check: frame {}: {} of {} pixels differ, first at {},{}: expected {v:#06x}, drawn {:#06x}", s.flips, wrong.len(), expected.len(), off % pitch / 2, off / pitch, rd16(*at));
            }
        }
        s.checked.1 += expected.len() as u64;
        s.checked.2 += wrong.len() as u64;
    }
    if !hardware() {
        return;
    }
    let frames = std::mem::take(&mut s.drawn.frames);
    let picture = compose(&frames);
    show(&mut s, picture);
}

/// A picture went straight onto the screen (ddraw.rs: videos, the loading screen): the game
/// draws no cursor there.
pub fn screen_shown() {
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
        crate::window::request(crate::window::Request::Cursor(picture));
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
        let f = decode_frame(4 | 2 << 16, 0, reader(&rows));
        assert_eq!(f.pixels, [None, Some(0x1234), Some(0x1234), Some(0xabcd), Some(0x0f0f), None, None, None]);
        // Plain 2x2 with key color 7 transparent; with the second word not 0, nothing is.
        let keyed = [7, 0, 7, 1, 2, 7];
        assert_eq!(decode_frame(2 | 0x8000 | 2 << 16, 0, reader(&keyed)).pixels, [None, Some(1), Some(2), None]);
        let opaque = [7, 1, 7, 1, 2, 7];
        assert_eq!(decode_frame(2 | 0x8000 | 2 << 16, 0, reader(&opaque)).pixels, [Some(7), Some(1), Some(2), Some(7)]);
    }

    #[test]
    fn mouse_sprites_decode_from_the_game_files() {
        // mouse.spr in Game/dat/common/sprite.dat: a directory (16 bytes, then 160 per file:
        // offset, size, file time, name), the file: "spr1", 0, frame count, then the frame
        // table (offset from the file's start, dims), as load_sprite_set keeps it in memory.
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Game/dat/common/sprite.dat");
        let Ok(dat) = std::fs::read(path) else {
            eprintln!("skipped: no {path}");
            return;
        };
        let name = dat.windows(10).position(|w| w == b"mouse.spr\0").expect("mouse.spr in the archive");
        let word = |a: usize| u32::from_le_bytes(dat[a..a + 4].try_into().unwrap());
        let (start, size) = (word(name - 16) as usize, word(name - 12) as usize);
        let spr = &dat[start..start + size];
        let sword = |a: usize| u32::from_le_bytes(spr[a..a + 4].try_into().unwrap());
        assert_eq!((&spr[0..4], sword(8)), (&b"spr1"[..], 17));
        let rd = |a: u32| u16::from_le_bytes([spr[a as usize], spr[a as usize + 1]]);
        let frames: Vec<Frame> = (0..17).map(|i| decode_frame(sword(0x10 + 8 * i), sword(0xc + 8 * i), rd)).collect();
        let sizes: Vec<(usize, usize)> = frames.iter().map(|f| (f.width, f.height)).collect();
        assert_eq!(sizes[..8], [(32, 26), (45, 45), (34, 29), (36, 23), (39, 44), (32, 36), (24, 24), (45, 45)]);
        assert!(sizes[8..].iter().all(|&s| s == (45, 45)));
        // The pointer: a wedge from its tip at (1, 1) to the bottom right; the corners beside it
        // transparent; 482 of its 832 pixels drawn.
        let at = |x: usize, y: usize| frames[0].pixels[y * 32 + x];
        assert_eq!((at(0, 0).is_some(), at(1, 1).is_some(), at(31, 0).is_some(), at(0, 25).is_some(), at(31, 25).is_some()), (false, true, false, false, true));
        assert_eq!(frames[0].pixels.iter().filter(|p| p.is_some()).count(), 482);
    }

    #[test]
    fn composes_frames_around_the_mouse() {
        let f = |w, h, v| Frame { width: w, height: h, pixels: vec![Some(v); w * h] };
        // A 2x2 at the mouse and a 4x4 centred on it: 4x4, hotspot (2, 2).
        let p = compose(&[(f(4, 4, 1), -2, -2), (f(2, 2, 9), 0, 0)]).unwrap();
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
