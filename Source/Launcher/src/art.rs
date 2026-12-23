//! Reads the pictures the launcher is drawn with from the player's game folder: the frames of the
//! game's own menus (`dat/common/sprite.dat`) and the main menu's logo (`dat/common/other.dat`).
//! They are the game's, so they are never kept by the launcher or built into it.
//!
//! Both files are archives: a 32-byte header that starts with the file count, then 128 bytes a
//! file (offset, size, time, name). A sprite set (`.spr`) holds frames of 16-bit RGB 565 pixels,
//! whole or in runs that leave the transparent ones out; the logo is a 3Dfx texture (`.3df`) with
//! a palette of 256 colours.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The largest side a picture may claim: a damaged file must not ask for gigabytes.
const LARGEST: usize = 4096;

/// A picture of premultiplied RGBA pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 4]>,
}

impl Picture {
    fn blank(width: usize, height: usize) -> Picture {
        Picture { width, height, pixels: vec![[0; 4]; width * height] }
    }

    /// The part of the picture at (x, y), `width` × `height`; none when it reaches outside.
    fn crop(&self, x: usize, y: usize, width: usize, height: usize) -> Option<Picture> {
        if x + width > self.width || y + height > self.height {
            return None;
        }
        let rows = (y..y + height).flat_map(|row| &self.pixels[row * self.width + x..][..width]);
        Some(Picture { width, height, pixels: rows.copied().collect() })
    }

    /// Makes a part of the picture transparent.
    fn clear(&mut self, x: usize, y: usize, width: usize, height: usize) {
        for row in y..(y + height).min(self.height) {
            self.pixels[row * self.width..][x..(x + width).min(self.width)].fill([0; 4]);
        }
    }

    /// Copies the `width` × `height` part at `from` over the one at `to`.
    fn copy(&mut self, from: (usize, usize), to: (usize, usize), width: usize, height: usize) {
        if let Some(part) = self.crop(from.0, from.1, width, height) {
            for (row, pixels) in part.pixels.chunks(width).enumerate() {
                self.pixels[(to.1 + row) * self.width + to.0..][..width].copy_from_slice(pixels);
            }
        }
    }
}

/// Every picture the launcher uses.
#[derive(Debug)]
pub struct Art {
    /// The battle summary's frame (the stats and weapon skills popups' look, but wide enough for a
    /// window): its middle transparent, its scroll bar's track and arrows on its right side.
    pub frame: Picture,
    /// The concrete behind the frame's middle, one seamless piece.
    pub concrete: Picture,
    /// The steel line between the frame's rows.
    pub line: Picture,
    /// The bar below the battle summary, with its four screws.
    pub bar: Picture,
    /// The stats popup's name plate, with its four screws.
    pub plate: Picture,
    /// The inside of a message box's button, without the screws.
    pub button: Picture,
    /// The stats popup's thin frame around the portrait, its middle transparent.
    pub inset: Picture,
    /// The scroll bar's handle.
    pub handle: Picture,
    /// A message box's tick slot, and the tick that goes in it at `TICK_AT`.
    pub slot: Picture,
    pub tick: Picture,
    /// The main menu's logo and the soft copy of it that is its glow.
    pub logo: Picture,
    pub logo_glow: Picture,
}

/// Where the tick goes in its slot.
pub const TICK_AT: (usize, usize) = (3, 3);

