//! The mouse cursors drawn anew at `SCALE` times the game's size (`upscale-cursor`; `--no-upscale-cursor` for the game's pixels):
//! small pictures whose edges are steps, which MetalFX and the neural upscaler's models keep. Those that are plain shapes are our
//! own drawings (drawing.rs); the pointer, the hands, and any this file doesn't know are upscaled along their edges (smooth.rs).
//!
//! The Mac's cursor takes them (`at_size`, cursor.rs), and the window where the game draws its cursor itself (`look`, pictures.rs).
//! Each is made once: the upscaled ones take a moment, so all are made on a thread of their own from the launch on (`start`).

mod drawing;
mod smooth;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use crate::platform::mac::cursor::Frame;
use crate::render::paint::{SCALE, pixels, ready};
use crate::render::pictures::{Detail, Look, Ready, frame_key};

/// Those made, by the frame's number and its pixels (`frame_key`).
static MADE: LazyLock<Mutex<HashMap<(Option<u32>, u64), Arc<Ready>>>> = LazyLock::new(Default::default);
const MOST: usize = 64;

/// At the launch: the cursors are made while the menu loads, so that none waits when it is first shown.
pub fn start() {
    if !crate::state().upscale_cursor || !crate::platform::mac::cursor::hardware() {
        return;
    }
    let make = || {
        let file = crate::render::upscale_model::every_picture::archive("common", "sprite.dat").and_then(|mut a| a.read("mouse.spr").ok());
        for (number, frame) in file.and_then(|f| crate::platform::mac::cursor::file_frames(&f)).unwrap_or_default().iter().enumerate() {
            finer(Some(number as u32), frame);
        }
    };
    // Without the thread each is made when it is shown.
    drop(std::thread::Builder::new().name("cursors".into()).spawn(make));
}

/// `frame`, number `number` of the cursor's set (None: several laid together), at `SCALE` times its size.
fn finer(number: Option<u32>, frame: &Frame) -> Arc<Ready> {
    let key = (number, frame_key(frame, false));
    if let Some(made) = MADE.lock().unwrap().get(&key) {
        return made.clone();
    }
    let made = Arc::new(make(number, frame));
    let mut all = MADE.lock().unwrap();
    if all.len() >= MOST {
        all.clear();
    }
    all.insert(key, made.clone());
    made
}

fn make(number: Option<u32>, frame: &Frame) -> Ready {
    let size = (frame.width, frame.height);
    if let Some(drawn) = number.and_then(|n| drawing::draw(n, size)) {
        return drawn;
    }
    let large = (size.0 * SCALE, size.1 * SCALE);
    if (number, size) != drawing::TAKING_HAND {
        return ready(smooth::upscaled(frame), large);
    }
    // The hand without its arrow, then the arrow drawn.
    let hand = |(i, p): (usize, &Option<u16>)| p.filter(|_| i % size.0 >= drawing::ARROW_WIDTH);
    let hand = Frame { width: size.0, height: size.1, pixels: frame.pixels.iter().enumerate().map(hand).collect() };
    let arrow = pixels(size, drawing::arrow);
    ready(smooth::upscaled(&hand).into_iter().zip(arrow).map(|(hand, arrow)| if arrow[3] > 0 { arrow } else { hand }).collect(), large)
}

/// The look of the cursor's `frame` (decoded `f`), for the window. None with `--no-upscale-cursor`.
pub fn look(frame: u32, f: &Arc<Frame>) -> Option<Arc<Look>> {
    let detail = || Detail::drawn(finer(Some(frame), f).as_ref().clone(), (f.width * SCALE, f.height * SCALE));
    crate::state().upscale_cursor.then(|| crate::render::pictures::look(f, || Look::new(f.clone(), false, None, Some(detail()))))
}

/// `frame` at `out` pixels: red, green, blue and alpha, the colours multiplied by it.
pub fn at_size(number: Option<u32>, frame: &Frame, out: (usize, usize)) -> Vec<u8> {
    let made = finer(number, frame);
    let (w, h) = (frame.width * SCALE, frame.height * SCALE);
    let step = (w as f32 / out.0 as f32, h as f32 / out.1 as f32);
    // Each pixel the mean of so many places a side, each between four of ours.
    let taps = step.0.max(step.1).ceil().max(1.0) as usize;
    let value = |x: usize, y: usize| {
        let i = (y.min(h - 1) * w + x.min(w - 1)) * 4;
        let a = made.1[i] as f32 / 255.0;
        [made.0[i + 2] as f32 * a, made.0[i + 1] as f32 * a, made.0[i] as f32 * a, a * 255.0]
    };
    let pixel = |i: usize| {
        let mut sum = [0.0f32; 4];
        for t in 0..taps * taps {
            let place = |pixel: usize, tap: usize, step: f32| (((pixel as f32 + (tap as f32 + 0.5) / taps as f32) * step) - 0.5).max(0.0);
            let (x, y) = (place(i % out.0, t % taps, step.0), place(i / out.0, t / taps, step.1));
            let (left, top, fx, fy) = (x as usize, y as usize, x.fract(), y.fract());
            for (dx, dy, share) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
                let v = value(left + dx, top + dy);
                (0..4).for_each(|c| sum[c] += v[c] * share);
            }
        }
        sum.map(|v| (v / (taps * taps) as f32).round() as u8)
    };
    (0..out.0 * out.1).flat_map(pixel).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crosshair_is_drawn_and_an_unknown_cursor_upscaled() {
        // The drawn ring is where the game's is, whatever the frame's pixels; its middle is empty.
        let frame = |width: usize, height: usize| Frame { width, height, pixels: vec![Some(0x07e0); width * height] };
        let ring = at_size(Some(1), &frame(45, 45), (90, 90));
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&ring[(y * 90 + x) * 4..][..4]).unwrap();
        assert_eq!((at(45, 45)[3], at(10, 34)[3]), (0, 255));
        assert!(at(10, 34)[0] > 150 && at(10, 34)[1] < 40, "red: {:?}", at(10, 34));
        // Of another size it is not the one we know: its own green, enlarged.
        let other = at_size(Some(1), &frame(10, 10), (30, 30));
        assert_eq!(other[(15 * 30 + 15) * 4..][..4], [0, 255, 0, 255]);
    }
}
