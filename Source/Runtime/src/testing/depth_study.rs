//! `--dump-scenery-depths FOLDER` (a study; changes nothing): where a location's upscaled depths have their edges
//! (render/scenery_depths.rs), over the colours they follow. Saved once the map is made and again once the neural upscaler's picture
//! has taken its place, in tiles of `TILE` game pixels: `NAME-COLUMN-ROW-first.png`, `-finer.png`. The colours are brightened, as much of the scenery is dark; an
//! edge of the upscaled depths is red on its near side, one of the game's own blue. An edge is a step larger than a surface has.

use crate::render::renderer::Texture;
use crate::render::scenery_depths::SURFACE;
use objc2::runtime::ProtocolObject;
use objc2_metal::*;
use std::path::Path;

/// The side of a picture saved, in game pixels.
const TILE: usize = 400;

/// `low`: the game's depths, `size` of them; `fine` and `colours` are the same number of times as large.
pub fn dump(folder: &Path, name: &str, stage: &str, queue: &ProtocolObject<dyn MTLCommandQueue>, colours: &Texture, fine: &Texture, low: &[u16], size: (usize, usize)) {
    let scale = fine.width() / size.0;
    if colours.width() != fine.width() {
        return eprintln!("gorky17: scenery-depths: the colours are {} wide, the depths {}", colours.width(), fine.width());
    }
    if let Err(e) = std::fs::create_dir_all(folder) {
        return eprintln!("gorky17: scenery-depths: can't make {}: {e}", folder.display());
    }
    for top in (0..size.1).step_by(TILE) {
        for left in (0..size.0).step_by(TILE) {
            let (w, h) = (TILE.min(size.0 - left) * scale, TILE.min(size.1 - top) * scale);
            let at = [left * scale, top * scale];
            let (Some(mut picture), Some(depths)) = (read(queue, colours, at, (w, h), 4), read(queue, fine, at, (w, h), 2)) else { return };
            let fine = |x: usize, y: usize| u16::from_le_bytes([depths[(y * w + x) * 2], depths[(y * w + x) * 2 + 1]]);
            let game = |x: usize, y: usize| low[(top + y / scale) * size.0 + left + x / scale];
            // The nearest pixel of a pair a step apart, or none.
            let near = |depth: &dyn Fn(usize, usize) -> u16, x: usize, y: usize| {
                let own = depth(x, y) as i32;
                [(x + 1, y), (x, y + 1), (x.wrapping_sub(1), y), (x, y.wrapping_sub(1))].into_iter().any(|(x, y)| x < w && y < h && depth(x, y) as i32 - own > SURFACE as i32)
            };
            for (i, p) in picture.chunks_exact_mut(4).enumerate() {
                let (x, y) = (i % w, i / w);
                let bright = |v: u8| ((v as f32 / 255.0).sqrt() * 255.0) as u8;
                let shown = if near(&fine, x, y) { [40, 40, 255] } else if near(&game, x, y) { [255, 120, 40] } else { [bright(p[0]), bright(p[1]), bright(p[2])] };
                p[..3].copy_from_slice(&shown);
            }
            let path = folder.join(format!("{name}-{}-{}-{stage}.png", left / TILE, top / TILE));
            if let Err(e) = crate::platform::mac::display::save_png_bgra(&path, &picture, w, h) {
                return eprintln!("gorky17: scenery-depths: can't save {}: {e}", path.display());
            }
        }
    }
    eprintln!("gorky17: scenery-depths: {name}, {stage}: {}x{} at {scale}x in {}", size.0, size.1, folder.display());
}

/// The rectangle of `texture` at `at`, of `bytes` a texel, once the GPU has finished what `queue` has before.
pub fn read(queue: &ProtocolObject<dyn MTLCommandQueue>, texture: &Texture, at: [usize; 2], (w, h): (usize, usize), bytes: usize) -> Option<Vec<u8>> {
    let buffer = queue.device().newBufferWithLength_options(w * h * bytes, MTLResourceOptions::MTLResourceStorageModeShared)?;
    let commands = queue.commandBuffer()?;
    let blit = commands.blitCommandEncoder()?;
    // SAFETY: the rectangle lies in the texture, whose texels have `bytes` bytes; the buffer holds as many.
    unsafe {
        blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
            texture, 0, 0, MTLOrigin { x: at[0], y: at[1], z: 0 }, MTLSize { width: w, height: h, depth: 1 }, &buffer, 0, w * bytes, w * h * bytes,
        );
    }
    blit.endEncoding();
    commands.commit();
    // SAFETY: committed above; then nothing writes the buffer any more.
    unsafe {
        commands.waitUntilCompleted();
        Some(std::slice::from_raw_parts(buffer.contents().as_ptr().cast::<u8>(), w * h * bytes).to_vec())
    }
}