/// Reads the pictures from the game in `folder`; Err: what is wrong, for the player.
pub fn load(folder: &Path) -> Result<Art, String> {
    let common = folder.join("dat").join("common");
    let mut sprites = Archive::open(&common.join("sprite.dat"))?;
    let raport = sprites.sprite("raport.spr", 0)?;
    let mut frame = part("raport.spr", &raport, 0, 0, 621, 336)?;
    frame.clear(17, 16, 572, 304);
    let rows = [(18, 90), (123, 88), (226, 90)].map(|(y, height)| part("raport.spr", &raport, 20, y, 560, height));
    let [first, second, third] = rows;
    let (stats, message) = (sprites.sprite("herostats.spr", 17)?, sprites.sprite("ebox.spr", 0)?);
    let mut button = part("ebox.spr", &sprites.sprite("ebox.spr", 1)?, 7, 8, 145, 16)?;
    // The lower right screw reaches into this part and cuts off its bright edges: they go on over it
    // to the corner.
    button.copy((137, 14), (141, 14), 4, 2);
    button.copy((144, 11), (144, 13), 1, 2);
    let mut inset = part("herostats.spr", &sprites.sprite("herostats.spr", 18)?, 0, 0, 62, 73)?;
    inset.clear(4, 4, 54, 65);
    let mut other = Archive::open(&common.join("other.dat"))?;
    Ok(Art {
        frame,
        concrete: joined(&[first?, second?, third?], 16),
        line: part("raport.spr", &raport, 20, 114, 560, 8)?,
        bar: part("raport.spr", &raport, 0, 336, 621, 50)?,
        plate: stats,
        button,
        inset,
        handle: sprites.sprite("weaponskill.spr", 1)?,
        slot: part("ebox.spr", &message, 12, 24, 18, 20)?,
        tick: sprites.sprite("ebox.spr", 3)?,
        logo: other.texture("gfx_3d\\textures\\gorky.3df", true)?,
        logo_glow: other.texture("gfx_3d\\textures\\gorky-light.3df", false)?,
    })
}

/// A part of the sprite `name`, or that the sprite is too small to hold it.
fn part(name: &str, picture: &Picture, x: usize, y: usize, width: usize, height: usize) -> Result<Picture, String> {
    picture.crop(x, y, width, height).ok_or_else(|| format!("{name} is not the picture the launcher expects."))
}

/// `rows` (as wide as each other) one below the other, each fading into the next over `overlap`
/// lines, so no edge shows between them.
fn joined(rows: &[Picture], overlap: usize) -> Picture {
    let mut out = rows[0].clone();
    for row in &rows[1..] {
        let start = out.height - overlap;
        for (i, pixel) in row.pixels.iter().enumerate() {
            let y = i / row.width;
            if y >= overlap {
                out.pixels.push(*pixel);
                continue;
            }
            let share = (y + 1) as f32 / (overlap + 1) as f32;
            let under = &mut out.pixels[start * row.width + i];
            *under = std::array::from_fn(|c| (under[c] as f32 * (1.0 - share) + pixel[c] as f32 * share).round() as u8);
        }
        out.height += row.height - overlap;
    }
    out
}

/// One of the game's archives: its files by name, read one at a time (other.dat is large).
struct Archive {
    name: String,
    file: std::fs::File,
    files: HashMap<String, (u32, u32)>,
}

impl Archive {
    fn open(path: &Path) -> Result<Archive, String> {
        let wrong = |what: &dyn std::fmt::Display| format!("Cannot read {}: {what}.", path.display());
        let mut file = std::fs::File::open(path).map_err(|e| wrong(&e))?;
        let mut header = [0; 32];
        file.read_exact(&mut header).map_err(|e| wrong(&e))?;
        let count = u32_at(&header, 0).unwrap_or(0) as u64;
        let mut table = Vec::new();
        (&mut file).take(count * 128).read_to_end(&mut table).map_err(|e| wrong(&e))?;
        if count == 0 || table.len() as u64 != count * 128 {
            return Err(wrong(&"it is not one of the game's archives"));
        }
        let files = table.chunks_exact(128).filter_map(|entry| {
            let name = entry[16..].split(|&b| b == 0).next()?;
            Some((String::from_utf8_lossy(name).to_lowercase(), (u32_at(entry, 0)?, u32_at(entry, 4)?)))
        });
        Ok(Archive { name: path.display().to_string(), files: files.collect(), file })
    }

    fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let &(offset, size) = self.files.get(name).ok_or_else(|| format!("{} holds no {name}.", self.name))?;
        let mut data = Vec::new();
        let read = self.file.seek(SeekFrom::Start(offset.into())).and_then(|_| (&mut self.file).take(size.into()).read_to_end(&mut data));
        match read {
            Ok(length) if length == size as usize => Ok(data),
            Ok(_) => Err(format!("{} is cut short.", self.name)),
            Err(e) => Err(format!("Cannot read {}: {e}.", self.name)),
        }
    }

    fn sprite(&mut self, name: &str, frame: usize) -> Result<Picture, String> {
        let data = self.read(name)?;
        sprite_frame(&data, frame).ok_or_else(|| format!("Cannot read the picture {name} in {}.", self.name))
    }

    fn texture(&mut self, name: &str, keyed: bool) -> Result<Picture, String> {
        let data = self.read(name)?;
        texture(&data, keyed).ok_or_else(|| format!("Cannot read the picture {name} in {}.", self.name))
    }
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// An RGB 565 pixel, opaque.
fn rgb565(value: u16) -> [u8; 4] {
    let part = |shift: u32, most: u32| (((value as u32 >> shift) & most) * 255 / most) as u8;
    [part(11, 31), part(5, 63), part(0, 31), 255]
}

/// A frame of a sprite set: the frame count at 8, then each frame's offset and dimensions (the
/// height in the high half; bit 15 set for whole pixels after a key colour, clear for rows of runs).
fn sprite_frame(data: &[u8], frame: usize) -> Option<Picture> {
    if frame >= u32_at(data, 8)? as usize {
        return None;
    }
    let (start, dims) = (u32_at(data, 12 + 8 * frame)? as usize, u32_at(data, 16 + 8 * frame)?);
    let (width, height) = ((dims & 0x7fff) as usize, (dims >> 16) as usize);
    if width == 0 || height == 0 || width > LARGEST || height > LARGEST {
        return None;
    }
    let mut out = Picture::blank(width, height);
    if dims & 0x8000 != 0 {
        let (key, keyed) = (u16_at(data, start)?, u16_at(data, start + 2)? == 0);
        for (i, pixel) in out.pixels.iter_mut().enumerate() {
            let value = u16_at(data, start + 4 + 2 * i)?;
            if !keyed || value != key {
                *pixel = rgb565(value);
            }
        }
        return Some(out);
    }
    // A row starts with its length in words; then runs: below 0x8000 that many pixels left out, 0
    // ending the row; below 0xc000 one colour repeated; else that many colours.
    let mut row_start = start;
    for row in out.pixels.chunks_exact_mut(width) {
        let (mut at, mut x) = (row_start + 2, 0);
        loop {
            let code = u16_at(data, at)?;
            at += 2;
            let count = (code & 0x3fff) as usize;
            match code {
                0 => break,
                1..0x8000 => x += code as usize,
                0x8000..0xc000 => {
                    let colour = rgb565(u16_at(data, at)?);
                    at += 2;
                    row.iter_mut().skip(x).take(count).for_each(|p| *p = colour);
                    x += count;
                }
                _ => {
                    for i in 0..count {
                        let colour = rgb565(u16_at(data, at + 2 * i)?);
                        if let Some(pixel) = row.get_mut(x + i) {
                            *pixel = colour;
                        }
                    }
                    at += 2 * count;
                    x += count;
                }
            }
        }
        row_start += 2 * u16_at(data, row_start)? as usize;
    }
    Some(out)
}

