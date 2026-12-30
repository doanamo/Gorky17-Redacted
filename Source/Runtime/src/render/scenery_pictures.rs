//! scenery_pictures.rs: `--scenery-pictures FOLDER` (a study): the locations' scenery from pictures
//! upscaled outside the game (by a model that redraws them) in place of MetalFX's upscale, to judge
//! one in play: moving, zoomed, characters behind it.
//!
//! For the background `NAME` of W×H map pixels the folder holds `NAME-WxH-4x.bgra`: the whole map
//! `SCALE` times as large, 4 bytes a pixel (blue, green, red, unused), rows top down, nothing else.
//! Where it is missing (or of another size), the map is upscaled as usual and its colours are
//! written to `NAME-WxH.bgra`, in the same format: the port's own (full colour, deblocked), so what
//! the upscaler is given is what MetalFX would be. The depths are cut again along the picture's
//! edges as along MetalFX's; the scenery's fine detail is left out, as the picture has its own.
//!
//! **Animated scenery** (water, lamps: background_plane.rs, `draw_sprite`) likewise, in the map's own
//! folder `NAME-WxH`: a frame of w×h map pixels whose corner lies at map point X, Y is
//! `X_Y-wxh-HASH-4x.bgra` (HASH: of its pixels, `hash`), the fourth byte how much of it covers the
//! map's picture. They are made in place, painted on the map before the upscale, so that they meet
//! it without a seam, and only used with the map's own picture. For that every frame of every animated object is written
//! to `X_Y-wxh-HASH.bgra` when the map is made and has none: the game's 565 values widened, the
//! fourth byte 255, or 0 where transparent.
//!
//! With `--scenery-model` the map's picture is made by the model itself the first time the location
//! loads (nomos/), its animated scenery upscaled as usual. With `--scenery-queue FOLDER` it is made
//! in the background instead, for the maps whose colours the folder holds (`NAME-WxH.bgra`, above).

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::MTLDevice;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::platform::mac::cursor::Frame;
use crate::render::renderer::widen565;

/// How much larger than the map a picture is.
pub const SCALE: usize = 4;

/// The name of the background loaded last (background_plane.rs, `load`).
static NAME: Mutex<String> = Mutex::new(String::new());

/// The folder of the map's animated scenery; none where the map has no picture.
static FRAMES: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The background `name` was loaded.
pub fn background_loaded(name: &[u8]) {
    let name = String::from_utf8_lossy(name);
    // Names are plain file names; anything else stays out of the paths made from them.
    let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "_-'".contains(*c)).collect();
    *NAME.lock().unwrap_or_else(|e| e.into_inner()) = name;
}

/// The game starts: with `--scenery-queue` its folder's maps are queued.
pub fn start_queue() {
    let s = crate::state();
    if let (Some(model), Some(folder)) = (&s.scenery_model, &s.scenery_queue) {
        crate::render::nomos::queue::set_up(model, s.scenery_model_on, &kept(), s.log_scenery_queue);
        crate::render::nomos::queue::add_folder(folder.clone());
    }
}

/// Where the model's pictures are kept.
fn kept() -> PathBuf {
    crate::state().files.saves_folder().join("Cache").join("Scenery")
}

