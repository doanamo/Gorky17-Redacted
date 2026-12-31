//! A picture cut into the tiles the network is given, and their results put together.
//!
//! A network knows nothing beyond the picture it gets, and Nomos's group normalization works on all of it, so a tile overlaps its
//! neighbours by twice `EDGE`, faded over the middle half. A part of a picture made again (a frame of the
//! animated scenery on its map) takes the picture's own tiles: only then it meets the rest.

use super::weights::SCALE;

/// The largest side of a tile and its margin to each side, in the picture's pixels.
pub const LARGEST: usize = 512;
const EDGE: usize = 32;
/// How far from any colour a black pixel stays black (`Tiles::keep_black`).
const BLACK: isize = 2;
/// The rows of the result put together, and kept (cache.rs), as one.
pub const ROWS: usize = 64;

/// What the network makes larger: a picture, or a part of one with other colours in it.
pub struct Source {
    pub picture: std::sync::Arc<Vec<u32>>,
    /// The picture's width and height.
    pub size: (usize, usize),
    /// Where the part's corner lies, its size and its colours; it may go over the picture's sides.
    pub part: Option<([i32; 2], (usize, usize), std::sync::Arc<Vec<u32>>)>,
}

impl Source {
    /// The size of what is made larger.
    pub fn asked(&self) -> (usize, usize) {
        self.part.as_ref().map_or(self.size, |p| p.1)
    }

    fn at(&self, x: usize, y: usize) -> u32 {
        if let Some(([left, top], (w, h), colours)) = &self.part {
            let (px, py) = (x as i32 - left, y as i32 - top);
            if (0..*w as i32).contains(&px) && (0..*h as i32).contains(&py) {
                return colours[py as usize * w + px as usize];
            }
        }
        self.picture[y * self.size.0 + x]
    }
}

/// A source's tiles.
pub struct Tiles {
    size: (usize, usize),
    /// What is made larger: left, top, right, bottom in the picture.
    region: [isize; 4],
    pub side: usize,
    /// Where the picture's tiles' columns and rows start.
    x: Vec<isize>,
    y: Vec<isize>,
    /// Those the region needs: column, row.
    needed: Vec<(usize, usize)>,
}

impl Tiles {
    pub fn new(source: &Source) -> Tiles {
        let (w, h) = source.size;
        // One tile no larger than needed for a small picture.
        let side = (w.max(h) + 2 * EDGE).next_multiple_of(64).clamp(128, LARGEST);
        let along = |length: usize| (-(EDGE as isize)..length as isize - EDGE as isize).step_by(side - 2 * EDGE).collect();
        let [left, top] = source.part.as_ref().map_or([0; 2], |p| p.0).map(|v| v as isize);
        let (rw, rh) = source.asked();
        let mut tiles = Tiles { size: (w, h), region: [left, top, left + rw as isize, top + rh as isize], side, x: along(w), y: along(h), needed: Vec::new() };
        let within = |starts: &[isize], length: usize, from: isize, to: isize| -> Vec<usize> {
            (0..starts.len()).filter(|&i| counts(starts, i, length).start < to * SCALE as isize && counts(starts, i, length).end > from * SCALE as isize).collect()
        };
        let columns = within(&tiles.x, w, tiles.region[0], tiles.region[2]);
        let rows = within(&tiles.y, h, tiles.region[1], tiles.region[3]);
        tiles.needed = rows.iter().flat_map(|&y| columns.iter().map(move |&x| (x, y))).collect();
        tiles
    }

    pub fn count(&self) -> usize {
        self.needed.len()
    }

