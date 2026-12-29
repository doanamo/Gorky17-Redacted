//! screen_copies.rs: the squeeze into a battle and the fades drawn from the finished frame in full
//! colour and at the twins' resolution, instead of from the game's 16-bit 640×480 copy of it (Metal).
//!
//! **The original** copies the screen into its copy buffer (`screen_copy`, `screen_copy_for_fade`)
//! and draws each frame of the transition from it: before a battle each row stretched, its two
//! halves moving apart (`change_location`), elsewhere two pictures mixed (`fade_draw`), first the
//! old one into its grey copy, then that into the new one. The copy is as the screen, RGB 565.
//!
//! **Here** the renderer keeps the frame as the window shows it at each such copy
//! (renderer/screen_copies.rs) and draws the transition from that. The game still works out and
//! writes every frame: its calls say which rows go where and how much of each picture shows.
//!
//! **The game over** fades to the picture in red, then shows a copy of the screen as it was at the
//! fade's end (`game_over_draw`), 16-bit too: 32 reds. Here that is the fade's last frame, drawn
//! again wherever the game drew its copy.
//!
//! With `--no-full-colour`, in the original's looks and on the Software Renderer the game's own
//! pixels are shown.

use std::cell::RefCell;

use bridge::fades::{SQUEEZE_LEFT, SQUEEZE_RIGHT, SQUEEZE_STRETCH, copied_pixel};
use bridge::canvas::{ScreenPicture, TextCanvas};
use bridge::{Flow, caller};

use crate::game::widescreen::{HEIGHT, NARROW, frame_extra, game_over_place, width as surface_width};

/// What the game makes of a picture of its copy buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tint {
    None,
    /// Its brightness, in grey (`grey_row`).
    Grey,
    /// Its brightness, in red alone (`red_row`).
    Red,
}

impl Tint {
    /// A pixel (BGRA 8) in this tint, by the game's weights (screen_copies.metal, `tinted`).
    pub fn of(self, pixel: u32) -> u32 {
        let [b, g, r, a] = pixel.to_le_bytes();
        let light = ((r as u32 * 151 + g as u32 * 76 + b as u32 * 28) / 256) as u8;
        u32::from_le_bytes(match self {
            Tint::None => [b, g, r, a],
            Tint::Grey => [light, light, light, a],
            Tint::Red => [0, 0, light, a],
        })
    }
}

/// One of the squeeze's frames, as the game drew it.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Squeeze {
    /// The game pixel of the copied picture's row at the frame's left edge.
    pub start: f32,
    /// How many of its pixels one of the frame's covers.
    pub step: f32,
    /// Per row, from the top: the picture shows left of the first column and from the second on.
    pub rows: Vec<[u32; 2]>,
}

thread_local! {
    /// The squeeze's frame being drawn, until its Unlock.
    static SQUEEZE: RefCell<Squeeze> = RefCell::default();
}

/// The squeeze's frame drawn since the last call, if any.
pub fn take_squeeze() -> Option<Squeeze> {
    let squeeze = SQUEEZE.take();
    (!squeeze.rows.is_empty()).then_some(squeeze)
}

/// Hook on `stretch_row`: notes a row of the squeeze.
pub fn row_stretched(from: u32, step: u32) -> Flow {
    if caller() == SQUEEZE_STRETCH {
        let width = NARROW + frame_extra();
        SQUEEZE.with_borrow_mut(|s| {
            if s.rows.is_empty() {
                s.start = copied_pixel(from) as f32;
                s.step = step as f32 / 65536.0;
            }
            s.rows.push([0, width]);
        });
    }
    Flow::RunOriginal
}

/// Hook on `copy_pixels_16`: notes how much of the squeeze's row shows at the left or right.
pub fn row_copied(count: i32) -> Flow {
    let from = caller();
    if from == SQUEEZE_LEFT || from == SQUEEZE_RIGHT {
        let (width, count) = (NARROW + frame_extra(), count.max(0) as u32);
        SQUEEZE.with_borrow_mut(|s| {
            if let Some(row) = s.rows.last_mut() {
                if from == SQUEEZE_LEFT { row[0] = count } else { row[1] = width.saturating_sub(count) }
            }
        });
    }
    Flow::RunOriginal
}

/// Hook on `screen_copy_fill`: the game made one of its copies a plain colour.
pub fn filled(picture: u32, colour: u32) -> Flow<u32> {
    if let Some(r) = crate::state().ddraw.metal.as_mut() {
        r.fill_screen_copy(picture as usize, colour as u16);
    }
    Flow::RunOriginal
}

/// The game over's picture is drawn into the locked screen (`canvas`), over all drawn before.
pub fn still_drawn(canvas: TextCanvas, picture: ScreenPicture) {
    let Some(r) = crate::state().ddraw.metal.as_mut().filter(|r| r.has_still()) else { return };
    let (Some(pixels), stride) = (canvas.pixels().get(), canvas.pitch().get() as usize / 2) else { return };
    let (width, frame) = (picture.width().get(), (NARROW + frame_extra()) as i32);
    let (columns, rows) = (surface_width() as usize, HEIGHT as usize);
    if width <= 0 || stride < columns {
        return;
    }
    // The locked screen, `stride` pixels a row.
    let memory = pixels.with_slice(rows * stride, |s| s.chunks_exact(stride).flat_map(|row| &row[..columns]).copied().collect());
    r.still_drawn(memory, game_over_place(width, frame).0, width);
}

/// Hook on `screen_copy_free`: the transition is over.
pub fn freed() {
    SQUEEZE.take();
    if let Some(r) = crate::state().ddraw.metal.as_mut() {
        r.forget_screen_copies();
    }
}
