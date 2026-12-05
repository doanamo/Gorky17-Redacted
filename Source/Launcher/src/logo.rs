//! The game's logo, as its main menu draws it: read at start from the player's own game files,
//! never shipped. The menu draws `gfx_3d\textures\gorky.3df` (the logo) over
//! `gorky-light.3df` (its glow), both in `dat/common/other.dat`.
//!
//! **other.dat** is an archive: a 32-byte header whose first u32 is the number of files, then
//! one 128-byte entry per file: the file's offset and size (u32 each), 8 bytes we don't need and
//! its name (NUL-terminated, Windows separators).
//!
//! **A .3df file** is a 3Dfx Glide texture: four text lines (`3df v1.1`, the format, `lod range:
//! SMALL LARGE`, `aspect ratio: W H`), then for `p8` a palette of 256 entries of 4 bytes
//! (0, R, G, B) and the largest mipmap's indices (LARGE wide, LARGE × H / W high), smaller
//! mipmaps after it. The logo's black (palette entry 0, 0, 0) is transparent: the game draws it
//! keyed. The glow is added to what is under it.

use std::path::Path;

/// A decoded picture: width, height and RGBA pixels.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// The logo and its glow, from the game folder `game`; None when the files aren't there or
/// aren't as expected.
pub fn read(game: &Path) -> Option<(Picture, Picture)> {
    let archive = std::fs::read(game.join("dat/common/other.dat")).ok()?;
    let logo = decode_3df(file(&archive, "gfx_3d\\textures\\gorky.3df")?, true)?;
    let glow = decode_3df(file(&archive, "gfx_3d\\textures\\gorky-light.3df")?, false)?;
    Some((logo, glow))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The file `name` in the archive `data`.
fn file<'a>(data: &'a [u8], name: &str) -> Option<&'a [u8]> {
    const HEADER: usize = 32;
    const ENTRY: usize = 128;
    let count = u32_at(data, 0)? as usize;
    (0..count).find_map(|i| {
        let entry = data.get(HEADER + i * ENTRY..HEADER + (i + 1) * ENTRY)?;
        let field = &entry[16..];
        let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
        if !field[..end].eq_ignore_ascii_case(name.as_bytes()) {
            return None;
        }
        let (start, size) = (u32_at(entry, 0)? as usize, u32_at(entry, 4)? as usize);
        data.get(start..start + size)
    })
}

/// The largest mipmap of a `p8` .3df texture; `keyed`: black is transparent, else the alpha is
/// 0 (added to what is under it, egui's premultiplied colours).
fn decode_3df(data: &[u8], keyed: bool) -> Option<Picture> {
    let mut at = 0;
    let mut lines = Vec::new();
    for _ in 0..4 {
        let end = at + data.get(at..)?.iter().position(|&b| b == b'\n')?;
        lines.push(std::str::from_utf8(&data[at..end]).ok()?.trim());
        at = end + 1;
    }
    if !lines[0].starts_with("3df") || lines[1] != "p8" {
        return None;
    }
    let numbers = |line: &str, prefix: &str| -> Option<(usize, usize)> {
        let mut parts = line.strip_prefix(prefix)?.split_whitespace().map(|n| n.parse::<usize>().ok());
        Some((parts.next()??, parts.next()??))
    };
    let (_, large) = numbers(lines[2], "lod range:")?;
    let (aspect_w, aspect_h) = numbers(lines[3], "aspect ratio:")?;
    let (width, height) = if aspect_w >= aspect_h { (large, large * aspect_h / aspect_w) } else { (large * aspect_w / aspect_h, large) };
    let palette = data.get(at..at + 1024)?;
    let indices = data.get(at + 1024..at + 1024 + width * height)?;
    let mut rgba = Vec::with_capacity(width * height * 4);
    for &i in indices {
        let [_, r, g, b] = palette[i as usize * 4..i as usize * 4 + 4].try_into().ok()?;
        let alpha = if keyed { if (r, g, b) == (0, 0, 0) { 0 } else { 255 } } else { 0 };
        rgba.extend([r, g, b, alpha]);
    }
    Some(Picture { width, height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The player's game files (Game/ in the project), when they are there.
    fn game() -> Option<std::path::PathBuf> {
        let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Game");
        game.join("dat/common/other.dat").exists().then_some(game)
    }

    #[test]
    fn reads_the_logo_from_the_game_files() {
        let Some(game) = game() else { return };
        let (logo, glow) = read(&game).expect("the logo and its glow");
        assert_eq!((logo.width, logo.height, glow.width, glow.height), (256, 128, 128, 64));
        assert!(logo.rgba.chunks(4).any(|p| p[3] == 0) && logo.rgba.chunks(4).any(|p| p[3] == 255), "keyed black, opaque letters");
    }

    #[test]
    fn a_folder_without_the_game_has_no_logo() {
        assert!(read(Path::new("/no/such/folder")).is_none());
    }
}