    /// What tells the tiles' inputs (`cut`) apart, `picture` being the key of the source's whole picture (cache.rs, `key`): those of the same
    /// key are the same, so the network makes the same of them. A part's tile that nothing differs in from the picture has the key of the
    /// picture's own.
    pub fn keys(&self, source: &Source, picture: u64) -> Vec<u64> {
        // The pixels a tile takes along a side, mirrored ones too.
        let taken = |start: isize, length: usize| {
            let all = (start..start + self.side as isize).map(|at| mirror(at, length));
            all.fold((usize::MAX, 0), |(from, to), at| (from.min(at), to.max(at + 1)))
        };
        let whole = [self.size.0, self.size.1, self.side].into_iter().fold(picture, |h, v| super::cache::step(h, v as u64));
        self.needed.iter().map(|&(column, row)| {
            let mut key = [column, row].into_iter().fold(whole, |h, v| super::cache::step(h, v as u64));
            let Some((at, (w, h), _)) = &source.part else { return key };
            let within = |(from, to): (usize, usize), start: i32, length: usize| (from as i32).max(start)..(to as i32).min(start + length as i32);
            for y in within(taken(self.y[row], self.size.1), at[1], *h) {
                for x in within(taken(self.x[column], self.size.0), at[0], *w) {
                    let place = y as usize * self.size.0 + x as usize;
                    let colour = source.at(x as usize, y as usize);
                    if colour != source.picture[place] {
                        key = super::cache::step(super::cache::step(key, place as u64), colour as u64);
                    }
                }
            }
            key
        }).collect()
    }

    /// The part of the picture tile `i` is seen in, in its pixels: left, top, right, bottom.
    pub fn covers(&self, i: usize) -> [i32; 4] {
        let (x, y) = (counts(&self.x, self.needed[i].0, self.size.0), counts(&self.y, self.needed[i].1, self.size.1));
        let [left, top, right, bottom] = self.region;
        [(x.start / SCALE as isize).max(left), (y.start / SCALE as isize).max(top), (x.end / SCALE as isize).min(right), (y.end / SCALE as isize).min(bottom)].map(|v| v as i32)
    }

    /// Tile `i` of `source`, mirrored at the picture's sides.
    pub fn cut(&self, source: &Source, i: usize) -> Vec<u32> {
        let (w, h) = self.size;
        let (x0, y0) = (self.x[self.needed[i].0], self.y[self.needed[i].1]);
        (0..self.side * self.side).map(|p| source.at(mirror(x0 + (p % self.side) as isize, w), mirror(y0 + (p / self.side) as isize, h))).collect()
    }
}

/// The fine pixels tile `i` of those starting at `starts` counts in, along a side of `length`.
fn counts(starts: &[isize], i: usize, length: usize) -> std::ops::Range<isize> {
    let from = |i: usize| (starts[i] + EDGE as isize / 2) * SCALE as isize;
    let all = (length * SCALE) as isize;
    let start = if i > 0 { from(i) } else { 0 };
    start..if i + 1 < starts.len() { all.min(from(i + 1) + (EDGE * SCALE) as isize) } else { all }
}

/// The pixel `i` of a side of `length`, mirrored at its ends.
fn mirror(mut i: isize, length: usize) -> usize {
    let n = length as isize;
    while i < 0 || i >= n {
        i = if i < 0 { -i - 1 } else { 2 * n - 1 - i };
    }
    i as usize
}

/// How much tile `i` of `count` along a side counts at each of its fine pixels: faded to nothing toward
/// a neighbour, whose weight there makes it up to 1.
fn weights_along(i: usize, count: usize, side: usize) -> Vec<f32> {
    let side = side * SCALE;
    let fade = (EDGE * SCALE) as f32;
    let ramp = |d: usize| ((d as f32 + 0.5 - fade / 2.0) / fade).clamp(0.0, 1.0);
    (0..side).map(|f| (if i > 0 { ramp(f) } else { 1.0 }) * (if i + 1 < count { ramp(side - 1 - f) } else { 1.0 })).collect()
}

/// `ROWS` rows of the result while tiles are missing from it.
struct Strip {
    /// The tiles' weighted sum, in 256ths, by channel. Empty before the first.
    sum: Vec<[u16; 3]>,
    missing: usize,
}

/// The tiles' results put together, in any order.
pub struct Assembly {
    strips: Vec<Strip>,
    /// The tiles added.
    added: Vec<bool>,
}