/// The picture for the map loaded now (`w` × `h`, its colours `values`), 0xAARRGGBB, `SCALE` times
/// as large each way. None without the option, or where the folder has none.
pub fn picture(device: &Retained<ProtocolObject<dyn MTLDevice>>, (w, h): (usize, usize), values: &[u32]) -> Option<Vec<u32>> {
    let name = NAME.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let s = crate::state();
    if let Some(model) = s.scenery_model.as_ref() {
        let kept = kept();
        // With a queue no load waits: what it hasn't made yet is upscaled as usual.
        let make = s.scenery_queue.is_none().then_some(s.scenery_model_on);
        return crate::render::nomos::picture(&name, &kept, model, make, device, (w, h), values);
    }
    let folder = s.scenery_pictures.as_ref()?;
    let frames = folder.join(format!("{name}-{w}x{h}"));
    write_frames(&frames);
    *FRAMES.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let file = folder.join(format!("{name}-{w}x{h}-{SCALE}x.bgra"));
    if let Some(bytes) = read(&file, w * h) {
        eprintln!("gorky17: scenery picture {}", file.display());
        *FRAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some(frames);
        return Some(bytes.chunks_exact(4).map(|p| 0xff00_0000 | u32::from_le_bytes([p[0], p[1], p[2], 0])).collect());
    }
    let source = folder.join(format!("{name}-{w}x{h}.bgra"));
    if write(&source, values.iter().copied()) {
        eprintln!("gorky17: no scenery picture {}: the scenery's own colours written to {}", file.display(), source.display());
    }
    None
}

/// The picture for the animated scenery's `frame` with its corner at map point `at`, `SCALE` times
/// as large each way: its colours (4 bytes a pixel) and how much each covers the map (1 byte). None
/// without the option or the file.
pub fn frame_picture(frame: &Frame, at: [i32; 2]) -> Option<(Vec<u8>, Vec<u8>)> {
    crate::state().scenery_pictures.as_ref()?;
    let folder = FRAMES.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let bytes = read(&folder.join(format!("{}-{SCALE}x.bgra", frame_name(frame, at))), frame.width * frame.height)?;
    let shape = bytes.chunks_exact(4).map(|p| p[3]).collect();
    Some((bytes, shape))
}

/// Writes every frame of the location's animated scenery that `folder` doesn't have, hidden and
/// disabled objects' too: any may show later.
fn write_frames(folder: &Path) {
    let mut written = 0;
    for sprite in bridge::world::objects(4096).filter_map(|o| o.as_background_sprite()) {
        let (Some(set), Some(x), Some(y)) = (sprite.sprites().get(), sprite.x().get(), sprite.y().get()) else { continue };
        for index in 0..set.frame_count().get() {
            let Some(frame) = crate::platform::mac::cursor::guest_frame(set, index) else { continue };
            let file = folder.join(format!("{}.bgra", frame_name(&frame, [x.get(), y.get()])));
            if frame.width * frame.height > 0 && !file.exists() {
                written += write(&file, frame.pixels.iter().map(|p| p.map_or(0, |p| 0xff00_0000 | widen565(p)))) as u32;
            }
        }
    }
    if written > 0 {
        eprintln!("gorky17: {written} frames of the animated scenery written to {}", folder.display());
    }
}

/// A frame's file name, without its ending.
fn frame_name(frame: &Frame, at: [i32; 2]) -> String {
    format!("{}_{}-{}x{}-{:016x}", at[0], at[1], frame.width, frame.height, hash(frame))
}

/// FNV-1a over a frame's pixels: the same in every build, unlike the standard hasher's.
fn hash(frame: &Frame) -> u64 {
    frame.pixels.iter().flat_map(|p| p.map_or(0x1_0000, u32::from).to_le_bytes()).fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// The bytes of the picture `file` of `pixels` map pixels, if there and of the right size.
fn read(file: &Path, pixels: usize) -> Option<Vec<u8>> {
    let bytes = std::fs::read(file).ok()?;
    let right = pixels * SCALE * SCALE * 4;
    if bytes.len() != right {
        eprintln!("gorky17: warning: {} has {} bytes, not {right}", file.display(), bytes.len());
        return None;
    }
    Some(bytes)
}

/// Writes `values` (0xAARRGGBB) to `file`, for the upscaler. False if it can't.
fn write(file: &Path, values: impl Iterator<Item = u32>) -> bool {
    let bytes: Vec<u8> = values.flat_map(|v| v.to_le_bytes()).collect();
    let done = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, bytes));
    done.map_err(|e| eprintln!("gorky17: warning: {}: {e}", file.display())).is_ok()
}
