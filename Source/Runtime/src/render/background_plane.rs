//! background_plane.rs: the location's background drawn on the GPU from its whole map, upscaled
//! once, instead of the game's blit of the view's part of it into the picture every frame.
//!
//! **The original** (RUNTIME.md, "The location's background"): a location's background is one
//! picture of the whole map (a decoded .jpg, up to 1640 × 480) or a .bkg's pieces (256 × 256,
//! maps up to 2600 × 1916), loaded with the location (`camera_load_background`) and never
//! changed while it lasts. Every frame, in the background's Lock, `camera_draw_background` blits
//! the view's part of it into the picture at the camera's whole-pixel position, and the world
//! objects' sprites are drawn over it on the CPU.
//!
//! **Here** (Direct3D on Metal, MetalFX filter, not zoomed): the hook skips the blit, and the
//! renderer draws the whole map, upscaled by MetalFX once per location and twin size, at the
//! camera's position between pixels (camera.rs' world shift). Guest memory gets the colour
//! mark flipped instead, so the Unlock finds exactly the pixels the sprites wrote and paints
//! only those over the plane. Guest memory then has no background until a Lock reads the twin
//! back, which every Lock that needs the picture does (the twin is marked as lagging behind
//! memory). F1's original look, the Software Renderer, the zoom and the other filters keep the
//! game's blit. `--no-upscale-whole-map` keeps the blit everywhere.

use std::hash::{Hash, Hasher};

use bridge::camera::{Camera, WHOLE_BACKGROUND};
use bridge::Flow;

/// Pixels sampled across a whole picture for its key (a grid this many a side).
const KEY_GRID: i32 = 64;

/// `camera_draw_background`'s hook: the plane, or the game's blit where the plane can't serve.
pub fn draw(camera: Camera) -> Flow {
    if !crate::state().upscale_whole_map || crate::render::original_look::drawing() {
        return Flow::RunOriginal;
    }
    // Zoomed, the game draws the background into the camera's zoom buffer, stretched by the
    // hardware zoom's Blt (zoom.rs); row spans clip the blit in a way not known.
    if camera.drawing_zoomed().get() || camera.row_spans().get() != 0 {
        return Flow::RunOriginal;
    }
    let (w, h) = (camera.map_width().get(), camera.map_height().get());
    if w <= 0 || h <= 0 {
        return Flow::RunOriginal;
    }
    let Some(key) = key(camera, w, h) else { return Flow::RunOriginal };
    let at = [camera.x().get(), camera.y().get()];
    // The blit's clip rectangle: the panel's rows below it are the game's to keep.
    let clip = [camera.clip_left().get(), camera.clip_top().get(), camera.clip_right().get(), camera.clip_bottom().get()];
    let Some(renderer) = crate::state().ddraw.metal.as_mut().filter(|r| r.plane_wanted()) else { return Flow::RunOriginal };
    if renderer.background_plane(key, (w as usize, h as usize), || picture(camera, w, h), at, clip) {
        // The blit's MMX copies leave the x87 stack emptied: so does the plane.
        bridge::emms();
        Flow::Done(())
    } else {
        Flow::RunOriginal
    }
}

/// A key for the background as loaded now: its layout, and pixels sampled across it (a new
/// location can reuse the memory of the last).
fn key(camera: Camera, w: i32, h: i32) -> Option<u64> {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    let kind = camera.background_kind().get();
    (w, h, kind).hash(&mut hash);
    let sample = |p: bridge::renderer::Pixels, hash: &mut std::collections::hash_map::DefaultHasher| p.with_slice(1, |s| s.first().copied()).hash(hash);
    if kind == WHOLE_BACKGROUND {
        let picture = camera.background().get()?;
        for gy in 0..KEY_GRID {
            for gx in 0..KEY_GRID {
                let (x, y) = (gx * (w - 1) / (KEY_GRID - 1), gy * (h - 1) / (KEY_GRID - 1));
                sample(picture.offset(y * w + x), &mut hash);
            }
        }
    } else {
        let (pieces, file) = (camera.background_pieces().get()?, camera.background_file().get()?);
        let count = camera.background_piece_count().get();
        if count <= 0 {
            return None;
        }
        for i in 0..count as u32 {
            let p = pieces.piece(i);
            let (pw, ph, offset) = (p.width().get(), p.height().get(), p.offset().get());
            (p.x().get(), p.y().get(), pw, ph, offset).hash(&mut hash);
            let start = file.bytes(offset as i32);
            for k in 0..8 {
                sample(start.offset((k * (ph - 1) / 7) * pw + k * (pw - 1) / 7), &mut hash);
            }
        }
    }
    Some(hash.finish())
}

/// The whole background's RGB 565 pixels, `w` × `h` (black where no piece lies).
fn picture(camera: Camera, w: i32, h: i32) -> Vec<u16> {
    let (wu, hu) = (w as usize, h as usize);
    let mut out = vec![0u16; wu * hu];
    if camera.background_kind().get() == WHOLE_BACKGROUND {
        if let Some(picture) = camera.background().get() {
            picture.with_slice(wu * hu, |s| out[..s.len()].copy_from_slice(s));
        }
        return out;
    }
    let (Some(pieces), Some(file)) = (camera.background_pieces().get(), camera.background_file().get()) else { return out };
    for i in 0..camera.background_piece_count().get().max(0) as u32 {
        let p = pieces.piece(i);
        let (x, y, pw, ph) = (p.x().get(), p.y().get(), p.width().get(), p.height().get());
        let start = file.bytes(p.offset().get() as i32);
        // The piece's columns inside the map.
        let (x0, x1) = (x.max(0), (x + pw).min(w));
        if x0 >= x1 {
            continue;
        }
        for row in 0..ph {
            let my = y + row;
            if !(0..h).contains(&my) {
                continue;
            }
            let o = my as usize * wu;
            start.offset(row * pw + (x0 - x)).with_slice((x1 - x0) as usize, |s| out[o + x0 as usize..o + x0 as usize + s.len()].copy_from_slice(s));
        }
    }
    out
}