/// Where a side of the picture is cut into what one tile makes alone and what it makes with the next: the fine pixels, and the tiles.
fn cells(starts: &[isize], length: usize) -> Vec<(std::ops::Range<usize>, std::ops::RangeInclusive<usize>)> {
    let last = starts.len() - 1;
    let own = |i: usize| {
        let all = counts(starts, i, length);
        let from = if i > 0 { counts(starts, i - 1, length).end } else { 0 };
        let to = if i < last { counts(starts, i + 1, length).start } else { all.end };
        (from as usize..to as usize, i..=i)
    };
    let both = |i: usize| (counts(starts, i + 1, length).start as usize..counts(starts, i, length).end as usize, i..=i + 1);
    (0..=last).flat_map(|i| [Some(own(i)), (i < last).then(|| both(i))]).flatten().filter(|(range, _)| !range.is_empty()).collect()
}

impl Assembly {
    /// The cells of a whole picture (`cells`) all of whose tiles are added, `with` this one among them: left, top, width, height.
    fn whole(&self, tiles: &Tiles, with: Option<usize>) -> Vec<[usize; 4]> {
        let there = |x: usize, y: usize| tiles.needed.iter().zip(&self.added).any(|(at, added)| *added && *at == (x, y));
        let with = with.map(|i| tiles.needed[i]);
        let mut all = Vec::new();
        for (down, rows) in cells(&tiles.y, tiles.size.1) {
            for (across, columns) in cells(&tiles.x, tiles.size.0) {
                let new = with.is_none_or(|(x, y)| columns.contains(&x) && rows.contains(&y));
                if new && rows.clone().all(|y| columns.clone().all(|x| there(x, y))) {
                    all.push([across.start, down.start, across.len(), down.len()]);
                }
            }
        }
        all
    }

    /// What is whole of a whole picture so far, a piece of at most `ROWS` rows at a time (left, top, width, height), from the strips packed and
    /// those still open.
    pub fn each_whole(&self, tiles: &Tiles, packed: &[Vec<u8>], mut f: impl FnMut([usize; 4], &[u32])) {
        let ((w, h), cells) = (tiles.fine(), self.whole(tiles, None));
        for (number, strip) in self.strips.iter().enumerate() {
            let top = number * ROWS;
            let rows = ROWS.min(h - top);
            let finished = if strip.missing == 0 { super::cache::unpacked(w, rows, &packed[number]) } else { None };
            for &[x, y, width, height] in &cells {
                let (from, to) = (y.max(top), (y + height).min(top + rows));
                if from < to && (finished.is_some() || !strip.sum.is_empty()) {
                    let at = |y: usize| (y - top) * w + x;
                    let colours: Vec<u32> = (from..to).flat_map(|y| match &finished {
                        Some(all) => all[at(y)..][..width].to_vec(),
                        None => strip.sum[at(y)..][..width].iter().map(colour).collect(),
                    }).collect();
                    f([x, from, width, to - from], &colours);
                }
            }
        }
    }

    /// Strips no tile reaches (a part's beyond the picture) go to `done` at once, black.
    pub fn new(tiles: &Tiles, mut done: impl FnMut(usize, Vec<u32>)) -> Assembly {
        let (w, h) = tiles.fine();
        let strips = (0..h.div_ceil(ROWS)).map(|s| {
            let missing = tiles.needed.iter().filter(|(_, y)| tiles.strips(*y).contains(&s)).count();
            if missing == 0 {
                done(s, vec![0xff00_0000; w * ROWS.min(h - s * ROWS)]);
            }
            Strip { sum: Vec::new(), missing }
        });
        Assembly { strips: strips.collect(), added: vec![false; tiles.needed.len()] }
    }

