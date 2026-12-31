//! A location's JPEG background decoded without the game, to the very bits of the game's own decoder: the finer pictures are kept by
//! the colours they were made from (cache.rs, `key`), so one value off would be another picture.
//!
//! The game has libjpeg 6b with its defaults: the slow integer DCT (jidctint.c), chroma of half the size spread with a triangle
//! filter (jdsample.c, `h2v2_fancy_upsample`), the colours from integer tables (jdcolor.c). All its JPEGs are baseline, with three
//! components, the chroma as large as the brightness or half of it both ways (JpegBackgrounds.py). Anything else gives None.

use crate::render::full_colour::JpegTables;

pub struct Jpeg {
    pub size: (usize, usize),
    /// 0xffRRGGBB.
    pub colours: Vec<u32>,
    /// As full_colour.rs notes them from the game's decoder.
    pub tables: Option<JpegTables>,
}

/// The place in the block of each coefficient in the file's order.
const NATURAL: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15,
    23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// A Huffman table: for each length the first code, the end of its codes, and where its values start.
struct Huffman {
    lengths: [(i32, i32, usize); 17],
    values: Vec<u8>,
}

impl Huffman {
    fn new(counts: &[u8], values: &[u8]) -> Huffman {
        let (mut code, mut at, mut lengths) = (0, 0, [(0, 0, 0); 17]);
        for (length, &count) in counts.iter().enumerate() {
            lengths[length + 1] = (code, code + count as i32, at);
            code = (code + count as i32) << 1;
            at += count as usize;
        }
        Huffman { lengths, values: values.to_vec() }
    }
}

/// The bits of the picture's data, without the stuffed zeros. Zeros after its end.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    held: u32,
    count: u32,
}

impl Bits<'_> {
    fn bit(&mut self) -> i32 {
        if self.count == 0 {
            let byte = self.data.get(self.at).copied().unwrap_or(0);
            let next = self.data.get(self.at + 1).copied();
            if byte == 0xff && next != Some(0) {
                // A marker: nothing follows until it is passed (`restart`).
                self.held = 0;
            } else {
                self.at += if byte == 0xff { 2 } else { 1 };
                self.held = byte as u32;
            }
            self.count = 8;
        }
        self.count -= 1;
        (self.held >> self.count & 1) as i32
    }

    /// The next value of `size` bits as JPEG writes them: negative ones less by all ones.
    fn value(&mut self, size: u32) -> i32 {
        let v = (0..size).fold(0, |v, _| v << 1 | self.bit());
        if size > 0 && v < 1 << (size - 1) { v - (1 << size) + 1 } else { v }
    }

    fn symbol(&mut self, table: &Huffman) -> Option<u8> {
        let mut code = 0;
        for &(first, end, at) in &table.lengths[1..] {
            code = code << 1 | self.bit();
            if code < end {
                return table.values.get(at + (code - first) as usize).copied();
            }
        }
        None
    }

    fn restart(&mut self) {
        self.count = 0;
        while self.at + 1 < self.data.len() && !(self.data[self.at] == 0xff && (0xd0..=0xd7).contains(&self.data[self.at + 1])) {
            self.at += 1;
        }
        self.at += 2;
    }
}

struct Component {
    id: u8,
    /// Its blocks in an MCU, each way.
    sampling: usize,
    quantizer: usize,
    dc: usize,
    ac: usize,
    /// Samples in a row of `samples`, and the last coefficient without its place.
    stride: usize,
    last: i32,
    samples: Vec<u8>,
}

