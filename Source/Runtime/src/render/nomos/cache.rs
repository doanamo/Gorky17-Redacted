//! The upscaled pictures kept in `Saves/Cache/Scenery/`, so that a location is upscaled only once.
//!
//! `NAME-WxH-KEY.g17p`: the map's name and size, and `key` of its colours, the model's file and `MADE`. So a
//! picture is made anew where any of them differs, and nothing in the file has to be compared. The file:
//! `MAGIC`, the picture's width and height, each strip's length (4 bytes each), the strips. A strip is
//! `ROWS` rows, packed on its own so that every core takes some: the difference of each value from the one
//! its neighbours foretell, deflated. It loses nothing, and deflate's checksum finds a damaged file.

use std::path::Path;
use std::sync::Mutex;

const MAGIC: [u8; 4] = *b"G17P";
/// Raised when the engines or the tiles change the picture made.
const MADE: u64 = 1;
const ROWS: usize = 64;
/// Deflate's effort: more saves little here.
const LEVEL: u8 = 1;

/// What the picture depends on: FNV-1a, eight bytes at a time.
pub fn key(model: &[u8], values: &[u32]) -> u64 {
    let step = |h: u64, v: u64| (h ^ v).wrapping_mul(0x100_0000_01b3).rotate_left(23);
    let model = model.as_chunks::<8>().0.iter().map(|b| u64::from_le_bytes(*b)).fold(step(0xcbf2_9ce4_8422_2325, MADE), step);
    values.iter().fold(model, |h, v| step(h, *v as u64))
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

/// Writes `picture` (`w` pixels a row) to `file`: under another name first, so that a file is whole or not there.
pub fn write(file: &Path, w: usize, picture: &[u32]) -> std::io::Result<()> {
    let bytes = pack(w, picture);
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = file.with_extension("part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, file)
}

pub fn pack(w: usize, picture: &[u32]) -> Vec<u8> {
    let mut strips: Vec<(&[u32], Vec<u8>)> = picture.chunks(ROWS * w).map(|s| (s, Vec::new())).collect();
    each(&mut strips, |(strip, packed)| {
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
        *packed = miniz_oxide::deflate::compress_to_vec_zlib(&differences, LEVEL);
    });
    let numbers = [w, picture.len() / w].into_iter().chain(strips.iter().map(|(_, p)| p.len()));
    let mut bytes = MAGIC.to_vec();
    bytes.extend(numbers.flat_map(|n| (n as u32).to_le_bytes()));
    strips.iter().for_each(|(_, p)| bytes.extend(p));
    bytes
}

pub fn unpack(bytes: &[u8], (w, h): (usize, usize)) -> Option<Vec<u32>> {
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