    /// Adds tile `i`'s result. The strips it completes, 0xAARRGGBB, go to `done` with their number; with `grows` (a whole
    /// picture) what is whole now to `shown` before, as in `each_whole`.
    pub fn add(&mut self, tiles: &Tiles, i: usize, fine: &[u32], grows: bool, mut shown: impl FnMut([usize; 4], &[u32]), mut done: impl FnMut(usize, Vec<u32>)) {
        self.added[i] = true;
        let (ix, iy) = tiles.needed[i];
        let (w, h) = tiles.fine();
        let side = tiles.side * SCALE;
        let scale = SCALE as isize;
        // The tile's corner in the result.
        let (x0, y0) = ((tiles.x[ix] - tiles.region[0]) * scale, (tiles.y[iy] - tiles.region[1]) * scale);
        let (across, down) = (weights_along(ix, tiles.x.len(), tiles.side), weights_along(iy, tiles.y.len(), tiles.side));
        // Its columns that lie in the picture and the result, and count.
        let on = |c: usize, weights: &[f32], start: isize, corner: isize, length: usize, size: usize| {
            let (picture, result) = (start * scale + c as isize, corner + c as isize);
            weights[c] > 0.0 && (0..(length * SCALE) as isize).contains(&picture) && (0..size as isize).contains(&result)
        };
        let columns: Vec<usize> = (0..side).filter(|&c| on(c, &across, tiles.x[ix], x0, tiles.size.0, w)).collect();
        for number in tiles.strips(iy) {
            let strip = &mut self.strips[number];
            let height = ROWS.min(h - number * ROWS);
            if strip.sum.is_empty() {
                strip.sum = vec![[0; 3]; w * height];
            }
            if let (Some(first), Some(last)) = (columns.first(), columns.last()) {
                for (y, out) in (number * ROWS..).zip(strip.sum.chunks_exact_mut(w)) {
                    let row = y as isize - y0;
                    if !(0..side as isize).contains(&row) || !on(row as usize, &down, tiles.y[iy], y0, tiles.size.1, h) {
                        continue;
                    }
                    let from = &fine[row as usize * side..][*first..=*last];
                    let out = &mut out[(x0 + *first as isize) as usize..];
                    for ((o, v), wx) in out.iter_mut().zip(from).zip(&across[*first..]) {
                        let weight = wx * down[row as usize] * 256.0;
                        for (o, shift) in o.iter_mut().zip([16, 8, 0]) {
                            *o = o.saturating_add(((v >> shift & 0xff) as f32 * weight).round() as u16);
                        }
                    }
                }
            }
        }
        for [x, y, width, height] in if grows { self.whole(tiles, Some(i)) } else { Vec::new() } {
            for from in (y..y + height).step_by(ROWS) {
                let to = (from - from % ROWS + ROWS).min(y + height);
                let rows = from..to;
                let colours: Vec<u32> = rows.flat_map(|y| self.strips[y / ROWS].sum[y % ROWS * w + x..][..width].iter().map(colour)).collect();
                shown([x, from, width, to - from], &colours);
            }
        }
        for number in tiles.strips(iy) {
            let strip = &mut self.strips[number];
            strip.missing -= 1;
            if strip.missing == 0 {
                done(number, std::mem::take(&mut strip.sum).iter().map(colour).collect());
            }
        }
    }
}

/// A weighted sum's colour, 0xAARRGGBB.
fn colour([r, g, b]: &[u16; 3]) -> u32 {
    let eight = |v: &u16| (*v as u32 + 128 >> 8).min(255);
    0xff00_0000 | eight(r) << 16 | eight(g) << 8 | eight(b)
}

impl Tiles {
    /// The result's size.
    pub fn fine(&self) -> (usize, usize) {
        let [left, top, right, bottom] = self.region;
        ((right - left) as usize * SCALE, (bottom - top) as usize * SCALE)
    }

    /// Makes the result's strip `number` black where `source` is black for `BLACK` pixels around: a model leaves some noise there.
    pub fn keep_black(&self, source: &Source, number: usize, strip: &mut [u32]) {
        let [left, top, ..] = self.region;
        let width = self.fine().0;
        let near = |at: isize, length: usize| (at - BLACK).max(0) as usize..(at + BLACK + 1).clamp(0, length as isize) as usize;
        for (row, line) in strip.chunks_mut(width * SCALE).enumerate() {
            let rows = near(top + (number * ROWS / SCALE + row) as isize, self.size.1);
            for column in 0..width / SCALE {
                let mut columns = near(left + column as isize, self.size.0);
                if columns.all(|x| rows.clone().all(|y| source.at(x, y) & 0xff_ffff == 0)) {
                    line.chunks_mut(width).for_each(|fine| fine[column * SCALE..][..SCALE].fill(0xff00_0000));
                }
            }
        }
    }

