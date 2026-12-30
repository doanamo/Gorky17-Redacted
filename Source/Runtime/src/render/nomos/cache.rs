//! The upscaled pictures kept in `Saves/Cache/Scenery/`, so that a location is upscaled only once.
//!
//! `NAME-WxH-KEY.g17p`: the map's name and size, and `key` of its colours, the model's file and `MADE`. So a
//! picture is made anew where any of them differs, and nothing in the file has to be compared. The file:
//! `MAGIC`, the picture's width and height, each strip's length (4 bytes each), the strips. A strip is
//! `ROWS` rows, packed on its own so that every core takes some: the difference of each value from the one
//! its neighbours foretell, deflated. It loses nothing, and deflate's checksum finds a damaged file.

use super::tiles::ROWS;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAGIC: [u8; 4] = *b"G17P";
/// Raised when the engines or the tiles change the picture made.
const MADE: u64 = 1;
/// Deflate's effort: more saves little here.
const LEVEL: u8 = 1;

fn step(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x100_0000_01b3).rotate_left(23)
}

/// What the pictures depend on whatever the map, the model's file and `MADE`: FNV-1a, eight bytes at a time.
pub fn model_key(model: &[u8]) -> u64 {
    model.as_chunks::<8>().0.iter().map(|b| u64::from_le_bytes(*b)).fold(step(0xcbf2_9ce4_8422_2325, MADE), step)
}

/// The same with the map's colours.
pub fn key(model: u64, values: &[u32]) -> u64 {
    values.iter().fold(model, |h, v| step(h, *v as u64))
}

/// The file in the folder `kept` for the map `name`, `w` × `h`.
pub fn file(kept: &Path, name: &str, (w, h): (usize, usize), key: u64) -> PathBuf {
    kept.join(format!("{name}-{w}x{h}-{key:016x}.g17p"))
}

/// The picture in `file`, `w` × `h`, 0xAARRGGBB. None without the file, or, with a warning, if it is damaged.
pub fn read(file: &Path, (w, h): (usize, usize)) -> Option<Vec<u32>> {
    let bytes = std::fs::read(file).ok()?;
    let picture = unpack(&bytes, (w, h));
    if picture.is_none() {
        eprintln!("gorky17: warning: {} is damaged: made again", file.display());
    }
    picture
}

/// Writes a packed picture to `file`: under another name first, so that a file is whole or not there.
pub fn write(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = file.with_extension("part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, file)
}

/// `picture` (`w` pixels a row) packed, on every core.
pub fn pack(w: usize, picture: &[u32]) -> Vec<u8> {
    let mut strips: Vec<(&[u32], Vec<u8>)> = picture.chunks(ROWS * w).map(|s| (s, Vec::new())).collect();
    each(&mut strips, |(strip, packed)| *packed = pack_strip(w, strip));
    let strips: Vec<Vec<u8>> = strips.into_iter().map(|(_, packed)| packed).collect();
    join((w, picture.len() / w), &strips)
}

/// The strips of a picture of `h` rows.
pub fn strips(h: usize) -> usize {
    h.div_ceil(ROWS)
}

/// The file of a picture `w` × `h` from its packed strips.
pub fn join((w, h): (usize, usize), strips: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend([w, h].into_iter().chain(strips.iter().map(Vec::len)).flat_map(|n| (n as u32).to_le_bytes()));
    strips.iter().for_each(|p| bytes.extend(p));
    bytes
}

pub fn pack_strip(w: usize, strip: &[u32]) -> Vec<u8> {
    let mut differences = Vec::with_capacity(strip.len() * 3);
    for shift in SHIFTS {
        for (y, row) in strip.chunks_exact(w).enumerate() {
            let above = (y > 0).then(|| &strip[(y - 1) * w..][..w]);
            let (mut left, mut corner) = (0, 0);
            for (x, v) in row.iter().enumerate() {
                let (up, v) = (above.map_or(left, |a| part(a[x], shift)), part(*v, shift));
                differences.push(v.wrapping_sub(foretold(left, up, if above.is_some() { corner } else { left })));
                (left, corner) = (v, up);
            }
        }
    }
    miniz_oxide::deflate::compress_to_vec_zlib(&differences, LEVEL)
}

fn unpack(bytes: &[u8], (w, h): (usize, usize)) -> Option<Vec<u32>> {
    let number = |i: usize| Some(u32::from_le_bytes(bytes.get(4 + 4 * i..8 + 4 * i)?.try_into().ok()?) as usize);
    if !bytes.starts_with(&MAGIC) || number(0)? != w || number(1)? != h {
        return None;
    }
    let mut picture = vec![0xff00_0000u32; w * h];
    let mut at = 4 + 4 * (2 + h.div_ceil(ROWS));
    let mut strips = Vec::new();
    for (i, strip) in picture.chunks_mut(ROWS * w).enumerate() {
        let length = number(2 + i)?;
        strips.push((strip, bytes.get(at..at.checked_add(length)?)?, false));
        at += length;
    }
    each(&mut strips, |(strip, packed, whole)| {
        let Ok(differences) = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(packed, strip.len() * 3) else { return };
        if differences.len() != strip.len() * 3 {
            return;
        }
        for (plane, shift) in differences.chunks_exact(strip.len()).zip(SHIFTS) {
            for (y, plane) in plane.chunks_exact(w).enumerate() {
                let (done, row) = strip.split_at_mut(y * w);
                let above = (y > 0).then(|| &done[(y - 1) * w..]);
                let (mut left, mut corner) = (0, 0);
                for (x, (o, d)) in row.iter_mut().zip(plane).enumerate() {
                    let up = above.map_or(left, |a| part(a[x], shift));
                    let v = d.wrapping_add(foretold(left, up, if above.is_some() { corner } else { left }));
                    *o |= whole_of(v, *o, shift);
                    (left, corner) = (v, up);
                }
            }
        }
        *whole = true;
    });
    strips.iter().all(|s| s.2).then_some(())?;
    drop(strips);
    Some(picture)
}

/// Green first: red and blue are kept as their distance from it, mostly small.
const SHIFTS: [u32; 3] = [8, 16, 0];

#[inline(always)]
fn part(v: u32, shift: u32) -> u8 {
    let green = if shift == 8 { 0 } else { v >> 8 };
    (v >> shift).wrapping_sub(green) as u8
}

/// The value `part` came from, in its place; `v` has its green already.
#[inline(always)]
fn whole_of(part: u8, v: u32, shift: u32) -> u32 {
    let green = if shift == 8 { 0 } else { (v >> 8) as u8 };
    (part.wrapping_add(green) as u32) << shift
}

/// A value from its left, upper and upper left neighbours (JPEG-LS's): the left or the upper one at an edge,
/// else their slope carried on.
#[inline(always)]
fn foretold(left: u8, up: u8, corner: u8) -> u8 {
    let (low, high) = (left.min(up), left.max(up));
    if corner >= high { low } else if corner <= low { high } else { left.wrapping_add(up).wrapping_sub(corner) }
}

/// Runs `f` on each of `items`, on every core.
fn each<T: Send>(items: &mut [T], f: impl Fn(&mut T) + Sync) {
    let work = Mutex::new(items.iter_mut());
    let next = || work.lock().unwrap_or_else(|e| e.into_inner()).next();
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| while let Some(item) = next() {
                f(item);
            });
        }
    });
}
