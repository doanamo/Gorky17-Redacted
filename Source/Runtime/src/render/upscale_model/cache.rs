//! The finer pictures kept in `Saves/Cache/`, a folder for each kind, so that each model makes each only once.
//!
//! `NAME-WxH-KEY-MODEL-PRECISION.g17p` (settings::upscaler): the picture's name and size, `key` of its colours and
//! `MADE`, and how it was made. So a picture is made anew where any of them differs, and nothing in the file has to be compared. The file:
//! `MAGIC`, the picture's width and height, each strip's length (4 bytes each), the strips. A strip is
//! `ROWS` rows, packed on its own so that every core takes some: the difference of each value from the one
//! its neighbours foretell, deflated. It loses nothing, and deflate's checksum finds a damaged file.

use super::tiles::ROWS;
use std::path::Path;
use std::sync::Mutex;

const MAGIC: [u8; 4] = *b"G17P";
/// Raised when the engines, the models' files or the tiles change the picture made.
const MADE: u64 = 2;
/// Deflate's effort: more saves little here.
const LEVEL: u8 = 1;

pub fn step(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x100_0000_01b3).rotate_left(23)
}

/// FNV-1a over `MADE` and a picture's colours.
pub fn key(values: &[u32]) -> u64 {
    key_on(step(0xcbf2_9ce4_8422_2325, MADE), values)
}

/// The same for a part of a picture whose key is `picture`, its corner at (`x`, `y`).
pub fn part_key(picture: u64, [x, y]: [i32; 2], values: &[u32]) -> u64 {
    key_on(picture ^ (x as u32 as u64) << 32 ^ y as u32 as u64, values)
}

fn key_on(start: u64, values: &[u32]) -> u64 {
    values.iter().fold(start, |h, v| step(h, *v as u64))
}

/// What the file of the picture `name`, `w` × `h`, is named after.
pub fn stem(name: &str, (w, h): (usize, usize), key: u64) -> String {
    format!("{name}-{w}x{h}-{key:016x}")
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

/// The strips of a picture of `h` rows.
pub fn count(h: usize) -> usize {
    h.div_ceil(ROWS)
}

/// The file of a picture `w` × `h` from its packed strips.
pub fn join((w, h): (usize, usize), strips: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend([w, h].into_iter().chain(strips.iter().map(Vec::len)).flat_map(|n| (n as u32).to_le_bytes()));
    strips.iter().for_each(|p| bytes.extend(p));
    bytes
}

/// A whole picture packed, on every core.
pub fn pack((w, h): (usize, usize), values: &[u32]) -> Vec<u8> {
    let mut strips: Vec<_> = values.chunks((ROWS * w).max(1)).map(|strip| (strip, Vec::new())).collect();
    each(&mut strips, |(strip, packed)| *packed = pack_strip(w, strip));
    join((w, h), &strips.into_iter().map(|s| s.1).collect::<Vec<_>>())
}

/// What `pack` packed: its size and values.
pub fn unpack(bytes: &[u8]) -> Option<((usize, usize), Vec<u32>)> {
    /// No picture of the game is nearly as large.
    const LARGEST: usize = 1 << 14;
    let number = |i: usize| Some(u32::from_le_bytes(bytes.get(4 + 4 * i..8 + 4 * i)?.try_into().ok()?) as usize).filter(|n| (1..=LARGEST).contains(n));
    let size = (number(0)?, number(1)?);
    let mut values = Vec::with_capacity(size.0 * size.1);
    strips(bytes, size, |_, strip| {
        values.extend(strip);
        Some(())
    })?;
    Some((size, values))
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

/// The packed strips in a file of a picture `w` × `h`.
fn packed(bytes: &[u8], (w, h): (usize, usize)) -> Option<Vec<&[u8]>> {
    let number = |i: usize| Some(u32::from_le_bytes(bytes.get(4 + 4 * i..8 + 4 * i)?.try_into().ok()?) as usize);
    if !bytes.starts_with(&MAGIC) || number(0)? != w || number(1)? != h {
        return None;
    }
    let mut at = 4 + 4 * (2 + count(h));
    (0..count(h)).map(|i| {
        let start = at;
        at = at.checked_add(number(2 + i)?)?;
        bytes.get(start..at)
    }).collect()
}

/// The picture in a file, `BAND` strips at a time, on every core: `f` gets each band's first row and its rows. None if it is
/// damaged, or `f` gives up.
pub fn bands(bytes: &[u8], (w, h): (usize, usize), mut f: impl FnMut(usize, &[u32]) -> Option<()>) -> Option<()> {
    const BAND: usize = 8;
    let mut band = vec![0u32; BAND * ROWS * w];
    for (i, packed) in packed(bytes, (w, h))?.chunks(BAND).enumerate() {
        let first = i * BAND * ROWS;
        let band = &mut band[..w * (BAND * ROWS).min(h - first)];
        let mut strips: Vec<_> = band.chunks_mut(ROWS * w).zip(packed).map(|(strip, packed)| (strip, *packed, false)).collect();
        each(&mut strips, |(strip, packed, whole)| *whole = unpack_strip(w, packed, strip).is_some());
        strips.iter().all(|s| s.2).then_some(())?;
        drop(strips);
        f(first, band)?;
    }
    Some(())
}

/// The picture in a file strip by strip, on this core. None if it is damaged, or `f` gives up.
pub fn strips(bytes: &[u8], (w, h): (usize, usize), mut f: impl FnMut(usize, &[u32]) -> Option<()>) -> Option<()> {
    let mut strip = vec![0u32; ROWS * w];
    for (i, packed) in packed(bytes, (w, h))?.into_iter().enumerate() {
        let strip = &mut strip[..w * ROWS.min(h - i * ROWS)];
        unpack_strip(w, packed, strip)?;
        f(i, strip)?;
    }
    Some(())
}

/// A strip `pack_strip` packed, of `rows` rows.
pub fn unpacked(w: usize, rows: usize, packed: &[u8]) -> Option<Vec<u32>> {
    let mut strip = vec![0; w * rows];
    unpack_strip(w, packed, &mut strip).map(|_| strip)
}

fn unpack_strip(w: usize, packed: &[u8], strip: &mut [u32]) -> Option<()> {
    let differences = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(packed, strip.len() * 3).ok()?;
    if differences.len() != strip.len() * 3 {
        return None;
    }
    strip.fill(0xff00_0000);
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
    Some(())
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