pub fn decode(file: &[u8]) -> Option<Jpeg> {
    let word = |at: usize| Some(u16::from_be_bytes([*file.get(at)?, *file.get(at + 1)?]) as usize);
    let mut quantizers: [Option<[u16; 64]>; 4] = [None; 4];
    let mut huffman: [[Option<Huffman>; 4]; 2] = Default::default();
    let (mut size, mut components, mut restart) = ((0, 0), Vec::<Component>::new(), 0);
    let mut at = 2;
    if word(0)? != 0xffd8 {
        return None;
    }
    loop {
        let (marker, length) = (word(at)?, word(at + 2)?);
        let part = file.get(at + 4..at + 2 + length)?;
        at += 2 + length;
        match marker {
            0xffdb => {
                let mut rest = part;
                while let Some((&head, values)) = rest.split_first() {
                    let bytes = if head >> 4 > 0 { 2 } else { 1 };
                    let values = values.split_at_checked(64 * bytes)?;
                    let mut table = [0; 64];
                    for (k, v) in values.0.chunks_exact(bytes).enumerate() {
                        table[NATURAL[k]] = v.iter().fold(0, |all, b| all << 8 | *b as u16);
                    }
                    *quantizers.get_mut((head & 15) as usize)? = Some(table);
                    rest = values.1;
                }
            }
            0xffc4 => {
                let mut rest = part;
                while let Some((&head, table)) = rest.split_first() {
                    let (counts, values) = table.split_at_checked(16)?;
                    let (values, after) = values.split_at_checked(counts.iter().map(|c| *c as usize).sum())?;
                    *huffman.get_mut((head >> 4) as usize)?.get_mut((head & 15) as usize)? = Some(Huffman::new(counts, values));
                    rest = after;
                }
            }
            0xffc0 | 0xffc1 => {
                size = (u16::from_be_bytes([*part.get(3)?, *part.get(4)?]) as usize, u16::from_be_bytes([*part.get(1)?, *part.get(2)?]) as usize);
                if part[0] != 8 || part.get(5) != Some(&3) || part.len() < 15 || size.0 == 0 || size.1 == 0 {
                    return None;
                }
                components = part[6..15].chunks_exact(3).map(|c| Component { id: c[0], sampling: (c[1] >> 4) as usize, quantizer: c[2] as usize, dc: 0, ac: 0, stride: 0, last: 0, samples: Vec::new() }).collect();
                let square = part[6..15].chunks_exact(3).all(|c| c[1] >> 4 == c[1] & 15);
                let sampling: Vec<_> = components.iter().map(|c| c.sampling).collect();
                if !square || ![[1, 1, 1], [2, 1, 1]].iter().any(|s| s[..] == sampling[..]) {
                    return None;
                }
            }
            // Progressive, lossless or arithmetic.
            0xffc2..=0xffcf => return None,
            0xffdd => restart = u16::from_be_bytes([*part.first()?, *part.get(1)?]) as usize,
            0xffda => {
                if part.first() != Some(&3) || components.is_empty() {
                    return None;
                }
                for c in part.get(1..7)?.chunks_exact(2) {
                    let component = components.iter_mut().find(|k| k.id == c[0])?;
                    (component.dc, component.ac) = ((c[1] >> 4) as usize, (c[1] & 15) as usize);
                }
                break;
            }
            _ => {}
        }
    }

    let most = components[0].sampling;
    let mcus = (size.0.div_ceil(8 * most), size.1.div_ceil(8 * most));
    for c in &mut components {
        c.stride = mcus.0 * c.sampling * 8;
        c.samples = vec![0; c.stride * mcus.1 * c.sampling * 8];
    }
    let mut bits = Bits { data: &file[at..], at: 0, held: 0, count: 0 };
    for mcu in 0..mcus.0 * mcus.1 {
        if restart > 0 && mcu > 0 && mcu % restart == 0 {
            bits.restart();
            components.iter_mut().for_each(|c| c.last = 0);
        }
        for c in &mut components {
            let quantizer = quantizers.get(c.quantizer)?.as_ref()?;
            let (dc, ac) = (huffman[0].get(c.dc)?.as_ref()?, huffman[1].get(c.ac)?.as_ref()?);
            for block in 0..c.sampling * c.sampling {
                let mut coefficients = [0i32; 64];
                let bits_of_dc = bits.symbol(dc)?;
                c.last += bits.value(bits_of_dc as u32);
                coefficients[0] = c.last * quantizer[0] as i32;
                let mut k = 1;
                while k < 64 {
                    let symbol = bits.symbol(ac)?;
                    let (zeros, length) = ((symbol >> 4) as usize, (symbol & 15) as u32);
                    if length == 0 {
                        if zeros < 15 {
                            break;
                        }
                        k += 16;
                        continue;
                    }
                    k += zeros;
                    let place = *NATURAL.get(k)?;
                    coefficients[place] = bits.value(length) * quantizer[place] as i32;
                    k += 1;
                }
                let (x, y) = ((mcu % mcus.0 * c.sampling + block % c.sampling) * 8, (mcu / mcus.0 * c.sampling + block / c.sampling) * 8);
                for (row, values) in transform(&coefficients).chunks_exact(8).enumerate() {
                    c.samples[(y + row) * c.stride + x..][..8].copy_from_slice(values);
                }
            }
        }
    }

    let half_chroma = most == 2;
    let [luma, blue, red] = [0, 1, 2].map(|i| &components[i]);
    let chroma = |c: &Component| if half_chroma { spread(c, size) } else { c.samples.clone() };
    let (blue_samples, red_samples) = (chroma(blue), chroma(red));
    let stride = if half_chroma { 2 * size.0.div_ceil(2) } else { blue.stride };
    let mut colours = Vec::with_capacity(size.0 * size.1);
    for y in 0..size.1 {
        for x in 0..size.0 {
            colours.push(colour(luma.samples[y * luma.stride + x], blue_samples[y * stride + x], red_samples[y * stride + x]));
        }
    }
    let table = |c: &Component| quantizers[c.quantizer];
    let tables = table(luma).zip(table(blue)).filter(|(l, c)| table(red) == Some(*c) && l.iter().chain(c).all(|q| *q > 0));
    Some(Jpeg { size, colours, tables: tables.map(|(luma, chroma)| JpegTables { luma, chroma, half_chroma }) })
}

