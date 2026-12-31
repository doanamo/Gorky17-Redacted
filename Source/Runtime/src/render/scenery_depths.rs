//! A location's depth picture upscaled and its edges cut again along the upscaled colours (renderer.metal, `recut_votes`,
//! `recut_depths` and `recut_edges`; Docs/Runtime/Direct3D.md), a rectangle of the map at a time: for the first pass's colours all of it
//! while the location loads (`Cutter::whole`), for the neural upscaler's each part as its tiles are done, in the background
//! (upscale_model/partly.rs).

use super::renderer::Texture;
use super::upscale_model::SQUARE;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::*;
use std::ptr::NonNull;

type Pipeline = Retained<ProtocolObject<dyn MTLComputePipelineState>>;
type Commands = ProtocolObject<dyn MTLCommandBuffer>;

/// How far around (game pixels) a fine pixel looks for the scenery's layers, how
/// alike two colours must be to count (the distance of their square roots, 0..1: about one spread apart counts a third
/// as much), how close (game pixels), how much the game's own layer counts before any colour and by
/// how much of all the votes (colours that hardly differ, as a rung's shaded edge and the floor
/// behind it, then leave the edge where the game has it), and how far along a straight edge its
/// pixels settle their layer together (game pixels). Less `TRUST` follows the neural upscaler's picture closer, but at 0.2 the
/// uprights of `01_port_silos`' dark ladder waver, and at 0.08 thin parts fray.
const RADIUS: usize = 8;
const COLOUR: f32 = 0.1;
const SPACE: f32 = 4.0;
const PRIOR: f32 = 0.3;
const TRUST: f32 = 0.27;
const ALONG: f32 = 2.5;

/// The depths one surface spans within `RADIUS` (two of the depth picture's steps on a floor, as the shadow pass's smoothing takes
/// them), in the picture's 16 bits.
pub const SURFACE: u16 = 440;

/// The game pixels around a rectangle whose votes its sides need (2.2 times `ALONG`), and whose sides its edges need. The votes
/// need the colours `RADIUS` further on: together a square (`SQUARE`), so one can be cut once those around it are there.
const VOTES: usize = 6;
const SIDES: usize = 2;
/// How far from a depth that changes the cut may change, and how far around it looks (game pixels).
pub const REACH: usize = VOTES + SIDES + RADIUS;
const _: () = assert!(REACH <= SQUARE);

/// The side of the rectangles the whole map is cut in (fine pixels): the votes of all of it at once would take more memory
/// than all the results.
const PART: usize = 1024;

/// The kernels.
#[derive(Clone)]
pub struct Cutter([Pipeline; 4]);
// SAFETY: Metal's pipeline states may be used from any thread (Apple's documentation).
unsafe impl Send for Cutter {}
unsafe impl Sync for Cutter {}

/// The game's depth picture of a map, and what cuts it.
pub struct GameDepths {
    cutter: Cutter,
    size: (usize, usize),
    /// The depths (R16).
    pub depths: Texture,
    /// Whether each pixel has an edge in reach (R8), and each square (`SQUARE`), by rows: elsewhere the colours change nothing.
    near: Texture,
    edges: Vec<bool>,
}
// SAFETY: as `Cutter`; the textures are written once, before anything else has them.
unsafe impl Send for GameDepths {}
unsafe impl Sync for GameDepths {}

/// Depths cut (R16), and their edges' soft form with the depth on the other side (RG16).
#[derive(Clone)]
pub struct Cut {
    pub depths: Texture,
    pub edges: Texture,
}
// SAFETY: as `Cutter`; nothing writes them once the GPU has finished them.
unsafe impl Send for Cut {}
unsafe impl Sync for Cut {}

/// The shader's `Recut`.
#[repr(C)]
struct Params {
    scale: u32,
    near: f32,
    radius: i32,
    colour: f32,
    space: f32,
    prior: f32,
    trust: f32,
    along: f32,
    from: [i32; 2],
    low_from: [i32; 2],
    out_from: [i32; 2],
    last: [i32; 2],
    low_last: [i32; 2],
}

impl Cutter {
    pub fn new(kernel: impl Fn(&str) -> Result<Pipeline, String>) -> Result<Cutter, String> {
        Ok(Cutter([kernel("recut_layers")?, kernel("recut_votes")?, kernel("recut_depths")?, kernel("recut_edges")?]))
    }
}