    /// The result's strips the tiles of row `y` count in.
    fn strips(&self, y: usize) -> std::ops::Range<usize> {
        let rows = counts(&self.y, y, self.size.1);
        let top = self.region[1] * SCALE as isize;
        let (from, to) = ((rows.start - top).max(0) as usize, (rows.end - top).clamp(0, self.fine().1 as isize) as usize);
        from / ROWS..to.div_ceil(ROWS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_grows_to_what_it_is_whole() {
        let (w, h) = (1000, 500);
        let source = Source { picture: std::sync::Arc::new(vec![0; w * h]), size: (w, h), part: None };
        let tiles = Tiles::new(&source);
        let (fw, fh) = tiles.fine();
        // Each tile of a colour of its own, in an order that leaves gaps.
        let fine = |i: usize| vec![0xff00_0000 | (i as u32 * 40 + 10) << 8; (tiles.side * SCALE).pow(2)];
        let mut order: Vec<usize> = (0..tiles.count()).collect();
        order.rotate_left(tiles.count() / 2);
        let (mut assembly, mut grown, mut whole) = (Assembly::new(&tiles, |_, _| {}), vec![0u32; fw * fh], vec![0u32; fw * fh]);
        let mut packed = vec![Vec::new(); fh.div_ceil(ROWS)];
        let put = |to: &mut Vec<u32>, [x, y, width, _]: [usize; 4], colours: &[u32]| {
            colours.chunks_exact(width).enumerate().for_each(|(row, c)| to[(y + row) * fw + x..][..width].copy_from_slice(c));
        };
        for (n, &i) in order.iter().enumerate() {
            // Watched only from the third on.
            if n == 2 {
                assembly.each_whole(&tiles, &packed, |rect, c| put(&mut grown, rect, c));
            }
            assembly.add(&tiles, i, &fine(i), n >= 2, |rect, c| put(&mut grown, rect, c), |s, strip| {
                packed[s] = super::super::cache::pack_strip(fw, &strip);
                whole[s * ROWS * fw..][..strip.len()].copy_from_slice(&strip);
            });
        }
        assert!(grown == whole && whole.iter().all(|v| *v != 0));
    }

    #[test]
    fn tiles_of_one_key_are_the_same() {
        let (w, h) = (1000, 500);
        let picture = std::sync::Arc::new((0..w * h).map(|i| i as u32 * 7).collect::<Vec<u32>>());
        // A part over three columns of tiles, changed at some pixels only: in the middle, at the picture's right side, or nowhere.
        let part = |changed: &[usize]| {
            let (at, size) = ([300, 100], (700, 50));
            let mut colours: Vec<u32> = (0..size.0 * size.1).map(|i| picture[(100 + i / size.0) * w + 300 + i % size.0]).collect();
            changed.iter().for_each(|x| colours[20 * size.0 + x] = 1);
            Source { picture: picture.clone(), size: (w, h), part: Some((at, size, std::sync::Arc::new(colours))) }
        };
        let whole = Source { picture: picture.clone(), size: (w, h), part: None };
        let sources = [whole, part(&[]), part(&[300]), part(&[690]), part(&[300, 690])];
        let all: Vec<(u64, Vec<u32>)> = sources.iter().flat_map(|s| {
            let tiles = Tiles::new(s);
            tiles.keys(s, 5).into_iter().enumerate().map(|(i, key)| (key, tiles.cut(s, i))).collect::<Vec<_>>()
        }).collect();
        for (a, b) in all.iter().flat_map(|a| all.iter().map(move |b| (a, b))) {
            assert_eq!(a.0 == b.0, a.1 == b.1);
        }
    }

    #[test]
    fn black_stays_black_away_from_colours() {
        let (w, h) = (40, 40);
        let mut picture = vec![0xff00_0000; w * h];
        picture[20 * w + 10] = 0xffff_ffff;
        let source = Source { picture: std::sync::Arc::new(picture), size: (w, h), part: None };
        let tiles = Tiles::new(&source);
        let noise = 0xff03_0303;
        // The second strip: the rows from 16 on.
        let mut strip = vec![noise; w * SCALE * ROWS];
        tiles.keep_black(&source, 1, &mut strip);
        let at = |x: usize, y: usize| strip[(y - 16) * SCALE * w * SCALE + x * SCALE];
        assert_eq!([at(10, 20), at(8, 18), at(12, 22)], [noise; 3]);
        assert_eq!([at(7, 20), at(13, 20), at(10, 17), at(10, 23), at(39, 31)], [0xff00_0000; 5]);
    }
}