/// jidctint.c, `jpeg_idct_islow`: the block's samples.
fn transform(coefficients: &[i32; 64]) -> [u8; 64] {
    const BITS: u32 = 13;
    const PASS1: u32 = 2;
    /// One row or column, not yet scaled down.
    fn pass(v: [i32; 8]) -> [i32; 8] {
        let z1 = (v[2] + v[6]).wrapping_mul(4433);
        let (low, high) = (z1 - v[6].wrapping_mul(15137), z1 + v[2].wrapping_mul(6270));
        let (sum, difference) = ((v[0] + v[4]) << BITS, (v[0] - v[4]) << BITS);
        let even = [sum + high, difference + low, difference - low, sum - high];
        let [t0, t1, t2, t3] = [v[7], v[5], v[3], v[1]];
        let z5 = (t0 + t2 + t1 + t3).wrapping_mul(9633);
        let (z1, z2) = ((t0 + t3).wrapping_mul(-7373), (t1 + t2).wrapping_mul(-20995));
        let (z3, z4) = ((t0 + t2).wrapping_mul(-16069) + z5, (t1 + t3).wrapping_mul(-3196) + z5);
        let odd = [
            t3.wrapping_mul(12299) + z1 + z4,
            t2.wrapping_mul(25172) + z2 + z3,
            t1.wrapping_mul(16819) + z2 + z4,
            t0.wrapping_mul(2446) + z1 + z3,
        ];
        std::array::from_fn(|i| if i < 4 { even[i] + odd[i] } else { even[7 - i] - odd[7 - i] })
    }
    let scaled = |v: i32, by: u32| (v + (1 << (by - 1))) >> by;
    let mut between = [0; 64];
    for x in 0..8 {
        for (y, v) in pass(std::array::from_fn(|y| coefficients[y * 8 + x])).into_iter().enumerate() {
            between[y * 8 + x] = scaled(v, BITS - PASS1);
        }
    }
    let mut out = [0; 64];
    for y in 0..8 {
        for (x, v) in pass(std::array::from_fn(|x| between[y * 8 + x])).into_iter().enumerate() {
            // Its table of limits takes 10 bits.
            let v = scaled(v, BITS + PASS1 + 3) << 22 >> 22;
            out[y * 8 + x] = (v + 128).clamp(0, 255) as u8;
        }
    }
    out
}

/// jdsample.c, `h2v2_fancy_upsample`: the chroma `c` at twice its size, for a picture of `size`: rows of twice its samples there.
fn spread(c: &Component, size: (usize, usize)) -> Vec<u8> {
    let (w, h) = (size.0.div_ceil(2), size.1.div_ceil(2));
    let row = |y: usize| &c.samples[y * c.stride..][..w];
    let mut out = Vec::with_capacity(4 * w * h);
    for y in 0..2 * h {
        // Three parts of the nearer row and one of the next, past the ends the nearer one again.
        let near = row(y / 2);
        let far = row(if y % 2 == 0 { (y / 2).saturating_sub(1) } else { (y / 2 + 1).min(h - 1) });
        let sum = |x: usize| near[x] as u32 * 3 + far[x] as u32;
        if w <= 2 {
            // Too narrow for the filter: `h2v2_upsample`.
            near.iter().for_each(|&v| out.extend([v, v]));
            continue;
        }
        for x in 0..w {
            let this = sum(x);
            out.push((if x == 0 { this * 4 + 8 } else { this * 3 + sum(x - 1) + 8 } >> 4) as u8);
            out.push((if x == w - 1 { this * 4 + 7 } else { this * 3 + sum(x + 1) + 7 } >> 4) as u8);
        }
    }
    out
}

/// jdcolor.c, `ycc_rgb_convert`.
fn colour(y: u8, blue: u8, red: u8) -> u32 {
    let (y, blue, red) = (y as i32, blue as i32 - 128, red as i32 - 128);
    let half = 1 << 15;
    let r = y + ((91881 * red + half) >> 16);
    let g = y + ((-22554 * blue + half - 46802 * red) >> 16);
    let b = y + ((116130 * blue + half) >> 16);
    [r, g, b].into_iter().fold(0xff, |all, v| all << 8 | v.clamp(0, 255) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_block_is_flat_and_limited() {
        let mut block = [0; 64];
        block[0] = 80;
        assert_eq!(transform(&block), [138; 64]);
        block[0] = 2000;
        assert_eq!(transform(&block), [255; 64]);
    }

    #[test]
    fn colours_as_the_tables_give_them() {
        assert_eq!([colour(0, 128, 128), colour(200, 128, 128), colour(76, 85, 255)], [0xff00_0000, 0xffc8_c8c8, 0xfffe_0000]);
    }

    #[test]
    fn chroma_is_spread_by_the_triangle() {
        let c = Component { id: 0, sampling: 1, quantizer: 0, dc: 0, ac: 0, stride: 8, last: 0, samples: [0u8, 0, 160, 160, 0, 0, 0, 0].repeat(8) };
        assert_eq!(spread(&c, (8, 2))[..8], [0, 0, 0, 40, 120, 160, 160, 160]);
    }
}