/// A `.3df` texture's largest picture: four lines of text (`p8` the format, `lod range: SMALL
/// LARGE`, `aspect ratio: W H`), a palette of 256 colours (0, R, G, B) and an index a pixel.
/// `keyed`: its black is transparent, as the game draws the logo.
fn texture(data: &[u8], keyed: bool) -> Option<Picture> {
    let mut lines = data.splitn(5, |&b| b == b'\n');
    let mut line = || std::str::from_utf8(lines.next()?).ok().map(str::trim);
    let (version, format, sizes, aspect) = (line()?, line()?, line()?, line()?);
    if !version.starts_with("3df") || format != "p8" {
        return None;
    }
    let large: usize = sizes.split_whitespace().last()?.parse().ok()?;
    let mut ratio = aspect.strip_prefix("aspect ratio:")?.split_whitespace().map(|n| n.parse::<usize>().ok());
    let (across, down) = (ratio.next()??, ratio.next()??);
    let longest = across.max(down);
    if longest == 0 || large > LARGEST {
        return None;
    }
    let (width, height) = (large * across / longest, large * down / longest);
    let (palette, indices) = lines.next()?.split_at_checked(1024)?;
    let pixels = indices.get(..width * height)?.iter().map(|&index| {
        let colour = &palette[index as usize * 4 + 1..][..3];
        if keyed && colour == [0; 3] { [0; 4] } else { [colour[0], colour[1], colour[2], 255] }
    });
    Some(Picture { width, height, pixels: pixels.collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    fn words(values: &[u16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// A sprite set of one frame, whose data starts at 20.
    fn set(dims: u32, data: &[u16]) -> Vec<u8> {
        let head: Vec<u8> = [0, 0, 1, 20, dims].iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
        [head, words(data)].concat()
    }

    #[test]
    fn decodes_whole_and_run_frames() {
        let whole = set(2 << 16 | 0x8000 | 2, &[0x1234, 0, 0xf800, 0x1234, 0x001f, 0x001f]);
        assert_eq!(sprite_frame(&whole, 0).unwrap().pixels, [RED, [0; 4], BLUE, BLUE]);
        // Row 1: one left out, two red. Row 2: three colours of its own.
        let runs = set(2 << 16 | 3, &[5, 1, 0x8002, 0xf800, 0, 6, 0xc003, 0x001f, 0xf800, 0x001f, 0]);
        assert_eq!(sprite_frame(&runs, 0).unwrap().pixels, [[0; 4], RED, RED, BLUE, RED, BLUE]);
        assert!(sprite_frame(&whole, 1).is_none(), "no such frame");
        assert!(sprite_frame(&runs[..runs.len() - 4], 0).is_none(), "cut short");
    }

    #[test]
    fn decodes_a_texture() {
        let mut data = b"3df v1.1\np8\nlod range: 1 2\naspect ratio: 2 1\n".to_vec();
        let mut palette = [0; 1024];
        palette[5] = 255;
        data.extend(palette);
        data.extend([1, 0, 1]);
        let keyed = texture(&data, true).unwrap();
        assert_eq!((keyed.width, keyed.height, keyed.pixels), (2, 1, vec![RED, [0; 4]]));
        assert_eq!(texture(&data, false).unwrap().pixels[1], [0, 0, 0, 255]);
        assert!(texture(&data[..data.len() - 2], true).is_none(), "cut short");
    }

    #[test]
    fn copies_a_part() {
        let pixels = (0..6).map(|i| [i; 4]).collect();
        let mut picture = Picture { width: 3, height: 2, pixels };
        picture.copy((0, 0), (2, 0), 1, 2);
        assert_eq!(picture.pixels.iter().map(|p| p[0]).collect::<Vec<_>>(), [0, 1, 0, 3, 4, 3]);
    }

    #[test]
    fn joins_rows_without_an_edge() {
        let row = |value: u8| Picture { width: 1, height: 3, pixels: vec![[value; 4]; 3] };
        let out = joined(&[row(0), row(90)], 2);
        assert_eq!((out.height, out.pixels), (4, vec![[0; 4], [30; 4], [60; 4], [90; 4]]));
    }

    #[test]
    fn refuses_a_folder_without_the_pictures() {
        let folder = std::env::temp_dir().join(format!("launcher-art-test-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("dat/common")).unwrap();
        let missing = load(&folder).unwrap_err();
        std::fs::write(folder.join("dat/common/sprite.dat"), [0xff; 64]).unwrap();
        let damaged = load(&folder).unwrap_err();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(missing.contains("sprite.dat") && damaged.contains("not one of the game's archives"), "{missing} {damaged}");
    }
}