impl GameDepths {
    /// `depths`: the game's 16 bits, `size` of them.
    pub fn new(device: &ProtocolObject<dyn MTLDevice>, cutter: &Cutter, size: (usize, usize), depths: &[u16]) -> Option<GameDepths> {
        let (w, h) = size;
        if depths.len() != w * h {
            return None;
        }
        let near = near_edges(depths, w);
        let texture = |format, texels: NonNull<std::ffi::c_void>, bytes: usize| {
            let t = super::renderer::texture(device, format, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Shared).ok()?;
            let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
            // SAFETY: `texels` are w * h of `bytes` bytes each.
            unsafe { t.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, texels, w * bytes) };
            Some(t)
        };
        Some(GameDepths {
            cutter: cutter.clone(),
            size,
            depths: texture(MTLPixelFormat::R16Unorm, NonNull::from(depths).cast(), 2)?,
            near: texture(MTLPixelFormat::R8Unorm, NonNull::from(near.as_slice()).cast(), 1)?,
            edges: squares_with_edges(&near, w),
        })
    }

    pub fn has_edge(&self, square: usize) -> bool {
        self.edges[square]
    }

    /// Textures for results of `w` × `h` fine pixels.
    fn results(device: &ProtocolObject<dyn MTLDevice>, w: usize, h: usize) -> Option<Cut> {
        let written = |format| super::renderer::texture(device, format, w, h, MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite, MTLStorageMode::Private).ok();
        Some(Cut { depths: written(MTLPixelFormat::R16Unorm)?, edges: written(MTLPixelFormat::RG16Unorm)? })
    }

    /// All of it, `scale` times as large, along `colours` (as large).
    pub fn whole(&self, device: &ProtocolObject<dyn MTLDevice>, commands: &Commands, colours: &Texture, scale: usize) -> Option<Cut> {
        let (w, h) = (self.size.0 * scale, self.size.1 * scale);
        let cut = GameDepths::results(device, w, h)?;
        let room = Room::new(device, [w.min(PART), h.min(PART)], scale)?;
        for y in (0..h).step_by(PART) {
            for x in (0..w).step_by(PART) {
                self.encode(commands, &room, colours, scale, [x, y, PART.min(w - x), PART.min(h - y)], &cut, [0, 0])?;
            }
        }
        Some(cut)
    }

    /// The rectangle `rect` (left, top, width, height in fine pixels) alone.
    pub fn part(&self, device: &ProtocolObject<dyn MTLDevice>, commands: &Commands, colours: &Texture, scale: usize, rect: [usize; 4]) -> Option<Cut> {
        let [x, y, w, h] = rect;
        let cut = GameDepths::results(device, w, h)?;
        self.encode(commands, &Room::new(device, [w, h], scale)?, colours, scale, rect, &cut, [x, y])?;
        Some(cut)
    }

    /// `rect` into `cut`, whose first texel is the map's fine pixel `out_from`.
    fn encode(&self, commands: &Commands, room: &Room, colours: &Texture, scale: usize, rect: [usize; 4], cut: &Cut, out_from: [usize; 2]) -> Option<()> {
        let [x, y, w, h] = rect;
        // The rectangle and a margin of game pixels, in pixels of which each game pixel has `scale` each way.
        let around = |margin: usize, scale: usize, [x, y, w, h]: [usize; 4]| {
            let m = margin * scale;
            ([x as i32 - m as i32, y as i32 - m as i32], MTLSize { width: w + 2 * m, height: h + 2 * m, depth: 1 })
        };
        let low = [x / scale, y / scale, w / scale, h / scale];
        let params = Params {
            scale: scale as u32,
            near: SURFACE as f32 / 65535.0,
            radius: RADIUS as i32,
            colour: COLOUR * COLOUR,
            space: SPACE * SPACE,
            prior: PRIOR,
            trust: TRUST,
            along: ALONG,
            from: around(VOTES + SIDES, scale, rect).0,
            low_from: around(VOTES + SIDES + RADIUS, 1, low).0,
            out_from: out_from.map(|v| v as i32),
            last: [(self.size.0 * scale) as i32 - 1, (self.size.1 * scale) as i32 - 1],
            low_last: [self.size.0 as i32 - 1, self.size.1 as i32 - 1],
        };
        let steps: [(_, &[&Texture]); 4] = [
            (around(VOTES + SIDES + RADIUS, 1, low), &[&self.depths, &self.near, colours, &room.layers, &room.colours]),
            (around(VOTES + SIDES, scale, rect), &[&self.depths, &room.layers, &room.colours, colours, &room.depths, &room.shares]),
            (around(SIDES, scale, rect), &[&room.depths, &room.shares, &room.settled]),
            (around(0, scale, rect), &[&room.settled, &room.layers, &cut.depths, &cut.edges]),
        ];
        let encoder = commands.computeCommandEncoder()?;
        for (pipeline, ((from, size), textures)) in self.cutter.0.iter().zip(steps) {
            encoder.setComputePipelineState(pipeline);
            // SAFETY: each kernel's textures and its buffers 0 and 1, as its signature has them.
            unsafe {
                for (i, t) in textures.iter().enumerate() {
                    encoder.setTexture_atIndex(Some(t), i);
                }
                encoder.setBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of::<Params>(), 0);
                encoder.setBytes_length_atIndex(NonNull::from(&from).cast(), 8, 1);
            }
            encoder.dispatchThreads_threadsPerThreadgroup(size, MTLSize { width: 16, height: 16, depth: 1 });
        }
        encoder.endEncoding();
        Some(())
    }
}

