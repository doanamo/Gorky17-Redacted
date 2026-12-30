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

use std::path::Path;
use std::sync::Mutex;

/// How much larger than the map a picture is.
pub const SCALE: usize = 4;

/// The name of the background loaded last (background_plane.rs, `load`).
static NAME: Mutex<String> = Mutex::new(String::new());

/// The background `name` was loaded.
pub fn background_loaded(name: &[u8]) {
    let name = String::from_utf8_lossy(name);
    // Names are plain file names; anything else stays out of the paths made from them.
    let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "_-'".contains(*c)).collect();
    *NAME.lock().unwrap_or_else(|e| e.into_inner()) = name;
}

/// The picture for the map loaded now (`w` × `h`, its colours `values`), 0xAARRGGBB, `SCALE` times
/// as large each way. None without the option, or where the folder has none.
pub fn picture((w, h): (usize, usize), values: &[u32]) -> Option<Vec<u32>> {
    let folder = crate::state().scenery_pictures.as_ref()?;
    let name = NAME.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let file = folder.join(format!("{name}-{w}x{h}-{SCALE}x.bgra"));
    match std::fs::read(&file) {
        Ok(bytes) if bytes.len() == w * h * SCALE * SCALE * 4 => {
            eprintln!("gorky17: scenery picture {}", file.display());
            return Some(bytes.chunks_exact(4).map(|p| 0xff00_0000 | u32::from_le_bytes([p[0], p[1], p[2], 0])).collect());
        }
        Ok(bytes) => eprintln!("gorky17: warning: {} has {} bytes, not {}", file.display(), bytes.len(), w * h * SCALE * SCALE * 4),
        Err(e) => eprintln!("gorky17: no scenery picture {}: {e}", file.display()),
    }
    write_source(&folder.join(format!("{name}-{w}x{h}.bgra")), values);
    None
}

/// Writes the map's colours to `file`, for the upscaler.
fn write_source(file: &Path, values: &[u32]) {
    let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    match file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, bytes)) {
        Ok(()) => eprintln!("gorky17: the scenery's own colours written to {}", file.display()),
        Err(e) => eprintln!("gorky17: warning: {}: {e}", file.display()),
    }
}