/// What a rectangle's steps hand on to each other, with its margin.
struct Room {
    /// For each game pixel: the layers around it, and its colour with its depth.
    layers: Texture,
    colours: Texture,
    /// For each fine pixel: its depth on each layer, the layers' shares of the votes, and its depth.
    depths: Texture,
    shares: Texture,
    settled: Texture,
}

impl Room {
    /// For rectangles of at most `rect` (width, height).
    fn new(device: &ProtocolObject<dyn MTLDevice>, rect: [usize; 2], scale: usize) -> Option<Room> {
        let written = |format, scale: usize, margin: usize, [w, h]: [usize; 2]| {
            let around = |side: usize| side + 2 * margin * scale;
            super::renderer::texture(device, format, around(w), around(h), MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite, MTLStorageMode::Private).ok()
        };
        let low = |format| written(format, 1, VOTES + SIDES + RADIUS, rect.map(|v| v / scale));
        let fine = |format| written(format, scale, VOTES + SIDES, rect);
        Some(Room {
            layers: low(MTLPixelFormat::RGBA16Unorm)?,
            colours: low(MTLPixelFormat::RGBA16Unorm)?,
            depths: fine(MTLPixelFormat::RGBA16Unorm)?,
            shares: fine(MTLPixelFormat::RGBA8Unorm)?,
            settled: fine(MTLPixelFormat::R16Unorm)?,
        })
    }
}

/// For each depth, in rows of `w`, whether those within `RADIUS` differ by more than a surface: 255 or 0.
fn near_edges(depths: &[u16], w: usize) -> Vec<u8> {
    let (lowest, highest) = (around(depths, w, RADIUS, u16::min), around(depths, w, RADIUS, u16::max));
    lowest.into_iter().zip(highest).map(|(lo, hi)| if hi - lo > SURFACE { 255 } else { 0 }).collect()
}

/// What `pick` takes of the depths within `radius` of each, across first, then down. Generic, not given a pointer to `pick`: so it is
/// done many at a time.
pub fn around(depths: &[u16], w: usize, radius: usize, pick: impl Fn(u16, u16) -> u16 + Copy) -> Vec<u16> {
    let h = depths.len() / w;
    let mut across = depths.to_vec();
    for (out, row) in across.chunks_exact_mut(w).zip(depths.chunks_exact(w)) {
        for d in 1..=radius.min(w - 1) {
            out[d..].iter_mut().zip(row).for_each(|(o, v)| *o = pick(*o, *v));
            out.iter_mut().zip(&row[d..]).for_each(|(o, v)| *o = pick(*o, *v));
        }
    }
    let mut out = across.clone();
    for (y, out) in out.chunks_exact_mut(w).enumerate() {
        for near in y.saturating_sub(radius)..(y + radius + 1).min(h) {
            out.iter_mut().zip(&across[near * w..]).for_each(|(o, v)| *o = pick(*o, *v));
        }
    }
    out
}

fn squares_with_edges(near: &[u8], w: usize) -> Vec<bool> {
    let columns = w.div_ceil(SQUARE);
    let mut edges = vec![false; columns * (near.len() / w).div_ceil(SQUARE)];
    for (y, row) in near.chunks_exact(w).enumerate() {
        for (x, near) in row.chunks(SQUARE).enumerate() {
            edges[y / SQUARE * columns + x] |= near.contains(&255);
        }
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_are_found_as_far_as_the_cut_looks() {
        // A step at column 40 of 64, which columns 32 to 47 see: the third square of each row.
        let (w, h) = (64, 32);
        let depths: Vec<u16> = (0..w * h).map(|i| if i % w < 40 { 1000 } else { 9000 }).collect();
        let near = near_edges(&depths, w);
        assert!((0..w).all(|x| near[x] == if (32..48).contains(&x) { 255 } else { 0 }));
        assert_eq!(squares_with_edges(&near, w), [false, false, true, false, false, false, true, false]);
    }
}
